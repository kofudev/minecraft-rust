//! Registry vanilla 1.16.5 chargé depuis les données minecraft-data embarquées.
//!
//! Les identifiants (blocs, états, items, biomes, entités) sont les identifiants
//! numériques vanilla 1.16.5. Voir `data/mc1165/PROVENANCE.md`.

use crate::aabb::Aabb;
use rustc_hash::FxHashMap;
use serde::Deserialize;
use serde_json::Value;
use std::sync::OnceLock;

pub type BlockStateId = u16;
pub type BlockId = u16;
pub type ItemId = u16;
pub type BiomeId = u8;
pub type EntityTypeId = u16;

/// État d'air (id 0).
pub const AIR: BlockStateId = 0;

static BLOCKS_JSON: &str = include_str!("../data/mc1165/blocks.json");
static ITEMS_JSON: &str = include_str!("../data/mc1165/items.json");
static RECIPES_JSON: &str = include_str!("../data/mc1165/recipes.json");
static BIOMES_JSON: &str = include_str!("../data/mc1165/biomes.json");
static ENTITIES_JSON: &str = include_str!("../data/mc1165/entities.json");
static MATERIALS_JSON: &str = include_str!("../data/mc1165/materials.json");
static TINTS_JSON: &str = include_str!("../data/mc1165/tints.json");
static BLOCK_LOOT_JSON: &str = include_str!("../data/mc1165/blockLoot.json");
static ENTITY_LOOT_JSON: &str = include_str!("../data/mc1165/entityLoot.json");
static SHAPES_JSON: &str = include_str!("../data/mc1165/blockCollisionShapes.json");
/// Noms français originaux (`identifiant<TAB>nom`), affichés à la place des noms anglais des données 1.16.5.
static NOMS_FR: &str = include_str!("../data/noms_fr.tsv");

fn french_names() -> FxHashMap<&'static str, &'static str> {
    NOMS_FR.lines().filter(|l| !l.starts_with('#')).filter_map(|l| l.split_once('\t')).collect()
}
static FOODS_JSON: &str = include_str!("../data/mc1165/foods.json");
static EFFECTS_JSON: &str = include_str!("../data/mc1165/effects.json");
static ENCHANTMENTS_JSON: &str = include_str!("../data/mc1165/enchantments.json");

