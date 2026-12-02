//! Inventaire joueur et moteur de clic des fenêtres : reproduction de `Container.slotClick`
//! (1.16.5, `func_241440_b_`) et des `transferStackInSlot` vanilla (joueur, établi, four, coffre).
//!
//! Numérotation de la fenêtre 0 (vanilla) : 0 résultat, 1-4 grille 2x2, 5-8 armure (tête→pieds),
//! 9-35 inventaire principal, 36-44 barre rapide, 45 main secondaire.
use crate::crafting;
use crate::items::armor_slot_of;
use serde::{Deserialize, Serialize};
use voxel_core::{registry, Hand, ItemStack};
use voxel_net::ClickMode;

/// Index de stockage de `PlayerInventory` : 0..36 principal (0..9 barre), 36..40 armure
/// (36 pieds .. 39 tête), 40 main secondaire, 41..45 grille de fabrication 2x2.
pub const INV_ARMOR: usize = 36;
pub const INV_OFFHAND: usize = 40;
pub const INV_CRAFT: usize = 41;
pub const INV_SIZE: usize = 45;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PlayerInventory {
    pub main: Vec<ItemStack>,
    /// 0 pieds, 1 jambes, 2 torse, 3 tête.
    pub armor: Vec<ItemStack>,
    pub offhand: ItemStack,
    /// Grille 2x2 de l'inventaire.
    pub craft: Vec<ItemStack>,
    /// Objet tenu par le curseur.
    pub carried: ItemStack,
    /// Slot de barre rapide sélectionné (0..9).
    pub selected: u8,
}

impl Default for PlayerInventory {
    fn default() -> Self {
        Self::new()
    }
}

impl PlayerInventory {
    pub fn new() -> Self {
        Self {
            main: vec![ItemStack::EMPTY; 36],
            armor: vec![ItemStack::EMPTY; 4],
            offhand: ItemStack::EMPTY,
            craft: vec![ItemStack::EMPTY; 4],
            carried: ItemStack::EMPTY,
            selected: 0,
        }
    }
    /// Corrige les tailles et piles invalides (données chargées depuis le disque).
    pub fn sanitize(&mut self) {
        self.main.resize(36, ItemStack::EMPTY);
        self.armor.resize(4, ItemStack::EMPTY);
        self.craft.resize(4, ItemStack::EMPTY);
        self.selected = self.selected.min(8);
        for i in 0..INV_SIZE {
            let s = self.get_mut(i);
            sanitize_stack(s);
        }
        sanitize_stack(&mut self.carried);
    }
    pub fn get(&self, i: usize) -> &ItemStack {
        match i {
            0..=35 => &self.main[i],
            36..=39 => &self.armor[i - 36],
            40 => &self.offhand,
            41..=44 => &self.craft[i - 41],
            _ => &self.carried,
        }
    }
    pub fn get_mut(&mut self, i: usize) -> &mut ItemStack {
        match i {
            0..=35 => &mut self.main[i],
            36..=39 => &mut self.armor[i - 36],
            40 => &mut self.offhand,
            41..=44 => &mut self.craft[i - 41],
            _ => &mut self.carried,
        }
    }
    pub fn held(&self) -> &ItemStack {
        &self.main[self.selected.min(8) as usize]
    }
    pub fn held_mut(&mut self) -> &mut ItemStack {
        let i = self.selected.min(8) as usize;
        &mut self.main[i]
    }
    pub fn hand(&self, h: Hand) -> &ItemStack {
        match h {
            Hand::Main => self.held(),
            Hand::Off => &self.offhand,
        }
    }
    pub fn hand_mut(&mut self, h: Hand) -> &mut ItemStack {
        match h {
            Hand::Main => self.held_mut(),
            Hand::Off => &mut self.offhand,
        }
    }
    /// Ajoute une pile (`addItemStackToInventory`) : d'abord fusion (main, main secondaire,
    /// puis 0..36), ensuite premier slot vide. Renvoie le reste non placé.
    pub fn add(&mut self, mut stack: ItemStack) -> ItemStack {
        if stack.is_empty() {
            return ItemStack::EMPTY;
        }
        let max = stack.max_stack();
        if max > 1 {
            let sel = self.selected.min(8) as usize;
            let mut order: Vec<usize> = vec![sel, INV_OFFHAND];
            order.extend(0..36);
            for i in order {
                if stack.is_empty() {
                    break;
                }
                let s = self.get_mut(i);
                if s.can_stack_with(&stack) && s.count < max {
                    let n = (max - s.count).min(stack.count);
                    s.count += n;
                    stack.shrink(n);
                }
            }
        }
        for slot in self.main.iter_mut().take(36) {
            if stack.is_empty() {
                break;
            }
            if slot.is_empty() {
                let n = stack.count.min(max);
                *slot = stack.split(n);
            }
        }
        stack
    }
    /// Nombre total d'un objet.
    pub fn count(&self, item: u16) -> u32 {
        (0..INV_CRAFT).map(|i| self.get(i)).filter(|s| s.item == item).map(|s| s.count as u32).sum()
    }
    /// Vide tout l'inventaire (mort) et renvoie les piles.
    pub fn drain_all(&mut self) -> Vec<ItemStack> {
        let mut out = Vec::new();
        for i in 0..INV_SIZE {
            let s = std::mem::take(self.get_mut(i));
            if !s.is_empty() {
                out.push(s);
            }
        }
        let c = std::mem::take(&mut self.carried);
        if !c.is_empty() {
            out.push(c);
        }
        out
    }
    /// Contenu de la fenêtre 0 (46 slots vanilla), résultat de fabrication compris.
    pub fn window_slots(&self) -> Vec<ItemStack> {
        let lay = layout(WindowType::Player);
        let result = crafting::craft_result(&self.craft, 2, 2);
        lay.iter()
            .map(|d| match d.storage {
                Storage::Inv(k) => self.get(k).clone(),
                Storage::Result => result.clone(),
                Storage::Ext(_) => ItemStack::EMPTY,
            })
            .collect()
    }
}

