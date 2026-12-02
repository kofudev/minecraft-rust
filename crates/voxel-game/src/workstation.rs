//! Logique joueur des postes de travail (enchantement, enclume, alambic) et des effets de potion.
//! Les structures (`PlayerState`, `OpenWindow`) sont dans `player.rs` ; ce module n'ajoute que des méthodes.

use crate::anvil::{self, AnvilResult};
use crate::enchanting::{self, JavaRandom};
use crate::inventory::WindowType;
use crate::level::{Level, UPDATE_NEIGHBORS};
use crate::physics::{self, FluidKind};
use crate::player::{DamageCause, OpenWindow, PlayerState, WindowSource};
use crate::potion::{self, ActiveEffect};
use voxel_core::registry::{registry, AIR};
use voxel_core::{Aabb, BlockGetter, BlockStateId, GameMode, Hand, ItemStack};
use voxel_net::{ChatKind, SoundCategory, S2C};

/// Le bloc ouvert correspond-il encore à la fenêtre ?
pub fn block_matches(state: BlockStateId, ty: WindowType) -> bool {
    let n = registry().block_of(state).name.as_str();
    match ty {
        WindowType::Enchanting => n == "enchanting_table",
        WindowType::Anvil => anvil::is_anvil(n),
        _ => false,
    }
}

/// Vitesse de marche d'après les effets (`MODIFIER` multiplicatifs vitesse +20 %/niveau, lenteur -15 %/niveau).
pub fn walk_speed_for(effects: &[ActiveEffect]) -> f32 {
    let mut f = 1.0f32;
    for e in effects {
        match potion::effect_name(e.id) {
            "speed" => f *= 1.0 + 0.2 * (e.amp as f32 + 1.0),
            "slowness" => f *= (1.0 - 0.15 * (e.amp as f32 + 1.0)).max(0.0),
            _ => {}
        }
    }
    0.1 * f
}

impl PlayerState {
    /// `addExperienceLevel` (niveaux négatifs : coût).
    pub fn add_levels(&mut self, n: i32) {
        let l = self.xp_level as i64 + n as i64;
        if l < 0 {
            self.xp_level = 0;
            self.xp_progress = 0.0;
            self.xp_total = 0;
        } else {
            self.xp_level = l as u32;
        }
    }

    fn workstation_items(&self) -> Option<(WindowType, voxel_core::BlockPos, Vec<ItemStack>)> {
        let w = self.window.as_ref()?;
        match &w.source {
            WindowSource::Workstation { pos, items } => Some((w.ty, *pos, items.clone())),
            _ => None,
        }
    }

    /// Après un clic valide : recalcul du résultat d'enclume, facturation, usure du bloc.
    pub fn after_workstation_click(
        &mut self,
        level: &mut Level,
        w: &OpenWindow,
        ext: &mut [ItemStack],
        pre: Option<AnvilResult>,
        taken: bool,
    ) {
        if w.ty != WindowType::Anvil {
            return;
        }
        let creative = self.creative();
        if taken {
            if let Some(res) = pre {
                if !creative {
                    self.add_levels(-res.cost);
                }
                let (l, r) = ext.split_at_mut(1);
                anvil::consume_inputs(&mut l[0], &mut r[0], res.material);
                if let WindowSource::Workstation { pos, .. } = &w.source {
                    let pos = *pos;
                    if !creative && level.rng.next_f32() < 0.12 {
                        let st = level.get(pos);
                        match anvil::damaged_state(st) {
                            Some(ns) => {
                                level.set_block(pos, ns, UPDATE_NEIGHBORS);
                                level.play_sound(pos.center(), "block.anvil.use", SoundCategory::Blocks, 1.0, 1.0, None);
                            }
                            None => {
                                // Détruite : la fenêtre se fermera au prochain tick (bloc disparu).
                                level.set_block(pos, AIR, UPDATE_NEIGHBORS);
                                level.play_sound(pos.center(), "block.anvil.destroy", SoundCategory::Blocks, 1.0, 1.0, None);
                            }
                        }
                    } else {
                        level.play_sound(pos.center(), "block.anvil.use", SoundCategory::Blocks, 0.5, 1.0, None);
                    }
                }
            }
        }
        ext[2] = anvil::compute(&ext[0], &ext[1], creative, &w.rename).output;
    }

