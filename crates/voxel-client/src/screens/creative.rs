//! Inventaire créatif (`CreativeInventoryScreen` 1.16.5) : onglets, défilement, recherche,
//! prise infinie, inventaire de survie ; modifications envoyées par `CreativeSetSlot`.
use super::{Action, Cx, Screen};
use crate::game::session::Session;
use crate::gui::item::{draw_slot_highlight, tooltip_lines};
use crate::gui::widgets::{KeyInput, TextField};
use crate::gui::Ui;
use crate::input::{Action as KeyAction, Binding};
use voxel_core::{registry, ItemStack};
use voxel_net::C2S;
use winit::keyboard::KeyCode;

/// Onglets (index vanilla `ItemGroup` : colonne = index % 6, rangée du haut si < 6).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    Building = 0,
    Decorations = 1,
    Redstone = 2,
    Transportation = 3,
    Search = 5,
    Misc = 6,
    Food = 7,
    Tools = 8,
    Combat = 9,
    Brewing = 10,
    Inventory = 11,
}

pub const TABS: [Tab; 11] = [
    Tab::Building,
    Tab::Decorations,
    Tab::Redstone,
    Tab::Transportation,
    Tab::Search,
    Tab::Misc,
    Tab::Food,
    Tab::Tools,
    Tab::Combat,
    Tab::Brewing,
    Tab::Inventory,
];

impl Tab {
    pub fn title(self) -> &'static str {
        match self {
            Tab::Building => "Blocs de construction",
            Tab::Decorations => "Décoration",
            Tab::Redstone => "Redstone",
            Tab::Transportation => "Transport",
            Tab::Search => "Rechercher",
            Tab::Misc => "Divers",
            Tab::Food => "Nourriture",
            Tab::Tools => "Outils",
            Tab::Combat => "Combat",
            Tab::Brewing => "Alchimie",
            Tab::Inventory => "Inventaire de survie",
        }
    }
    fn index(self) -> i32 {
        self as i32
    }
    fn column(self) -> i32 {
        self.index() % 6
    }
    fn top(self) -> bool {
        self.index() < 6
    }
    /// Icône vanilla de l'onglet.
    fn icon(self) -> &'static str {
        match self {
            Tab::Building => "bricks",
            Tab::Decorations => "peony",
            Tab::Redstone => "redstone",
            Tab::Transportation => "powered_rail",
            Tab::Search => "compass",
            Tab::Misc => "lava_bucket",
            Tab::Food => "apple",
            Tab::Tools => "iron_axe",
            Tab::Combat => "golden_sword",
            Tab::Brewing => "potion",
            Tab::Inventory => "chest",
        }
    }
    fn texture(self) -> &'static str {
        match self {
            Tab::Search => "gui/container/creative_inventory/tab_item_search",
            Tab::Inventory => "gui/container/creative_inventory/tab_inventory",
            _ => "gui/container/creative_inventory/tab_items",
        }
    }
}

fn any(n: &str, list: &[&str]) -> bool {
    list.contains(&n)
}

