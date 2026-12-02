//! Scène de démonstration pour les captures de test (`FERROCUBE_RENDER_DEMO=1`) : ajoute des
//! entités devant la caméra, vise un bloc et affiche une étape de casse. N'a aucun effet en jeu normal.
use super::camera::look_dir;
use super::RenderView;
use crate::game::world::{ClientEntity, ClientWorld};
use glam::DVec3;
use voxel_core::{BlockGetter, BlockPos, ItemStack};
use voxel_net::{EntityKind, EntityMeta};

fn ground(world: &ClientWorld, x: f64, z: f64) -> f64 {
    let p = BlockPos::new(x.floor() as i32, 0, z.floor() as i32);
    world.chunks.get(&p.chunk()).map(|c| c.height(p.local().0, p.local().2) as f64).unwrap_or(64.0)
}

pub fn populate(world: &mut ClientWorld, view: &mut RenderView) {
    view.hide_hand = false;
    view.held_item = match std::env::var("FERROCUBE_RENDER_HAND").as_deref() {
        Ok("empty") => ItemStack::EMPTY,
        Ok(name) if !name.is_empty() => ItemStack::of(name, 1),
        _ => ItemStack::of("diamond_pickaxe", 1),
    };
    view.swing_progress = std::env::var("FERROCUBE_RENDER_SWING").ok().and_then(|v| v.parse().ok()).unwrap_or(0.0);
    // Caméra à 5 blocs au-dessus du sol pour cadrer la scène.
    view.eye.y = ground(world, view.eye.x, view.eye.z) + 5.0;
    let d = look_dir(view.yaw, 0.0).as_dvec3();
    let side = DVec3::new(-d.z, 0.0, d.x);
    // Jeux de mobs supplémentaires (`FERROCUBE_RENDER_DEMO_SET=nether|overworld2`).
    let set = std::env::var("FERROCUBE_RENDER_DEMO_SET").unwrap_or_default();
    if world.entities.is_empty() && (set == "nether" || set == "overworld2") {
        extra_set(world, view, &set);
    }
    if world.entities.is_empty() {
        let kinds = ["pig", "cow", "sheep", "chicken", "zombie", "skeleton", "creeper", "spider", "enderman"];
        for (i, k) in kinds.iter().enumerate() {
            let off = (i as f64 - 4.0) * 1.6;
            let mut p = view.eye + d * 9.0 + side * off;
            p.y = ground(world, p.x, p.z);
            let yaw = view.yaw + 180.0 + (i as f32 * 25.0 - 100.0);
            let mut e = ClientEntity::new(
                100 + i as u32,
                EntityKind::Typed { type_name: k.to_string() },
                p,
                yaw,
                0.0,
                yaw,
                EntityMeta { variant: (i as u32 * 3) % 16, ..Default::default() },
            );
            match *k {
                "creeper" => e.meta.flags = 1,
                "enderman" => {
                    e.meta.variant = voxel_core::registry().default_state("grass_block") as u32;
                    e.meta.flags = 4;
                }
                "zombie" => {
                    e.equipment =
                        ["iron_sword", "", "iron_boots", "iron_leggings", "iron_chestplate", "iron_helmet"].map(|n| ItemStack::of(n, 1));
                }
                "skeleton" => e.equipment[0] = ItemStack::of("bow", 1),
                "sheep" => e.eat_ticks = 20,
                _ => {}
            }
            e.limb_swing = i as f32 * 2.0;
            e.limb_swing_amount = 0.6;
            e.prev_limb_swing_amount = 0.6;
            e.hurt_ticks = if *k == "pig" { 5 } else { 0 };
            world.entities.insert(e.id, e);
        }
        let mut p = view.eye + d * 6.0 - side * 3.0;
        p.y = ground(world, p.x, p.z);
        let yaw = view.yaw + 160.0;
        let pl = ClientEntity::new(200, EntityKind::Player { name: "Steve".into() }, p, yaw, 0.0, yaw + 20.0, EntityMeta::default());
        let mut pl = pl;
        pl.equipment = ["diamond_sword", "", "diamond_boots", "golden_leggings", "diamond_chestplate", "leather_helmet"].map(|n| {
            if n.is_empty() {
                ItemStack::EMPTY
            } else {
                ItemStack::of(n, 1)
            }
        });
        world.entities.insert(pl.id, pl);
        for (i, v) in [1u16, 20, 150].iter().enumerate() {
            let mut p = view.eye + d * 5.0 - side * (1.0 + i as f64 * 0.7);
            p.y = ground(world, p.x, p.z) + 0.6;
            let o = ClientEntity::new(400 + i as u32, EntityKind::ExperienceOrb { value: *v }, p, 0.0, 0.0, 0.0, EntityMeta::default());
            world.entities.insert(o.id, o);
        }
        for (i, name) in ["diamond_sword", "oak_log", "apple"].iter().enumerate() {
            let mut p = view.eye + d * 5.0 + side * (i as f64 * 0.8);
            p.y = ground(world, p.x, p.z);
            let it = ClientEntity::new(
                300 + i as u32,
                EntityKind::Item { stack: ItemStack::of(name, 1) },
                p,
                0.0,
                0.0,
                0.0,
                EntityMeta::default(),
            );
            world.entities.insert(it.id, it);
        }
    }
    // Bloc visé et casse : bloc de surface à 4 blocs devant.
    let t = view.eye + d * 4.0 + side * 2.0;
    let mut tp = BlockPos::new(t.x.floor() as i32, ground(world, t.x, t.z) as i32 + 2, t.z.floor() as i32);
    while tp.y > 0 && voxel_core::registry().is_air(world.get(tp)) {
        tp = tp.down();
    }
    if !voxel_core::registry().is_air(world.get(tp)) {
        view.target = Some(tp);
        view.breaking = Some((tp, 6));
    }
}