    /// `C2S::RenameItem` : nouveau texte du champ de l'enclume (`RepairContainer.setItemName`), recalcul du résultat.
    pub fn rename_item(&mut self, level: &Level, name: &str) {
        let creative = self.creative();
        let Some(w) = self.window.as_mut() else { return };
        if w.ty != WindowType::Anvil {
            return;
        }
        // Trop long : ignoré (le nom précédent reste, comme `validateName` vanilla).
        let Some(n) = anvil::sanitize_name(name) else { return };
        w.rename = n;
        let rename = w.rename.clone();
        if let WindowSource::Workstation { items, .. } = &mut w.source {
            if items.len() >= 3 {
                items[2] = anvil::compute(&items[0], &items[1], creative, &rename).output;
            }
        }
        self.send_window(level);
        self.sync_window_props(level);
    }

    /// Propriétés de fenêtre (offres d'enchantement, coût d'enclume, progression de l'alambic).
    pub fn sync_window_props(&mut self, level: &Level) {
        let Some(w) = self.window.clone() else { return };
        let creative = self.creative();
        let (props, n): ([i16; 10], usize) = match w.ty {
            WindowType::Enchanting => {
                let Some((_, pos, items)) = self.workstation_items() else { return };
                let shelves = enchanting::count_bookshelves(level, pos);
                (enchanting::compute_offers(&items[0], shelves, self.xp_seed).properties(self.xp_seed), 10)
            }
            WindowType::Anvil => {
                let Some((_, _, items)) = self.workstation_items() else { return };
                let mut p = [0i16; 10];
                p[0] = anvil::compute(&items[0], &items[1], creative, &w.rename).cost as i16;
                (p, 1)
            }
            WindowType::Brewing => {
                let WindowSource::Blocks(ps) = &w.source else { return };
                let Some(be) = level.block_entity(ps[0]) else { return };
                let b = crate::brewing::window_properties(be);
                let mut p = [0i16; 10];
                p[..2].copy_from_slice(&b);
                (p, 2)
            }
            _ => return,
        };
        for (i, (&v, &last)) in props.iter().zip(w.last_props.iter()).enumerate().take(n) {
            if v != last {
                self.out.push(S2C::WindowProperty { window: w.id, property: i as u16, value: v });
            }
        }
        if let Some(ww) = self.window.as_mut() {
            ww.last_props[..n].copy_from_slice(&props[..n]);
        }
        // Mise à jour du résultat d'enclume après changement de niveaux (affichage « Trop cher »).
    }

    /// `C2S::WindowButton` : bouton d'offre de la table d'enchantement (`enchantItem`).
    pub fn handle_window_button(&mut self, level: &mut Level, window: u8, button: u8) {
        let Some(w) = self.window.clone() else { return };
        if w.id != window || w.ty != WindowType::Enchanting || self.dead || button > 2 {
            return;
        }
        let Some((_, pos, mut items)) = self.workstation_items() else { return };
        let id = button as usize;
        let i = id as i32 + 1;
        let creative = self.creative();
        let lapis = items[1].name() == "lapis_lazuli" && items[1].count as i32 >= i;
        if !lapis && !creative {
            return;
        }
        let offers = enchanting::compute_offers(&items[0], enchanting::count_bookshelves(level, pos), self.xp_seed);
        let cost = offers.cost[id];
        let lv = self.xp_level as i32;
        if cost <= 0 || items[0].is_empty() || !(creative || (lv >= i && lv >= cost)) {
            return;
        }
        let list = enchanting::enchantment_list(&mut JavaRandom::new(0), self.xp_seed, &items[0], id, cost);
        if list.is_empty() {
            return;
        }
        self.add_levels(-i); // `PlayerEntity.onEnchant`
        items[0] = enchanting::apply(&items[0], &list);
        if !creative {
            items[1].shrink(i as u8);
        }
        self.xp_seed = level.rng.next_u32() as i32;
        let pitch = level.rng.next_f32() * 0.1 + 0.9;
        level.play_sound(pos.center(), "block.enchantment_table.use", SoundCategory::Blocks, 1.0, pitch, None);
        if let Some(ww) = self.window.as_mut() {
            if let WindowSource::Workstation { items: it, .. } = &mut ww.source {
                *it = items;
            }
        }
        self.send_window(level);
    }

