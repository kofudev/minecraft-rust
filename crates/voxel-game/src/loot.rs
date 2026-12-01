//! Objets lâchés par les blocs : tables de minecraft-data corrigées à la main pour les cas
//! fréquents (1.16.5) et XP des minerais.
use crate::block_info::{info, Kind};
use crate::items::can_harvest;
use crate::rng::Rng;
use voxel_core::{registry, BlockStateId, ItemStack};

fn one(name: &str, n: u8) -> Vec<ItemStack> {
    let s = ItemStack::of(name, n);
    if s.is_empty() {
        Vec::new()
    } else {
        vec![s]
    }
}

/// `ApplyBonus.oreDrops` (fortune sur charbon, diamant...).
fn ore_fortune(base: u8, fortune: u8, rng: &mut Rng) -> u8 {
    if fortune == 0 {
        return base;
    }
    let i = (rng.next_int(fortune as i32 + 2) - 1).max(0);
    base.saturating_mul((i + 1) as u8)
}

/// Loi binomiale (graines des cultures : n = 3 + fortune, p = 0.5714286).
fn binomial(n: i32, p: f32, rng: &mut Rng) -> u8 {
    (0..n).filter(|_| rng.next_f32() < p).count() as u8
}

/// Objets lâchés par la casse d'un bloc avec l'outil `tool` (vide = main / sans outil).
pub fn block_drops(state: BlockStateId, tool: &ItemStack, rng: &mut Rng) -> Vec<ItemStack> {
    let r = registry();
    let b = r.block_of(state);
    let n = b.name.as_str();
    if !can_harvest(tool, state) {
        return Vec::new();
    }
    // Moitiés « secondaires » : seule la moitié basse / le pied lâche l'objet.
    if r.prop(state, "half") == Some("upper") && matches!(info(state).kind, Kind::Door { .. } | Kind::TallPlant) {
        return Vec::new();
    }
    if r.prop(state, "part") == Some("head") && info(state).kind == Kind::Bed {
        return Vec::new();
    }
    let silk = tool.enchantment_level("silk_touch") > 0;
    let fortune = tool.enchantment_level("fortune");
    let shears = tool.name() == "shears";
    let self_item = || {
        let it = r.block_to_item(b.id);
        if it == 0 {
            Vec::new()
        } else {
            vec![ItemStack::new(it, 1)]
        }
    };
    // Toucher de soie : le bloc lui-même pour les blocs « transformés ».
    if silk
        && (matches!(
            n,
            "stone"
                | "grass_block"
                | "mycelium"
                | "podzol"
                | "glass"
                | "ice"
                | "packed_ice"
                | "blue_ice"
                | "glowstone"
                | "sea_lantern"
                | "bookshelf"
                | "clay"
                | "snow_block"
                | "melon"
                | "gravel"
                | "glass_pane"
                | "ender_chest"
                | "turtle_egg"
        ) || n.ends_with("_ore")
            || n.ends_with("_leaves")
            || n.ends_with("stained_glass")
            || n.ends_with("stained_glass_pane")
            || n.contains("coral"))
    {
        return self_item();
    }
    match n {
        "stone" => return one("cobblestone", 1),
        "grass_block" | "mycelium" | "podzol" | "farmland" | "grass_path" => return one("dirt", 1),
        "glass" | "glass_pane" | "ice" | "packed_ice" | "blue_ice" | "frosted_ice" | "fire" | "soul_fire" | "spawner"
        | "infested_stone" | "budding_amethyst" => return Vec::new(),
        "gravel" => {
            let chance = [0.1, 0.14285715, 0.25, 1.0][(fortune as usize).min(3)];
            return if rng.chance(chance) { one("flint", 1) } else { one("gravel", 1) };
        }
        "grass" | "fern" | "tall_grass" | "large_fern" => {
            if shears {
                return self_item();
            }
            // 12,5 % de graines (+2 par niveau de fortune en taille max).
            return if rng.chance(0.125) { one("wheat_seeds", 1 + rng.next_int(fortune as i32 * 2 + 1) as u8) } else { Vec::new() };
        }
        "dead_bush" => return if shears { self_item() } else { one("stick", rng.range(0, 2) as u8) },
        "vine" | "seagrass" | "tall_seagrass" | "nether_sprouts" => return if shears { self_item() } else { Vec::new() },
        "cobweb" => return if shears { self_item() } else { one("string", 1) },
        "coal_ore" => return one("coal", ore_fortune(1, fortune, rng)),
        "diamond_ore" => return one("diamond", ore_fortune(1, fortune, rng)),
        "emerald_ore" => return one("emerald", ore_fortune(1, fortune, rng)),
        "nether_quartz_ore" => return one("quartz", ore_fortune(1, fortune, rng)),
        "lapis_ore" => return one("lapis_lazuli", ore_fortune(rng.range(4, 9) as u8, fortune, rng)),
        "redstone_ore" => return one("redstone", rng.range(4, 5 + fortune as i32) as u8),
        "nether_gold_ore" => return one("gold_nugget", ore_fortune(rng.range(2, 6) as u8, fortune, rng)),
        "glowstone" => return one("glowstone_dust", (rng.range(2, 4) + rng.next_int(fortune as i32 + 1)).min(4) as u8),
        "sea_lantern" => return one("prismarine_crystals", (rng.range(2, 3) + rng.next_int(fortune as i32 + 1)).min(5) as u8),
        "melon" => return one("melon_slice", (rng.range(3, 7) + rng.next_int(fortune as i32 + 1)).min(9) as u8),
        "clay" => return one("clay_ball", 4),
        "snow_block" => return one("snowball", 4),
        "snow" => return one("snowball", r.prop_int(state, "layers").unwrap_or(1) as u8),
        "bookshelf" => return one("book", 3),
        "wheat" => {
            let mature = r.prop_int(state, "age") == Some(7);
            let mut v = Vec::new();
            if mature {
                v.extend(one("wheat", 1));
                v.extend(one("wheat_seeds", 1 + binomial(3 + fortune as i32, 0.5714286, rng)));
            } else {
                v.extend(one("wheat_seeds", 1));
            }
            return v;
        }
        "carrots" | "potatoes" => {
            let item = if n == "carrots" { "carrot" } else { "potato" };
            let mature = r.prop_int(state, "age") == Some(7);
            let mut v = one(item, if mature { 1 + binomial(3 + fortune as i32, 0.5714286, rng) } else { 1 });
            if mature && n == "potatoes" && rng.chance(0.02) {
                v.extend(one("poisonous_potato", 1));
            }
            return v;
        }
        "beetroots" => {
            let mature = r.prop_int(state, "age") == Some(3);
            let mut v = Vec::new();
            if mature {
                v.extend(one("beetroot", 1));
                v.extend(one("beetroot_seeds", 1 + binomial(3 + fortune as i32, 0.5714286, rng)));
            } else {
                v.extend(one("beetroot_seeds", 1));
            }
            return v;
        }
        "nether_wart" => {
            let mature = r.prop_int(state, "age") == Some(3);
            return one("nether_wart", if mature { rng.range(2, 4) as u8 + rng.next_int(fortune as i32 + 1) as u8 } else { 1 });
        }
        "cocoa" => return one("cocoa_beans", if r.prop_int(state, "age") == Some(2) { 3 } else { 1 }),
        "sweet_berry_bush" => {
            let age = r.prop_int(state, "age").unwrap_or(0);
            return if age >= 2 { one("sweet_berries", rng.range(1, if age == 3 { 3 } else { 2 }) as u8) } else { Vec::new() };
        }
        _ => {}
    }
    if n.ends_with("_leaves") {
        if shears {
            return self_item();
        }
        let sapling = match n {
            "azalea_leaves" => None,
            _ => Some(n.replace("_leaves", "_sapling")),
        };
        let sapling_chance = [if n == "jungle_leaves" { 0.025 } else { 0.05 }, 0.0625, 0.083333336, 0.1][(fortune as usize).min(3)];
        let mut v = Vec::new();
        if let Some(s) = sapling {
            if rng.chance(sapling_chance) {
                v.extend(one(&s, 1));
            }
        }
        let stick_chance = [0.02, 0.022222223, 0.025, 0.033333335][(fortune as usize).min(3)];
        if rng.chance(stick_chance) {
            v.extend(one("stick", rng.range(1, 2) as u8));
        }
        if (n == "oak_leaves" || n == "dark_oak_leaves")
            && rng.chance([0.005, 0.0055555557, 0.00625, 0.008333334][(fortune as usize).min(3)])
        {
            v.extend(one("apple", 1));
        }
        return v;
    }
    if info(state).kind == Kind::Slab && r.prop(state, "type") == Some("double") {
        let it = r.block_to_item(b.id);
        return vec![ItemStack::new(it, 2)];
    }
    if n.ends_with("_glass") || n.ends_with("_glass_pane") {
        return Vec::new();
    }
    // Tables minecraft-data pour le reste (conditions de toucher de soie / âge respectées).
    if let Some(drops) = r.block_loot.get(&b.id) {
        let age = r.prop_int(state, "age");
        let mut v = Vec::new();
        for d in drops {
            if let Some(st) = d.silk_touch {
                if st != silk {
                    continue;
                }
            }
            if let (Some(want), Some(a)) = (d.block_age, age) {
                if want as i32 != a {
                    continue;
                }
            }
            if d.chance < 1.0 && !rng.chance(d.chance) {
                continue;
            }
            let c = rng.range(d.min as i32, d.max as i32).max(0) as u8;
            if c > 0 {
                v.push(ItemStack::new(d.item, c));
            }
        }
        if !v.is_empty() {
            return v;
        }
    }
    self_item()
}