fn sanitize_stack(s: &mut ItemStack) {
    if s.is_empty() || registry().item(s.item).is_none() {
        *s = ItemStack::EMPTY;
        return;
    }
    let max = s.max_stack().max(1);
    if s.count > max {
        s.count = max;
    }
    let md = s.max_damage();
    if s.damage > md {
        s.damage = md;
    }
}

// ------------------------------------------------------------------ fenêtres

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowType {
    Player,
    Crafting,
    Furnace,
    /// Coffre / baril de `rows` lignes.
    Chest {
        rows: u8,
    },
    /// Table d'enchantement : 0 = objet, 1 = lapis-lazuli (état propre à la fenêtre).
    Enchanting,
    /// Enclume : 0 = gauche, 1 = droite, 2 = résultat.
    Anvil,
    /// Alambic : 0..=2 bouteilles, 3 ingrédient, 4 poudre de blaze.
    Brewing,
}

impl WindowType {
    /// Nombre de slots du conteneur externe.
    pub fn ext_size(self) -> usize {
        match self {
            WindowType::Player => 0,
            WindowType::Crafting => 9,
            WindowType::Furnace => 3,
            WindowType::Chest { rows } => rows as usize * 9,
            WindowType::Enchanting => 2,
            WindowType::Anvil => 3,
            WindowType::Brewing => 5,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Storage {
    Inv(usize),
    Ext(usize),
    Result,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    Any,
    /// Sortie de fabrication.
    Result,
    /// Armure (0 pieds .. 3 tête).
    Armor(usize),
    FurnaceFuel,
    /// Sortie de four (pas de dépôt).
    Output,
    /// Objet à enchanter (1 seul).
    EnchantItem,
    Lapis,
    /// Résultat de l'enclume (retrait seulement ; consommation faite par l'appelant).
    AnvilOutput,
    BrewBottle,
    BrewIngredient,
    BrewFuel,
}

#[derive(Clone, Copy, Debug)]
pub struct SlotDef {
    pub storage: Storage,
    pub rule: Rule,
}

fn inv_slots(out: &mut Vec<SlotDef>) {
    for i in 9..36 {
        out.push(SlotDef { storage: Storage::Inv(i), rule: Rule::Any });
    }
    for i in 0..9 {
        out.push(SlotDef { storage: Storage::Inv(i), rule: Rule::Any });
    }
}

/// Disposition vanilla des slots d'une fenêtre.
pub fn layout(t: WindowType) -> Vec<SlotDef> {
    let mut v = Vec::with_capacity(90);
    match t {
        WindowType::Player => {
            v.push(SlotDef { storage: Storage::Result, rule: Rule::Result });
            for i in 0..4 {
                v.push(SlotDef { storage: Storage::Inv(INV_CRAFT + i), rule: Rule::Any });
            }
            for a in (0..4).rev() {
                v.push(SlotDef { storage: Storage::Inv(INV_ARMOR + a), rule: Rule::Armor(a) });
            }
            inv_slots(&mut v);
            v.push(SlotDef { storage: Storage::Inv(INV_OFFHAND), rule: Rule::Any });
        }
        WindowType::Crafting => {
            v.push(SlotDef { storage: Storage::Result, rule: Rule::Result });
            for i in 0..9 {
                v.push(SlotDef { storage: Storage::Ext(i), rule: Rule::Any });
            }
            inv_slots(&mut v);
        }
        WindowType::Furnace => {
            v.push(SlotDef { storage: Storage::Ext(0), rule: Rule::Any });
            v.push(SlotDef { storage: Storage::Ext(1), rule: Rule::FurnaceFuel });
            v.push(SlotDef { storage: Storage::Ext(2), rule: Rule::Output });
            inv_slots(&mut v);
        }
        WindowType::Chest { rows } => {
            for i in 0..rows as usize * 9 {
                v.push(SlotDef { storage: Storage::Ext(i), rule: Rule::Any });
            }
            inv_slots(&mut v);
        }
        WindowType::Enchanting => {
            v.push(SlotDef { storage: Storage::Ext(0), rule: Rule::EnchantItem });
            v.push(SlotDef { storage: Storage::Ext(1), rule: Rule::Lapis });
            inv_slots(&mut v);
        }
        WindowType::Anvil => {
            v.push(SlotDef { storage: Storage::Ext(0), rule: Rule::Any });
            v.push(SlotDef { storage: Storage::Ext(1), rule: Rule::Any });
            v.push(SlotDef { storage: Storage::Ext(2), rule: Rule::AnvilOutput });
            inv_slots(&mut v);
        }
        WindowType::Brewing => {
            for i in 0..3 {
                v.push(SlotDef { storage: Storage::Ext(i), rule: Rule::BrewBottle });
            }
            v.push(SlotDef { storage: Storage::Ext(3), rule: Rule::BrewIngredient });
            v.push(SlotDef { storage: Storage::Ext(4), rule: Rule::BrewFuel });
            inv_slots(&mut v);
        }
    }
    v
}

/// État de glisser (QuickCraft) persistant entre clics.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct DragState {
    event: u8,
    mode: u8,
    slots: Vec<usize>,
}

/// Effets d'un clic à appliquer par l'appelant.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ClickOutcome {
    /// Objets jetés hors de l'inventaire.
    pub drops: Vec<ItemStack>,
    /// Nombre d'objets fabriqués.
    pub crafted: u32,
    /// Objets retirés de la sortie d'un four (XP).
    pub smelted_taken: u32,
    /// Le résultat de l'enclume a été retiré (l'appelant facture les niveaux et consomme les entrées).
    pub anvil_taken: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidClick;

/// Contexte de clic sur une fenêtre ouverte.
pub struct Window<'a> {
    pub ty: WindowType,
    pub inv: &'a mut PlayerInventory,
    /// Conteneur externe (grille 3x3, four, coffre).
    pub ext: &'a mut [ItemStack],
    pub creative: bool,
    layout: Vec<SlotDef>,
    result: ItemStack,
    out: ClickOutcome,
}

impl<'a> Window<'a> {
    pub fn new(ty: WindowType, inv: &'a mut PlayerInventory, ext: &'a mut [ItemStack], creative: bool) -> Self {
        let mut w = Self { ty, inv, ext, creative, layout: layout(ty), result: ItemStack::EMPTY, out: ClickOutcome::default() };
        w.refresh();
        w
    }
    pub fn len(&self) -> usize {
        self.layout.len()
    }
    pub fn is_empty(&self) -> bool {
        self.layout.is_empty()
    }
    fn refresh(&mut self) {
        self.result = match self.ty {
            WindowType::Player => crafting::craft_result(&self.inv.craft, 2, 2),
            WindowType::Crafting if self.ext.len() >= 9 => crafting::craft_result(&self.ext[..9], 3, 3),
            _ => ItemStack::EMPTY,
        };
    }
    /// Contenu complet de la fenêtre (pour `WindowItems`).
    pub fn slots(&self) -> Vec<ItemStack> {
        (0..self.layout.len()).map(|i| self.get(i).clone()).collect()
    }
    pub fn get(&self, i: usize) -> &ItemStack {
        match self.layout[i].storage {
            Storage::Inv(k) => self.inv.get(k),
            Storage::Ext(k) => &self.ext[k],
            Storage::Result => &self.result,
        }
    }
    fn set(&mut self, i: usize, s: ItemStack) {
        let s = if s.is_empty() { ItemStack::EMPTY } else { s };
        let grid = match self.layout[i].storage {
            Storage::Inv(k) => {
                *self.inv.get_mut(k) = s;
                (INV_CRAFT..INV_SIZE).contains(&k)
            }
            Storage::Ext(k) => {
                self.ext[k] = s;
                self.ty == WindowType::Crafting
            }
            Storage::Result => {
                self.result = s;
                false
            }
        };
        if grid {
            self.refresh();
        }
    }
    fn rule(&self, i: usize) -> Rule {
        self.layout[i].rule
    }
    /// `Slot.isItemValid`.
    fn may_place(&self, i: usize, s: &ItemStack) -> bool {
        match self.rule(i) {
            Rule::Any => true,
            Rule::Result | Rule::Output | Rule::AnvilOutput => false,
            Rule::EnchantItem => true,
            Rule::Lapis => s.name() == "lapis_lazuli",
            Rule::BrewBottle => crate::brewing::is_bottle(s),
            Rule::BrewIngredient => crate::brewing::ingredient_item_valid(s),
            Rule::BrewFuel => s.name() == "blaze_powder",
            Rule::Armor(a) => armor_slot_of(s.item) == Some(a),
            Rule::FurnaceFuel => crate::smelting::is_fuel(s.item) || s.name() == "bucket",
        }
    }
    /// `Slot.getItemStackLimit`.
    fn limit(&self, i: usize, _s: &ItemStack) -> u8 {
        match self.rule(i) {
            Rule::Armor(_) | Rule::EnchantItem | Rule::BrewBottle => 1,
            _ => 64,
        }
    }
    /// `Slot.decrStackSize` (le résultat de fabrication est toujours pris en entier).
    fn decr(&mut self, i: usize, n: u8) -> ItemStack {
        let mut s = self.get(i).clone();
        if self.rule(i) == Rule::Result {
            self.result = ItemStack::EMPTY;
            return s;
        }
        let taken = s.split(n);
        self.set(i, s);
        taken
    }
    /// `Slot.onTake` : fabrication (consommation) ou sortie de four.
    fn on_take(&mut self, i: usize, taken: &ItemStack) {
        match self.rule(i) {
            Rule::Result => {
                if taken.is_empty() {
                    return;
                }
                self.out.crafted += taken.count as u32;
                let extra = match self.ty {
                    WindowType::Player => crafting::consume(&mut self.inv.craft),
                    _ => crafting::consume(&mut self.ext[..9]),
                };
                for e in extra {
                    let left = self.inv.add(e);
                    if !left.is_empty() {
                        self.out.drops.push(left);
                    }
                }
                self.refresh();
            }
            Rule::Output => self.out.smelted_taken += taken.count as u32,
            Rule::AnvilOutput => self.out.anvil_taken = true,
            _ => {}
        }
    }
    fn is_grid_or_result(&self, i: usize) -> bool {
        self.rule(i) == Rule::Result
    }

