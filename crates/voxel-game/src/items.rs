//! Outils, vitesse de minage et dégâts d'attaque (valeurs vanilla 1.16.5 `ItemTier` / `ToolItem`).
use voxel_core::{registry, BlockStateId, ItemStack};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolKind {
    Pickaxe,
    Axe,
    Shovel,
    Hoe,
    Sword,
    Shears,
}

/// Matériau d'outil (`ItemTier`) : (niveau de récolte, efficacité, bonus de dégâts).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tier {
    Wood,
    Stone,
    Iron,
    Diamond,
    Gold,
    Netherite,
}

impl Tier {
    pub fn efficiency(self) -> f32 {
        match self {
            Tier::Wood => 2.0,
            Tier::Stone => 4.0,
            Tier::Iron => 6.0,
            Tier::Diamond => 8.0,
            Tier::Gold => 12.0,
            Tier::Netherite => 9.0,
        }
    }
    fn index(self) -> usize {
        match self {
            Tier::Wood => 0,
            Tier::Gold => 1,
            Tier::Stone => 2,
            Tier::Iron => 3,
            Tier::Diamond => 4,
            Tier::Netherite => 5,
        }
    }
}

/// Type et matériau d'outil d'un objet.
pub fn tool_of(item: u16) -> Option<(ToolKind, Option<Tier>)> {
    let def = registry().item(item)?;
    let n = def.name.as_str();
    if n == "shears" {
        return Some((ToolKind::Shears, None));
    }
    let (tier_s, kind_s) = n.rsplit_once('_')?;
    let kind = match kind_s {
        "pickaxe" => ToolKind::Pickaxe,
        "axe" => ToolKind::Axe,
        "shovel" => ToolKind::Shovel,
        "hoe" => ToolKind::Hoe,
        "sword" => ToolKind::Sword,
        _ => return None,
    };
    let tier = match tier_s {
        "wooden" => Tier::Wood,
        "stone" => Tier::Stone,
        "iron" => Tier::Iron,
        "diamond" => Tier::Diamond,
        "golden" => Tier::Gold,
        "netherite" => Tier::Netherite,
        _ => return None,
    };
    Some((kind, Some(tier)))
}

/// Matériau de minage vanilla 1.16.5 d'un bloc : `materials.json`/`blocks.json` de minecraft-data
/// corrigés là où ils divergent du jeu (dalles en bois et plaques du Nether classées « rock »,
/// podzol/terre stérile/feuilles classés « plant », blocs de pierre sans matériau...).
pub fn vanilla_material<'a>(n: &str, data: Option<&'a str>) -> Option<&'a str> {
    const ROCK: &[&str] = &[
        "purpur_block",
        "purpur_pillar",
        "magma_block",
        "red_nether_bricks",
        "bone_block",
        "observer",
        "chiseled_polished_blackstone",
        "piston",
        "sticky_piston",
        "piston_head",
        "blue_ice",
    ];
    let wooden = crate::block_info::is_wood_type(n) && !n.ends_with("_nylium") && !n.ends_with("_fungus") && !n.ends_with("_roots");
    if wooden && !n.ends_with("_sapling") && !n.ends_with("_leaves") && !n.ends_with("_button") {
        return Some("wood");
    }
    if ROCK.contains(&n) || n.ends_with("shulker_box") {
        return Some("rock");
    }
    match n {
        "coarse_dirt" | "podzol" => return Some("dirt"),
        "ladder" | "scaffolding" => return Some("wood"),
        "beetroots" | "sweet_berry_bush" | "chorus_plant" | "chorus_flower" => return Some("plant"),
        "cactus" | "seagrass" | "tall_seagrass" | "nether_sprouts" | "bamboo_sapling" => return None,
        _ => {}
    }
    if n.ends_with("_leaves") {
        return Some("leaves");
    }
    if n.starts_with("potted_") {
        return None;
    }
    data
}