/// Onglet d'un objet (groupes de `Items.java` 1.16.5 ; règles par nom + listes d'exceptions).
pub fn tab_of(n: &str) -> Option<Tab> {
    const NONE: &[&str] = &[
        "air",
        "command_block",
        "chain_command_block",
        "repeating_command_block",
        "command_block_minecart",
        "barrier",
        "structure_block",
        "structure_void",
        "jigsaw",
        "debug_stick",
        "knowledge_book",
        "spawner",
        "petrified_oak_slab",
        "dragon_egg",
        "farmland",
        "filled_map",
        "written_book",
        "enchanted_book",
        "player_head",
        "grass_path",
        "tipped_arrow",
        "splash_potion",
        "lingering_potion",
    ];
    if any(n, NONE) {
        return None;
    }
    const BREWING: &[&str] = &[
        "potion",
        "glass_bottle",
        "ghast_tear",
        "fermented_spider_eye",
        "blaze_powder",
        "magma_cream",
        "brewing_stand",
        "cauldron",
        "glistering_melon_slice",
        "golden_carrot",
        "rabbit_foot",
        "dragon_breath",
        "phantom_membrane",
        "nether_wart",
        "sugar",
        "gunpowder",
        "glowstone_dust",
        "spider_eye_unused",
    ];
    const FOOD: &[&str] = &[
        "apple",
        "mushroom_stew",
        "bread",
        "porkchop",
        "cooked_porkchop",
        "golden_apple",
        "enchanted_golden_apple",
        "cod",
        "salmon",
        "tropical_fish",
        "pufferfish",
        "cooked_cod",
        "cooked_salmon",
        "cake",
        "cookie",
        "melon_slice",
        "dried_kelp",
        "beef",
        "cooked_beef",
        "chicken",
        "cooked_chicken",
        "rotten_flesh",
        "spider_eye",
        "carrot",
        "potato",
        "baked_potato",
        "poisonous_potato",
        "pumpkin_pie",
        "rabbit",
        "cooked_rabbit",
        "rabbit_stew",
        "mutton",
        "cooked_mutton",
        "beetroot",
        "beetroot_soup",
        "sweet_berries",
        "suspicious_stew",
        "honey_bottle",
    ];
    const TOOLS: &[&str] = &["flint_and_steel", "compass", "clock", "fishing_rod", "shears", "lead", "name_tag"];
    const COMBAT: &[&str] = &["bow", "arrow", "spectral_arrow", "crossbow", "trident", "shield", "turtle_helmet", "totem_of_undying"];
    const TRANSPORT: &[&str] = &[
        "rail",
        "powered_rail",
        "detector_rail",
        "activator_rail",
        "minecart",
        "chest_minecart",
        "furnace_minecart",
        "tnt_minecart",
        "hopper_minecart",
        "saddle",
        "carrot_on_a_stick",
        "warped_fungus_on_a_stick",
        "elytra",
    ];
    const REDSTONE: &[&str] = &[
        "redstone",
        "redstone_torch",
        "redstone_block",
        "repeater",
        "comparator",
        "piston",
        "sticky_piston",
        "slime_block",
        "honey_block",
        "observer",
        "hopper",
        "dispenser",
        "dropper",
        "lectern",
        "target",
        "lever",
        "daylight_detector",
        "tripwire_hook",
        "trapped_chest",
        "tnt",
        "redstone_lamp",
        "note_block",
        "iron_door",
        "iron_trapdoor",
    ];
    const DECO: &[&str] = &[
        "torch",
        "soul_torch",
        "chest",
        "crafting_table",
        "furnace",
        "ladder",
        "snow",
        "cactus",
        "jukebox",
        "painting",
        "item_frame",
        "flower_pot",
        "armor_stand",
        "end_rod",
        "chorus_plant",
        "chorus_flower",
        "campfire",
        "soul_campfire",
        "lantern",
        "soul_lantern",
        "bell",
        "loom",
        "composter",
        "barrel",
        "smoker",
        "blast_furnace",
        "cartography_table",
        "fletching_table",
        "grindstone",
        "smithing_table",
        "stonecutter",
        "anvil",
        "chipped_anvil",
        "damaged_anvil",
        "enchanting_table",
        "ender_chest",
        "iron_bars",
        "chain",
        "cobweb",
        "vine",
        "lily_pad",
        "scaffolding",
        "lodestone",
        "respawn_anchor",
        "brown_mushroom",
        "red_mushroom",
        "brown_mushroom_block",
        "red_mushroom_block",
        "mushroom_stem",
        "grass",
        "fern",
        "dead_bush",
        "seagrass",
        "sea_pickle",
        "large_fern",
        "tall_grass",
        "sunflower",
        "lilac",
        "rose_bush",
        "peony",
        "crimson_roots",
        "warped_roots",
        "nether_sprouts",
        "weeping_vines",
        "twisting_vines",
        "crimson_fungus",
        "warped_fungus",
        "skeleton_skull",
        "wither_skeleton_skull",
        "zombie_head",
        "creeper_head",
        "dragon_head",
        "bee_nest",
        "beehive",
        "honeycomb_block",
        "glass_pane",
        "turtle_egg",
        "end_portal_frame",
        "conduit_unused",
        "dandelion",
        "poppy",
        "blue_orchid",
        "allium",
        "azure_bluet",
        "red_tulip",
        "orange_tulip",
        "white_tulip",
        "pink_tulip",
        "oxeye_daisy",
        "cornflower",
        "lily_of_the_valley",
        "wither_rose",
        "shroomlight",
    ];
    if any(n, BREWING) {
        return Some(Tab::Brewing);
    }
    if any(n, FOOD) {
        return Some(Tab::Food);
    }
    if any(n, TOOLS) || ["_shovel", "_pickaxe", "_axe", "_hoe"].iter().any(|s| n.ends_with(s)) {
        return Some(Tab::Tools);
    }
    if any(n, COMBAT) || ["_sword", "_helmet", "_chestplate", "_leggings", "_boots"].iter().any(|s| n.ends_with(s)) {
        return Some(Tab::Combat);
    }
    if any(n, TRANSPORT) || n.ends_with("_boat") {
        return Some(Tab::Transportation);
    }
    if any(n, REDSTONE) || ["_button", "_pressure_plate", "_door", "_trapdoor", "_fence_gate"].iter().any(|s| n.ends_with(s)) {
        return Some(Tab::Redstone);
    }
    let deco_suffix = [
        "_sapling",
        "_leaves",
        "_fence",
        "_sign",
        "_bed",
        "_carpet",
        "_banner",
        "_shulker_box",
        "_stained_glass_pane",
        "_wall",
        "_coral",
        "_coral_fan",
        "_coral_block_unused",
    ];
    if any(n, DECO)
        || n == "shulker_box"
        || deco_suffix.iter().any(|s| n.ends_with(s))
        || n.starts_with("infested_")
        || n.starts_with("potted_")
    {
        return Some(Tab::Decorations);
    }
    if n.ends_with("_spawn_egg")
        || n.starts_with("music_disc_")
        || n.ends_with("_banner_pattern")
        || n.ends_with("_horse_armor")
        || n.ends_with("_dye")
        || n.ends_with("bucket")
    {
        return Some(Tab::Misc);
    }
    let r = registry();
    let def = r.item_by_name(n)?;
    match r.item_to_block(def.id) {
        // Blocs « plantables » ou graines : divers (blé, citrouille...).
        Some(_)
            if n.ends_with("_seeds")
                || any(
                    n,
                    &["kelp", "bamboo", "sugar_cane", "wheat", "cocoa_beans", "beacon", "conduit", "nether_wart", "carrot", "potato"],
                ) =>
        {
            Some(Tab::Misc)
        }
        Some(_) => Some(Tab::Building),
        None => Some(Tab::Misc),
    }
}

