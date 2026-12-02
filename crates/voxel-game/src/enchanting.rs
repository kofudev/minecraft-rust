//! Table d'enchantement (vanilla 1.16.5) : coût, offres, application, bibliothèques.
//!
//! Algorithmes : `EnchantmentContainer`, `EnchantmentHelper.{calcItemStackEnchantability, buildEnchantmentList,
//! getEnchantmentDatas}`, `WeightedRandom`, avec `java.util.Random` reproduit à l'identique (LCG 48 bits).

use crate::rng::Rng;
use serde_json::Value;
use std::sync::OnceLock;
use voxel_core::item::{Enchantment, ItemTag};
use voxel_core::registry::{registry, EnchantmentDef};
use voxel_core::{BlockGetter, BlockPos, ItemStack};

/// `java.util.Random`.
#[derive(Clone, Debug)]
pub struct JavaRandom {
    seed: i64,
}

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        let mut r = Self { seed: 0 };
        r.set_seed(seed);
        r
    }
    pub fn set_seed(&mut self, seed: i64) {
        self.seed = (seed ^ 0x5DEECE66D) & ((1 << 48) - 1);
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.seed = (self.seed.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.seed >> (48 - bits)) as i32
    }
    pub fn next_int(&mut self) -> i32 {
        self.next(32)
    }
    /// `nextInt(bound)` (bound > 0).
    pub fn next_int_bound(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if bound & (bound - 1) == 0 {
            return ((bound as i64 * self.next(31) as i64) >> 31) as i32;
        }
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
    pub fn next_float(&mut self) -> f32 {
        self.next(24) as f32 / (1 << 24) as f32
    }
}

// ------------------------------------------------------------------ données

/// Coûts min/max `(a, b)` : `a * niveau + b` (data/mc1165/enchantments.json).
fn cost_table() -> &'static Vec<Option<[i32; 4]>> {
    static T: OnceLock<Vec<Option<[i32; 4]>>> = OnceLock::new();
    T.get_or_init(|| {
        let raw: Vec<Value> = serde_json::from_str(include_str!("../../voxel-core/data/mc1165/enchantments.json")).unwrap_or_default();
        let mut v: Vec<Option<[i32; 4]>> = Vec::new();
        for e in &raw {
            let id = e["id"].as_u64().unwrap_or(0) as usize;
            let g = |k: &str, f: &str| e[k][f].as_i64().unwrap_or(0) as i32;
            if v.len() <= id {
                v.resize(id + 1, None);
            }
            v[id] = Some([g("minCost", "a"), g("minCost", "b"), g("maxCost", "a"), g("maxCost", "b")]);
        }
        v
    })
}

pub fn min_cost(e: &EnchantmentDef, level: i32) -> i32 {
    cost_table().get(e.id as usize).copied().flatten().map(|c| c[0] * level + c[1]).unwrap_or(1)
}
pub fn max_cost(e: &EnchantmentDef, level: i32) -> i32 {
    cost_table().get(e.id as usize).copied().flatten().map(|c| c[2] * level + c[3]).unwrap_or(1)
}

fn armor_piece(name: &str) -> Option<&'static str> {
    if name.ends_with("_helmet") || name == "turtle_helmet" {
        Some("head")
    } else if name.ends_with("_chestplate") {
        Some("chest")
    } else if name.ends_with("_leggings") {
        Some("legs")
    } else if name.ends_with("_boots") {
        Some("feet")
    } else {
        None
    }
}

