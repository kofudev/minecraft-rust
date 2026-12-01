//! Tables de loot vanilla 1.16.5 des structures (écrites à la main) et remplissage de
//! conteneurs (`LootTable.fill` : tirage pondéré, découpe/mélange des piles, slots aléatoires).
use crate::rng::JavaRandom;
use voxel_core::item::{Enchantment, ItemTag};
use voxel_core::{registry, ItemStack};

#[derive(Clone, Copy)]
pub enum Func {
    /// `set_count` uniforme [min, max].
    Count(i32, i32),
    /// `enchant_randomly` (livre : un seul enchantement aléatoire).
    EnchantRandomly,
    /// `enchant_with_levels` (niveaux constants, trésors autorisés ou non).
    EnchantLevels(i32, bool),
}

#[derive(Clone, Copy)]
pub struct Entry {
    /// "" = entrée vide.
    pub item: &'static str,
    pub weight: u32,
    pub f: &'static [Func],
}

#[derive(Clone, Copy)]
pub struct Pool {
    pub rolls: (i32, i32),
    pub entries: &'static [Entry],
}

pub struct Table {
    pub pools: &'static [Pool],
}

const fn e(item: &'static str, weight: u32) -> Entry {
    Entry { item, weight, f: &[] }
}
const fn ec(item: &'static str, weight: u32, f: &'static [Func]) -> Entry {
    Entry { item, weight, f }
}
const BOOK_R: &[Func] = &[Func::EnchantRandomly];
const BOOK_30: &[Func] = &[Func::EnchantLevels(30, true)];

pub static SIMPLE_DUNGEON: Table = Table {
    pools: &[
        Pool {
            rolls: (1, 3),
            entries: &[
                e("saddle", 20),
                e("golden_apple", 15),
                e("enchanted_golden_apple", 2),
                e("music_disc_13", 15),
                e("music_disc_cat", 15),
                e("name_tag", 20),
                e("golden_horse_armor", 10),
                e("iron_horse_armor", 15),
                e("diamond_horse_armor", 5),
                ec("book", 10, BOOK_R),
            ],
        },
        Pool {
            rolls: (1, 4),
            entries: &[
                ec("iron_ingot", 10, &[Func::Count(1, 4)]),
                ec("gold_ingot", 5, &[Func::Count(1, 4)]),
                e("bread", 20),
                ec("wheat", 20, &[Func::Count(1, 4)]),
                e("bucket", 10),
                ec("redstone", 15, &[Func::Count(1, 4)]),
                ec("coal", 15, &[Func::Count(1, 4)]),
                ec("melon_seeds", 10, &[Func::Count(2, 4)]),
                ec("pumpkin_seeds", 10, &[Func::Count(2, 4)]),
                ec("beetroot_seeds", 10, &[Func::Count(2, 4)]),
            ],
        },
        Pool {
            rolls: (3, 3),
            entries: &[
                ec("bone", 10, &[Func::Count(1, 8)]),
                ec("gunpowder", 10, &[Func::Count(1, 8)]),
                ec("rotten_flesh", 10, &[Func::Count(1, 8)]),
                ec("string", 10, &[Func::Count(1, 8)]),
            ],
        },
    ],
};

pub static ABANDONED_MINESHAFT: Table = Table {
    pools: &[
        Pool {
            rolls: (1, 1),
            entries: &[
                e("golden_apple", 20),
                e("enchanted_golden_apple", 1),
                e("name_tag", 30),
                ec("book", 10, BOOK_R),
                e("iron_pickaxe", 5),
                e("", 5),
            ],
        },
        Pool {
            rolls: (2, 4),
            entries: &[
                ec("iron_ingot", 10, &[Func::Count(1, 5)]),
                ec("gold_ingot", 5, &[Func::Count(1, 3)]),
                ec("redstone", 5, &[Func::Count(4, 9)]),
                ec("lapis_lazuli", 5, &[Func::Count(4, 9)]),
                ec("diamond", 3, &[Func::Count(1, 2)]),
                ec("coal", 10, &[Func::Count(3, 8)]),
                ec("bread", 15, &[Func::Count(1, 3)]),
                ec("melon_seeds", 10, &[Func::Count(2, 4)]),
                ec("pumpkin_seeds", 10, &[Func::Count(2, 4)]),
                ec("beetroot_seeds", 10, &[Func::Count(2, 4)]),
            ],
        },
        Pool {
            rolls: (3, 3),
            entries: &[
                ec("rail", 20, &[Func::Count(4, 8)]),
                ec("powered_rail", 5, &[Func::Count(1, 4)]),
                ec("detector_rail", 5, &[Func::Count(1, 4)]),
                ec("activator_rail", 5, &[Func::Count(1, 4)]),
                ec("torch", 15, &[Func::Count(1, 16)]),
            ],
        },
    ],
};

