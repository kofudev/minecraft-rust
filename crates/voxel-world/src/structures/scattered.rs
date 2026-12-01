//! Structures « éparpillées » 1.16.5 : temple du désert, temple de la jungle, cabane de sorcière
//! (`ScatteredFeaturePiece` : orientation aléatoire, hauteur = moyenne du sol sur l'emprise).
//! Les pièces sont recodées depuis la géométrie vanilla (volumes, pièges, butin) ; le détail
//! décoratif est approché. Les dispensers et fils de déclenchement sont des blocs statiques.
use super::loot::{DESERT_PYRAMID, JUNGLE_TEMPLE, JUNGLE_TEMPLE_DISPENSER};
use super::piece::*;
use super::Kind;
use crate::blocks::{st, stp};
use crate::rng::JavaRandom;
use voxel_core::block_entity::ContainerKind;
use voxel_core::BlockEntity;

fn stairs(name: &str, facing: &str) -> u16 {
    stp(name, &[("facing", facing), ("half", "bottom"), ("shape", "straight"), ("waterlogged", "false")])
}

/// `updateAverageGroundHeight` : moyenne de max(sol, 64) sur l'emprise (division entière).
fn ground_height(env: &dyn Env, bb: &BBox) -> i32 {
    let (mut sum, mut n) = (0i64, 0i64);
    for z in bb.z0..=bb.z1 {
        for x in bb.x0..=bb.x1 {
            sum += env.terrain_top(x, z).max(64) as i64;
            n += 1;
        }
    }
    (sum / n.max(1)) as i32
}

pub fn build(kind: Kind, env: &dyn Env, cx: i32, cz: i32) -> Blueprint {
    let seed = env.world_seed();
    let mut rng = JavaRandom::new(0);
    rng.set_large_feature_seed(seed, cx, cz);
    let (w, h, d) = match kind {
        Kind::DesertPyramid => (21, 15, 21),
        Kind::JungleTemple => (12, 10, 15),
        _ => (7, 7, 9),
    };
    let dir = Dir::random(&mut rng);
    let (x, z) = (cx * 16, cz * 16);
    let mut bb = if matches!(dir, Dir::North | Dir::South) {
        BBox::new(x, 64, z, x + w - 1, 64 + h - 1, z + d - 1)
    } else {
        BBox::new(x, 64, z, x + d - 1, 64 + h - 1, z + w - 1)
    };
    let gh = ground_height(env, &bb);
    bb = bb.moved(0, gh - bb.y0, 0);
    let mut bp = Blueprint::default();
    let mut c = Ctx { bp: &mut bp, env, bb, dir: Some(dir), rng: &mut rng };
    match kind {
        Kind::DesertPyramid => desert(&mut c),
        Kind::JungleTemple => jungle(&mut c),
        _ => hut(&mut c),
    }
    bp
}

fn desert(c: &mut Ctx) {
    let sand = st("sandstone");
    let cut = st("cut_sandstone");
    let chis = st("chiseled_sandstone");
    let air = 0;
    let (orange, blue) = (st("orange_terracotta"), st("blue_terracotta"));
    c.fill(0, -4, 0, 20, 0, 20, sand);
    for i in 1..=9 {
        c.fill(i, i, i, 20 - i, i, 20 - i, sand);
        c.fill(i + 1, i, i + 1, 19 - i, i, 19 - i, air);
    }
    c.fill(9, 10, 9, 11, 10, 11, sand);
    for x in 0..21 {
        for z in 0..21 {
            c.column_down(sand, x, -5, z);
        }
    }
    // Tours d'angle côté entrée (z = 0..4).
    for (x0, x1) in [(0, 4), (16, 20)] {
        c.boxed(x0, 0, 0, x1, 9, 4, sand, air, false);
        c.fill(x0 + 1, 10, 1, x1 - 1, 10, 3, sand);
        let m = (x0 + x1) / 2;
        c.place(stairs("sandstone_stairs", "north"), m, 10, 0);
        c.place(stairs("sandstone_stairs", "south"), m, 10, 4);
        c.place(stairs("sandstone_stairs", "east"), x0, 10, 2);
        c.place(stairs("sandstone_stairs", "west"), x1, 10, 2);
        c.fill(x0 + 1, 1, 1, x1 - 1, 3, 3, air);
    }
    // Entrée et galerie centrale.
    c.fill(9, 1, 0, 11, 3, 4, air);
    c.fill(8, 4, 0, 12, 4, 4, chis);
    // Sol décoré de la salle centrale (croix d'argile cuite) et piliers.
    c.fill(5, 0, 5, 15, 0, 15, cut);
    for i in 7..=13 {
        c.place(orange, i, 0, 10);
        c.place(orange, 10, 0, i);
    }
    c.place(blue, 10, 0, 10);
    for (px, pz) in [(7, 7), (13, 7), (7, 13), (13, 13)] {
        c.fill(px, 1, pz, px, 4, pz, chis);
    }
    // Chambre au trésor : coffres sur le palier, plaque de pression au-dessus de 9 TNT.
    c.boxed(7, -15, 7, 13, -9, 13, cut, 0, false);
    c.fill(8, -14, 8, 12, -14, 12, sand);
    c.fill(9, -14, 9, 11, -14, 11, st("tnt"));
    c.fill(8, -13, 8, 12, -13, 12, cut);
    c.fill(10, -11, 10, 10, -1, 10, air);
    c.place(st("stone_pressure_plate"), 10, -12, 10);
    c.place(st("tnt"), 10, -13, 10);
    for (x, z, f) in [(12, 10, Dir::West), (8, 10, Dir::East), (10, 12, Dir::North), (10, 8, Dir::South)] {
        c.chest(x, -12, z, f, &DESERT_PYRAMID);
    }
    c.place(blue, 10, 0, 10);
}

