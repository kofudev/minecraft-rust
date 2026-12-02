//! `/locate <structure>` : recherche de la structure générée la plus proche.
//!
//! Algorithme de `ChunkGenerator.getNearestGeneratedFeature` (1.16.5) : anneaux concentriques de
//! « régions » (côté = espacement de la structure, en chunks) jusqu'à 100 anneaux ; le chunk de
//! départ potentiel de chaque région est tiré avec `setLargeFeatureWithSalt`, puis validé par le même
//! test que le générateur (`structures::is_start`, biome compris). Les strongholds viennent de la liste
//! d'anneaux de `structures::stronghold::Rings`.
//!
//! Écarts : (1) on garde le plus proche de l'anneau (vanilla : premier trouvé dans l'ordre de parcours) ;
//! (2) vanilla 1.16.5 ne sait pas localiser `mineshaft` (aucun réglage d'espacement) : ici on parcourt les
//! chunks en anneaux ; (3) la recherche est bornée en temps (`TIME_BUDGET`).
use rustc_hash::FxHashMap;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};
use voxel_core::Dimension;
use voxel_world::structures::stronghold::Rings;
use voxel_world::structures::{is_start, Kind};
use voxel_world::{JavaRandom, WorldGen};

/// Borne de temps d'une recherche (le serveur est bloqué pendant ce temps).
pub const TIME_BUDGET: Duration = Duration::from_millis(2500);
/// Rayon maximal en régions (vanilla : 100).
pub const MAX_RADIUS: i32 = 100;

/// Noms vanilla 1.16.5 des structures que Ferrocube ne génère pas.
pub const UNGENERATED: [&str; 11] = [
    "village",
    "bastion_remnant",
    "monument",
    "mansion",
    "shipwreck",
    "ocean_ruin",
    "buried_treasure",
    "igloo",
    "pillager_outpost",
    "ruined_portal",
    "endcity",
];

/// Structures localisables (nom de commande).
pub const GENERATED: [&str; 6] = ["mineshaft", "desert_pyramid", "jungle_pyramid", "swamp_hut", "stronghold", "fortress"];

#[derive(Debug, PartialEq, Eq)]
pub enum Outcome {
    /// Position en blocs (centre du chunk de départ) et distance horizontale en blocs.
    Found {
        x: i32,
        z: i32,
        dist: i32,
    },
    NotFound,
    /// Structure vanilla que ce générateur ne produit pas.
    NotGenerated,
    /// Structure générée, mais pas dans la dimension du joueur.
    WrongDimension,
    Unknown,
}

fn kind_of(name: &str) -> Option<(Kind, &'static str)> {
    Some(match name {
        "mineshaft" => (Kind::Mineshaft, "Mineshaft"),
        "desert_pyramid" => (Kind::DesertPyramid, "Desert_Pyramid"),
        "jungle_pyramid" => (Kind::JungleTemple, "Jungle_Pyramid"),
        "swamp_hut" => (Kind::SwampHut, "Swamp_Hut"),
        "stronghold" => (Kind::Stronghold, "Stronghold"),
        "fortress" => (Kind::NetherFortress, "Fortress"),
        _ => return None,
    })
}

/// Nom d'affichage vanilla (`getFeatureName`) d'une structure localisable.
pub fn display_name(name: &str) -> String {
    let n = name.strip_prefix("minecraft:").unwrap_or(name).to_ascii_lowercase();
    kind_of(&n).map(|k| k.1.to_string()).unwrap_or(n)
}

/// (espacement, séparation, sel) de `StructureSettings.DEFAULTS`.
fn grid(kind: Kind) -> Option<(i32, i32, i32)> {
    match kind {
        Kind::DesertPyramid => Some((32, 8, 14357617)),
        Kind::JungleTemple => Some((32, 8, 14357619)),
        Kind::SwampHut => Some((32, 8, 14357620)),
        Kind::NetherFortress => Some((27, 4, 30084232)),
        _ => None,
    }
}

/// `StructureFeature.getPotentialFeatureChunk` pour la région (rx, rz). Le test final reste `is_start`
/// (qui refait ce tirage) : une erreur ici ne peut que manquer des structures, jamais en inventer.
fn potential_chunk(seed: i64, (spacing, sep, salt): (i32, i32, i32), rx: i32, rz: i32) -> (i32, i32) {
    let mut r = JavaRandom::new(0);
    r.set_large_feature_with_salt(seed, rx, rz, salt);
    let dx = r.next_int_bounded(spacing - sep);
    let dz = r.next_int_bounded(spacing - sep);
    (rx * spacing + dx, rz * spacing + dz)
}

