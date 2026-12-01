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

/// Multiplicateur de vitesse de l'objet tenu sur un bloc (`ItemStack.getDestroySpeed`).
pub fn destroy_speed(held: &ItemStack, state: BlockStateId) -> f32 {
    if held.is_empty() {
        return 1.0;
    }
    let r = registry();
    let b = r.block_of(state);
    let n = b.name.as_str();
    if held.name() == "shears" {
        // ShearsItem 1.16.5 (minecraft-data donne 6/4.8 : corrigé).
        if n == "cobweb" || n.ends_with("_leaves") {
            return 15.0;
        }
        if n.ends_with("_wool") {
            return 5.0;
        }
        return 1.0;
    }
    if let Some((ToolKind::Sword, _)) = tool_of(held.item) {
        if n == "cobweb" {
            return 15.0;
        }
    }
    let Some(mat) = b.material.as_deref() else { return 1.0 };
    r.tool_speeds.get(mat).and_then(|m| m.get(&held.item)).copied().unwrap_or(1.0)
}

/// Le bloc lâche-t-il ses objets avec cet outil (`canHarvestBlock`) ?
pub fn can_harvest(held: &ItemStack, state: BlockStateId) -> bool {
    match &registry().block_of(state).harvest_tools {
        None => true,
        Some(tools) => !held.is_empty() && tools.contains(&held.item),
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

    #[test]
    fn attack_values() {
        assert_eq!(attack_stats(&ItemStack::EMPTY), (1.0, 4.0));
        assert_eq!(attack_stats(&ItemStack::of("diamond_sword", 1)), (7.0, 1.6));
        assert_eq!(attack_stats(&ItemStack::of("iron_axe", 1)), (9.0, 0.9));
        assert_eq!(armor_slot_of(registry().item_id("iron_helmet")), Some(3));
        assert_eq!(armor_points(registry().item_id("diamond_chestplate")), (8.0, 2.0));
    }
}