    /// `Container.mergeItemStack`.
    fn merge(&mut self, stack: &mut ItemStack, start: usize, end: usize, reverse: bool) -> bool {
        let mut moved = false;
        let idx = |k: usize| if reverse { end - 1 - k } else { start + k };
        let n = end.saturating_sub(start);
        if stack.max_stack() > 1 {
            for k in 0..n {
                if stack.is_empty() {
                    break;
                }
                let i = idx(k);
                let cur = self.get(i).clone();
                if !cur.is_empty() && cur.can_stack_with(stack) {
                    let max = stack.max_stack();
                    let total = cur.count as u32 + stack.count as u32;
                    if total <= max as u32 {
                        self.set(i, cur.with_count(total as u8));
                        *stack = ItemStack::EMPTY;
                        moved = true;
                    } else if cur.count < max {
                        stack.shrink(max - cur.count);
                        self.set(i, cur.with_count(max));
                        moved = true;
                    }
                }
            }
        }
        if !stack.is_empty() {
            for k in 0..n {
                let i = idx(k);
                if self.get(i).is_empty() && self.may_place(i, stack) {
                    let lim = self.limit(i, stack);
                    let part = if stack.count > lim { stack.split(lim) } else { std::mem::take(stack) };
                    self.set(i, part);
                    moved = true;
                    break;
                }
            }
        }
        moved
    }

