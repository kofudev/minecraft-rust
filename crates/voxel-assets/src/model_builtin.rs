//! Modèles intégrés : ré-expression en Rust des blockstates et des modèles vanilla 1.16.5
//! (gabarits `block/cube_all`, `block/stairs`, `block/fence_post`... et règles par famille
//! équivalentes à `BlockModelGenerators`). Aucun fichier Mojang : seules la géométrie (from/to,
//! UV en pixels), les rotations et les noms de textures vanilla sont reproduits.
//!
//! Les blocs rendus par une entité de bloc en vanilla (coffres, lits, panneaux, bannières, têtes,
//! cloche) reçoivent un modèle cuit statique approchant (texture d'entité vanilla).

use crate::model_def::{ElemRotation, ElementDef, FaceDef, ModelDef, Part, VariantDef};
use rustc_hash::FxHashMap;
use std::sync::Arc;
use voxel_core::{registry, Axis, BlockStateId, Direction};

const D: Direction = Direction::Down;
const U: Direction = Direction::Up;
const N: Direction = Direction::North;
const S: Direction = Direction::South;
const W: Direction = Direction::West;
const E: Direction = Direction::East;
const SIDES: [Direction; 4] = [N, S, W, E];
const ALL: [Direction; 6] = Direction::ALL;

pub const WOODS: [&str; 8] = ["oak", "spruce", "birch", "jungle", "acacia", "dark_oak", "crimson", "warped"];
pub const COLORS: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

/// Classement d'un bloc pour le rapport de couverture.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Coverage {
    /// Famille reproduite explicitement (gabarit/blockstate vanilla).
    Dedicated,
    /// Cube plein mono-état sans règle explicite : `cube_all` de `block/<nom>` (règle vanilla par défaut).
    CubeAll,
    /// Aucune règle : cube texturé générique (à améliorer).
    Generic,
}

// ---------------------------------------------------------------------------------------------
// Petit DSL d'éléments
// ---------------------------------------------------------------------------------------------

#[derive(Clone)]
struct Eb(ElementDef);

fn el(f: [f32; 3], t: [f32; 3]) -> Eb {
    Eb(ElementDef { from: f, to: t, rotation: None, shade: true, faces: Vec::new() })
}

fn on_boundary(e: &ElementDef, d: Direction) -> bool {
    match d {
        Direction::Down => e.from[1] <= 0.0,
        Direction::Up => e.to[1] >= 16.0,
        Direction::North => e.from[2] <= 0.0,
        Direction::South => e.to[2] >= 16.0,
        Direction::West => e.from[0] <= 0.0,
        Direction::East => e.to[0] >= 16.0,
    }
}

impl Eb {
    /// Ajoute des faces (UV par défaut, cullface si la face est sur la frontière du bloc).
    fn f(mut self, dirs: &[Direction], tex: &str) -> Self {
        for &d in dirs {
            let cull = on_boundary(&self.0, d).then_some(d);
            let fd = FaceDef { uv: None, texture: tex.to_string(), cullface: cull, rotation: 0, tintindex: -1 };
            match self.0.faces.iter_mut().find(|x| x.0 == d) {
                Some(x) => x.1 = fd,
                None => self.0.faces.push((d, fd)),
            }
        }
        self
    }
    fn all(self, tex: &str) -> Self {
        self.f(&ALL, tex)
    }
    fn each(mut self, dirs: &[Direction], g: impl Fn(&mut FaceDef)) -> Self {
        for (d, f) in self.0.faces.iter_mut() {
            if dirs.contains(d) {
                g(f);
            }
        }
        self
    }
    fn uv(self, d: Direction, uv: [f32; 4]) -> Self {
        self.each(&[d], |f| f.uv = Some(uv))
    }
    fn uvs(self, dirs: &[Direction], uv: [f32; 4]) -> Self {
        self.each(dirs, |f| f.uv = Some(uv))
    }
    fn r(self, d: Direction, rot: u16) -> Self {
        self.each(&[d], |f| f.rotation = rot)
    }
    fn cull(self, d: Direction, c: Option<Direction>) -> Self {
        self.each(&[d], |f| f.cullface = c)
    }
    fn nocull(self) -> Self {
        self.each(&ALL, |f| f.cullface = None)
    }
    fn tint(self) -> Self {
        self.each(&ALL, |f| f.tintindex = 0)
    }
    fn noshade(mut self) -> Self {
        self.0.shade = false;
        self
    }
    fn rot(mut self, axis: Axis, angle: f32, origin: [f32; 3], rescale: bool) -> Self {
        self.0.rotation = Some(ElemRotation { origin, axis, angle, rescale });
        self
    }
    fn e(mut self) -> ElementDef {
        self.0.faces.sort_by_key(|(d, _)| *d);
        self.0
    }
}

/// UV de boîte d'entité (`ModelBox`) en unités 0..16 du sprite (texture tw x th).
/// `flip` : modèle Y vers le haut (coffre, lit) → les faces latérales sont inversées verticalement.
#[allow(clippy::too_many_arguments)]
fn boxuv(mut b: Eb, tex: &str, tw: f32, th: f32, u: f32, v: f32, dx: f32, dy: f32, dz: f32, flip: bool) -> Eb {
    let sx = 16.0 / tw;
    let sy = 16.0 / th;
    let r = |x0: f32, y0: f32, x1: f32, y1: f32| [x0 * sx, y0 * sy, x1 * sx, y1 * sy];
    let side = |x0: f32, x1: f32| if flip { r(x0, v + dz + dy, x1, v + dz) } else { r(x0, v + dz, x1, v + dz + dy) };
    b = b.all(tex);
    b = b.uv(D, r(u + dz + dx, v, u + dz + 2.0 * dx, v + dz));
    b = b.uv(U, r(u + dz, v, u + dz + dx, v + dz));
    b = b.uv(W, side(u, u + dz));
    b = b.uv(N, side(u + dz, u + dz + dx));
    b = b.uv(E, side(u + dz + dx, u + 2.0 * dz + dx));
    b.uv(S, side(u + 2.0 * dz + dx, u + 2.0 * dz + 2.0 * dx))
}

fn v(model: &str) -> VariantDef {
    VariantDef::new(model)
}

fn one(v: VariantDef) -> Vec<Part> {
    vec![vec![v]]
}

fn bm(n: &str) -> String {
    format!("block/{n}")
}

/// Rotation y d'un modèle orienté nord par défaut.
fn fy(f: &str) -> i32 {
    match f {
        "east" => 90,
        "south" => 180,
        "west" => 270,
        _ => 0,
    }
}

/// Accès aux propriétés d'un état.
struct P<'a>(&'a [(&'a str, &'a str)]);
impl P<'_> {
    fn g(&self, k: &str) -> &str {
        self.0.iter().find(|(a, _)| *a == k).map(|(_, b)| *b).unwrap_or("")
    }
    fn b(&self, k: &str) -> bool {
        self.g(k) == "true"
    }
    fn i(&self, k: &str) -> i32 {
        self.g(k).parse().unwrap_or(0)
    }
}

/// Générateur des modèles intégrés.
pub struct Gen {
    pub models: FxHashMap<String, Arc<ModelDef>>,
    pub coverage: FxHashMap<String, Coverage>,
}

impl Default for Gen {
    fn default() -> Self {
        Self::new()
    }
}

impl Gen {
    pub fn new() -> Gen {
        let mut g = Gen { models: FxHashMap::default(), coverage: FxHashMap::default() };
        g.templates();
        g
    }

    fn put(&mut self, name: &str, m: ModelDef) {
        self.models.insert(name.to_string(), Arc::new(m));
    }

    /// Gabarit à éléments.
    fn tpl(&mut self, name: &str, ao: Option<bool>, tex: &[(&str, &str)], els: Vec<ElementDef>) -> String {
        let textures = tex.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
        self.put(name, ModelDef { parent: Some("block/block".into()), ao, textures, elements: Some(Arc::new(els)) });
        name.to_string()
    }

    /// Modèle enfant (parent + textures).
    fn child(&mut self, name: &str, parent: &str, tex: &[(&str, &str)]) -> String {
        if !self.models.contains_key(name) {
            let textures = tex.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect();
            self.put(name, ModelDef { parent: Some(parent.to_string()), ao: None, textures, elements: None });
        }
        name.to_string()
    }

    /// Modèle complet spécifique à un bloc (éléments + textures directes).
    fn custom(&mut self, name: &str, ao: Option<bool>, tex: &[(&str, &str)], els: impl FnOnce() -> Vec<ElementDef>) -> String {
        if !self.models.contains_key(name) {
            self.tpl(name, ao, tex, els());
        }
        name.to_string()
    }

    fn cube_all(&mut self, name: &str, tex: &str) -> String {
        self.child(&bm(name), "block/cube_all", &[("all", tex)])
    }
    fn column(&mut self, name: &str, side: &str, end: &str) -> String {
        self.child(&bm(name), "block/cube_column", &[("side", side), ("end", end)])
    }
    fn bottom_top(&mut self, name: &str, bottom: &str, top: &str, side: &str) -> String {
        self.child(&bm(name), "block/cube_bottom_top", &[("bottom", bottom), ("top", top), ("side", side)])
    }
    fn cross(&mut self, name: &str, tex: &str, tinted: bool) -> String {
        self.child(&bm(name), if tinted { "block/tinted_cross" } else { "block/cross" }, &[("cross", tex)])
    }