pub static DESERT_PYRAMID: Table = Table {
    pools: &[
        Pool {
            rolls: (2, 4),
            entries: &[
                ec("diamond", 5, &[Func::Count(1, 3)]),
                ec("iron_ingot", 15, &[Func::Count(1, 5)]),
                ec("gold_ingot", 15, &[Func::Count(2, 7)]),
                ec("emerald", 15, &[Func::Count(1, 3)]),
                ec("bone", 25, &[Func::Count(4, 6)]),
                ec("spider_eye", 25, &[Func::Count(1, 3)]),
                ec("rotten_flesh", 25, &[Func::Count(3, 7)]),
                e("saddle", 20),
                e("iron_horse_armor", 15),
                e("golden_horse_armor", 10),
                e("diamond_horse_armor", 5),
                ec("book", 20, BOOK_R),
                e("golden_apple", 20),
                e("enchanted_golden_apple", 2),
                e("", 15),
            ],
        },
        Pool {
            rolls: (4, 4),
            entries: &[
                ec("bone", 10, &[Func::Count(1, 8)]),
                ec("gunpowder", 10, &[Func::Count(1, 8)]),
                ec("rotten_flesh", 10, &[Func::Count(1, 8)]),
                ec("string", 10, &[Func::Count(1, 8)]),
                ec("sand", 10, &[Func::Count(1, 8)]),
            ],
        },
    ],
};

pub static JUNGLE_TEMPLE: Table = Table {
    pools: &[Pool {
        rolls: (2, 6),
        entries: &[
            ec("diamond", 3, &[Func::Count(1, 3)]),
            ec("iron_ingot", 10, &[Func::Count(1, 5)]),
            ec("gold_ingot", 15, &[Func::Count(2, 7)]),
            ec("bamboo", 15, &[Func::Count(1, 3)]),
            ec("emerald", 2, &[Func::Count(1, 3)]),
            ec("bone", 20, &[Func::Count(4, 6)]),
            ec("rotten_flesh", 16, &[Func::Count(3, 7)]),
            e("saddle", 3),
            e("iron_horse_armor", 1),
            e("golden_horse_armor", 1),
            e("diamond_horse_armor", 1),
            ec("book", 1, BOOK_R),
        ],
    }],
};

pub static JUNGLE_TEMPLE_DISPENSER: Table = Table { pools: &[Pool { rolls: (2, 2), entries: &[ec("arrow", 30, &[Func::Count(2, 7)])] }] };

pub static NETHER_BRIDGE: Table = Table {
    pools: &[Pool {
        rolls: (2, 4),
        entries: &[
            ec("diamond", 5, &[Func::Count(1, 3)]),
            ec("iron_ingot", 5, &[Func::Count(1, 5)]),
            ec("gold_ingot", 15, &[Func::Count(1, 3)]),
            e("golden_sword", 5),
            e("golden_chestplate", 5),
            e("flint_and_steel", 5),
            ec("nether_wart", 5, &[Func::Count(3, 7)]),
            e("saddle", 10),
            e("golden_horse_armor", 8),
            e("iron_horse_armor", 5),
            e("diamond_horse_armor", 3),
            ec("obsidian", 2, &[Func::Count(2, 4)]),
        ],
    }],
};

