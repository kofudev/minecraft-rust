//! Enclume (vanilla 1.16.5) : `RepairContainer.updateRepairOutput` / `onTake`.
//!
//! Renommage : le texte vient de `C2S::RenameItem` (35 caractères max). Règles vanilla : +1 niveau,
//! nom vide = retrait du nom personnalisé (+1 s'il y en avait un), renommage seul plafonné à 39 et
//! sans hausse du coût de réparation.

use voxel_core::item::Enchantment;
use voxel_core::registry::registry;
use voxel_core::{BlockPos, BlockStateId, ItemStack};

use crate::enchanting::{can_apply_anvil, compatible};

/// Résultat de l'enclume pour (gauche, droite).
#[derive(Clone, Debug, PartialEq)]
pub struct AnvilResult {
    pub output: ItemStack,
    /// `maximumCost` (propriété de fenêtre 0) ; 0 = rien à afficher.
    pub cost: i32,
    /// Matériaux consommés dans le slot droit (réparation) ; 0 = tout le slot.
    pub material: u8,
}

impl AnvilResult {
    fn none(cost: i32) -> Self {
        Self { output: ItemStack::EMPTY, cost, material: 0 }
    }
}

/// `Item.getIsRepairable`.
pub fn is_repair_material(tool: &str, material: &str) -> bool {
    let prefix = tool.split('_').next().unwrap_or("");
    match tool {
        "elytra" => return material == "phantom_membrane",
        "turtle_helmet" => return material == "scute",
        "shield" => return material.ends_with("_planks"),
        _ => {}
    }
    let is_gear = ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe", "_helmet", "_chestplate", "_leggings", "_boots"]
        .iter()
        .any(|s| tool.ends_with(s));
    if !is_gear {
        return false;
    }
    match prefix {
        "wooden" => material.ends_with("_planks"),
        "stone" => matches!(material, "cobblestone" | "blackstone"),
        "iron" | "chainmail" => material == "iron_ingot",
        "golden" => material == "gold_ingot",
        "diamond" => material == "diamond",
        "netherite" => material == "netherite_ingot",
        "leather" => material == "leather",
        _ => false,
    }
}

/// Enchantements d'une pile (livre : stockés).
pub fn get_enchantments(s: &ItemStack) -> Vec<Enchantment> {
    match &s.tag {
        Some(t) if s.name() == "enchanted_book" => t.stored_enchantments.clone(),
        Some(t) => t.enchantments.clone(),
        None => Vec::new(),
    }
}

pub fn set_enchantments(s: &mut ItemStack, list: Vec<Enchantment>) {
    let book = s.name() == "enchanted_book";
    let mut tag = s.tag.take().map(|b| *b).unwrap_or_default();
    if book {
        tag.stored_enchantments = list;
    } else {
        tag.enchantments = list;
    }
    s.tag = Some(Box::new(tag));
}

fn rarity_cost(weight: u32) -> i32 {
    match weight {
        10.. => 1,
        5..=9 => 2,
        2..=4 => 4,
        _ => 8,
    }
}

/// Nettoie le texte reçu (`RepairContainer.setItemName` : pas de contrôle ni de §, 35 caractères max).
/// `None` = refusé (trop long), la valeur précédente est conservée comme en vanilla.
pub fn sanitize_name(name: &str) -> Option<String> {
    let n: String = name.chars().take(1024).filter(|c| !c.is_control() && *c != '§').collect();
    (n.chars().count() <= 35).then_some(n)
}