    // -----------------------------------------------------------------------------------------
    // Gabarits vanilla
    // -----------------------------------------------------------------------------------------
    fn templates(&mut self) {
        self.put("block/block", ModelDef::default());
        let full = [0.0, 0.0, 0.0];
        let one6 = [16.0, 16.0, 16.0];
        let mut cube = el(full, one6);
        for d in ALL {
            cube = cube.f(&[d], &format!("#{}", d.name()));
        }
        self.tpl("block/cube", None, &[], vec![cube.e()]);
        let child = |g: &mut Gen, n: &str, p: &str, t: &[(&str, &str)]| {
            g.child(n, p, t);
        };
        child(
            self,
            "block/cube_all",
            "block/cube",
            &[
                ("particle", "#all"),
                ("down", "#all"),
                ("up", "#all"),
                ("north", "#all"),
                ("south", "#all"),
                ("west", "#all"),
                ("east", "#all"),
            ],
        );
        child(
            self,
            "block/cube_column",
            "block/cube",
            &[
                ("particle", "#side"),
                ("down", "#end"),
                ("up", "#end"),
                ("north", "#side"),
                ("south", "#side"),
                ("west", "#side"),
                ("east", "#side"),
            ],
        );
        child(
            self,
            "block/cube_bottom_top",
            "block/cube",
            &[
                ("particle", "#side"),
                ("down", "#bottom"),
                ("up", "#top"),
                ("north", "#side"),
                ("south", "#side"),
                ("west", "#side"),
                ("east", "#side"),
            ],
        );
        child(
            self,
            "block/cube_top",
            "block/cube",
            &[
                ("particle", "#side"),
                ("down", "#side"),
                ("up", "#top"),
                ("north", "#side"),
                ("south", "#side"),
                ("west", "#side"),
                ("east", "#side"),
            ],
        );
        child(
            self,
            "block/orientable_with_bottom",
            "block/cube",
            &[
                ("particle", "#front"),
                ("down", "#bottom"),
                ("up", "#top"),
                ("north", "#front"),
                ("east", "#side"),
                ("south", "#side"),
                ("west", "#side"),
            ],
        );
        child(self, "block/orientable", "block/orientable_with_bottom", &[("bottom", "#top")]);
        child(
            self,
            "block/orientable_vertical",
            "block/cube",
            &[
                ("particle", "#front"),
                ("down", "#side"),
                ("up", "#front"),
                ("north", "#side"),
                ("east", "#side"),
                ("south", "#side"),
                ("west", "#side"),
            ],
        );
        // Cube « directionnel » : avant (nord), arrière (sud), côtés (rotations UV vers l'avant).
        self.tpl(
            "block/template_directional",
            None,
            &[("particle", "#side")],
            vec![el(full, one6).f(&[N], "#front").f(&[S], "#back").f(&[D, U, W, E], "#side").r(D, 180).r(W, 90).r(E, 270).e()],
        );
        self.tpl(
            "block/cube_mirrored_all",
            None,
            &[("particle", "#all")],
            vec![el(full, one6).all("#all").uvs(&ALL, [16.0, 0.0, 0.0, 16.0]).e()],
        );
        self.tpl("block/leaves", None, &[("particle", "#all")], vec![el(full, one6).all("#all").tint().e()]);
        // Plantes en X.
        let cross = |t: bool| {
            let mut a = el([0.8, 0.0, 8.0], [15.2, 16.0, 8.0]).noshade().rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true).f(&[N, S], "#cross");
            let mut b = el([8.0, 0.0, 0.8], [8.0, 16.0, 15.2]).noshade().rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true).f(&[W, E], "#cross");
            a = a.uvs(&[N, S], [0.0, 0.0, 16.0, 16.0]);
            b = b.uvs(&[W, E], [0.0, 0.0, 16.0, 16.0]);
            if t {
                a = a.tint();
                b = b.tint();
            }
            vec![a.e(), b.e()]
        };
        self.tpl("block/cross", Some(false), &[("particle", "#cross")], cross(false));
        self.tpl("block/tinted_cross", Some(false), &[("particle", "#cross")], cross(true));
        // Cultures : 4 plans décalés de -1 (posés sur la terre labourée).
        let fl = [0.0, 0.0, 16.0, 16.0];
        let fr = [16.0, 0.0, 0.0, 16.0];
        self.tpl(
            "block/crop",
            Some(false),
            &[("particle", "#crop")],
            vec![
                el([4.0, -1.0, 0.0], [4.0, 15.0, 16.0]).noshade().f(&[W, E], "#crop").uv(W, fl).uv(E, fr).e(),
                el([12.0, -1.0, 0.0], [12.0, 15.0, 16.0]).noshade().f(&[W, E], "#crop").uv(W, fl).uv(E, fr).e(),
                el([0.0, -1.0, 4.0], [16.0, 15.0, 4.0]).noshade().f(&[N, S], "#crop").uv(N, fl).uv(S, fr).e(),
                el([0.0, -1.0, 12.0], [16.0, 15.0, 12.0]).noshade().f(&[N, S], "#crop").uv(N, fl).uv(S, fr).e(),
            ],
        );
        self.tpl(
            "block/template_seagrass",
            Some(false),
            &[("particle", "#texture")],
            vec![
                el([0.0, 0.0, 4.0], [16.0, 16.0, 4.0]).noshade().f(&[N, S], "#texture").uv(N, fl).uv(S, fr).e(),
                el([0.0, 0.0, 12.0], [16.0, 16.0, 12.0]).noshade().f(&[N, S], "#texture").uv(N, fl).uv(S, fr).e(),
                el([4.0, 0.0, 0.0], [4.0, 16.0, 16.0]).noshade().f(&[W, E], "#texture").uv(W, fl).uv(E, fr).e(),
                el([12.0, 0.0, 0.0], [12.0, 16.0, 16.0]).noshade().f(&[W, E], "#texture").uv(W, fl).uv(E, fr).e(),
            ],
        );
        // Tiges (pastèque/citrouille) : croissance 0..7.
        for age in 0..8 {
            let h = (2 * age + 1) as f32;
            let vb = h + 1.0;
            let r45 = |b: Eb| b.noshade().rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true).tint();
            self.tpl(
                &format!("block/stem_growth{age}"),
                Some(false),
                &[("particle", "#stem")],
                vec![
                    r45(el([0.0, -1.0, 8.0], [16.0, h, 8.0]).f(&[N, S], "#stem").uv(N, [0.0, 0.0, 16.0, vb]).uv(S, [16.0, 0.0, 0.0, vb]))
                        .e(),
                    r45(el([8.0, -1.0, 0.0], [8.0, h, 16.0]).f(&[W, E], "#stem").uv(W, [0.0, 0.0, 16.0, vb]).uv(E, [16.0, 0.0, 0.0, vb]))
                        .e(),
                ],
            );
        }
        self.tpl(
            "block/stem_fruit",
            Some(false),
            &[("particle", "#stem")],
            vec![
                el([0.0, -1.0, 8.0], [9.0, 15.0, 8.0])
                    .noshade()
                    .f(&[N, S], "#upperstem")
                    .uv(N, [9.0, 0.0, 0.0, 16.0])
                    .uv(S, [0.0, 0.0, 9.0, 16.0])
                    .tint()
                    .e(),
                el([8.0, -1.0, 0.0], [8.0, 15.0, 16.0]).noshade().f(&[W, E], "#stem").uv(W, fl).uv(E, fr).tint().e(),
            ],
        );
        // Dalles.
        self.tpl(
            "block/slab",
            None,
            &[("particle", "#side")],
            vec![el(full, [16.0, 8.0, 16.0]).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").e()],
        );
        self.tpl(
            "block/slab_top",
            None,
            &[("particle", "#side")],
            vec![el([0.0, 8.0, 0.0], one6).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").e()],
        );
        // Escaliers (droit, intérieur, extérieur) — orientés est.
        let base = || el(full, [16.0, 8.0, 16.0]).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").e();
        self.tpl(
            "block/stairs",
            None,
            &[("particle", "#side")],
            vec![base(), el([8.0, 8.0, 0.0], one6).f(&[U], "#top").f(&SIDES, "#side").e()],
        );
        self.tpl(
            "block/inner_stairs",
            None,
            &[("particle", "#side")],
            vec![
                base(),
                el([8.0, 8.0, 0.0], one6).f(&[U], "#top").f(&SIDES, "#side").e(),
                el([0.0, 8.0, 8.0], [8.0, 16.0, 16.0]).f(&[U], "#top").f(&[N, S, W], "#side").e(),
            ],
        );
        self.tpl(
            "block/outer_stairs",
            None,
            &[("particle", "#side")],
            vec![base(), el([8.0, 8.0, 8.0], one6).f(&[U], "#top").f(&SIDES, "#side").e()],
        );
        // Clôtures.
        self.tpl("block/fence_post", None, &[("particle", "#texture")], vec![el([6.0, 0.0, 6.0], [10.0, 16.0, 10.0]).all("#texture").e()]);
        self.tpl(
            "block/fence_side",
            None,
            &[("particle", "#texture")],
            vec![
                el([7.0, 12.0, 0.0], [9.0, 15.0, 9.0]).f(&[D, U, N, W, E], "#texture").e(),
                el([7.0, 6.0, 0.0], [9.0, 9.0, 9.0]).f(&[D, U, N, W, E], "#texture").e(),
            ],
        );
        self.tpl(
            "block/fence_inventory",
            None,
            &[("particle", "#texture")],
            vec![
                el([6.0, 0.0, 0.0], [10.0, 16.0, 4.0]).all("#texture").nocull().e(),
                el([6.0, 0.0, 12.0], [10.0, 16.0, 16.0]).all("#texture").nocull().e(),
                el([7.0, 13.0, -2.0], [9.0, 15.0, 18.0]).all("#texture").nocull().e(),
                el([7.0, 5.0, -2.0], [9.0, 7.0, 18.0]).all("#texture").nocull().e(),
            ],
        );
        // Murs (1.16 : bas/haut).
        self.tpl(
            "block/template_wall_post",
            None,
            &[("particle", "#wall")],
            vec![el([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]).all("#wall").e()],
        );
        self.tpl(
            "block/template_wall_side",
            None,
            &[("particle", "#wall")],
            vec![el([5.0, 0.0, 0.0], [11.0, 14.0, 8.0]).f(&[D, U, N, W, E], "#wall").e()],
        );
        self.tpl(
            "block/template_wall_side_tall",
            None,
            &[("particle", "#wall")],
            vec![el([5.0, 0.0, 0.0], [11.0, 16.0, 8.0]).f(&[D, U, N, W, E], "#wall").e()],
        );
        self.tpl(
            "block/wall_inventory",
            None,
            &[("particle", "#wall")],
            vec![
                el([4.0, 0.0, 4.0], [12.0, 16.0, 12.0]).all("#wall").nocull().e(),
                el([5.0, 0.0, 0.0], [11.0, 13.0, 16.0]).all("#wall").nocull().e(),
            ],
        );
        // Vitres (1.16).
        self.tpl(
            "block/template_glass_pane_post",
            Some(false),
            &[("particle", "#pane")],
            vec![el([7.0, 0.0, 7.0], [9.0, 16.0, 9.0]).f(&[D, U], "#edge").nocull().e()],
        );
        self.tpl(
            "block/template_glass_pane_side",
            Some(false),
            &[("particle", "#pane")],
            vec![el([7.0, 0.0, 0.0], [9.0, 16.0, 7.0])
                .f(&[D, U, N], "#edge")
                .f(&[W, E], "#pane")
                .cull(D, None)
                .cull(U, None)
                .uv(W, [16.0, 0.0, 9.0, 16.0])
                .uv(E, [0.0, 0.0, 7.0, 16.0])
                .e()],
        );
        self.tpl(
            "block/template_glass_pane_side_alt",
            Some(false),
            &[("particle", "#pane")],
            vec![el([7.0, 0.0, 9.0], [9.0, 16.0, 16.0])
                .f(&[D, U, S], "#edge")
                .f(&[W, E], "#pane")
                .cull(D, None)
                .cull(U, None)
                .uv(W, [7.0, 0.0, 0.0, 16.0])
                .uv(E, [16.0, 0.0, 9.0, 16.0])
                .e()],
        );
        self.tpl(
            "block/template_glass_pane_noside",
            Some(false),
            &[("particle", "#pane")],
            vec![el([7.0, 0.0, 7.0], [9.0, 16.0, 9.0]).f(&[N], "#pane").uv(N, [7.0, 0.0, 9.0, 16.0]).e()],
        );
        self.tpl(
            "block/template_glass_pane_noside_alt",
            Some(false),
            &[("particle", "#pane")],
            vec![el([7.0, 0.0, 7.0], [9.0, 16.0, 9.0]).f(&[E], "#pane").uv(E, [7.0, 0.0, 9.0, 16.0]).e()],
        );
        // Portes (orientées est, charnière côté ouest).
        let door = |top: bool, rh: bool| {
            let t = if top { "#top" } else { "#bottom" };
            let cap = if top { U } else { D };
            let (wu, eu) =
                if rh { ([16.0, 0.0, 0.0, 16.0], [0.0, 0.0, 16.0, 16.0]) } else { ([0.0, 0.0, 16.0, 16.0], [16.0, 0.0, 0.0, 16.0]) };
            vec![el(full, [3.0, 16.0, 16.0])
                .f(&[cap, N, S, W, E], t)
                .uv(cap, [13.0, 0.0, 16.0, 16.0])
                .uv(N, [3.0, 0.0, 0.0, 16.0])
                .uv(S, [0.0, 0.0, 3.0, 16.0])
                .uv(W, wu)
                .uv(E, eu)
                .e()]
        };
        self.tpl("block/door_bottom", None, &[("particle", "#bottom")], door(false, false));
        self.tpl("block/door_bottom_rh", None, &[("particle", "#bottom")], door(false, true));
        self.tpl("block/door_top", None, &[("particle", "#top")], door(true, false));
        self.tpl("block/door_top_rh", None, &[("particle", "#top")], door(true, true));
        // Trappes.
        let side_uv = [0.0, 16.0, 16.0, 13.0];
        self.tpl(
            "block/template_trapdoor_bottom",
            None,
            &[("particle", "#texture")],
            vec![el(full, [16.0, 3.0, 16.0]).all("#texture").uvs(&[D, U], fl).uvs(&SIDES, side_uv).e()],
        );
        self.tpl(
            "block/template_trapdoor_top",
            None,
            &[("particle", "#texture")],
            vec![el([0.0, 13.0, 0.0], one6).all("#texture").uvs(&[D, U], fl).uvs(&SIDES, side_uv).e()],
        );
        self.tpl(
            "block/template_trapdoor_open",
            None,
            &[("particle", "#texture")],
            vec![el([0.0, 0.0, 13.0], one6)
                .all("#texture")
                .uv(D, [0.0, 13.0, 16.0, 16.0])
                .uv(U, [0.0, 16.0, 16.0, 13.0])
                .uvs(&[N, S], fl)
                .uv(W, [16.0, 0.0, 13.0, 16.0])
                .uv(E, [13.0, 0.0, 16.0, 16.0])
                .e()],
        );
        for k in ["bottom", "top", "open"] {
            self.child(&format!("block/template_orientable_trapdoor_{k}"), &format!("block/template_trapdoor_{k}"), &[]);
        }
        // Boutons.
        let button = |h: f32| {
            vec![el([5.0, 0.0, 6.0], [11.0, h, 10.0])
                .all("#texture")
                .uv(D, [5.0, 6.0, 11.0, 10.0])
                .uv(U, [5.0, 10.0, 11.0, 6.0])
                .uvs(&[N, S], [5.0, 16.0 - h, 11.0, 16.0])
                .uvs(&[W, E], [6.0, 16.0 - h, 10.0, 16.0])
                .e()]
        };
        self.tpl("block/button", None, &[("particle", "#texture")], button(2.0));
        self.tpl("block/button_pressed", None, &[("particle", "#texture")], button(1.0));
        self.tpl(
            "block/button_inventory",
            None,
            &[("particle", "#texture")],
            vec![el([5.0, 6.0, 6.0], [11.0, 10.0, 10.0]).all("#texture").e()],
        );
        // Plaques de pression.
        self.tpl(
            "block/pressure_plate_up",
            None,
            &[("particle", "#texture")],
            vec![el([1.0, 0.0, 1.0], [15.0, 1.0, 15.0]).all("#texture").e()],
        );
        self.tpl(
            "block/pressure_plate_down",
            None,
            &[("particle", "#texture")],
            vec![el([1.0, 0.0, 1.0], [15.0, 0.5, 15.0]).all("#texture").e()],
        );
        // Torches.
        self.tpl(
            "block/template_torch",
            Some(false),
            &[("particle", "#torch")],
            vec![
                el([7.0, 0.0, 7.0], [9.0, 10.0, 9.0])
                    .noshade()
                    .f(&[D, U], "#torch")
                    .nocull()
                    .uv(D, [7.0, 13.0, 9.0, 15.0])
                    .uv(U, [7.0, 6.0, 9.0, 8.0])
                    .e(),
                el([7.0, 0.0, 0.0], [9.0, 16.0, 16.0]).noshade().f(&[W, E], "#torch").uvs(&[W, E], fl).e(),
                el([0.0, 0.0, 7.0], [16.0, 16.0, 9.0]).noshade().f(&[N, S], "#torch").uvs(&[N, S], fl).e(),
            ],
        );
        let wr = |b: Eb| b.noshade().rot(Axis::Z, -22.5, [0.0, 3.5, 8.0], false);
        self.tpl(
            "block/template_torch_wall",
            Some(false),
            &[("particle", "#torch")],
            vec![
                wr(el([-1.0, 3.5, 7.0], [1.0, 13.5, 9.0]).f(&[D, U], "#torch").uv(D, [7.0, 13.0, 9.0, 15.0]).uv(U, [7.0, 6.0, 9.0, 8.0]))
                    .e(),
                wr(el([-1.0, 3.5, 0.0], [1.0, 19.5, 16.0]).f(&[W, E], "#torch").uvs(&[W, E], fl)).nocull().e(),
                wr(el([-8.0, 3.5, 7.0], [8.0, 19.5, 9.0]).f(&[N, S], "#torch").uvs(&[N, S], fl)).nocull().e(),
            ],
        );
        // Rails.
        self.tpl(
            "block/rail_flat",
            Some(false),
            &[("particle", "#rail")],
            vec![el([0.0, 1.0, 0.0], [16.0, 1.0, 16.0]).f(&[D, U], "#rail").uv(D, [0.0, 16.0, 16.0, 0.0]).uv(U, fl).e()],
        );
        self.child("block/rail_curved", "block/rail_flat", &[]);
        for (n, a) in [("ne", 45.0), ("sw", -45.0)] {
            self.tpl(
                &format!("block/template_rail_raised_{n}"),
                Some(false),
                &[("particle", "#rail")],
                vec![el([0.0, 9.0, 0.0], [16.0, 9.0, 16.0])
                    .rot(Axis::X, a, [8.0, 9.0, 8.0], true)
                    .f(&[D, U], "#rail")
                    .uv(D, [0.0, 16.0, 16.0, 0.0])
                    .uv(U, fl)
                    .e()],
            );
        }
        // Tapis, couches de neige.
        self.tpl("block/carpet", None, &[("particle", "#wool")], vec![el(full, [16.0, 1.0, 16.0]).all("#wool").e()]);
        for h in (2..=14).step_by(2) {
            self.tpl(
                &format!("block/snow_height{h}"),
                None,
                &[("particle", "block/snow"), ("texture", "block/snow")],
                vec![el(full, [16.0, h as f32, 16.0]).all("#texture").e()],
            );
        }
        // Portillons.
        let gate = |dy: f32, open: bool| {
            let y = |a: f32| a - dy;
            let mut v = vec![
                el([0.0, y(5.0), 7.0], [2.0, y(16.0), 9.0]).all("#texture").nocull().cull(W, Some(W)).e(),
                el([14.0, y(5.0), 7.0], [16.0, y(16.0), 9.0]).all("#texture").nocull().cull(E, Some(E)).e(),
            ];
            if open {
                for (a, b) in [
                    ([0.0, 6.0, 13.0], [2.0, 15.0, 15.0]),
                    ([14.0, 6.0, 13.0], [16.0, 15.0, 15.0]),
                    ([0.0, 6.0, 9.0], [2.0, 9.0, 13.0]),
                    ([0.0, 12.0, 9.0], [2.0, 15.0, 13.0]),
                    ([14.0, 6.0, 9.0], [16.0, 9.0, 13.0]),
                    ([14.0, 12.0, 9.0], [16.0, 15.0, 13.0]),
                ] {
                    v.push(el([a[0], y(a[1]), a[2]], [b[0], y(b[1]), b[2]]).all("#texture").nocull().e());
                }
            } else {
                for (a, b) in [
                    ([6.0, 6.0, 7.0], [8.0, 15.0, 9.0]),
                    ([8.0, 6.0, 7.0], [10.0, 15.0, 9.0]),
                    ([2.0, 6.0, 7.0], [6.0, 9.0, 9.0]),
                    ([2.0, 12.0, 7.0], [6.0, 15.0, 9.0]),
                    ([10.0, 6.0, 7.0], [14.0, 9.0, 9.0]),
                    ([10.0, 12.0, 7.0], [14.0, 15.0, 9.0]),
                ] {
                    v.push(el([a[0], y(a[1]), a[2]], [b[0], y(b[1]), b[2]]).all("#texture").nocull().e());
                }
            }
            v
        };
        self.tpl("block/template_fence_gate", None, &[("particle", "#texture")], gate(0.0, false));
        self.tpl("block/template_fence_gate_open", None, &[("particle", "#texture")], gate(0.0, true));
        self.tpl("block/template_fence_gate_wall", None, &[("particle", "#texture")], gate(3.0, false));
        self.tpl("block/template_fence_gate_wall_open", None, &[("particle", "#texture")], gate(3.0, true));
        // Face unique (blocs de champignon).
        self.tpl(
            "block/template_single_face",
            None,
            &[("particle", "#texture")],
            vec![el(full, [16.0, 16.0, 0.0]).f(&[N], "#texture").e()],
        );
        // Échelle.
        self.tpl(
            "block/ladder",
            Some(false),
            &[("particle", "block/ladder"), ("texture", "block/ladder")],
            vec![el([0.0, 0.0, 15.2], [16.0, 16.0, 15.2]).noshade().f(&[N, S], "#texture").uv(N, fl).uv(S, fr).e()],
        );
        // Herbe (overlay teinté en 2e élément).
        self.tpl(
            "block/grass_block",
            None,
            &[
                ("particle", "block/dirt"),
                ("bottom", "block/dirt"),
                ("top", "block/grass_block_top"),
                ("side", "block/grass_block_side"),
                ("overlay", "block/grass_block_side_overlay"),
            ],
            vec![
                el(full, one6).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").each(&[U], |f| f.tintindex = 0).e(),
                el(full, one6).f(&SIDES, "#overlay").tint().e(),
            ],
        );
        // Torche-like « end rod », chaîne, lanternes.
        self.tpl(
            "block/chain",
            Some(false),
            &[("particle", "block/chain"), ("all", "block/chain")],
            vec![
                el([6.5, 0.0, 8.0], [9.5, 16.0, 8.0])
                    .noshade()
                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], false)
                    .f(&[N, S], "#all")
                    .uvs(&[N, S], [0.0, 0.0, 3.0, 16.0])
                    .nocull()
                    .e(),
                el([8.0, 0.0, 6.5], [8.0, 16.0, 9.5])
                    .noshade()
                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], false)
                    .f(&[W, E], "#all")
                    .uvs(&[W, E], [3.0, 0.0, 6.0, 16.0])
                    .nocull()
                    .e(),
            ],
        );
        let lantern = |dy: f32| {
            let y = |a: f32| a + dy;
            let mut v = vec![
                el([5.0, y(0.0), 5.0], [11.0, y(7.0), 11.0])
                    .all("#lantern")
                    .uvs(&[D, U], [0.0, 9.0, 6.0, 15.0])
                    .uvs(&SIDES, [0.0, 2.0, 6.0, 9.0])
                    .e(),
                el([6.0, y(7.0), 6.0], [10.0, y(9.0), 10.0])
                    .f(&[U], "#lantern")
                    .f(&SIDES, "#lantern")
                    .uv(U, [1.0, 10.0, 5.0, 14.0])
                    .uvs(&SIDES, [1.0, 0.0, 5.0, 2.0])
                    .e(),
            ];
            let (h0, h1) = if dy > 0.0 { (y(9.0), 16.0) } else { (9.0, 11.0) };
            let vv = if dy > 0.0 { [11.0, 10.0, 14.0, 16.0] } else { [11.0, 1.0, 14.0, 3.0] };
            v.push(
                el([6.5, h0, 8.0], [9.5, h1, 8.0])
                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], false)
                    .f(&[N, S], "#lantern")
                    .uvs(&[N, S], vv)
                    .nocull()
                    .e(),
            );
            v.push(
                el([8.0, h0, 6.5], [8.0, h1, 9.5])
                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], false)
                    .f(&[W, E], "#lantern")
                    .uvs(&[W, E], vv)
                    .nocull()
                    .e(),
            );
            v
        };
        self.tpl("block/template_lantern", None, &[("particle", "#lantern")], lantern(0.0));
        self.tpl("block/template_hanging_lantern", None, &[("particle", "#lantern")], lantern(1.0));
        // Portail du Nether.
        self.tpl(
            "block/nether_portal_ns",
            None,
            &[("particle", "block/nether_portal"), ("portal", "block/nether_portal")],
            vec![el([0.0, 0.0, 6.0], [16.0, 16.0, 10.0]).f(&[N, S], "#portal").e()],
        );
        self.tpl(
            "block/nether_portal_ew",
            None,
            &[("particle", "block/nether_portal"), ("portal", "block/nether_portal")],
            vec![el([6.0, 0.0, 0.0], [10.0, 16.0, 16.0]).f(&[W, E], "#portal").e()],
        );
        // Feu (1.16 multipart).
        let fire_floor = |a: f32| {
            let p = |b: Eb| b.noshade().f(&[N, S], "#fire").uvs(&[N, S], fl);
            let q = |b: Eb| b.noshade().f(&[W, E], "#fire").uvs(&[W, E], fl);
            vec![
                p(el([0.0, 0.0, 8.8], [16.0, 22.4, 8.8]).rot(Axis::X, -a, [8.0, 8.0, 8.0], true)).e(),
                p(el([0.0, 0.0, 7.2], [16.0, 22.4, 7.2]).rot(Axis::X, a, [8.0, 8.0, 8.0], true)).e(),
                q(el([8.8, 0.0, 0.0], [8.8, 22.4, 16.0]).rot(Axis::Z, a, [8.0, 8.0, 8.0], true)).e(),
                q(el([7.2, 0.0, 0.0], [7.2, 22.4, 16.0]).rot(Axis::Z, -a, [8.0, 8.0, 8.0], true)).e(),
            ]
        };
        self.tpl("block/template_fire_floor", Some(false), &[("particle", "#fire")], fire_floor(22.5));
        self.tpl(
            "block/template_fire_side",
            Some(false),
            &[("particle", "#fire")],
            vec![el([0.0, 0.0, 0.01], [16.0, 22.4, 0.01]).noshade().f(&[N, S], "#fire").uvs(&[N, S], fl).e()],
        );
        self.tpl(
            "block/template_fire_side_alt",
            Some(false),
            &[("particle", "#fire")],
            vec![el([0.0, 0.0, 0.01], [16.0, 22.4, 0.01]).noshade().f(&[N, S], "#fire").uvs(&[N, S], fr).e()],
        );
        self.tpl(
            "block/template_fire_up",
            Some(false),
            &[("particle", "#fire")],
            vec![el([0.0, 16.0, 0.0], [16.0, 16.0, 16.0])
                .noshade()
                .rot(Axis::X, 22.5, [16.0, 16.0, 8.0], true)
                .f(&[D], "#fire")
                .r(D, 270)
                .e()],
        );
        self.tpl(
            "block/template_fire_up_alt",
            Some(false),
            &[("particle", "#fire")],
            vec![el([0.0, 16.0, 0.0], [16.0, 16.0, 16.0])
                .noshade()
                .rot(Axis::X, -22.5, [16.0, 16.0, 8.0], true)
                .f(&[D], "#fire")
                .r(D, 90)
                .e()],
        );
        // Redstone (poussière 1.16).
        let dust = |f: [f32; 3], t: [f32; 3], up: bool, uv: [f32; 4]| {
            let (a, b) = if up { (S, N) } else { (U, D) };
            let flip = if up { [uv[2], uv[1], uv[0], uv[3]] } else { [uv[0], uv[3], uv[2], uv[1]] };
            vec![
                el(f, t).noshade().f(&[a, b], "#line").uv(a, uv).uv(b, flip).tint().nocull().e(),
                el(f, t).noshade().f(&[a, b], "#overlay").uv(a, uv).uv(b, flip).nocull().e(),
            ]
        };
        self.tpl(
            "block/redstone_dust_dot",
            Some(false),
            &[("particle", "block/redstone_dust_dot"), ("line", "block/redstone_dust_dot"), ("overlay", "block/redstone_dust_overlay")],
            dust([0.0, 0.25, 0.0], [16.0, 0.25, 16.0], false, fl),
        );
        self.tpl(
            "block/redstone_dust_side",
            Some(false),
            &[("particle", "block/redstone_dust_dot"), ("overlay", "block/redstone_dust_overlay")],
            dust([0.0, 0.25, 0.0], [16.0, 0.25, 8.0], false, [0.0, 0.0, 16.0, 8.0]),
        );
        self.tpl(
            "block/redstone_dust_side_alt",
            Some(false),
            &[("particle", "block/redstone_dust_dot"), ("overlay", "block/redstone_dust_overlay")],
            dust([0.0, 0.25, 8.0], [16.0, 0.25, 16.0], false, [0.0, 8.0, 16.0, 16.0]),
        );
        self.tpl(
            "block/redstone_dust_up",
            Some(false),
            &[("particle", "block/redstone_dust_dot"), ("line", "block/redstone_dust_line0"), ("overlay", "block/redstone_dust_overlay")],
            dust([0.0, 0.0, 0.25], [16.0, 16.0, 0.25], true, fl),
        );
        for (n, p, l) in [
            ("redstone_dust_side0", "block/redstone_dust_side", "block/redstone_dust_line0"),
            ("redstone_dust_side1", "block/redstone_dust_side", "block/redstone_dust_line1"),
            ("redstone_dust_side_alt0", "block/redstone_dust_side_alt", "block/redstone_dust_line0"),
            ("redstone_dust_side_alt1", "block/redstone_dust_side_alt", "block/redstone_dust_line1"),
        ] {
            self.child(&bm(n), p, &[("line", l)]);
        }
        // Pot de fleurs.
        let pot = || {
            vec![
                el([5.0, 0.0, 5.0], [6.0, 6.0, 11.0]).f(&[D, U, N, S, W, E], "#flowerpot").e(),
                el([10.0, 0.0, 5.0], [11.0, 6.0, 11.0]).f(&ALL, "#flowerpot").e(),
                el([6.0, 0.0, 5.0], [10.0, 6.0, 6.0]).f(&ALL, "#flowerpot").e(),
                el([6.0, 0.0, 10.0], [10.0, 6.0, 11.0]).f(&ALL, "#flowerpot").e(),
                el([6.0, 0.0, 6.0], [10.0, 4.0, 10.0]).f(&[D], "#flowerpot").f(&[U], "#dirt").e(),
            ]
        };
        self.tpl(
            "block/flower_pot",
            Some(false),
            &[("particle", "block/flower_pot"), ("flowerpot", "block/flower_pot"), ("dirt", "block/dirt")],
            pot(),
        );
        for (n, tinted) in [("flower_pot_cross", false), ("tinted_flower_pot_cross", true)] {
            let mut v = pot();
            let mut a = el([2.6, 4.0, 8.0], [13.4, 16.0, 8.0])
                .noshade()
                .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                .f(&[N, S], "#plant")
                .uvs(&[N, S], fl);
            let mut b = el([8.0, 4.0, 2.6], [8.0, 16.0, 13.4])
                .noshade()
                .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                .f(&[W, E], "#plant")
                .uvs(&[W, E], fl);
            if tinted {
                a = a.tint();
                b = b.tint();
            }
            v.push(a.e());
            v.push(b.e());
            self.tpl(
                &bm(n),
                Some(false),
                &[("particle", "block/flower_pot"), ("flowerpot", "block/flower_pot"), ("dirt", "block/dirt")],
                v,
            );
        }
        // Tapis de nénuphar.
        self.tpl(
            "block/lily_pad",
            Some(false),
            &[("particle", "block/lily_pad"), ("texture", "block/lily_pad")],
            vec![el([0.0, 0.25, 0.0], [16.0, 0.25, 16.0])
                .f(&[D, U], "#texture")
                .uv(D, [16.0, 16.0, 0.0, 0.0])
                .uv(U, [16.0, 0.0, 0.0, 16.0])
                .tint()
                .e()],
        );
        // Liane (face nord).
        self.tpl(
            "block/vine",
            Some(false),
            &[("particle", "block/vine"), ("vine", "block/vine")],
            vec![el([0.0, 0.0, 0.8], [16.0, 16.0, 0.8]).noshade().f(&[N, S], "#vine").uv(N, fr).uv(S, fl).tint().e()],
        );
        // Cactus.
        self.tpl(
            "block/cactus",
            None,
            &[
                ("particle", "block/cactus_side"),
                ("bottom", "block/cactus_bottom"),
                ("top", "block/cactus_top"),
                ("side", "block/cactus_side"),
            ],
            vec![
                el(full, one6).f(&[D], "#bottom").f(&[U], "#top").e(),
                el([0.0, 0.0, 1.0], [16.0, 16.0, 15.0]).f(&[N, S], "#side").uvs(&[N, S], fl).e(),
                el([1.0, 0.0, 0.0], [15.0, 16.0, 16.0]).f(&[W, E], "#side").uvs(&[W, E], fl).e(),
            ],
        );
    }

    // -----------------------------------------------------------------------------------------
    // Matériaux de base (escaliers, dalles, murs...)
    // -----------------------------------------------------------------------------------------

    /// (bas, haut, côté, modèle du bloc plein) pour une clé de matériau (`oak`, `stone_brick`...).
    fn material(&mut self, key: &str) -> (String, String, String, String) {
        let reg = registry();
        let t = |s: &str| bm(s);
        let same = |s: &str| (t(s), t(s), t(s), bm(s));
        match key {
            "petrified_oak" => same("oak_planks"),
            "sandstone" | "red_sandstone" => (t(&format!("{key}_bottom")), t(&format!("{key}_top")), t(key), bm(key)),
            "cut_sandstone" | "cut_red_sandstone" => {
                let top = t(&format!("{}_top", key.trim_start_matches("cut_")));
                (top.clone(), top, t(key), bm(key))
            }
            "smooth_sandstone" | "smooth_red_sandstone" => {
                let top = t(&format!("{}_top", key.trim_start_matches("smooth_")));
                (top.clone(), top.clone(), top, bm(key))
            }
            "quartz" => (t("quartz_block_top"), t("quartz_block_top"), t("quartz_block_side"), bm("quartz_block")),
            "smooth_quartz" => (t("quartz_block_bottom"), t("quartz_block_bottom"), t("quartz_block_bottom"), bm("smooth_quartz")),
            "blackstone" => (t("blackstone_top"), t("blackstone_top"), t("blackstone"), bm("blackstone")),
            "smooth_stone" => same("smooth_stone"),
            _ => {
                let base = if WOODS.contains(&key) {
                    format!("{key}_planks")
                } else if reg.block_by_name(&format!("{key}s")).is_some() {
                    format!("{key}s")
                } else if reg.block_by_name(key).is_some() {
                    key.to_string()
                } else if reg.block_by_name(&format!("{key}_block")).is_some() {
                    format!("{key}_block")
                } else {
                    key.to_string()
                };
                same(&base)
            }
        }
    }

    // -----------------------------------------------------------------------------------------
    // Blockstates par famille
    // -----------------------------------------------------------------------------------------

    /// Parties (variantes pondérées) de l'état, comme un blockstate vanilla.
    pub fn parts(&mut self, state: BlockStateId) -> Vec<Part> {
        let reg = registry();
        let b = reg.block_of(state);
        let props = reg.props_of(state);
        let p = P(&props);
        let one_state = b.state_count() == 1;
        let full = reg.is_full_cube(b.default_state);
        let (parts, cov) = self.family(&b.name, &p, one_state, full);
        self.coverage.entry(b.name.clone()).or_insert(cov);
        parts
    }

    fn family(&mut self, n: &str, p: &P, one_state: bool, full: bool) -> (Vec<Part>, Coverage) {
        use Coverage::*;
        if let Some(r) = self.family_a(n, p) {
            return (r, Dedicated);
        }
        if let Some(r) = self.family_b(n, p) {
            return (r, Dedicated);
        }
        if let Some(r) = self.family_c(n, p) {
            return (r, Dedicated);
        }
        let m = self.cube_all(n, &bm(n));
        (one(v(&m)), if one_state && full { CubeAll } else { Generic })
    }

    /// Cubes, colonnes, plantes, fluides, feuillages.
    fn family_a(&mut self, n: &str, p: &P) -> Option<Vec<Part>> {
        let rot4 = |m: &str| vec![vec![v(m), v(m).y(90), v(m).y(180), v(m).y(270)]];
        let axis = |m: &str, p: &P| match p.g("axis") {
            "x" => one(v(m).x(90).y(90)),
            "z" => one(v(m).x(90)),
            _ => one(v(m)),
        };
        Some(match n {
            "air" | "cave_air" | "void_air" | "water" | "lava" | "bubble_column" | "moving_piston" | "barrier" | "structure_void" => {
                Vec::new()
            }
            "stone" | "bedrock" => {
                let m = self.cube_all(n, &bm(n));
                let mm = self.child(&bm(&format!("{n}_mirrored")), "block/cube_mirrored_all", &[("all", &bm(n))]);
                vec![vec![v(&m), v(&mm), v(&m).y(180), v(&mm).y(180)]]
            }
            "dirt" | "sand" | "red_sand" => {
                let m = self.cube_all(n, &bm(n));
                rot4(&m)
            }
            "grass_block" | "podzol" | "mycelium" => {
                if p.b("snowy") {
                    let m = self.bottom_top("grass_block_snow", "block/dirt", "block/grass_block_top", "block/grass_block_snow");
                    one(v(&m))
                } else if n == "grass_block" {
                    rot4("block/grass_block")
                } else {
                    let m = self.bottom_top(n, "block/dirt", &bm(&format!("{n}_top")), &bm(&format!("{n}_side")));
                    rot4(&m)
                }
            }
            "crimson_nylium" | "warped_nylium" => one(v(&self.bottom_top(n, "block/netherrack", &bm(n), &bm(&format!("{n}_side"))))),
            n if n.ends_with("_leaves") => one(v(&self.child(&bm(n), "block/leaves", &[("all", &bm(n))]))),
            n if n.ends_with("_log") || n.ends_with("_stem") && (n.contains("crimson") || n.contains("warped")) => {
                let m = self.column(n, &bm(n), &bm(&format!("{n}_top")));
                axis(&m, p)
            }
            n if n.ends_with("_wood") || n.ends_with("_hyphae") => {
                let base = if let Some(b) = n.strip_suffix("_wood") {
                    format!("{b}_log")
                } else {
                    format!("{}_stem", n.trim_end_matches("_hyphae"))
                };
                let m = self.column(n, &bm(&base), &bm(&base));
                axis(&m, p)
            }
            "basalt" | "polished_basalt" | "quartz_pillar" | "purpur_pillar" | "bone_block" | "hay_block" => {
                let (side, end) = match n {
                    "quartz_pillar" | "purpur_pillar" => (bm(n), bm(&format!("{n}_top"))),
                    _ => (bm(&format!("{n}_side")), bm(&format!("{n}_top"))),
                };
                let m = self.column(n, &side, &end);
                axis(&m, p)
            }
            // Cubes à textures particulières (une seule variante).
            "sandstone" | "red_sandstone" => one(v(&self.bottom_top(n, &bm(&format!("{n}_bottom")), &bm(&format!("{n}_top")), &bm(n)))),
            "chiseled_sandstone" | "cut_sandstone" => one(v(&self.column(n, &bm(n), "block/sandstone_top"))),
            "chiseled_red_sandstone" | "cut_red_sandstone" => one(v(&self.column(n, &bm(n), "block/red_sandstone_top"))),
            "smooth_sandstone" => one(v(&self.cube_all(n, "block/sandstone_top"))),
            "smooth_red_sandstone" => one(v(&self.cube_all(n, "block/red_sandstone_top"))),
            "smooth_quartz" => one(v(&self.cube_all(n, "block/quartz_block_bottom"))),
            "quartz_block" => one(v(&self.column(n, "block/quartz_block_side", "block/quartz_block_top"))),
            "chiseled_quartz_block" => one(v(&self.column(n, &bm(n), "block/chiseled_quartz_block_top"))),
            "blackstone" => one(v(&self.column(n, &bm(n), "block/blackstone_top"))),
            "smooth_stone_slab_double" => return None,
            "tnt" => one(v(&self.bottom_top(n, "block/tnt_bottom", "block/tnt_top", "block/tnt_side"))),
            "bookshelf" => one(v(&self.column(n, "block/bookshelf", "block/oak_planks"))),
            "pumpkin" | "melon" => one(v(&self.column(n, &bm(&format!("{n}_side")), &bm(&format!("{n}_top"))))),
            "jukebox" => one(v(&self.child(&bm(n), "block/cube_top", &[("top", "block/jukebox_top"), ("side", "block/jukebox_side")]))),
            "lodestone" | "target" | "ancient_debris" => one(v(&self.column(n, &bm(&format!("{n}_side")), &bm(&format!("{n}_top"))))),
            "dried_kelp_block" => one(v(&self.bottom_top(n, "block/dried_kelp_bottom", "block/dried_kelp_top", "block/dried_kelp_side"))),
            "magma_block" => one(v(&self.cube_all(n, "block/magma"))),
            "snow_block" => one(v(&self.cube_all(n, "block/snow"))),
            // cube_all vanilla de blocs multi-états ou à collision réduite.
            "note_block" | "redstone_ore" | "soul_sand" => one(v(&self.cube_all(n, &bm(n)))),
            "redstone_lamp" => {
                let t = if p.b("lit") { "block/redstone_lamp_on" } else { "block/redstone_lamp" };
                let name = if p.b("lit") { "redstone_lamp_on" } else { "redstone_lamp" };
                one(v(&self.cube_all(name, t)))
            }
            "frosted_ice" => {
                let a = p.i("age").clamp(0, 3);
                one(v(&self.cube_all(&format!("frosted_ice_{a}"), &bm(&format!("frosted_ice_{a}")))))
            }
            "structure_block" => {
                let m = format!("structure_block_{}", p.g("mode"));
                one(v(&self.cube_all(&m, &bm(&m))))
            }
            "respawn_anchor" => {
                let c = p.i("charges").clamp(0, 4);
                let top = if c == 0 { "block/respawn_anchor_top_off" } else { "block/respawn_anchor_top" };
                one(v(&self.bottom_top(
                    &format!("respawn_anchor_{c}"),
                    "block/respawn_anchor_bottom",
                    top,
                    &bm(&format!("respawn_anchor_side{c}")),
                )))
            }
            "crafting_table" | "fletching_table" | "smithing_table" | "cartography_table" => {
                let (down, north, south, east, west, up) = match n {
                    "crafting_table" => (
                        "oak_planks",
                        "crafting_table_front",
                        "crafting_table_side",
                        "crafting_table_side",
                        "crafting_table_front",
                        "crafting_table_top",
                    ),
                    "fletching_table" => (
                        "birch_planks",
                        "fletching_table_front",
                        "fletching_table_front",
                        "fletching_table_side",
                        "fletching_table_side",
                        "fletching_table_top",
                    ),
                    "smithing_table" => (
                        "smithing_table_bottom",
                        "smithing_table_front",
                        "smithing_table_front",
                        "smithing_table_side",
                        "smithing_table_side",
                        "smithing_table_top",
                    ),
                    _ => (
                        "dark_oak_planks",
                        "cartography_table_side3",
                        "cartography_table_side1",
                        "cartography_table_side3",
                        "cartography_table_side2",
                        "cartography_table_top",
                    ),
                };
                let tex = [down, up, north, south, west, east].map(bm);
                one(v(&self.child(
                    &bm(n),
                    "block/cube",
                    &[
                        ("particle", &tex[2]),
                        ("down", &tex[0]),
                        ("up", &tex[1]),
                        ("north", &tex[2]),
                        ("south", &tex[3]),
                        ("west", &tex[4]),
                        ("east", &tex[5]),
                    ],
                )))
            }
            n if n.starts_with("infested_") => {
                let base = &n["infested_".len()..];
                let m = if base == "stone" { "block/stone".to_string() } else { self.cube_all(base, &bm(base)) };
                one(v(&m))
            }
            n if n.ends_with("_glazed_terracotta") => {
                let m = self.cube_all(n, &bm(n));
                one(v(&m).y(fy(p.g("facing")) + 180))
            }
            "shulker_box" => one(v(&self.cube_all(n, "block/shulker_box"))),
            n if n.ends_with("_shulker_box") => one(v(&self.cube_all(n, &bm(n)))),
            // Plantes en X.
            n if n.ends_with("_sapling") && n != "bamboo_sapling" => one(v(&self.cross(n, &bm(n), false))),
            "dandelion"
            | "poppy"
            | "blue_orchid"
            | "allium"
            | "azure_bluet"
            | "red_tulip"
            | "orange_tulip"
            | "white_tulip"
            | "pink_tulip"
            | "oxeye_daisy"
            | "cornflower"
            | "wither_rose"
            | "lily_of_the_valley"
            | "brown_mushroom"
            | "red_mushroom"
            | "cobweb"
            | "dead_bush"
            | "crimson_fungus"
            | "warped_fungus"
            | "crimson_roots"
            | "warped_roots"
            | "nether_sprouts"
            | "weeping_vines"
            | "weeping_vines_plant"
            | "twisting_vines"
            | "twisting_vines_plant"
            | "kelp"
            | "kelp_plant" => one(v(&self.cross(n, &bm(n), false))),
            "grass" | "fern" | "sugar_cane" => one(v(&self.cross(n, &bm(n), true))),
            "bamboo_sapling" => one(v(&self.cross(n, "block/bamboo_stage0", false))),
            n if (n.ends_with("_coral")) => one(v(&self.cross(n, &bm(n), false))),
            "sweet_berry_bush" => {
                let a = p.i("age").clamp(0, 3);
                one(v(&self.cross(&format!("sweet_berry_bush_stage{a}"), &bm(&format!("sweet_berry_bush_stage{a}")), false)))
            }
            "seagrass" => one(v(&self.child("block/seagrass", "block/template_seagrass", &[("texture", "block/seagrass")]))),
            "tall_seagrass" => {
                let h = if p.g("half") == "upper" { "top" } else { "bottom" };
                let m = format!("tall_seagrass_{h}");
                one(v(&self.child(&bm(&m), "block/template_seagrass", &[("texture", &bm(&m))])))
            }
            "tall_grass" | "large_fern" | "lilac" | "rose_bush" | "peony" => {
                let h = if p.g("half") == "upper" { "top" } else { "bottom" };
                let m = format!("{n}_{h}");
                one(v(&self.cross(&m, &bm(&m), matches!(n, "tall_grass" | "large_fern"))))
            }
            "sunflower" => {
                if p.g("half") == "upper" {
                    let m = self.custom(
                        "block/sunflower_top",
                        Some(false),
                        &[
                            ("particle", "block/sunflower_front"),
                            ("cross", "block/sunflower_top"),
                            ("back", "block/sunflower_back"),
                            ("front", "block/sunflower_front"),
                        ],
                        || {
                            vec![
                                el([0.8, 0.0, 8.0], [15.2, 8.0, 8.0])
                                    .noshade()
                                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                                    .f(&[N, S], "#cross")
                                    .uvs(&[N, S], [0.0, 8.0, 16.0, 16.0])
                                    .e(),
                                el([8.0, 0.0, 0.8], [8.0, 8.0, 15.2])
                                    .noshade()
                                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                                    .f(&[W, E], "#cross")
                                    .uvs(&[W, E], [0.0, 8.0, 16.0, 16.0])
                                    .e(),
                                el([9.6, -1.0, 1.0], [9.6, 15.0, 15.0])
                                    .noshade()
                                    .rot(Axis::Z, 22.5, [8.0, 8.0, 8.0], true)
                                    .f(&[W], "#back")
                                    .f(&[E], "#front")
                                    .uv(W, fl16())
                                    .uv(E, [16.0, 0.0, 0.0, 16.0])
                                    .e(),
                            ]
                        },
                    );
                    one(v(&m))
                } else {
                    one(v(&self.cross("sunflower_bottom", "block/sunflower_bottom", false)))
                }
            }
            "wheat" => {
                let a = p.i("age");
                one(v(&self.child(&bm(&format!("wheat_stage{a}")), "block/crop", &[("crop", &bm(&format!("wheat_stage{a}")))])))
            }
            "carrots" | "potatoes" => {
                let st = [0, 0, 1, 1, 2, 2, 2, 3][p.i("age").clamp(0, 7) as usize];
                let m = format!("{n}_stage{st}");
                one(v(&self.child(&bm(&m), "block/crop", &[("crop", &bm(&m))])))
            }
            "beetroots" => {
                let m = format!("beetroots_stage{}", p.i("age").clamp(0, 3));
                one(v(&self.child(&bm(&m), "block/crop", &[("crop", &bm(&m))])))
            }
            "nether_wart" => {
                let st = [0, 1, 1, 2][p.i("age").clamp(0, 3) as usize];
                let m = format!("nether_wart_stage{st}");
                one(v(&self.child(&bm(&m), "block/crop", &[("crop", &bm(&m))])))
            }
            "pumpkin_stem" | "melon_stem" => {
                let a = p.i("age").clamp(0, 7);
                one(v(&self.child(&bm(&format!("{n}_stage{a}")), &format!("block/stem_growth{a}"), &[("stem", &bm(n))])))
            }
            "attached_pumpkin_stem" | "attached_melon_stem" => {
                let base = &n["attached_".len()..];
                let m = self.child(&bm(n), "block/stem_fruit", &[("stem", &bm(base)), ("upperstem", &bm(n))]);
                let y = match p.g("facing") {
                    "east" => 180,
                    "north" => 90,
                    "south" => 270,
                    _ => 0,
                };
                one(v(&m).y(y))
            }
            "lily_pad" => rot4("block/lily_pad"),
            "cactus" => one(v("block/cactus")),
            "glass_pane" | "iron_bars" => return self.pane(n, p),
            n if n.ends_with("_stained_glass_pane") => return self.pane(n, p),
            "nether_portal" => one(v(if p.g("axis") == "z" { "block/nether_portal_ew" } else { "block/nether_portal_ns" })),
            "ladder" => one(v("block/ladder").y(fy(p.g("facing")))),
            "vine" => {
                let mut parts = Vec::new();
                let any = ["north", "east", "south", "west", "up"].iter().any(|k| p.b(k));
                for (k, y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
                    if p.b(k) || !any {
                        parts.push(vec![v("block/vine").y(y)]);
                    }
                }
                if p.b("up") {
                    parts.push(vec![v("block/vine").x(270)]);
                }
                parts
            }
            "snow" => {
                let l = p.i("layers").clamp(1, 8);
                one(v(&if l == 8 { self.cube_all("snow_block", "block/snow") } else { format!("block/snow_height{}", l * 2) }))
            }
            n if n.ends_with("_carpet") => {
                let wool = format!("{}_wool", n.trim_end_matches("_carpet"));
                one(v(&self.child(&bm(n), "block/carpet", &[("wool", &bm(&wool))])))
            }
            "fire" | "soul_fire" => return Some(self.fire(n, p)),
            _ => return None,
        })
    }

    fn pane(&mut self, n: &str, p: &P) -> Option<Vec<Part>> {
        if n == "iron_bars" {
            return Some(self.iron_bars(p));
        }
        let (pane, edge) = if n == "glass_pane" {
            ("block/glass".to_string(), "block/glass_pane_top".to_string())
        } else {
            let c = n.trim_end_matches("_pane");
            (bm(c), bm(&format!("{n}_top")))
        };
        let mut m = FxHashMap::default();
        for k in ["post", "side", "side_alt", "noside", "noside_alt"] {
            let name = self.child(&bm(&format!("{n}_{k}")), &format!("block/template_glass_pane_{k}"), &[("pane", &pane), ("edge", &edge)]);
            m.insert(k, name);
        }
        let mut parts = vec![vec![v(&m["post"])]];
        let (no, ea, so, we) = (p.b("north"), p.b("east"), p.b("south"), p.b("west"));
        if no {
            parts.push(vec![v(&m["side"])]);
        }
        if ea {
            parts.push(vec![v(&m["side"]).y(90)]);
        }
        if so {
            parts.push(vec![v(&m["side_alt"])]);
        }
        if we {
            parts.push(vec![v(&m["side_alt"]).y(90)]);
        }
        if !no {
            parts.push(vec![v(&m["noside"])]);
        }
        if !ea {
            parts.push(vec![v(&m["noside_alt"])]);
        }
        if !so {
            parts.push(vec![v(&m["noside_alt"]).y(90)]);
        }
        if !we {
            parts.push(vec![v(&m["noside"]).y(270)]);
        }
        Some(parts)
    }

    fn iron_bars(&mut self, p: &P) -> Vec<Part> {
        let tex: &[(&str, &str)] = &[("particle", "block/iron_bars"), ("bars", "block/iron_bars"), ("edge", "block/iron_bars")];
        let edges = |z0: f32, z1: f32| {
            vec![
                el([7.0, 0.001, z0], [9.0, 0.001, z1]).f(&[D, U], "#edge").nocull().e(),
                el([7.0, 15.999, z0], [9.0, 15.999, z1]).f(&[D, U], "#edge").nocull().e(),
            ]
        };
        let post_ends = self.custom("block/iron_bars_post_ends", Some(false), tex, || edges(7.0, 9.0));
        let post = self.custom("block/iron_bars_post", Some(false), tex, || {
            vec![
                el([8.0, 0.0, 7.0], [8.0, 16.0, 9.0])
                    .f(&[W], "#bars")
                    .f(&[E], "#bars")
                    .uv(W, [7.0, 0.0, 9.0, 16.0])
                    .uv(E, [9.0, 0.0, 7.0, 16.0])
                    .e(),
                el([7.0, 0.0, 8.0], [9.0, 16.0, 8.0])
                    .f(&[N], "#bars")
                    .f(&[S], "#bars")
                    .uv(N, [7.0, 0.0, 9.0, 16.0])
                    .uv(S, [9.0, 0.0, 7.0, 16.0])
                    .e(),
            ]
        });
        let cap = self.custom("block/iron_bars_cap", Some(false), tex, || {
            vec![
                el([8.0, 0.0, 8.0], [8.0, 16.0, 9.0]).f(&[W, E], "#bars").uv(W, [8.0, 0.0, 7.0, 16.0]).uv(E, [7.0, 0.0, 8.0, 16.0]).e(),
                el([7.0, 0.0, 9.0], [9.0, 16.0, 9.0]).f(&[N, S], "#bars").uv(N, [9.0, 0.0, 7.0, 16.0]).uv(S, [7.0, 0.0, 9.0, 16.0]).e(),
            ]
        });
        let cap_alt = self.custom("block/iron_bars_cap_alt", Some(false), tex, || {
            vec![
                el([8.0, 0.0, 7.0], [8.0, 16.0, 8.0]).f(&[W, E], "#bars").uv(W, [9.0, 0.0, 8.0, 16.0]).uv(E, [8.0, 0.0, 9.0, 16.0]).e(),
                el([7.0, 0.0, 7.0], [9.0, 16.0, 7.0]).f(&[N, S], "#bars").uv(N, [7.0, 0.0, 9.0, 16.0]).uv(S, [9.0, 0.0, 7.0, 16.0]).e(),
            ]
        });
        let side = self.custom("block/iron_bars_side", Some(false), tex, || {
            let mut v = vec![
                el([8.0, 0.0, 0.0], [8.0, 16.0, 8.0]).f(&[W, E], "#bars").uv(W, [16.0, 0.0, 8.0, 16.0]).uv(E, [8.0, 0.0, 16.0, 16.0]).e(),
                el([7.0, 0.0, 0.0], [9.0, 16.0, 7.0]).f(&[N], "#edge").uv(N, [7.0, 0.0, 9.0, 16.0]).e(),
            ];
            v.extend(edges(0.0, 7.0));
            v
        });
        let side_alt = self.custom("block/iron_bars_side_alt", Some(false), tex, || {
            let mut v = vec![
                el([8.0, 0.0, 8.0], [8.0, 16.0, 16.0]).f(&[W, E], "#bars").uv(W, [8.0, 0.0, 0.0, 16.0]).uv(E, [0.0, 0.0, 8.0, 16.0]).e(),
                el([7.0, 0.0, 9.0], [9.0, 16.0, 16.0]).f(&[S], "#edge").uv(S, [7.0, 0.0, 9.0, 16.0]).e(),
            ];
            v.extend(edges(9.0, 16.0));
            v
        });
        let (no, ea, so, we) = (p.b("north"), p.b("east"), p.b("south"), p.b("west"));
        let mut parts = vec![vec![v(&post_ends)]];
        match (no, ea, so, we) {
            (false, false, false, false) => parts.push(vec![v(&post)]),
            (true, false, false, false) => parts.push(vec![v(&cap)]),
            (false, true, false, false) => parts.push(vec![v(&cap).y(90)]),
            (false, false, true, false) => parts.push(vec![v(&cap_alt)]),
            (false, false, false, true) => parts.push(vec![v(&cap_alt).y(90)]),
            _ => {}
        }
        if no {
            parts.push(vec![v(&side)]);
        }
        if ea {
            parts.push(vec![v(&side).y(90)]);
        }
        if so {
            parts.push(vec![v(&side_alt)]);
        }
        if we {
            parts.push(vec![v(&side_alt).y(90)]);
        }
        parts
    }

    fn fire(&mut self, n: &str, p: &P) -> Vec<Part> {
        let mut m = |k: &str, i: usize| {
            let tex = format!("block/{n}_{i}");
            self.child(&bm(&format!("{n}_{k}{i}")), &format!("block/template_fire_{k}"), &[("fire", &tex), ("particle", &tex)])
        };
        let floor = vec![v(&m("floor", 0)), v(&m("floor", 1))];
        let sides = |y: i32, m: &mut dyn FnMut(&str, usize) -> String| -> Part {
            vec![v(&m("side", 0)).y(y), v(&m("side", 1)).y(y), v(&m("side_alt", 0)).y(y), v(&m("side_alt", 1)).y(y)]
        };
        if n == "soul_fire" {
            let mut parts = vec![floor];
            for y in [0, 90, 180, 270] {
                parts.push(sides(y, &mut m));
            }
            return parts;
        }
        let none = !["north", "east", "south", "west", "up"].iter().any(|k| p.b(k));
        let mut parts = Vec::new();
        if none {
            parts.push(floor);
        }
        for (k, y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
            if p.b(k) || none {
                parts.push(sides(y, &mut m));
            }
        }
        if p.b("up") {
            parts.push(vec![v(&m("up", 0)), v(&m("up", 1)), v(&m("up_alt", 0)), v(&m("up_alt", 1))]);
        }
        parts
    }

    /// Formes dérivées d'un matériau : escaliers, dalles, murs, clôtures, portes, trappes...
    fn family_b(&mut self, n: &str, p: &P) -> Option<Vec<Part>> {
        if let Some(key) = n.strip_suffix("_stairs") {
            let (bottom, top, side, _) = self.material(key);
            let tex: [(&str, &str); 3] = [("bottom", &bottom), ("top", &top), ("side", &side)];
            let straight = self.child(&bm(n), "block/stairs", &tex);
            let inner = self.child(&bm(&format!("{n}_inner")), "block/inner_stairs", &tex);
            let outer = self.child(&bm(&format!("{n}_outer")), "block/outer_stairs", &tex);
            let f = (fy(p.g("facing")) + 270) % 360; // modèle orienté est
            let shape = p.g("shape");
            let model = match shape {
                "straight" => &straight,
                "inner_left" | "inner_right" => &inner,
                _ => &outer,
            };
            let left = shape.ends_with("_left");
            let (x, y) = if p.g("half") == "top" {
                (180, if shape != "straight" && !left { f + 90 } else { f })
            } else {
                (0, if left { f + 270 } else { f })
            };
            let y = y % 360;
            return Some(one(v(model).x(x).y(y).lock_if(x != 0 || y != 0)));
        }
        if let Some(key) = n.strip_suffix("_slab") {
            let (bottom, top, side, fullm) = self.material(key);
            let tex: [(&str, &str); 3] = [("bottom", &bottom), ("top", &top), ("side", &side)];
            return Some(one(v(&match p.g("type") {
                "top" => self.child(&bm(&format!("{n}_top")), "block/slab_top", &tex),
                "double" => {
                    if key == "smooth_stone" {
                        self.column("smooth_stone_slab_double", "block/smooth_stone_slab_side", "block/smooth_stone")
                    } else {
                        fullm
                    }
                }
                _ => self.child(&bm(n), "block/slab", &tex),
            })));
        }
        if let Some(key) = n.strip_suffix("_fence") {
            let (_, _, side, _) = self.material(key);
            let post = self.child(&bm(&format!("{n}_post")), "block/fence_post", &[("texture", &side)]);
            let sidem = self.child(&bm(&format!("{n}_side")), "block/fence_side", &[("texture", &side)]);
            self.child(&bm(&format!("{n}_inventory")), "block/fence_inventory", &[("texture", &side)]);
            let mut parts = vec![vec![v(&post)]];
            for (k, y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
                if p.b(k) {
                    parts.push(vec![v(&sidem).y(y).lock()]);
                }
            }
            return Some(parts);
        }
        if let Some(key) = n.strip_suffix("_wall").filter(|_| !n.ends_with("_sign_wall")) {
            if p.g("up").is_empty() {
                return None;
            }
            let (_, _, side, _) = self.material(key);
            let post = self.child(&bm(&format!("{n}_post")), "block/template_wall_post", &[("wall", &side)]);
            let low = self.child(&bm(&format!("{n}_side")), "block/template_wall_side", &[("wall", &side)]);
            let tall = self.child(&bm(&format!("{n}_side_tall")), "block/template_wall_side_tall", &[("wall", &side)]);
            self.child(&bm(&format!("{n}_inventory")), "block/wall_inventory", &[("wall", &side)]);
            let mut parts = Vec::new();
            if p.b("up") {
                parts.push(vec![v(&post)]);
            }
            for (k, y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
                match p.g(k) {
                    "low" => parts.push(vec![v(&low).y(y).lock()]),
                    "tall" => parts.push(vec![v(&tall).y(y).lock()]),
                    _ => {}
                }
            }
            return Some(parts);
        }
        if let Some(key) = n.strip_suffix("_fence_gate") {
            let (_, _, side, _) = self.material(key);
            let suffix = match (p.b("in_wall"), p.b("open")) {
                (false, false) => "",
                (false, true) => "_open",
                (true, false) => "_wall",
                (true, true) => "_wall_open",
            };
            let m = self.child(&bm(&format!("{n}{suffix}")), &format!("block/template_fence_gate{suffix}"), &[("texture", &side)]);
            return Some(one(v(&m).y(fy(p.g("facing")) + 180).lock()));
        }
        if n.ends_with("_door") {
            let tex: [(&str, &str); 2] = [("bottom", &bm(&format!("{n}_bottom"))), ("top", &bm(&format!("{n}_top")))];
            let upper = p.g("half") == "upper";
            let hv = if upper { "top" } else { "bottom" };
            let plain = self.child(&bm(&format!("{n}_{hv}")), &format!("block/door_{hv}"), &tex);
            let hinge = self.child(&bm(&format!("{n}_{hv}_hinge")), &format!("block/door_{hv}_rh"), &tex);
            let f = (fy(p.g("facing")) + 270) % 360;
            let right = p.g("hinge") == "right";
            let (m, y) = match (right, p.b("open")) {
                (false, false) => (&plain, f),
                (false, true) => (&hinge, f + 90),
                (true, false) => (&hinge, f),
                (true, true) => (&plain, f + 270),
            };
            return Some(one(v(m).y(y)));
        }
        if n.ends_with("_trapdoor") {
            let orientable = !matches!(n, "oak_trapdoor" | "dark_oak_trapdoor" | "iron_trapdoor");
            let pre = if orientable { "template_orientable_trapdoor" } else { "template_trapdoor" };
            let t = bm(n);
            let half = p.g("half");
            let open = p.b("open");
            let k = if open {
                "open"
            } else if half == "top" {
                "top"
            } else {
                "bottom"
            };
            let m = self.child(&bm(&format!("{n}_{k}")), &format!("block/{pre}_{k}"), &[("texture", &t)]);
            let f = fy(p.g("facing"));
            let var = if open {
                if half == "top" && orientable {
                    v(&m).x(180).y(f + 180)
                } else {
                    v(&m).y(f)
                }
            } else if orientable {
                v(&m).y(f)
            } else {
                v(&m)
            };
            return Some(one(var));
        }
        if let Some(key) = n.strip_suffix("_button") {
            let (_, _, side, _) = self.material(key);
            let up = self.child(&bm(n), "block/button", &[("texture", &side)]);
            let pressed = self.child(&bm(&format!("{n}_pressed")), "block/button_pressed", &[("texture", &side)]);
            self.child(&bm(&format!("{n}_inventory")), "block/button_inventory", &[("texture", &side)]);
            let m = if p.b("powered") { pressed } else { up };
            return Some(one(face_attached(&m, p.g("face"), p.g("facing"), true)));
        }
        if let Some(key) = n.strip_suffix("_pressure_plate") {
            let tex = match key {
                "light_weighted" => "block/gold_block".to_string(),
                "heavy_weighted" => "block/iron_block".to_string(),
                _ => self.material(key).2,
            };
            let down = p.b("powered") || p.i("power") > 0;
            let m = if down {
                self.child(&bm(&format!("{n}_down")), "block/pressure_plate_down", &[("texture", &tex)])
            } else {
                self.child(&bm(n), "block/pressure_plate_up", &[("texture", &tex)])
            };
            return Some(one(v(&m)));
        }
        if n.ends_with("torch") {
            let wall = n.contains("wall_torch");
            let base = n.replace("wall_torch", "torch");
            let off = n.starts_with("redstone") && !p.b("lit");
            let tex = if off { bm(&format!("{base}_off")) } else { bm(&base) };
            let mname = if off { format!("{n}_off") } else { n.to_string() };
            let m = self.child(&bm(&mname), if wall { "block/template_torch_wall" } else { "block/template_torch" }, &[("torch", &tex)]);
            return Some(one(if wall { v(&m).y((fy(p.g("facing")) + 270) % 360) } else { v(&m) }));
        }
        if n == "rail" || n.ends_with("_rail") {
            let on = p.b("powered");
            let base = if on { format!("{n}_on") } else { n.to_string() };
            let t = bm(&base);
            let flat = self.child(&bm(&base), "block/rail_flat", &[("rail", &t)]);
            let ne = self.child(&bm(&format!("{base}_raised_ne")), "block/template_rail_raised_ne", &[("rail", &t)]);
            let sw = self.child(&bm(&format!("{base}_raised_sw")), "block/template_rail_raised_sw", &[("rail", &t)]);
            let var = match p.g("shape") {
                "east_west" => v(&flat).y(90),
                "ascending_east" => v(&ne).y(90),
                "ascending_west" => v(&sw).y(90),
                "ascending_north" => v(&ne),
                "ascending_south" => v(&sw),
                s @ ("south_east" | "south_west" | "north_west" | "north_east") => {
                    let c = self.child("block/rail_corner", "block/rail_curved", &[("rail", "block/rail_corner")]);
                    v(&c).y(match s {
                        "south_west" => 90,
                        "north_west" => 180,
                        "north_east" => 270,
                        _ => 0,
                    })
                }
                _ => v(&flat),
            };
            return Some(one(var));
        }
        if n.ends_with("_wall_sign") || n.ends_with("_sign") {
            return Some(self.sign(n, p));
        }
        if n.ends_with("_banner") {
            return Some(self.banner(n, p));
        }
        if n.ends_with("_bed") {
            return Some(self.bed(n, p));
        }
        if (n.ends_with("_skull") || n.ends_with("_head")) && n != "piston_head" {
            return Some(self.skull(n, p));
        }
        None
    }

    /// Divers blocs à modèles spécifiques.
    fn family_c(&mut self, n: &str, p: &P) -> Option<Vec<Part>> {
        let facing = p.g("facing");
        Some(match n {
            "furnace" | "smoker" | "blast_furnace" => {
                let lit = p.b("lit");
                let front = if lit { bm(&format!("{n}_front_on")) } else { bm(&format!("{n}_front")) };
                let name = if lit { format!("{n}_on") } else { n.to_string() };
                let m = if n == "smoker" {
                    self.child(
                        &bm(&name),
                        "block/orientable_with_bottom",
                        &[("front", &front), ("side", "block/smoker_side"), ("top", "block/smoker_top"), ("bottom", "block/smoker_bottom")],
                    )
                } else {
                    self.child(
                        &bm(&name),
                        "block/orientable",
                        &[("front", &front), ("side", &bm(&format!("{n}_side"))), ("top", &bm(&format!("{n}_top")))],
                    )
                };
                one(v(&m).y(fy(facing)))
            }
            "dispenser" | "dropper" => {
                let m = self.child(
                    &bm(n),
                    "block/orientable",
                    &[("front", &bm(&format!("{n}_front"))), ("side", "block/furnace_side"), ("top", "block/furnace_top")],
                );
                let mv = self.child(
                    &bm(&format!("{n}_vertical")),
                    "block/orientable_vertical",
                    &[("front", &bm(&format!("{n}_front_vertical"))), ("side", "block/furnace_top")],
                );
                one(match facing {
                    "up" => v(&mv),
                    "down" => v(&mv).x(180),
                    f => v(&m).y(fy(f)),
                })
            }
            "carved_pumpkin" | "jack_o_lantern" => {
                let m = self.child(
                    &bm(n),
                    "block/orientable",
                    &[("front", &bm(n)), ("side", "block/pumpkin_side"), ("top", "block/pumpkin_top")],
                );
                one(v(&m).y(fy(facing)))
            }
            "loom" => {
                let m = self.child(
                    &bm(n),
                    "block/orientable_with_bottom",
                    &[
                        ("front", "block/loom_front"),
                        ("side", "block/loom_side"),
                        ("top", "block/loom_top"),
                        ("bottom", "block/loom_bottom"),
                    ],
                );
                one(v(&m).y(fy(facing)))
            }
            "beehive" | "bee_nest" => {
                let honey = p.i("honey_level") >= 5;
                let front = if honey { bm(&format!("{n}_front_honey")) } else { bm(&format!("{n}_front")) };
                let (top, bottom) = if n == "beehive" {
                    ("block/beehive_end", "block/beehive_end")
                } else {
                    ("block/bee_nest_top", "block/bee_nest_bottom")
                };
                let name = if honey { format!("{n}_honey") } else { n.to_string() };
                let m = self.child(
                    &bm(&name),
                    "block/orientable_with_bottom",
                    &[("front", &front), ("side", &bm(&format!("{n}_side"))), ("top", top), ("bottom", bottom)],
                );
                one(v(&m).y(fy(facing)))
            }
            "observer" | "command_block" | "chain_command_block" | "repeating_command_block" | "jigsaw" => {
                let (front, back, side, name) = match n {
                    "observer" => {
                        let on = p.b("powered");
                        (
                            "block/observer_front".to_string(),
                            if on { "block/observer_back_on" } else { "block/observer_back" }.to_string(),
                            "block/observer_side".to_string(),
                            if on { "observer_on" } else { "observer" }.to_string(),
                        )
                    }
                    "jigsaw" => {
                        ("block/jigsaw_top".to_string(), "block/jigsaw_bottom".to_string(), "block/jigsaw_side".to_string(), n.to_string())
                    }
                    _ => {
                        let c = p.b("conditional");
                        let sfx = if c { "_conditional" } else { "" };
                        (
                            bm(&format!("{n}_front")),
                            bm(&format!("{n}_back")),
                            bm(&format!("{n}_{}", if c { "conditional" } else { "side" })),
                            format!("{n}{sfx}"),
                        )
                    }
                };
                let m = self.child(&bm(&name), "block/template_directional", &[("front", &front), ("back", &back), ("side", &side)]);
                let dir = if n == "jigsaw" { p.g("orientation").split('_').next().unwrap_or("north") } else { facing };
                one(dir6(&m, dir))
            }
            "barrel" => {
                let top = if p.b("open") { "block/barrel_top_open" } else { "block/barrel_top" };
                let name = if p.b("open") { "barrel_open" } else { "barrel" };
                let m = self.bottom_top(name, "block/barrel_bottom", top, "block/barrel_side");
                one(match facing {
                    "down" => v(&m).x(180),
                    "up" => v(&m),
                    f => v(&m).x(90).y(fy(f)),
                })
            }
            "piston" | "sticky_piston" => {
                let platform = if n == "sticky_piston" { "block/piston_top_sticky" } else { "block/piston_top" };
                let m = if p.b("extended") {
                    self.custom(
                        "block/piston_base",
                        None,
                        &[
                            ("particle", "block/piston_side"),
                            ("bottom", "block/piston_bottom"),
                            ("side", "block/piston_side"),
                            ("inside", "block/piston_inner"),
                        ],
                        || {
                            vec![el([0.0, 0.0, 4.0], [16.0, 16.0, 16.0])
                                .f(&[N], "#inside")
                                .f(&[S], "#bottom")
                                .f(&[D, U, W, E], "#side")
                                .uvs(&[D, U], [0.0, 4.0, 16.0, 16.0])
                                .uvs(&[W, E], [0.0, 4.0, 16.0, 16.0])
                                .r(D, 180)
                                .r(W, 270)
                                .r(E, 90)
                                .e()]
                        },
                    )
                } else {
                    self.child(
                        &bm(n),
                        "block/template_directional",
                        &[("front", platform), ("back", "block/piston_bottom"), ("side", "block/piston_side")],
                    )
                };
                one(dir6(&m, facing))
            }
            "piston_head" => {
                let sticky = p.g("type") == "sticky";
                let short = p.b("short");
                let name = format!("piston_head{}{}", if short { "_short" } else { "" }, if sticky { "_sticky" } else { "" });
                let platform = if sticky { "block/piston_top_sticky" } else { "block/piston_top" };
                let arm_end = if short { 16.0 } else { 20.0 };
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[("particle", platform), ("platform", platform), ("side", "block/piston_side"), ("unsticky", "block/piston_top")],
                    || {
                        vec![
                            el([0.0, 0.0, 0.0], [16.0, 16.0, 4.0])
                                .f(&[N], "#platform")
                                .f(&[S], "#unsticky")
                                .f(&[D, U, W, E], "#side")
                                .uvs(&[D, U, W, E], [0.0, 0.0, 16.0, 4.0])
                                .r(D, 180)
                                .r(W, 270)
                                .r(E, 90)
                                .e(),
                            el([6.0, 6.0, 4.0], [10.0, 10.0, arm_end])
                                .f(&[D, U, W, E], "#side")
                                .uvs(&[D, U, W, E], [0.0, 4.0, 4.0, 16.0])
                                .r(D, 90)
                                .r(U, 270)
                                .r(W, 90)
                                .r(E, 270)
                                .nocull()
                                .e(),
                        ]
                    },
                );
                one(dir6(&m, facing))
            }
            "redstone_wire" => return Some(self.redstone(p)),
            "repeater" | "comparator" => return Some(self.diode(n, p)),
            "lever" => {
                let pw = p.b("powered");
                let m = |g: &mut Gen, on: bool| {
                    g.custom(
                        if on { "block/lever_on" } else { "block/lever" },
                        Some(false),
                        &[("particle", "block/cobblestone"), ("base", "block/cobblestone"), ("lever", "block/lever")],
                        || {
                            vec![
                                el([5.0, -0.02, 4.0], [11.0, 2.98, 12.0])
                                    .all("#base")
                                    .nocull()
                                    .cull(D, Some(D))
                                    .uvs(&[D, U], [5.0, 4.0, 11.0, 12.0])
                                    .uvs(&[N, S], [5.0, 0.0, 11.0, 3.0])
                                    .uvs(&[W, E], [4.0, 0.0, 12.0, 3.0])
                                    .e(),
                                el([7.0, 1.0, 7.0], [9.0, 11.0, 9.0])
                                    .rot(Axis::X, if on { 45.0 } else { -45.0 }, [8.0, 1.0, 8.0], false)
                                    .f(&[U, N, S, W, E], "#lever")
                                    .uv(U, [7.0, 6.0, 9.0, 8.0])
                                    .uvs(&SIDES, [7.0, 6.0, 9.0, 16.0])
                                    .e(),
                            ]
                        },
                    )
                };
                let face = p.g("face");
                let on = if face == "ceiling" { !pw } else { pw };
                let mm = m(self, on);
                one(face_attached(&mm, face, facing, false))
            }
            "tripwire_hook" => {
                let att = p.b("attached");
                let pw = p.b("powered");
                let name = format!("tripwire_hook{}{}", if att { "_attached" } else { "" }, if pw { "_on" } else { "" });
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[("particle", "block/oak_planks"), ("hook", "block/tripwire_hook"), ("wood", "block/oak_planks")],
                    || {
                        let y = if pw { -1.0 } else { 0.0 };
                        vec![
                            el([6.2, 3.8 + y, 7.9], [9.8, 4.6 + y, 11.5]).all("#hook").nocull().e(),
                            el([7.4, 3.8 + y, 9.1], [8.6, 4.6 + y, 13.0])
                                .rot(Axis::X, -45.0, [8.0, 6.0, 14.0], false)
                                .all("#hook")
                                .nocull()
                                .e(),
                            el([6.0, 1.0, 14.0], [10.0, 9.0, 16.0]).all("#wood").e(),
                        ]
                    },
                );
                one(v(&m).y(fy(facing)))
            }
            "tripwire" => {
                let att = p.b("attached");
                let y = if att { 1.5 } else { 1.0 };
                let mut parts = Vec::new();
                let tex = "block/tripwire";
                for (k, rot) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
                    if p.b(k) {
                        let m = self.custom(
                            &format!("block/tripwire_arm{}", if att { "_attached" } else { "" }),
                            Some(false),
                            &[("particle", tex), ("texture", tex)],
                            || {
                                vec![el([7.75, y, 0.0], [8.25, y, 8.0])
                                    .f(&[D, U], "#texture")
                                    .uvs(&[D, U], [0.0, 2.0, 16.0, 0.0])
                                    .r(U, 90)
                                    .r(D, 90)
                                    .e()]
                            },
                        );
                        parts.push(vec![v(&m).y(rot)]);
                    }
                }
                if parts.is_empty() {
                    let m = self.custom(
                        &format!("block/tripwire_ns{}", if att { "_attached" } else { "" }),
                        Some(false),
                        &[("particle", tex), ("texture", tex)],
                        || {
                            vec![el([7.75, y, 0.0], [8.25, y, 16.0])
                                .f(&[D, U], "#texture")
                                .uvs(&[D, U], [0.0, 2.0, 16.0, 0.0])
                                .r(U, 90)
                                .r(D, 90)
                                .e()]
                        },
                    );
                    parts.push(vec![v(&m)]);
                }
                parts
            }
            "chain" => one(match p.g("axis") {
                "x" => v("block/chain").x(90).y(90),
                "z" => v("block/chain").x(90),
                _ => v("block/chain"),
            }),
            "lantern" | "soul_lantern" => {
                let hang = p.b("hanging");
                let m = self.child(
                    &bm(&if hang { format!("{n}_hanging") } else { n.to_string() }),
                    if hang { "block/template_hanging_lantern" } else { "block/template_lantern" },
                    &[("lantern", &bm(n))],
                );
                one(v(&m))
            }
            "end_rod" => {
                let m = self.custom("block/end_rod", Some(false), &[("particle", "block/end_rod"), ("end_rod", "block/end_rod")], || {
                    vec![
                        el([6.0, 0.0, 6.0], [10.0, 1.0, 10.0])
                            .all("#end_rod")
                            .uvs(&[D, U], [2.0, 2.0, 6.0, 6.0])
                            .uvs(&SIDES, [2.0, 6.0, 6.0, 7.0])
                            .e(),
                        el([7.0, 1.0, 7.0], [9.0, 16.0, 9.0])
                            .all("#end_rod")
                            .uv(U, [2.0, 0.0, 4.0, 2.0])
                            .uvs(&SIDES, [0.0, 0.0, 2.0, 15.0])
                            .each(&[D], |f| f.uv = Some([2.0, 0.0, 4.0, 2.0]))
                            .e(),
                    ]
                });
                one(dir6_up(&m, facing))
            }
            "cake" => {
                let bites = p.i("bites").clamp(0, 6);
                let name = if bites == 0 { "cake".to_string() } else { format!("cake_slice{bites}") };
                let x0 = 1.0 + 2.0 * bites as f32;
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[
                        ("particle", "block/cake_side"),
                        ("bottom", "block/cake_bottom"),
                        ("top", "block/cake_top"),
                        ("side", "block/cake_side"),
                        ("inside", "block/cake_inner"),
                    ],
                    || {
                        vec![el([x0, 0.0, 1.0], [15.0, 8.0, 15.0])
                            .f(&[D], "#bottom")
                            .f(&[U], "#top")
                            .f(&[N, S, E], "#side")
                            .f(&[W], if bites == 0 { "#side" } else { "#inside" })
                            .e()]
                    },
                );
                one(v(&m))
            }
            "farmland" | "grass_path" => {
                let (top, side, name) = if n == "farmland" {
                    let moist = p.i("moisture") >= 7;
                    (
                        if moist { "block/farmland_moist" } else { "block/farmland" },
                        "block/dirt",
                        if moist { "farmland_moist" } else { "farmland" },
                    )
                } else {
                    ("block/grass_path_top", "block/grass_path_side", "grass_path")
                };
                let m = self.custom(
                    &bm(name),
                    None,
                    &[("particle", "block/dirt"), ("dirt", "block/dirt"), ("top", top), ("side", side)],
                    || vec![el([0.0, 0.0, 0.0], [16.0, 15.0, 16.0]).f(&[D], "#dirt").f(&[U], "#top").f(&SIDES, "#side").e()],
                );
                if n == "grass_path" {
                    vec![vec![v(&m), v(&m).y(90), v(&m).y(180), v(&m).y(270)]]
                } else {
                    one(v(&m))
                }
            }
            "daylight_detector" => {
                let inv = p.b("inverted");
                let top = if inv { "block/daylight_detector_inverted_top" } else { "block/daylight_detector_top" };
                let m = self.custom(
                    &bm(if inv { "daylight_detector_inverted" } else { "daylight_detector" }),
                    None,
                    &[("particle", top), ("top", top), ("side", "block/daylight_detector_side")],
                    || vec![el([0.0, 0.0, 0.0], [16.0, 6.0, 16.0]).f(&[U], "#top").f(&[D, N, S, W, E], "#side").e()],
                );
                one(v(&m))
            }
            "enchanting_table" => {
                let m = self.custom(
                    "block/enchanting_table",
                    None,
                    &[
                        ("particle", "block/enchanting_table_bottom"),
                        ("bottom", "block/enchanting_table_bottom"),
                        ("top", "block/enchanting_table_top"),
                        ("side", "block/enchanting_table_side"),
                    ],
                    || vec![el([0.0, 0.0, 0.0], [16.0, 12.0, 16.0]).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").e()],
                );
                one(v(&m))
            }
            "end_portal_frame" => {
                let eye = p.b("eye");
                let m = self.custom(
                    &bm(if eye { "end_portal_frame_filled" } else { "end_portal_frame" }),
                    None,
                    &[
                        ("particle", "block/end_portal_frame_side"),
                        ("bottom", "block/end_stone"),
                        ("top", "block/end_portal_frame_top"),
                        ("side", "block/end_portal_frame_side"),
                        ("eye", "block/end_portal_frame_eye"),
                    ],
                    || {
                        let mut v = vec![el([0.0, 0.0, 0.0], [16.0, 13.0, 16.0]).f(&[D], "#bottom").f(&[U], "#top").f(&SIDES, "#side").e()];
                        if eye {
                            v.push(
                                el([4.0, 13.0, 4.0], [12.0, 16.0, 12.0]).f(&[U, N, S, W, E], "#eye").uvs(&SIDES, [4.0, 0.0, 12.0, 3.0]).e(),
                            );
                        }
                        v
                    },
                );
                one(v(&m).y(fy(facing) + 180))
            }
            "end_portal" | "end_gateway" => {
                let m = self.custom(&bm(n), Some(false), &[("particle", "block/obsidian"), ("portal", "entity/end_portal")], || {
                    if n == "end_portal" {
                        vec![el([0.0, 12.0, 0.0], [16.0, 12.0, 16.0]).f(&[U], "#portal").e()]
                    } else {
                        vec![el([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]).all("#portal").e()]
                    }
                });
                one(v(&m))
            }
            "dragon_egg" => {
                let m = self.custom("block/dragon_egg", None, &[("particle", "block/dragon_egg"), ("all", "block/dragon_egg")], || {
                    [
                        (6.0, 15.0, 16.0),
                        (5.0, 14.0, 15.0),
                        (4.0, 13.0, 14.0),
                        (3.0, 11.0, 13.0),
                        (2.0, 8.0, 11.0),
                        (1.0, 3.0, 8.0),
                        (2.0, 1.0, 3.0),
                        (3.0, 0.0, 1.0),
                    ]
                    .iter()
                    .map(|&(a, y0, y1)| el([a, y0, a], [16.0 - a, y1, 16.0 - a]).all("#all").e())
                    .collect()
                });
                one(v(&m))
            }
            "cauldron" => {
                let level = p.i("level").clamp(0, 3);
                let name = if level == 0 {
                    "cauldron".to_string()
                } else if level == 3 {
                    "cauldron_level3".to_string()
                } else {
                    format!("cauldron_level{level}")
                };
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[
                        ("particle", "block/cauldron_side"),
                        ("top", "block/cauldron_top"),
                        ("bottom", "block/cauldron_bottom"),
                        ("side", "block/cauldron_side"),
                        ("inside", "block/cauldron_inner"),
                        ("water", "block/water_still"),
                    ],
                    || {
                        let mut v = vec![
                            el([0.0, 3.0, 0.0], [2.0, 16.0, 16.0])
                                .f(&[D], "#inside")
                                .f(&[U], "#top")
                                .f(&[N, S, W], "#side")
                                .f(&[E], "#side")
                                .e(),
                            el([2.0, 3.0, 2.0], [14.0, 4.0, 14.0]).f(&[D], "#inside").f(&[U], "#inside").e(),
                            el([14.0, 3.0, 0.0], [16.0, 16.0, 16.0])
                                .f(&[D], "#inside")
                                .f(&[U], "#top")
                                .f(&[N, S, E], "#side")
                                .f(&[W], "#side")
                                .e(),
                            el([2.0, 3.0, 0.0], [14.0, 16.0, 2.0]).f(&[U], "#top").f(&[N], "#side").f(&[S], "#side").f(&[D], "#inside").e(),
                            el([2.0, 3.0, 14.0], [14.0, 16.0, 16.0])
                                .f(&[U], "#top")
                                .f(&[S], "#side")
                                .f(&[N], "#side")
                                .f(&[D], "#inside")
                                .e(),
                        ];
                        for (a, b) in [
                            ([0.0, 0.0, 0.0], [4.0, 3.0, 2.0]),
                            ([0.0, 0.0, 2.0], [2.0, 3.0, 4.0]),
                            ([12.0, 0.0, 0.0], [16.0, 3.0, 2.0]),
                            ([14.0, 0.0, 2.0], [16.0, 3.0, 4.0]),
                            ([0.0, 0.0, 14.0], [4.0, 3.0, 16.0]),
                            ([0.0, 0.0, 12.0], [2.0, 3.0, 14.0]),
                            ([12.0, 0.0, 14.0], [16.0, 3.0, 16.0]),
                            ([14.0, 0.0, 12.0], [16.0, 3.0, 14.0]),
                        ] {
                            v.push(el(a, b).f(&[D], "#bottom").f(&SIDES, "#side").e());
                        }
                        if level > 0 {
                            let h = [0.0, 9.0, 12.0, 15.0][level as usize];
                            v.push(el([2.0, h, 2.0], [14.0, h, 14.0]).f(&[U], "#water").tint().e());
                        }
                        v
                    },
                );
                one(v(&m))
            }
            "hopper" => {
                let side = facing != "down";
                let m = self.custom(
                    if side { "block/hopper_side" } else { "block/hopper" },
                    None,
                    &[
                        ("particle", "block/hopper_outside"),
                        ("top", "block/hopper_top"),
                        ("side", "block/hopper_outside"),
                        ("inside", "block/hopper_inside"),
                    ],
                    || {
                        let mut v = vec![
                            el([0.0, 10.0, 0.0], [16.0, 11.0, 16.0]).f(&[D], "#side").f(&[U], "#inside").f(&SIDES, "#side").e(),
                            el([0.0, 11.0, 0.0], [2.0, 16.0, 16.0]).f(&[U], "#top").f(&SIDES, "#side").e(),
                            el([14.0, 11.0, 0.0], [16.0, 16.0, 16.0]).f(&[U], "#top").f(&SIDES, "#side").e(),
                            el([2.0, 11.0, 0.0], [14.0, 16.0, 2.0]).f(&[U], "#top").f(&[N, S], "#side").e(),
                            el([2.0, 11.0, 14.0], [14.0, 16.0, 16.0]).f(&[U], "#top").f(&[N, S], "#side").e(),
                            el([4.0, 4.0, 4.0], [12.0, 10.0, 12.0]).f(&[D], "#side").f(&SIDES, "#side").e(),
                        ];
                        v.push(if side {
                            el([6.0, 4.0, 0.0], [10.0, 8.0, 4.0]).f(&[D, U, N, W, E], "#side").e()
                        } else {
                            el([6.0, 0.0, 6.0], [10.0, 4.0, 10.0]).f(&[D, N, S, W, E], "#side").e()
                        });
                        v
                    },
                );
                one(if side { v(&m).y(fy(facing)) } else { v(&m) })
            }
            "brewing_stand" => {
                let mut parts = vec![vec![v(&self.custom(
                    "block/brewing_stand",
                    None,
                    &[("particle", "block/brewing_stand"), ("base", "block/brewing_stand_base"), ("stand", "block/brewing_stand")],
                    || {
                        vec![
                            el([7.0, 0.0, 7.0], [9.0, 14.0, 9.0])
                                .all("#stand")
                                .uvs(&SIDES, [7.0, 2.0, 9.0, 16.0])
                                .uvs(&[D, U], [7.0, 0.0, 9.0, 2.0])
                                .nocull()
                                .e(),
                            el([9.0, 0.0, 5.0], [15.0, 2.0, 11.0]).all("#base").nocull().cull(D, Some(D)).e(),
                            el([2.0, 0.0, 1.0], [8.0, 2.0, 7.0]).all("#base").nocull().cull(D, Some(D)).e(),
                            el([2.0, 0.0, 9.0], [8.0, 2.0, 15.0]).all("#base").nocull().cull(D, Some(D)).e(),
                        ]
                    },
                ))]];
                for i in 0..3 {
                    let has = p.b(&format!("has_bottle_{i}"));
                    let name = format!("block/brewing_stand_{}{i}", if has { "bottle" } else { "empty" });
                    let m =
                        self.custom(&name, Some(false), &[("particle", "block/brewing_stand"), ("stand", "block/brewing_stand")], || {
                            let (u0, u1) = if has { (0.0, 8.0) } else { (8.0, 16.0) };
                            vec![el([8.0, 0.0, 8.0], [8.0, 16.0, 16.0])
                                .noshade()
                                .f(&[W, E], "#stand")
                                .uv(W, [u1, 0.0, u0, 16.0])
                                .uv(E, [u0, 0.0, u1, 16.0])
                                .e()]
                        });
                    parts.push(vec![v(&m).y([0, 120, 240][i] / 90 * 90)]);
                }
                parts
            }
            "anvil" | "chipped_anvil" | "damaged_anvil" => {
                let top = bm(&format!("{n}_top"));
                let m = self.custom(&bm(n), None, &[("particle", "block/anvil"), ("body", "block/anvil"), ("top", &top)], || {
                    vec![
                        el([2.0, 0.0, 2.0], [14.0, 4.0, 14.0]).all("#body").e(),
                        el([4.0, 4.0, 3.0], [12.0, 5.0, 13.0]).f(&[U, N, S, W, E], "#body").e(),
                        el([6.0, 5.0, 4.0], [10.0, 10.0, 12.0]).f(&SIDES, "#body").e(),
                        el([3.0, 10.0, 0.0], [13.0, 16.0, 16.0]).f(&[U], "#top").f(&[D, N, S, W, E], "#body").e(),
                    ]
                });
                one(v(&m).y(fy(facing) + 180))
            }
            "cocoa" => {
                let a = p.i("age").clamp(0, 2);
                let m = self.custom(
                    &bm(&format!("cocoa_stage{a}")),
                    Some(false),
                    &[("particle", &bm(&format!("cocoa_stage{a}"))), ("cocoa", &bm(&format!("cocoa_stage{a}")))],
                    || {
                        let (w, h, z0) = [(4.0f32, 5.0f32, 11.0f32), (6.0, 7.0, 9.0), (8.0, 9.0, 7.0)][a as usize];
                        let x0 = 8.0 - w / 2.0;
                        let y0 = 12.0 - h;
                        vec![
                            el([x0, y0, z0], [x0 + w, 12.0, 15.0])
                                .all("#cocoa")
                                .uvs(&[D, U], [0.0, 0.0, w, w])
                                .uvs(&SIDES, [16.0 - w - 1.0, 4.0, 15.0, 4.0 + h])
                                .e(),
                            el([8.0, 12.0, 12.0], [8.0, 16.0, 16.0])
                                .f(&[W, E], "#cocoa")
                                .uv(W, [16.0, 0.0, 12.0, 4.0])
                                .uv(E, [12.0, 0.0, 16.0, 4.0])
                                .e(),
                        ]
                    },
                );
                one(v(&m).y(fy(facing) + 180))
            }
            "brown_mushroom_block" | "red_mushroom_block" | "mushroom_stem" => {
                let outside = self.child(&bm(n), "block/template_single_face", &[("texture", &bm(n))]);
                let inside =
                    self.child("block/mushroom_block_inside", "block/template_single_face", &[("texture", "block/mushroom_block_inside")]);
                let mut parts = Vec::new();
                for (k, x, y) in [("north", 0, 0), ("east", 0, 90), ("south", 0, 180), ("west", 0, 270), ("up", 270, 0), ("down", 90, 0)] {
                    let m = if p.b(k) { &outside } else { &inside };
                    parts.push(vec![v(m).x(x).y(y).lock_if(x != 0 || y != 0)]);
                }
                parts
            }
            "slime_block" | "honey_block" => {
                let (outer, inner, m0) = if n == "slime_block" {
                    ("block/slime_block", "block/slime_block", 3.0)
                } else {
                    ("block/honey_block_top", "block/honey_block_bottom", 1.0)
                };
                let m = self.custom(
                    &bm(n),
                    None,
                    &[
                        ("particle", outer),
                        ("outer", outer),
                        ("inner", inner),
                        ("side", if n == "slime_block" { "block/slime_block" } else { "block/honey_block_side" }),
                    ],
                    || {
                        vec![
                            el([m0, m0, m0], [16.0 - m0, 16.0 - m0, 16.0 - m0]).all("#inner").e(),
                            el([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]).f(&[D, U], "#outer").f(&SIDES, "#side").e(),
                        ]
                    },
                );
                one(v(&m))
            }
            "beacon" => {
                let m = self.custom(
                    "block/beacon",
                    None,
                    &[("particle", "block/glass"), ("glass", "block/glass"), ("obsidian", "block/obsidian"), ("beacon", "block/beacon")],
                    || {
                        vec![
                            el([0.0, 0.0, 0.0], [16.0, 16.0, 16.0]).all("#glass").e(),
                            el([2.0, 0.1, 2.0], [14.0, 3.0, 14.0]).all("#obsidian").nocull().e(),
                            el([3.0, 3.0, 3.0], [13.0, 14.0, 13.0]).all("#beacon").e(),
                        ]
                    },
                );
                one(v(&m))
            }
            "spawner" => one(v(&self.cube_all(n, "block/spawner"))),
            "conduit" => one(v(&self.custom("block/conduit", None, &[("particle", "block/conduit"), ("t", "block/conduit")], || {
                vec![el([5.0, 5.0, 5.0], [11.0, 11.0, 11.0]).all("#t").e()]
            }))),
            "chorus_plant" => {
                let core =
                    self.custom("block/chorus_plant", None, &[("particle", "block/chorus_plant"), ("t", "block/chorus_plant")], || {
                        vec![el([4.0, 4.0, 4.0], [12.0, 12.0, 12.0]).all("#t").e()]
                    });
                let side = self.custom(
                    "block/chorus_plant_side",
                    None,
                    &[("particle", "block/chorus_plant"), ("t", "block/chorus_plant")],
                    || vec![el([4.0, 4.0, 0.0], [12.0, 12.0, 4.0]).f(&[D, U, N, W, E], "#t").e()],
                );
                let mut parts = vec![vec![v(&core)]];
                for (k, x, y) in [("north", 0, 0), ("east", 0, 90), ("south", 0, 180), ("west", 0, 270), ("up", 270, 0), ("down", 90, 0)] {
                    if p.b(k) {
                        parts.push(vec![v(&side).x(x).y(y).lock_if(x != 0 || y != 0)]);
                    }
                }
                parts
            }
            "chorus_flower" => {
                let dead = p.i("age") >= 5;
                let t = if dead { "block/chorus_flower_dead" } else { "block/chorus_flower" };
                let m = self.custom(
                    &bm(if dead { "chorus_flower_dead" } else { "chorus_flower" }),
                    None,
                    &[("particle", t), ("t", t), ("bottom", "block/chorus_plant")],
                    || {
                        vec![
                            el([2.0, 14.0, 2.0], [14.0, 16.0, 14.0]).f(&[U, N, S, W, E], "#t").e(),
                            el([0.0, 2.0, 2.0], [2.0, 14.0, 14.0]).f(&[D, U, N, S, W], "#t").e(),
                            el([2.0, 2.0, 0.0], [14.0, 14.0, 2.0]).f(&[D, U, N, W, E], "#t").e(),
                            el([2.0, 2.0, 14.0], [14.0, 14.0, 16.0]).f(&[D, U, S, W, E], "#t").e(),
                            el([14.0, 2.0, 2.0], [16.0, 14.0, 14.0]).f(&[D, U, N, S, E], "#t").e(),
                            el([2.0, 0.0, 2.0], [14.0, 14.0, 14.0]).f(&[D], "#bottom").f(&SIDES, "#bottom").e(),
                        ]
                    },
                );
                one(v(&m))
            }
            "bamboo" => return Some(self.bamboo(p)),
            "potted_bamboo" | "flower_pot" => {
                if n == "flower_pot" {
                    one(v("block/flower_pot"))
                } else {
                    let m = self.custom(
                        "block/potted_bamboo",
                        Some(false),
                        &[
                            ("particle", "block/flower_pot"),
                            ("flowerpot", "block/flower_pot"),
                            ("dirt", "block/dirt"),
                            ("bamboo", "block/bamboo_stalk"),
                            ("leaf", "block/bamboo_singleleaf"),
                        ],
                        || {
                            let mut v: Vec<ElementDef> = self_pot();
                            v.push(
                                el([7.0, 4.0, 7.0], [9.0, 16.0, 9.0])
                                    .all("#bamboo")
                                    .uvs(&SIDES, [13.0, 0.0, 15.0, 12.0])
                                    .uvs(&[D, U], [13.0, 0.0, 15.0, 2.0])
                                    .nocull()
                                    .e(),
                            );
                            v.push(
                                el([0.0, 2.0, 8.0], [16.0, 18.0, 8.0])
                                    .noshade()
                                    .f(&[N, S], "#leaf")
                                    .uvs(&[N, S], [0.0, 0.0, 16.0, 16.0])
                                    .e(),
                            );
                            v
                        },
                    );
                    one(v(&m))
                }
            }
            n if n.starts_with("potted_") => {
                let plant = &n["potted_".len()..];
                if plant == "cactus" {
                    let m = self.custom(
                        "block/potted_cactus",
                        Some(false),
                        &[
                            ("particle", "block/flower_pot"),
                            ("flowerpot", "block/flower_pot"),
                            ("dirt", "block/dirt"),
                            ("cactus", "block/cactus_side"),
                            ("cactus_top", "block/cactus_top"),
                        ],
                        || {
                            let mut v = self_pot();
                            v.push(
                                el([6.0, 5.0, 6.0], [10.0, 16.0, 10.0])
                                    .f(&SIDES, "#cactus")
                                    .f(&[U], "#cactus_top")
                                    .uvs(&SIDES, [6.0, 0.0, 10.0, 11.0])
                                    .uv(U, [6.0, 6.0, 10.0, 10.0])
                                    .e(),
                            );
                            v
                        },
                    );
                    one(v(&m))
                } else {
                    let tex = if plant == "bamboo" { "block/bamboo_stage0".to_string() } else { bm(plant) };
                    let tinted = plant == "fern";
                    one(v(&self.child(
                        &bm(n),
                        if tinted { "block/tinted_flower_pot_cross" } else { "block/flower_pot_cross" },
                        &[("plant", &tex)],
                    )))
                }
            }
            n if n.ends_with("_coral_wall_fan") || n.ends_with("_coral_fan") => {
                let wall = n.ends_with("_wall_fan");
                let tex = bm(&n.replace("_wall_fan", "_fan"));
                let tpl = if wall { "block/coral_wall_fan" } else { "block/coral_fan" };
                self.custom(tpl, Some(false), &[("particle", "#fan")], || {
                    let up = |b: Eb| b.noshade().f(&[D, U], "#fan").uv(U, [0.0, 0.0, 16.0, 8.0]).uv(D, [0.0, 8.0, 16.0, 0.0]);
                    if wall {
                        vec![
                            up(el([0.0, 8.0, 8.0], [16.0, 8.0, 16.0]).rot(Axis::X, -22.5, [8.0, 8.0, 16.0], true)).e(),
                            up(el([0.0, 8.0, 0.0], [16.0, 8.0, 8.0]).rot(Axis::X, 22.5, [8.0, 8.0, 16.0], true)).e(),
                        ]
                    } else {
                        vec![
                            up(el([8.0, 0.0, 0.0], [16.0, 0.0, 16.0]).rot(Axis::Z, 22.5, [8.0, 0.0, 8.0], true)).r(U, 90).r(D, 90).e(),
                            up(el([0.0, 0.0, 0.0], [8.0, 0.0, 16.0]).rot(Axis::Z, -22.5, [8.0, 0.0, 8.0], true)).r(U, 270).r(D, 270).e(),
                            up(el([0.0, 0.0, 8.0], [16.0, 0.0, 16.0]).rot(Axis::X, 22.5, [8.0, 0.0, 8.0], true)).e(),
                            up(el([0.0, 0.0, 0.0], [16.0, 0.0, 8.0]).rot(Axis::X, -22.5, [8.0, 0.0, 8.0], true)).r(U, 180).r(D, 180).e(),
                        ]
                    }
                });
                let m = self.child(&bm(n), tpl, &[("fan", &tex)]);
                one(if wall { v(&m).y(fy(facing)) } else { v(&m) })
            }
            "sea_pickle" | "turtle_egg" => {
                let (count, tex, name) = if n == "sea_pickle" {
                    let c = p.i("pickles").clamp(1, 4);
                    let dead = !p.b("waterlogged");
                    (c, "block/sea_pickle", format!("{}{c}_sea_pickle{}", if dead { "dead_" } else { "" }, ""))
                } else {
                    let c = p.i("eggs").clamp(1, 4);
                    let h = p.i("hatch");
                    let t = match h {
                        1 => "block/turtle_egg_slightly_cracked",
                        2 => "block/turtle_egg_very_cracked",
                        _ => "block/turtle_egg",
                    };
                    (c, t, format!("turtle_egg_{c}_{h}"))
                };
                let pickle = n == "sea_pickle";
                let m = self.custom(&bm(&name), None, &[("particle", tex), ("t", tex)], || {
                    let spots = [(6.0, 6.0), (2.0, 2.0), (9.0, 8.0), (3.0, 10.0)];
                    let (w, h) = if pickle { (4.0, 6.0) } else { (4.0, 7.0) };
                    spots[..count as usize]
                        .iter()
                        .enumerate()
                        .map(|(i, &(x, z))| {
                            let hh = if i == 0 { h } else { h - 1.0 - i as f32 * 0.5 };
                            el([x, 0.0, z], [x + w, hh, z + w])
                                .all("#t")
                                .uvs(&[D, U], [0.0, 0.0, w, w])
                                .uvs(&SIDES, [0.0, 16.0 - hh, w, 16.0])
                                .e()
                        })
                        .collect()
                });
                one(v(&m))
            }
            "scaffolding" => {
                let bottom = p.b("bottom");
                let name = if bottom { "scaffolding_unstable" } else { "scaffolding_stable" };
                let m = self.custom(
                    &bm(name),
                    None,
                    &[
                        ("particle", "block/scaffolding_top"),
                        ("top", "block/scaffolding_top"),
                        ("side", "block/scaffolding_side"),
                        ("bottom", "block/scaffolding_bottom"),
                    ],
                    || {
                        let mut v = vec![el([0.0, 15.99, 0.0], [16.0, 16.0, 16.0]).f(&[U], "#top").f(&[D], "#bottom").e()];
                        for (x, z) in [(0.0, 0.0), (14.0, 0.0), (0.0, 14.0), (14.0, 14.0)] {
                            v.push(el([x, 0.0, z], [x + 2.0, 16.0, z + 2.0]).f(&SIDES, "#side").uvs(&SIDES, [0.0, 0.0, 2.0, 16.0]).e());
                        }
                        for (a, b) in [
                            ([0.0, 14.0, 2.0], [2.0, 16.0, 14.0]),
                            ([14.0, 14.0, 2.0], [16.0, 16.0, 14.0]),
                            ([2.0, 14.0, 0.0], [14.0, 16.0, 2.0]),
                            ([2.0, 14.0, 14.0], [14.0, 16.0, 16.0]),
                        ] {
                            v.push(el(a, b).f(&SIDES, "#side").e());
                        }
                        if bottom {
                            for (a, b) in [
                                ([0.0, 0.0, 2.0], [2.0, 2.0, 14.0]),
                                ([14.0, 0.0, 2.0], [16.0, 2.0, 14.0]),
                                ([2.0, 0.0, 0.0], [14.0, 2.0, 2.0]),
                                ([2.0, 0.0, 14.0], [14.0, 2.0, 16.0]),
                            ] {
                                v.push(el(a, b).f(&SIDES, "#side").f(&[U, D], "#side").e());
                            }
                        }
                        v
                    },
                );
                one(v(&m))
            }
            "composter" => {
                let level = p.i("level").clamp(0, 8);
                let mut parts = vec![vec![v(&self.custom(
                    "block/composter",
                    None,
                    &[
                        ("particle", "block/composter_side"),
                        ("top", "block/composter_top"),
                        ("bottom", "block/composter_bottom"),
                        ("side", "block/composter_side"),
                        ("inside", "block/composter_bottom"),
                    ],
                    || {
                        vec![
                            el([0.0, 0.0, 0.0], [16.0, 2.0, 16.0]).f(&[D], "#bottom").f(&[U], "#inside").f(&SIDES, "#side").e(),
                            el([0.0, 0.0, 0.0], [2.0, 16.0, 16.0]).f(&[U], "#top").f(&SIDES, "#side").e(),
                            el([14.0, 0.0, 0.0], [16.0, 16.0, 16.0]).f(&[U], "#top").f(&SIDES, "#side").e(),
                            el([2.0, 0.0, 0.0], [14.0, 16.0, 2.0]).f(&[U], "#top").f(&[N, S], "#side").e(),
                            el([2.0, 0.0, 14.0], [14.0, 16.0, 16.0]).f(&[U], "#top").f(&[N, S], "#side").e(),
                        ]
                    },
                ))]];
                if level > 0 {
                    let ready = level == 8;
                    let h = if ready { 15.0 } else { 1.0 + 2.0 * level as f32 };
                    let t = if ready { "block/composter_ready" } else { "block/composter_compost" };
                    let m = self.custom(
                        &format!("block/composter_contents{}", if ready { "_ready".to_string() } else { level.to_string() }),
                        None,
                        &[("particle", t), ("c", t)],
                        || vec![el([2.0, 0.0, 2.0], [14.0, h, 14.0]).f(&[U], "#c").e()],
                    );
                    parts.push(vec![v(&m)]);
                }
                parts
            }
            "stonecutter" => {
                let m = self.custom(
                    "block/stonecutter",
                    None,
                    &[
                        ("particle", "block/stonecutter_bottom"),
                        ("bottom", "block/stonecutter_bottom"),
                        ("top", "block/stonecutter_top"),
                        ("side", "block/stonecutter_side"),
                        ("saw", "block/stonecutter_saw"),
                    ],
                    || {
                        vec![
                            el([0.0, 0.0, 0.0], [16.0, 9.0, 16.0])
                                .f(&[D], "#bottom")
                                .f(&[U], "#top")
                                .f(&SIDES, "#side")
                                .uvs(&SIDES, [0.0, 7.0, 16.0, 16.0])
                                .e(),
                            el([1.0, 9.0, 8.0], [15.0, 16.0, 8.0]).f(&[N, S], "#saw").uvs(&[N, S], [1.0, 9.0, 15.0, 16.0]).e(),
                        ]
                    },
                );
                one(v(&m).y(fy(facing)))
            }
            "grindstone" => {
                let m = self.custom(
                    "block/grindstone",
                    None,
                    &[
                        ("particle", "block/grindstone_side"),
                        ("round", "block/grindstone_round"),
                        ("side", "block/grindstone_side"),
                        ("pivot", "block/grindstone_pivot"),
                        ("leg", "block/dark_oak_log"),
                    ],
                    || {
                        vec![
                            el([4.0, 4.0, 2.0], [12.0, 16.0, 14.0]).f(&[D, U, N, S], "#round").f(&[W, E], "#side").e(),
                            el([2.0, 7.0, 5.0], [4.0, 13.0, 11.0]).all("#pivot").nocull().e(),
                            el([12.0, 7.0, 5.0], [14.0, 13.0, 11.0]).all("#pivot").nocull().e(),
                            el([2.0, 0.0, 6.0], [4.0, 7.0, 10.0]).all("#leg").e(),
                            el([12.0, 0.0, 6.0], [14.0, 7.0, 10.0]).all("#leg").e(),
                        ]
                    },
                );
                one(face_attached(&m, p.g("face"), facing, false))
            }
            "lectern" => {
                let m = self.custom(
                    "block/lectern",
                    None,
                    &[
                        ("particle", "block/lectern_sides"),
                        ("base", "block/lectern_base"),
                        ("front", "block/lectern_front"),
                        ("sides", "block/lectern_sides"),
                        ("top", "block/lectern_top"),
                        ("bottom", "block/oak_planks"),
                    ],
                    || {
                        vec![
                            el([0.0, 0.0, 0.0], [16.0, 2.0, 16.0]).f(&[D], "#bottom").f(&[U], "#base").f(&SIDES, "#base").e(),
                            el([4.0, 2.0, 4.0], [12.0, 15.0, 12.0]).f(&[N, S], "#front").f(&[W, E], "#sides").e(),
                            el([0.0, 12.0, 3.0], [16.0, 16.0, 13.0])
                                .rot(Axis::X, -22.5, [8.0, 14.0, 8.0], false)
                                .f(&[U], "#top")
                                .f(&[D, N, S, W, E], "#sides")
                                .nocull()
                                .e(),
                        ]
                    },
                );
                one(v(&m).y(fy(facing) + 180))
            }
            "bell" => {
                let att = p.g("attachment");
                let name = format!("bell_{att}");
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[
                        ("particle", "block/bell_bottom"),
                        ("bar", "block/bell_bottom"),
                        ("post", "block/bell_side"),
                        ("top", "block/bell_top"),
                        ("body", "entity/bell/bell_body"),
                    ],
                    || {
                        let mut v = vec![
                            boxuv(el([5.0, 6.0, 5.0], [11.0, 13.0, 11.0]), "#body", 32.0, 32.0, 0.0, 0.0, 6.0, 7.0, 6.0, false)
                                .nocull()
                                .e(),
                            boxuv(el([4.0, 4.0, 4.0], [12.0, 6.0, 12.0]), "#body", 32.0, 32.0, 0.0, 13.0, 8.0, 2.0, 8.0, false)
                                .nocull()
                                .e(),
                        ];
                        match att {
                            "floor" => {
                                v.push(el([2.0, 0.0, 6.0], [4.0, 16.0, 10.0]).all("#post").f(&[U], "#top").e());
                                v.push(el([12.0, 0.0, 6.0], [14.0, 16.0, 10.0]).all("#post").f(&[U], "#top").e());
                                v.push(el([4.0, 12.0, 7.0], [12.0, 14.0, 9.0]).all("#bar").nocull().e());
                            }
                            "ceiling" => v.push(el([7.0, 13.0, 7.0], [9.0, 16.0, 9.0]).all("#bar").e()),
                            "single_wall" => v.push(el([7.0, 13.0, 3.0], [9.0, 15.0, 16.0]).all("#bar").e()),
                            _ => v.push(el([7.0, 13.0, 0.0], [9.0, 15.0, 16.0]).all("#bar").e()),
                        }
                        v
                    },
                );
                let y = if att == "floor" { fy(facing) + 90 } else { fy(facing) + 180 };
                one(v(&m).y(y))
            }
            "campfire" | "soul_campfire" => {
                let lit = p.b("lit");
                let fire = if n == "campfire" { "block/campfire_fire" } else { "block/soul_campfire_fire" };
                let lit_log = if n == "campfire" { "block/campfire_log_lit" } else { "block/soul_campfire_log_lit" };
                let name = if lit { n.to_string() } else { "campfire_off".to_string() };
                let m = self.custom(
                    &bm(&name),
                    None,
                    &[
                        ("particle", "block/campfire_log"),
                        ("log", "block/campfire_log"),
                        ("lit_log", if lit { lit_log } else { "block/campfire_log" }),
                        ("fire", fire),
                    ],
                    || {
                        let mut v = vec![
                            el([1.0, 0.0, 0.0], [5.0, 4.0, 16.0])
                                .all("#log")
                                .uvs(&[D, U], [0.0, 0.0, 16.0, 4.0])
                                .r(U, 90)
                                .r(D, 90)
                                .uvs(&[W, E], [0.0, 4.0, 16.0, 8.0])
                                .uvs(&[N, S], [0.0, 0.0, 4.0, 4.0])
                                .e(),
                            el([11.0, 0.0, 0.0], [15.0, 4.0, 16.0])
                                .all("#log")
                                .uvs(&[D, U], [0.0, 0.0, 16.0, 4.0])
                                .r(U, 90)
                                .r(D, 90)
                                .uvs(&[W, E], [0.0, 4.0, 16.0, 8.0])
                                .uvs(&[N, S], [0.0, 0.0, 4.0, 4.0])
                                .e(),
                            el([0.0, 3.0, 11.0], [16.0, 7.0, 15.0])
                                .all("#log")
                                .uvs(&[D, U, N, S], [0.0, 4.0, 16.0, 8.0])
                                .uvs(&[W, E], [0.0, 0.0, 4.0, 4.0])
                                .nocull()
                                .e(),
                            el([0.0, 3.0, 1.0], [16.0, 7.0, 5.0])
                                .all("#log")
                                .uvs(&[D, U, N, S], [0.0, 4.0, 16.0, 8.0])
                                .uvs(&[W, E], [0.0, 0.0, 4.0, 4.0])
                                .nocull()
                                .e(),
                            el([5.0, 0.0, 0.0], [11.0, 1.0, 16.0])
                                .f(&[U, N, S], "#lit_log")
                                .uvs(&[U], [0.0, 8.0, 16.0, 14.0])
                                .r(U, 90)
                                .uvs(&[N, S], [0.0, 15.0, 6.0, 16.0])
                                .e(),
                        ];
                        if lit {
                            v.push(
                                el([0.8, 1.0, 8.0], [15.2, 17.0, 8.0])
                                    .noshade()
                                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                                    .f(&[N, S], "#fire")
                                    .uvs(&[N, S], [0.0, 0.0, 16.0, 16.0])
                                    .e(),
                            );
                            v.push(
                                el([8.0, 1.0, 0.8], [8.0, 17.0, 15.2])
                                    .noshade()
                                    .rot(Axis::Y, 45.0, [8.0, 8.0, 8.0], true)
                                    .f(&[W, E], "#fire")
                                    .uvs(&[W, E], [0.0, 0.0, 16.0, 16.0])
                                    .e(),
                            );
                        }
                        v
                    },
                );
                one(v(&m).y(fy(facing) + 180))
            }
            "chest" | "trapped_chest" | "ender_chest" => {
                let tex = match n {
                    "chest" => "entity/chest/normal",
                    "trapped_chest" => "entity/chest/trapped",
                    _ => "entity/chest/ender",
                };
                let typ = p.g("type");
                let (x0, x1) = match typ {
                    "left" => (1.0, 16.0),
                    "right" => (0.0, 15.0),
                    _ => (1.0, 15.0),
                };
                let particle = if n == "ender_chest" { "block/obsidian" } else { "block/oak_planks" };
                let name = format!("{n}_{}", if typ.is_empty() { "single" } else { typ });
                let m = self.custom(&bm(&name), None, &[("particle", particle), ("t", tex)], || {
                    vec![
                        boxuv(el([x0, 0.0, 1.0], [x1, 10.0, 15.0]), "#t", 64.0, 64.0, 0.0, 19.0, 14.0, 10.0, 14.0, true)
                            .nocull()
                            .cull(D, Some(D))
                            .e(),
                        boxuv(el([x0, 10.0, 1.0], [x1, 14.0, 15.0]), "#t", 64.0, 64.0, 0.0, 0.0, 14.0, 5.0, 14.0, true).nocull().e(),
                        boxuv(el([7.0, 7.0, 15.0], [9.0, 11.0, 16.0]), "#t", 64.0, 64.0, 0.0, 0.0, 2.0, 4.0, 1.0, true).nocull().e(),
                    ]
                });
                one(v(&m).y(fy(facing) + 180))
            }
            _ => return None,
        })
    }

    fn redstone(&mut self, p: &P) -> Vec<Part> {
        let c = |k: &str| matches!(p.g(k), "side" | "up");
        let none = |k: &str| p.g(k) == "none";
        let (no, ea, so, we) = (c("north"), c("east"), c("south"), c("west"));
        let all_none = none("north") && none("east") && none("south") && none("west");
        let mut parts = Vec::new();
        if all_none || (ea && no) || (ea && so) || (so && we) || (no && we) {
            parts.push(vec![v("block/redstone_dust_dot")]);
        }
        let only = |k: &str| ["north", "east", "south", "west"].iter().all(|d| if *d == k { c(d) } else { none(d) });
        if no || only("south") {
            parts.push(vec![v("block/redstone_dust_side0")]);
        }
        if so || only("north") {
            parts.push(vec![v("block/redstone_dust_side_alt0")]);
        }
        if ea || only("west") {
            parts.push(vec![v("block/redstone_dust_side_alt1").y(270)]);
        }
        if we || only("east") {
            parts.push(vec![v("block/redstone_dust_side1").y(270)]);
        }
        for (k, y) in [("north", 0), ("east", 90), ("south", 180), ("west", 270)] {
            if p.g(k) == "up" {
                parts.push(vec![v("block/redstone_dust_up").y(y)]);
            }
        }
        parts
    }

    fn diode(&mut self, n: &str, p: &P) -> Vec<Part> {
        let on = p.b("powered");
        let tex_top = if on { bm(&format!("{n}_on")) } else { bm(n) };
        let torch = if on { "block/redstone_torch" } else { "block/redstone_torch_off" };
        let torch_el = |x: f32, z: f32, h: f32| {
            el([x, 2.0, z], [x + 2.0, h, z + 2.0])
                .f(&[D, U, N, S, W, E], "#torch")
                .uv(D, [7.0, 13.0, 9.0, 15.0])
                .uv(U, [7.0, 6.0, 9.0, 8.0])
                .uvs(&SIDES, [7.0, 6.0, 9.0, 6.0 + h - 2.0])
                .nocull()
                .e()
        };
        let base = || el([0.0, 0.0, 0.0], [16.0, 2.0, 16.0]).f(&[D], "#slab").f(&[U], "#top").f(&SIDES, "#slab").e();
        let m = if n == "repeater" {
            let delay = p.i("delay").clamp(1, 4);
            let locked = p.b("locked");
            let name = format!("repeater_{delay}tick{}{}", if on { "_on" } else { "" }, if locked { "_locked" } else { "" });
            self.custom(
                &bm(&name),
                Some(false),
                &[("particle", &tex_top), ("slab", "block/smooth_stone"), ("top", &tex_top), ("torch", torch), ("lock", "block/bedrock")],
                || {
                    let z = 6.0 + 2.0 * (delay - 1) as f32;
                    let mut v = vec![base(), torch_el(7.0, 2.0, 7.0)];
                    if locked {
                        v.push(el([2.0, 2.0, z], [14.0, 4.0, z + 2.0]).all("#lock").nocull().e());
                    } else {
                        v.push(torch_el(7.0, z, 7.0));
                    }
                    v
                },
            )
        } else {
            let sub = p.g("mode") == "subtract";
            let name = format!("comparator{}{}", if on { "_on" } else { "" }, if sub { "_subtract" } else { "" });
            let front = if sub { "block/redstone_torch" } else { "block/redstone_torch_off" };
            self.custom(
                &bm(&name),
                Some(false),
                &[("particle", &tex_top), ("slab", "block/smooth_stone"), ("top", &tex_top), ("torch", torch), ("front", front)],
                || {
                    let mut v = vec![base(), torch_el(4.0, 11.0, 7.0), torch_el(10.0, 11.0, 7.0)];
                    let mut f = torch_el(7.0, 2.0, 5.0);
                    for (_, fc) in f.faces.iter_mut() {
                        fc.texture = "#front".into();
                    }
                    v.push(f);
                    v
                },
            )
        };
        one(v(&m).y(fy(p.g("facing")) + 180))
    }

    fn bamboo(&mut self, p: &P) -> Vec<Part> {
        let age = p.i("age").clamp(0, 1);
        let stalk: Part = (1..=4)
            .map(|i| {
                let name = format!("block/bamboo{i}_age{age}");
                let m = self.custom(&name, None, &[("particle", "block/bamboo_stalk"), ("all", "block/bamboo_stalk")], || {
                    let (a, w) = if age == 0 { (7.0, 2.0) } else { (6.5, 3.0) };
                    let u = [0.0, 3.0, 6.0, 9.0][i - 1];
                    vec![el([a, 0.0, a], [a + w, 16.0, a + w])
                        .all("#all")
                        .uv(D, [13.0, 4.0, 13.0 + w, 4.0 + w])
                        .uv(U, [13.0, 0.0, 13.0 + w, w])
                        .uvs(&SIDES, [u, 0.0, u + w, 16.0])
                        .e()]
                });
                v(&m)
            })
            .collect();
        let mut parts = vec![stalk];
        let leaves = p.g("leaves");
        if leaves == "small" || leaves == "large" {
            let t = format!("block/bamboo_{leaves}_leaves");
            let m = self.custom(&format!("block/bamboo_{leaves}_leaves"), Some(false), &[("particle", &t), ("texture", &t)], || {
                vec![
                    el([0.0, 0.0, 8.0], [16.0, 16.0, 8.0]).noshade().f(&[N, S], "#texture").uv(N, fl16()).uv(S, [16.0, 0.0, 0.0, 16.0]).e(),
                    el([8.0, 0.0, 0.0], [8.0, 16.0, 16.0]).noshade().f(&[W, E], "#texture").uv(W, fl16()).uv(E, [16.0, 0.0, 0.0, 16.0]).e(),
                ]
            });
            parts.push(vec![v(&m)]);
        }
        parts
    }

    fn sign(&mut self, n: &str, p: &P) -> Vec<Part> {
        let wall = n.ends_with("_wall_sign");
        let wood = n.trim_end_matches("_wall_sign").trim_end_matches("_sign");
        let tex = format!("entity/signs/{wood}");
        let particle = bm(&format!("{wood}_planks"));
        let s = 2.0 / 3.0;
        if wall {
            let m = self.custom(&bm(n), Some(false), &[("particle", &particle), ("t", &tex)], || {
                vec![boxuv(el([0.0, 4.33, 0.0], [16.0, 12.33, 2.0 * s]), "#t", 64.0, 32.0, 0.0, 0.0, 24.0, 12.0, 2.0, false)
                    .nocull()
                    .each(&[S], |f| f.uv = Some([0.5, 1.0, 6.5, 7.0]))
                    .e()]
            });
            return one(v(&m).y(fy(p.g("facing")) + 180));
        }
        let r = p.i("rotation").clamp(0, 15);
        let (y, a) = ((r / 4) * 90, (r % 4) as f32 * 22.5);
        let name = format!("block/{n}_r{}", r % 4);
        let m = self.custom(&name, Some(false), &[("particle", &particle), ("t", &tex)], || {
            let rot = |b: Eb| if a != 0.0 { b.rot(Axis::Y, -a, [8.0, 8.0, 8.0], false) } else { b };
            vec![
                rot(boxuv(el([0.0, 9.33, 8.0 - s], [16.0, 17.33, 8.0 + s]), "#t", 64.0, 32.0, 0.0, 0.0, 24.0, 12.0, 2.0, false))
                    .nocull()
                    .e(),
                rot(boxuv(el([8.0 - s, 0.0, 8.0 - s], [8.0 + s, 9.33, 8.0 + s]), "#t", 64.0, 32.0, 0.0, 14.0, 2.0, 14.0, 2.0, false))
                    .nocull()
                    .e(),
            ]
        });
        // Face avant de la boîte = nord ; rotation 0 = texte vers le sud.
        one(v(&m).y(y + 180))
    }

    fn banner(&mut self, n: &str, p: &P) -> Vec<Part> {
        let wall = n.ends_with("_wall_banner");
        let color = n.trim_end_matches("_wall_banner").trim_end_matches("_banner");
        let wool = bm(&format!("{color}_wool"));
        let tex: [(&str, &str); 3] = [("particle", "block/oak_planks"), ("flag", &wool), ("pole", "entity/banner_base")];
        if wall {
            let m = self.custom(&bm(n), Some(false), &tex, || {
                vec![
                    el([1.33, -11.33, 0.67], [14.67, 15.33, 1.33]).f(&[N, S], "#flag").f(&[W, E, D], "#flag").nocull().e(),
                    boxuv(el([1.33, 15.33, 0.0], [14.67, 16.67, 1.33]), "#pole", 64.0, 64.0, 0.0, 42.0, 20.0, 2.0, 2.0, false).nocull().e(),
                ]
            });
            return one(v(&m).y(fy(p.g("facing")) + 180));
        }
        let r = p.i("rotation").clamp(0, 15);
        let (y, a) = ((r / 4) * 90, (r % 4) as f32 * 22.5);
        let m = self.custom(&format!("block/{n}_r{}", r % 4), Some(false), &tex, || {
            let rot = |b: Eb| if a != 0.0 { b.rot(Axis::Y, -a, [8.0, 8.0, 8.0], false) } else { b };
            vec![
                rot(boxuv(el([7.33, 0.0, 7.33], [8.67, 28.0, 8.67]), "#pole", 64.0, 64.0, 44.0, 0.0, 2.0, 42.0, 2.0, false))
                    .nocull()
                    .cull(D, Some(D))
                    .e(),
                rot(boxuv(el([1.33, 28.0, 7.33], [14.67, 29.33, 8.67]), "#pole", 64.0, 64.0, 0.0, 42.0, 20.0, 2.0, 2.0, false))
                    .nocull()
                    .e(),
                rot(el([1.33, 1.33, 8.67], [14.67, 28.0, 9.33]).all("#flag")).nocull().e(),
            ]
        });
        one(v(&m).y(y))
    }

    fn bed(&mut self, n: &str, p: &P) -> Vec<Part> {
        let color = n.trim_end_matches("_bed");
        let tex = format!("entity/bed/{color}");
        let head = p.g("part") == "head";
        let wool = bm(&format!("{color}_wool"));
        let m = self.custom(&bm(&format!("{n}_{}", if head { "head" } else { "foot" })), None, &[("particle", &wool), ("t", &tex)], || {
            let sx = 16.0 / 64.0;
            let (v0, lz) = if head { (6.0, 0.0) } else { (28.0, 13.0) };
            let mut v = vec![el([0.0, 3.0, 0.0], [16.0, 9.0, 16.0])
                .f(&[U, D], "#t")
                .f(&SIDES, "#t")
                .uv(U, [6.0 * sx, v0 * sx, 22.0 * sx, (v0 + 16.0) * sx])
                .uv(D, [28.0 * sx, v0 * sx, 44.0 * sx, (v0 + 16.0) * sx])
                .uvs(&[W, E], [0.0, v0 * sx, 6.0 * sx, (v0 + 16.0) * sx])
                .r(W, 90)
                .r(E, 270)
                .uvs(&[N, S], [6.0 * sx, (v0 - 6.0) * sx, 22.0 * sx, v0 * sx])
                .cull(U, None)
                .e()];
            for x in [0.0, 13.0] {
                v.push(el([x, 0.0, lz], [x + 3.0, 3.0, lz + 3.0]).all("#t").uvs(&ALL, [50.0 * sx, 3.0 * sx, 53.0 * sx, 6.0 * sx]).e());
            }
            v
        });
        one(v(&m).y(fy(p.g("facing"))))
    }

    fn skull(&mut self, n: &str, p: &P) -> Vec<Part> {
        let wall = n.contains("_wall_");
        let kind = n.replace("_wall_skull", "").replace("_wall_head", "").replace("_skull", "").replace("_head", "");
        let (tex, tw, th, u, vv) = match kind.as_str() {
            "skeleton" => ("entity/skeleton/skeleton", 64.0, 32.0, 0.0, 0.0),
            "wither_skeleton" => ("entity/skeleton/wither_skeleton", 64.0, 32.0, 0.0, 0.0),
            "zombie" => ("entity/zombie/zombie", 64.0, 64.0, 0.0, 0.0),
            "creeper" => ("entity/creeper/creeper", 64.0, 32.0, 0.0, 0.0),
            "dragon" => ("entity/enderdragon/dragon", 256.0, 256.0, 112.0, 30.0),
            _ => ("entity/steve", 64.0, 64.0, 0.0, 0.0),
        };
        let size = if kind == "dragon" { 16.0 } else { 8.0 };
        let mk = |b: Eb| boxuv(b, "#t", tw, th, u, vv, size, size, size, false).nocull();
        if wall {
            let m = self.custom(&bm(n), None, &[("particle", "block/soul_sand"), ("t", tex)], || {
                vec![mk(el([4.0, 4.0, 8.0], [12.0, 12.0, 16.0])).e()]
            });
            return one(v(&m).y(fy(p.g("facing"))));
        }
        let r = p.i("rotation").clamp(0, 15);
        let (y, a) = ((r / 4) * 90, (r % 4) as f32 * 22.5);
        let m = self.custom(&format!("block/{n}_r{}", r % 4), None, &[("particle", "block/soul_sand"), ("t", tex)], || {
            let mut b = mk(el([4.0, 0.0, 4.0], [12.0, 8.0, 12.0]));
            if a != 0.0 {
                b = b.rot(Axis::Y, -a, [8.0, 8.0, 8.0], false);
            }
            vec![b.cull(D, Some(D)).e()]
        });
        one(v(&m).y(y))
    }
}

