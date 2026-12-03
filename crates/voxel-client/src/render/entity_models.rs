//! Modèles d'entités vanilla 1.16.5 en cubes UV (`ModelRenderer`/`ModelBox`) et leurs animations
//! (`setRotationAngles`). Coordonnées en pixels, axe Y vers le bas (espace modèle vanilla).
use glam::{Mat3, Mat4, Vec3};
use std::f32::consts::PI;

#[derive(Clone, Debug)]
pub struct Cube {
    pub u: f32,
    pub v: f32,
    pub o: [f32; 3],
    pub s: [f32; 3],
    pub grow: f32,
    pub mirror: bool,
}

#[derive(Clone, Debug)]
pub struct Part {
    pub name: &'static str,
    pub pivot: Vec3,
    pub rot: Vec3,
    pub cubes: Vec<Cube>,
    /// Partie de tête (mise à l'échelle des bébés, `getHeadParts`).
    pub head: bool,
    pub visible: bool,
    /// Partie parente (`ModelRenderer.addChild`) : la matrice locale est composée avec celle du parent.
    pub parent: Option<&'static str>,
}

impl Part {
    fn new(name: &'static str, pivot: [f32; 3]) -> Self {
        Part { name, pivot: Vec3::from(pivot), rot: Vec3::ZERO, cubes: Vec::new(), head: false, visible: true, parent: None }
    }
    fn child(mut self, parent: &'static str) -> Self {
        self.parent = Some(parent);
        self
    }
    fn rot(mut self, x: f32, y: f32, z: f32) -> Self {
        self.rot = Vec3::new(x, y, z);
        self
    }
    fn cube(mut self, u: f32, v: f32, o: [f32; 3], s: [f32; 3], grow: f32) -> Self {
        self.cubes.push(Cube { u, v, o, s, grow, mirror: false });
        self
    }
    fn mcube(mut self, u: f32, v: f32, o: [f32; 3], s: [f32; 3], grow: f32) -> Self {
        self.cubes.push(Cube { u, v, o, s, grow, mirror: true });
        self
    }
    fn head(mut self) -> Self {
        self.head = true;
        self
    }
    /// Matrice locale : translate(pivot/16) · rotZ · rotY · rotX (ordre `ModelRenderer.translateRotate`).
    pub fn matrix(&self) -> Mat4 {
        Mat4::from_translation(self.pivot / 16.0)
            * Mat4::from_rotation_z(self.rot.z)
            * Mat4::from_rotation_y(self.rot.y)
            * Mat4::from_rotation_x(self.rot.x)
    }
}

/// Paramètres bébé (`AgeableModel`) : tête mise à l'échelle ?, décalage tête Y/Z, échelles.
#[derive(Clone, Copy, Debug)]
pub struct Baby {
    pub head_scaled: bool,
    pub head_y: f32,
    pub head_z: f32,
    pub head_scale: f32,
    pub body_scale: f32,
    pub body_y: f32,
}

#[derive(Clone, Debug)]
pub struct EntityModel {
    pub texture: &'static str,
    pub tex_w: f32,
    pub tex_h: f32,
    pub parts: Vec<Part>,
    pub baby: Baby,
    /// Rotation maximale de mort (`getDeathMaxRotation`).
    pub death_rot: f32,
    /// Rayon de l'ombre (`shadowSize`).
    pub shadow: f32,
}

impl EntityModel {
    pub fn part_mut(&mut self, name: &str) -> Option<&mut Part> {
        self.parts.iter_mut().find(|p| p.name == name)
    }
    /// Matrice d'une partie dans l'espace du modèle (chaîne des parents, profondeur bornée).
    pub fn part_matrix(&self, p: &Part) -> Mat4 {
        let mut m = p.matrix();
        let mut cur = p.parent;
        for _ in 0..8 {
            let Some(name) = cur else { break };
            let Some(q) = self.parts.iter().find(|q| q.name == name) else { break };
            m = q.matrix() * m;
            cur = q.parent;
        }
        m
    }
}

/// Entrées d'animation (LivingRenderer.render).
#[derive(Clone, Copy, Debug, Default)]
pub struct Anim {
    pub limb_swing: f32,
    pub limb_amount: f32,
    pub age: f32,
    pub net_head_yaw: f32,
    pub head_pitch: f32,
    pub swing: f32,
    pub sneaking: bool,
    pub on_ground: bool,
    /// Ticks restants de l'animation « le mouton mange » (40 -> 0), 0 = aucune.
    pub eat_ticks: f32,
    /// Drapeaux serveur (`EntityMeta::flags` : 4 agressif, 8 admire, 16 apprivoisé, 32 assis, 64 froid).
    pub flags: u32,
    /// Écrasement des slimes/cubes de magma (`squishFactor` interpolé).
    pub squish: f32,
}

const BIPED_BABY: Baby = Baby { head_scaled: true, head_y: 16.0, head_z: 0.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 };

fn biped(texture: &'static str, th: f32, player: bool) -> EntityModel {
    let mut parts = vec![
        Part::new("head", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.0).head(),
        Part::new("hat", [0.0, 0.0, 0.0]).cube(32.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.5).head(),
        Part::new("body", [0.0, 0.0, 0.0]).cube(16.0, 16.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.0),
        Part::new("right_arm", [-5.0, 2.0, 0.0]).cube(40.0, 16.0, [-3.0, -2.0, -2.0], [4.0, 12.0, 4.0], 0.0),
        Part::new("right_leg", [-1.9, 12.0, 0.0]).cube(0.0, 16.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0),
    ];
    if player {
        parts.push(Part::new("left_arm", [5.0, 2.0, 0.0]).cube(32.0, 48.0, [-1.0, -2.0, -2.0], [4.0, 12.0, 4.0], 0.0));
        parts.push(Part::new("left_leg", [1.9, 12.0, 0.0]).cube(16.0, 48.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0));
        parts.push(Part::new("jacket", [0.0, 0.0, 0.0]).cube(16.0, 32.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.25));
        parts.push(Part::new("right_sleeve", [-5.0, 2.0, 0.0]).cube(40.0, 32.0, [-3.0, -2.0, -2.0], [4.0, 12.0, 4.0], 0.25));
        parts.push(Part::new("left_sleeve", [5.0, 2.0, 0.0]).cube(48.0, 48.0, [-1.0, -2.0, -2.0], [4.0, 12.0, 4.0], 0.25));
        parts.push(Part::new("right_pants", [-1.9, 12.0, 0.0]).cube(0.0, 32.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.25));
        parts.push(Part::new("left_pants", [1.9, 12.0, 0.0]).cube(0.0, 48.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.25));
    } else {
        parts.push(Part::new("left_arm", [5.0, 2.0, 0.0]).mcube(40.0, 16.0, [-1.0, -2.0, -2.0], [4.0, 12.0, 4.0], 0.0));
        parts.push(Part::new("left_leg", [1.9, 12.0, 0.0]).mcube(0.0, 16.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0));
    }
    EntityModel { texture, tex_w: 64.0, tex_h: th, parts, baby: BIPED_BABY, death_rot: 90.0, shadow: 0.5 }
}

/// Modèle d'armure `BipedModel` (couche 1 : `grow` 1.0 ; jambières : 0.5), textures 64x32.
/// `slot` : 5 tête, 4 torse, 3 jambes, 2 pieds (visibilité des parties comme `setSlotVisibility`).
pub fn armor_model(grow: f32, slot: u8) -> EntityModel {
    let mut m = biped("models/armor", 32.0, false);
    m.parts.retain(|p| p.name != "hat");
    for p in m.parts.iter_mut() {
        for c in p.cubes.iter_mut() {
            c.grow = grow;
        }
        p.visible = match slot {
            5 => p.name == "head",
            4 => matches!(p.name, "body" | "right_arm" | "left_arm"),
            3 => matches!(p.name, "body" | "right_leg" | "left_leg"),
            _ => matches!(p.name, "right_leg" | "left_leg"),
        };
    }
    // Les jambières ont les jambes sans le décalage de 0.0 du torse (BipedModel(0.5)).
    m
}

fn quadruped(texture: &'static str, height: f32, baby: Baby, shadow: f32) -> EntityModel {
    let leg = |name, x: f32, z: f32| Part::new(name, [x, 24.0 - height, z]).cube(0.0, 16.0, [-2.0, 0.0, -2.0], [4.0, height, 4.0], 0.0);
    EntityModel {
        texture,
        tex_w: 64.0,
        tex_h: 32.0,
        parts: vec![
            Part::new("head", [0.0, 18.0 - height, -6.0]).cube(0.0, 0.0, [-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], 0.0).head(),
            Part::new("body", [0.0, 17.0 - height, 2.0]).cube(28.0, 8.0, [-5.0, -10.0, -7.0], [10.0, 16.0, 8.0], 0.0),
            leg("leg_back_right", -3.0, 7.0),
            leg("leg_back_left", 3.0, 7.0),
            leg("leg_front_right", -3.0, -5.0),
            leg("leg_front_left", 3.0, -5.0),
        ],
        baby,
        death_rot: 90.0,
        shadow,
    }
}

const ROD_NAMES: [&str; 12] = ["rod0", "rod1", "rod2", "rod3", "rod4", "rod5", "rod6", "rod7", "rod8", "rod9", "rod10", "rod11"];
const SEGMENTS: [&str; 8] = ["seg0", "seg1", "seg2", "seg3", "seg4", "seg5", "seg6", "seg7"];
const TENTACLES: [&str; 8] = ["tentacle0", "tentacle1", "tentacle2", "tentacle3", "tentacle4", "tentacle5", "tentacle6", "tentacle7"];
const SILVER: [&str; 7] = ["seg0", "seg1", "seg2", "seg3", "seg4", "seg5", "seg6"];