    // ------------------------------------------------------------------ effets

    pub fn effect_amp(&self, name: &str) -> Option<u8> {
        let id = potion::effect_id(name)?;
        self.effects.iter().find(|e| e.id == id).map(|e| e.amp)
    }

    /// Ajoute un effet (le plus fort ou le plus long l'emporte, comme `addPotionEffect`).
    pub fn add_effect(&mut self, name: &str, duration: i32, amp: u8) {
        let Some(id) = potion::effect_id(name) else { return };
        if let Some(cur) = self.effects.iter_mut().find(|e| e.id == id) {
            if cur.amp > amp || (cur.amp == amp && cur.duration >= duration) {
                return;
            }
            cur.amp = amp;
            cur.duration = duration;
        } else {
            self.effects.push(ActiveEffect { id, amp, duration });
        }
        self.out.push(S2C::Effect { id, amplifier: amp, duration, remove: false });
    }

    /// `/effect give` : les effets instantanés s'appliquent une fois, les autres sont ajoutés (remplacés
    /// sans condition, contrairement à `add_effect`, comme `LivingEntity.addPotionEffect` via la commande).
    pub fn give_effect(&mut self, level: &mut Level, name: &str, duration: i32, amp: u8) -> bool {
        let Some(id) = potion::effect_id(name) else { return false };
        let n = potion::effect_name(id);
        if matches!(n, "instant_health" | "instant_damage") {
            self.apply_instant(level, n, amp);
            return true;
        }
        self.effects.retain(|e| e.id != id);
        self.effects.push(ActiveEffect { id, amp, duration });
        self.out.push(S2C::Effect { id, amplifier: amp, duration, remove: false });
        true
    }

    /// `/effect clear <joueur> <effet>` : retire un effet précis ; faux s'il n'était pas actif.
    pub fn remove_effect(&mut self, name: &str) -> bool {
        let Some(id) = potion::effect_id(name) else { return false };
        let had = self.effects.iter().any(|e| e.id == id);
        self.effects.retain(|e| e.id != id);
        if had {
            self.out.push(S2C::Effect { id, amplifier: 0, duration: 0, remove: true });
        }
        had
    }

    pub fn clear_effects(&mut self) {
        for e in std::mem::take(&mut self.effects) {
            self.out.push(S2C::Effect { id: e.id, amplifier: 0, duration: 0, remove: true });
        }
    }

    /// Effet instantané (soin / dégâts magiques).
    fn apply_instant(&mut self, level: &mut Level, name: &str, amp: u8) {
        match name {
            "instant_health" => self.health = (self.health + (4i32 << amp.min(10)) as f32).min(20.0),
            "instant_damage" => {
                self.damage(level, (6i32 << amp.min(10)) as f32, DamageCause::Magic);
            }
            _ => {}
        }
    }