struct Locator {
    gen: WorldGen,
    rings: Mutex<Rings>,
}

type LocatorCache = Mutex<FxHashMap<(i64, u8), Arc<Locator>>>;

fn locator(dim: Dimension, seed: i64) -> Arc<Locator> {
    static CACHE: OnceLock<LocatorCache> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(FxHashMap::default()));
    let mut g = cache.lock().unwrap_or_else(|e| e.into_inner());
    if g.len() >= 6 {
        g.clear();
    }
    g.entry((seed, dim as u8))
        .or_insert_with(|| Arc::new(Locator { gen: WorldGen::with_cache_capacity(dim, seed, 32), rings: Mutex::new(Rings::default()) }))
        .clone()
}

fn dist(from: (i32, i32), to: (i32, i32)) -> i32 {
    let (dx, dz) = ((to.0 - from.0) as f64, (to.1 - from.1) as f64);
    (dx * dx + dz * dz).sqrt().floor() as i32
}

/// Cherche `name` (avec ou sans `minecraft:`) depuis le bloc (`bx`, `bz`) de la dimension `dim`.
pub fn locate(name: &str, dim: Dimension, seed: i64, bx: i32, bz: i32) -> Outcome {
    locate_within(name, dim, seed, bx, bz, TIME_BUDGET)
}

pub fn locate_within(name: &str, dim: Dimension, seed: i64, bx: i32, bz: i32, budget: Duration) -> Outcome {
    let name = name.strip_prefix("minecraft:").unwrap_or(name).to_ascii_lowercase();
    let Some((kind, _)) = kind_of(&name) else {
        return if UNGENERATED.contains(&name.as_str()) { Outcome::NotGenerated } else { Outcome::Unknown };
    };
    let wanted = if kind == Kind::NetherFortress { Dimension::Nether } else { Dimension::Overworld };
    if dim != wanted {
        return Outcome::WrongDimension;
    }
    let started = Instant::now();
    let loc = locator(dim, seed);
    let env = &loc.gen;
    let (pcx, pcz) = (bx >> 4, bz >> 4);
    let from = (bx, bz);
    let centre = |cx: i32, cz: i32| (cx * 16 + 8, cz * 16 + 8);
    let found = |(cx, cz): (i32, i32)| {
        let (x, z) = centre(cx, cz);
        Outcome::Found { x, z, dist: dist(from, (x, z)) }
    };
    match kind {
        Kind::Stronghold => {
            let mut best: Option<(i64, (i32, i32))> = None;
            // Élargissement progressif : les anneaux lointains sont calculés à la demande.
            for rad in [250, 900, 3000] {
                let list = loc.rings.lock().unwrap_or_else(|e| e.into_inner()).near(env, pcx, pcz, rad);
                best = list.into_iter().map(|c| (((c.0 - pcx) as i64).pow(2) + ((c.1 - pcz) as i64).pow(2), c)).min_by_key(|e| e.0);
                if best.is_some() || started.elapsed() > budget {
                    break;
                }
            }
            best.map(|b| found(b.1)).unwrap_or(Outcome::NotFound)
        }
        Kind::Mineshaft => {
            // Pas d'espacement : anneaux de chunks (rayon borné).
            for k in 0..=(MAX_RADIUS * 4) {
                let mut best: Option<(i64, (i32, i32))> = None;
                for (cx, cz) in ring(pcx, pcz, k) {
                    if is_start(kind, env, cx, cz) {
                        let d = ((cx - pcx) as i64).pow(2) + ((cz - pcz) as i64).pow(2);
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, (cx, cz)));
                        }
                    }
                }
                if let Some(b) = best {
                    return found(b.1);
                }
                if started.elapsed() > budget {
                    break;
                }
            }
            Outcome::NotFound
        }
        _ => {
            let Some(g) = grid(kind) else { return Outcome::NotFound };
            let (rx0, rz0) = (pcx.div_euclid(g.0), pcz.div_euclid(g.0));
            for k in 0..=MAX_RADIUS {
                let mut best: Option<(i64, (i32, i32))> = None;
                for (rx, rz) in ring(rx0, rz0, k) {
                    let (cx, cz) = potential_chunk(seed, g, rx, rz);
                    if is_start(kind, env, cx, cz) {
                        let d = ((cx - pcx) as i64).pow(2) + ((cz - pcz) as i64).pow(2);
                        if best.is_none_or(|b| d < b.0) {
                            best = Some((d, (cx, cz)));
                        }
                    }
                }
                if let Some(b) = best {
                    return found(b.1);
                }
                if started.elapsed() > budget {
                    break;
                }
            }
            Outcome::NotFound
        }
    }
}