/// Le bloc exige-t-il un outil (`AbstractBlock.Properties.setRequiresTool`) ? minecraft-data marque à tort
/// les dalles en bois et les plaques de pression du Nether comme « pioche requise ».
fn requires_tool(n: &str) -> bool {
    let wooden = crate::block_info::is_wood_type(n) && !n.ends_with("_nylium");
    !wooden
}

/// Multiplicateur de vitesse de l'objet tenu sur un bloc (`ItemStack.getDestroySpeed`, 1.16.5) :
/// `PickaxeItem` (matériaux ROCK/IRON/ANVIL + liste), `AxeItem` (WOOD/NETHER_WOOD/PLANTS/TALL_PLANTS/BAMBOO/GOURD
/// + échelles, échafaudages, boutons en bois), `ShovelItem`/`HoeItem` (listes), `SwordItem`, `ShearsItem`.
pub fn destroy_speed(held: &ItemStack, state: BlockStateId) -> f32 {
    if held.is_empty() {
        return 1.0;
    }
    let r = registry();
    let b = r.block_of(state);
    let n = b.name.as_str();
    let mat = vanilla_material(n, b.material.as_deref());
    if held.name() == "shears" {
        if n == "cobweb" || n.ends_with("_leaves") {
            return 15.0;
        }
        if n.ends_with("_wool") {
            return 5.0;
        }
        return 1.0;
    }
    let Some((kind, tier)) = tool_of(held.item) else { return 1.0 };
    let eff = tier.map(Tier::efficiency).unwrap_or(1.0);
    let effective = match kind {
        ToolKind::Sword => {
            if n == "cobweb" {
                return 15.0;
            }
            // Matériaux PLANTS, TALL_PLANTS, CORAL, GOURD et tag `leaves` : 1.5.
            return if matches!(mat, Some("plant") | Some("leaves")) { 1.5 } else { 1.0 };
        }
        ToolKind::Shears => return 1.0,
        ToolKind::Pickaxe => {
            mat == Some("rock") || matches!(n, "rail" | "powered_rail" | "detector_rail" | "activator_rail" | "ice" | "packed_ice")
        }
        ToolKind::Axe => matches!(mat, Some("wood") | Some("plant")) || (n.ends_with("_button") && crate::block_info::is_wood_type(n)),
        ToolKind::Shovel => mat == Some("dirt"),
        ToolKind::Hoe => {
            matches!(
                n,
                "nether_wart_block"
                    | "warped_wart_block"
                    | "hay_block"
                    | "dried_kelp_block"
                    | "target"
                    | "shroomlight"
                    | "sponge"
                    | "wet_sponge"
            ) || n.ends_with("_leaves")
        }
    };
    if effective {
        eff
    } else {
        1.0
    }
}

/// Le bloc lâche-t-il ses objets avec cet outil (`PlayerEntity.func_234569_d_`) ?
pub fn can_harvest(held: &ItemStack, state: BlockStateId) -> bool {
    let b = registry().block_of(state);
    if !requires_tool(&b.name) {
        return true;
    }
    match &b.harvest_tools {
        None => true,
        // `harvestTools: {}` (shroomlight, cible...) : aucun outil requis.
        Some(tools) => tools.is_empty() || (!held.is_empty() && tools.contains(&held.item)),
    }
}

/// Contexte de minage (effets du joueur).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct DigContext {
    pub on_ground: bool,
    /// Yeux sous l'eau.
    pub in_water: bool,
    /// Casque avec Aqua Affinity.
    pub aqua_affinity: bool,
    /// Niveau de Célérité (0 = aucun).
    pub haste: u8,
    /// Niveau de Fatigue (0 = aucun).
    pub mining_fatigue: u8,
}