/// `Item.getItemEnchantability()` (0 = non enchantable à la table).
pub fn enchantability(name: &str) -> u32 {
    if armor_piece(name).is_some() {
        return match name.split('_').next().unwrap_or("") {
            "leather" => 15,
            "chainmail" => 12,
            "iron" | "turtle" => 9,
            "golden" => 25,
            "diamond" => 10,
            "netherite" => 15,
            _ => 0,
        };
    }
    let tool = ["_sword", "_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|s| name.ends_with(s));
    if tool {
        return match name.split('_').next().unwrap_or("") {
            "wooden" => 15,
            "stone" => 5,
            "iron" => 14,
            "golden" => 22,
            "diamond" => 10,
            "netherite" => 15,
            _ => 0,
        };
    }
    match name {
        "book" | "bow" | "crossbow" | "fishing_rod" | "trident" => 1,
        _ => 0,
    }
}

fn is_tool(name: &str) -> bool {
    ["_pickaxe", "_axe", "_shovel", "_hoe"].iter().any(|s| name.ends_with(s))
}

/// `EnchantmentType.canEnchantItem` (catégories minecraft-data).
pub fn category_accepts(cat: &str, name: &str, damageable: bool) -> bool {
    match cat {
        "armor" => armor_piece(name).is_some(),
        "armor_head" => armor_piece(name) == Some("head"),
        "armor_chest" => armor_piece(name) == Some("chest"),
        "armor_legs" => armor_piece(name) == Some("legs"),
        "armor_feet" => armor_piece(name) == Some("feet"),
        "weapon" => name.ends_with("_sword"),
        "digger" => is_tool(name),
        "fishing_rod" => name == "fishing_rod",
        "trident" => name == "trident",
        "bow" => name == "bow",
        "crossbow" => name == "crossbow",
        "breakable" => damageable,
        "wearable" => {
            armor_piece(name).is_some()
                || name == "elytra"
                || name == "carved_pumpkin"
                || name.ends_with("_head")
                || name.ends_with("_skull")
        }
        "vanishable" => damageable || name == "compass" || name == "carved_pumpkin" || name.ends_with("_head") || name.ends_with("_skull"),
        _ => false,
    }
}

/// `Enchantment.canApply` (enclume) : table + cas particuliers vanilla.
pub fn can_apply_anvil(e: &EnchantmentDef, stack: &ItemStack) -> bool {
    let name = stack.name();
    if stack.name() == "enchanted_book" {
        return true;
    }
    match e.name.as_str() {
        "sharpness" | "smite" | "bane_of_arthropods" if name.ends_with("_axe") => return true,
        "efficiency" if name == "shears" => return true,
        "thorns" if armor_piece(name).is_some() => return true,
        _ => {}
    }
    category_accepts(&e.category, name, stack.is_damageable())
}

/// `Enchantment.canApplyAtEnchantingTable`.
fn can_apply_table(e: &EnchantmentDef, stack: &ItemStack) -> bool {
    if e.name == "thorns" {
        return armor_piece(stack.name()) == Some("chest");
    }
    category_accepts(&e.category, stack.name(), stack.is_damageable())
}

/// `Enchantment.isCompatibleWith` (symétrique, d'après `exclude`).
pub fn compatible(a: &EnchantmentDef, b: &EnchantmentDef) -> bool {
    a.id != b.id && !a.exclude.iter().any(|x| *x == b.name) && !b.exclude.iter().any(|x| *x == a.name)
}

/// `ItemStack.isEnchantable` : pile unique, non enchantée, objet durable ou livre.
pub fn is_enchantable(stack: &ItemStack) -> bool {
    if stack.is_empty() || stack.count != 1 {
        return false;
    }
    let ok = stack.name() == "book" || (stack.is_damageable() && registry().item(stack.item).map(|d| d.stack_size == 1).unwrap_or(false));
    ok && stack.enchantments().is_empty()
}

// ------------------------------------------------------------------ algorithmes

/// `EnchantmentHelper.calcItemStackEnchantability`.
pub fn calc_enchantability(rand: &mut JavaRandom, slot: usize, power: i32, stack: &ItemStack) -> i32 {
    if enchantability(stack.name()) == 0 {
        return 0;
    }
    let power = power.min(15);
    let j = rand.next_int_bound(8) + 1 + (power >> 1) + rand.next_int_bound(power + 1);
    match slot {
        0 => (j / 3).max(1),
        1 => j * 2 / 3 + 1,
        _ => j.max(power * 2),
    }
}

/// `EnchantmentHelper.getEnchantmentDatas`.
fn candidates(level: i32, stack: &ItemStack, allow_treasure: bool) -> Vec<Enchantment> {
    let book = stack.name() == "book";
    let mut out = Vec::new();
    let mut defs: Vec<&EnchantmentDef> = registry().enchantments.iter().collect();
    defs.sort_by_key(|e| e.id);
    for e in defs {
        if e.treasure_only && !allow_treasure {
            continue;
        }
        if !book && !can_apply_table(e, stack) {
            continue;
        }
        for l in (1..=e.max_level as i32).rev() {
            if level >= min_cost(e, l) && level <= max_cost(e, l) {
                out.push(Enchantment { id: e.id, level: l as u8 });
                break;
            }
        }
    }
    out
}

fn weight(e: &Enchantment) -> i32 {
    registry().enchantment(e.id).map(|d| d.weight as i32).unwrap_or(1)
}

/// `WeightedRandom.getRandomItem`.
fn pick(rand: &mut JavaRandom, list: &[Enchantment]) -> Enchantment {
    let total: i32 = list.iter().map(weight).sum();
    let mut i = rand.next_int_bound(total);
    for e in list {
        i -= weight(e);
        if i < 0 {
            return *e;
        }
    }
    list[list.len() - 1]
}

/// `EnchantmentHelper.buildEnchantmentList`.
pub fn build_enchantment_list(rand: &mut JavaRandom, stack: &ItemStack, level: i32, allow_treasure: bool) -> Vec<Enchantment> {
    let mut list = Vec::new();
    let i = enchantability(stack.name()) as i32;
    if i <= 0 {
        return list;
    }
    let mut level = level + 1 + rand.next_int_bound(i / 4 + 1) + rand.next_int_bound(i / 4 + 1);
    let f = (rand.next_float() + rand.next_float() - 1.0) * 0.15;
    level = ((level as f32 + level as f32 * f).round() as i32).max(1);
    let mut pool = candidates(level, stack, allow_treasure);
    if !pool.is_empty() {
        list.push(pick(rand, &pool));
        while rand.next_int_bound(50) <= level {
            let last = *list.last().expect("non vide");
            if let Some(ld) = registry().enchantment(last.id) {
                pool.retain(|c| registry().enchantment(c.id).map(|cd| compatible(cd, ld)).unwrap_or(false));
            }
            if pool.is_empty() {
                break;
            }
            list.push(pick(rand, &pool));
            level /= 2;
        }
    }
    list
}

/// `EnchantmentContainer.getEnchantmentList`.
pub fn enchantment_list(rand: &mut JavaRandom, xp_seed: i32, stack: &ItemStack, slot: usize, level: i32) -> Vec<Enchantment> {
    rand.set_seed(xp_seed as i64 + slot as i64);
    let mut list = build_enchantment_list(rand, stack, level, false);
    if stack.name() == "book" && list.len() > 1 {
        let k = rand.next_int_bound(list.len() as i32) as usize;
        list.remove(k);
    }
    list
}

/// Offres affichées (propriétés de fenêtre 0..9 : coûts, graine, ids d'indice, niveaux d'indice).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Offers {
    pub cost: [i32; 3],
    pub clue_id: [i32; 3],
    pub clue_level: [i32; 3],
}