/// `java.util.Random` minimal (longueurs des tentacules du ghast, graine 1660 comme vanilla).
struct JavaRandom(i64);

impl JavaRandom {
    fn new(seed: i64) -> Self {
        JavaRandom((seed ^ 0x5DEECE66D) & ((1 << 48) - 1))
    }
    fn next(&mut self, bits: u32) -> i32 {
        self.0 = (self.0.wrapping_mul(0x5DEECE66D).wrapping_add(0xB)) & ((1 << 48) - 1);
        (self.0 >> (48 - bits)) as i32
    }
    fn next_int(&mut self, bound: i32) -> i32 {
        loop {
            let bits = self.next(31);
            let val = bits % bound;
            if bits.wrapping_sub(val).wrapping_add(bound - 1) >= 0 {
                return val;
            }
        }
    }
}

/// Livre flottant de la table d'enchantement (`BookModel`, texture 64x32) : couvertures, dos,
/// blocs de pages et deux pages qui tournent.
pub fn enchant_book() -> EntityModel {
    EntityModel {
        texture: "entity/enchanting_table_book",
        tex_w: 64.0,
        tex_h: 32.0,
        parts: vec![
            Part::new("cover_right", [0.0, 0.0, -1.0]).cube(0.0, 0.0, [-6.0, -5.0, -0.005], [6.0, 10.0, 0.005], 0.0),
            Part::new("cover_left", [0.0, 0.0, 1.0]).cube(16.0, 0.0, [0.0, -5.0, -0.005], [6.0, 10.0, 0.005], 0.0),
            Part::new("spine", [0.0, 0.0, 0.0]).cube(12.0, 0.0, [-1.0, -5.0, 0.0], [2.0, 10.0, 0.005], 0.0).rot(0.0, PI / 2.0, 0.0),
            Part::new("pages_right", [0.0, 0.0, 0.0]).cube(0.0, 10.0, [0.0, -4.0, -0.99], [5.0, 8.0, 1.0], 0.0),
            Part::new("pages_left", [0.0, 0.0, 0.0]).cube(12.0, 10.0, [0.0, -4.0, -0.01], [5.0, 8.0, 1.0], 0.0),
            Part::new("flip_right", [0.0, 0.0, 0.0]).cube(24.0, 10.0, [0.0, -4.0, 0.0], [5.0, 8.0, 0.005], 0.0),
            Part::new("flip_left", [0.0, 0.0, 0.0]).cube(24.0, 10.0, [0.0, -4.0, 0.0], [5.0, 8.0, 0.005], 0.0),
        ],
        baby: BIPED_BABY,
        death_rot: 0.0,
        shadow: 0.0,
    }
}

/// `BookModel.setBookState` : ouverture `open` (0..1), pages qui tournent `flip_r`/`flip_l` (0..1).
pub fn set_book_state(m: &mut EntityModel, tick: f32, flip_r: f32, flip_l: f32, open: f32) {
    let f = ((tick * 0.02).sin() * 0.1 + 1.25) * open;
    let s = f.sin();
    for p in m.parts.iter_mut() {
        match p.name {
            "cover_right" => p.rot.y = PI + f,
            "cover_left" => p.rot.y = -f,
            "pages_right" => {
                p.rot.y = f;
                p.pivot.x = s;
            }
            "pages_left" => {
                p.rot.y = -f;
                p.pivot.x = s;
            }
            "flip_right" => {
                p.rot.y = f - f * 2.0 * flip_r;
                p.pivot.x = s;
            }
            "flip_left" => {
                p.rot.y = f - f * 2.0 * flip_l;
                p.pivot.x = s;
            }
            _ => {}
        }
    }
}