#[derive(Clone, Debug)]
pub struct PropertyDef {
    pub name: String,
    pub values: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct BlockDef {
    pub id: BlockId,
    /// Nom sans namespace, ex. "oak_stairs".
    pub name: String,
    pub display_name: String,
    /// Dureté ; négative = incassable (bedrock, portails...).
    pub hardness: f32,
    pub resistance: f32,
    pub diggable: bool,
    /// Drapeau `transparent` de minecraft-data (ne bloque pas la vue/lumière entièrement).
    pub transparent: bool,
    pub filter_light: u8,
    pub emit_light: u8,
    /// `boundingBox == "block"` (collision non vide).
    pub solid_bounding_box: bool,
    pub stack_size: u8,
    /// Matériau de minage (clé de `materials.json`), ex. "rock", "wood", "dirt".
    pub material: Option<String>,
    pub min_state: BlockStateId,
    pub max_state: BlockStateId,
    pub default_state: BlockStateId,
    /// Propriétés dans l'ordre d'encodage (la première est la plus significative).
    pub properties: Vec<PropertyDef>,
    pub drops: Vec<ItemId>,
    /// Outils permettant la récolte (None = n'importe quoi / main).
    pub harvest_tools: Option<Vec<ItemId>>,
}

impl BlockDef {
    pub fn state_count(&self) -> usize {
        (self.max_state - self.min_state) as usize + 1
    }
    pub fn property_index(&self, name: &str) -> Option<usize> {
        self.properties.iter().position(|p| p.name == name)
    }
}

#[derive(Clone, Debug)]
pub struct ItemDef {
    pub id: ItemId,
    pub name: String,
    pub display_name: String,
    pub stack_size: u8,
    pub max_durability: Option<u16>,
    pub enchant_categories: Vec<String>,
    pub repair_with: Vec<String>,
}

#[derive(Clone, Copy, Debug)]
pub struct FoodDef {
    pub food_points: u8,
    pub saturation: f32,
}

#[derive(Clone, Debug)]
pub struct BiomeDef {
    pub id: BiomeId,
    pub name: String,
    pub display_name: String,
    pub category: String,
    pub temperature: f32,
    pub rainfall: f32,
    pub precipitation: String,
    pub depth: f32,
    pub dimension: String,
    /// Couleurs de teinte (0xRRGGBB) issues de tints.json.
    pub grass_color: u32,
    pub foliage_color: u32,
    pub water_color: u32,
}

#[derive(Clone, Debug)]
pub struct EntityTypeDef {
    pub id: EntityTypeId,
    pub name: String,
    pub display_name: String,
    pub width: f32,
    pub height: f32,
    /// "mob", "object", "player", "living", "projectile", ...
    pub kind: String,
    /// "Hostile mobs", "Passive mobs", ...
    pub category: String,
}

#[derive(Clone, Debug)]
pub struct EnchantmentDef {
    pub id: u16,
    pub name: String,
    pub display_name: String,
    pub max_level: u8,
    pub category: String,
    pub weight: u32,
    pub treasure_only: bool,
    pub curse: bool,
    pub exclude: Vec<String>,
}

#[derive(Clone, Debug)]
pub struct EffectDef {
    pub id: u16,
    pub name: String,
    pub display_name: String,
    pub good: bool,
}

/// Recette de fabrication (minecraft-data, variantes de tags déjà développées).
#[derive(Clone, Debug, PartialEq)]
pub enum RecipeShape {
    /// Motif en lignes (row-major), `None` = case vide.
    Shaped {
        width: u8,
        height: u8,
        pattern: Vec<Option<ItemId>>,
    },
    Shapeless {
        ingredients: Vec<ItemId>,
    },
}

#[derive(Clone, Debug, PartialEq)]
pub struct CraftingRecipe {
    pub result: ItemId,
    pub count: u8,
    pub shape: RecipeShape,
}

/// Entrée de loot simplifiée (minecraft-data ; à corriger côté gameplay si inexacte).
#[derive(Clone, Debug)]
pub struct LootDrop {
    pub item: ItemId,
    pub chance: f32,
    pub min: u8,
    pub max: u8,
    pub block_age: Option<u8>,
    pub silk_touch: Option<bool>,
    pub player_kill: bool,
}

/// Données précalculées par état de bloc.
#[derive(Clone, Copy, Debug, Default)]
pub struct StateInfo {
    pub block: BlockId,
    /// Index dans `Registry::shapes`.
    pub shape: u16,
    pub emit_light: u8,
    /// Atténuation de la lumière (0, 1 ou 15) selon la règle vanilla.
    pub opacity: u8,
    pub flags: u8,
}

pub mod flags {
    pub const AIR: u8 = 1;
    /// Forme de collision = cube complet.
    pub const FULL_CUBE: u8 = 2;
    /// Cube plein opaque (« solid render ») : cache les faces voisines, bloque la lumière.
    pub const OPAQUE: u8 = 4;
    /// Contient un fluide (eau/lave/waterlogged).
    pub const FLUID: u8 = 8;
    pub const WATER: u8 = 16;
    pub const LAVA: u8 = 32;
    /// Peut être remplacé par un placement (air, herbe haute, eau, neige fine...).
    pub const REPLACEABLE: u8 = 64;
}

pub struct Registry {
    pub blocks: Vec<BlockDef>,
    pub items: Vec<Option<ItemDef>>,
    pub biomes: Vec<Option<BiomeDef>>,
    pub entities: Vec<EntityTypeDef>,
    pub enchantments: Vec<EnchantmentDef>,
    pub effects: Vec<EffectDef>,
    pub states: Vec<StateInfo>,
    /// Table des formes de collision (coordonnées locales 0..1).
    pub shapes: Vec<Vec<Aabb>>,
    pub recipes: Vec<CraftingRecipe>,
    pub foods: FxHashMap<ItemId, FoodDef>,
    /// matériau -> (item outil -> multiplicateur de vitesse).
    pub tool_speeds: FxHashMap<String, FxHashMap<ItemId, f32>>,
    pub block_loot: FxHashMap<BlockId, Vec<LootDrop>>,
    pub entity_loot: FxHashMap<String, Vec<LootDrop>>,
    /// Couleurs constantes (feuilles de bouleau/sapin, nénuphar).
    pub constant_tints: FxHashMap<BlockId, u32>,
    /// Couleur redstone par puissance 0..15.
    pub redstone_tints: [u32; 16],
    block_names: FxHashMap<String, BlockId>,
    item_names: FxHashMap<String, ItemId>,
    biome_names: FxHashMap<String, BiomeId>,
    entity_names: FxHashMap<String, EntityTypeId>,
    block_item: Vec<ItemId>,
    item_block: Vec<Option<BlockId>>,
    hash: u64,
}

static REGISTRY: OnceLock<Registry> = OnceLock::new();

/// Accès global au registry (chargé une seule fois, thread-safe).
pub fn registry() -> &'static Registry {
    REGISTRY.get_or_init(|| Registry::load().expect("registry 1.16.5 embarqué invalide"))
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawBlock {
    id: u16,
    display_name: String,
    name: String,
    hardness: Option<f32>,
    min_state_id: u16,
    max_state_id: u16,
    #[serde(default)]
    states: Vec<RawProp>,
    #[serde(default)]
    drops: Vec<u16>,
    diggable: bool,
    transparent: bool,
    filter_light: u8,
    emit_light: u8,
    bounding_box: String,
    stack_size: u8,
    default_state: u16,
    resistance: f32,
    material: Option<String>,
    harvest_tools: Option<FxHashMap<String, bool>>,
}

#[derive(Deserialize)]
struct RawProp {
    name: String,
    #[serde(rename = "type")]
    kind: String,
    num_values: usize,
    values: Option<Vec<String>>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawItem {
    id: u16,
    display_name: String,
    name: String,
    stack_size: u8,
    max_durability: Option<u16>,
    #[serde(default)]
    enchant_categories: Vec<String>,
    #[serde(default)]
    repair_with: Vec<String>,
}

fn s(v: &Value, k: &str) -> String {
    v.get(k).and_then(|x| x.as_str()).unwrap_or_default().to_string()
}
fn f(v: &Value, k: &str) -> f32 {
    v.get(k).and_then(|x| x.as_f64()).unwrap_or(0.0) as f32
}

fn tint_map(v: &Value) -> (FxHashMap<String, u32>, u32) {
    let mut m = FxHashMap::default();
    if let Some(arr) = v.get("data").and_then(|d| d.as_array()) {
        for e in arr {
            let color = e.get("color").and_then(|c| c.as_i64()).unwrap_or(0) as u32;
            if let Some(keys) = e.get("keys").and_then(|k| k.as_array()) {
                for k in keys {
                    if let Some(k) = k.as_str() {
                        m.insert(k.to_string(), color);
                    } else if let Some(k) = k.as_i64() {
                        m.insert(k.to_string(), color);
                    }
                }
            }
        }
    }
    let def = v.get("default").and_then(|d| d.as_i64()).unwrap_or(0) as u32;
    (m, def)
}

impl Registry {
    fn load() -> Result<Registry, serde_json::Error> {
        // --- Blocs ---
        let fr = french_names();
        let raw_blocks: Vec<RawBlock> = serde_json::from_str(BLOCKS_JSON)?;
        let mut blocks = Vec::with_capacity(raw_blocks.len());
        for rb in raw_blocks {
            let properties = rb
                .states
                .into_iter()
                .map(|p| {
                    let values = match (p.values, p.kind.as_str()) {
                        (Some(v), _) => v,
                        (None, "bool") => vec!["true".into(), "false".into()],
                        (None, _) => (0..p.num_values).map(|i| i.to_string()).collect(),
                    };
                    PropertyDef { name: p.name, values }
                })
                .collect();
            blocks.push(BlockDef {
                id: rb.id,
                display_name: fr.get(rb.name.as_str()).map(|s| s.to_string()).unwrap_or(rb.display_name),
                name: rb.name,
                hardness: rb.hardness.unwrap_or(-1.0),
                resistance: rb.resistance,
                diggable: rb.diggable,
                transparent: rb.transparent,
                filter_light: rb.filter_light,
                emit_light: rb.emit_light,
                solid_bounding_box: rb.bounding_box == "block",
                stack_size: rb.stack_size,
                material: rb.material,
                min_state: rb.min_state_id,
                max_state: rb.max_state_id,
                default_state: rb.default_state,
                properties,
                drops: rb.drops,
                harvest_tools: rb.harvest_tools.map(|m| m.into_iter().filter(|(_, v)| *v).filter_map(|(k, _)| k.parse().ok()).collect()),
            });
        }
        blocks.sort_by_key(|b| b.id);
        let block_names: FxHashMap<String, BlockId> = blocks.iter().map(|b| (b.name.clone(), b.id)).collect();
        let state_count = blocks.iter().map(|b| b.max_state as usize + 1).max().unwrap_or(1);

        // --- Formes de collision ---
        let shapes_v: Value = serde_json::from_str(SHAPES_JSON)?;
        let mut shapes: Vec<Vec<Aabb>> = Vec::new();
        let mut shape_ids: FxHashMap<String, u16> = FxHashMap::default();
        if let Some(obj) = shapes_v.get("shapes").and_then(|x| x.as_object()) {
            let mut keys: Vec<(u32, &Value)> = obj.iter().filter_map(|(k, v)| k.parse().ok().map(|n| (n, v))).collect();
            keys.sort_by_key(|k| k.0);
            for (k, v) in keys {
                let boxes = v
                    .as_array()
                    .map(|a| {
                        a.iter()
                            .filter_map(|b| {
                                let c: Vec<f64> = b.as_array()?.iter().filter_map(|x| x.as_f64()).collect();
                                (c.len() == 6).then(|| Aabb::from_coords(c[0], c[1], c[2], c[3], c[4], c[5]))
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                shape_ids.insert(k.to_string(), shapes.len() as u16);
                shapes.push(boxes);
            }
        }
        let empty_shape = shape_ids.get("0").copied().unwrap_or(0);
        let full_shape = shape_ids.get("1").copied().unwrap_or(0);

        let mut states = vec![StateInfo::default(); state_count];
        let block_shapes = shapes_v.get("blocks").cloned().unwrap_or(Value::Null);
        for b in &blocks {
            let n = b.state_count();
            let per_state: Vec<u16> = match block_shapes.get(&b.name) {
                Some(Value::Number(x)) => vec![shape_ids.get(&x.to_string()).copied().unwrap_or(empty_shape); n],
                Some(Value::Array(a)) => (0..n)
                    .map(|i| a.get(i).map(|x| shape_ids.get(&x.to_string()).copied().unwrap_or(empty_shape)).unwrap_or(empty_shape))
                    .collect(),
                _ => vec![if b.solid_bounding_box { full_shape } else { empty_shape }; n],
            };
            for (i, &shape) in per_state.iter().enumerate().take(n) {
                let sid = b.min_state as usize + i;
                states[sid].block = b.id;
                states[sid].shape = shape;
            }
        }

        // --- Items ---
        let raw_items: Vec<RawItem> = serde_json::from_str(ITEMS_JSON)?;
        let max_item = raw_items.iter().map(|i| i.id as usize).max().unwrap_or(0);
        let mut items: Vec<Option<ItemDef>> = vec![None; max_item + 1];
        for ri in raw_items {
            let id = ri.id as usize;
            items[id] = Some(ItemDef {
                id: ri.id,
                display_name: fr.get(ri.name.as_str()).map(|s| s.to_string()).unwrap_or(ri.display_name),
                name: ri.name,
                stack_size: ri.stack_size,
                max_durability: ri.max_durability,
                enchant_categories: ri.enchant_categories,
                repair_with: ri.repair_with,
            });
        }
        let item_names: FxHashMap<String, ItemId> = items.iter().flatten().map(|i| (i.name.clone(), i.id)).collect();

        // --- Correspondance bloc <-> item ---
        let mut block_item = vec![0 as ItemId; blocks.len()];
        let mut item_block: Vec<Option<BlockId>> = vec![None; items.len()];
        const BLOCK_ITEM_OVERRIDES: &[(&str, &str)] = &[
            ("wall_torch", "torch"),
            ("soul_wall_torch", "soul_torch"),
            ("redstone_wall_torch", "redstone_torch"),
            ("redstone_wire", "redstone"),
            ("tripwire", "string"),
            ("wheat", "wheat_seeds"),
            ("carrots", "carrot"),
            ("potatoes", "potato"),
            ("beetroots", "beetroot_seeds"),
            ("pumpkin_stem", "pumpkin_seeds"),
            ("attached_pumpkin_stem", "pumpkin_seeds"),
            ("melon_stem", "melon_seeds"),
            ("attached_melon_stem", "melon_seeds"),
            ("cocoa", "cocoa_beans"),
            ("sweet_berry_bush", "sweet_berries"),
            ("kelp_plant", "kelp"),
            ("tall_seagrass", "seagrass"),
            ("bamboo_sapling", "bamboo"),
            ("water", "water_bucket"),
            ("lava", "lava_bucket"),
            ("weeping_vines_plant", "weeping_vines"),
            ("twisting_vines_plant", "twisting_vines"),
            ("frosted_ice", "ice"),
        ];
        for b in &blocks {
            let mut target = b.name.clone();
            if let Some((_, it)) = BLOCK_ITEM_OVERRIDES.iter().find(|(bn, _)| *bn == b.name) {
                target = (*it).to_string();
            } else if let Some(stripped) = b.name.strip_suffix("_wall_sign") {
                target = format!("{stripped}_sign");
            } else if let Some(stripped) = b.name.strip_suffix("_wall_banner") {
                target = format!("{stripped}_banner");
            } else if let Some(stripped) = b.name.strip_suffix("_wall_head") {
                target = format!("{stripped}_head");
            } else if let Some(stripped) = b.name.strip_suffix("_wall_skull") {
                target = format!("{stripped}_skull");
            } else if let Some(stripped) = b.name.strip_suffix("_wall_fan") {
                target = format!("{stripped}_fan");
            } else if let Some(stripped) = b.name.strip_prefix("potted_") {
                let _ = stripped;
                target = "flower_pot".into();
            }
            if let Some(&iid) = item_names.get(&target) {
                block_item[b.id as usize] = iid;
                // Seul le bloc « principal » (même nom) est associé à l'item pour le placement.
                if item_block[iid as usize].is_none() || target == b.name {
                    item_block[iid as usize] = Some(b.id);
                }
            }
        }
        // Les items placés via logique spéciale ne doivent pas pointer vers des variantes murales.
        for (bn, it) in BLOCK_ITEM_OVERRIDES {
            if let (Some(&iid), Some(&bid)) = (item_names.get(*it), block_names.get(*bn)) {
                if (bn.contains("wall")
                    || *bn == "frosted_ice"
                    || bn.starts_with("attached_")
                    || bn.ends_with("_plant")
                    || *bn == "tall_seagrass")
                    && item_block[iid as usize] == Some(bid)
                {
                    item_block[iid as usize] = None;
                }
            }
        }
        for (iid, ib) in item_block.iter_mut().enumerate() {
            if ib.is_none() {
                if let Some(Some(def)) = items.get(iid) {
                    if let Some(&bid) = block_names.get(&def.name) {
                        *ib = Some(bid);
                    }
                }
            }
        }
        // Items « seeds » etc. -> bloc planté.
        for (it, bn) in [
            ("wheat_seeds", "wheat"),
            ("carrot", "carrots"),
            ("potato", "potatoes"),
            ("beetroot_seeds", "beetroots"),
            ("pumpkin_seeds", "pumpkin_stem"),
            ("melon_seeds", "melon_stem"),
            ("redstone", "redstone_wire"),
            ("string", "tripwire"),
            ("sweet_berries", "sweet_berry_bush"),
            ("cocoa_beans", "cocoa"),
        ] {
            if let (Some(&iid), Some(&bid)) = (item_names.get(it), block_names.get(bn)) {
                item_block[iid as usize] = Some(bid);
            }
        }

        // --- Propriétés par état : lumière, opacité, drapeaux ---
        let glass_like = |n: &str| n == "glass" || n.ends_with("_stained_glass") || n == "tinted_glass";
        for b in &blocks {
            let lit_idx = b.property_index("lit");
            let wl_idx = b.property_index("waterlogged");
            let is_water = b.name == "water"
                || b.name == "bubble_column"
                || b.name == "kelp"
                || b.name == "kelp_plant"
                || b.name == "seagrass"
                || b.name == "tall_seagrass";
            let is_lava = b.name == "lava";
            for sid in b.min_state..=b.max_state {
                let off = (sid - b.min_state) as usize;
                let st = &mut states[sid as usize];
                let shape = &shapes[st.shape as usize];
                let full = shape.len() == 1 && shape[0] == Aabb::UNIT;
                let mut fl = 0u8;
                if b.name == "air" || b.name == "cave_air" || b.name == "void_air" {
                    fl |= flags::AIR | flags::REPLACEABLE;
                }
                if full {
                    fl |= flags::FULL_CUBE;
                }
                let waterlogged = wl_idx.map(|pi| prop_value_index(b, off, pi) == 0).unwrap_or(false);
                if is_water || waterlogged {
                    fl |= flags::FLUID | flags::WATER;
                }
                if is_lava {
                    fl |= flags::FLUID | flags::LAVA;
                }
                if b.name == "water" || b.name == "lava" {
                    fl |= flags::REPLACEABLE;
                }
                if matches!(
                    b.name.as_str(),
                    "grass"
                        | "fern"
                        | "dead_bush"
                        | "vine"
                        | "snow"
                        | "seagrass"
                        | "tall_seagrass"
                        | "tall_grass"
                        | "large_fern"
                        | "fire"
                        | "soul_fire"
                        | "structure_void"
                        | "crimson_roots"
                        | "warped_roots"
                        | "nether_sprouts"
                ) {
                    // Note : la neige n'est remplaçable qu'avec layers=1 (géré côté gameplay).
                    fl |= flags::REPLACEABLE;
                }
                let opaque = full && !b.transparent && fl & flags::FLUID == 0;
                if opaque {
                    fl |= flags::OPAQUE;
                }
                st.flags = fl;
                st.opacity = if opaque {
                    15
                } else if fl & flags::FLUID != 0 || b.name.ends_with("_leaves") || (full && !glass_like(&b.name)) {
                    1
                } else {
                    0
                };
                let mut emit = b.emit_light;
                if let Some(li) = lit_idx {
                    if prop_value_index(b, off, li) != 0 {
                        emit = 0; // lit=false
                    } else if emit == 0 {
                        emit = match b.name.as_str() {
                            "redstone_ore" => 9,
                            "redstone_torch" | "redstone_wall_torch" => 7,
                            "redstone_lamp" => 15,
                            "furnace" | "smoker" | "blast_furnace" => 13,
                            "campfire" => 15,
                            "soul_campfire" => 10,
                            _ => 0,
                        };
                    }
                }
                if b.name == "respawn_anchor" {
                    let charges = b.property_index("charges").map(|pi| prop_value_index(b, off, pi)).unwrap_or(0);
                    emit = [0, 3, 7, 11, 15][charges.min(4)];
                }
                if b.name == "sea_pickle" {
                    let pickles = b.property_index("pickles").map(|pi| prop_value_index(b, off, pi)).unwrap_or(0) as u8;
                    emit = if waterlogged { 6 + 3 * pickles } else { 0 };
                }
                st.emit_light = emit;
            }
        }

        // --- Biomes + teintes ---
        let tints: Value = serde_json::from_str(TINTS_JSON)?;
        let (grass_t, grass_def) = tint_map(&tints["grass"]);
        let (foliage_t, foliage_def) = tint_map(&tints["foliage"]);
        let (water_t, water_def) = tint_map(&tints["water"]);
        let (const_t, _) = tint_map(&tints["constant"]);
        let (red_t, _) = tint_map(&tints["redstone"]);
        let mut redstone_tints = [0u32; 16];
        for (i, c) in redstone_tints.iter_mut().enumerate() {
            *c = red_t.get(&i.to_string()).copied().unwrap_or(0x4b0000 + (i as u32 * 0x0b0000));
        }
        let constant_tints = const_t.iter().filter_map(|(k, c)| block_names.get(k).map(|b| (*b, *c))).collect();
        let raw_biomes: Vec<Value> = serde_json::from_str(BIOMES_JSON)?;
        let max_biome = raw_biomes.iter().filter_map(|b| b["id"].as_u64()).max().unwrap_or(0) as usize;
        let mut biomes: Vec<Option<BiomeDef>> = vec![None; max_biome + 1];
        for b in &raw_biomes {
            let id = b["id"].as_u64().unwrap_or(0) as usize;
            let name = s(b, "name");
            biomes[id] = Some(BiomeDef {
                id: id as BiomeId,
                grass_color: grass_t.get(&name).copied().unwrap_or(grass_def),
                foliage_color: foliage_t.get(&name).copied().unwrap_or(foliage_def),
                water_color: water_t.get(&name).copied().unwrap_or(water_def),
                display_name: s(b, "displayName"),
                category: s(b, "category"),
                temperature: f(b, "temperature"),
                rainfall: f(b, "rainfall"),
                precipitation: s(b, "precipitation"),
                depth: f(b, "depth"),
                dimension: s(b, "dimension"),
                name,
            });
        }
        let biome_names = biomes.iter().flatten().map(|b| (b.name.clone(), b.id)).collect();

        // --- Entités ---
        let raw_entities: Vec<Value> = serde_json::from_str(ENTITIES_JSON)?;
        let mut entities: Vec<EntityTypeDef> = raw_entities
            .iter()
            .map(|e| EntityTypeDef {
                id: e["id"].as_u64().unwrap_or(0) as u16,
                name: s(e, "name"),
                display_name: s(e, "displayName"),
                width: f(e, "width"),
                height: f(e, "height"),
                kind: s(e, "type"),
                category: s(e, "category"),
            })
            .collect();
        entities.sort_by_key(|e| e.id);
        let entity_names = entities.iter().map(|e| (e.name.clone(), e.id)).collect();

        // --- Enchantements / effets ---
        let raw_ench: Vec<Value> = serde_json::from_str(ENCHANTMENTS_JSON)?;
        let enchantments = raw_ench
            .iter()
            .map(|e| EnchantmentDef {
                id: e["id"].as_u64().unwrap_or(0) as u16,
                name: s(e, "name"),
                display_name: s(e, "displayName"),
                max_level: e["maxLevel"].as_u64().unwrap_or(1) as u8,
                category: s(e, "category"),
                weight: e["weight"].as_u64().unwrap_or(1) as u32,
                treasure_only: e["treasureOnly"].as_bool().unwrap_or(false),
                curse: e["curse"].as_bool().unwrap_or(false),
                exclude: e["exclude"]
                    .as_array()
                    .map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect())
                    .unwrap_or_default(),
            })
            .collect();
        let raw_eff: Vec<Value> = serde_json::from_str(EFFECTS_JSON)?;
        let effects = raw_eff
            .iter()
            .map(|e| EffectDef {
                id: e["id"].as_u64().unwrap_or(0) as u16,
                name: s(e, "name"),
                display_name: s(e, "displayName"),
                good: e["type"].as_str() == Some("good"),
            })
            .collect();

        // --- Nourriture ---
        let raw_foods: Vec<Value> = serde_json::from_str(FOODS_JSON)?;
        let foods = raw_foods
            .iter()
            .filter_map(|x| {
                let id = item_names.get(x["name"].as_str()?).copied()?;
                Some((id, FoodDef { food_points: x["foodPoints"].as_f64().unwrap_or(0.0) as u8, saturation: f(x, "saturation") }))
            })
            .collect();

        // --- Vitesses d'outils ---
        let mats: FxHashMap<String, FxHashMap<String, f32>> = serde_json::from_str(MATERIALS_JSON)?;
        let tool_speeds = mats
            .into_iter()
            .map(|(m, tools)| (m, tools.into_iter().filter_map(|(k, v)| k.parse().ok().map(|id: u16| (id, v))).collect()))
            .collect();

        // --- Recettes ---
        let raw_recipes: FxHashMap<String, Vec<Value>> = serde_json::from_str(RECIPES_JSON)?;
        let mut recipes = Vec::new();
        let mut keys: Vec<&String> = raw_recipes.keys().collect();
        keys.sort_by_key(|k| k.parse::<u32>().unwrap_or(0));
        for k in keys {
            for r in &raw_recipes[k] {
                let result = r["result"]["id"].as_u64().unwrap_or(0) as ItemId;
                let count = r["result"]["count"].as_u64().unwrap_or(1) as u8;
                let ing_id = |v: &Value| -> Option<ItemId> {
                    match v {
                        Value::Number(n) => n.as_u64().map(|x| x as ItemId),
                        Value::Object(o) => o.get("id").and_then(|x| x.as_u64()).map(|x| x as ItemId),
                        _ => None,
                    }
                };
                if let Some(rows) = r.get("inShape").and_then(|x| x.as_array()) {
                    let height = rows.len();
                    let width = rows.iter().map(|row| row.as_array().map(|a| a.len()).unwrap_or(0)).max().unwrap_or(0);
                    let mut pattern = vec![None; width * height];
                    for (y, row) in rows.iter().enumerate() {
                        if let Some(row) = row.as_array() {
                            for (x, cell) in row.iter().enumerate() {
                                pattern[y * width + x] = ing_id(cell).filter(|&i| i != 0);
                            }
                        }
                    }
                    if width > 0 && height > 0 && width <= 3 && height <= 3 {
                        recipes.push(CraftingRecipe {
                            result,
                            count,
                            shape: RecipeShape::Shaped { width: width as u8, height: height as u8, pattern },
                        });
                    }
                } else if let Some(ings) = r.get("ingredients").and_then(|x| x.as_array()) {
                    let ingredients: Vec<ItemId> = ings.iter().filter_map(ing_id).collect();
                    if !ingredients.is_empty() && ingredients.len() <= 9 {
                        recipes.push(CraftingRecipe { result, count, shape: RecipeShape::Shapeless { ingredients } });
                    }
                }
            }
        }

        // --- Loot ---
        let parse_drops = |arr: &Value, player_key: bool| -> Vec<LootDrop> {
            arr.as_array()
                .map(|a| {
                    a.iter()
                        .filter_map(|d| {
                            let item = *item_names.get(d["item"].as_str()?)?;
                            let range = d["stackSizeRange"].as_array();
                            let min = range.and_then(|r| r.first()).and_then(|x| x.as_i64()).unwrap_or(1).max(0) as u8;
                            let max = range.and_then(|r| r.get(1)).and_then(|x| x.as_i64()).unwrap_or(min as i64).max(min as i64) as u8;
                            Some(LootDrop {
                                item,
                                chance: d["dropChance"].as_f64().unwrap_or(1.0) as f32,
                                min,
                                max,
                                block_age: d["blockAge"].as_u64().map(|x| x as u8),
                                silk_touch: if d["silkTouch"].as_bool() == Some(true) {
                                    Some(true)
                                } else if d["noSilkTouch"].as_bool() == Some(true) {
                                    Some(false)
                                } else {
                                    None
                                },
                                player_kill: player_key && d["playerKill"].as_bool().unwrap_or(false),
                            })
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let raw_bl: Vec<Value> = serde_json::from_str(BLOCK_LOOT_JSON)?;
        let block_loot =
            raw_bl.iter().filter_map(|e| Some((*block_names.get(e["block"].as_str()?)?, parse_drops(&e["drops"], false)))).collect();
        let raw_el: Vec<Value> = serde_json::from_str(ENTITY_LOOT_JSON)?;
        let entity_loot = raw_el.iter().filter_map(|e| Some((e["entity"].as_str()?.to_string(), parse_drops(&e["drops"], true)))).collect();

        // --- Hash du registry (handshake réseau) ---
        let mut h: u64 = 0xcbf29ce484222325;
        let mut feed = |bytes: &[u8]| {
            for &b in bytes {
                h ^= b as u64;
                h = h.wrapping_mul(0x100000001b3);
            }
        };
        for b in &blocks {
            feed(b.name.as_bytes());
            feed(&b.min_state.to_le_bytes());
            feed(&b.max_state.to_le_bytes());
        }
        for i in items.iter().flatten() {
            feed(i.name.as_bytes());
            feed(&i.id.to_le_bytes());
        }

        Ok(Registry {
            blocks,
            items,
            biomes,
            entities,
            enchantments,
            effects,
            states,
            shapes,
            recipes,
            foods,
            tool_speeds,
            block_loot,
            entity_loot,
            constant_tints,
            redstone_tints,
            block_names,
            item_names,
            biome_names,
            entity_names,
            block_item,
            item_block,
            hash: h,
        })
    }

    /// Empreinte stable du registry (vérifiée au handshake).
    pub fn hash(&self) -> u64 {
        self.hash
    }
    pub fn state_count(&self) -> usize {
        self.states.len()
    }

    // ---------- Blocs ----------
    #[inline]
    pub fn block(&self, id: BlockId) -> &BlockDef {
        &self.blocks[id as usize]
    }
    pub fn block_by_name(&self, name: &str) -> Option<&BlockDef> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.block_names.get(name).map(|&id| &self.blocks[id as usize])
    }
    #[inline]
    pub fn block_of(&self, state: BlockStateId) -> &BlockDef {
        &self.blocks[self.states.get(state as usize).map(|s| s.block).unwrap_or(0) as usize]
    }
    #[inline]
    pub fn block_id_of(&self, state: BlockStateId) -> BlockId {
        self.states.get(state as usize).map(|s| s.block).unwrap_or(0)
    }
    #[inline]
    pub fn state_info(&self, state: BlockStateId) -> StateInfo {
        self.states.get(state as usize).copied().unwrap_or_default()
    }
    /// État par défaut d'un bloc nommé ; air si inconnu.
    pub fn default_state(&self, name: &str) -> BlockStateId {
        self.block_by_name(name).map(|b| b.default_state).unwrap_or(AIR)
    }
    #[inline]
    pub fn is_air(&self, state: BlockStateId) -> bool {
        self.state_info(state).flags & flags::AIR != 0
    }
    #[inline]
    pub fn is_opaque(&self, state: BlockStateId) -> bool {
        self.state_info(state).flags & flags::OPAQUE != 0
    }
    #[inline]
    pub fn is_full_cube(&self, state: BlockStateId) -> bool {
        self.state_info(state).flags & flags::FULL_CUBE != 0
    }
    #[inline]
    pub fn has_flag(&self, state: BlockStateId, flag: u8) -> bool {
        self.state_info(state).flags & flag != 0
    }
    #[inline]
    pub fn light_emission(&self, state: BlockStateId) -> u8 {
        self.state_info(state).emit_light
    }
    #[inline]
    pub fn light_opacity(&self, state: BlockStateId) -> u8 {
        self.state_info(state).opacity
    }
    /// Boîtes de collision locales (0..1) de l'état.
    #[inline]
    pub fn collision_shape(&self, state: BlockStateId) -> &[Aabb] {
        let si = self.state_info(state);
        self.shapes.get(si.shape as usize).map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Index de la valeur de la propriété `prop_idx` pour l'état.
    pub fn prop_value_index(&self, state: BlockStateId, prop_idx: usize) -> usize {
        let b = self.block_of(state);
        prop_value_index(b, (state - b.min_state) as usize, prop_idx)
    }
    /// Valeur textuelle d'une propriété, ex. `prop(s, "facing") == Some("north")`.
    pub fn prop(&self, state: BlockStateId, name: &str) -> Option<&str> {
        let b = self.block_of(state);
        let pi = b.property_index(name)?;
        let vi = prop_value_index(b, (state - b.min_state) as usize, pi);
        Some(b.properties[pi].values[vi].as_str())
    }
    pub fn prop_bool(&self, state: BlockStateId, name: &str) -> Option<bool> {
        self.prop(state, name).map(|v| v == "true")
    }
    pub fn prop_int(&self, state: BlockStateId, name: &str) -> Option<i32> {
        self.prop(state, name).and_then(|v| v.parse().ok())
    }
    /// Change une propriété ; None si la propriété ou la valeur n'existe pas.
    pub fn with_prop(&self, state: BlockStateId, name: &str, value: &str) -> Option<BlockStateId> {
        let b = self.block_of(state);
        let pi = b.property_index(name)?;
        let vi = b.properties[pi].values.iter().position(|v| v == value)?;
        let off = (state - b.min_state) as usize;
        let stride: usize = b.properties[pi + 1..].iter().map(|p| p.values.len()).product();
        let cur = (off / stride) % b.properties[pi].values.len();
        let new_off = off - cur * stride + vi * stride;
        Some(b.min_state + new_off as BlockStateId)
    }
    /// Variante de `with_prop` qui renvoie l'état inchangé si impossible.
    pub fn set_prop(&self, state: BlockStateId, name: &str, value: &str) -> BlockStateId {
        self.with_prop(state, name, value).unwrap_or(state)
    }
    /// État d'un bloc avec des propriétés (les autres à leur valeur par défaut).
    pub fn state_with(&self, block_name: &str, props: &[(&str, &str)]) -> Option<BlockStateId> {
        let b = self.block_by_name(block_name)?;
        let mut s = b.default_state;
        for (k, v) in props {
            s = self.with_prop(s, k, v)?;
        }
        Some(s)
    }
    /// Liste (nom, valeur) des propriétés de l'état.
    pub fn props_of(&self, state: BlockStateId) -> Vec<(&str, &str)> {
        let b = self.block_of(state);
        let off = (state - b.min_state) as usize;
        (0..b.properties.len())
            .map(|pi| (b.properties[pi].name.as_str(), b.properties[pi].values[prop_value_index(b, off, pi)].as_str()))
            .collect()
    }
    /// Représentation vanilla, ex. `minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]`.
    pub fn state_to_string(&self, state: BlockStateId) -> String {
        let b = self.block_of(state);
        let props = self.props_of(state);
        if props.is_empty() {
            return format!("minecraft:{}", b.name);
        }
        let inner: Vec<String> = props.iter().map(|(k, v)| format!("{k}={v}")).collect();
        format!("minecraft:{}[{}]", b.name, inner.join(","))
    }
    /// Analyse `nom[prop=val,...]`.
    pub fn parse_state(&self, s: &str) -> Option<BlockStateId> {
        let (name, rest) = match s.find('[') {
            Some(i) => (&s[..i], Some(s[i + 1..].trim_end_matches(']'))),
            None => (s, None),
        };
        let b = self.block_by_name(name.trim())?;
        let mut st = b.default_state;
        if let Some(rest) = rest {
            for kv in rest.split(',').filter(|x| !x.is_empty()) {
                let (k, v) = kv.split_once('=')?;
                st = self.with_prop(st, k.trim(), v.trim())?;
            }
        }
        Some(st)
    }

    // ---------- Items ----------
    #[inline]
    pub fn item(&self, id: ItemId) -> Option<&ItemDef> {
        self.items.get(id as usize).and_then(|x| x.as_ref())
    }
    pub fn item_by_name(&self, name: &str) -> Option<&ItemDef> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.item_names.get(name).and_then(|&id| self.item(id))
    }
    pub fn item_id(&self, name: &str) -> ItemId {
        self.item_by_name(name).map(|i| i.id).unwrap_or(0)
    }
    /// Item correspondant à un bloc (0 si aucun).
    pub fn block_to_item(&self, block: BlockId) -> ItemId {
        self.block_item.get(block as usize).copied().unwrap_or(0)
    }
    /// Bloc placé par un item (placement simple ; la logique fine est dans voxel-game).
    pub fn item_to_block(&self, item: ItemId) -> Option<BlockId> {
        self.item_block.get(item as usize).copied().flatten()
    }
    pub fn food(&self, item: ItemId) -> Option<FoodDef> {
        self.foods.get(&item).copied()
    }

    // ---------- Biomes ----------
    pub fn biome(&self, id: BiomeId) -> Option<&BiomeDef> {
        self.biomes.get(id as usize).and_then(|x| x.as_ref())
    }
    pub fn biome_by_name(&self, name: &str) -> Option<&BiomeDef> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.biome_names.get(name).and_then(|&id| self.biome(id))
    }
    pub fn biome_id(&self, name: &str) -> BiomeId {
        self.biome_by_name(name).map(|b| b.id).unwrap_or(1)
    }

    // ---------- Entités / enchantements ----------
    pub fn entity_type(&self, id: EntityTypeId) -> Option<&EntityTypeDef> {
        self.entities.iter().find(|e| e.id == id)
    }
    pub fn entity_by_name(&self, name: &str) -> Option<&EntityTypeDef> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.entity_names.get(name).and_then(|&id| self.entity_type(id))
    }
    pub fn enchantment_by_name(&self, name: &str) -> Option<&EnchantmentDef> {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.enchantments.iter().find(|e| e.name == name)
    }
    pub fn enchantment(&self, id: u16) -> Option<&EnchantmentDef> {
        self.enchantments.iter().find(|e| e.id == id)
    }
}

#[inline]
fn prop_value_index(b: &BlockDef, offset: usize, prop_idx: usize) -> usize {
    let stride: usize = b.properties[prop_idx + 1..].iter().map(|p| p.values.len()).product();
    (offset / stride) % b.properties[prop_idx].values.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_loads_vanilla_1165_ids() {
        let r = registry();
        assert_eq!(r.state_count(), 17112, "1.16.5 a 17112 états de blocs");
        assert_eq!(r.default_state("stone"), 1);
        assert_eq!(r.default_state("grass_block"), 9);
        assert_eq!(r.default_state("dirt"), 10);
        assert!(r.is_air(0));
        assert!(r.is_opaque(1));
        assert!(!r.is_opaque(r.default_state("glass")));
        assert_eq!(r.item_by_name("diamond_pickaxe").unwrap().max_durability, Some(1561));
    }

    #[test]
    fn state_properties_roundtrip() {
        let r = registry();
        let s = r.default_state("oak_stairs");
        assert_eq!(s, 1965);
        assert_eq!(r.prop(s, "facing"), Some("north"));
        assert_eq!(r.prop(s, "half"), Some("bottom"));
        assert_eq!(r.prop_bool(s, "waterlogged"), Some(false));
        let e = r.with_prop(s, "facing", "east").unwrap();
        assert_eq!(r.prop(e, "facing"), Some("east"));
        assert_eq!(r.prop(e, "half"), Some("bottom"));
        let txt = r.state_to_string(e);
        assert_eq!(r.parse_state(&txt), Some(e));
        assert_eq!(r.parse_state("minecraft:oak_log[axis=x]").map(|s| r.prop(s, "axis")), Some(Some("x")));
    }

    #[test]
    fn french_display_names() {
        let r = registry();
        let item = |n: &str| r.item(r.item_id(n)).unwrap().display_name.clone();
        assert_eq!(item("shield"), "Bouclier");
        assert_eq!(item("oak_stairs"), "Escalier en chêne");
        assert_eq!(r.block_by_name("chest").unwrap().display_name, "Coffre");
        // Chaque objet a un nom français (table complète, aucun repli anglais).
        let fr = french_names();
        let manquants: Vec<_> = r.items.iter().flatten().filter(|d| !fr.contains_key(d.name.as_str())).map(|d| d.name.clone()).collect();
        assert!(manquants.is_empty(), "objets sans nom français : {manquants:?}");
    }

    #[test]
    fn block_item_mapping() {
        let r = registry();
        let torch_item = r.item_id("torch");
        assert_eq!(r.block_to_item(r.block_by_name("wall_torch").unwrap().id), torch_item);
        assert_eq!(r.item_to_block(torch_item), Some(r.block_by_name("torch").unwrap().id));
        assert_eq!(r.item_to_block(r.item_id("wheat_seeds")), Some(r.block_by_name("wheat").unwrap().id));
        assert_eq!(r.item_to_block(r.item_id("stone")), Some(r.block_by_name("stone").unwrap().id));
        assert_eq!(r.item_to_block(r.item_id("diamond")), None);
    }

    #[test]
    fn light_and_shapes() {
        let r = registry();
        assert_eq!(r.light_emission(r.default_state("torch")), 14);
        assert_eq!(r.light_emission(r.default_state("glowstone")), 15);
        let furnace = r.default_state("furnace");
        assert_eq!(r.light_emission(furnace), 0);
        assert_eq!(r.light_emission(r.set_prop(furnace, "lit", "true")), 13);
        assert_eq!(r.light_opacity(r.default_state("oak_leaves")), 1);
        assert_eq!(r.light_opacity(r.default_state("water")), 1);
        assert_eq!(r.light_opacity(r.default_state("glass")), 0);
        assert_eq!(r.light_opacity(1), 15);
        let slab = r.state_with("oak_slab", &[("type", "bottom")]).unwrap();
        let shape = r.collision_shape(slab);
        assert_eq!(shape.len(), 1);
        assert!((shape[0].max.y - 0.5).abs() < 1e-9);
        assert!(r.collision_shape(r.default_state("grass")).is_empty());
        assert!(r.recipes.len() > 1000);
        assert!(r.biome_by_name("plains").is_some());
        assert_eq!(r.biome_by_name("swamp").unwrap().water_color, 6388580);
    }
}