pub static STRONGHOLD_CORRIDOR: Table = Table {
    pools: &[Pool {
        rolls: (2, 3),
        entries: &[
            e("ender_pearl", 10),
            ec("diamond", 3, &[Func::Count(1, 3)]),
            ec("iron_ingot", 10, &[Func::Count(1, 5)]),
            ec("gold_ingot", 5, &[Func::Count(1, 3)]),
            ec("redstone", 5, &[Func::Count(4, 9)]),
            ec("bread", 15, &[Func::Count(1, 3)]),
            ec("apple", 15, &[Func::Count(1, 3)]),
            e("iron_pickaxe", 5),
            e("iron_sword", 5),
            e("iron_chestplate", 5),
            e("iron_helmet", 5),
            e("iron_leggings", 5),
            e("iron_boots", 5),
            e("golden_apple", 1),
            e("saddle", 1),
            e("iron_horse_armor", 1),
            e("golden_horse_armor", 1),
            e("diamond_horse_armor", 1),
            ec("book", 1, BOOK_30),
        ],
    }],
};

pub static STRONGHOLD_CROSSING: Table = Table {
    pools: &[Pool {
        rolls: (1, 4),
        entries: &[
            ec("iron_ingot", 10, &[Func::Count(1, 5)]),
            ec("gold_ingot", 5, &[Func::Count(1, 3)]),
            ec("redstone", 5, &[Func::Count(4, 9)]),
            ec("coal", 5, &[Func::Count(3, 8)]),
            ec("bread", 15, &[Func::Count(1, 3)]),
            ec("apple", 15, &[Func::Count(1, 3)]),
            e("iron_pickaxe", 1),
            ec("book", 1, BOOK_R),
        ],
    }],
};

pub static STRONGHOLD_LIBRARY: Table = Table {
    pools: &[Pool {
        rolls: (2, 10),
        entries: &[e("book", 20), ec("paper", 20, &[Func::Count(2, 7)]), e("map", 1), e("compass", 1), ec("book", 10, BOOK_30)],
    }],
};

fn next_int(r: &mut JavaRandom, lo: i32, hi: i32) -> i32 {
    if lo >= hi {
        lo
    } else {
        lo + r.next_int_bounded(hi - lo + 1)
    }
}

/// (min base, min par niveau supplémentaire, plage) du coût d'enchantement vanilla.
fn cost(name: &str) -> (i32, i32, i32) {
    match name {
        "protection" => (1, 11, 11),
        "fire_protection" => (10, 8, 8),
        "feather_falling" => (5, 6, 6),
        "blast_protection" => (5, 8, 8),
        "projectile_protection" => (3, 6, 6),
        "respiration" => (0, 10, 30),
        "aqua_affinity" => (1, 0, 40),
        "thorns" => (10, 20, 50),
        "depth_strider" | "frost_walker" => (0, 10, 15),
        "soul_speed" => (10, 10, 15),
        "binding_curse" | "vanishing_curse" => (25, 0, 50),
        "sharpness" => (1, 11, 20),
        "smite" | "bane_of_arthropods" => (5, 8, 20),
        "knockback" => (5, 20, 50),
        "fire_aspect" => (10, 20, 50),
        "looting" => (15, 9, 50),
        "sweeping" => (5, 9, 15),
        "efficiency" => (1, 10, 50),
        "silk_touch" => (15, 0, 50),
        "unbreaking" => (5, 8, 50),
        "fortune" => (15, 9, 50),
        "power" => (1, 10, 15),
        "punch" => (12, 20, 25),
        "flame" | "infinity" => (20, 0, 30),
        "luck_of_the_sea" | "lure" => (15, 9, 50),
        "loyalty" => (12, 7, 50),
        "impaling" => (1, 8, 20),
        "riptide" => (10, 7, 50),
        "channeling" => (25, 0, 50),
        "multishot" => (20, 0, 50),
        "quick_charge" => (12, 20, 50),
        "piercing" => (1, 10, 50),
        "mending" => (25, 25, 50),
        _ => (1, 10, 50),
    }
}
fn min_cost(name: &str, lvl: i32) -> i32 {
    let (b, p, _) = cost(name);
    // Formules « 10 * lvl » : base 0 et pas 10 -> b + p*lvl ; sinon b + (lvl-1)*p.
    if b == 0 {
        p * lvl
    } else {
        b + (lvl - 1) * p
    }
}
fn max_cost(name: &str, lvl: i32) -> i32 {
    let (_, _, range) = cost(name);
    match name {
        "respiration" => min_cost(name, lvl) + 30,
        _ => min_cost(name, lvl) + range,
    }
}

