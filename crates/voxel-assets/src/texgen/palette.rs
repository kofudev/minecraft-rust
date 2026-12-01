//! Tables de couleurs du pack original (teintes moyennes choisies pour évoquer l'ambiance
//! vanilla ; seules des couleurs de référence sont reprises, jamais des pixels).
use super::{rgb, C};

/// Les 16 couleurs de teinture vanilla, dans l'ordre de `DyeColor` (id 0..15).
pub const DYES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Couleur « diffuse » de chaque teinture (`DyeColor.colorValue` 1.16.5).
pub const DYE_RGB: [u32; 16] = [
    0xF9FFFE, 0xF9801D, 0xC74EBD, 0x3AB3DA, 0xFED83D, 0x80C71F, 0xF38BAA, 0x474F52, 0x9D9D97, 0x169C9C, 0x8932B8, 0x3C44AA, 0x835432,
    0x5E7C16, 0xB02E26, 0x1D1D21,
];

/// Teintes moyennes de laine.
const WOOL: [u32; 16] = [
    0xE9ECEC, 0xF07613, 0xBD44B3, 0x3AAFD9, 0xF8C627, 0x70B919, 0xED8DAC, 0x3E4447, 0x8E8E86, 0x158991, 0x792AAC, 0x35399D, 0x724728,
    0x546D1B, 0xA12722, 0x141519,
];
/// Teintes moyennes de béton.
const CONCRETE: [u32; 16] = [
    0xCFD5D6, 0xE06100, 0xA9309F, 0x2389C6, 0xF0AF15, 0x5EA818, 0xD5658E, 0x36393D, 0x7D7D73, 0x157788, 0x641F9C, 0x2C2E8F, 0x603B1F,
    0x495B24, 0x8E2020, 0x080A0F,
];
/// Teintes moyennes de terre cuite teintée.
const TERRACOTTA: [u32; 16] = [
    0xD1B2A1, 0xA15325, 0x95586C, 0x716C89, 0xBA8523, 0x677534, 0xA14E4E, 0x392A23, 0x876A61, 0x565B5B, 0x764656, 0x4A3B5B, 0x4D3323,
    0x4C532A, 0x8F3D2E, 0x251610,
];

pub fn dye_index(name: &str) -> Option<usize> {
    DYES.iter().position(|d| *d == name)
}

/// Sépare un préfixe de couleur de teinture : "light_blue_wool" -> (3, "wool").
pub fn split_dye(name: &str) -> Option<(usize, &str)> {
    // Les préfixes composés d'abord ("light_blue" avant "blue").
    let mut best: Option<(usize, &str)> = None;
    for (i, d) in DYES.iter().enumerate() {
        if let Some(rest) = name.strip_prefix(d).and_then(|r| r.strip_prefix('_')) {
            if best.map(|(j, _)| DYES[j].len() < d.len()).unwrap_or(true) {
                best = Some((i, rest));
            }
        }
    }
    best
}

pub fn dye(i: usize) -> C {
    rgb(DYE_RGB[i % 16])
}
pub fn wool(i: usize) -> C {
    rgb(WOOL[i % 16])
}
pub fn concrete(i: usize) -> C {
    rgb(CONCRETE[i % 16])
}
pub fn terracotta(i: usize) -> C {
    rgb(TERRACOTTA[i % 16])
}

/// Essences de bois (1.16.5) : planches, écorce, cœur (dessus des bûches), accent d'écorce.
#[derive(Clone, Copy, Debug)]
pub struct Wood {
    pub name: &'static str,
    pub planks: C,
    pub bark: C,
    pub inner: C,
    pub accent: C,
    /// Tiges du Nether (crimson/warped) : « stem » / « hyphae » au lieu de « log » / « wood ».
    pub nether: bool,
}