/// `RepairContainer.updateRepairOutput`. `name` = texte du champ de renommage.
pub fn compute(left: &ItemStack, right: &ItemStack, creative: bool, name: &str) -> AnvilResult {
    if left.is_empty() {
        return AnvilResult::none(0);
    }
    let reg = registry();
    let mut out = left.clone();
    let mut map = get_enchantments(&out);
    let left_rc = left.tag.as_ref().map(|t| t.repair_cost).unwrap_or(0) as i32;
    let right_rc = right.tag.as_ref().map(|t| t.repair_cost).unwrap_or(0) as i32;
    let mut base = left_rc + if right.is_empty() { 0 } else { right_rc };
    let mut cost = 0i32;
    let mut material = 0u8;
    if !right.is_empty() {
        let book = right.name() == "enchanted_book" && !get_enchantments(right).is_empty();
        if out.is_damageable() && is_repair_material(left.name(), right.name()) {
            let quarter = (out.max_damage() / 4) as i32;
            let mut l2 = (out.damage as i32).min(quarter);
            if l2 <= 0 {
                return AnvilResult::none(0);
            }
            let mut used = 0usize;
            while l2 > 0 && used < right.count as usize {
                out.damage = (out.damage as i32 - l2).max(0) as u16;
                cost += 1;
                l2 = (out.damage as i32).min(quarter);
                used += 1;
            }
            material = used as u8;
        } else {
            if !book && (out.item != right.item || !out.is_damageable()) {
                return AnvilResult::none(0);
            }
            if out.is_damageable() && !book {
                let l = left.max_damage() as i32 - left.damage as i32;
                let i1 = right.max_damage() as i32 - right.damage as i32;
                let j1 = i1 + out.max_damage() as i32 * 12 / 100;
                let l1 = (out.max_damage() as i32 - (l + j1)).max(0);
                if l1 < out.damage as i32 {
                    out.damage = l1 as u16;
                    cost += 2;
                }
            }
            let mut any_ok = false;
            let mut any_bad = false;
            for e1 in get_enchantments(right) {
                let Some(d1) = reg.enchantment(e1.id) else { continue };
                let cur = map.iter().find(|m| m.id == e1.id).map(|m| m.level).unwrap_or(0);
                let mut lvl = if cur == e1.level { e1.level + 1 } else { e1.level.max(cur) };
                let mut ok = can_apply_anvil(d1, left);
                if creative || left.name() == "enchanted_book" {
                    ok = true;
                }
                for m in &map {
                    if m.id != e1.id {
                        if let Some(dm) = reg.enchantment(m.id) {
                            if !compatible(d1, dm) {
                                ok = false;
                                cost += 1;
                            }
                        }
                    }
                }
                if !ok {
                    any_bad = true;
                } else {
                    any_ok = true;
                    lvl = lvl.min(d1.max_level);
                    match map.iter_mut().find(|m| m.id == e1.id) {
                        Some(m) => m.level = lvl,
                        None => map.push(Enchantment { id: e1.id, level: lvl }),
                    }
                    let mut k3 = rarity_cost(d1.weight);
                    if book {
                        k3 = (k3 / 2).max(1);
                    }
                    cost += k3 * lvl as i32;
                    if left.count > 1 {
                        cost = 40;
                    }
                }
            }
            if any_bad && !any_ok {
                return AnvilResult::none(0);
            }
        }
    }
    // Renommage : +1 ; nom vide = retrait du nom personnalisé.
    let mut rename = 0;
    if name.trim().is_empty() {
        if left.tag.as_ref().is_some_and(|t| t.display_name.is_some()) {
            rename = 1;
            cost += 1;
            if let Some(t) = &mut out.tag {
                t.display_name = None;
            }
        }
    } else if name != left.display_name() {
        rename = 1;
        cost += 1;
        out.tag.get_or_insert_with(Default::default).display_name = Some(name.to_string());
    }
    base += cost;
    let mut max_cost = base;
    if cost <= 0 {
        return AnvilResult::none(max_cost);
    }
    // Renommage seul : plafonné à 39 (jamais « trop cher »).
    if rename == cost && max_cost >= 40 {
        max_cost = 39;
    }
    if max_cost >= 40 && !creative {
        return AnvilResult::none(max_cost);
    }
    let mut rc = out.tag.as_ref().map(|t| t.repair_cost).unwrap_or(0);
    if !right.is_empty() && rc < right_rc as u32 {
        rc = right_rc as u32;
    }
    if rename != cost || rename == 0 {
        rc = rc.saturating_mul(2).saturating_add(1).min(1 << 16); // `getNewRepairCost` : 2n + 1
    }
    set_enchantments(&mut out, map);
    if let Some(t) = &mut out.tag {
        t.repair_cost = rc;
    }
    AnvilResult { output: out, cost: max_cost, material }
}