    /// `LivingEntity.updatePotionEffects` (régénération, poison, vitesse).
    pub fn tick_effects(&mut self, level: &mut Level) {
        if !self.effects.is_empty() {
            let list = std::mem::take(&mut self.effects);
            let mut keep = Vec::with_capacity(list.len());
            for mut e in list {
                let name = potion::effect_name(e.id);
                let ready = |k: i32| if k > 0 { e.duration % k == 0 } else { true };
                match name {
                    "regeneration" if ready(50 >> e.amp.min(10)) && self.health > 0.0 && self.health < 20.0 => {
                        self.health = (self.health + 1.0).min(20.0);
                    }
                    "poison" if ready(25 >> e.amp.min(10)) && self.health > 1.0 => {
                        self.damage(level, 1.0, DamageCause::Magic);
                    }
                    // `Effect.performEffect` 1.16.5 : wither 1 dégât toutes les 40 >> amp ticks (peut tuer).
                    "wither" if ready(40 >> e.amp.min(10)) => {
                        self.damage(level, 1.0, DamageCause::Magic);
                    }
                    // Faim : épuisement 0,005 × (amp + 1) par tick.
                    "hunger" => {
                        self.exhaustion += 0.005 * (e.amp as f32 + 1.0);
                    }
                    _ => {}
                }
                e.duration -= 1;
                if e.duration > 0 {
                    keep.push(e);
                } else {
                    self.out.push(S2C::Effect { id: e.id, amplifier: 0, duration: 0, remove: true });
                }
            }
            // `damage` peut avoir vidé les effets (mort) : ne les restaure pas.
            if !self.dead {
                self.effects = keep;
            }
        }
        let ws = walk_speed_for(&self.effects);
        if (self.abilities.walk_speed - ws).abs() > 1e-6 {
            self.abilities.walk_speed = ws;
            self.send_abilities();
        }
    }

    /// Fin de la consommation d'une potion ou d'un seau de lait.
    pub fn finish_drink(&mut self, level: &mut Level, cur: &ItemStack, hand: Hand) {
        let milk = cur.name() == "milk_bucket";
        if milk {
            self.clear_effects();
        } else if let Some(p) = potion::potion_of(cur) {
            for (name, dur, amp) in potion::potion_effects(p) {
                if dur <= 1 {
                    self.apply_instant(level, name, amp);
                } else {
                    self.add_effect(name, dur, amp);
                }
            }
        }
        let pitch = level.rng.next_f32() * 0.1 + 0.9;
        level.play_sound(self.body.pos, "entity.generic.drink", SoundCategory::Players, 0.5, pitch, None);
        if self.mode == GameMode::Creative {
            return;
        }
        let empty = ItemStack::of(if milk { "bucket" } else { "glass_bottle" }, 1);
        let st = self.inv.hand_mut(hand);
        st.shrink(1);
        if st.is_empty() {
            *st = empty;
        } else {
            let left = self.inv.add(empty);
            if !left.is_empty() {
                self.drop_stack(level, left, false);
            }
        }
        self.send_inventory();
    }

    /// Bouteille vide utilisée sur de l'eau : bouteille d'eau (`GlassBottleItem`).
    pub fn fill_glass_bottle(&mut self, level: &mut Level, hand: Hand) {
        let eye = self.eye();
        let dir = self.body.look_dir();
        let hit = voxel_core::raycast::raycast(level, eye, dir, 5.0, &mut |p, s, out| {
            if physics::fluid_at(level, p).map(|f| f.kind == FluidKind::Water).unwrap_or(false) {
                out.push(Aabb::UNIT);
            } else {
                out.extend_from_slice(registry().collision_shape(s));
            }
        });
        let Some(h) = hit else { return };
        if !physics::fluid_at(level, h.pos).map(|f| f.kind == FluidKind::Water).unwrap_or(false) {
            return;
        }
        level.play_sound(self.body.pos, "item.bottle.fill", SoundCategory::Players, 1.0, 1.0, None);
        let water = potion::make_potion("potion", "water");
        if self.creative() {
            let left = self.inv.add(water);
            let _ = left;
        } else {
            let st = self.inv.hand_mut(hand);
            st.shrink(1);
            if st.is_empty() {
                *st = water;
            } else {
                let left = self.inv.add(water);
                if !left.is_empty() {
                    self.drop_stack(level, left, false);
                }
            }
        }
        self.send_inventory();
    }

    /// Message d'action : coût d'enclume trop élevé, etc. (réservé).
    #[allow(dead_code)]
    fn action_bar(&mut self, text: &str) {
        self.out.push(S2C::Chat { text: text.into(), kind: ChatKind::ActionBar });
    }
}