pub const WOODS: [Wood; 8] = [
    Wood { name: "oak", planks: rgb(0xA4834E), bark: rgb(0x6B5433), inner: rgb(0xB08D57), accent: rgb(0x4C3B22), nether: false },
    Wood { name: "spruce", planks: rgb(0x735532), bark: rgb(0x3D2913), inner: rgb(0x80603A), accent: rgb(0x2A1C0C), nether: false },
    Wood { name: "birch", planks: rgb(0xC4B27C), bark: rgb(0xD9D7CF), inner: rgb(0xD0BE85), accent: rgb(0x2E2B26), nether: false },
    Wood { name: "jungle", planks: rgb(0xA0734F), bark: rgb(0x574419), inner: rgb(0xAB7E57), accent: rgb(0x3B2E0E), nether: false },
    Wood { name: "acacia", planks: rgb(0xAA5B32), bark: rgb(0x67605A), inner: rgb(0xB5633A), accent: rgb(0x4A4540), nether: false },
    Wood { name: "dark_oak", planks: rgb(0x432B14), bark: rgb(0x3D2E1A), inner: rgb(0x4F3419), accent: rgb(0x261B0E), nether: false },
    Wood { name: "crimson", planks: rgb(0x683145), bark: rgb(0x5C1A20), inner: rgb(0x7A3A52), accent: rgb(0xD43C2E), nether: true },
    Wood { name: "warped", planks: rgb(0x2B6963), bark: rgb(0x3A3A4F), inner: rgb(0x35776F), accent: rgb(0x16B8A6), nether: true },
];

/// Sépare un préfixe d'essence : "dark_oak_planks" -> (dark_oak, "planks").
pub fn split_wood(name: &str) -> Option<(Wood, &str)> {
    let mut best: Option<(Wood, &str)> = None;
    for w in WOODS {
        if let Some(rest) = name.strip_prefix(w.name).and_then(|r| r.strip_prefix('_')) {
            if best.map(|(b, _)| b.name.len() < w.name.len()).unwrap_or(true) {
                best = Some((w, rest));
            }
        }
    }
    best
}

pub fn wood(name: &str) -> Option<Wood> {
    WOODS.iter().copied().find(|w| w.name == name)
}

/// Matériaux d'outils/armures : couleur de base et couleur sombre.
pub fn tool_material(name: &str) -> Option<(C, C)> {
    Some(match name {
        "wooden" => (rgb(0xA4834E), rgb(0x5A4122)),
        "stone" => (rgb(0x8C8C8C), rgb(0x4E4E4E)),
        "iron" => (rgb(0xD8D8D8), rgb(0x6F6F6F)),
        "golden" | "gold" => (rgb(0xF4D23C), rgb(0xA0700E)),
        "diamond" => (rgb(0x5CEAD8), rgb(0x1A7F7A)),
        "netherite" => (rgb(0x5A5257), rgb(0x2A2427)),
        "leather" => (rgb(0xA0643A), rgb(0x5E3A1E)),
        "chainmail" => (rgb(0xA8A8B0), rgb(0x4C4C55)),
        "turtle" => (rgb(0x4FA34A), rgb(0x245226)),
        _ => return None,
    })
}

/// Couleur des minerais (taches) et de leurs blocs.
pub fn ore_color(name: &str) -> Option<C> {
    Some(match name {
        "coal" => rgb(0x2B2B2B),
        "iron" => rgb(0xD9B28F),
        "gold" | "nether_gold" => rgb(0xFCE14B),
        "diamond" => rgb(0x5DECF5),
        "emerald" => rgb(0x17DD62),
        "lapis" => rgb(0x2346C0),
        "redstone" => rgb(0xE01010),
        "nether_quartz" | "quartz" => rgb(0xEDE6DC),
        _ => return None,
    })
}