/// Cases à distance de Tchebychev `k` de (x0, z0).
fn ring(x0: i32, z0: i32, k: i32) -> Vec<(i32, i32)> {
    if k == 0 {
        return vec![(x0, z0)];
    }
    let mut v = Vec::with_capacity(8 * k as usize);
    for d in -k..=k {
        v.push((x0 + d, z0 - k));
        v.push((x0 + d, z0 + k));
    }
    for d in -k + 1..k {
        v.push((x0 - k, z0 + d));
        v.push((x0 + k, z0 + d));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ring_covers_exactly_the_border() {
        for k in 0..6 {
            let r = ring(3, -2, k);
            let mut s: std::collections::HashSet<_> = r.iter().copied().collect();
            assert_eq!(s.len(), r.len(), "pas de doublon");
            s.retain(|&(x, z)| (x - 3).abs().max((z + 2).abs()) == k);
            assert_eq!(s.len(), r.len());
            assert_eq!(r.len(), if k == 0 { 1 } else { 8 * k as usize });
        }
    }

    #[test]
    fn not_generated_and_unknown_names() {
        for n in UNGENERATED {
            assert_eq!(locate(n, Dimension::Overworld, 1, 0, 0), Outcome::NotGenerated, "{n}");
        }
        assert_eq!(locate("minecraft:village", Dimension::Overworld, 1, 0, 0), Outcome::NotGenerated);
        assert_eq!(locate("trucmuche", Dimension::Overworld, 1, 0, 0), Outcome::Unknown);
        assert_eq!(locate("fortress", Dimension::Overworld, 1, 0, 0), Outcome::WrongDimension);
        assert_eq!(locate("stronghold", Dimension::Nether, 1, 0, 0), Outcome::WrongDimension);
    }

    #[test]
    fn fortress_found_is_a_real_start_and_distance_is_consistent() {
        let seed = 4242;
        let Outcome::Found { x, z, dist: d } = locate("fortress", Dimension::Nether, seed, 100, -50) else {
            panic!("forteresse introuvable")
        };
        let env = WorldGen::with_cache_capacity(Dimension::Nether, seed, 8);
        assert!(is_start(Kind::NetherFortress, &env, x >> 4, z >> 4), "le chunk trouvé est bien un départ");
        let exact = (((x - 100) as f64).powi(2) + ((z + 50) as f64).powi(2)).sqrt();
        assert_eq!(d, exact.floor() as i32);
        // Espacement 27 régions : une forteresse existe à moins de ~ 27*16*3 blocs sauf malchance.
        assert!(d < 27 * 16 * 6, "distance plausible : {d}");
        // Aucune forteresse plus proche en balayant tous les chunks du disque de rayon d.
        let r = d / 16 + 1;
        for cx in (100 >> 4) - r..=(100 >> 4) + r {
            for cz in (-50 >> 4) - r..=(-50 >> 4) + r {
                if is_start(Kind::NetherFortress, &env, cx, cz) {
                    let dd = ((cx * 16 + 8 - 100) as f64).hypot((cz * 16 + 8 + 50) as f64).floor() as i32;
                    assert!(dd >= d, "({cx},{cz}) à {dd} < {d}");
                }
            }
        }
    }

    #[test]
    fn stronghold_found_in_first_ring() {
        let seed = 12345;
        let Outcome::Found { x, z, dist: d } = locate("minecraft:stronghold", Dimension::Overworld, seed, 0, 0) else {
            panic!("stronghold introuvable")
        };
        // Premier anneau : 1280..2560 blocs environ de l'origine.
        assert!((900..3300).contains(&d), "distance {d}");
        assert_eq!((x - 8) % 16, 0);
        assert_eq!((z - 8) % 16, 0);
    }

    #[test]
    fn mineshaft_and_desert_pyramid() {
        // Mineshaft : très fréquent (0,4 % des chunks).
        let Outcome::Found { dist: d, .. } = locate("mineshaft", Dimension::Overworld, 99, 0, 0) else { panic!() };
        assert!(d < 16 * 200, "{d}");
        // Les temples : trouvés (ou non) sans panique, et validés par is_start.
        if let Outcome::Found { x, z, .. } = locate_within("desert_pyramid", Dimension::Overworld, 99, 0, 0, Duration::from_secs(20)) {
            let env = WorldGen::with_cache_capacity(Dimension::Overworld, 99, 8);
            assert!(is_start(Kind::DesertPyramid, &env, x >> 4, z >> 4));
        }
    }
}