    /// `transferStackInSlot` vanilla selon le type de fenêtre.
    fn transfer(&mut self, index: usize) -> ItemStack {
        let cur = self.get(index).clone();
        if cur.is_empty() {
            return ItemStack::EMPTY;
        }
        let original = cur.clone();
        let mut s = cur;
        let total = self.len();
        // Le résultat est retiré de la grille avant la fusion (prise complète).
        let is_result = self.rule(index) == Rule::Result;
        if is_result {
            self.result = ItemStack::EMPTY;
        }
        let ok = match self.ty {
            WindowType::Player => {
                let equip = armor_slot_of(s.item);
                if index == 0 {
                    self.merge(&mut s, 9, 45, true)
                } else if (1..9).contains(&index) {
                    self.merge(&mut s, 9, 45, false)
                } else if let Some(i) = equip.map(|e| 8 - e).filter(|&i| self.get(i).is_empty()) {
                    self.merge(&mut s, i, i + 1, false)
                } else if s.name() == "shield" && self.get(45).is_empty() {
                    self.merge(&mut s, 45, 46, false)
                } else if (9..36).contains(&index) {
                    self.merge(&mut s, 36, 45, false)
                } else if (36..45).contains(&index) {
                    self.merge(&mut s, 9, 36, false)
                } else {
                    self.merge(&mut s, 9, 45, false)
                }
            }
            WindowType::Crafting => {
                if index == 0 {
                    self.merge(&mut s, 10, 46, true)
                } else if (10..46).contains(&index) {
                    self.merge(&mut s, 1, 10, false)
                        || if index < 37 { self.merge(&mut s, 37, 46, false) } else { self.merge(&mut s, 10, 37, false) }
                } else {
                    self.merge(&mut s, 10, 46, false)
                }
            }
            WindowType::Furnace => {
                if index == 2 {
                    self.merge(&mut s, 3, 39, true)
                } else if index != 0 && index != 1 {
                    if crate::smelting::smelt_result(crate::smelting::FurnaceType::Furnace, s.item).is_some() {
                        self.merge(&mut s, 0, 1, false)
                    } else if crate::smelting::is_fuel(s.item) {
                        self.merge(&mut s, 1, 2, false)
                    } else if (3..30).contains(&index) {
                        self.merge(&mut s, 30, 39, false)
                    } else {
                        (30..39).contains(&index) && self.merge(&mut s, 3, 30, false)
                    }
                } else {
                    self.merge(&mut s, 3, 39, false)
                }
            }
            WindowType::Enchanting => {
                if index < 2 {
                    self.merge(&mut s, 2, 38, true)
                } else if s.name() == "lapis_lazuli" {
                    self.merge(&mut s, 1, 2, true)
                } else if self.get(0).is_empty() {
                    let single = s.split(1);
                    self.set(0, single);
                    true
                } else {
                    false
                }
            }
            WindowType::Anvil => {
                if index < 3 {
                    self.merge(&mut s, 3, 39, true)
                } else {
                    self.merge(&mut s, 0, 2, false)
                }
            }
            WindowType::Brewing => {
                if index < 5 {
                    self.merge(&mut s, 5, 41, true)
                } else if s.name() == "blaze_powder" {
                    // Carburant d'abord, puis ingrédient (force) s'il reste de la poudre.
                    self.merge(&mut s, 4, 5, false) || self.merge(&mut s, 3, 4, false)
                } else if crate::brewing::ingredient_item_valid(&s) {
                    self.merge(&mut s, 3, 4, false)
                } else if crate::brewing::is_bottle(&s) && s.count == 1 {
                    self.merge(&mut s, 0, 3, false)
                } else if index < 32 {
                    self.merge(&mut s, 32, 41, false)
                } else {
                    self.merge(&mut s, 5, 32, false)
                }
            }
            WindowType::Chest { rows } => {
                let n = rows as usize * 9;
                if index < n {
                    self.merge(&mut s, n, total, true)
                } else {
                    self.merge(&mut s, 0, n, false)
                }
            }
        };
        if !ok {
            if is_result {
                self.refresh();
            }
            return ItemStack::EMPTY;
        }
        if is_result {
            // Reste non placé : jeté (vanilla `dropItem` sur le slot 0).
            let moved = original.clone().with_count(original.count - s.count);
            self.on_take(index, &moved);
            if !s.is_empty() {
                self.out.drops.push(s);
            }
            return original;
        }
        self.set(index, s.clone());
        if s.count == original.count && !matches!(self.ty, WindowType::Chest { .. }) {
            return ItemStack::EMPTY;
        }
        let moved = original.clone().with_count(original.count - s.count);
        self.on_take(index, &moved);
        original
    }

