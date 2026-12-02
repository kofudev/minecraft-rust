//! Mods de contenu par données : recettes au format data pack 1.16.5
//! (`mods/<nom>/data/<espace>/recipes/**/*.json`), chargées à l'ouverture du serveur.
//!
//! Types pris en charge : `minecraft:crafting_shaped`, `minecraft:crafting_shapeless`,
//! `minecraft:smelting`, `minecraft:blasting`, `minecraft:smoking`. Seuls les objets EXISTANTS du
//! registre 1.16.5 sont acceptés (le hash du registre est vérifié par le protocole : un mod ne peut
//! pas créer de bloc ni d'objet). Les tags (`{"tag": ...}`) ne sont pas pris en charge : utiliser
//! un objet ou une liste d'objets. Une recette invalide, ou masquée par une recette vanilla, est
//! refusée avec un avertissement ; les autres se chargent.
use serde_json::Value;
use std::path::{Path, PathBuf};
use voxel_core::{registry, ItemId, ItemStack};
use voxel_game::crafting::{self, Shaped, Shapeless};
use voxel_game::smelting::{self, ExtraSmelt, FurnaceType};

/// Nombre maximal de mods lus.
pub const MAX_MODS: usize = 64;
/// Nombre maximal de fichiers de recette lus (tous mods confondus).
pub const MAX_RECIPE_FILES: usize = 4096;
/// Taille maximale d'un fichier de recette.
pub const MAX_FILE_BYTES: u64 = 64 * 1024;
/// Profondeur maximale des sous-dossiers de `recipes/`.
const MAX_DEPTH: usize = 4;

/// Recettes lues dans un dossier `mods/`.
#[derive(Default, Debug)]
pub struct ModRecipes {
    pub shaped: Vec<Shaped>,
    pub shapeless: Vec<Shapeless>,
    pub smelting: Vec<ExtraSmelt>,
    /// Identifiants (`espace:chemin`) des recettes acceptées.
    pub ids: Vec<String>,
    /// Mods trouvés.
    pub mods: Vec<String>,
    /// Recettes ou dossiers refusés (raison lisible).
    pub warnings: Vec<String>,
}

enum Parsed {
    Shaped(Shaped),
    Shapeless(Shapeless),
    Smelt(ExtraSmelt),
}

/// Nom de dossier sûr (mod, espace de noms, sous-dossier) : `[a-z0-9_.-]`, sans `..`.
fn valid_name(s: &str) -> bool {
    !s.is_empty()
        && s.len() <= 64
        && !s.starts_with('.')
        && s.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '_' | '-' | '.'))
}

/// Entrées d'un dossier triées par nom (les liens symboliques sont ignorés).
fn entries(dir: &Path) -> Vec<(String, PathBuf, bool)> {
    let Ok(rd) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut v: Vec<(String, PathBuf, bool)> = rd
        .flatten()
        .filter_map(|e| {
            let ft = e.file_type().ok()?;
            if ft.is_symlink() {
                return None;
            }
            Some((e.file_name().to_string_lossy().into_owned(), e.path(), ft.is_dir()))
        })
        .collect();
    v.sort_by(|a, b| a.0.cmp(&b.0));
    v
}

fn collect_json(dir: &Path, prefix: &str, depth: usize, out: &mut Vec<(String, PathBuf)>, warn: &mut Vec<String>) {
    for (name, path, is_dir) in entries(dir) {
        if out.len() >= MAX_RECIPE_FILES {
            return;
        }
        if is_dir {
            if depth < MAX_DEPTH && valid_name(&name) {
                collect_json(&path, &format!("{prefix}{name}/"), depth + 1, out, warn);
            } else {
                warn.push(format!("{} : dossier ignoré (nom invalide ou trop profond)", path.display()));
            }
        } else if let Some(stem) = name.strip_suffix(".json") {
            if valid_name(stem) {
                out.push((format!("{prefix}{stem}"), path));
            } else {
                warn.push(format!("{} : nom de fichier invalide", path.display()));
            }
        }
    }
}