/// Objets d'un onglet, dans l'ordre du registre (ordre d'enregistrement vanilla).
pub fn tab_items(tab: Tab, query: &str) -> Vec<ItemStack> {
    let r = registry();
    let q = query.trim().to_lowercase();
    r.items
        .iter()
        .flatten()
        .filter(|d| d.id != 0)
        .filter(|d| match tab {
            Tab::Search => {
                tab_of(&d.name).is_some()
                    && (q.is_empty() || d.display_name.to_lowercase().contains(&q) || d.name.contains(&q.replace(' ', "_")))
            }
            Tab::Inventory => false,
            t => tab_of(&d.name) == Some(t),
        })
        .map(|d| ItemStack::new(d.id, 1))
        .collect()
}

pub struct CreativeScreen {
    tab: Tab,
    items: Vec<ItemStack>,
    scroll: f32,
    search: TextField,
    origin: (i32, i32),
    hovered: Option<Hover>,
    dragging_bar: bool,
    blink: u64,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Hover {
    /// Index dans la liste d'objets.
    Item(usize),
    /// Slot de la fenêtre 0 (inventaire joueur).
    Player(usize),
    Destroy,
}

const W: i32 = 195;
const H: i32 = 136;

impl CreativeScreen {
    pub fn new() -> Self {
        let mut search = TextField::new("", 50);
        search.bordered = false;
        let mut s = CreativeScreen {
            tab: Tab::Building,
            items: Vec::new(),
            scroll: 0.0,
            search,
            origin: (0, 0),
            hovered: None,
            dragging_bar: false,
            blink: 0,
        };
        s.set_tab(Tab::Building);
        s
    }
    fn set_tab(&mut self, t: Tab) {
        self.tab = t;
        self.scroll = 0.0;
        self.items = tab_items(t, &self.search.text);
    }
    fn rows(&self) -> i32 {
        (self.items.len() as i32 + 8) / 9
    }
    fn first_row(&self) -> i32 {
        let extra = (self.rows() - 5).max(0);
        ((self.scroll * extra as f32) + 0.5) as i32
    }
    /// Positions des slots joueur visibles selon l'onglet.
    fn player_slots(&self) -> Vec<(usize, i32, i32)> {
        let mut v = Vec::new();
        for c in 0..9 {
            v.push((36 + c as usize, 9 + c * 18, 112));
        }
        if self.tab == Tab::Inventory {
            for (k, slot) in (5..9).enumerate() {
                v.push((slot, 54 + (k as i32 / 2) * 54, 6 + (k as i32 % 2) * 27));
            }
            for r in 0..3 {
                for c in 0..9 {
                    v.push((9 + (r * 9 + c) as usize, 9 + c * 18, 54 + r * 18));
                }
            }
            v.push((45, 35, 20));
        }
        v
    }
    fn hit(&self, x: i32, y: i32) -> Option<Hover> {
        let (ox, oy) = self.origin;
        let inside = |sx: i32, sy: i32| x >= ox + sx - 1 && x < ox + sx + 17 && y >= oy + sy - 1 && y < oy + sy + 17;
        for (slot, sx, sy) in self.player_slots() {
            if inside(sx, sy) {
                return Some(Hover::Player(slot));
            }
        }
        if self.tab == Tab::Inventory {
            if inside(173, 112) {
                return Some(Hover::Destroy);
            }
            return None;
        }
        let first = self.first_row();
        for r in 0..5 {
            for c in 0..9 {
                if inside(9 + c * 18, 18 + r * 18) {
                    let i = ((first + r) * 9 + c) as usize;
                    return (i < self.items.len()).then_some(Hover::Item(i));
                }
            }
        }
        None
    }
    fn tab_at(&self, x: i32, y: i32) -> Option<Tab> {
        TABS.iter().copied().find(|t| {
            let (tx, ty) = self.tab_pos(*t);
            x >= tx && x < tx + 28 && y >= ty + if t.top() { 0 } else { 4 } && y < ty + if t.top() { 28 } else { 32 }
        })
    }
    fn tab_pos(&self, t: Tab) -> (i32, i32) {
        let (ox, oy) = self.origin;
        let col = t.column();
        let x = if col == 5 { ox + W - 28 } else { ox + 28 * col + if col > 0 { col } else { 0 } };
        let y = if t.top() { oy - 28 } else { oy + H - 4 };
        (x, y)
    }
    fn draw_tab(&self, ui: &mut Ui, t: Tab) {
        let tabs = ui.tex("gui/container/creative_inventory/tabs");
        let (x, y) = self.tab_pos(t);
        let selected = t == self.tab;
        let mut v = if selected { 32 } else { 0 };
        if !t.top() {
            v += 64;
        }
        ui.d.blit(tabs, x, y, t.column() * 28, v, 28, 32);
        let icon = ItemStack::of(t.icon(), 1);
        ui.item(&icon, x + 6, y + 8 + if t.top() { 1 } else { -1 });
    }
    fn set_player_slot(s: &mut Session, slot: usize, st: ItemStack) {
        if slot < s.inventory.len() {
            s.inventory[slot] = st.clone();
            s.send(C2S::CreativeSetSlot { slot: slot as i16, stack: st });
        }
    }
    fn click(&mut self, s: &mut Session, h: Hover, button: u8, shift: bool) {
        let carried = s.carried.clone();
        match h {
            Hover::Destroy => {
                if shift {
                    for i in 0..s.inventory.len() {
                        if !s.inventory[i].is_empty() {
                            Self::set_player_slot(s, i, ItemStack::EMPTY);
                        }
                    }
                }
                s.carried = ItemStack::EMPTY;
            }
            Hover::Item(i) => {
                let item = self.items[i].clone();
                let max = item.max_stack();
                if button == 2 {
                    if carried.is_empty() {
                        s.carried = item.with_count(max);
                    }
                } else if carried.is_empty() {
                    s.carried = item.with_count(if shift { max } else { 1 });
                } else if carried.can_stack_with(&item) {
                    let mut c = carried;
                    if button == 0 {
                        c.count = if shift { max } else { (c.count + 1).min(max) };
                    } else {
                        c.shrink(1);
                    }
                    s.carried = c;
                } else if button == 0 {
                    s.carried = ItemStack::EMPTY;
                } else {
                    let mut c = carried;
                    c.shrink(1);
                    s.carried = c;
                }
            }
            Hover::Player(slot) => {
                let cur = s.inventory.get(slot).cloned().unwrap_or_default();
                if button == 2 {
                    if carried.is_empty() && !cur.is_empty() {
                        s.carried = cur.clone().with_count(cur.max_stack());
                    }
                    return;
                }
                if shift && self.tab != Tab::Inventory {
                    Self::set_player_slot(s, slot, ItemStack::EMPTY);
                    return;
                }
                let (new_slot, new_carried) = pickup(&cur, &carried, button);
                s.carried = new_carried;
                if new_slot != cur {
                    Self::set_player_slot(s, slot, new_slot);
                }
            }
        }
    }
}

impl Default for CreativeScreen {
    fn default() -> Self {
        Self::new()
    }
}

/// Clic simple sur un slot (sémantique `PICKUP` vanilla) : renvoie (slot, curseur).
pub fn pickup(slot: &ItemStack, carried: &ItemStack, button: u8) -> (ItemStack, ItemStack) {
    if carried.is_empty() {
        if slot.is_empty() {
            return (ItemStack::EMPTY, ItemStack::EMPTY);
        }
        if button == 0 {
            return (ItemStack::EMPTY, slot.clone());
        }
        let take = slot.count.div_ceil(2);
        let mut rest = slot.clone();
        let taken = rest.split(take);
        return (rest, taken);
    }
    if slot.is_empty() {
        let n = if button == 0 { carried.count } else { 1 };
        let mut c = carried.clone();
        let put = c.split(n);
        return (put, c);
    }
    if slot.can_stack_with(carried) {
        let max = slot.max_stack();
        let room = max.saturating_sub(slot.count);
        let n = if button == 0 { carried.count.min(room) } else { 1.min(room) };
        let mut s = slot.clone();
        s.count += n;
        let mut c = carried.clone();
        c.shrink(n);
        return (s, c);
    }
    (carried.clone(), slot.clone())
}

impl Screen for CreativeScreen {
    fn name(&self) -> &'static str {
        "creative"
    }
    fn init(&mut self, _cx: &mut Cx, w: i32, h: i32) {
        self.origin = ((w - W) / 2, (h - H) / 2);
    }
    fn pauses(&self) -> bool {
        false
    }
    fn over_world(&self) -> bool {
        true
    }
    fn tick(&mut self, _cx: &mut Cx) -> Action {
        self.blink += 1;
        Action::None
    }
    fn render(&mut self, ui: &mut Ui, cx: &mut Cx) {
        let Some(s) = cx.session.as_deref() else { return };
        ui.ingame_darken();
        let (ox, oy) = self.origin;
        for t in TABS {
            if t != self.tab {
                self.draw_tab(ui, t);
            }
        }
        let bg = ui.tex(self.tab.texture());
        ui.d.blit(bg, ox, oy, 0, 0, W, H);
        if self.tab == Tab::Inventory {
            // `CreativeScreen` : joueur dessiné en (88, 45), échelle 20 (zone de 34 px de large).
            let skin = s.world.local_name.as_ref().and_then(|n| s.world.skins.get(n));
            super::container::draw_player_preview(ui, ox + 71, oy + 1, 34, &s.inventory, skin);
        }
        if self.tab == Tab::Search {
            self.search.render(ui, ox + 82, oy + 6, 80, 9, true, self.blink, 0xFFFF_FFFF);
        }
        if self.tab != Tab::Inventory {
            let tabs = ui.tex("gui/container/creative_inventory/tabs");
            let (bx, top, bottom) = (ox + 175, oy + 18, oy + 18 + 112);
            let active = self.rows() > 5;
            let y = top + ((bottom - top - 17) as f32 * self.scroll) as i32;
            ui.d.blit(tabs, bx, y, 232 + if active { 0 } else { 12 }, 0, 12, 15);
        }
        self.draw_tab(ui, self.tab);
        if self.tab != Tab::Inventory {
            ui.text_flat(self.tab.title(), ox + 8, oy + 6, 0xFF40_4040);
        }
        let mouse = ui.mouse;
        self.hovered = self.hit(mouse.0, mouse.1);
        if self.tab != Tab::Inventory {
            let first = self.first_row();
            for r in 0..5 {
                for c in 0..9 {
                    let i = ((first + r) * 9 + c) as usize;
                    if let Some(st) = self.items.get(i) {
                        let (x, y) = (ox + 9 + c * 18, oy + 18 + r * 18);
                        ui.item(st, x, y);
                        if self.hovered == Some(Hover::Item(i)) {
                            draw_slot_highlight(ui.d, x, y);
                        }
                    }
                }
            }
        }
        for (slot, sx, sy) in self.player_slots() {
            let (x, y) = (ox + sx, oy + sy);
            if let Some(st) = s.inventory.get(slot) {
                ui.item_with_overlay(st, x, y);
            }
            if self.hovered == Some(Hover::Player(slot)) {
                draw_slot_highlight(ui.d, x, y);
            }
        }
        if self.hovered == Some(Hover::Destroy) {
            draw_slot_highlight(ui.d, ox + 173, oy + 112);
        }
        if !s.carried.is_empty() {
            ui.item_with_overlay(&s.carried.clone(), mouse.0 - 8, mouse.1 - 8);
        } else {
            let st = match self.hovered {
                Some(Hover::Item(i)) => self.items.get(i).cloned(),
                Some(Hover::Player(p)) => s.inventory.get(p).cloned(),
                _ => None,
            };
            if let Some(st) = st.filter(|s| !s.is_empty()) {
                let lines = tooltip_lines(&st);
                ui.tooltip(&lines, mouse.0, mouse.1);
            } else if let Some(t) = self.tab_at(mouse.0, mouse.1) {
                ui.tooltip(&[t.title().to_string()], mouse.0, mouse.1);
            } else if self.hovered == Some(Hover::Destroy) {
                ui.tooltip(&["Détruire l'objet".to_string()], mouse.0, mouse.1);
            }
        }
    }
    fn mouse_down(&mut self, cx: &mut Cx, x: i32, y: i32, button: u8) -> Action {
        let shift = cx.shift;
        let Some(s) = cx.session.as_deref_mut() else { return Action::None };
        if let Some(t) = self.tab_at(x, y) {
            if t != self.tab {
                self.set_tab(t);
            }
            return Action::None;
        }
        let (ox, oy) = self.origin;
        if self.tab != Tab::Inventory && x >= ox + 175 && x < ox + 187 && y >= oy + 18 && y < oy + 130 {
            self.dragging_bar = true;
            self.scroll = ((y - oy - 18 - 7) as f32 / (112.0 - 15.0)).clamp(0.0, 1.0);
            return Action::None;
        }
        match self.hit(x, y) {
            Some(h) => self.click(s, h, button, shift),
            None => {
                let outside = x < ox || y < oy || x >= ox + W || y >= oy + H;
                if outside && !s.carried.is_empty() {
                    // Lâcher l'objet hors de la fenêtre (CreativeInventoryAction slot -1).
                    let mut c = std::mem::take(&mut s.carried);
                    let drop = if button == 1 { c.split(1) } else { c.clone() };
                    s.carried = if button == 1 { c } else { ItemStack::EMPTY };
                    s.send(C2S::CreativeSetSlot { slot: -1, stack: drop });
                }
            }
        }
        Action::None
    }
    fn mouse_move(&mut self, _cx: &mut Cx, _x: i32, y: i32) -> Action {
        if self.dragging_bar {
            let oy = self.origin.1;
            self.scroll = ((y - oy - 18 - 7) as f32 / (112.0 - 15.0)).clamp(0.0, 1.0);
        }
        Action::None
    }
    fn mouse_up(&mut self, _cx: &mut Cx, _x: i32, _y: i32, _b: u8) -> Action {
        self.dragging_bar = false;
        Action::None
    }
    fn scroll(&mut self, _cx: &mut Cx, _x: i32, _y: i32, delta: f64) -> Action {
        let extra = (self.rows() - 5).max(0);
        if extra > 0 {
            self.scroll = (self.scroll - delta as f32 / extra as f32).clamp(0.0, 1.0);
        }
        Action::None
    }
    fn key(&mut self, cx: &mut Cx, k: &KeyInput) -> Action {
        let b = Binding::Key(k.code);
        let inv = cx.keys.get(KeyAction::Inventory) == b;
        let typing = self.tab == Tab::Search;
        let Some(s) = cx.session.as_deref_mut() else { return Action::Pop };
        if k.code == KeyCode::Escape || (inv && !typing) {
            if !s.carried.is_empty() {
                let c = std::mem::take(&mut s.carried);
                s.send(C2S::CreativeSetSlot { slot: -1, stack: c });
            }
            return Action::Pop;
        }
        if typing {
            if self.search.key(k) {
                self.items = tab_items(Tab::Search, &self.search.text);
                self.scroll = 0.0;
            }
            return Action::None;
        }
        for h in 0..9u8 {
            if cx.keys.get(KeyAction::Hotbar(h)) == b {
                match self.hovered {
                    Some(Hover::Item(i)) => {
                        let st = self.items[i].clone();
                        let max = st.max_stack();
                        Self::set_player_slot(s, 36 + h as usize, st.with_count(max));
                    }
                    Some(Hover::Player(p)) if p != 36 + h as usize => {
                        let a = s.inventory[p].clone();
                        let bb = s.inventory[36 + h as usize].clone();
                        Self::set_player_slot(s, p, bb);
                        Self::set_player_slot(s, 36 + h as usize, a);
                    }
                    _ => {}
                }
            }
        }
        Action::None
    }
    fn char_typed(&mut self, _cx: &mut Cx, c: char) -> Action {
        if self.tab == Tab::Search && self.search.insert(c) {
            self.items = tab_items(Tab::Search, &self.search.text);
            self.scroll = 0.0;
        }
        Action::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn creative_tabs_classification() {
        assert_eq!(tab_of("stone"), Some(Tab::Building));
        assert_eq!(tab_of("oak_planks"), Some(Tab::Building));
        assert_eq!(tab_of("oak_sapling"), Some(Tab::Decorations));
        assert_eq!(tab_of("chest"), Some(Tab::Decorations));
        assert_eq!(tab_of("oak_door"), Some(Tab::Redstone));
        assert_eq!(tab_of("lever"), Some(Tab::Redstone));
        assert_eq!(tab_of("powered_rail"), Some(Tab::Transportation));
        assert_eq!(tab_of("oak_boat"), Some(Tab::Transportation));
        assert_eq!(tab_of("diamond"), Some(Tab::Misc));
        assert_eq!(tab_of("water_bucket"), Some(Tab::Misc));
        assert_eq!(tab_of("bread"), Some(Tab::Food));
        assert_eq!(tab_of("iron_pickaxe"), Some(Tab::Tools));
        assert_eq!(tab_of("diamond_sword"), Some(Tab::Combat));
        assert_eq!(tab_of("iron_chestplate"), Some(Tab::Combat));
        assert_eq!(tab_of("potion"), Some(Tab::Brewing));
        assert_eq!(tab_of("command_block"), None);
        assert_eq!(tab_of("air"), None);
        // Ordre du registre et recherche (noms minecraft-data).
        let b = tab_items(Tab::Building, "");
        assert!(b.len() > 200);
        assert_eq!(b[0].name(), "stone");
        let found = tab_items(Tab::Search, "diamond pick");
        assert!(found.iter().any(|s| s.name() == "diamond_pickaxe"));
        // Aucun objet hors 1.16.5 : tout objet classé existe dans le registre.
        for t in TABS {
            for st in tab_items(t, "") {
                assert!(registry().item(st.item).is_some());
            }
        }
    }

    #[test]
    fn pickup_semantics() {
        let s = ItemStack::of("stone", 10);
        // Clic droit : moitié arrondie au supérieur.
        let (slot, cur) = pickup(&s, &ItemStack::EMPTY, 1);
        assert_eq!((slot.count, cur.count), (5, 5));
        let s = ItemStack::of("stone", 7);
        let (slot, cur) = pickup(&s, &ItemStack::EMPTY, 1);
        assert_eq!((slot.count, cur.count), (3, 4));
        // Dépôt d'un seul objet.
        let (slot, cur) = pickup(&ItemStack::EMPTY, &ItemStack::of("dirt", 3), 1);
        assert_eq!((slot.count, cur.count), (1, 2));
        // Fusion plafonnée à 64.
        let (slot, cur) = pickup(&ItemStack::of("dirt", 60), &ItemStack::of("dirt", 10), 0);
        assert_eq!((slot.count, cur.count), (64, 6));
        // Échange d'objets différents.
        let (slot, cur) = pickup(&ItemStack::of("dirt", 1), &ItemStack::of("stone", 2), 0);
        assert_eq!((slot.name(), cur.name()), ("stone", "dirt"));
    }
}