    /// Applique un clic vanilla. `Err` = clic invalide (l'appelant renvoie l'état complet).
    pub fn click(&mut self, slot: i16, button: u8, mode: ClickMode, drag: &mut DragState) -> Result<ClickOutcome, InvalidClick> {
        let n = self.len() as i16;
        let outside = slot == -999;
        if !outside && (slot < 0 || slot >= n) && !(mode == ClickMode::QuickCraft && slot == -999) {
            return Err(InvalidClick);
        }
        let si = slot.max(0) as usize;
        if mode == ClickMode::QuickCraft {
            self.quick_craft(slot, button, drag)?;
            return Ok(std::mem::take(&mut self.out));
        }
        if drag.event != 0 {
            *drag = DragState::default();
            return Ok(std::mem::take(&mut self.out));
        }
        match mode {
            ClickMode::Pickup | ClickMode::QuickMove if button <= 1 => {
                if outside {
                    if mode == ClickMode::Pickup && !self.inv.carried.is_empty() {
                        if button == 0 {
                            let c = std::mem::take(&mut self.inv.carried);
                            self.out.drops.push(c);
                        } else {
                            let one = self.inv.carried.split(1);
                            self.out.drops.push(one);
                        }
                    }
                } else if mode == ClickMode::QuickMove {
                    let mut guard = 0;
                    loop {
                        guard += 1;
                        let moved = self.transfer(si);
                        if moved.is_empty() || guard > 64 || self.get(si).item != moved.item || self.get(si).is_empty() {
                            break;
                        }
                    }
                } else {
                    self.pickup(si, button);
                }
            }
            ClickMode::Swap => {
                let hot = match button {
                    0..=8 => button as usize,
                    40 => INV_OFFHAND,
                    _ => return Err(InvalidClick),
                };
                if outside {
                    return Err(InvalidClick);
                }
                self.swap(si, hot);
            }
            ClickMode::Clone => {
                if self.creative && self.inv.carried.is_empty() && !outside {
                    let s = self.get(si).clone();
                    if !s.is_empty() {
                        let m = s.max_stack();
                        self.inv.carried = s.with_count(m);
                    }
                }
            }
            ClickMode::Throw => {
                if self.inv.carried.is_empty() && !outside {
                    let s = self.get(si).clone();
                    if !s.is_empty() {
                        let n = if button == 0 { 1 } else { s.count };
                        let taken = self.decr(si, n);
                        self.on_take(si, &taken);
                        self.out.drops.push(taken);
                    }
                }
            }
            ClickMode::PickupAll => {
                if !outside {
                    self.pickup_all(si, button);
                }
            }
            _ => return Err(InvalidClick),
        }
        Ok(std::mem::take(&mut self.out))
    }

    fn pickup(&mut self, i: usize, button: u8) {
        let slot = self.get(i).clone();
        let mut cursor = std::mem::take(&mut self.inv.carried);
        if slot.is_empty() {
            if !cursor.is_empty() && self.may_place(i, &cursor) {
                let mut n = if button == 0 { cursor.count } else { 1 };
                n = n.min(self.limit(i, &cursor));
                let part = cursor.split(n);
                self.set(i, part);
            }
        } else if cursor.is_empty() {
            let n = if button == 0 { slot.count } else { slot.count.div_ceil(2) };
            let taken = self.decr(i, n);
            self.on_take(i, &taken);
            cursor = taken;
        } else if self.may_place(i, &cursor) {
            if slot.can_stack_with(&cursor) {
                let mut n = if button == 0 { cursor.count } else { 1 };
                let lim = self.limit(i, &cursor);
                n = n.min(lim.saturating_sub(slot.count));
                n = n.min(cursor.max_stack().saturating_sub(slot.count));
                cursor.shrink(n);
                self.set(i, slot.clone().with_count(slot.count + n));
            } else if cursor.count <= self.limit(i, &cursor) {
                self.set(i, cursor);
                cursor = slot;
            }
        } else if cursor.max_stack() > 1 && slot.can_stack_with(&cursor) {
            // Sortie (fabrication/four) : on ajoute au curseur si tout rentre.
            if slot.count as u32 + cursor.count as u32 <= cursor.max_stack() as u32 {
                let taken = self.decr(i, slot.count);
                cursor.count += taken.count;
                self.on_take(i, &taken);
            }
        }
        self.inv.carried = cursor;
    }

