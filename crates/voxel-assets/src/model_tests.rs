//! Tests d'intégration de la cuisson complète (`bake_all`) : pack de secours et mini-pack JSON.
#![cfg(test)]

use crate::atlas::TextureAtlas;
use crate::model::{bake_all, builtin_coverage, java_first_long, BakedQuad, BlockModels, ItemModel, ItemModels, RenderLayer};
use crate::RawPack;
use std::sync::OnceLock;
use voxel_core::{registry, BlockPos, BlockStateId, Direction};

fn baked() -> &'static (TextureAtlas, BlockModels, ItemModels) {
    static B: OnceLock<(TextureAtlas, BlockModels, ItemModels)> = OnceLock::new();
    B.get_or_init(|| {
        let mut pack = RawPack::default();
        crate::fallback::fill_missing(&mut pack);
        bake_all(&mut pack)
    })
}

fn st(s: &str) -> BlockStateId {
    registry().parse_state(s).unwrap_or_else(|| panic!("état inconnu {s}"))
}

fn quads(s: &str) -> &'static [BakedQuad] {
    &baked().1.per_state[st(s) as usize][0].1.quads
}

/// Nom du sprite contenant l'UV du premier sommet.
fn sprite_of(q: &BakedQuad) -> String {
    let atlas = &baked().0;
    let c = [(q.uv[0][0] + q.uv[2][0]) / 2.0, (q.uv[0][1] + q.uv[2][1]) / 2.0];
    atlas
        .sprites
        .iter()
        .find(|(_, sp)| c[0] >= sp.u0.min(sp.u1) && c[0] <= sp.u0.max(sp.u1) && c[1] >= sp.v0.min(sp.v1) && c[1] <= sp.v0.max(sp.v1))
        .map(|(n, _)| n.clone())
        .unwrap_or_default()
}

#[test]
fn every_registry_state_is_baked() {
    let (_, bm, im) = baked();
    let reg = registry();
    assert_eq!(bm.per_state.len(), reg.state_count());
    assert_eq!(bm.outlines.len(), reg.state_count());
    for (s, v) in bm.per_state.iter().enumerate() {
        assert!(!v.is_empty(), "aucune variante pour {}", reg.state_to_string(s as BlockStateId));
        let air_like = reg.is_air(s as BlockStateId)
            || matches!(
                reg.block_of(s as BlockStateId).name.as_str(),
                "water" | "lava" | "bubble_column" | "moving_piston" | "barrier" | "structure_void"
            );
        // Mur sans poteau ni côté : multipart vide, invisible comme en vanilla.
        let empty_ok = air_like || reg.block_of(s as BlockStateId).name.ends_with("_wall");
        if air_like {
            assert!(v[0].1.quads.is_empty(), "{}", reg.state_to_string(s as BlockStateId));
        } else if !empty_ok {
            assert!(!v[0].1.quads.is_empty(), "{}", reg.state_to_string(s as BlockStateId));
        }
    }
    assert!(bm.is_fluid(reg.default_state("water")) && bm.is_fluid(reg.default_state("lava")));
    assert!(!bm.is_fluid(reg.default_state("stone")));
    assert_eq!(im.per_item.len(), reg.items.len());
    let distinct: std::collections::HashSet<*const crate::model::BakedModel> =
        bm.per_state.iter().flat_map(|v| v.iter().map(|(_, m)| std::sync::Arc::as_ptr(m))).collect();
    let quads: usize = bm.per_state.iter().map(|v| v[0].1.quads.len()).sum();
    println!(
        "états={} modèles cuits distincts={} quads (variante 0)={} sprites atlas={} atlas={}x{}",
        bm.per_state.len(),
        distinct.len(),
        quads,
        baked().0.sprites.len(),
        baked().0.width,
        baked().0.height
    );
}

#[test]
fn isolated_cube_has_six_culled_faces() {
    for v in &baked().1.per_state[1] {
        assert_eq!(v.1.quads.len(), 6);
        for q in &v.1.quads {
            assert_eq!(q.cull, Some(q.face));
            assert_eq!(q.tint, -1);
            assert_eq!(sprite_of(q), "block/stone");
        }
    }
    // Pierre : variantes miroir (4) comme vanilla.
    assert_eq!(baked().1.per_state[1].len(), 4);
    assert_eq!(baked().1.get(1, BlockPos::new(3, 64, -7)).quads.len(), 6);
}