/// Peut-on retirer le résultat ? (`canTakeStack`).
pub fn can_take(res: &AnvilResult, player_level: u32, creative: bool) -> bool {
    !res.output.is_empty() && res.cost > 0 && (creative || player_level as i32 >= res.cost)
}

/// Consomme les entrées après retrait du résultat (`onTake`).
pub fn consume_inputs(left: &mut ItemStack, right: &mut ItemStack, material: u8) {
    *left = ItemStack::EMPTY;
    if material > 0 && !right.is_empty() && right.count > material {
        right.shrink(material);
    } else {
        *right = ItemStack::EMPTY;
    }
}

/// `AnvilBlock.damage` : anvil → chipped → damaged → détruite (`None`).
pub fn damaged_state(state: BlockStateId) -> Option<BlockStateId> {
    let reg = registry();
    let next = match reg.block_of(state).name.as_str() {
        "anvil" => "chipped_anvil",
        "chipped_anvil" => "damaged_anvil",
        _ => return None,
    };
    let facing = reg.prop(state, "facing").unwrap_or("north").to_string();
    let base = reg.default_state(next);
    Some(reg.set_prop(base, "facing", &facing))
}

pub fn is_anvil(name: &str) -> bool {
    matches!(name, "anvil" | "chipped_anvil" | "damaged_anvil")
}

#[allow(dead_code)]
fn _unused(_: BlockPos) {}

#[cfg(test)]
mod tests {
    use super::*;

    fn ench(name: &str, level: u8) -> Enchantment {
        Enchantment { id: registry().enchantment_by_name(name).unwrap().id, level }
    }
    fn with(mut s: ItemStack, list: Vec<Enchantment>, rc: u32) -> ItemStack {
        set_enchantments(&mut s, list);
        s.tag.as_mut().unwrap().repair_cost = rc;
        s
    }
    fn book(list: Vec<Enchantment>) -> ItemStack {
        with(ItemStack::of("enchanted_book", 1), list, 0)
    }

    #[test]
    fn repair_with_material() {
        let mut pick = ItemStack::of("iron_pickaxe", 1);
        pick.damage = 200; // max 250 : 1/4 = 62
        let r = compute(&pick, &ItemStack::of("iron_ingot", 4), false, "");
        assert!(!r.output.is_empty());
        assert_eq!(r.material, 4);
        assert_eq!(r.output.damage, 0); // 200 -> 138 -> 76 -> 14 -> 0
        assert_eq!(r.cost, 4);
        assert_eq!(r.output.tag.as_ref().unwrap().repair_cost, 1);
        // Mauvais matériau : refusé.
        assert!(compute(&pick, &ItemStack::of("diamond", 1), false, "").output.is_empty());
    }

    #[test]
    fn combine_and_cost() {
        let a = with(ItemStack::of("diamond_sword", 1), vec![ench("sharpness", 3)], 0);
        let b = book(vec![ench("sharpness", 3)]);
        let r = compute(&a, &b, false, "");
        assert_eq!(get_enchantments(&r.output), vec![ench("sharpness", 4)]);
        // sharpness : poids 10 → 1 ; livre : max(1, 0) = 1 ; 1 × 4 = 4
        assert_eq!(r.cost, 4);
        assert_eq!(r.output.tag.as_ref().unwrap().repair_cost, 1);
        // Deux livres : niveaux max respectés.
        let r = compute(&book(vec![ench("unbreaking", 3)]), &book(vec![ench("unbreaking", 3)]), false, "");
        assert_eq!(get_enchantments(&r.output)[0].level, 3);
    }