    fn swap(&mut self, i: usize, hot: usize) {
        let h = self.inv.get(hot).clone();
        let s = self.get(i).clone();
        if h.is_empty() && s.is_empty() {
            return;
        }
        if h.is_empty() {
            let taken = self.decr(i, s.count);
            *self.inv.get_mut(hot) = taken.clone();
            self.on_take(i, &taken);
        } else if s.is_empty() {
            if self.may_place(i, &h) {
                let lim = self.limit(i, &h);
                let mut h2 = h;
                if h2.count > lim {
                    let part = h2.split(lim);
                    self.set(i, part);
                    *self.inv.get_mut(hot) = h2;
                } else {
                    self.set(i, h2);
                    *self.inv.get_mut(hot) = ItemStack::EMPTY;
                }
            }
        } else if self.may_place(i, &h) {
            let lim = self.limit(i, &h);
            if h.count > lim {
                let mut h2 = h;
                let part = h2.split(lim);
                let taken = self.decr(i, s.count);
                self.set(i, part);
                *self.inv.get_mut(hot) = h2;
                self.on_take(i, &taken);
                let left = self.inv.add(taken);
                if !left.is_empty() {
                    self.out.drops.push(left);
                }
            } else {
                let taken = self.decr(i, s.count);
                self.set(i, h);
                *self.inv.get_mut(hot) = taken.clone();
                self.on_take(i, &taken);
            }
        }
    }

    fn pickup_all(&mut self, i: usize, button: u8) {
        let mut cursor = std::mem::take(&mut self.inv.carried);
        let slot_has = !self.get(i).is_empty();
        if !cursor.is_empty() && !slot_has {
            let n = self.len();
            for pass in 0..2 {
                for k in 0..n {
                    let idx = if button == 0 { k } else { n - 1 - k };
                    if cursor.count >= cursor.max_stack() {
                        break;
                    }
                    let s = self.get(idx).clone();
                    if s.is_empty() || !s.can_stack_with(&cursor) || self.is_grid_or_result(idx) {
                        continue;
                    }
                    if pass == 0 && s.count == s.max_stack() {
                        continue;
                    }
                    let l = (cursor.max_stack() - cursor.count).min(s.count);
                    let taken = self.decr(idx, l);
                    cursor.count += taken.count;
                    self.on_take(idx, &taken);
                }
            }
        }
        self.inv.carried = cursor;
    }

    fn quick_craft(&mut self, slot: i16, button: u8, drag: &mut DragState) -> Result<(), InvalidClick> {
        let prev = drag.event;
        let ev = button & 3;
        drag.event = ev;
        let reset = |d: &mut DragState| *d = DragState::default();
        if (prev != 1 || ev != 2) && prev != ev {
            reset(drag);
            return Ok(());
        }
        if self.inv.carried.is_empty() {
            reset(drag);
            return Ok(());
        }
        match ev {
            0 => {
                let mode = (button >> 2) & 3;
                if mode == 0 || mode == 1 || (mode == 2 && self.creative) {
                    drag.mode = mode;
                    drag.event = 1;
                    drag.slots.clear();
                } else {
                    reset(drag);
                }
            }
            1 => {
                if slot < 0 || slot as usize >= self.len() {
                    return Err(InvalidClick);
                }
                let i = slot as usize;
                let c = self.inv.carried.clone();
                if self.can_add(i, &c)
                    && self.may_place(i, &c)
                    && (drag.mode == 2 || c.count as usize > drag.slots.len())
                    && !self.is_grid_or_result(i)
                    && !drag.slots.contains(&i)
                {
                    drag.slots.push(i);
                }
            }
            2 => {
                if !drag.slots.is_empty() {
                    let base = self.inv.carried.clone();
                    let mut remaining = base.count as i32;
                    let slots = drag.slots.clone();
                    for i in slots {
                        let c = self.inv.carried.clone();
                        if self.can_add(i, &c) && self.may_place(i, &c) && (drag.mode == 2 || c.count as usize >= drag.slots.len()) {
                            let existing = self.get(i).count as i32;
                            let mut per = match drag.mode {
                                0 => (base.count as usize / drag.slots.len()) as i32,
                                1 => 1,
                                _ => base.max_stack() as i32,
                            };
                            per += existing;
                            let cap = (base.max_stack() as i32).min(self.limit(i, &base) as i32);
                            per = per.min(cap);
                            remaining -= per - existing;
                            self.set(i, base.clone().with_count(per.clamp(0, 64) as u8));
                        }
                    }
                    self.inv.carried = base.with_count(remaining.clamp(0, 64) as u8);
                }
                reset(drag);
            }
            _ => reset(drag),
        }
        Ok(())
    }