#[test]
fn stairs_quad_counts_and_orientation() {
    let base = "minecraft:oak_stairs[facing=north,half=bottom,shape=";
    assert_eq!(quads(&format!("{base}straight,waterlogged=false]")).len(), 11);
    assert_eq!(quads(&format!("{base}inner_left,waterlogged=false]")).len(), 15);
    assert_eq!(quads(&format!("{base}outer_right,waterlogged=false]")).len(), 11);
    for facing in ["north", "south", "east", "west"] {
        for half in ["bottom", "top"] {
            let q = quads(&format!("minecraft:oak_stairs[facing={facing},half={half},shape=straight,waterlogged=false]"));
            assert_eq!(q.len(), 11);
            // La partie pleine hauteur est du côté `facing`.
            let (axis, sign) = match facing {
                "north" => (2, -1.0),
                "south" => (2, 1.0),
                "west" => (0, -1.0),
                _ => (0, 1.0),
            };
            for quad in q {
                for p in quad.pos {
                    let in_step_half = if half == "bottom" { p[1] > 0.5 + 1e-4 } else { p[1] < 0.5 - 1e-4 };
                    if in_step_half {
                        assert!((p[axis] - 0.5) * sign >= -1e-4, "{facing} {half} {p:?}");
                    }
                }
            }
        }
    }
}

#[test]
fn slab_bounds() {
    let max_y = |s: &str| quads(s).iter().flat_map(|q| q.pos).map(|p| p[1]).fold(f32::MIN, f32::max);
    let min_y = |s: &str| quads(s).iter().flat_map(|q| q.pos).map(|p| p[1]).fold(f32::MAX, f32::min);
    assert!((max_y("oak_slab[type=bottom]") - 0.5).abs() < 1e-5);
    assert!((min_y("oak_slab[type=top]") - 0.5).abs() < 1e-5);
    assert_eq!(quads("oak_slab[type=double]").len(), 6);
    assert_eq!(sprite_of(&quads("oak_slab[type=double]")[0]), "block/oak_planks");
    let o = baked().1.outline(st("oak_slab[type=top]"));
    assert!((o[0].min.y - 0.5).abs() < 1e-9);
}

#[test]
fn log_axis_x_rotation() {
    for q in quads("oak_log[axis=x]") {
        let s = sprite_of(q);
        if matches!(q.face, Direction::West | Direction::East) {
            assert_eq!(s, "block/oak_log_top");
        } else {
            assert_eq!(s, "block/oak_log", "{:?}", q.face);
        }
    }
    for q in quads("oak_log[axis=y]") {
        if matches!(q.face, Direction::Up | Direction::Down) {
            assert_eq!(sprite_of(q), "block/oak_log_top");
        }
    }
}

#[test]
fn uvs_lie_inside_the_atlas_sprite() {
    let atlas = &baked().0;
    let sp = atlas.sprite("block/stone");
    for q in quads("stone") {
        for uv in q.uv {
            assert!(uv[0] >= sp.u0 - 1e-6 && uv[0] <= sp.u1 + 1e-6 && uv[1] >= sp.v0 - 1e-6 && uv[1] <= sp.v1 + 1e-6);
        }
    }
    for v in &baked().1.per_state {
        for q in &v[0].1.quads {
            for uv in q.uv {
                assert!((-1e-6..=1.0 + 1e-6).contains(&uv[0]) && (-1e-6..=1.0 + 1e-6).contains(&uv[1]));
            }
        }
    }
}

#[test]
fn grass_block_overlay_and_layers() {
    let s = st("grass_block[snowy=false]");
    let vars = &baked().1.per_state[s as usize];
    assert_eq!(vars.len(), 4, "4 rotations aléatoires vanilla");
    let q = &vars[0].1.quads;
    assert_eq!(q.len(), 10);
    let top = q.iter().find(|q| q.face == Direction::Up).unwrap();
    assert_eq!(top.tint, 0);
    assert_eq!(sprite_of(top), "block/grass_block_top");
    let overlays: Vec<_> = q.iter().filter(|q| sprite_of(q) == "block/grass_block_side_overlay").collect();
    assert_eq!(overlays.len(), 4);
    assert!(overlays.iter().all(|q| q.tint == 0));
    assert!(q.iter().filter(|q| sprite_of(q) == "block/grass_block_side").all(|q| q.tint == -1));
    assert_eq!(vars[0].1.layer, RenderLayer::CutoutMipped);
    let leaves = &baked().1.per_state[registry().default_state("oak_leaves") as usize][0].1;
    assert!(leaves.quads.iter().all(|q| q.tint == 0));
    assert_eq!(baked().1.per_state[registry().default_state("glass") as usize][0].1.layer, RenderLayer::Cutout);
}

