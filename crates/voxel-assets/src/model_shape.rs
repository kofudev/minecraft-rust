//! Boîtes de sélection (formes de contour `getShape` vanilla 1.16.5) pour les blocs dont le
//! contour diffère de la forme de collision (plantes, torches, boutons, clôtures, murs...).
//! Pour les autres : forme de collision du registry ; sinon bornes du modèle (voir `model.rs`).
//! Les blocs à `OffsetType` (fleurs, herbes, bambou) doivent voir leur contour décalé du même
//! décalage que le modèle (`OffsetType::offset_at`), comme vanilla.

use voxel_core::{registry, Aabb, BlockStateId};

fn px(x0: f64, y0: f64, z0: f64, x1: f64, y1: f64, z1: f64) -> Aabb {
    Aabb::from_coords(x0 / 16.0, y0 / 16.0, z0 / 16.0, x1 / 16.0, y1 / 16.0, z1 / 16.0)
}

/// Boîte murale selon `facing` (nord = collée au mur sud), définie pour le nord.
fn wall_box(facing: &str, b: [f64; 6]) -> Aabb {
    let [x0, y0, z0, x1, y1, z1] = b;
    match facing {
        "south" => px(x0, y0, 16.0 - z1, x1, y1, 16.0 - z0),
        "west" => px(z0, y0, x0, z1, y1, x1),
        "east" => px(16.0 - z1, y0, x0, 16.0 - z0, y1, x1),
        _ => px(x0, y0, z0, x1, y1, z1),
    }
}