/// Modèle vanilla d'un type d'entité vivante (None = pas de modèle connu).
pub fn model_for(type_name: &str) -> Option<EntityModel> {
    let t = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
    Some(match t {
        "player" => biped("entity/steve", 64.0, true),
        "zombie" | "husk" | "drowned" => {
            let mut m = biped("entity/zombie/zombie", 64.0, false);
            if t == "husk" {
                m.texture = "entity/zombie/husk";
            } else if t == "drowned" {
                m.texture = "entity/zombie/drowned";
            }
            m
        }
        "skeleton" | "stray" | "wither_skeleton" => {
            let mut m = biped("entity/skeleton/skeleton", 32.0, false);
            m.parts.retain(|p| !matches!(p.name, "right_arm" | "left_arm" | "right_leg" | "left_leg"));
            m.parts.push(Part::new("right_arm", [-5.0, 2.0, 0.0]).cube(40.0, 16.0, [-1.0, -2.0, -1.0], [2.0, 12.0, 2.0], 0.0));
            m.parts.push(Part::new("left_arm", [5.0, 2.0, 0.0]).mcube(40.0, 16.0, [-1.0, -2.0, -1.0], [2.0, 12.0, 2.0], 0.0));
            m.parts.push(Part::new("right_leg", [-2.0, 12.0, 0.0]).cube(0.0, 16.0, [-1.0, 0.0, -1.0], [2.0, 12.0, 2.0], 0.0));
            m.parts.push(Part::new("left_leg", [2.0, 12.0, 0.0]).mcube(0.0, 16.0, [-1.0, 0.0, -1.0], [2.0, 12.0, 2.0], 0.0));
            m.texture = match t {
                "stray" => "entity/skeleton/stray",
                "wither_skeleton" => "entity/skeleton/wither_skeleton",
                _ => "entity/skeleton/skeleton",
            };
            m
        }
        "creeper" => {
            let leg = |name, x: f32, z: f32| Part::new(name, [x, 18.0, z]).cube(0.0, 16.0, [-2.0, 0.0, -2.0], [4.0, 6.0, 4.0], 0.0);
            EntityModel {
                texture: "entity/creeper/creeper",
                tex_w: 64.0,
                tex_h: 32.0,
                parts: vec![
                    Part::new("head", [0.0, 6.0, 0.0]).cube(0.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.0).head(),
                    Part::new("body", [0.0, 6.0, 0.0]).cube(16.0, 16.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.0),
                    leg("leg1", -2.0, 4.0),
                    leg("leg2", 2.0, 4.0),
                    leg("leg3", -2.0, -4.0),
                    leg("leg4", 2.0, -4.0),
                ],
                baby: BIPED_BABY,
                death_rot: 90.0,
                shadow: 0.5,
            }
        }
        "spider" | "cave_spider" => {
            let mut parts = vec![
                Part::new("head", [0.0, 15.0, -3.0]).cube(32.0, 4.0, [-4.0, -4.0, -8.0], [8.0, 8.0, 8.0], 0.0).head(),
                Part::new("neck", [0.0, 15.0, 0.0]).cube(0.0, 0.0, [-3.0, -3.0, -3.0], [6.0, 6.0, 6.0], 0.0),
                Part::new("body", [0.0, 15.0, 9.0]).cube(0.0, 12.0, [-5.0, -4.0, -6.0], [10.0, 8.0, 12.0], 0.0),
            ];
            const LEGS: [&str; 8] = ["leg1", "leg2", "leg3", "leg4", "leg5", "leg6", "leg7", "leg8"];
            for (i, name) in LEGS.iter().enumerate() {
                let right = i % 2 == 0;
                let z = [2.0, 1.0, 0.0, -1.0][i / 2];
                let p = Part::new(name, [if right { -4.0 } else { 4.0 }, 15.0, z]);
                parts.push(if right {
                    p.cube(18.0, 0.0, [-15.0, -1.0, -1.0], [16.0, 2.0, 2.0], 0.0)
                } else {
                    p.cube(18.0, 0.0, [-1.0, -1.0, -1.0], [16.0, 2.0, 2.0], 0.0)
                });
            }
            EntityModel {
                texture: if t == "cave_spider" { "entity/spider/cave_spider" } else { "entity/spider/spider" },
                tex_w: 64.0,
                tex_h: 32.0,
                parts,
                baby: BIPED_BABY,
                death_rot: 180.0,
                shadow: 1.0,
            }
        }
        "enderman" => {
            let mut m = biped("entity/enderman/enderman", 32.0, false);
            m.parts = vec![
                Part::new("head", [0.0, -14.0, 0.0]).cube(0.0, 0.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], 0.0).head(),
                Part::new("hat", [0.0, -14.0, 0.0]).cube(0.0, 16.0, [-4.0, -8.0, -4.0], [8.0, 8.0, 8.0], -0.5).head(),
                Part::new("body", [0.0, -14.0, 0.0]).cube(32.0, 16.0, [-4.0, 0.0, -2.0], [8.0, 12.0, 4.0], 0.0),
                Part::new("right_arm", [-3.0, -12.0, 0.0]).cube(56.0, 0.0, [-1.0, -2.0, -1.0], [2.0, 30.0, 2.0], 0.0),
                Part::new("left_arm", [5.0, -12.0, 0.0]).mcube(56.0, 0.0, [-1.0, -2.0, -1.0], [2.0, 30.0, 2.0], 0.0),
                Part::new("right_leg", [-2.0, -2.0, 0.0]).cube(56.0, 0.0, [-1.0, 0.0, -1.0], [2.0, 30.0, 2.0], 0.0),
                Part::new("left_leg", [2.0, -2.0, 0.0]).mcube(56.0, 0.0, [-1.0, 0.0, -1.0], [2.0, 30.0, 2.0], 0.0),
            ];
            m
        }
        "pig" => {
            let mut m = quadruped(
                "entity/pig/pig",
                6.0,
                Baby { head_scaled: false, head_y: 4.0, head_z: 4.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
                0.7,
            );
            let head = m.part_mut("head").unwrap();
            head.cubes.push(Cube { u: 16.0, v: 16.0, o: [-2.0, 0.0, -9.0], s: [4.0, 3.0, 1.0], grow: 0.0, mirror: false });
            m
        }
        "cow" | "mooshroom" => {
            let mut m = quadruped(
                if t == "cow" { "entity/cow/cow" } else { "entity/cow/red_mooshroom" },
                12.0,
                Baby { head_scaled: false, head_y: 10.0, head_z: 4.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
                0.7,
            );
            m.parts[0] = Part::new("head", [0.0, 4.0, -8.0])
                .cube(0.0, 0.0, [-4.0, -4.0, -6.0], [8.0, 8.0, 6.0], 0.0)
                .cube(22.0, 0.0, [-5.0, -5.0, -4.0], [1.0, 3.0, 1.0], 0.0)
                .cube(22.0, 0.0, [4.0, -5.0, -4.0], [1.0, 3.0, 1.0], 0.0)
                .head();
            m.parts[1] = Part::new("body", [0.0, 5.0, 2.0]).cube(18.0, 4.0, [-6.0, -10.0, -7.0], [12.0, 18.0, 10.0], 0.0).cube(
                52.0,
                0.0,
                [-2.0, 2.0, -8.0],
                [4.0, 6.0, 1.0],
                0.0,
            );
            for (name, dx, dz) in
                [("leg_back_right", -1.0, 0.0), ("leg_back_left", 1.0, 0.0), ("leg_front_right", -1.0, -1.0), ("leg_front_left", 1.0, -1.0)]
            {
                let p = m.part_mut(name).unwrap();
                p.pivot.x += dx;
                p.pivot.z += dz;
            }
            m
        }
        "sheep" => {
            let mut m = quadruped(
                "entity/sheep/sheep",
                12.0,
                Baby { head_scaled: false, head_y: 8.0, head_z: 4.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
                0.7,
            );
            m.parts[0] = Part::new("head", [0.0, 6.0, -8.0]).cube(0.0, 0.0, [-3.0, -4.0, -6.0], [6.0, 6.0, 8.0], 0.0).head();
            m.parts[1] = Part::new("body", [0.0, 5.0, 2.0]).cube(28.0, 8.0, [-4.0, -10.0, -7.0], [8.0, 16.0, 6.0], 0.0);
            m
        }
        "chicken" => EntityModel {
            texture: "entity/chicken",
            tex_w: 64.0,
            tex_h: 32.0,
            parts: vec![
                Part::new("head", [0.0, 15.0, -4.0]).cube(0.0, 0.0, [-2.0, -6.0, -2.0], [4.0, 6.0, 3.0], 0.0).head(),
                Part::new("bill", [0.0, 15.0, -4.0]).cube(14.0, 0.0, [-2.0, -4.0, -4.0], [4.0, 2.0, 2.0], 0.0).head(),
                Part::new("chin", [0.0, 15.0, -4.0]).cube(14.0, 4.0, [-1.0, -2.0, -3.0], [2.0, 2.0, 2.0], 0.0).head(),
                Part::new("body", [0.0, 16.0, 0.0]).cube(0.0, 9.0, [-3.0, -4.0, -3.0], [6.0, 8.0, 6.0], 0.0),
                Part::new("right_leg", [-2.0, 19.0, 1.0]).cube(26.0, 0.0, [-1.0, 0.0, -3.0], [3.0, 5.0, 3.0], 0.0),
                Part::new("left_leg", [1.0, 19.0, 1.0]).cube(26.0, 0.0, [-1.0, 0.0, -3.0], [3.0, 5.0, 3.0], 0.0),
                Part::new("right_wing", [-4.0, 13.0, 0.0]).cube(24.0, 13.0, [0.0, 0.0, -3.0], [1.0, 4.0, 6.0], 0.0),
                Part::new("left_wing", [4.0, 13.0, 0.0]).cube(24.0, 13.0, [-1.0, 0.0, -3.0], [1.0, 4.0, 6.0], 0.0),
            ],
            baby: Baby { head_scaled: false, head_y: 5.0, head_z: 2.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
            death_rot: 90.0,
            shadow: 0.3,
        },
        // PiglinModel (PlayerModel 64x64 sans chapeau) : tête large, groin, défenses, oreilles enfants de la tête.
        "piglin" | "zombified_piglin" => {
            let tex = if t == "piglin" { "entity/piglin/piglin" } else { "entity/piglin/zombified_piglin" };
            let mut m = biped(tex, 64.0, true);
            m.parts.retain(|p| !matches!(p.name, "head" | "hat"));
            m.parts.push(
                Part::new("head", [0.0, 0.0, 0.0])
                    .cube(0.0, 0.0, [-5.0, -8.0, -4.0], [10.0, 8.0, 8.0], 0.0)
                    .cube(31.0, 1.0, [-2.0, -4.0, -5.0], [4.0, 4.0, 1.0], 0.0)
                    .cube(2.0, 4.0, [2.0, -2.0, -5.0], [1.0, 2.0, 1.0], 0.0)
                    .cube(2.0, 0.0, [-3.0, -2.0, -5.0], [1.0, 2.0, 1.0], 0.0)
                    .head(),
            );
            m.parts.push(
                Part::new("right_ear", [4.5, -6.0, 0.0]).cube(51.0, 6.0, [0.0, 0.0, -2.0], [1.0, 5.0, 4.0], 0.0).child("head").head(),
            );
            m.parts.push(
                Part::new("left_ear", [-4.5, -6.0, 0.0]).cube(39.0, 6.0, [-1.0, 0.0, -2.0], [1.0, 5.0, 4.0], 0.0).child("head").head(),
            );
            m
        }
        // HoglinModel 128x64 (oreilles et cornes enfants de la tête, crinière enfant du corps).
        "hoglin" | "zoglin" => {
            let tex = if t == "hoglin" { "entity/hoglin/hoglin" } else { "entity/hoglin/zoglin" };
            let leg = |name, x: f32, y: f32, z: f32, u: f32, v: f32, s: f32, h: f32| {
                Part::new(name, [x, y, z]).cube(u, v, [-s / 2.0, 0.0, -s / 2.0], [s, h, s], 0.0)
            };
            EntityModel {
                texture: tex,
                tex_w: 128.0,
                tex_h: 64.0,
                parts: vec![
                    Part::new("body", [0.0, 7.0, 0.0]).cube(1.0, 1.0, [-8.0, -7.0, -13.0], [16.0, 14.0, 26.0], 0.0),
                    Part::new("mane", [0.0, -14.0, -5.0]).cube(90.0, 33.0, [0.0, 0.0, -9.0], [0.0, 10.0, 19.0], 0.001).child("body"),
                    Part::new("head", [0.0, 2.0, -12.0])
                        .cube(61.0, 1.0, [-7.0, -3.0, -19.0], [14.0, 6.0, 19.0], 0.0)
                        .rot(0.87266463, 0.0, 0.0)
                        .head(),
                    Part::new("right_ear", [-6.0, -2.0, -3.0])
                        .cube(1.0, 1.0, [-6.0, -1.0, -2.0], [6.0, 1.0, 4.0], 0.0)
                        .rot(0.0, 0.0, -0.6981317)
                        .child("head"),
                    Part::new("left_ear", [6.0, -2.0, -3.0])
                        .cube(1.0, 6.0, [0.0, -1.0, -2.0], [6.0, 1.0, 4.0], 0.0)
                        .rot(0.0, 0.0, 0.6981317)
                        .child("head"),
                    Part::new("right_horn", [-7.0, 2.0, -12.0]).cube(10.0, 13.0, [-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], 0.0).child("head"),
                    Part::new("left_horn", [7.0, 2.0, -12.0]).cube(1.0, 13.0, [-1.0, -11.0, -1.0], [2.0, 11.0, 2.0], 0.0).child("head"),
                    leg("leg_front_right", -4.0, 10.0, -8.5, 66.0, 42.0, 6.0, 14.0),
                    leg("leg_front_left", 4.0, 10.0, -8.5, 41.0, 42.0, 6.0, 14.0),
                    leg("leg_back_right", -5.0, 13.0, 10.0, 21.0, 45.0, 5.0, 11.0),
                    leg("leg_back_left", 5.0, 13.0, 10.0, 0.0, 45.0, 5.0, 11.0),
                ],
                baby: Baby { head_scaled: true, head_y: 4.0, head_z: 4.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
                death_rot: 90.0,
                shadow: 0.7,
            }
        }
        // StriderModel 64x128 : corps, deux jambes, six soies planes enfants du corps.
        "strider" => {
            let bristle = |name, x: f32, y: f32, v: f32, rz: f32, right: bool| {
                let p = Part::new(name, [x, y, -8.0]);
                let p = if right {
                    p.mcube(16.0, v, [-12.0, 0.0, 0.0], [12.0, 0.0, 16.0], 0.0)
                } else {
                    p.cube(16.0, v, [0.0, 0.0, 0.0], [12.0, 0.0, 16.0], 0.0)
                };
                p.rot(0.0, 0.0, rz).child("body")
            };
            EntityModel {
                texture: "entity/strider/strider",
                tex_w: 64.0,
                tex_h: 128.0,
                parts: vec![
                    Part::new("body", [0.0, 1.0, 0.0]).cube(0.0, 0.0, [-8.0, -6.0, -8.0], [16.0, 14.0, 16.0], 0.0),
                    Part::new("right_leg", [-4.0, 8.0, 0.0]).cube(0.0, 32.0, [-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], 0.0),
                    Part::new("left_leg", [4.0, 8.0, 0.0]).cube(0.0, 55.0, [-2.0, 0.0, -2.0], [4.0, 16.0, 4.0], 0.0),
                    bristle("right_bottom_bristle", -8.0, 4.0, 65.0, -1.2217305, true),
                    bristle("right_middle_bristle", -8.0, -1.0, 49.0, -1.134464, true),
                    bristle("right_top_bristle", -8.0, -5.0, 33.0, -0.87266463, true),
                    bristle("left_top_bristle", 8.0, -6.0, 33.0, 0.87266463, false),
                    bristle("left_middle_bristle", 8.0, -2.0, 49.0, 1.134464, false),
                    bristle("left_bottom_bristle", 8.0, 3.0, 65.0, 1.2217305, false),
                ],
                baby: BIPED_BABY,
                death_rot: 90.0,
                shadow: 0.5,
            }
        }
        // GhastModel 64x32 : corps 16³ et 9 tentacules de longueur `Random(1660).nextInt(7) + 8`.
        "ghast" => {
            let mut parts = vec![Part::new("body", [0.0, 8.0, 0.0]).cube(0.0, 0.0, [-8.0, -8.0, -8.0], [16.0, 16.0, 16.0], 0.0)];
            let mut r = JavaRandom::new(1660);
            const T: [&str; 9] =
                ["tentacle0", "tentacle1", "tentacle2", "tentacle3", "tentacle4", "tentacle5", "tentacle6", "tentacle7", "tentacle8"];
            for (i, name) in T.iter().enumerate() {
                let i = i as i32;
                let f = (((i % 3) as f32 - (i / 3 % 2) as f32 * 0.5 + 0.25) / 2.0 * 2.0 - 1.0) * 5.0;
                let f1 = ((i / 3) as f32 / 2.0 * 2.0 - 1.0) * 5.0;
                let len = (r.next_int(7) + 8) as f32;
                parts.push(Part::new(name, [f, 15.0, f1]).cube(0.0, 0.0, [-1.0, 0.0, -1.0], [2.0, len, 2.0], 0.0));
            }
            EntityModel { texture: "entity/ghast/ghast", tex_w: 64.0, tex_h: 32.0, parts, baby: BIPED_BABY, death_rot: 90.0, shadow: 0.5 }
        }
        // BlazeModel 64x32 : tête et 12 bâtons (positions animées).
        "blaze" => {
            let mut parts = vec![Part::new("head", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-4.0, -4.0, -4.0], [8.0, 8.0, 8.0], 0.0).head()];
            for name in ROD_NAMES {
                parts.push(Part::new(name, [0.0, 0.0, 0.0]).cube(0.0, 16.0, [0.0, 0.0, 0.0], [2.0, 8.0, 2.0], 0.0));
            }
            EntityModel { texture: "entity/blaze", tex_w: 64.0, tex_h: 32.0, parts, baby: BIPED_BABY, death_rot: 90.0, shadow: 0.5 }
        }
        // MagmaCubeModel 64x32 : 8 tranches (écartées au saut) et un noyau.
        "magma_cube" => {
            let mut parts = vec![Part::new("core", [0.0, 0.0, 0.0]).cube(0.0, 16.0, [-2.0, 18.0, -2.0], [4.0, 4.0, 4.0], 0.0)];
            for (i, name) in SEGMENTS.iter().enumerate() {
                let (u, v) = match i {
                    2 => (24.0, 10.0),
                    3 => (24.0, 19.0),
                    _ => (0.0, i as f32),
                };
                parts.push(Part::new(name, [0.0, 0.0, 0.0]).cube(u, v, [-4.0, 16.0 + i as f32, -4.0], [8.0, 1.0, 8.0], 0.0));
            }
            EntityModel {
                texture: "entity/slime/magmacube",
                tex_w: 64.0,
                tex_h: 32.0,
                parts,
                baby: BIPED_BABY,
                death_rot: 90.0,
                shadow: 0.25,
            }
        }
        // SlimeModel 64x32 : intérieur (cube, yeux, bouche) ; la gelée extérieure est `slime_outer`.
        "slime" => EntityModel {
            texture: "entity/slime/slime",
            tex_w: 64.0,
            tex_h: 32.0,
            parts: vec![
                Part::new("cube", [0.0, 0.0, 0.0]).cube(0.0, 16.0, [-3.0, 17.0, -3.0], [6.0, 6.0, 6.0], 0.0),
                Part::new("right_eye", [0.0, 0.0, 0.0]).cube(32.0, 0.0, [-3.25, 18.0, -3.5], [2.0, 2.0, 2.0], 0.0),
                Part::new("left_eye", [0.0, 0.0, 0.0]).cube(32.0, 4.0, [1.25, 18.0, -3.5], [2.0, 2.0, 2.0], 0.0),
                Part::new("mouth", [0.0, 0.0, 0.0]).cube(32.0, 8.0, [0.0, 21.0, -3.5], [1.0, 1.0, 1.0], 0.0),
            ],
            baby: BIPED_BABY,
            death_rot: 90.0,
            shadow: 0.25,
        },
        "slime_outer" => EntityModel {
            texture: "entity/slime/slime",
            tex_w: 64.0,
            tex_h: 32.0,
            parts: vec![Part::new("cube", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-4.0, 16.0, -4.0], [8.0, 8.0, 8.0], 0.0)],
            baby: BIPED_BABY,
            death_rot: 90.0,
            shadow: 0.25,
        },
        // WitchModel 64x128 (VillagerModel + nez, verrue, chapeau en 4 étages).
        "witch" => EntityModel {
            texture: "entity/witch",
            tex_w: 64.0,
            tex_h: 128.0,
            parts: vec![
                Part::new("head", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-4.0, -10.0, -4.0], [8.0, 10.0, 8.0], 0.0).head(),
                Part::new("nose", [0.0, -2.0, 0.0]).cube(24.0, 0.0, [-1.0, -1.0, -6.0], [2.0, 4.0, 2.0], 0.0).child("head").head(),
                Part::new("mole", [0.0, -2.0, 0.0]).cube(0.0, 0.0, [0.0, 3.0, -6.75], [1.0, 1.0, 1.0], -0.25).child("nose").head(),
                Part::new("hat", [-5.0, -10.03125, -5.0]).cube(0.0, 64.0, [0.0, 0.0, 0.0], [10.0, 2.0, 10.0], 0.0).child("head").head(),
                Part::new("hat2", [1.75, -4.0, 2.0])
                    .cube(0.0, 76.0, [0.0, 0.0, 0.0], [7.0, 4.0, 7.0], 0.0)
                    .rot(-0.05235988, 0.0, 0.02617994)
                    .child("hat")
                    .head(),
                Part::new("hat3", [1.75, -4.0, 2.0])
                    .cube(0.0, 87.0, [0.0, 0.0, 0.0], [4.0, 4.0, 4.0], 0.0)
                    .rot(-0.10471976, 0.0, 0.05235988)
                    .child("hat2")
                    .head(),
                Part::new("hat4", [1.75, -2.0, 2.0])
                    .cube(0.0, 95.0, [0.0, 0.0, 0.0], [1.0, 2.0, 1.0], 0.25)
                    .rot(-0.20943952, 0.0, 0.10471976)
                    .child("hat3")
                    .head(),
                Part::new("body", [0.0, 0.0, 0.0]).cube(16.0, 20.0, [-4.0, 0.0, -3.0], [8.0, 12.0, 6.0], 0.0).cube(
                    0.0,
                    38.0,
                    [-4.0, 0.0, -3.0],
                    [8.0, 18.0, 6.0],
                    0.5,
                ),
                Part::new("arms", [0.0, 3.0, -1.0])
                    .cube(44.0, 22.0, [-8.0, -2.0, -2.0], [4.0, 8.0, 4.0], 0.0)
                    .mcube(44.0, 22.0, [4.0, -2.0, -2.0], [4.0, 8.0, 4.0], 0.0)
                    .cube(40.0, 38.0, [-4.0, 2.0, -2.0], [8.0, 4.0, 4.0], 0.0)
                    .rot(-0.75, 0.0, 0.0),
                Part::new("right_leg", [-2.0, 12.0, 0.0]).cube(0.0, 22.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0),
                Part::new("left_leg", [2.0, 12.0, 0.0]).mcube(0.0, 22.0, [-2.0, 0.0, -2.0], [4.0, 12.0, 4.0], 0.0),
            ],
            baby: BIPED_BABY,
            death_rot: 90.0,
            shadow: 0.5,
        },
        // BatModel 64x64 (ailes et bouts d'ailes enfants).
        "bat" => EntityModel {
            texture: "entity/bat",
            tex_w: 64.0,
            tex_h: 64.0,
            parts: vec![
                Part::new("head", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-3.0, -3.0, -3.0], [6.0, 6.0, 6.0], 0.0),
                Part::new("right_ear", [0.0, 0.0, 0.0]).cube(24.0, 0.0, [-4.0, -6.0, -2.0], [3.0, 4.0, 1.0], 0.0).child("head"),
                Part::new("left_ear", [0.0, 0.0, 0.0]).mcube(24.0, 0.0, [1.0, -6.0, -2.0], [3.0, 4.0, 1.0], 0.0).child("head"),
                Part::new("body", [0.0, 0.0, 0.0]).cube(0.0, 16.0, [-3.0, 4.0, -3.0], [6.0, 12.0, 6.0], 0.0).cube(
                    0.0,
                    34.0,
                    [-5.0, 16.0, 0.0],
                    [10.0, 6.0, 1.0],
                    0.0,
                ),
                Part::new("right_wing", [0.0, 0.0, 0.0]).cube(42.0, 0.0, [-12.0, 1.0, 1.5], [10.0, 16.0, 1.0], 0.0).child("body"),
                Part::new("left_wing", [0.0, 0.0, 0.0]).mcube(42.0, 0.0, [2.0, 1.0, 1.5], [10.0, 16.0, 1.0], 0.0).child("body"),
                Part::new("right_wing_tip", [-12.0, 1.0, 1.5])
                    .cube(24.0, 16.0, [-8.0, 1.0, 0.0], [8.0, 12.0, 1.0], 0.0)
                    .child("right_wing"),
                Part::new("left_wing_tip", [12.0, 1.0, 1.5]).mcube(24.0, 16.0, [0.0, 1.0, 0.0], [8.0, 12.0, 1.0], 0.0).child("left_wing"),
            ],
            baby: BIPED_BABY,
            death_rot: 90.0,
            shadow: 0.25,
        },
        // SquidModel 64x32 : corps et 8 tentacules en couronne.
        "squid" => {
            let mut parts = vec![Part::new("body", [0.0, 8.0, 0.0]).cube(0.0, 0.0, [-6.0, -8.0, -6.0], [12.0, 16.0, 12.0], 0.0)];
            for (j, name) in TENTACLES.iter().enumerate() {
                let a = j as f32 * PI * 2.0 / 8.0;
                parts.push(
                    Part::new(name, [a.cos() * 5.0, 15.0, a.sin() * 5.0]).cube(48.0, 0.0, [-1.0, 0.0, -1.0], [2.0, 18.0, 2.0], 0.0).rot(
                        0.0,
                        j as f32 * PI * -2.0 / 8.0 + PI / 2.0,
                        0.0,
                    ),
                );
            }
            EntityModel { texture: "entity/squid", tex_w: 64.0, tex_h: 32.0, parts, baby: BIPED_BABY, death_rot: 90.0, shadow: 0.5 }
        }
        // WolfModel 64x32 (tête réelle et queue réelle enfants).
        "wolf" => {
            let leg = |name, x: f32, z: f32| Part::new(name, [x, 16.0, z]).cube(0.0, 18.0, [0.0, 0.0, -1.0], [2.0, 8.0, 2.0], 0.0);
            EntityModel {
                texture: "entity/wolf/wolf",
                tex_w: 64.0,
                tex_h: 32.0,
                parts: vec![
                    Part::new("head", [-1.0, 13.5, -7.0]).head(),
                    Part::new("real_head", [0.0, 0.0, 0.0])
                        .cube(0.0, 0.0, [-2.0, -3.0, -2.0], [6.0, 6.0, 4.0], 0.0)
                        .cube(16.0, 14.0, [-2.0, -5.0, 0.0], [2.0, 2.0, 1.0], 0.0)
                        .cube(16.0, 14.0, [2.0, -5.0, 0.0], [2.0, 2.0, 1.0], 0.0)
                        .cube(0.0, 10.0, [-0.5, 0.0, -5.0], [3.0, 3.0, 4.0], 0.0)
                        .child("head")
                        .head(),
                    Part::new("body", [0.0, 14.0, 2.0]).cube(18.0, 14.0, [-3.0, -2.0, -3.0], [6.0, 9.0, 6.0], 0.0),
                    Part::new("mane", [-1.0, 14.0, 2.0]).cube(21.0, 0.0, [-3.0, -3.0, -3.0], [8.0, 6.0, 7.0], 0.0),
                    leg("leg_back_right", -2.5, 7.0),
                    leg("leg_back_left", 0.5, 7.0),
                    leg("leg_front_right", -2.5, -4.0),
                    leg("leg_front_left", 0.5, -4.0),
                    Part::new("tail", [-1.0, 12.0, 8.0]),
                    Part::new("real_tail", [0.0, 0.0, 0.0]).cube(9.0, 18.0, [0.0, 0.0, -1.0], [2.0, 8.0, 2.0], 0.0).child("tail"),
                ],
                baby: Baby { head_scaled: false, head_y: 5.0, head_z: 2.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
                death_rot: 90.0,
                shadow: 0.5,
            }
        }
        // SilverfishModel 64x32 : 7 segments + 3 couches dorsales.
        "silverfish" => {
            const S: [[f32; 3]; 7] =
                [[3.0, 2.0, 2.0], [4.0, 3.0, 2.0], [6.0, 4.0, 3.0], [3.0, 3.0, 3.0], [2.0, 2.0, 3.0], [2.0, 1.0, 2.0], [1.0, 1.0, 2.0]];
            const UV: [[f32; 2]; 7] = [[0.0, 0.0], [0.0, 4.0], [0.0, 9.0], [0.0, 16.0], [0.0, 22.0], [11.0, 0.0], [13.0, 4.0]];
            let mut parts = Vec::new();
            let mut z = -3.5;
            let mut zs = [0.0f32; 7];
            for i in 0..7 {
                let [w, h, d] = S[i];
                parts.push(Part::new(SILVER[i], [0.0, 24.0 - h, z]).cube(UV[i][0], UV[i][1], [w * -0.5, 0.0, d * -0.5], [w, h, d], 0.0));
                zs[i] = z;
                if i < 6 {
                    z += (S[i][2] + S[i + 1][2]) * 0.5;
                }
            }
            parts.push(Part::new("layer0", [0.0, 16.0, zs[2]]).cube(20.0, 0.0, [-5.0, 0.0, S[2][2] * -0.5], [10.0, 8.0, S[2][2]], 0.0));
            parts.push(Part::new("layer1", [0.0, 20.0, zs[4]]).cube(20.0, 11.0, [-3.0, 0.0, S[4][2] * -0.5], [6.0, 4.0, S[4][2]], 0.0));
            parts.push(Part::new("layer2", [0.0, 19.0, zs[1]]).cube(20.0, 18.0, [-3.0, 0.0, S[4][2] * -0.5], [6.0, 5.0, S[1][2]], 0.0));
            EntityModel { texture: "entity/silverfish", tex_w: 64.0, tex_h: 32.0, parts, baby: BIPED_BABY, death_rot: 180.0, shadow: 0.3 }
        }
        _ => return None,
    })
}

/// Couche de laine du mouton (`SheepWoolModel`, texture `sheep_fur`).
pub fn sheep_wool() -> EntityModel {
    let mut m = quadruped(
        "entity/sheep/sheep_fur",
        12.0,
        Baby { head_scaled: false, head_y: 8.0, head_z: 4.0, head_scale: 2.0, body_scale: 2.0, body_y: 24.0 },
        0.7,
    );
    m.parts[0] = Part::new("head", [0.0, 6.0, -8.0]).cube(0.0, 0.0, [-3.0, -4.0, -4.0], [6.0, 6.0, 6.0], 0.6).head();
    m.parts[1] = Part::new("body", [0.0, 5.0, 2.0]).cube(28.0, 8.0, [-4.0, -10.0, -7.0], [8.0, 16.0, 6.0], 1.75);
    for p in m.parts.iter_mut().skip(2) {
        p.cubes[0].s[1] = 6.0;
        p.cubes[0].grow = 0.5;
    }
    m
}

fn set(m: &mut EntityModel, name: &str, f: impl FnOnce(&mut Part)) {
    if let Some(p) = m.part_mut(name) {
        f(p);
    }
}

/// `setRotationAngles` vanilla selon le type.
pub fn animate(m: &mut EntityModel, type_name: &str, a: &Anim) {
    let t = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
    let (ls, la) = (a.limb_swing, a.limb_amount);
    let hy = a.net_head_yaw.to_radians();
    let hp = a.head_pitch.to_radians();
    match t {
        "pig" | "cow" | "mooshroom" | "sheep" => {
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            if t == "sheep" && a.eat_ticks > 0.0 {
                // SheepModel.setLivingAnimations : tête baissée vers l'herbe, mâchonnement.
                let (k, pt) = (a.eat_ticks, 0.0);
                let down = if (4.0..=36.0).contains(&k) {
                    1.0
                } else if k < 4.0 {
                    k / 4.0
                } else {
                    -(k - 40.0 - pt) / 4.0
                };
                let ang = if k > 4.0 && k <= 36.0 { PI / 5.0 + 0.219_911_5 * ((k - 4.0) / 32.0 * 28.7).sin() } else { PI / 5.0 };
                set(m, "head", |p| {
                    p.pivot.y = 6.0 + down * 9.0;
                    p.rot.x = ang;
                });
            }
            set(m, "body", |p| p.rot.x = PI / 2.0);
            set(m, "leg_back_right", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
            set(m, "leg_back_left", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
            set(m, "leg_front_right", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
            set(m, "leg_front_left", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
        }
        "chicken" => {
            for n in ["head", "bill", "chin"] {
                set(m, n, |p| {
                    p.rot.x = hp;
                    p.rot.y = hy;
                });
            }
            set(m, "body", |p| p.rot.x = PI / 2.0);
            set(m, "right_leg", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
            set(m, "left_leg", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
            let flap = if a.on_ground { 0.0 } else { ((a.age * 0.6).sin() + 1.0) * 0.5 * 1.0 };
            set(m, "right_wing", |p| p.rot.z = flap);
            set(m, "left_wing", |p| p.rot.z = -flap);
        }
        "creeper" => {
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            set(m, "leg1", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
            set(m, "leg2", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
            set(m, "leg3", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
            set(m, "leg4", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
        }
        "spider" | "cave_spider" => {
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            let q = PI / 4.0;
            let rz = [-q, q, -0.58119464, 0.58119464, -0.58119464, 0.58119464, -q, q];
            let e = std::f32::consts::FRAC_PI_8;
            let ry = [q, -q, e, -e, -e, e, -q, q];
            let f = |ph: f32| -((ls * 0.6662 * 2.0 + ph).cos() * 0.4) * la;
            let g = |ph: f32| ((ls * 0.6662 + ph).sin() * 0.4).abs() * la;
            let dy = [f(0.0), f(PI), f(PI / 2.0), f(PI * 1.5)];
            let dz = [g(0.0), g(PI), g(PI / 2.0), g(PI * 1.5)];
            for i in 0..8 {
                let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
                let name = ["leg1", "leg2", "leg3", "leg4", "leg5", "leg6", "leg7", "leg8"][i];
                set(m, name, |p| {
                    p.rot.z = rz[i] + sign * dz[i / 2];
                    p.rot.y = ry[i] + sign * dy[i / 2];
                });
            }
        }
        "piglin" | "zombified_piglin" => {
            biped_angles(m, t, a);
            // PiglinModel : oreilles qui battent ; bras levés (zombifié agressif) ; admiration (bras gauche levé).
            let f1 = a.age * 0.1 + ls * 0.5;
            let f2 = 0.08 + la * 0.4;
            set(m, "right_ear", |p| p.rot.z = -PI / 6.0 - (f1 * 1.2).cos() * f2);
            set(m, "left_ear", |p| p.rot.z = PI / 6.0 + f1.cos() * f2);
            if t == "zombified_piglin" && a.flags & 4 != 0 {
                let f = (a.swing * PI).sin();
                for (n, s) in [("right_arm", -1.0), ("left_arm", 1.0)] {
                    set(m, n, |p| p.rot = Vec3::new(-PI / 2.25 + f * 1.2, s * (0.1 - f * 0.6), 0.0));
                }
            }
            if a.flags & 8 != 0 {
                set(m, "head", |p| p.rot.x = 0.5);
                set(m, "left_arm", |p| p.rot = Vec3::new(-0.9, 0.5, 0.0));
            }
            for (layer, base) in [("left_sleeve", "left_arm"), ("right_sleeve", "right_arm")] {
                let b = m.part_mut(base).map(|p| (p.pivot, p.rot));
                if let Some((pv, r)) = b {
                    set(m, layer, |p| {
                        p.pivot = pv;
                        p.rot = r;
                    });
                }
            }
        }
        "hoglin" | "zoglin" => {
            set(m, "head", |p| {
                p.rot.y = hy;
                p.rot.x = 0.87266463 - a.swing.min(1.0) * 0.6;
            });
            let ear = -0.6981317 - la * (ls).sin();
            set(m, "right_ear", |p| p.rot.z = ear);
            set(m, "left_ear", |p| p.rot.z = -ear);
            let f = 1.2 * la;
            set(m, "leg_front_left", |p| p.rot.x = ls.cos() * f);
            set(m, "leg_front_right", |p| p.rot.x = (ls + PI).cos() * f);
            set(m, "leg_back_left", |p| p.rot.x = (ls + PI).cos() * f);
            set(m, "leg_back_right", |p| p.rot.x = ls.cos() * f);
        }
        "strider" => {
            let la = la.min(0.25);
            set(m, "body", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
                p.rot.z = 0.1 * (ls * 1.5).sin() * 4.0 * la;
                p.pivot.y = 2.0 - 2.0 * (ls * 1.5).cos() * 2.0 * la;
            });
            let w = ls * 1.5 * 0.5;
            set(m, "left_leg", |p| {
                p.rot.x = w.sin() * 2.0 * la;
                p.rot.z = 0.17453292 * w.cos() * la;
                p.pivot.y = 8.0 + 2.0 * (w + PI).sin() * 2.0 * la;
            });
            set(m, "right_leg", |p| {
                p.rot.x = (w + PI).sin() * 2.0 * la;
                p.rot.z = 0.17453292 * (w + PI).cos() * la;
                p.pivot.y = 8.0 + 2.0 * w.sin() * 2.0 * la;
            });
            // Soies : battent, plus vite quand il a froid.
            let speed = if a.flags & 64 != 0 { 1.0 } else { 0.4 };
            let amp = if a.flags & 64 != 0 { 0.2 } else { 0.1 };
            for (i, (n, base)) in [
                ("right_bottom_bristle", -1.2217305f32),
                ("right_middle_bristle", -1.134464),
                ("right_top_bristle", -0.87266463),
                ("left_top_bristle", 0.87266463),
                ("left_middle_bristle", 1.134464),
                ("left_bottom_bristle", 1.2217305),
            ]
            .into_iter()
            .enumerate()
            {
                let fl = (a.age * speed + i as f32).sin() * amp * base.signum();
                set(m, n, |p| p.rot.z = base + fl);
            }
        }
        "ghast" => {
            for i in 0..9 {
                let name =
                    ["tentacle0", "tentacle1", "tentacle2", "tentacle3", "tentacle4", "tentacle5", "tentacle6", "tentacle7", "tentacle8"]
                        [i];
                set(m, name, |p| p.rot.x = 0.2 * (a.age * 0.3 + i as f32).sin() + 0.4);
            }
        }
        "blaze" => {
            // BlazeModel.setRotationAngles : trois couronnes de 4 bâtons qui tournent.
            let mut f = a.age * PI * -0.1;
            for (i, name) in ROD_NAMES.iter().enumerate().take(4) {
                set(m, name, |p| p.pivot = Vec3::new(f.cos() * 9.0, -2.0 + (((i * 2) as f32 + a.age) * 0.25).cos(), f.sin() * 9.0));
                f += 1.0;
            }
            f = PI / 4.0 + a.age * PI * 0.03;
            for (i, name) in ROD_NAMES.iter().enumerate().skip(4).take(4) {
                set(m, name, |p| p.pivot = Vec3::new(f.cos() * 7.0, 2.0 + (((i * 2) as f32 + a.age) * 0.25).cos(), f.sin() * 7.0));
                f += 1.0;
            }
            f = 0.47123894 + a.age * PI * -0.05;
            for (i, name) in ROD_NAMES.iter().enumerate().skip(8) {
                set(m, name, |p| p.pivot = Vec3::new(f.cos() * 5.0, 11.0 + ((i as f32 * 1.5 + a.age) * 0.5).cos(), f.sin() * 5.0));
                f += 1.0;
            }
            set(m, "head", |p| {
                p.rot.y = hy;
                p.rot.x = hp;
            });
        }
        "magma_cube" => {
            let f = a.squish.max(0.0);
            for (i, n) in SEGMENTS.iter().enumerate() {
                set(m, n, |p| p.pivot.y = -(4.0 - i as f32) * f * 1.7);
            }
        }
        "bat" => {
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            set(m, "body", |p| p.rot.x = PI / 4.0 + (a.age * 0.1).cos() * 0.15);
            let w = (a.age * 1.3).cos() * PI * 0.25;
            set(m, "right_wing", |p| p.rot.y = w);
            set(m, "left_wing", |p| p.rot.y = -w);
            set(m, "right_wing_tip", |p| p.rot.y = w * 0.5);
            set(m, "left_wing_tip", |p| p.rot.y = -w * 0.5);
        }
        "squid" => {
            // Angle des tentacules (`tentacleAngle`) approché par la phase de nage.
            let ang = ((a.age * 0.1).sin().abs() * PI * 0.25).max(0.0);
            for n in TENTACLES {
                set(m, n, |p| p.rot.x = ang);
            }
        }
        "wolf" => {
            let sitting = a.flags & 32 != 0;
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            let tamed = a.flags & 16 != 0;
            let tail = if tamed { 1.5393804 - 0.2 } else { PI / 5.0 };
            if sitting {
                set(m, "mane", |p| {
                    p.pivot = Vec3::new(-1.0, 16.0, -3.0);
                    p.rot.x = PI * 2.0 / 5.0;
                });
                set(m, "body", |p| {
                    p.pivot = Vec3::new(0.0, 18.0, 0.0);
                    p.rot.x = PI / 4.0;
                });
                set(m, "tail", |p| {
                    p.pivot = Vec3::new(-1.0, 21.0, 6.0);
                    p.rot.x = tail;
                });
                set(m, "leg_back_right", |p| {
                    p.pivot = Vec3::new(-2.5, 22.7, 2.0);
                    p.rot.x = PI * 1.5;
                });
                set(m, "leg_back_left", |p| {
                    p.pivot = Vec3::new(0.5, 22.7, 2.0);
                    p.rot.x = PI * 1.5;
                });
                set(m, "leg_front_right", |p| {
                    p.pivot = Vec3::new(-2.49, 17.0, -4.0);
                    p.rot.x = 5.811947;
                });
                set(m, "leg_front_left", |p| {
                    p.pivot = Vec3::new(0.51, 17.0, -4.0);
                    p.rot.x = 5.811947;
                });
            } else {
                set(m, "body", |p| p.rot.x = PI / 2.0);
                set(m, "mane", |p| p.rot.x = PI / 2.0);
                set(m, "leg_back_right", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
                set(m, "leg_back_left", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
                set(m, "leg_front_right", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la);
                set(m, "leg_front_left", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la);
                let wag = if a.flags & 4 != 0 { 0.0 } else { (ls * 0.6662).cos() * 1.4 * la };
                set(m, "tail", |p| {
                    p.rot.x = tail;
                    p.rot.y = wag;
                });
            }
        }
        "silverfish" => {
            for (i, n) in SILVER.iter().enumerate() {
                let ph = a.age * 0.9 + i as f32 * 0.15 * PI;
                let k = (i as f32 - 2.0).abs();
                set(m, n, |p| {
                    p.rot.y = ph.cos() * PI * 0.05 * (1.0 + k);
                    p.pivot.x = ph.sin() * PI * 0.2 * k;
                });
            }
            let r0 = m.part_mut(SILVER[2]).map(|p| (p.rot.y, p.pivot.x));
            if let Some((ry, px)) = r0 {
                set(m, "layer0", |p| {
                    p.rot.y = ry;
                    p.pivot.x = px;
                });
            }
            let r4 = m.part_mut(SILVER[4]).map(|p| (p.rot.y, p.pivot.x));
            if let Some((ry, px)) = r4 {
                set(m, "layer1", |p| {
                    p.rot.y = ry;
                    p.pivot.x = px;
                });
            }
            let r1 = m.part_mut(SILVER[1]).map(|p| (p.rot.y, p.pivot.x));
            if let Some((ry, px)) = r1 {
                set(m, "layer2", |p| {
                    p.rot.y = ry;
                    p.pivot.x = px;
                });
            }
        }
        "witch" => {
            set(m, "head", |p| {
                p.rot.x = hp;
                p.rot.y = hy;
            });
            set(m, "right_leg", |p| p.rot.x = (ls * 0.6662).cos() * 1.4 * la * 0.5);
            set(m, "left_leg", |p| p.rot.x = (ls * 0.6662 + PI).cos() * 1.4 * la * 0.5);
            // WitchModel : le nez remue.
            set(m, "nose", |p| p.pivot = Vec3::new(0.0, -2.0, 0.0) + Vec3::new((a.age * 0.3).sin() * 0.3, 0.0, 0.0));
        }
        "slime" | "slime_outer" => {}
        _ => biped_angles(m, t, a),
    }
}

/// `BipedModel.setRotationAngles` (+ variantes zombie, squelette, enderman).
fn biped_angles(m: &mut EntityModel, t: &str, a: &Anim) {
    let (ls, la) = (a.limb_swing, a.limb_amount);
    let (hy, hp) = (a.net_head_yaw.to_radians(), a.head_pitch.to_radians());
    for n in ["head", "hat"] {
        set(m, n, |p| {
            p.rot.y = hy;
            p.rot.x = hp;
        });
    }
    let arm_x = |ph: f32| (ls * 0.6662 + ph).cos() * 2.0 * la * 0.5;
    set(m, "right_arm", |p| p.rot = Vec3::new(arm_x(PI), 0.0, 0.0));
    set(m, "left_arm", |p| p.rot = Vec3::new(arm_x(0.0), 0.0, 0.0));
    set(m, "right_leg", |p| p.rot = Vec3::new((ls * 0.6662).cos() * 1.4 * la, 0.0, 0.0));
    set(m, "left_leg", |p| p.rot = Vec3::new((ls * 0.6662 + PI).cos() * 1.4 * la, 0.0, 0.0));
    // Coup de bras (func_230486_a_).
    if a.swing > 0.0 {
        let s = a.swing;
        let body_y = (s.sqrt() * PI * 2.0).sin() * 0.2;
        set(m, "body", |p| p.rot.y = body_y);
        set(m, "right_arm", |p| {
            p.pivot.z = body_y.sin() * 5.0;
            p.pivot.x = -body_y.cos() * 5.0;
            p.rot.y += body_y;
        });
        set(m, "left_arm", |p| {
            p.pivot.z = -body_y.sin() * 5.0;
            p.pivot.x = body_y.cos() * 5.0;
            p.rot.y += body_y;
            p.rot.x += body_y;
        });
        let mut f1 = 1.0 - s;
        f1 *= f1;
        f1 *= f1;
        f1 = 1.0 - f1;
        let f2 = (f1 * PI).sin();
        let f3 = (s * PI).sin() * -(hp - 0.7) * 0.75;
        set(m, "right_arm", |p| {
            p.rot.x -= f2 * 1.2 + f3;
            p.rot.y += body_y * 2.0;
            p.rot.z += (s * PI).sin() * -0.4;
        });
    }
    if a.sneaking {
        set(m, "body", |p| p.rot.x = 0.5);
        for n in ["right_arm", "left_arm"] {
            set(m, n, |p| {
                p.rot.x += 0.4;
                p.pivot.y = 5.2;
            });
        }
        for n in ["right_leg", "left_leg"] {
            set(m, n, |p| {
                p.pivot.z = 4.0;
                p.pivot.y = 12.2;
            });
        }
        for n in ["head", "hat"] {
            set(m, n, |p| p.pivot.y = 4.2);
        }
        set(m, "body", |p| p.pivot.y = 3.2);
    }
    match t {
        "zombie" | "husk" | "drowned" => {
            // ModelHelper.func_239105_a_ : bras tendus (agressif) + balancement.
            let f = (a.swing * PI).sin();
            let f1 = ((1.0 - (1.0 - a.swing) * (1.0 - a.swing)) * PI).sin();
            let f2 = -PI / 2.25;
            set(m, "right_arm", |p| p.rot = Vec3::new(f2 + f * 1.2 - f1 * 0.4, -(0.1 - f * 0.6), 0.0));
            set(m, "left_arm", |p| p.rot = Vec3::new(f2 + f * 1.2 - f1 * 0.4, 0.1 - f * 0.6, 0.0));
        }
        "skeleton" | "stray" | "wither_skeleton" => {}
        "enderman" => {
            for n in ["right_arm", "left_arm", "right_leg", "left_leg"] {
                set(m, n, |p| p.rot.x = (p.rot.x * 0.5).clamp(-0.4, 0.4));
            }
            set(m, "body", |p| {
                p.rot.x = 0.0;
                p.pivot = Vec3::new(0.0, -14.0, 0.0);
            });
            set(m, "right_arm", |p| p.pivot = Vec3::new(-5.0, -12.0, 0.0));
            set(m, "left_arm", |p| p.pivot = Vec3::new(5.0, -12.0, 0.0));
            set(m, "right_leg", |p| p.pivot = Vec3::new(-2.0, -5.0, 0.0));
            set(m, "left_leg", |p| p.pivot = Vec3::new(2.0, -5.0, 0.0));
            for n in ["head", "hat"] {
                set(m, n, |p| p.pivot = Vec3::new(0.0, -13.0, 0.0));
            }
        }
        _ => {}
    }
    // Balancement au repos (ModelHelper.func_239101_a_).
    let (c, s) = ((a.age * 0.09).cos() * 0.05 + 0.05, (a.age * 0.067).sin() * 0.05);
    set(m, "right_arm", |p| {
        p.rot.z += c;
        p.rot.x += s;
    });
    set(m, "left_arm", |p| {
        p.rot.z -= c;
        p.rot.x -= s;
    });
    // Calques du joueur : copient la partie de base.
    for (layer, base) in [
        ("jacket", "body"),
        ("right_sleeve", "right_arm"),
        ("left_sleeve", "left_arm"),
        ("right_pants", "right_leg"),
        ("left_pants", "left_leg"),
    ] {
        let b = m.part_mut(base).map(|p| (p.pivot, p.rot));
        if let Some((pv, r)) = b {
            set(m, layer, |p| {
                p.pivot = pv;
                p.rot = r;
            });
        }
    }
}

/// `EnderDragonRenderer.DragonModel` 1.16.5 (texture 256×256). Le cou et la queue réutilisent la
/// partie `spine` (rendue 5 + 12 fois par `EntityRenderer::dragon`) ; les ailes, pattes et pieds
/// sont des enfants. Les côtés gauche (`left_*`) sont en miroir.
pub fn dragon_model() -> EntityModel {
    let z = -16.0;
    let mut parts = vec![
        Part::new("head", [0.0, 0.0, 0.0])
            .cube(176.0, 44.0, [-6.0, -1.0, -8.0 + z], [12.0, 5.0, 16.0], 0.0)
            .cube(112.0, 30.0, [-8.0, -8.0, 6.0 + z], [16.0, 16.0, 16.0], 0.0)
            .mcube(0.0, 0.0, [-5.0, -12.0, 12.0 + z], [2.0, 4.0, 6.0], 0.0)
            .mcube(112.0, 0.0, [-5.0, -3.0, -6.0 + z], [2.0, 2.0, 4.0], 0.0)
            .cube(0.0, 0.0, [3.0, -12.0, 12.0 + z], [2.0, 4.0, 6.0], 0.0)
            .cube(112.0, 0.0, [3.0, -3.0, -6.0 + z], [2.0, 2.0, 4.0], 0.0),
        Part::new("jaw", [0.0, 4.0, 8.0 + z]).child("head").cube(176.0, 65.0, [-6.0, 0.0, -16.0], [12.0, 4.0, 16.0], 0.0),
        Part::new("spine", [0.0, 0.0, 0.0]).cube(192.0, 104.0, [-5.0, -5.0, -5.0], [10.0, 10.0, 10.0], 0.0).cube(
            48.0,
            0.0,
            [-1.0, -9.0, -3.0],
            [2.0, 4.0, 6.0],
            0.0,
        ),
        Part::new("body", [0.0, 4.0, 8.0])
            .cube(0.0, 0.0, [-12.0, 0.0, -16.0], [24.0, 24.0, 64.0], 0.0)
            .cube(220.0, 53.0, [-1.0, -6.0, -10.0], [2.0, 6.0, 12.0], 0.0)
            .cube(220.0, 53.0, [-1.0, -6.0, 10.0], [2.0, 6.0, 12.0], 0.0)
            .cube(220.0, 53.0, [-1.0, -6.0, 30.0], [2.0, 6.0, 12.0], 0.0),
    ];
    for (side, s) in [("left", 1.0f32), ("right", -1.0)] {
        let n = |p: &str| -> &'static str {
            match (side, p) {
                ("left", "wing") => "left_wing",
                ("left", "wing_tip") => "left_wing_tip",
                ("left", "front_leg") => "left_front_leg",
                ("left", "front_leg_tip") => "left_front_leg_tip",
                ("left", "front_foot") => "left_front_foot",
                ("left", "hind_leg") => "left_hind_leg",
                ("left", "hind_leg_tip") => "left_hind_leg_tip",
                ("left", "hind_foot") => "left_hind_foot",
                ("right", "wing") => "right_wing",
                ("right", "wing_tip") => "right_wing_tip",
                ("right", "front_leg") => "right_front_leg",
                ("right", "front_leg_tip") => "right_front_leg_tip",
                ("right", "front_foot") => "right_front_foot",
                ("right", "hind_leg") => "right_hind_leg",
                ("right", "hind_leg_tip") => "right_hind_leg_tip",
                _ => "right_hind_foot",
            }
        };
        let left = s > 0.0;
        let bx = if left { 0.0 } else { -56.0 };
        let mut wing = Part::new(n("wing"), [12.0 * s, 5.0, 2.0]);
        let mut tip = Part::new(n("wing_tip"), [56.0 * s, 0.0, 0.0]).child(n("wing"));
        if left {
            wing =
                wing.mcube(112.0, 88.0, [bx, -4.0, -4.0], [56.0, 8.0, 8.0], 0.0).mcube(-56.0, 88.0, [bx, 0.0, 2.0], [56.0, 0.0, 56.0], 0.0);
            tip = tip.mcube(112.0, 136.0, [bx, -2.0, -2.0], [56.0, 4.0, 4.0], 0.0).mcube(
                -56.0,
                144.0,
                [bx, 0.0, 2.0],
                [56.0, 0.0, 56.0],
                0.0,
            );
        } else {
            wing =
                wing.cube(112.0, 88.0, [bx, -4.0, -4.0], [56.0, 8.0, 8.0], 0.0).cube(-56.0, 88.0, [bx, 0.0, 2.0], [56.0, 0.0, 56.0], 0.0);
            tip =
                tip.cube(112.0, 136.0, [bx, -2.0, -2.0], [56.0, 4.0, 4.0], 0.0).cube(-56.0, 144.0, [bx, 0.0, 2.0], [56.0, 0.0, 56.0], 0.0);
        }
        parts.push(wing);
        parts.push(tip);
        parts.push(Part::new(n("front_leg"), [12.0 * s, 20.0, 2.0]).cube(112.0, 104.0, [-4.0, -4.0, -4.0], [8.0, 24.0, 8.0], 0.0));
        parts.push(Part::new(n("front_leg_tip"), [0.0, 20.0, -1.0]).child(n("front_leg")).cube(
            226.0,
            138.0,
            [-3.0, -1.0, -3.0],
            [6.0, 24.0, 6.0],
            0.0,
        ));
        parts.push(Part::new(n("front_foot"), [0.0, 23.0, 0.0]).child(n("front_leg_tip")).cube(
            144.0,
            104.0,
            [-4.0, 0.0, -12.0],
            [8.0, 4.0, 16.0],
            0.0,
        ));
        parts.push(Part::new(n("hind_leg"), [16.0 * s, 16.0, 42.0]).cube(0.0, 0.0, [-8.0, -4.0, -8.0], [16.0, 32.0, 16.0], 0.0));
        parts.push(Part::new(n("hind_leg_tip"), [0.0, 32.0, -4.0]).child(n("hind_leg")).cube(
            196.0,
            0.0,
            [-6.0, -2.0, 0.0],
            [12.0, 32.0, 12.0],
            0.0,
        ));
        parts.push(Part::new(n("hind_foot"), [0.0, 31.0, 4.0]).child(n("hind_leg_tip")).cube(
            112.0,
            0.0,
            [-9.0, 0.0, -20.0],
            [18.0, 6.0, 24.0],
            0.0,
        ));
    }
    EntityModel { texture: "entity/enderdragon/dragon", tex_w: 256.0, tex_h: 256.0, parts, baby: BIPED_BABY, death_rot: 0.0, shadow: 0.5 }
}

/// `EnderCrystalRenderer` (texture 64×32) : verre (0,0), cœur (32,0), socle (0,16).
pub fn crystal_model() -> EntityModel {
    EntityModel {
        texture: "entity/end_crystal/end_crystal",
        tex_w: 64.0,
        tex_h: 32.0,
        parts: vec![
            Part::new("glass", [0.0, 0.0, 0.0]).cube(0.0, 0.0, [-4.0, -4.0, -4.0], [8.0, 8.0, 8.0], 0.0),
            Part::new("cube", [0.0, 0.0, 0.0]).cube(32.0, 0.0, [-4.0, -4.0, -4.0], [8.0, 8.0, 8.0], 0.0),
            Part::new("base", [0.0, 0.0, 0.0]).cube(0.0, 16.0, [-6.0, 0.0, -6.0], [12.0, 4.0, 12.0], 0.0),
        ],
        baby: BIPED_BABY,
        death_rot: 0.0,
        shadow: 0.5,
    }
}

/// Sommet émis par `emit_cube` (espace monde relatif à la caméra).
#[derive(Clone, Copy, Debug)]
pub struct CubeVertex {
    pub pos: Vec3,
    pub uv: [f32; 2],
    pub normal: Vec3,
}

/// Quads d'un `ModelBox` vanilla (UV et miroir identiques), transformés par `m`.
pub fn emit_cube(out: &mut Vec<[CubeVertex; 4]>, m: &Mat4, c: &Cube, tw: f32, th: f32) {
    let (w, h, d) = (c.s[0], c.s[1], c.s[2]);
    let (mut x, mut y, mut z) = (c.o[0], c.o[1], c.o[2]);
    let (mut f, mut f1, mut f2) = (x + w, y + h, z + d);
    x -= c.grow;
    y -= c.grow;
    z -= c.grow;
    f += c.grow;
    f1 += c.grow;
    f2 += c.grow;
    if c.mirror {
        std::mem::swap(&mut x, &mut f);
    }
    let v7 = [x, y, z];
    let v = [f, y, z];
    let v1 = [f, f1, z];
    let v2 = [x, f1, z];
    let v3 = [x, y, f2];
    let v4 = [f, y, f2];
    let v5 = [f, f1, f2];
    let v6 = [x, f1, f2];
    let (u, vv) = (c.u, c.v);
    let f4 = u;
    let f5 = u + d;
    let f6 = u + d + w;
    let f7 = u + d + w + w;
    let f8 = u + d + w + d;
    let f9 = u + d + w + d + w;
    let f10 = vv;
    let f11 = vv + d;
    let f12 = vv + d + h;
    type Face = ([[f32; 3]; 4], f32, f32, f32, f32, [f32; 3]);
    let quads: [Face; 6] = [
        ([v4, v3, v7, v], f5, f10, f6, f11, [0.0, -1.0, 0.0]),
        ([v1, v2, v6, v5], f6, f11, f7, f10, [0.0, 1.0, 0.0]),
        ([v7, v3, v6, v2], f4, f11, f5, f12, [-1.0, 0.0, 0.0]),
        ([v, v7, v2, v1], f5, f11, f6, f12, [0.0, 0.0, -1.0]),
        ([v4, v, v1, v5], f6, f11, f8, f12, [1.0, 0.0, 0.0]),
        ([v3, v4, v5, v6], f8, f11, f9, f12, [0.0, 0.0, 1.0]),
    ];
    let nm = Mat3::from_mat4(*m);
    for (p, u1, v1u, u2, v2u, n) in quads {
        let uvs = [[u2 / tw, v1u / th], [u1 / tw, v1u / th], [u1 / tw, v2u / th], [u2 / tw, v2u / th]];
        let mut nn = Vec3::from(n);
        if c.mirror {
            nn.x = -nn.x;
        }
        let normal = (nm * nn).normalize_or_zero();
        let mut q = [0, 1, 2, 3].map(|i| CubeVertex { pos: m.transform_point3(Vec3::from(p[i]) / 16.0), uv: uvs[i], normal });
        if c.mirror {
            q.reverse();
        }
        out.push(q);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(q: &[CubeVertex; 4]) -> f32 {
        (q[1].pos - q[0].pos).cross(q[3].pos - q[0].pos).length()
    }

    #[test]
    fn ghast_tentacles_follow_java_random_1660() {
        let m = model_for("ghast").unwrap();
        let lens: Vec<f32> = m.parts.iter().filter(|p| p.name.starts_with("tentacle")).map(|p| p.cubes[0].s[1]).collect();
        assert_eq!(lens.len(), 9);
        assert!(lens.iter().all(|l| (8.0..=14.0).contains(l)));
        // Parent : les oreilles du piglin suivent la tête.
        let mut p = model_for("piglin").unwrap();
        p.part_mut("head").unwrap().rot.y = 1.0;
        let ear = p.parts.iter().find(|q| q.name == "left_ear").unwrap().clone();
        assert_ne!(p.part_matrix(&ear), ear.matrix());
    }

    #[test]
    fn all_mobs_have_models_and_cube_uvs_in_texture() {
        for t in [
            "player",
            "zombie",
            "skeleton",
            "creeper",
            "spider",
            "enderman",
            "pig",
            "cow",
            "sheep",
            "chicken",
            "piglin",
            "zombified_piglin",
            "hoglin",
            "zoglin",
            "strider",
            "ghast",
            "blaze",
            "magma_cube",
            "slime",
            "slime_outer",
            "witch",
            "bat",
            "squid",
            "wolf",
            "silverfish",
            "wither_skeleton",
            "stray",
            "husk",
            "drowned",
            "cave_spider",
        ] {
            let mut m = model_for(t).unwrap_or_else(|| panic!("{t}"));
            animate(&mut m, t, &Anim { limb_swing: 1.0, limb_amount: 0.5, age: 10.0, swing: 0.3, ..Default::default() });
            let mut quads = Vec::new();
            for p in &m.parts {
                for c in &p.cubes {
                    emit_cube(&mut quads, &m.part_matrix(p), c, m.tex_w, m.tex_h);
                }
            }
            assert!(!quads.is_empty());
            for q in &quads {
                // Faces d'aire nulle (soies planes du strider, crinière du hoglin) : UV hors texture sans effet.
                if (q[0].pos - q[2].pos).length_squared() < 1e-12 || (q[1].pos - q[3].pos).length_squared() < 1e-12 || area(q) < 1e-9 {
                    continue;
                }
                for v in q {
                    assert!(v.uv[0] >= 0.0 && v.uv[0] <= 1.0 && v.uv[1] >= 0.0 && v.uv[1] <= 1.0, "{t} uv {:?}", v.uv);
                }
            }
        }
        assert!(model_for("boat").is_none());
    }
}