    /// `canAddItemToSlot(slot, stack, true)`.
    fn can_add(&self, i: usize, s: &ItemStack) -> bool {
        let cur = self.get(i);
        if cur.is_empty() {
            return true;
        }
        cur.can_stack_with(s) && cur.count <= s.max_stack()
    }
}

/// Réalise un clic sur la fenêtre 0 (inventaire joueur).
pub fn click_player_window(
    inv: &mut PlayerInventory,
    creative: bool,
    slot: i16,
    button: u8,
    mode: ClickMode,
    drag: &mut DragState,
) -> Result<ClickOutcome, InvalidClick> {
    let mut empty: [ItemStack; 0] = [];
    let mut w = Window::new(WindowType::Player, inv, &mut empty, creative);
    w.click(slot, button, mode, drag)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(inv: &PlayerInventory) -> u32 {
        (0..INV_SIZE).map(|i| inv.get(i).count as u32).sum::<u32>() + inv.carried.count as u32
    }

    fn click(inv: &mut PlayerInventory, slot: i16, button: u8, mode: ClickMode, d: &mut DragState) -> ClickOutcome {
        click_player_window(inv, false, slot, button, mode, d).expect("clic valide")
    }

    #[test]
    fn pickup_place_split_and_swap() {
        let mut inv = PlayerInventory::new();
        let mut d = DragState::default();
        inv.main[9] = ItemStack::of("dirt", 33);
        // Clic droit : moitié (17).
        click(&mut inv, 9, 1, ClickMode::Pickup, &mut d);
        assert_eq!(inv.carried.count, 17);
        assert_eq!(inv.main[9].count, 16);
        // Clic droit sur slot vide : pose 1.
        click(&mut inv, 10, 1, ClickMode::Pickup, &mut d);
        assert_eq!(inv.main[10].count, 1);
        assert_eq!(inv.carried.count, 16);
        // Clic gauche sur même objet : fusion.
        click(&mut inv, 9, 0, ClickMode::Pickup, &mut d);
        assert_eq!(inv.main[9].count, 32);
        assert!(inv.carried.is_empty());
        // Échange curseur <-> slot d'objets différents.
        inv.main[11] = ItemStack::of("stone", 5);
        click(&mut inv, 11, 0, ClickMode::Pickup, &mut d);
        click(&mut inv, 9, 0, ClickMode::Pickup, &mut d);
        assert_eq!(inv.main[9].name(), "stone");
        assert_eq!(inv.carried.name(), "dirt");
        assert_eq!(inv.carried.count, 32);
        click(&mut inv, 11, 0, ClickMode::Pickup, &mut d);
        // Touche numérique : slot 9 (pierre) <-> barre 0.
        click(&mut inv, 9, 0, ClickMode::Swap, &mut d);
        assert_eq!(inv.main[0].name(), "stone");
        assert!(inv.main[9].is_empty());
        assert_eq!(total(&inv), 38);
    }

    #[test]
    fn double_click_gathers_and_drag_distributes() {
        let mut inv = PlayerInventory::new();
        let mut d = DragState::default();
        inv.main[9] = ItemStack::of("cobblestone", 10);
        inv.main[12] = ItemStack::of("cobblestone", 20);
        inv.main[20] = ItemStack::of("cobblestone", 64);
        inv.main[0] = ItemStack::of("cobblestone", 3);
        click(&mut inv, 9, 0, ClickMode::Pickup, &mut d);
        // Double-clic : rassemble jusqu'à 64, les piles pleines en dernier.
        click(&mut inv, 9, 0, ClickMode::PickupAll, &mut d);
        assert_eq!(inv.carried.count, 64);
        assert_eq!(inv.main[20].count, 33, "pile pleine entamée en second passage");
        assert_eq!(total(&inv), 97);
        // Glisser répartition égale sur 3 slots : 21 chacun, reste 1.
        for (b, s) in [(0u8, -999i16), (1, 30), (1, 31), (1, 32), (2, -999)] {
            click(&mut inv, s, b, ClickMode::QuickCraft, &mut d);
        }
        assert_eq!(inv.main[30].count, 21);
        assert_eq!(inv.main[32].count, 21);
        assert_eq!(inv.carried.count, 1);
        assert_eq!(total(&inv), 97);
    }

    #[test]
    fn shift_click_routes_like_vanilla() {
        let mut inv = PlayerInventory::new();
        let mut d = DragState::default();
        inv.main[10] = ItemStack::of("dirt", 64);
        // Inventaire principal -> barre rapide.
        click(&mut inv, 10, 0, ClickMode::QuickMove, &mut d);
        assert_eq!(inv.main[0].count, 64);
        // Barre -> principal.
        click(&mut inv, 36, 0, ClickMode::QuickMove, &mut d);
        assert_eq!(inv.main[9].count, 64);
        // Armure -> slot d'armure.
        inv.main[3] = ItemStack::of("iron_helmet", 1);
        click(&mut inv, 39, 0, ClickMode::QuickMove, &mut d);
        assert_eq!(inv.armor[3].name(), "iron_helmet");
        // Le casque ne va pas dans le slot des bottes.
        inv.carried = ItemStack::of("iron_helmet", 1);
        click(&mut inv, 8, 0, ClickMode::Pickup, &mut d);
        assert!(inv.armor[0].is_empty());
        assert_eq!(inv.carried.name(), "iron_helmet");
    }

    #[test]
    fn crafting_in_player_grid_no_duplication() {
        let mut inv = PlayerInventory::new();
        let mut d = DragState::default();
        inv.craft[0] = ItemStack::of("oak_log", 3);
        assert_eq!(inv.window_slots()[0].name(), "oak_planks");
        // Prise du résultat : 4 planches, 1 bûche consommée.
        click(&mut inv, 0, 0, ClickMode::Pickup, &mut d);
        assert_eq!(inv.carried.count, 4);
        assert_eq!(inv.craft[0].count, 2);
        // Clic droit avec curseur du même objet : ajoute une fabrication complète.
        click(&mut inv, 0, 1, ClickMode::Pickup, &mut d);
        assert_eq!(inv.carried.count, 8);
        assert_eq!(inv.craft[0].count, 1);
        click(&mut inv, 20, 0, ClickMode::Pickup, &mut d);
        // Shift-clic : fabrication en masse de la dernière bûche.
        inv.craft[0] = ItemStack::of("oak_log", 5);
        click(&mut inv, 0, 0, ClickMode::QuickMove, &mut d);
        assert!(inv.craft[0].is_empty());
        assert_eq!(inv.count(registry().item_id("oak_planks")), 8 + 20);
        assert!(inv.window_slots()[0].is_empty());
        // Résultat non déposable.
        inv.carried = ItemStack::of("dirt", 1);
        click(&mut inv, 0, 0, ClickMode::Pickup, &mut d);
        assert_eq!(inv.carried.name(), "dirt");
    }

    #[test]
    fn crafting_table_window_chain_and_atomicity() {
        let mut inv = PlayerInventory::new();
        let mut grid = vec![ItemStack::EMPTY; 9];
        let mut d = DragState::default();
        inv.main[0] = ItemStack::of("oak_planks", 3);
        inv.main[1] = ItemStack::of("stick", 2);
        let mut w = Window::new(WindowType::Crafting, &mut inv, &mut grid, false);
        // Établi : 0 résultat, 1-9 grille, 10-36 principal, 37-45 barre.
        w.click(37, 0, ClickMode::Pickup, &mut d).unwrap();
        for s in [1, 2, 3] {
            w.click(s, 1, ClickMode::Pickup, &mut d).unwrap();
        }
        w.click(38, 0, ClickMode::Pickup, &mut d).unwrap();
        w.click(5, 1, ClickMode::Pickup, &mut d).unwrap();
        w.click(8, 1, ClickMode::Pickup, &mut d).unwrap();
        assert_eq!(w.get(0).name(), "wooden_pickaxe");
        // Recette incomplète : retirer un bâton annule le résultat (pas de consommation).
        w.click(8, 0, ClickMode::Pickup, &mut d).unwrap();
        assert!(w.get(0).is_empty());
        w.click(8, 0, ClickMode::Pickup, &mut d).unwrap();
        let out = w.click(0, 0, ClickMode::QuickMove, &mut d).unwrap();
        assert_eq!(out.crafted, 1);
        drop(w);
        assert_eq!(inv.count(registry().item_id("wooden_pickaxe")), 1);
        assert!(grid.iter().all(|s| s.is_empty()));
        assert_eq!(inv.count(registry().item_id("oak_planks")), 0);
    }

    #[test]
    fn invalid_clicks_are_rejected() {
        let mut inv = PlayerInventory::new();
        let mut d = DragState::default();
        assert!(click_player_window(&mut inv, false, 46, 0, ClickMode::Pickup, &mut d).is_err());
        assert!(click_player_window(&mut inv, false, -5, 0, ClickMode::Pickup, &mut d).is_err());
        assert!(click_player_window(&mut inv, false, 9, 12, ClickMode::Swap, &mut d).is_err());
        // Clone hors créatif : aucun effet.
        inv.main[9] = ItemStack::of("dirt", 1);
        click_player_window(&mut inv, false, 9, 2, ClickMode::Clone, &mut d).unwrap();
        assert!(inv.carried.is_empty());
        click_player_window(&mut inv, true, 9, 2, ClickMode::Clone, &mut d).unwrap();
        assert_eq!(inv.carried.count, 64);
    }

    #[test]
    fn add_prefers_existing_stacks_then_hotbar() {
        let mut inv = PlayerInventory::new();
        inv.main[20] = ItemStack::of("dirt", 60);
        let left = inv.add(ItemStack::of("dirt", 10));
        assert!(left.is_empty());
        assert_eq!(inv.main[20].count, 64);
        assert_eq!(inv.main[0].count, 6);
        let mut full = PlayerInventory::new();
        for s in full.main.iter_mut() {
            *s = ItemStack::of("stone", 64);
        }
        assert_eq!(full.add(ItemStack::of("dirt", 5)).count, 5);
    }
}
