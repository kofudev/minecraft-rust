use crate::registry::{registry, ItemId};
use serde::{Deserialize, Serialize};

/// Enchantement (id du registry minecraft-data 1.16.4/1.16.5).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Enchantment {
    pub id: u16,
    pub level: u8,
}

/// Données additionnelles d'une pile (équivalent restreint du NBT vanilla).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ItemTag {
    pub display_name: Option<String>,
    pub enchantments: Vec<Enchantment>,
    /// Enchantements stockés (livres enchantés).
    pub stored_enchantments: Vec<Enchantment>,
    pub repair_cost: u32,
    /// Potion (ex. "minecraft:healing").
    pub potion: Option<String>,
    /// Couleur (armure en cuir teintée).
    pub color: Option<u32>,
    /// Flèches chargées dans une arbalète (équivalent de `ChargedProjectiles` vanilla ; 0 = non chargée).
    pub charged_projectiles: u8,
}

/// Pile d'objets. `item == 0` (air) ou `count == 0` => pile vide.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct ItemStack {
    pub item: ItemId,
    pub count: u8,
    /// Dégâts (usure) pour les objets avec durabilité.
    pub damage: u16,
    pub tag: Option<Box<ItemTag>>,
}

impl ItemStack {
    pub const EMPTY: ItemStack = ItemStack { item: 0, count: 0, damage: 0, tag: None };

    pub fn new(item: ItemId, count: u8) -> Self {
        if item == 0 || count == 0 {
            return Self::EMPTY;
        }
        Self { item, count, damage: 0, tag: None }
    }
    /// Crée une pile à partir du nom (sans namespace), ex. "oak_planks".
    pub fn of(name: &str, count: u8) -> Self {
        match registry().item_by_name(name) {
            Some(def) => Self::new(def.id, count),
            None => Self::EMPTY,
        }
    }
    #[inline]
    pub fn is_empty(&self) -> bool {
        self.item == 0 || self.count == 0
    }
    pub fn max_stack(&self) -> u8 {
        if self.is_empty() {
            return 64;
        }
        registry().item(self.item).map(|d| d.stack_size).unwrap_or(64)
    }
    pub fn max_damage(&self) -> u16 {
        registry().item(self.item).and_then(|d| d.max_durability).unwrap_or(0)
    }
    pub fn is_damageable(&self) -> bool {
        self.max_damage() > 0
    }
    /// Même objet et mêmes données (empilable ensemble).
    pub fn can_stack_with(&self, o: &ItemStack) -> bool {
        !self.is_empty() && !o.is_empty() && self.item == o.item && self.damage == o.damage && self.tag == o.tag
    }
    /// Retire `n` objets et les renvoie dans une nouvelle pile.
    pub fn split(&mut self, n: u8) -> ItemStack {
        let n = n.min(self.count);
        let mut out = self.clone();
        out.count = n;
        self.count -= n;
        if self.count == 0 {
            *self = Self::EMPTY;
        }
        if out.count == 0 {
            return Self::EMPTY;
        }
        out
    }
    pub fn shrink(&mut self, n: u8) {
        self.count = self.count.saturating_sub(n);
        if self.count == 0 {
            *self = Self::EMPTY;
        }
    }
    pub fn with_count(mut self, n: u8) -> Self {
        self.count = n;
        if n == 0 {
            return Self::EMPTY;
        }
        self
    }
    pub fn name(&self) -> &str {
        registry().item(self.item).map(|d| d.name.as_str()).unwrap_or("air")
    }
    pub fn display_name(&self) -> String {
        if let Some(t) = &self.tag {
            if let Some(n) = &t.display_name {
                return n.clone();
            }
        }
        registry().item(self.item).map(|d| d.display_name.clone()).unwrap_or_default()
    }
    pub fn enchantments(&self) -> &[Enchantment] {
        self.tag.as_ref().map(|t| t.enchantments.as_slice()).unwrap_or(&[])
    }
    pub fn enchantment_level(&self, ench_name: &str) -> u8 {
        let Some(e) = registry().enchantment_by_name(ench_name) else { return 0 };
        self.enchantments().iter().find(|x| x.id == e.id).map(|x| x.level).unwrap_or(0)
    }
}