#[test]
fn plants_torches_doors_fences_panes() {
    let poppy = &baked().1.per_state[registry().default_state("poppy") as usize][0].1;
    assert_eq!(poppy.quads.len(), 4);
    assert!(!poppy.ao);
    assert_eq!(poppy.offset, crate::model::OffsetType::XZ);
    assert!(poppy.quads.iter().all(|q| !q.shade && q.cull.is_none()));
    // Torche murale (rotation 22.5°) : sommets hors du plan du mur.
    let wt = quads("wall_torch[facing=north]");
    assert_eq!(wt.len(), 6);
    assert!(wt.iter().flat_map(|q| q.pos).any(|p| p[2] > 0.9));
    // Porte : une boîte de 3 px.
    let d = quads("oak_door[facing=north,half=lower,hinge=left,open=false,powered=false]");
    assert_eq!(d.len(), 5);
    let zs: Vec<f32> = d.iter().flat_map(|q| q.pos).map(|p| p[2]).collect();
    let (mn, mx) = (zs.iter().cloned().fold(f32::MAX, f32::min), zs.iter().cloned().fold(f32::MIN, f32::max));
    assert!((mn - 13.0 / 16.0).abs() < 1e-5 && (mx - 1.0).abs() < 1e-5, "porte nord au sud du bloc ({mn}..{mx})");
    // Clôture : poteau + 2 côtés.
    assert_eq!(quads("oak_fence[east=true,north=false,south=false,waterlogged=false,west=true]").len(), 6 + 2 * 10);
    // Vitre isolée : poteau + 4 « noside ».
    assert_eq!(quads("glass_pane[east=false,north=false,south=false,waterlogged=false,west=false]").len(), 2 + 4);
    // Fluide : pas de quads, particule eau.
    let w = &baked().1.per_state[registry().default_state("water") as usize][0].1;
    assert!(w.quads.is_empty());
    assert_eq!(w.particle, *baked().0.sprite("block/water_still"));
}

#[test]
fn items_are_flat_block_or_special() {
    let (atlas, _, im) = baked();
    let reg = registry();
    match im.get(reg.item_id("stick")) {
        ItemModel::Flat { layers } => assert_eq!(layers[0].0, *atlas.sprite("item/stick")),
        m => panic!("{m:?}"),
    }
    assert!(matches!(im.get(reg.item_id("stone")), ItemModel::Block { state: 1 }));
    assert!(matches!(im.get(reg.item_id("chest")), ItemModel::Special { .. }));
    assert!(im.baked(reg.item_id("oak_fence")).is_some_and(|m| m.quads.len() == 24));
}

#[test]
fn java_random_matches_reference() {
    // new java.util.Random(0).nextLong()
    assert_eq!(java_first_long(0), -4962768465676381896);
}

#[test]
fn json_pack_overrides_with_fallback() {
    let mut pack = RawPack::default();
    crate::fallback::fill_missing(&mut pack);
    let m = |k: &str, v: &str| (k.to_string(), v.to_string());
    pack.models.extend([
        m("block/my_slabby", r##"{"parent":"block/block","textures":{"particle":"#side"},
            "elements":[{"from":[0,0,0],"to":[16,4,16],"faces":{"up":{"texture":"#top","cullface":"up"},"north":{"texture":"#side","tintindex":0}}}]}"##),
        m("block/stone", r##"{"parent":"block/my_slabby","textures":{"top":"#side","side":"block/custom_side"}}"##),
        m("block/loop_a", r##"{"parent":"block/loop_b"}"##),
        m("block/loop_b", r##"{"parent":"block/loop_a"}"##),
        m("block/post_only", r##"{"elements":[{"from":[7,0,7],"to":[9,16,9],"faces":{"up":{"texture":"#t"}}}],"textures":{"t":"block/oak_planks"}}"##),
        m("item/stick", r##"{"parent":"item/generated","textures":{"layer0":"item/custom_stick"}}"##),
    ]);
    pack.blockstates.extend([
        m("stone", r#"{"variants":{"":{"model":"minecraft:block/stone","y":90}}}"#),
        m("dirt", r#"{"variants":{"":{"model":"block/loop_a"}}}"#),
        m("oak_fence", r#"{"multipart":[{"when":{"OR":[{"north":"true"},{"south":"true"}]},"apply":{"model":"block/post_only"}}]}"#),
    ]);
    let (atlas, bm, im) = bake_all(&mut pack);
    let reg = registry();
    // Parent + références #side → texture du pack.
    let q = &bm.per_state[1][0].1.quads;
    assert_eq!(q.len(), 2);
    let north = q.iter().find(|q| q.tint == 0).unwrap();
    assert_eq!(north.face, Direction::East, "rotation y=90 appliquée");
    assert!(atlas.has("block/custom_side"));
    // Cycle de parents → modèle intégré.
    assert_eq!(bm.per_state[reg.default_state("dirt") as usize][0].1.quads.len(), 6);
    // Multipart OR.
    let fence = |props: &[(&str, &str)]| reg.state_with("oak_fence", props).unwrap() as usize;
    assert_eq!(bm.per_state[fence(&[("south", "true")])][0].1.quads.len(), 1);
    assert_eq!(bm.per_state[fence(&[])][0].1.quads.len(), 0);
    match im.get(reg.item_id("stick")) {
        ItemModel::Flat { layers } => assert_eq!(layers[0].0, *atlas.sprite("item/custom_stick")),
        m => panic!("{m:?}"),
    }
}

#[test]
fn coverage_report() {
    let (dedicated, cube_all, generic, names) = builtin_coverage();
    println!("couverture des états : dédiés={dedicated} cube_all={cube_all} génériques={generic}");
    println!("blocs génériques restants ({}) : {names:?}", names.len());
    assert_eq!(dedicated + cube_all + generic, registry().state_count());
    assert!(generic * 100 < registry().state_count(), "trop d'états génériques : {names:?}");
}