/// XP lâchée par un bloc (minerais, générateur) sans toucher de soie.
pub fn block_xp(state: BlockStateId, tool: &ItemStack, rng: &mut Rng) -> u32 {
    if tool.enchantment_level("silk_touch") > 0 || !can_harvest(tool, state) {
        return 0;
    }
    let (a, b) = match registry().block_of(state).name.as_str() {
        "coal_ore" => (0, 2),
        "diamond_ore" | "emerald_ore" => (3, 7),
        "lapis_ore" | "nether_quartz_ore" => (2, 5),
        "redstone_ore" => (1, 5),
        "nether_gold_ore" => (0, 1),
        "spawner" => (15, 43),
        _ => return 0,
    };
    rng.range(a, b) as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(n: &str) -> BlockStateId {
        registry().default_state(n)
    }

    #[test]
    fn corrected_drops() {
        let mut rng = Rng::new(7);
        let hand = ItemStack::EMPTY;
        let pick = ItemStack::of("stone_pickaxe", 1);
        assert_eq!(block_drops(st("stone"), &pick, &mut rng)[0].name(), "cobblestone");
        assert!(block_drops(st("stone"), &hand, &mut rng).is_empty(), "pierre à la main : rien");
        assert_eq!(block_drops(st("grass_block"), &hand, &mut rng)[0].name(), "dirt");
        assert!(block_drops(st("glass"), &hand, &mut rng).is_empty());
        assert_eq!(block_drops(st("oak_log"), &hand, &mut rng)[0].name(), "oak_log");
        assert_eq!(block_drops(st("torch"), &hand, &mut rng)[0].name(), "torch");
        assert_eq!(block_drops(st("wall_torch"), &hand, &mut rng)[0].name(), "torch");
        let lapis: u32 = block_drops(st("lapis_ore"), &pick, &mut rng)[0].count as u32;
        assert!((4..=9).contains(&lapis));
        assert_eq!(block_drops(st("diamond_ore"), &ItemStack::of("iron_pickaxe", 1), &mut rng)[0].name(), "diamond");
        assert!(block_drops(st("diamond_ore"), &pick, &mut rng).is_empty());
        // Statistiques : gravier 10 % silex, herbe 12,5 % graines, feuilles de chêne.
        let n = 20000;
        let mut flint = 0;
        let mut seeds = 0;
        let mut saplings = 0;
        let mut apples = 0;
        for _ in 0..n {
            flint += block_drops(st("gravel"), &hand, &mut rng).iter().filter(|s| s.name() == "flint").count();
            seeds += block_drops(st("grass"), &hand, &mut rng).len();
            for s in block_drops(st("oak_leaves"), &hand, &mut rng) {
                match s.name() {
                    "oak_sapling" => saplings += 1,
                    "apple" => apples += 1,
                    _ => {}
                }
            }
        }
        let p = |x: usize| x as f64 / n as f64;
        assert!((p(flint) - 0.10).abs() < 0.01, "silex {}", p(flint));
        assert!((p(seeds) - 0.125).abs() < 0.01, "graines {}", p(seeds));
        assert!((p(saplings) - 0.05).abs() < 0.008, "pousses {}", p(saplings));
        assert!((p(apples) - 0.005).abs() < 0.003, "pommes {}", p(apples));
        // Moitié haute de porte : rien.
        let upper = registry().state_with("oak_door", &[("half", "upper")]).unwrap();
        assert!(block_drops(upper, &hand, &mut rng).is_empty());
        assert!(block_xp(st("coal_ore"), &pick, &mut rng) <= 2);
    }
}