/// Forme de contour explicite ; None = utiliser collision puis bornes du modèle.
pub fn outline(state: BlockStateId) -> Option<Vec<Aabb>> {
    let reg = registry();
    let b = reg.block_of(state);
    let n = b.name.as_str();
    let g = |k: &str| reg.prop(state, k).unwrap_or("");
    let bo = |k: &str| reg.prop_bool(state, k).unwrap_or(false);
    let age = reg.prop_int(state, "age").unwrap_or(0) as f64;
    let full = || vec![Aabb::UNIT];
    Some(match n {
        "air" | "cave_air" | "void_air" | "water" | "lava" | "bubble_column" | "moving_piston" => Vec::new(),
        "structure_void" => vec![px(5.0, 5.0, 5.0, 11.0, 11.0, 11.0)],
        "dandelion" | "poppy" | "blue_orchid" | "allium" | "azure_bluet" | "red_tulip" | "orange_tulip" | "white_tulip" | "pink_tulip"
        | "oxeye_daisy" | "cornflower" | "wither_rose" | "lily_of_the_valley" => vec![px(5.0, 0.0, 5.0, 11.0, 10.0, 11.0)],
        "grass" | "fern" | "dead_bush" | "crimson_roots" | "warped_roots" => vec![px(2.0, 0.0, 2.0, 14.0, 13.0, 14.0)],
        "nether_sprouts" => vec![px(2.0, 0.0, 2.0, 14.0, 3.0, 14.0)],
        "seagrass" => vec![px(2.0, 0.0, 2.0, 14.0, 12.0, 14.0)],
        "tall_seagrass" => vec![px(2.0, 0.0, 2.0, 14.0, 16.0, 14.0)],
        "sugar_cane" => vec![px(2.0, 0.0, 2.0, 14.0, 16.0, 14.0)],
        "brown_mushroom" | "red_mushroom" => vec![px(5.0, 0.0, 5.0, 11.0, 6.0, 11.0)],
        "crimson_fungus" | "warped_fungus" => vec![px(4.0, 0.0, 4.0, 12.0, 9.0, 12.0)],
        "bamboo_sapling" => vec![px(4.0, 0.0, 4.0, 12.0, 12.0, 12.0)],
        n if n.ends_with("_sapling") => vec![px(2.0, 0.0, 2.0, 14.0, 12.0, 14.0)],
        "sunflower" | "lilac" | "rose_bush" | "peony" | "tall_grass" | "large_fern" | "cobweb" | "barrier" | "scaffolding"
        | "soul_sand" | "honey_block" | "kelp_plant" => full(),
        "kelp" => vec![px(0.0, 0.0, 0.0, 16.0, 9.0, 16.0)],
        "weeping_vines" => vec![px(4.0, 9.0, 4.0, 12.0, 16.0, 12.0)],
        "twisting_vines" => vec![px(4.0, 0.0, 4.0, 12.0, 15.0, 12.0)],
        "weeping_vines_plant" | "twisting_vines_plant" => vec![px(1.0, 0.0, 1.0, 15.0, 16.0, 15.0)],
        "wheat" => vec![px(0.0, 0.0, 0.0, 16.0, 2.0 * (age + 1.0), 16.0)],
        "carrots" | "potatoes" => vec![px(0.0, 0.0, 0.0, 16.0, age + 2.0, 16.0)],
        "beetroots" => vec![px(0.0, 0.0, 0.0, 16.0, 2.0 * (age + 1.0), 16.0)],
        "nether_wart" => vec![px(0.0, 0.0, 0.0, 16.0, 5.0 + 3.0 * age, 16.0)],
        "pumpkin_stem" | "melon_stem" => vec![px(7.0, 0.0, 7.0, 9.0, 2.0 * (age + 1.0), 9.0)],
        "attached_pumpkin_stem" | "attached_melon_stem" => vec![match g("facing") {
            "east" => px(6.0, 0.0, 6.0, 16.0, 10.0, 10.0),
            "north" => px(6.0, 0.0, 0.0, 10.0, 10.0, 10.0),
            "south" => px(6.0, 0.0, 6.0, 10.0, 10.0, 16.0),
            _ => px(0.0, 0.0, 6.0, 10.0, 10.0, 10.0),
        }],
        "sweet_berry_bush" => {
            if age == 0.0 {
                vec![px(3.0, 0.0, 3.0, 13.0, 8.0, 13.0)]
            } else if age < 3.0 {
                vec![px(1.0, 0.0, 1.0, 15.0, 16.0, 15.0)]
            } else {
                full()
            }
        }
        "torch" | "soul_torch" | "redstone_torch" => vec![px(6.0, 0.0, 6.0, 10.0, 10.0, 10.0)],
        "wall_torch" | "soul_wall_torch" | "redstone_wall_torch" => vec![wall_box(g("facing"), [5.5, 3.0, 11.0, 10.5, 13.0, 16.0])],
        "redstone_wire" => {
            let mut v = vec![px(3.0, 0.0, 3.0, 13.0, 1.0, 13.0)];
            for (k, side, up) in [
                ("north", px(3.0, 0.0, 0.0, 13.0, 1.0, 3.0), px(3.0, 0.0, 0.0, 13.0, 16.0, 1.0)),
                ("south", px(3.0, 0.0, 13.0, 13.0, 1.0, 16.0), px(3.0, 0.0, 15.0, 13.0, 16.0, 16.0)),
                ("west", px(0.0, 0.0, 3.0, 3.0, 1.0, 13.0), px(0.0, 0.0, 3.0, 1.0, 16.0, 13.0)),
                ("east", px(13.0, 0.0, 3.0, 16.0, 1.0, 13.0), px(15.0, 0.0, 3.0, 16.0, 16.0, 13.0)),
            ] {
                match g(k) {
                    "side" => v.push(side),
                    "up" => {
                        v.push(side);
                        v.push(up);
                    }
                    _ => {}
                }
            }
            v
        }
        n if n == "rail" || n.ends_with("_rail") => {
            vec![if g("shape").starts_with("ascending") { px(0.0, 0.0, 0.0, 16.0, 8.0, 16.0) } else { px(0.0, 0.0, 0.0, 16.0, 2.0, 16.0) }]
        }
        n if n.ends_with("_button") => {
            let h = if bo("powered") { 1.0 } else { 2.0 };
            let xaxis = matches!(g("facing"), "east" | "west");
            vec![match g("face") {
                "floor" => {
                    if xaxis {
                        px(6.0, 0.0, 5.0, 10.0, h, 11.0)
                    } else {
                        px(5.0, 0.0, 6.0, 11.0, h, 10.0)
                    }
                }
                "ceiling" => {
                    if xaxis {
                        px(6.0, 16.0 - h, 5.0, 10.0, 16.0, 11.0)
                    } else {
                        px(5.0, 16.0 - h, 6.0, 11.0, 16.0, 10.0)
                    }
                }
                _ => wall_box(g("facing"), [5.0, 6.0, 16.0 - h, 11.0, 10.0, 16.0]),
            }]
        }
        "lever" => {
            let xaxis = matches!(g("facing"), "east" | "west");
            vec![match g("face") {
                "floor" => {
                    if xaxis {
                        px(4.0, 0.0, 5.0, 12.0, 6.0, 11.0)
                    } else {
                        px(5.0, 0.0, 4.0, 11.0, 6.0, 12.0)
                    }
                }
                "ceiling" => {
                    if xaxis {
                        px(4.0, 10.0, 5.0, 12.0, 16.0, 11.0)
                    } else {
                        px(5.0, 10.0, 4.0, 11.0, 16.0, 12.0)
                    }
                }
                _ => wall_box(g("facing"), [5.0, 4.0, 10.0, 11.0, 12.0, 16.0]),
            }]
        }
        n if n.ends_with("_pressure_plate") => {
            let down = bo("powered") || reg.prop_int(state, "power").unwrap_or(0) > 0;
            vec![px(1.0, 0.0, 1.0, 15.0, if down { 0.5 } else { 1.0 }, 15.0)]
        }
        // `FireBlock.getShapeForState` : une plaque de 1 px par face qui brûle, sinon la base.
        "fire" | "soul_fire" => {
            let mut v = Vec::new();
            if bo("up") {
                v.push(px(0.0, 15.0, 0.0, 16.0, 16.0, 16.0));
            }
            if bo("north") {
                v.push(px(0.0, 0.0, 0.0, 16.0, 16.0, 1.0));
            }
            if bo("south") {
                v.push(px(0.0, 0.0, 15.0, 16.0, 16.0, 16.0));
            }
            if bo("west") {
                v.push(px(0.0, 0.0, 0.0, 1.0, 16.0, 16.0));
            }
            if bo("east") {
                v.push(px(15.0, 0.0, 0.0, 16.0, 16.0, 16.0));
            }
            if v.is_empty() {
                v.push(px(0.0, 0.0, 0.0, 16.0, 1.0, 16.0));
            }
            v
        }
        "vine" => {
            let mut v = Vec::new();
            if bo("up") {
                v.push(px(0.0, 15.0, 0.0, 16.0, 16.0, 16.0));
            }
            if bo("north") {
                v.push(px(0.0, 0.0, 0.0, 16.0, 16.0, 1.0));
            }
            if bo("south") {
                v.push(px(0.0, 0.0, 15.0, 16.0, 16.0, 16.0));
            }
            if bo("west") {
                v.push(px(0.0, 0.0, 0.0, 1.0, 16.0, 16.0));
            }
            if bo("east") {
                v.push(px(15.0, 0.0, 0.0, 16.0, 16.0, 16.0));
            }
            if v.is_empty() {
                v = full();
            }
            v
        }
        "nether_portal" => vec![if g("axis") == "z" { px(6.0, 0.0, 0.0, 10.0, 16.0, 16.0) } else { px(0.0, 0.0, 6.0, 16.0, 16.0, 10.0) }],
        "end_portal" => vec![px(0.0, 6.0, 0.0, 16.0, 12.0, 16.0)],
        n if n.ends_with("_wall_sign") => vec![wall_box(g("facing"), [0.0, 4.5, 14.0, 16.0, 12.5, 16.0])],
        n if n.ends_with("_sign") => vec![px(4.0, 0.0, 4.0, 12.0, 16.0, 12.0)],
        n if n.ends_with("_wall_banner") => vec![wall_box(g("facing"), [0.0, 0.0, 14.0, 16.0, 12.5, 16.0])],
        n if n.ends_with("_banner") => vec![px(4.0, 0.0, 4.0, 12.0, 16.0, 12.0)],
        n if n.ends_with("_fence") || n.ends_with("glass_pane") || n == "iron_bars" => {
            let (a, b) = if n.ends_with("_fence") { (6.0, 10.0) } else { (7.0, 9.0) };
            let mut v = vec![px(a, 0.0, a, b, 16.0, b)];
            if bo("north") {
                v.push(px(a, 0.0, 0.0, b, 16.0, b));
            }
            if bo("south") {
                v.push(px(a, 0.0, a, b, 16.0, 16.0));
            }
            if bo("west") {
                v.push(px(0.0, 0.0, a, b, 16.0, b));
            }
            if bo("east") {
                v.push(px(a, 0.0, a, 16.0, 16.0, b));
            }
            v
        }
        n if n.ends_with("_wall") && !g("up").is_empty() => {
            let mut v = Vec::new();
            if bo("up") {
                v.push(px(4.0, 0.0, 4.0, 12.0, 16.0, 12.0));
            }
            for k in ["north", "south", "west", "east"] {
                let h = match g(k) {
                    "low" => 14.0,
                    "tall" => 16.0,
                    _ => continue,
                };
                v.push(wall_box(k, [5.0, 0.0, 0.0, 11.0, h, 8.0]));
            }
            v
        }
        n if n.ends_with("_fence_gate") => {
            let h = if bo("in_wall") { 13.0 } else { 16.0 };
            vec![if matches!(g("facing"), "east" | "west") { px(6.0, 0.0, 0.0, 10.0, h, 16.0) } else { px(0.0, 0.0, 6.0, 16.0, h, 10.0) }]
        }
        "snow" => vec![px(0.0, 0.0, 0.0, 16.0, 2.0 * reg.prop_int(state, "layers").unwrap_or(1) as f64, 16.0)],
        n if (n.ends_with("_coral") || n.ends_with("_coral_fan") || n.ends_with("_coral_wall_fan")) => {
            if n.ends_with("_coral") {
                vec![px(2.0, 0.0, 2.0, 14.0, 15.0, 14.0)]
            } else if n.ends_with("_wall_fan") {
                vec![wall_box(g("facing"), [0.0, 4.0, 5.0, 16.0, 12.0, 16.0])]
            } else {
                vec![px(2.0, 0.0, 2.0, 14.0, 4.0, 14.0)]
            }
        }
        "cactus" => vec![px(1.0, 0.0, 1.0, 15.0, 16.0, 15.0)],
        "bamboo" => vec![if g("leaves") == "large" { px(3.0, 0.0, 3.0, 13.0, 16.0, 13.0) } else { px(5.0, 0.0, 5.0, 11.0, 16.0, 11.0) }],
        "tripwire" => vec![if bo("attached") { px(0.0, 1.0, 0.0, 16.0, 2.5, 16.0) } else { px(0.0, 0.0, 0.0, 16.0, 8.0, 16.0) }],
        "lily_pad" => vec![px(1.0, 0.0, 1.0, 15.0, 1.5, 15.0)],
        n if n.ends_with("_wall_skull") || n.ends_with("_wall_head") => vec![wall_box(g("facing"), [4.0, 4.0, 8.0, 12.0, 12.0, 16.0])],
        n if (n.ends_with("_skull") || n.ends_with("_head")) && n != "piston_head" => vec![px(4.0, 0.0, 4.0, 12.0, 8.0, 12.0)],
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn plant_and_fence_outlines() {
        let r = registry();
        let o = outline(r.default_state("poppy")).unwrap();
        assert!((o[0].max.y - 10.0 / 16.0).abs() < 1e-9);
        let f = r.state_with("oak_fence", &[("north", "true")]).unwrap();
        let o = outline(f).unwrap();
        assert_eq!(o.len(), 2);
        assert!((o[0].max.y - 1.0).abs() < 1e-9, "contour de clôture = 16 px (collision 24)");
        let t = r.state_with("wall_torch", &[("facing", "north")]).unwrap();
        let o = outline(t).unwrap();
        assert!((o[0].max.z - 1.0).abs() < 1e-9 && (o[0].min.z - 11.0 / 16.0).abs() < 1e-9);
        assert!(outline(r.default_state("stone")).is_none());
    }
}