    #[test]
    fn incompatible_is_refused() {
        let a = with(ItemStack::of("diamond_sword", 1), vec![ench("sharpness", 1)], 0);
        assert!(compute(&a, &book(vec![ench("smite", 2)]), false, "").output.is_empty());
        // Enchantement inapplicable (efficacité sur épée) : refusé.
        assert!(compute(&ItemStack::of("diamond_sword", 1), &book(vec![ench("efficiency", 2)]), false, "").output.is_empty());
    }

    #[test]
    fn too_expensive_in_survival() {
        let a = with(ItemStack::of("diamond_sword", 1), vec![ench("sharpness", 1)], 35);
        let b = book(vec![ench("sharpness", 5)]);
        let r = compute(&a, &b, false, "");
        assert!(r.cost >= 40 && r.output.is_empty());
        let rc = compute(&a, &b, true, "");
        assert!(!rc.output.is_empty());
        assert!(can_take(&rc, 0, true));
        assert!(!can_take(&compute(&ItemStack::of("diamond_sword", 1), &book(vec![ench("sharpness", 2)]), false, ""), 0, false));
    }

    #[test]
    fn anvil_damage_chain() {
        let reg = registry();
        let s = reg.default_state("anvil");
        let c = damaged_state(s).unwrap();
        assert_eq!(reg.block_of(c).name, "chipped_anvil");
        let d = damaged_state(c).unwrap();
        assert_eq!(reg.block_of(d).name, "damaged_anvil");
        assert!(damaged_state(d).is_none());
    }

    #[test]
    fn rename_costs_one_level_and_keeps_repair_cost() {
        let sword = ItemStack::of("iron_sword", 1);
        let r = compute(&sword, &ItemStack::EMPTY, false, "Excalibur");
        assert_eq!(r.cost, 1);
        let t = r.output.tag.as_ref().unwrap();
        assert_eq!(t.display_name.as_deref(), Some("Excalibur"));
        assert_eq!(t.repair_cost, 0, "renommage seul : pas de hausse du coût de réparation");
        // Même nom que l'objet : rien à faire.
        assert!(compute(&sword, &ItemStack::EMPTY, false, &sword.display_name()).output.is_empty());
        assert!(compute(&sword, &ItemStack::EMPTY, false, "").output.is_empty());
        // Nom vide : retrait du nom personnalisé (+1).
        let named = r.output.clone();
        let c = compute(&named, &ItemStack::EMPTY, false, "");
        assert_eq!(c.cost, 1);
        assert_eq!(c.output.tag.as_ref().unwrap().display_name, None);
        // Nom inchangé : rien.
        assert!(compute(&named, &ItemStack::EMPTY, false, "Excalibur").output.is_empty());
    }

    #[test]
    fn rename_only_is_capped_at_39() {
        let mut a = ItemStack::of("iron_sword", 1);
        a.tag.get_or_insert_with(Default::default).repair_cost = 63;
        let r = compute(&a, &ItemStack::EMPTY, false, "Nom");
        assert_eq!(r.cost, 39);
        assert!(!r.output.is_empty(), "renommage seul jamais « trop cher »");
        // Réparation + renommage : 63 + 1 + coût >= 40 => refusé en survie.
        let mut pick = ItemStack::of("iron_pickaxe", 1);
        pick.damage = 200;
        pick.tag.get_or_insert_with(Default::default).repair_cost = 63;
        assert!(compute(&pick, &ItemStack::of("iron_ingot", 4), false, "X").output.is_empty());
    }

    #[test]
    fn rename_name_validation() {
        assert_eq!(sanitize_name("a§b\n").as_deref(), Some("ab"));
        assert!(sanitize_name(&"x".repeat(36)).is_none());
        assert!(sanitize_name(&"x".repeat(35)).is_some());
    }
}