/// Vitesse de minage du joueur (`PlayerEntity.getDigSpeed`).
pub fn dig_speed(held: &ItemStack, state: BlockStateId, ctx: &DigContext) -> f32 {
    let mut f = destroy_speed(held, state);
    if f > 1.0 {
        let eff = held.enchantment_level("efficiency") as f32;
        if eff > 0.0 {
            f += eff * eff + 1.0;
        }
    }
    if ctx.haste > 0 {
        f *= 1.0 + ctx.haste as f32 * 0.2;
    }
    if ctx.mining_fatigue > 0 {
        f *= match ctx.mining_fatigue {
            1 => 0.3,
            2 => 0.09,
            3 => 0.0027,
            _ => 8.1e-4,
        };
    }
    if ctx.in_water && !ctx.aqua_affinity {
        f /= 5.0;
    }
    if !ctx.on_ground {
        f /= 5.0;
    }
    f
}

/// Progression de casse par tick (`AbstractBlock.getPlayerRelativeBlockHardness`).
/// >= 1 : instantané. 0 : incassable. Le bloc casse quand la somme atteint 1.
pub fn break_progress_per_tick(held: &ItemStack, state: BlockStateId, ctx: &DigContext) -> f32 {
    let b = registry().block_of(state);
    let hardness = b.hardness;
    if hardness < 0.0 || !b.diggable {
        return 0.0;
    }
    if hardness == 0.0 {
        return 1.0;
    }
    // `BambooBlock.getPlayerRelativeBlockHardness` : l'épée casse le bambou instantanément.
    if b.name == "bamboo" && matches!(tool_of(held.item), Some((ToolKind::Sword, _))) {
        return 1.0;
    }
    let div = if can_harvest(held, state) { 30.0 } else { 100.0 };
    dig_speed(held, state, ctx) / hardness / div
}

/// Nombre de ticks pour casser le bloc (None = incassable).
pub fn break_ticks(held: &ItemStack, state: BlockStateId, ctx: &DigContext) -> Option<u32> {
    let p = break_progress_per_tick(held, state, ctx);
    if p <= 0.0 {
        return None;
    }
    if p >= 1.0 {
        return Some(0);
    }
    Some((1.0 / p).ceil() as u32)
}

/// Dégâts d'attaque (attribut, poing = 1) et vitesse d'attaque (attaques/s, poing = 4).
pub fn attack_stats(held: &ItemStack) -> (f32, f32) {
    let Some((kind, tier)) = tool_of(held.item) else {
        if held.name() == "trident" {
            return (9.0, 1.1);
        }
        return (1.0, 4.0);
    };
    let Some(t) = tier else { return (1.0, 4.0) };
    let i = t.index(); // wood, gold, stone, iron, diamond, netherite
    match kind {
        ToolKind::Sword => ([4.0, 4.0, 5.0, 6.0, 7.0, 8.0][i], 1.6),
        ToolKind::Axe => ([7.0, 7.0, 9.0, 9.0, 9.0, 10.0][i], [0.8, 1.0, 0.8, 0.9, 1.0, 1.0][i]),
        ToolKind::Pickaxe => ([2.0, 2.0, 3.0, 4.0, 5.0, 6.0][i], 1.2),
        ToolKind::Shovel => ([2.5, 2.5, 3.5, 4.5, 5.5, 6.5][i], 1.0),
        ToolKind::Hoe => (1.0, [1.0, 1.0, 2.0, 3.0, 4.0, 4.0][i]),
        ToolKind::Shears => (1.0, 4.0),
    }
}

/// Emplacement d'équipement : 0 pieds, 1 jambes, 2 torse, 3 tête (index vanilla `EquipmentSlotType`).
pub fn armor_slot_of(item: u16) -> Option<usize> {
    let n = registry().item(item)?.name.as_str();
    if n.ends_with("_helmet") || n == "carved_pumpkin" || n.ends_with("_head") || n.ends_with("_skull") {
        Some(3)
    } else if n.ends_with("_chestplate") || n == "elytra" {
        Some(2)
    } else if n.ends_with("_leggings") {
        Some(1)
    } else if n.ends_with("_boots") {
        Some(0)
    } else {
        None
    }
}