impl Offers {
    pub const NONE: Offers = Offers { cost: [0; 3], clue_id: [-1; 3], clue_level: [-1; 3] };

    /// Valeurs `WindowProperty` 0..=9 vanilla.
    pub fn properties(&self, xp_seed: i32) -> [i16; 10] {
        let mut p = [0i16; 10];
        for k in 0..3 {
            p[k] = self.cost[k] as i16;
            p[4 + k] = self.clue_id[k] as i16;
            p[7 + k] = self.clue_level[k] as i16;
        }
        p[3] = (xp_seed & 0xFFFF) as i16; // la graine est tronquée comme dans le protocole vanilla (short)
        p
    }
}

/// `EnchantmentContainer.onCraftMatrixChanged`.
pub fn compute_offers(stack: &ItemStack, bookshelves: i32, xp_seed: i32) -> Offers {
    if !is_enchantable(stack) {
        return Offers::NONE;
    }
    let mut rand = JavaRandom::new(xp_seed as i64);
    let mut o = Offers::NONE;
    for j in 0..3 {
        o.cost[j] = calc_enchantability(&mut rand, j, bookshelves, stack);
        if o.cost[j] < j as i32 + 1 {
            o.cost[j] = 0;
        }
    }
    for k in 0..3 {
        if o.cost[k] > 0 {
            let list = enchantment_list(&mut rand, xp_seed, stack, k, o.cost[k]);
            if !list.is_empty() {
                let d = list[rand.next_int_bound(list.len() as i32) as usize];
                o.clue_id[k] = d.id as i32;
                o.clue_level[k] = d.level as i32;
            }
        }
    }
    o
}