fn jungle(c: &mut Ctx) {
    let moss = st("mossy_cobblestone");
    let cob = st("cobblestone");
    let air = 0;
    let sel = |r: &mut JavaRandom, _x: i32, _y: i32, _z: i32, _e: bool| if r.next_float() < 0.4 { cob } else { moss };
    c.boxed_sel(0, -4, 0, 11, 0, 14, false, &mut { sel });
    // Trois niveaux en retrait (volumes de `JunglePyramidPiece`).
    c.boxed_sel(0, 1, 0, 11, 3, 14, false, &mut { sel });
    c.fill(1, 1, 1, 10, 3, 13, air);
    c.boxed_sel(2, 4, 2, 9, 6, 12, false, &mut { sel });
    c.fill(3, 4, 3, 8, 6, 11, air);
    c.boxed_sel(3, 7, 4, 8, 9, 10, false, &mut { sel });
    c.fill(4, 7, 5, 7, 8, 9, air);
    // Entrée avec escalier.
    c.fill(5, 1, 0, 6, 2, 0, air);
    c.place(stairs("cobblestone_stairs", "south"), 5, 0, 0);
    c.place(stairs("cobblestone_stairs", "south"), 6, 0, 0);
    // Couloir piégé : fils de déclenchement + dispensers d'flèches (statiques).
    let hook_w = stp("tripwire_hook", &[("facing", "west"), ("attached", "true"), ("powered", "false")]);
    let hook_e = stp("tripwire_hook", &[("facing", "east"), ("attached", "true"), ("powered", "false")]);
    for z in [4, 6] {
        c.place(hook_w, 1, 1, z);
        c.place(hook_e, 10, 1, z);
        for x in 2..=9 {
            c.place(stp("tripwire", &[("attached", "true"), ("east", "true"), ("west", "true")]), x, 1, z);
        }
    }
    let disp = stp("dispenser", &[("facing", "south"), ("triggered", "false")]);
    for x in [3, 8] {
        c.place(disp, x, 2, 3);
        let items = super::loot::fill_container(&JUNGLE_TEMPLE_DISPENSER, c.rng.next_long(), 9);
        c.block_entity(x, 2, 3, BlockEntity::Container { kind: ContainerKind::Dispenser, items, custom_name: None });
    }
    // Chambre au trésor (niveau 2) fermée par des pistons, deux leviers sur le mur.
    c.place(stp("lever", &[("face", "wall"), ("facing", "south"), ("powered", "false")]), 4, 5, 3);
    c.place(stp("lever", &[("face", "wall"), ("facing", "south"), ("powered", "false")]), 7, 5, 3);
    c.place(stp("sticky_piston", &[("facing", "south"), ("extended", "false")]), 5, 5, 4);
    c.place(stp("sticky_piston", &[("facing", "south"), ("extended", "false")]), 6, 5, 4);
    c.chest(4, 5, 10, Dir::North, &JUNGLE_TEMPLE);
    c.chest(7, 5, 10, Dir::North, &JUNGLE_TEMPLE);
    // Lianes extérieures.
    for _ in 0..40 {
        let x = c.rng.next_int_bounded(12);
        let y = 1 + c.rng.next_int_bounded(3);
        c.chance_place(
            0.5,
            stp("vine", &[("south", "true"), ("north", "false"), ("east", "false"), ("west", "false"), ("up", "false")]),
            x,
            y,
            -1,
        );
    }
}

fn hut(c: &mut Ctx) {
    let planks = st("spruce_planks");
    let log = stp("oak_log", &[("axis", "y")]);
    let air = 0;
    c.fill(1, 1, 1, 5, 1, 7, planks);
    c.fill(1, 4, 2, 5, 4, 7, planks);
    c.fill(2, 1, 0, 4, 1, 0, planks);
    c.fill(2, 2, 2, 3, 3, 2, planks);
    c.boxed(1, 2, 2, 5, 3, 7, planks, air, false);
    c.fill(2, 2, 3, 4, 3, 6, air);
    for (x, z) in [(1, 2), (5, 2), (1, 7), (5, 7)] {
        c.place(log, x, 2, z);
        c.place(log, x, 3, z);
        c.column_down(log, x, 1, z);
    }
    c.place(st("crafting_table"), 3, 2, 6);
    c.place(stp("cauldron", &[("level", "0")]), 4, 2, 6);
    c.place(st("potted_red_mushroom"), 1, 2, 1);
    c.place(
        stp("spruce_door", &[("facing", "south"), ("half", "lower"), ("hinge", "left"), ("open", "false"), ("powered", "false")]),
        3,
        2,
        2,
    );
    c.place(
        stp("spruce_door", &[("facing", "south"), ("half", "upper"), ("hinge", "left"), ("open", "false"), ("powered", "false")]),
        3,
        3,
        2,
    );
    c.place(stairs("spruce_stairs", "north"), 3, 1, 0);
    for x in 1..=5 {
        c.place(stairs("spruce_stairs", "north"), x, 5, 2);
        c.place(stairs("spruce_stairs", "south"), x, 5, 8);
    }
    c.fill(1, 5, 3, 5, 5, 7, planks);
}