fn fl16() -> [f32; 4] {
    [0.0, 0.0, 16.0, 16.0]
}

/// Pot de fleurs (éléments) pour les modèles composés.
fn self_pot() -> Vec<ElementDef> {
    vec![
        el([5.0, 0.0, 5.0], [6.0, 6.0, 11.0]).all("#flowerpot").e(),
        el([10.0, 0.0, 5.0], [11.0, 6.0, 11.0]).all("#flowerpot").e(),
        el([6.0, 0.0, 5.0], [10.0, 6.0, 6.0]).all("#flowerpot").e(),
        el([6.0, 0.0, 10.0], [10.0, 6.0, 11.0]).all("#flowerpot").e(),
        el([6.0, 0.0, 6.0], [10.0, 4.0, 10.0]).f(&[D], "#flowerpot").f(&[U], "#dirt").e(),
    ]
}

/// Bloc attaché à une face (boutons, leviers, meules) : floor/wall/ceiling + facing.
fn face_attached(m: &str, face: &str, facing: &str, lock_wall: bool) -> VariantDef {
    let f = fy(facing);
    match face {
        "ceiling" => v(m).x(180).y(f + 180),
        "wall" => v(m).x(90).y(f).lock_if(lock_wall),
        _ => v(m).y(f),
    }
}

/// Modèle orienté nord, 6 directions (pistons, observateur, blocs de commande).
fn dir6(m: &str, f: &str) -> VariantDef {
    match f {
        "up" => v(m).x(270),
        "down" => v(m).x(90),
        f => v(m).y(fy(f)),
    }
}

/// Modèle orienté vers le haut, 6 directions (barre de l'End).
fn dir6_up(m: &str, f: &str) -> VariantDef {
    match f {
        "down" => v(m).x(180),
        "up" => v(m),
        f => v(m).x(90).y(fy(f)),
    }
}