/// Points d'armure (`ArmorItem` 1.16.5) : (protection, robustesse).
pub fn armor_points(item: u16) -> (f32, f32) {
    let Some(def) = registry().item(item) else { return (0.0, 0.0) };
    let n = def.name.as_str();
    let (mat, piece) = match n.rsplit_once('_') {
        Some(x) => x,
        None => return (0.0, 0.0),
    };
    let idx = match piece {
        "boots" => 0,
        "leggings" => 1,
        "chestplate" => 2,
        "helmet" => 3,
        _ => return (0.0, 0.0),
    };
    let (pts, tough): ([f32; 4], f32) = match mat {
        "leather" => ([1.0, 2.0, 3.0, 1.0], 0.0),
        "chainmail" => ([1.0, 4.0, 5.0, 2.0], 0.0),
        "iron" => ([2.0, 5.0, 6.0, 2.0], 0.0),
        "golden" => ([1.0, 3.0, 5.0, 2.0], 0.0),
        "diamond" => ([3.0, 6.0, 8.0, 3.0], 2.0),
        "netherite" => ([3.0, 6.0, 8.0, 3.0], 3.0),
        "turtle" => ([0.0, 0.0, 0.0, 2.0], 0.0),
        _ => return (0.0, 0.0),
    };
    (pts[idx], tough)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn st(n: &str) -> BlockStateId {
        registry().default_state(n)
    }

    #[test]
    fn vanilla_break_times() {
        let ground = DigContext { on_ground: true, ..Default::default() };
        let hand = ItemStack::EMPTY;
        // Pierre à la main : 1.5 * 5 = 7.5 s = 150 ticks ; pioche en bois : 1.5*1.5/2 = 1.125 s = 23 ticks.
        assert_eq!(break_ticks(&hand, st("stone"), &ground), Some(150));
        assert_eq!(break_ticks(&ItemStack::of("wooden_pickaxe", 1), st("stone"), &ground), Some(23));
        assert_eq!(break_ticks(&ItemStack::of("diamond_pickaxe", 1), st("stone"), &ground), Some(6));
        // Terre à la main : 0.5*1.5 = 0.75 s = 15 ticks ; bûche : 2*1.5 = 3 s = 60 ticks.
        assert_eq!(break_ticks(&hand, st("dirt"), &ground), Some(15));
        assert_eq!(break_ticks(&hand, st("oak_log"), &ground), Some(60));
        assert_eq!(break_ticks(&ItemStack::of("stone_axe", 1), st("oak_log"), &ground), Some(15));
        // Instantané / incassable.
        assert_eq!(break_ticks(&hand, st("torch"), &ground), Some(0));
        assert_eq!(break_ticks(&hand, st("bedrock"), &ground), None);
        // En l'air : x5 ; dans l'eau sans aqua affinity : x5.
        let air = DigContext::default();
        assert_eq!(break_ticks(&hand, st("dirt"), &air), Some(75));
        let water = DigContext { on_ground: true, in_water: true, ..Default::default() };
        assert_eq!(break_ticks(&hand, st("dirt"), &water), Some(75));
        // Récolte : fer avec pioche en bois = non récoltable.
        assert!(!can_harvest(&ItemStack::of("wooden_pickaxe", 1), st("iron_ore")));
        assert!(can_harvest(&ItemStack::of("stone_pickaxe", 1), st("iron_ore")));
        assert!(can_harvest(&hand, st("dirt")));
        assert_eq!(destroy_speed(&ItemStack::of("shears", 1), st("oak_leaves")), 15.0);
    }

    /// `getDestroySpeed` 1.16.5 là où minecraft-data diverge (matériaux faux ou absents).
    #[test]
    fn vanilla_tool_effectiveness() {
        let it = |n: &str| ItemStack::of(n, 1);
        // Feuilles : hache inefficace (matériau LEAVES), houe efficace, épée 1.5, cisailles 15.
        assert_eq!(destroy_speed(&it("iron_axe"), st("oak_leaves")), 1.0);
        assert_eq!(destroy_speed(&it("iron_hoe"), st("oak_leaves")), 6.0);
        assert_eq!(destroy_speed(&it("iron_sword"), st("oak_leaves")), 1.5);
        // Podzol / terre stérile : pelle (liste de ShovelItem), pas la hache.
        assert_eq!(destroy_speed(&it("iron_shovel"), st("podzol")), 6.0);
        assert_eq!(destroy_speed(&it("iron_axe"), st("coarse_dirt")), 1.0);
        // Blocs de pierre sans matériau dans minecraft-data : pioche efficace.
        for n in ["purpur_block", "magma_block", "bone_block", "observer", "red_nether_bricks", "shulker_box", "piston"] {
            assert_eq!(destroy_speed(&it("diamond_pickaxe"), st(n)), 8.0, "{n}");
        }
        // Dalles en bois (« rock » dans minecraft-data) : hache, et récoltables à la main.
        assert_eq!(destroy_speed(&it("iron_axe"), st("acacia_slab")), 6.0);
        assert_eq!(destroy_speed(&it("iron_pickaxe"), st("acacia_slab")), 1.0);
        assert!(can_harvest(&ItemStack::EMPTY, st("acacia_slab")));
        assert!(can_harvest(&ItemStack::EMPTY, st("crimson_pressure_plate")));
        assert!(can_harvest(&ItemStack::EMPTY, st("shroomlight")));
        assert!(!can_harvest(&ItemStack::EMPTY, st("purpur_block")));
        // Houe (1.16) : foin, éponge, blocs de verrues. Hache : échelle, boutons en bois.
        assert_eq!(destroy_speed(&it("golden_hoe"), st("hay_block")), 12.0);
        assert_eq!(destroy_speed(&it("stone_axe"), st("ladder")), 4.0);
        assert_eq!(destroy_speed(&it("stone_axe"), st("oak_button")), 4.0);
        assert_eq!(destroy_speed(&it("stone_axe"), st("stone_button")), 1.0);
        // Citrouille (GOURD) : hache et épée.
        assert_eq!(destroy_speed(&it("wooden_axe"), st("pumpkin")), 2.0);
        assert_eq!(destroy_speed(&it("wooden_sword"), st("pumpkin")), 1.5);
        // Bambou : instantané à l'épée.
        let ground = DigContext { on_ground: true, ..Default::default() };
        assert_eq!(break_ticks(&it("wooden_sword"), st("bamboo"), &ground), Some(0));
        // Diamant sur purpur : 1.5 / 8 * 30 -> 6 ticks (45 avant correction).
        assert_eq!(break_ticks(&it("diamond_pickaxe"), st("purpur_block"), &ground), Some(6));
        // Célérité II et Fatigue I.
        let haste = DigContext { on_ground: true, haste: 2, ..Default::default() };
        assert_eq!(break_ticks(&it("stone_pickaxe"), st("stone"), &haste), Some(9));
        let fatigue = DigContext { on_ground: true, mining_fatigue: 1, ..Default::default() };
        assert_eq!(break_ticks(&it("stone_pickaxe"), st("stone"), &fatigue), Some(38));
    }

    #[test]
    fn attack_values() {
        assert_eq!(attack_stats(&ItemStack::EMPTY), (1.0, 4.0));
        assert_eq!(attack_stats(&ItemStack::of("diamond_sword", 1)), (7.0, 1.6));
        assert_eq!(attack_stats(&ItemStack::of("iron_axe", 1)), (9.0, 0.9));
        assert_eq!(armor_slot_of(registry().item_id("iron_helmet")), Some(3));
        assert_eq!(armor_points(registry().item_id("diamond_chestplate")), (8.0, 2.0));
    }
}