/// Nombre de bibliothèques valides (`EnchantingTableBlock.func_235547_a_`), au plus 15 comptées.
pub fn count_bookshelves<W: BlockGetter + ?Sized>(world: &W, table: BlockPos) -> i32 {
    let shelf = registry().block_by_name("bookshelf").map(|b| b.id);
    let mut n = 0;
    for dx in -2i32..=2 {
        for dz in -2i32..=2 {
            if dx.abs() != 2 && dz.abs() != 2 {
                continue;
            }
            for dy in 0..=1 {
                let p = BlockPos::new(table.x + dx, table.y + dy, table.z + dz);
                let mid = BlockPos::new(table.x + dx / 2, table.y + dy, table.z + dz / 2);
                let is_shelf = world.block_state(p).map(|s| Some(registry().block_id_of(s)) == shelf).unwrap_or(false);
                if is_shelf && world.block_state(mid).map(|s| registry().is_air(s)).unwrap_or(false) {
                    n += 1;
                }
            }
        }
    }
    n.min(15)
}

/// Applique une offre à l'objet (`EnchantmentContainer.enchantItem`) : renvoie la pile résultante.
/// Le livre devient un livre enchanté (`stored_enchantments`).
pub fn apply(stack: &ItemStack, list: &[Enchantment]) -> ItemStack {
    let mut out = stack.clone();
    if stack.name() == "book" {
        out = ItemStack::of("enchanted_book", 1);
        let mut tag = ItemTag::default();
        tag.stored_enchantments = list.to_vec();
        out.tag = Some(Box::new(tag));
    } else {
        let mut tag = out.tag.take().map(|b| *b).unwrap_or_default();
        tag.enchantments.extend_from_slice(list);
        out.tag = Some(Box::new(tag));
    }
    out
}

// ------------------------------------------------------------------ effets en jeu

/// `ItemStack.attemptDamageItem` : nombre de points d'usure réellement appliqués (solidité).
pub fn damage_after_unbreaking(stack: &ItemStack, amount: u16, rng: &mut Rng) -> u16 {
    let lvl = stack.enchantment_level("unbreaking") as i32;
    if lvl == 0 {
        return amount;
    }
    let armor = armor_piece(stack.name()).is_some();
    let mut kept = 0;
    for _ in 0..amount {
        // `UnbreakingEnchantment.negateDamage`
        let negate = if armor && rng.next_f32() < 0.6 { false } else { rng.next_int(lvl + 1) > 0 };
        if !negate {
            kept += 1;
        }
    }
    kept
}

/// Somme des EPF (`ProtectionEnchantment.calcModifierDamage`) des pièces d'armure.
pub fn protection_epf<'a>(armor: impl Iterator<Item = &'a ItemStack>, fire: bool, fall: bool, explosion: bool, projectile: bool) -> i32 {
    let mut k = 0i32;
    for s in armor {
        k += s.enchantment_level("protection") as i32;
        if fire {
            k += s.enchantment_level("fire_protection") as i32 * 2;
        }
        if fall {
            k += s.enchantment_level("feather_falling") as i32 * 3;
        }
        if explosion {
            k += s.enchantment_level("blast_protection") as i32 * 2;
        }
        if projectile {
            k += s.enchantment_level("projectile_protection") as i32 * 2;
        }
    }
    k
}

