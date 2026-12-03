//! HUD vanilla (`InGameHud` 1.16.5) : réticule, barre d'action, santé, faim, armure, air,
//! expérience, nom de l'objet, barre d'action, titres, tchat, liste des joueurs, écran F3.
use super::{argb, Blend, TexId, Ui};
use crate::game::player::{Target, MAX_AIR};
use crate::game::session::Session;
use crate::settings::Settings;
use voxel_core::{registry, BlockGetter, BlockPos, GameMode, ItemStack};

/// `java.util.Random` (LCG 48 bits) pour reproduire les secousses vanilla des icônes.
pub struct JavaRandom(u64);

impl JavaRandom {
    pub fn new(seed: i64) -> Self {
        JavaRandom((seed as u64 ^ 0x5DEE_CE66D) & ((1 << 48) - 1))
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEE_CE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i64 as i32
    }
    pub fn next_int(&mut self, bound: i32) -> i32 {
        if bound <= 0 {
            return 0;
        }
        if (bound as u32).is_power_of_two() {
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
}

/// Points d'armure vanilla par pièce (attribut `generic.armor`).
pub fn armor_points(stack: &ItemStack) -> i32 {
    let n = stack.name();
    let (mat, piece) = match n.rsplit_once('_') {
        Some(p) => p,
        None => return 0,
    };
    let v: [i32; 4] = match mat {
        "leather" => [1, 3, 2, 1],
        "chainmail" => [2, 5, 4, 1],
        "iron" => [2, 6, 5, 2],
        "golden" => [2, 5, 3, 1],
        "diamond" | "netherite" => [3, 8, 6, 3],
        "turtle" if piece == "helmet" => [2, 0, 0, 0],
        _ => return 0,
    };
    match piece {
        "helmet" => v[0],
        "chestplate" => v[1],
        "leggings" => v[2],
        "boots" => v[3],
        _ => 0,
    }
}

/// État persistant du HUD (clignotement des cœurs, fondu du nom de l'objet...).
pub struct Hud {
    pub ticks: u64,
    last_health: i32,
    render_health: i32,
    last_check_ms: u64,
    heart_jump_end: u64,
    held_fade: i32,
    last_held: ItemStack,
    pub vignette: f32,
}

/// Informations de l'écran de débogage fournies par l'application.
pub struct DebugInfo {
    pub fps: u32,
    pub frame_ms: f32,
    pub renderer: (usize, usize, usize),
    pub window: (u32, u32),
    pub gpu: String,
    pub backend: String,
}

impl Default for Hud {
    fn default() -> Self {
        Self::new()
    }
}

impl Hud {
    pub fn new() -> Self {
        Hud {
            ticks: 0,
            last_health: 20,
            render_health: 20,
            last_check_ms: 0,
            heart_jump_end: 0,
            held_fade: 0,
            last_held: ItemStack::EMPTY,
            vignette: 0.0,
        }
    }

    /// Tick HUD (20 Hz).
    pub fn tick(&mut self, s: &Session) {
        self.ticks += 1;
        let held = s.held().clone();
        if held.is_empty() {
            self.held_fade = 0;
        } else if self.last_held.is_empty() || held.item != self.last_held.item || held.display_name() != self.last_held.display_name() {
            self.held_fade = 40;
        } else if self.held_fade > 0 {
            self.held_fade -= 1;
        }
        self.last_held = held;
        // Vignette : obscurité à la position du joueur (`updateVignetteDarkness`).
        let p = BlockPos::from_vec(s.player.body.eye_pos());
        let light = s.world.sky_light(p).max(s.world.block_light(p)) as f32 / 15.0;
        let brightness = light / (3.0 - 2.0 * light);
        let f = (1.0 - brightness).clamp(0.0, 1.0);
        self.vignette += (f - self.vignette) * 0.01;
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        ui: &mut Ui,
        s: &Session,
        settings: &Settings,
        now_ms: u64,
        show_debug: bool,
        third_person: bool,
        debug: &DebugInfo,
        show_player_list: bool,
    ) {
        let (w, h) = (ui.w(), ui.h());
        if settings.fancy_graphics && ui.assets.textures.contains_key("misc/vignette") {
            let t = ui.tex("misc/vignette");
            let v = (self.vignette.clamp(0.0, 1.0) * 255.0) as u8;
            ui.d.blit_blend(t, Blend::Darken, 0.0, 0.0, w as f32, h as f32, [0.0, 0.0, 1.0, 1.0], [v, v, v, 255]);
        }
        if !third_person {
            if s.inventory[5].name() == "carved_pumpkin" && ui.assets.textures.contains_key("misc/pumpkinblur") {
                let t = ui.tex("misc/pumpkinblur");
                ui.d.blit_blend(t, Blend::Alpha, 0.0, 0.0, w as f32, h as f32, [0.0, 0.0, 1.0, 1.0], [255; 4]);
            }
            if s.player.eye_in_water && ui.assets.textures.contains_key("misc/underwater") {
                // Surimpression sous l'eau (InGameOverlayRenderer.renderUnderwaterOverlay).
                let t = ui.tex("misc/underwater");
                let ox = -s.player.yaw / 64.0;
                let oy = s.player.pitch / 64.0;
                ui.d.blit_blend(
                    t,
                    Blend::Alpha,
                    0.0,
                    0.0,
                    w as f32,
                    h as f32,
                    [ox, oy, ox + 4.0 * w as f32 / h as f32, oy + 4.0],
                    [255, 255, 255, 26],
                );
            }
        }
        render_boss_bars(ui, s);
        let icons = ui.tex("gui/icons");
        // Réticule (inversion des couleurs) et indicateur d'attaque.
        if !third_person && !show_debug {
            ui.d.blit_blend(
                icons,
                Blend::Invert,
                ((w - 15) / 2) as f32,
                ((h - 15) / 2) as f32,
                15.0,
                15.0,
                [0.0, 0.0, 15.0 / 256.0, 15.0 / 256.0],
                [255; 4],
            );
            if settings.attack_indicator == 1 {
                let f = s.player.attack_cooldown(s.held(), ui.partial);
                let (k, j) = (w / 2 - 8, h / 2 - 7 + 16);
                let on_entity = matches!(s.player.target, Some(Target::Entity(..)));
                let uv = |u: i32, v: i32, ww: i32, hh: i32| {
                    [u as f32 / 256.0, v as f32 / 256.0, (u + ww) as f32 / 256.0, (v + hh) as f32 / 256.0]
                };
                if on_entity && f >= 1.0 && s.player.attack_ticks > 5 {
                    ui.d.blit_blend(icons, Blend::Invert, k as f32, j as f32, 16.0, 16.0, uv(68, 94, 16, 16), [255; 4]);
                } else if f < 1.0 {
                    let l = (f * 17.0) as i32;
                    ui.d.blit_blend(icons, Blend::Invert, k as f32, j as f32, 16.0, 4.0, uv(36, 94, 16, 4), [255; 4]);
                    ui.d.blit_blend(icons, Blend::Invert, k as f32, j as f32, l as f32, 4.0, uv(52, 94, l, 4), [255; 4]);
                }
            }
        } else if show_debug && !third_person {
            // Axes de débogage remplacés par un réticule simple en mode F3.
            ui.d.blit_blend(
                icons,
                Blend::Invert,
                ((w - 15) / 2) as f32,
                ((h - 15) / 2) as f32,
                15.0,
                15.0,
                [0.0, 0.0, 15.0 / 256.0, 15.0 / 256.0],
                [255; 4],
            );
        }
        if s.game_mode != GameMode::Spectator {
            self.render_hotbar(ui, s, settings);
        }
        if s.has_status_bars() {
            self.render_status(ui, s, now_ms);
            // Barre d'expérience.
            let x = w / 2 - 91;
            let l = (s.xp_progress.clamp(0.0, 1.0) * 183.0) as i32;
            let m = h - 32 + 3;
            ui.d.blit(icons, x, m, 0, 64, 182, 5);
            if l > 0 {
                ui.d.blit(icons, x, m, 0, 69, l.min(182), 5);
            }
            if s.xp_level > 0 {
                let t = s.xp_level.to_string();
                let n = (w - ui.width(&t)) / 2;
                let o = h - 31 - 4;
                for (dx, dy) in [(1, 0), (-1, 0), (0, 1), (0, -1)] {
                    ui.text_flat(&t, n + dx, o + dy, 0xFF00_0000);
                }
                ui.text_flat(&t, n, o, 0xFF80_FF20);
            }
        }
        // Nom de l'objet tenu (fondu sur 10 ticks).
        if self.held_fade > 0 && !s.held().is_empty() {
            let name = crate::gui::item::stack_display_name(s.held());
            let custom = s.held().tag.as_ref().and_then(|t| t.display_name.as_ref()).is_some();
            let text = if custom { format!("§o{name}") } else { name };
            let a = ((self.held_fade * 256) / 10).min(255);
            if a > 0 {
                let y = h - 59 + if s.has_status_bars() { 0 } else { 14 };
                let tw = ui.width(&text);
                ui.text(&text, (w - tw) / 2, y, 0xFFFFFF | ((a as u32) << 24));
            }
        }
        // Barre d'action (overlay message).
        if let Some((msg, rem)) = &s.action_bar {
            let a = ((*rem as f32 - ui.partial) * 255.0 / 20.0).min(255.0) as i32;
            if a > 8 {
                let tw = ui.width(msg);
                ui.text(msg, w / 2 - tw / 2, h - 68 - 4, 0xFFFFFF | ((a as u32) << 24));
            }
        }
        if let Some(t) = &s.title {
            let rem = t.remaining as f32 - ui.partial;
            let a = if rem > 90.0 {
                (100.0 - rem) / 10.0
            } else if rem < 20.0 {
                rem / 20.0
            } else {
                1.0
            };
            let a = (a.clamp(0.0, 1.0) * 255.0) as u32;
            if a > 8 {
                for (txt, scale, dy) in [(&t.title, 4.0f32, -10.0f32), (&t.subtitle, 2.0, 5.0)] {
                    if txt.is_empty() {
                        continue;
                    }
                    let start = ui.d.verts.len();
                    let tw = ui.width(txt) as f32;
                    super::text::draw(ui.d, &ui.assets.font, txt, -tw / 2.0, dy, 0xFFFFFF | (a << 24), true);
                    for v in &mut ui.d.verts[start..] {
                        v.pos = [w as f32 / 2.0 + v.pos[0] * scale, h as f32 / 2.0 + v.pos[1] * scale];
                    }
                }
            }
        }
        self.render_chat(ui, s, false);
        if show_player_list {
            render_player_list(ui, s);
        }
        if show_debug {
            render_debug(ui, s, debug, settings);
        }
    }

    fn render_hotbar(&self, ui: &mut Ui, s: &Session, settings: &Settings) {
        let (w, h) = (ui.w(), ui.h());
        let t = ui.tex("gui/widgets");
        let i = w / 2;
        ui.d.blit(t, i - 91, h - 22, 0, 0, 182, 22);
        ui.d.blit(t, i - 91 - 1 + s.selected as i32 * 20, h - 22 - 1, 0, 22, 24, 22);
        let off = s.offhand().clone();
        if !off.is_empty() {
            ui.d.blit(t, i - 91 - 29, h - 23, 24, 22, 29, 24);
        }
        for slot in 0..9 {
            let st = &s.inventory[36 + slot];
            let x = i - 90 + slot as i32 * 20 + 2;
            ui.item_with_overlay(st, x, h - 16 - 3);
        }
        if !off.is_empty() {
            ui.item_with_overlay(&off, i - 91 - 26, h - 16 - 3);
        }
        if settings.attack_indicator == 2 {
            let f = s.player.attack_cooldown(s.held(), ui.partial);
            if f < 1.0 {
                let icons = ui.tex("gui/icons");
                let (p, o) = (i + 91 + 6, h - 20);
                let q = (f * 19.0) as i32;
                ui.d.blit(icons, p, o, 0, 94, 18, 18);
                ui.d.blit(icons, p, o + 18 - q, 18, 112 - q, 18, q);
            }
        }
    }

    /// Cœurs, armure, faim, air (`InGameHud.renderStatusBars`).
    fn render_status(&mut self, ui: &mut Ui, s: &Session, now_ms: u64) {
        let (w, h) = (ui.w(), ui.h());
        let icons = ui.tex("gui/icons");
        let i = s.health.max(0.0).ceil() as i32;
        let ticks = self.ticks;
        let bl = self.heart_jump_end > ticks && (self.heart_jump_end - ticks) / 3 % 2 == 1;
        if i < self.last_health && s.player.hurt_time > 0 {
            self.last_check_ms = now_ms;
            self.heart_jump_end = ticks + 20;
        } else if i > self.last_health {
            self.last_check_ms = now_ms;
            self.heart_jump_end = ticks + 10;
        }
        if now_ms.saturating_sub(self.last_check_ms) > 1000 {
            self.render_health = i;
            self.last_check_ms = now_ms;
        }
        self.last_health = i;
        let j = self.render_health;
        let mut rng = JavaRandom::new(ticks as i64 * 312_871);
        let k = s.food as i32;
        let m = w / 2 - 91;
        let n = w / 2 + 91;
        let o = h - 39;
        let f = 20.0f32; // vie max (attribut par défaut)
        let p = 0; // absorption : non transmise par le protocole
        let q = ((f + p as f32) / 2.0 / 10.0).ceil() as i32;
        let r = (10 - (q - 2)).max(3);
        let s_y = o - (q - 1) * r - 10;
        let mut t = o - 10;
        let v: i32 = (5..9).map(|slot| armor_points(&s.inventory[slot])).sum();
        let regen = s.effect("regeneration").is_some();
        let wv = if regen { (ticks % (f + 5.0).ceil() as u64) as i32 } else { -1 };
        for y in 0..10 {
            if v > 0 {
                let z = m + y * 8;
                if y * 2 + 1 < v {
                    ui.d.blit(icons, z, s_y, 34, 9, 9, 9);
                }
                if y * 2 + 1 == v {
                    ui.d.blit(icons, z, s_y, 25, 9, 9, 9);
                }
                if y * 2 + 1 > v {
                    ui.d.blit(icons, z, s_y, 16, 9, 9, 9);
                }
            }
        }
        let hardcore_v = if s.hardcore { 5 * 9 } else { 0 };
        for z in (0..((f + p as f32) / 2.0).ceil() as i32).rev() {
            let mut aa = 16;
            if s.effect("poison").is_some() {
                aa += 36;
            } else if s.effect("wither").is_some() {
                aa += 72;
            }
            let ab = bl as i32;
            let ac = ((z + 1) as f32 / 10.0).ceil() as i32 - 1;
            let ad = m + z % 10 * 8;
            let mut ae = o - ac * r;
            if i <= 4 {
                ae += rng.next_int(2);
            }
            if z == wv {
                ae -= 2;
            }
            ui.d.blit(icons, ad, ae, 16 + ab * 9, hardcore_v, 9, 9);
            if bl {
                if z * 2 + 1 < j {
                    ui.d.blit(icons, ad, ae, aa + 54, hardcore_v, 9, 9);
                }
                if z * 2 + 1 == j {
                    ui.d.blit(icons, ad, ae, aa + 63, hardcore_v, 9, 9);
                }
            }
            if z * 2 + 1 < i {
                ui.d.blit(icons, ad, ae, aa + 36, hardcore_v, 9, 9);
            }
            if z * 2 + 1 == i {
                ui.d.blit(icons, ad, ae, aa + 45, hardcore_v, 9, 9);
            }
        }
        // Faim.
        let hunger = s.effect("hunger").is_some();
        for ad in 0..10 {
            let mut ae = o;
            let (af, ah) = if hunger { (16 + 36, 13) } else { (16, 0) };
            if s.saturation <= 0.0 && ticks % (k as u64 * 3 + 1) < 1 {
                ae = o + (rng.next_int(3) - 1);
            }
            let ai = n - ad * 8 - 9;
            ui.d.blit(icons, ai, ae, 16 + ah * 9, 27, 9, 9);
            if ad * 2 + 1 < k {
                ui.d.blit(icons, ai, ae, af + 36, 27, 9, 9);
            }
            if ad * 2 + 1 == k {
                ui.d.blit(icons, ai, ae, af + 45, 27, 9, 9);
            }
        }
        t -= 10;
        // Air (bulles).
        let al = s.player.air.clamp(0, MAX_AIR);
        if s.player.eye_in_water || al < MAX_AIR {
            let an = ((al - 2) as f64 * 10.0 / MAX_AIR as f64).ceil() as i32;
            let ao = (al as f64 * 10.0 / MAX_AIR as f64).ceil() as i32 - an;
            for ae in 0..(an + ao).max(0) {
                if ae < an {
                    ui.d.blit(icons, n - ae * 8 - 9, t, 16, 18, 9, 9);
                } else {
                    ui.d.blit(icons, n - ae * 8 - 9, t, 25, 18, 9, 9);
                }
            }
        }
    }

    /// Tchat (`ChatHud.render`) : 10 lignes récentes (200 ticks) ou 20 lignes tchat ouvert.
    pub fn render_chat(&self, ui: &mut Ui, s: &Session, _open_unused: bool) {
        let open = CHAT_OPEN.with(|c| c.get());
        let h = ui.h();
        let width = 320.min(ui.w() - 6);
        let max_lines = if open { 20 } else { 10 };
        // Coordonnées `[x, y, z]` : vertes et cliquables sur tout le message (`/locate` vanilla :
        // SUGGEST_COMMAND `/tp @s ...`), repérées avant le découpage en lignes.
        let mut visual: Vec<(String, u64, Option<String>)> = Vec::new();
        for line in &s.chat {
            let spans = coord_spans(&line.text);
            let mut colored = line.text.clone();
            for (a, b, _) in spans.iter().rev() {
                colored.insert_str(*b, "§r");
                colored.insert_str(*a, "§a");
            }
            let cmd = spans.first().map(|s| s.2.clone());
            let wrapped = super::text::wrap(&ui.assets.font, &colored, width);
            for l in wrapped.into_iter().rev() {
                visual.push((l, line.tick, cmd.clone()));
            }
            if visual.len() > 200 {
                break;
            }
        }
        let scroll = if open { s.chat_scroll.clamp(0, (visual.len() as i32 - max_lines).max(0)) } else { 0 } as usize;
        let base = h - 48 + 8;
        let mut shown = 0;
        CHAT_LINKS.with(|l| l.borrow_mut().clear());
        for (idx, (text, tick, cmd)) in visual.iter().enumerate().skip(scroll) {
            if shown >= max_lines {
                break;
            }
            let age = s.ticks.saturating_sub(*tick);
            if !open && age >= 200 {
                shown += 1;
                continue;
            }
            let op = if open {
                1.0
            } else {
                let d = (1.0 - age as f64 / 200.0) * 10.0;
                d.clamp(0.0, 1.0).powi(2)
            };
            let pa = (255.0 * op) as u32;
            let qa = (255.0 * op * 0.5) as u32;
            if pa > 3 {
                let y = base - (idx - scroll) as i32 * 9;
                ui.fill(0, y - 9, 2 + width + 4, y, qa << 24);
                if let (true, Some(c)) = (open, cmd) {
                    CHAT_LINKS.with(|l| l.borrow_mut().push((0, y - 9, 2 + ui.width(text) + 2, y, c.clone())));
                }
                ui.text(text, 2, y - 8, 0xFFFFFF | (pa << 24));
            }
            shown += 1;
        }
    }
}

/// Zone cliquable du tchat : (x0, y0, x1, y1) en pixels GUI et commande proposée.
pub type ChatLink = (i32, i32, i32, i32, String);

thread_local! {
    /// Le tchat est ouvert (affichage complet, défilement).
    pub static CHAT_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// Zones cliquables du tchat ouvert (x0, y0, x1, y1 en pixels GUI, commande proposée).
    pub static CHAT_LINKS: std::cell::RefCell<Vec<ChatLink>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Commande proposée par un clic sur le tchat ouvert en (x, y), s'il y a des coordonnées à cet endroit.
pub fn chat_link_at(x: i32, y: i32) -> Option<String> {
    CHAT_LINKS.with(|l| l.borrow().iter().find(|(x0, y0, x1, y1, _)| x >= *x0 && x < *x1 && y >= *y0 && y < *y1).map(|l| l.4.clone()))
}

/// Repère les coordonnées `[x, y, z]` (nombres ou `~`) d'une ligne : (début, fin en octets, `/tp @s x y z`).
pub fn coord_spans(text: &str) -> Vec<(usize, usize, String)> {
    let mut out = Vec::new();
    let mut from = 0;
    while let Some(rel) = text[from..].find('[') {
        let a = from + rel;
        let Some(rel_end) = text[a..].find(']') else { break };
        let b = a + rel_end + 1;
        let inner = &text[a + 1..b - 1];
        let parts: Vec<&str> = inner.split(',').map(str::trim).collect();
        let ok = parts.len() == 3
            && parts
                .iter()
                .all(|p| *p == "~" || (!p.is_empty() && p.trim_start_matches('-').chars().all(|c| c.is_ascii_digit() || c == '.')));
        if ok {
            out.push((a, b, format!("/tp @s {} {} {}", parts[0], parts[1], parts[2])));
        }
        from = a + 1;
    }
    out
}

/// Liste des joueurs (`PlayerListHud`, touche Tab).
/// Barres de boss (`BossOverlayGui`) : 182×5 depuis `gui/bars` (fond puis remplissage par couleur,
/// graduations à v = 80), nom centré 9 px au-dessus, de 12 en 19 px jusqu'au tiers de l'écran.
pub fn render_boss_bars(ui: &mut Ui, s: &Session) {
    if s.boss_bars.is_empty() || !ui.assets.textures.contains_key("gui/bars") {
        return;
    }
    let (w, h) = (ui.w(), ui.h());
    let t = ui.tex("gui/bars");
    let mut y = 12;
    for b in &s.boss_bars {
        let x = w / 2 - 91;
        let c = b.color.min(6) as i32;
        ui.d.blit(t, x, y, 0, c * 10, 182, 5);
        if b.overlay > 0 {
            ui.d.blit(t, x, y, 0, 80 + (b.overlay.min(4) as i32 - 1) * 10, 182, 5);
        }
        let i = (b.shown.clamp(0.0, 1.0) * 183.0) as i32;
        if i > 0 {
            ui.d.blit(t, x, y, 0, c * 10 + 5, i.min(182), 5);
            if b.overlay > 0 {
                ui.d.blit(t, x, y, 0, 80 + (b.overlay.min(4) as i32 - 1) * 10 + 5, i.min(182), 5);
            }
        }
        let tw = ui.width(&b.name);
        ui.text(&b.name, w / 2 - tw / 2, y - 9, 0xFFFF_FFFF);
        y += 19;
        if y >= h / 3 {
            break;
        }
    }
}

pub fn render_player_list(ui: &mut Ui, s: &Session) {
    let w = ui.w();
    let mut names: Vec<(String, GameMode, Option<u32>)> =
        s.players.iter().map(|(id, (nm, mode))| (nm.clone(), *mode, s.pings.get(id).copied())).collect();
    if names.is_empty() {
        names.push((s.username.clone(), s.game_mode, None));
    }
    names.sort_by(|a, b| (a.1 == GameMode::Spectator).cmp(&(b.1 == GameMode::Spectator)).then(a.0.to_lowercase().cmp(&b.0.to_lowercase())));
    names.truncate(80);
    let n = names.len() as i32;
    let mut rows = n;
    let mut cols = 1;
    while rows > 20 {
        cols += 1;
        rows = (n + cols - 1) / cols;
    }
    let name_w = names.iter().map(|(nm, _, _)| ui.width(nm)).max().unwrap_or(0);
    // Nom + indicateur de latence (10 px) comme `PlayerTabOverlayGui`.
    let col_w = (name_w + 13 + 10).min(160);
    let total = col_w * cols + (cols - 1) * 5;
    let x0 = w / 2 - total / 2;
    let y0 = 10;
    ui.fill(x0 - 1, y0 - 1, x0 + total + 1, y0 + rows * 9, 0x8000_0000);
    for (k, (nm, mode, ping)) in names.iter().enumerate() {
        let (c, r) = (k as i32 / rows, k as i32 % rows);
        let x = x0 + c * col_w + c * 5;
        let y = y0 + r * 9;
        ui.fill(x, y, x + col_w, y + 8, 0x20FF_FFFF);
        let col = if *mode == GameMode::Spectator { 0x90FF_FFFF } else { 0xFFFF_FFFF };
        let label = if *mode == GameMode::Spectator { format!("§o{nm}") } else { nm.clone() };
        ui.text(&label, x, y, col);
        draw_ping(ui, x + col_w - 11, y, *ping);
    }
}

/// Barres de latence (`drawPing` : 5 barres ; <150 ms : 5, <300 : 4, <600 : 3, <1000 : 2, sinon 1 ;
/// latence inconnue (solo, joueur local) : 5 barres).
fn draw_ping(ui: &mut Ui, x: i32, y: i32, ping: Option<u32>) {
    let bars = match ping {
        None => 5,
        Some(ms) if ms < 150 => 5,
        Some(ms) if ms < 300 => 4,
        Some(ms) if ms < 600 => 3,
        Some(ms) if ms < 1000 => 2,
        Some(_) => 1,
    };
    for b in 0..5 {
        let h = 2 + b;
        let bx = x + b * 2;
        let col = if b < bars { 0xFF20_E020 } else { 0xFF30_3030 };
        ui.fill(bx, y + 7 - h, bx + 1, y + 7, col);
    }
}

fn facing_text(yaw: f32) -> &'static str {
    match voxel_core::Direction::from_yaw(yaw) {
        voxel_core::Direction::North => "north (Towards negative Z)",
        voxel_core::Direction::South => "south (Towards positive Z)",
        voxel_core::Direction::West => "west (Towards negative X)",
        _ => "east (Towards positive X)",
    }
}

/// Mémoire résidente (Linux : /proc/self/status) en Mio.
fn resident_mib() -> Option<u64> {
    let s = std::fs::read_to_string("/proc/self/status").ok()?;
    let line = s.lines().find(|l| l.starts_with("VmRSS:"))?;
    let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// Écran F3 (`DebugHud`), textes en anglais comme vanilla.
pub fn render_debug(ui: &mut Ui, s: &Session, d: &DebugInfo, settings: &Settings) {
    let p = s.player.body.pos;
    let bp = BlockPos::from_vec(p);
    let c = bp.chunk();
    let (lx, ly, lz) = (bp.x.rem_euclid(16), bp.y.rem_euclid(16), bp.z.rem_euclid(16));
    let biome = registry().biome(s.world.biome_at(bp)).map(|b| b.name.clone()).unwrap_or_else(|| "?".into());
    let eye = BlockPos::from_vec(s.player.body.eye_pos());
    let (sky, block) = (s.world.sky_light(eye), s.world.block_light(eye));
    let ents = s.world.entities.len();
    let mut left = vec![
        "Ferrocube 1.16.5 (vanilla-like)".to_string(),
        format!(
            "{} fps T: {}{} {} {}",
            d.fps,
            if settings.max_fps >= 260 { "inf".to_string() } else { settings.max_fps.to_string() },
            if settings.vsync { " vsync" } else { "" },
            if settings.fancy_graphics { "fancy" } else { "fast" },
            if settings.clouds { "fancy-clouds" } else { "" }
        ),
        format!("{} server, {:.1} ms frame, {} msg", if s.singleplayer { "Integrated" } else { "Remote" }, d.frame_ms, s.received),
        format!("C: {}/{} D: {}, pC: {:03}", d.renderer.0, d.renderer.1, settings.render_distance, d.renderer.2),
        format!("E: {ents}/{ents}"),
        format!("{} FC: 0", s.world.dimension.name()),
        String::new(),
        format!("XYZ: {:.3} / {:.5} / {:.3}", p.x, p.y, p.z),
        format!("Block: {} {} {}", bp.x, bp.y, bp.z),
        format!("Chunk: {lx} {ly} {lz} in {} {} {}", c.x, bp.y.div_euclid(16), c.z),
        format!(
            "Facing: {} ({:.1} / {:.1})",
            facing_text(s.player.yaw),
            super::super::game::session::wrap_degrees(s.player.yaw),
            s.player.pitch
        ),
        format!("Client Light: {} ({sky} sky, {block} block)", sky.max(block)),
        format!("Biome: minecraft:{biome}"),
        format!("Day {}", s.world.day_time / 24000),
    ];
    if s.is_creative() || s.game_mode == GameMode::Spectator {
        left.push(format!("Mode: {}", s.game_mode.name()));
    }
    let mut right = vec![format!("Rust {}bit", usize::BITS)];
    if let Some(m) = resident_mib() {
        right.push(format!("Mem: {m} MB (RSS)"));
    }
    right.push(format!("CPU: {}x", std::thread::available_parallelism().map(|n| n.get()).unwrap_or(1)));
    right.push(String::new());
    right.push(format!("Display: {}x{} ({})", d.window.0, d.window.1, d.backend));
    right.push(d.gpu.clone());
    if let Some(Target::Block(hit)) = s.player.target {
        let st = s.world.block_state(hit.pos).unwrap_or(0);
        right.push(String::new());
        right.push(format!("§nTargeted Block: {}, {}, {}", hit.pos.x, hit.pos.y, hit.pos.z));
        right.push(format!("minecraft:{}", registry().block_of(st).name));
        for (k, v) in registry().props_of(st) {
            let col = match v {
                "true" => "§a",
                "false" => "§c",
                _ => "",
            };
            right.push(format!("{k}: {col}{v}"));
        }
    }
    if let Some(Target::Entity(id, _)) = s.player.target {
        if let Some(e) = s.world.entities.get(&id) {
            right.push(String::new());
            right.push("§nTargeted Entity".into());
            right.push(match &e.kind {
                voxel_net::EntityKind::Typed { type_name } => format!("minecraft:{type_name}"),
                voxel_net::EntityKind::Player { name } => format!("player {name}"),
                k => format!("{k:?}"),
            });
        }
    }
    let w = ui.w();
    for (i, l) in left.iter().enumerate() {
        if l.is_empty() {
            continue;
        }
        let y = 2 + 9 * i as i32;
        let lw = ui.width(l);
        ui.fill(1, y - 1, 2 + lw + 1, y + 9 - 1, 0x9050_5050);
        ui.text_flat(l, 2, y, 0xFFE0_E0E0);
    }
    for (i, l) in right.iter().enumerate() {
        if l.is_empty() {
            continue;
        }
        let y = 2 + 9 * i as i32;
        let lw = ui.width(l);
        let x = w - 2 - lw;
        ui.fill(x - 1, y - 1, x + lw + 1, y + 9 - 1, 0x9050_5050);
        ui.text_flat(l, x, y, 0xFFE0_E0E0);
    }
    let _ = (TexId::WHITE, argb(0));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chat_coordinates_become_teleport_commands() {
        let line = "La structure Stronghold la plus proche est en [-1080, ~, -1512] (1200 blocs)";
        let spans = coord_spans(line);
        assert_eq!(spans.len(), 1);
        let (a, b, cmd) = &spans[0];
        assert_eq!(&line[*a..*b], "[-1080, ~, -1512]");
        assert_eq!(cmd, "/tp @s -1080 ~ -1512");
        assert!(coord_spans("[a, b, c] et [1, 2] et [rien]").is_empty());
        assert_eq!(coord_spans("[1.5, 64, -3.25]")[0].2, "/tp @s 1.5 64 -3.25");
    }

    #[test]
    fn java_random_matches_reference() {
        // new Random(0).nextInt(10) == 0, puis 8, 9, 7 (valeurs Java de référence).
        let mut r = JavaRandom::new(0);
        assert_eq!([r.next_int(10), r.next_int(10), r.next_int(10), r.next_int(10)], [0, 8, 9, 7]);
        // new Random(42).nextInt(2) == 0 ; nextInt(3) suivant == 0 (Java : 0, 2...).
        let mut r = JavaRandom::new(42);
        assert_eq!(r.next_int(10), 0);
        assert_eq!(r.next_int(10), 3);
    }

    #[test]
    fn armor_values() {
        assert_eq!(armor_points(&ItemStack::of("diamond_chestplate", 1)), 8);
        assert_eq!(armor_points(&ItemStack::of("leather_boots", 1)), 1);
        assert_eq!(armor_points(&ItemStack::of("turtle_helmet", 1)), 2);
        assert_eq!(armor_points(&ItemStack::of("stone", 1)), 0);
    }
}