/// Mobs du Nether ou ajouts de l'Overworld alignés devant la caméra (poses et équipements variés).
fn extra_set(world: &mut ClientWorld, view: &RenderView, set: &str) {
    let d = look_dir(view.yaw, 0.0).as_dvec3();
    let side = DVec3::new(-d.z, 0.0, d.x);
    // `FERROCUBE_RENDER_DEMO_ONLY=a,b` : liste explicite de types (captures ciblées).
    let only = std::env::var("FERROCUBE_RENDER_DEMO_ONLY").unwrap_or_default();
    let only: Vec<&str> = only.split(',').filter(|s| !s.is_empty()).collect();
    let kinds: &[&str] = if !only.is_empty() {
        &only
    } else if set == "nether" {
        &["piglin", "zombified_piglin", "hoglin", "zoglin", "strider", "blaze", "magma_cube", "wither_skeleton", "piglin"]
    } else {
        &["slime", "drowned", "husk", "stray", "witch", "wolf", "wolf", "cave_spider", "silverfish", "squid", "bat"]
    };
    let n = kinds.len() as f64;
    for (i, k) in kinds.iter().enumerate() {
        let off = (i as f64 - (n - 1.0) / 2.0) * 1.7;
        let mut p = view.eye + d * 8.0 + side * off;
        p.y = ground(world, p.x, p.z);
        if matches!(*k, "bat" | "squid") {
            p.y += 1.5;
        }
        let yaw = view.yaw + 180.0 + (i as f32 * 20.0 - 80.0);
        let mut meta = EntityMeta::default();
        let mut e_eq: [ItemStack; 6] = Default::default();
        match (*k, i) {
            ("piglin", 0) => e_eq[0] = ItemStack::of("golden_sword", 1),
            ("piglin", _) => {
                e_eq[0] = ItemStack::of("crossbow", 1);
                e_eq[1] = ItemStack::of("gold_ingot", 1);
                meta.flags = 8;
            }
            ("zombified_piglin", _) => {
                e_eq[0] = ItemStack::of("golden_sword", 1);
                meta.flags = 4;
            }
            ("wither_skeleton", _) => e_eq[0] = ItemStack::of("stone_sword", 1),
            ("stray", _) => e_eq[0] = ItemStack::of("bow", 1),
            ("magma_cube", _) | ("slime", _) => meta.variant = 2,
            ("strider", _) => meta.flags = 64,
            ("blaze", _) => meta.on_fire = true,
            ("wolf", 5) => meta.flags = 16 | 32,
            ("wolf", _) => meta.flags = 4,
            _ => {}
        }
        let mut e = ClientEntity::new(600 + i as u32, EntityKind::Typed { type_name: k.to_string() }, p, yaw, 0.0, yaw, meta);
        e.equipment = e_eq;
        e.limb_swing = i as f32 * 2.0;
        e.limb_swing_amount = 0.5;
        e.prev_limb_swing_amount = 0.5;
        e.age = 7 + i as u32 * 5;
        world.entities.insert(e.id, e);
    }
    if set == "nether" {
        // Ghast au loin (tir) et boules de feu.
        let mut p = view.eye + d * 22.0 + side * 6.0;
        p.y = ground(world, p.x, p.z) + 3.0;
        let yaw = view.yaw + 180.0;
        let g = ClientEntity::new(
            700,
            EntityKind::Typed { type_name: "ghast".into() },
            p,
            yaw,
            0.0,
            yaw,
            EntityMeta { flags: 4, ..Default::default() },
        );
        world.entities.insert(g.id, g);
        for (j, t) in ["fireball", "small_fireball"].iter().enumerate() {
            let mut q = view.eye + d * 5.0 - side * (2.0 + j as f64);
            q.y = ground(world, q.x, q.z) + 1.5;
            let f =
                ClientEntity::new(710 + j as u32, EntityKind::Typed { type_name: t.to_string() }, q, 0.0, 0.0, 0.0, EntityMeta::default());
            world.entities.insert(f.id, f);
        }
    }
}

/// Place la caméra sous la surface de l'eau la plus proche (`FERROCUBE_RENDER_UNDERWATER=1`).
pub fn underwater(world: &ClientWorld, view: &mut RenderView) {
    let reg = voxel_core::registry();
    let water = |p: BlockPos| reg.block_of(world.get(p)).name == "water";
    let (cx, cz) = (view.eye.x.floor() as i32, view.eye.z.floor() as i32);
    for r in 0..64i32 {
        for dx in -r..=r {
            for dz in -r..=r {
                if dx.abs() != r && dz.abs() != r {
                    continue;
                }
                let (x, z) = (cx + dx, cz + dz);
                let h = ground(world, x as f64 + 0.5, z as f64 + 0.5) as i32 - 1;
                let top = BlockPos::new(x, h, z);
                if water(top) && water(top.down()) && water(top.down().down()) {
                    view.eye = DVec3::new(x as f64 + 0.5, h as f64 - 0.4, z as f64 + 0.5);
                    view.pitch = -15.0;
                    return;
                }
            }
        }
    }
}