fn enchantability(item: &str) -> i32 {
    let mat = item.split('_').next().unwrap_or("");
    let armor = ["helmet", "chestplate", "leggings", "boots"].iter().any(|s| item.ends_with(s));
    match (mat, armor) {
        ("book", _) | ("bow", _) | ("crossbow", _) | ("trident", _) | ("fishing", _) => 1,
        ("leather", true) | ("wooden", false) => 15,
        ("chainmail", true) => 12,
        ("iron", true) => 9,
        ("golden", true) => 25,
        ("diamond", true) | ("netherite", true) => 10,
        ("stone", false) => 5,
        ("iron", false) => 14,
        ("diamond", false) => 10,
        ("golden", false) => 22,
        ("netherite", false) => 15,
        _ => 0,
    }
}

fn can_enchant(item: &str, category: &str) -> bool {
    registry().item_by_name(item).map(|d| d.enchant_categories.iter().any(|c| c == category)).unwrap_or(false)
}

fn norm(n: &str) -> &str {
    n.strip_prefix("minecraft:").unwrap_or(n)
}

fn enchant_book(stack: ItemStack, enchs: Vec<Enchantment>) -> ItemStack {
    let mut s = stack;
    if enchs.is_empty() {
        return s;
    }
    let is_book = registry().item_id("book") == s.item;
    if is_book {
        s.item = registry().item_id("enchanted_book");
        s.tag = Some(Box::new(ItemTag { stored_enchantments: enchs, ..Default::default() }));
    } else {
        s.tag = Some(Box::new(ItemTag { enchantments: enchs, ..Default::default() }));
    }
    s
}

/// `EnchantmentHelper.selectEnchantment` (enchant_with_levels).
fn enchant_with_levels(r: &mut JavaRandom, stack: ItemStack, levels: i32, treasure: bool) -> ItemStack {
    let reg = registry();
    let iname = reg.item(stack.item).map(|d| d.name.clone()).unwrap_or_default();
    let ability = enchantability(&iname);
    if ability <= 0 {
        return stack;
    }
    let is_book = iname == "book";
    let mut level = levels + 1 + r.next_int_bounded(ability / 4 + 1) + r.next_int_bounded(ability / 4 + 1);
    let f = (r.next_float() + r.next_float() - 1.0) * 0.15;
    level = ((level as f32 + level as f32 * f).round() as i32).max(1);
    // Enchantements disponibles (ordre du registry).
    let mut list: Vec<(String, i32, u32)> = Vec::new();
    let mut id = 0u16;
    while let Some(d) = reg.enchantment(id) {
        id += 1;
        let n = d.name.as_str();
        if n == "soul_speed" || (d.treasure_only && !treasure) {
            continue;
        }
        if !(is_book || can_enchant(&iname, &d.category)) {
            continue;
        }
        for lvl in (1..=d.max_level as i32).rev() {
            if level >= min_cost(n, lvl) && level <= max_cost(n, lvl) {
                list.push((n.to_string(), lvl, d.weight.max(1)));
                break;
            }
        }
    }
    let mut out: Vec<Enchantment> = Vec::new();
    let pick = |r: &mut JavaRandom, list: &Vec<(String, i32, u32)>| -> usize {
        let total: u32 = list.iter().map(|x| x.2).sum();
        let mut i = r.next_int_bounded(total as i32);
        for (k, x) in list.iter().enumerate() {
            i -= x.2 as i32;
            if i < 0 {
                return k;
            }
        }
        list.len() - 1
    };
    if !list.is_empty() {
        let k = pick(r, &list);
        let mut last = list[k].clone();
        out.push(Enchantment { id: reg.enchantment_by_name(&last.0).map(|d| d.id).unwrap_or(0), level: last.1 as u8 });
        let mut lv = level;
        while r.next_int_bounded(50) <= lv {
            let ex: Vec<String> =
                reg.enchantment_by_name(&last.0).map(|d| d.exclude.iter().map(|s| norm(s).to_string()).collect()).unwrap_or_default();
            list.retain(|x| x.0 != last.0 && !ex.contains(&x.0));
            if list.is_empty() {
                break;
            }
            let k = pick(r, &list);
            last = list[k].clone();
            out.push(Enchantment { id: reg.enchantment_by_name(&last.0).map(|d| d.id).unwrap_or(0), level: last.1 as u8 });
            lv /= 2;
        }
    }
    enchant_book(stack, out)
}