/// Lit toutes les recettes des mods de `dir` (sans les installer).
pub fn load(dir: &Path) -> ModRecipes {
    let mut r = ModRecipes::default();
    let mut files = 0usize;
    for (name, path, is_dir) in entries(dir) {
        if !is_dir {
            continue;
        }
        if r.mods.len() >= MAX_MODS {
            r.warnings.push(format!("plus de {MAX_MODS} mods : {name} et suivants ignorés"));
            break;
        }
        if !valid_name(&name) {
            r.warnings.push(format!("mod « {name} » ignoré : nom de dossier invalide ([a-z0-9_.-])"));
            continue;
        }
        r.mods.push(name.clone());
        for (ns, ns_path, ns_dir) in entries(&path.join("data")) {
            if !ns_dir {
                continue;
            }
            if !valid_name(&ns) {
                r.warnings.push(format!("{name} : espace de noms « {ns} » ignoré (nom invalide)"));
                continue;
            }
            let mut list = Vec::new();
            collect_json(&ns_path.join("recipes"), "", 0, &mut list, &mut r.warnings);
            for (rel, file) in list {
                files += 1;
                if files > MAX_RECIPE_FILES {
                    r.warnings.push(format!("plus de {MAX_RECIPE_FILES} recettes : lecture arrêtée"));
                    return r;
                }
                let id = format!("{ns}:{rel}");
                match read_recipe(&file) {
                    Ok(p) => {
                        if r.ids.contains(&id) {
                            r.warnings.push(format!("recette {id} ({name}) refusée : identifiant déjà utilisé"));
                            continue;
                        }
                        match p {
                            Parsed::Shaped(s) => r.shaped.push(s),
                            Parsed::Shapeless(s) => r.shapeless.push(s),
                            Parsed::Smelt(s) => r.smelting.push(s),
                        }
                        r.ids.push(id);
                    }
                    Err(e) => r.warnings.push(format!("recette {id} ({name}) refusée : {e}")),
                }
            }
        }
    }
    r
}

/// Installe les recettes (remplace celles d'un serveur précédent du même processus).
pub fn install(r: &ModRecipes) {
    crafting::set_extra_recipes(r.shaped.clone(), r.shapeless.clone());
    smelting::set_extra_smelting(r.smelting.clone());
}

/// Lit, journalise et installe les mods de `dir` (dossier absent : aucune recette de mod).
pub fn load_and_install(dir: &Path) -> ModRecipes {
    let r = load(dir);
    for w in &r.warnings {
        log::warn!("mods : {w}");
    }
    if !r.mods.is_empty() {
        log::info!("mods : {} mod(s), {} recette(s) ajoutée(s)", r.mods.len(), r.ids.len());
    }
    install(&r);
    r
}

fn read_recipe(path: &Path) -> Result<Parsed, String> {
    let len = std::fs::metadata(path).map_err(|e| e.to_string())?.len();
    if len > MAX_FILE_BYTES {
        return Err(format!("fichier trop grand ({len} octets, maximum {MAX_FILE_BYTES})"));
    }
    let text = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let v: Value = serde_json::from_str(&text).map_err(|e| format!("JSON invalide : {e}"))?;
    parse_recipe(&v)
}

/// Objet du registre 1.16.5 (`minecraft:` facultatif ; autre espace de noms refusé).
fn item(name: &str) -> Result<ItemId, String> {
    let path = match name.split_once(':') {
        Some(("minecraft", p)) => p,
        Some((ns, _)) => return Err(format!("objet « {name} » : espace de noms « {ns} » inconnu (aucun nouvel objet possible)")),
        None => name,
    };
    match registry().item_by_name(path) {
        Some(d) if d.name != "air" => Ok(d.id),
        _ => Err(format!("objet inconnu dans le registre 1.16.5 : {name}")),
    }
}

/// Ingrédient vanilla : `{"item": ...}` ou liste de tels objets.
fn ingredient(v: &Value) -> Result<Vec<ItemId>, String> {
    let one = |o: &Value| -> Result<ItemId, String> {
        if o.get("tag").is_some() {
            return Err("tags non pris en charge : utiliser {\"item\": ...} ou une liste d'objets".into());
        }
        let n = o.get("item").and_then(Value::as_str).ok_or("ingrédient sans \"item\"")?;
        item(n)
    };
    let mut ids = match v {
        Value::Array(a) if !a.is_empty() && a.len() <= 64 => a.iter().map(one).collect::<Result<Vec<_>, _>>()?,
        Value::Array(_) => return Err("liste d'ingrédients vide ou trop longue".into()),
        Value::Object(_) => vec![one(v)?],
        _ => return Err("ingrédient invalide".into()),
    };
    ids.sort_unstable();
    ids.dedup();
    Ok(ids)
}