/// Couleurs de base des matériaux « simples » (pierres, terres, etc.).
pub fn material(name: &str) -> Option<C> {
    Some(rgb(match name {
        "stone" => 0x7D7D7D,
        "cobblestone" => 0x7A7A7A,
        "andesite" => 0x88888A,
        "diorite" => 0xBCBCBD,
        "granite" => 0x956755,
        "blackstone" => 0x2D262C,
        "basalt" => 0x505056,
        "end_stone" => 0xDBDE9E,
        "netherrack" => 0x6E2E2E,
        "sandstone" => 0xD8CB9B,
        "red_sandstone" => 0xB5611F,
        "sand" => 0xDBCFA3,
        "red_sand" => 0xBE6621,
        "gravel" => 0x837F7E,
        "dirt" => 0x866043,
        "coarse_dirt" => 0x77553B,
        "clay" => 0xA0A6B3,
        "soul_sand" => 0x513E33,
        "soul_soil" => 0x4B392E,
        "obsidian" => 0x140F1F,
        "crying_obsidian" => 0x20103C,
        "bedrock" => 0x565656,
        "purpur" => 0xA97DA9,
        "prismarine" => 0x639C97,
        "dark_prismarine" => 0x335B4B,
        "quartz" => 0xEBE5DE,
        "nether_bricks" => 0x2C151A,
        "red_nether_bricks" => 0x450709,
        "bricks" => 0x966153,
        "snow" => 0xF6FBFB,
        "ice" => 0x91B7FD,
        "packed_ice" => 0x8DB4FA,
        "blue_ice" => 0x74A7FD,
        "magma" => 0x8E3F1F,
        "terracotta" => 0x985E43,
        "netherite" => 0x433E40,
        "ancient_debris" => 0x5F3F38,
        "bone" => 0xE5E1CF,
        "honey" => 0xF7B530,
        "slime" => 0x6FC05B,
        "hay" => 0xA68826,
        "mycelium" => 0x6F6265,
        "podzol" => 0x5B3F18,
        "nether_wart" => 0x720202,
        "warped_wart" => 0x167779,
        "shroomlight" => 0xF0924A,
        "glowstone" => 0xAB8354,
        "sea_lantern" => 0xACC7BE,
        "sponge" => 0xC3C04A,
        "wet_sponge" => 0xABB546,
        "melon" => 0x6F911E,
        "pumpkin" => 0xC67618,
        "cactus" => 0x58822A,
        "mushroom_stem" => 0xCBC4B9,
        "red_mushroom" => 0xC42B2B,
        "brown_mushroom" => 0x956F51,
        "smooth_stone" => 0x9E9E9E,
        "iron" => 0xDCDCDC,
        "gold" => 0xF6D23C,
        "diamond" => 0x62E3DA,
        "emerald" => 0x2ACB57,
        "lapis" => 0x1F43A8,
        "redstone" => 0xAA1A0C,
        "coal" => 0x1E1E1E,
        "copper" => 0xC06C50,
        _ => return None,
    }))
}

/// Couleurs de pétales/cœurs des fleurs 1.16.5.
pub fn flower(name: &str) -> Option<(C, C)> {
    Some(match name {
        "dandelion" => (rgb(0xF4D81E), rgb(0xD89A12)),
        "poppy" => (rgb(0xD5261C), rgb(0x2A1A10)),
        "blue_orchid" => (rgb(0x2AA8E8), rgb(0x8ADCF8)),
        "allium" => (rgb(0xB766E8), rgb(0xE0A8F8)),
        "azure_bluet" => (rgb(0xE8ECF0), rgb(0xF2D640)),
        "red_tulip" => (rgb(0xDE3020), rgb(0x8C1810)),
        "orange_tulip" => (rgb(0xF07A1E), rgb(0xB0500E)),
        "white_tulip" => (rgb(0xF0F2EE), rgb(0xC8D0C8)),
        "pink_tulip" => (rgb(0xF2A6C8), rgb(0xC87098)),
        "oxeye_daisy" => (rgb(0xF2F2EC), rgb(0xF2C820)),
        "cornflower" => (rgb(0x4A6CE8), rgb(0x2A40A8)),
        "lily_of_the_valley" => (rgb(0xF6F6F0), rgb(0xD8E8D0)),
        "wither_rose" => (rgb(0x2A2622), rgb(0x141210)),
        "rose_bush" => (rgb(0xD02A22), rgb(0x8A1410)),
        "peony" => (rgb(0xE6A8E0), rgb(0xC078C0)),
        "lilac" => (rgb(0xC898DC), rgb(0x9A6AB4)),
        "sunflower" => (rgb(0xF6D21E), rgb(0x6A4416)),
        "crimson_fungus" => (rgb(0xC0262A), rgb(0xF0A040)),
        "warped_fungus" => (rgb(0x16A094), rgb(0xF08030)),
        "red_mushroom" => (rgb(0xD02A22), rgb(0xF4ECE4)),
        "brown_mushroom" => (rgb(0x9A7052), rgb(0xC8A080)),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn split_prefixes() {
        assert_eq!(split_dye("light_blue_wool"), Some((3, "wool")));
        assert_eq!(split_dye("blue_wool"), Some((11, "wool")));
        assert_eq!(split_dye("light_gray_stained_glass_pane_top"), Some((8, "stained_glass_pane_top")));
        assert_eq!(split_dye("stone"), None);
        let (w, r) = split_wood("dark_oak_log_top").unwrap();
        assert_eq!((w.name, r), ("dark_oak", "log_top"));
        let (w, r) = split_wood("oak_planks").unwrap();
        assert_eq!((w.name, r), ("oak", "planks"));
    }
}