/// `CombatRules.getDamageAfterMagicAbsorb`.
pub fn after_magic_absorb(damage: f32, epf: i32) -> f32 {
    damage * (1.0 - epf.clamp(0, 20) as f32 / 25.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_random_matches_reference() {
        // Valeurs de référence de java.util.Random(42) : nextInt() = -1170105035, 234785527.
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(), -1170105035);
        assert_eq!(r.next_int(), 234785527);
        // new Random(0).nextInt(10) = 0 ; nextInt(100) sur seed 12345 : 51.
        assert_eq!(JavaRandom::new(0).next_int_bound(10), 0);
        assert_eq!(JavaRandom::new(12345).next_int_bound(100), 51);
    }

    fn sword() -> ItemStack {
        ItemStack::of("diamond_sword", 1)
    }

    #[test]
    fn offers_are_deterministic_and_bounded() {
        let a = compute_offers(&sword(), 15, 123456);
        let b = compute_offers(&sword(), 15, 123456);
        assert_eq!(a, b);
        for k in 0..3 {
            assert!(a.cost[k] > 0 && a.cost[k] <= 30, "coût {k} = {}", a.cost[k]);
            assert!(a.clue_id[k] >= 0 && a.clue_level[k] >= 1);
        }
        assert!(a.cost[2] >= 30, "15 bibliothèques : la 3e offre est 30");
        assert!(a.cost[0] <= 10 && a.cost[0] >= 1);
        // Sans bibliothèque : bornes vanilla (≤ 8 pour le 3e = max(j, 0) ≤ 8+1+0+0).
        for seed in 0..200 {
            let o = compute_offers(&sword(), 0, seed);
            assert!(o.cost[1] <= 6 && o.cost[2] <= 9, "{o:?}");
        }
        assert_eq!(compute_offers(&ItemStack::of("stick", 1), 15, 1), Offers::NONE);
        assert_eq!(compute_offers(&ItemStack::of("diamond_sword", 2), 15, 1), Offers::NONE);
    }

    #[test]
    fn enchant_book_and_item() {
        let book = ItemStack::of("book", 1);
        let mut rand = JavaRandom::new(0);
        let list = enchantment_list(&mut rand, 777, &book, 2, 30);
        assert!(!list.is_empty());
        let eb = apply(&book, &list);
        assert_eq!(eb.name(), "enchanted_book");
        assert_eq!(eb.tag.as_ref().unwrap().stored_enchantments, list);
        assert!(eb.enchantments().is_empty());
        // Un objet enchanté n'est plus enchantable ; les incompatibles ne coexistent pas.
        let sw = apply(&sword(), &enchantment_list(&mut rand, 5, &sword(), 2, 30));
        assert!(!is_enchantable(&sw));
        let ids: Vec<_> = sw.enchantments().iter().map(|e| registry().enchantment(e.id).unwrap()).collect();
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                assert!(compatible(a, b), "{} / {}", a.name, b.name);
            }
        }
    }

    #[test]
    fn unbreaking_reduces_wear_statistically() {
        let mut s = ItemStack::of("diamond_pickaxe", 1);
        let mut rng = Rng::new(9);
        let n = 20000u32;
        let base: u32 = (0..n).map(|_| damage_after_unbreaking(&s, 1, &mut rng) as u32).sum();
        assert_eq!(base, n);
        let mut tag = ItemTag::default();
        tag.enchantments.push(Enchantment { id: registry().enchantment_by_name("unbreaking").unwrap().id, level: 3 });
        s.tag = Some(Box::new(tag));
        let worn: u32 = (0..n).map(|_| damage_after_unbreaking(&s, 1, &mut rng) as u32).sum();
        let frac = worn as f64 / n as f64; // attendu 1/(3+1) = 0.25
        assert!((frac - 0.25).abs() < 0.03, "{frac}");
    }

    #[test]
    fn protection_formula() {
        assert!((after_magic_absorb(10.0, 20) - 2.0).abs() < 1e-6);
        assert!((after_magic_absorb(10.0, 40) - 2.0).abs() < 1e-6);
        assert_eq!(after_magic_absorb(10.0, 0), 10.0);
    }
}