/// Résultat de fabrication `{"item": ..., "count": n}` (n borné par la taille de pile).
fn result_stack(v: &Value) -> Result<(ItemId, u8), String> {
    let name = match v {
        Value::String(s) => s.as_str(),
        Value::Object(_) => v.get("item").and_then(Value::as_str).ok_or("résultat sans \"item\"")?,
        _ => return Err("résultat invalide".into()),
    };
    let id = item(name)?;
    let count = match v.get("count") {
        None => 1,
        Some(c) => c.as_u64().ok_or("\"count\" invalide")?,
    };
    let max = registry().item(id).map(|d| d.stack_size.max(1) as u64).unwrap_or(64);
    if count == 0 || count > max {
        return Err(format!("quantité {count} hors limites (1..={max})"));
    }
    Ok((id, count as u8))
}

fn parse_recipe(v: &Value) -> Result<Parsed, String> {
    let ty = v.get("type").and_then(Value::as_str).ok_or("champ \"type\" manquant")?;
    let ty = ty.strip_prefix("minecraft:").unwrap_or(ty);
    match ty {
        "crafting_shaped" => {
            let pattern: Vec<&str> = v
                .get("pattern")
                .and_then(Value::as_array)
                .ok_or("\"pattern\" manquant")?
                .iter()
                .map(|r| r.as_str().ok_or("ligne de motif invalide"))
                .collect::<Result<_, _>>()?;
            let h = pattern.len();
            let w = pattern.first().map(|r| r.chars().count()).unwrap_or(0);
            if !(1..=3).contains(&h) || !(1..=3).contains(&w) || pattern.iter().any(|r| r.chars().count() != w) {
                return Err("motif invalide (1 à 3 lignes de même largeur, 1 à 3 caractères)".into());
            }
            let key = v.get("key").and_then(Value::as_object).ok_or("\"key\" manquant")?;
            let mut map = Vec::new();
            for (k, ing) in key {
                let mut cs = k.chars();
                let (Some(c), None) = (cs.next(), cs.next()) else { return Err(format!("clé « {k} » : un seul caractère attendu")) };
                if c == ' ' {
                    return Err("la clé ' ' est réservée aux cases vides".into());
                }
                if !pattern.iter().any(|r| r.contains(c)) {
                    return Err(format!("clé « {c} » définie mais absente du motif"));
                }
                map.push((c, ingredient(ing)?));
            }
            let mut cells = Vec::with_capacity(w * h);
            for row in &pattern {
                for c in row.chars() {
                    if c == ' ' {
                        cells.push(None);
                    } else {
                        let ing = map.iter().find(|(k, _)| *k == c).ok_or_else(|| format!("symbole « {c} » non défini dans \"key\""))?;
                        cells.push(Some(ing.1.clone()));
                    }
                }
            }
            let (res, count) = result_stack(v.get("result").ok_or("\"result\" manquant")?)?;
            let s = Shaped::new(w, h, cells, res, count).ok_or("motif vide")?;
            // Grille représentative : masquée par une recette vanilla ?
            let grid: Vec<ItemStack> =
                s.cells.iter().map(|c| c.as_ref().map(|i| ItemStack::new(i[0], 1)).unwrap_or(ItemStack::EMPTY)).collect();
            let vanilla = crafting::vanilla_craft_result(&grid, s.width, s.height);
            if !vanilla.is_empty() {
                return Err(format!("masquée par la recette vanilla de {}", vanilla.name()));
            }
            Ok(Parsed::Shaped(s))
        }
        "crafting_shapeless" => {
            let list = v.get("ingredients").and_then(Value::as_array).ok_or("\"ingredients\" manquant")?;
            if list.is_empty() || list.len() > 9 {
                return Err("1 à 9 ingrédients attendus".into());
            }
            let ingredients = list.iter().map(ingredient).collect::<Result<Vec<_>, _>>()?;
            let (result, count) = result_stack(v.get("result").ok_or("\"result\" manquant")?)?;
            let mut grid = vec![ItemStack::EMPTY; 9];
            for (g, i) in grid.iter_mut().zip(&ingredients) {
                *g = ItemStack::new(i[0], 1);
            }
            let vanilla = crafting::vanilla_craft_result(&grid, 3, 3);
            if !vanilla.is_empty() {
                return Err(format!("masquée par la recette vanilla de {}", vanilla.name()));
            }
            Ok(Parsed::Shapeless(Shapeless { ingredients, result, count }))
        }
        "smelting" | "blasting" | "smoking" => {
            let furnace = match ty {
                "smelting" => FurnaceType::Furnace,
                "blasting" => FurnaceType::BlastFurnace,
                _ => FurnaceType::Smoker,
            };
            let input = ingredient(v.get("ingredient").ok_or("\"ingredient\" manquant")?)?;
            let (id, count) = result_stack(v.get("result").ok_or("\"result\" manquant")?)?;
            if count != 1 {
                return Err("une cuisson produit un seul objet en 1.16.5".into());
            }
            let xp = match v.get("experience") {
                None => 0.0,
                Some(x) => x.as_f64().filter(|x| x.is_finite() && (0.0..=1000.0).contains(x)).ok_or("\"experience\" invalide")? as f32,
            };
            if let Some(i) = input.iter().find(|i| smelting::vanilla_smelt_result(furnace, **i).is_some()) {
                let n = registry().item(*i).map(|d| d.name.as_str()).unwrap_or("?");
                return Err(format!("masquée par la cuisson vanilla de {n}"));
            }
            Ok(Parsed::Smelt(ExtraSmelt { input, furnace, result: ItemStack::new(id, 1), xp }))
        }
        "campfire_cooking" | "stonecutting" | "smithing" => Err(format!("type « {ty} » non pris en charge par Ferrocube")),
        t if t.starts_with("crafting_special_") => Err(format!("type « {t} » (recette spéciale codée en dur) non pris en charge")),
        t => Err(format!("type de recette inconnu : {t}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_vanilla_formats_and_refuses_invalid() {
        let saddle = json!({"type": "minecraft:crafting_shaped", "pattern": ["LLL", "LSL", "I I"],
            "key": {"L": {"item": "minecraft:leather"}, "S": {"item": "minecraft:string"}, "I": {"item": "minecraft:iron_ingot"}},
            "result": {"item": "minecraft:saddle"}});
        let Ok(Parsed::Shaped(s)) = parse_recipe(&saddle) else { panic!("selle") };
        assert_eq!((s.width, s.height, s.count), (3, 3, 1));
        let web = json!({"type": "crafting_shapeless", "ingredients": [{"item": "string"}, [{"item": "minecraft:slime_ball"}, {"item": "minecraft:honey_bottle"}]],
            "result": {"item": "minecraft:cobweb", "count": 1}});
        assert!(matches!(parse_recipe(&web), Ok(Parsed::Shapeless(_))));
        let smoke = json!({"type": "minecraft:smoking", "ingredient": {"item": "minecraft:rotten_flesh"}, "result": "minecraft:leather", "experience": 0.1});
        assert!(matches!(parse_recipe(&smoke), Ok(Parsed::Smelt(ExtraSmelt { furnace: FurnaceType::Smoker, .. }))));
        let bad = [
            json!({"type": "crafting_shaped", "pattern": ["#"], "key": {"#": {"item": "ferrocube:rubis"}}, "result": {"item": "stone"}}),
            json!({"type": "crafting_shaped", "pattern": ["#"], "key": {"#": {"tag": "minecraft:planks"}}, "result": {"item": "stone"}}),
            json!({"type": "crafting_shaped", "pattern": ["##", "#"], "key": {"#": {"item": "dirt"}}, "result": {"item": "stone"}}),
            json!({"type": "crafting_shaped", "pattern": ["#X"], "key": {"#": {"item": "dirt"}}, "result": {"item": "stone"}}),
            json!({"type": "crafting_shaped", "pattern": ["#"], "key": {"#": {"item": "dirt"}, "Y": {"item": "dirt"}}, "result": {"item": "stone"}}),
            json!({"type": "crafting_shapeless", "ingredients": [{"item": "dirt"}], "result": {"item": "diamond_sword", "count": 2}}),
            // Masquée par vanilla : bûche de chêne -> planches.
            json!({"type": "crafting_shapeless", "ingredients": [{"item": "oak_log"}], "result": {"item": "stick"}}),
            json!({"type": "minecraft:smelting", "ingredient": {"item": "iron_ore"}, "result": "gold_ingot"}),
            json!({"type": "minecraft:stonecutting", "ingredient": {"item": "stone"}, "result": "stone_slab", "count": 2}),
            json!({"pattern": ["#"]}),
        ];
        for b in bad {
            assert!(parse_recipe(&b).is_err(), "{b}");
        }
    }

    #[test]
    fn names_are_sanitized() {
        assert!(valid_name("exemple-recettes") && valid_name("a.b_c"));
        assert!(!valid_name("..") && !valid_name("../x") && !valid_name("Maj") && !valid_name("a/b") && !valid_name(""));
    }
}
