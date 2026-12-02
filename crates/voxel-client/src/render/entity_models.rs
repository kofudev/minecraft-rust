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
}

impl Part {
    fn new(name: &'static str, pivot: [f32; 3]) -> Self {
        Part { name, pivot: Vec3::from(pivot), rot: Vec3::ZERO, cubes: Vec::new(), head: false, visible: true }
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

/// Modèle vanilla d'un type d'entité vivante (None = pas de modèle connu).
pub fn model_for(type_name: &str) -> Option<EntityModel> {
    let t = type_name.strip_prefix("minecraft:").unwrap_or(type_name);
    Some(match t {
        "player" => biped("entity/steve", 64.0, true),
        "zombie" | "husk" | "drowned" => {
            let mut m = biped("entity/zombie/zombie", 64.0, false);
            if t == "husk" {
                m.texture = "entity/zombie/husk";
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

    #[test]
    fn all_mobs_have_models_and_cube_uvs_in_texture() {
        for t in ["player", "zombie", "skeleton", "creeper", "spider", "enderman", "pig", "cow", "sheep", "chicken"] {
            let mut m = model_for(t).unwrap_or_else(|| panic!("{t}"));
            animate(&mut m, t, &Anim { limb_swing: 1.0, limb_amount: 0.5, age: 10.0, swing: 0.3, ..Default::default() });
            let mut quads = Vec::new();
            for p in &m.parts {
                for c in &p.cubes {
                    emit_cube(&mut quads, &p.matrix(), c, m.tex_w, m.tex_h);
                }
            }
            assert!(!quads.is_empty());
            for q in &quads {
                for v in q {
                    assert!(v.uv[0] >= 0.0 && v.uv[0] <= 1.0 && v.uv[1] >= 0.0 && v.uv[1] <= 1.0, "{t} uv {:?}", v.uv);
                }
            }
        }
        assert!(model_for("boat").is_none());
    }
}