fn enchant_randomly(r: &mut JavaRandom, stack: ItemStack) -> ItemStack {
    let reg = registry();
    let iname = reg.item(stack.item).map(|d| d.name.clone()).unwrap_or_default();
    let is_book = iname == "book";
    let mut list = Vec::new();
    let mut id = 0u16;
    while let Some(d) = reg.enchantment(id) {
        id += 1;
        if d.name == "soul_speed" {
            continue;
        }
        if is_book || can_enchant(&iname, &d.category) {
            list.push((d.id, d.max_level as i32));
        }
    }
    if list.is_empty() {
        return stack;
    }
    let (eid, max) = list[r.next_int_bounded(list.len() as i32) as usize];
    let lvl = next_int(r, 1, max);
    enchant_book(stack, vec![Enchantment { id: eid, level: lvl as u8 }])
}

/// Tire les piles d'une table (`LootTable.getRandomItems`).
pub fn roll(table: &Table, r: &mut JavaRandom) -> Vec<ItemStack> {
    let mut out = Vec::new();
    for pool in table.pools {
        let n = next_int(r, pool.rolls.0, pool.rolls.1);
        let total: i32 = pool.entries.iter().map(|x| x.weight as i32).sum();
        for _ in 0..n {
            let mut i = r.next_int_bounded(total);
            let mut chosen = &pool.entries[0];
            for en in pool.entries {
                i -= en.weight as i32;
                if i < 0 {
                    chosen = en;
                    break;
                }
            }
            if chosen.item.is_empty() {
                continue;
            }
            let mut s = ItemStack::of(chosen.item, 1);
            if s.is_empty() {
                continue;
            }
            for f in chosen.f {
                match *f {
                    Func::Count(a, b) => s.count = next_int(r, a, b).clamp(1, s.max_stack() as i32) as u8,
                    Func::EnchantRandomly => s = enchant_randomly(r, s),
                    Func::EnchantLevels(l, t) => s = enchant_with_levels(r, s, l, t),
                }
            }
            // Fusion des piles identiques (LootTable.createStackSplitter).
            let mut cnt = s.count as i32;
            let max = s.max_stack() as i32;
            while cnt > max {
                let mut p = s.clone();
                p.count = max as u8;
                out.push(p);
                cnt -= max;
            }
            s.count = cnt as u8;
            out.push(s);
        }
    }
    out
}

/// `LootTable.fill` : remplit un conteneur de `slots` cases avec la graine du coffre.
pub fn fill_container(table: &Table, seed: i64, slots: usize) -> Vec<ItemStack> {
    let mut r = JavaRandom::new(seed);
    let stacks = roll(table, &mut r);
    let mut empty: Vec<usize> = (0..slots).collect();
    shuffle(&mut empty, &mut r);
    // shuffleAndSplitItems
    let mut plain: Vec<ItemStack> = Vec::new();
    let mut split: Vec<ItemStack> = Vec::new();
    for s in stacks {
        if s.is_empty() {
            continue;
        }
        if s.count > 1 {
            split.push(s);
        } else {
            plain.push(s);
        }
    }
    while (slots as i32) - (plain.len() as i32) - (split.len() as i32) > 0 && !split.is_empty() {
        let k = next_int(&mut r, 0, split.len() as i32 - 1) as usize;
        let mut s = split.remove(k);
        let n = next_int(&mut r, 1, (s.count / 2).max(1) as i32) as u8;
        let s1 = s.split(n);
        if s.count > 1 && r.next_bool() {
            split.push(s);
        } else {
            plain.push(s);
        }
        if s1.count > 1 && r.next_bool() {
            split.push(s1);
        } else {
            plain.push(s1);
        }
    }
    plain.extend(split);
    shuffle(&mut plain, &mut r);
    let mut items = vec![ItemStack::EMPTY; slots];
    for s in plain {
        match empty.pop() {
            Some(i) => items[i] = s,
            None => break,
        }
    }
    items
}

/// `Collections.shuffle(list, rnd)`.
pub fn shuffle<T>(v: &mut [T], r: &mut JavaRandom) {
    let mut i = v.len();
    while i > 1 {
        let j = r.next_int_bounded(i as i32) as usize;
        v.swap(i - 1, j);
        i -= 1;
    }
}
