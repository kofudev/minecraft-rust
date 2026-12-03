//! Physique du joueur et des entités, reproduction de `LivingEntity.travel`, `PlayerEntity.travel`,
//! `Entity.move` et `Entity.getAllowedMovement` de Minecraft Java 1.16.5 (noms MCP).
//!
//! CONTRAT client : ce module est utilisé tel quel par le client pour prédire le joueur local
//! (le serveur re-simule `Entity.move` avec les mêmes collisions pour valider les positions).
//!
//! Ordre d'un tick joueur (comme `ClientPlayerEntity.tick`) :
//! pose → fluides (`baseTick`) → entrées (×0.3 accroupi, ×0.98) → vol vertical / plongée →
//! vitesses < 0.003 annulées → saut → `travel` → atterrissage désactive le vol.
use crate::block_info::{info, Landing};
use glam::DVec3;
use voxel_core::registry::flags;
use voxel_core::{registry, Aabb, Axis, BlockGetter, BlockPos, Direction};

/// Gravité vanilla des entités vivantes (blocs/tick²).
pub const GRAVITY: f64 = 0.08;
/// Traînée verticale.
pub const VERTICAL_DRAG: f64 = 0.98f32 as f64;
/// Hauteur de marche (step height) des joueurs et de la plupart des mobs.
pub const STEP_HEIGHT: f64 = 0.6f32 as f64;
/// Impulsion de saut (`0.42F`).
pub const JUMP_POWER: f64 = 0.42f32 as f64;
/// Seuil de saut dans un fluide (`func_233579_cu_` : 0.4 pour un joueur).
const FLUID_JUMP_THRESHOLD: f64 = 0.4;

/// Entrées de mouvement d'un tick.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct MoveInput {
    /// -1..1 (avant positif).
    pub forward: f32,
    /// -1..1 (gauche positif, comme vanilla moveStrafing).
    pub strafe: f32,
    pub jump: bool,
    pub sneak: bool,
    pub sprint: bool,
}

/// Capacités (mode de jeu).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Abilities {
    pub may_fly: bool,
    pub flying: bool,
    pub fly_speed: f32,
    pub walk_speed: f32,
}

impl Default for Abilities {
    fn default() -> Self {
        Self { may_fly: false, flying: false, fly_speed: 0.05, walk_speed: 0.1 }
    }
}

/// Atterrissage survenu pendant le tick (pour les dégâts de chute côté serveur).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Landed {
    pub fall_distance: f32,
    /// Multiplicateur de dégâts du bloc (slime 0, foin/miel 0.2, lit 0.5).
    pub damage_multiplier: f32,
}

/// État physique d'un joueur.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayerBody {
    /// Position des pieds.
    pub pos: DVec3,
    pub vel: DVec3,
    /// Degrés vanilla (0 = sud).
    pub yaw: f32,
    pub pitch: f32,
    pub on_ground: bool,
    pub horizontal_collision: bool,
    pub in_water: bool,
    pub in_lava: bool,
    /// Pose accroupie (hitbox 1.5) : touche accroupir sans voler, ou plafond trop bas.
    pub sneaking: bool,
    pub sprinting: bool,
    /// Distance de chute accumulée (dégâts côté serveur).
    pub fall_distance: f32,
    pub vertical_collision: bool,
    /// Délai anti-répétition du saut (`jumpTicks`).
    pub jump_ticks: u8,
    /// Hauteur d'eau / de lave au-dessus des pieds (`eyesFluidLevel`).
    pub water_height: f64,
    pub lava_height: f64,
    /// Sur une échelle / liane / échafaudage.
    pub on_ladder: bool,
    /// Utilisation d'un objet (manger, arc) : déplacement ×0.2. À renseigner par l'appelant.
    pub using_item: bool,
    /// Multiplicateur de mouvement en attente (toile d'araignée, buisson de baies).
    pub stuck_speed: DVec3,
    /// Atterrissage du dernier tick (rempli par `tick_player`).
    pub landed: Option<Landed>,
    /// Bonus de saut de l'effet « Saut amélioré » (0.1 × (niveau + 1)), posé par l'appelant.
    pub jump_boost: f32,
    /// Mode spectateur (`Entity.noClip`) : traverse les blocs, ignore les fluides, ne tombe pas.
    pub no_clip: bool,
}

impl PlayerBody {
    pub const WIDTH: f64 = 0.6;
    pub const HEIGHT: f64 = 1.8;
    pub const SNEAK_HEIGHT: f64 = 1.5;
    pub const EYE_HEIGHT: f64 = 1.62;
    pub const SNEAK_EYE_HEIGHT: f64 = 1.27;

    pub fn new(pos: DVec3) -> Self {
        Self {
            pos,
            vel: DVec3::ZERO,
            yaw: 0.0,
            pitch: 0.0,
            on_ground: false,
            horizontal_collision: false,
            in_water: false,
            in_lava: false,
            sneaking: false,
            sprinting: false,
            fall_distance: 0.0,
            vertical_collision: false,
            jump_ticks: 0,
            water_height: 0.0,
            lava_height: 0.0,
            on_ladder: false,
            using_item: false,
            stuck_speed: DVec3::ZERO,
            landed: None,
            jump_boost: 0.0,
            no_clip: false,
        }
    }
    pub fn height(&self) -> f64 {
        if self.sneaking {
            Self::SNEAK_HEIGHT
        } else {
            Self::HEIGHT
        }
    }
    pub fn aabb(&self) -> Aabb {
        Aabb::for_entity(self.pos, Self::WIDTH, self.height())
    }
    pub fn eye_height(&self) -> f64 {
        if self.sneaking {
            Self::SNEAK_EYE_HEIGHT
        } else {
            Self::EYE_HEIGHT
        }
    }
    pub fn eye_pos(&self) -> DVec3 {
        self.pos + DVec3::new(0.0, self.eye_height(), 0.0)
    }
    /// Vecteur de visée unitaire (convention vanilla `getVectorForRotation`).
    pub fn look_dir(&self) -> DVec3 {
        look_vector(self.yaw, self.pitch)
    }
}

/// Vecteur de visée vanilla pour (yaw, pitch) en degrés.
pub fn look_vector(yaw: f32, pitch: f32) -> DVec3 {
    let f = pitch.to_radians();
    let f1 = -yaw.to_radians();
    let f2 = f1.cos();
    let f3 = f1.sin();
    let f4 = f.cos();
    let f5 = f.sin();
    DVec3::new((f3 * f4) as f64, (-f5) as f64, (f2 * f4) as f64)
}

// ------------------------------------------------------------------ collisions

#[inline]
fn hmag(v: DVec3) -> f64 {
    v.x * v.x + v.z * v.z
}

/// Boîtes de collision de blocs intersectant `area` (chunks non chargés = pleins).
fn gather<W: BlockGetter + ?Sized>(world: &W, area: &Aabb, out: &mut Vec<Aabb>) {
    out.clear();
    world.collect_collisions(area, out);
}

/// Vrai si aucune boîte de bloc n'intersecte `aabb`.
pub fn no_collision<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb) -> bool {
    let mut v = Vec::new();
    gather(world, aabb, &mut v);
    v.is_empty()
}

fn clip(boxes: &[Aabb], moving: &Aabb, axis: Axis, mut d: f64) -> f64 {
    if d.abs() < 1.0e-7 {
        return 0.0;
    }
    for b in boxes {
        d = moving.clip_axis(b, axis, d);
        if d.abs() < 1.0e-7 {
            return 0.0;
        }
    }
    d
}

/// `Entity.collideBoundingBox` : Y d'abord, puis l'axe horizontal de plus petit mouvement en dernier.
pub fn collide_simple<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb, delta: DVec3) -> DVec3 {
    if delta.length_squared() == 0.0 {
        return delta;
    }
    // Borne de sûreté (aucun mouvement légitime n'atteint 64 blocs/tick).
    let delta = delta.clamp(DVec3::splat(-64.0), DVec3::splat(64.0));
    let mut boxes = Vec::new();
    gather(world, &aabb.expand_towards(delta), &mut boxes);
    let (mut dx, mut dy, mut dz) = (delta.x, delta.y, delta.z);
    let mut bb = *aabb;
    if dy != 0.0 {
        dy = clip(&boxes, &bb, Axis::Y, dy);
        if dy != 0.0 {
            bb = bb.offset(DVec3::new(0.0, dy, 0.0));
        }
    }
    let z_first = dx.abs() < dz.abs();
    if z_first && dz != 0.0 {
        dz = clip(&boxes, &bb, Axis::Z, dz);
        if dz != 0.0 {
            bb = bb.offset(DVec3::new(0.0, 0.0, dz));
        }
    }
    if dx != 0.0 {
        dx = clip(&boxes, &bb, Axis::X, dx);
        if !z_first && dx != 0.0 {
            bb = bb.offset(DVec3::new(dx, 0.0, 0.0));
        }
    }
    if !z_first && dz != 0.0 {
        dz = clip(&boxes, &bb, Axis::Z, dz);
    }
    DVec3::new(dx, dy, dz)
}

/// `Entity.getAllowedMovement` : collisions + montée de marche (`stepHeight`).
pub fn collide<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb, delta: DVec3, step_height: f64, on_ground: bool) -> DVec3 {
    let v = collide_simple(world, aabb, delta);
    let cx = delta.x != v.x;
    let cy = delta.y != v.y;
    let cz = delta.z != v.z;
    let grounded = on_ground || (cy && delta.y < 0.0);
    if step_height > 0.0 && grounded && (cx || cz) {
        let mut v1 = collide_simple(world, aabb, DVec3::new(delta.x, step_height, delta.z));
        let v2 = collide_simple(world, &aabb.expand_towards(DVec3::new(delta.x, 0.0, delta.z)), DVec3::new(0.0, step_height, 0.0));
        if v2.y < step_height {
            let v3 = collide_simple(world, &aabb.offset(v2), DVec3::new(delta.x, 0.0, delta.z)) + v2;
            if hmag(v3) > hmag(v1) {
                v1 = v3;
            }
        }
        if hmag(v1) > hmag(v) {
            return v1 + collide_simple(world, &aabb.offset(v1), DVec3::new(0.0, -v1.y + delta.y, 0.0));
        }
    }
    v
}

/// Résultat d'un déplacement générique d'entité.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MoveOutcome {
    pub moved: DVec3,
    pub collided_x: bool,
    pub collided_z: bool,
    pub horizontal_collision: bool,
    pub vertical_collision: bool,
    pub on_ground: bool,
}

/// Déplacement générique (objets, mobs, blocs qui tombent) sans les règles propres au joueur.
pub fn move_aabb<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb, delta: DVec3, step_height: f64, on_ground: bool) -> MoveOutcome {
    let moved = collide(world, aabb, delta, step_height, on_ground);
    let collided_x = delta.x != moved.x;
    let collided_z = delta.z != moved.z;
    let vertical_collision = delta.y != moved.y;
    MoveOutcome {
        moved,
        collided_x,
        collided_z,
        horizontal_collision: (delta.x - moved.x).abs() >= 1.0e-5 || (delta.z - moved.z).abs() >= 1.0e-5,
        vertical_collision,
        on_ground: vertical_collision && delta.y < 0.0,
    }
}

// ------------------------------------------------------------------ fluides

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FluidKind {
    Water,
    Lava,
}

/// État de fluide d'un bloc (`FluidState`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fluid {
    pub kind: FluidKind,
    /// Quantité 1..8 (8 = source ou chute).
    pub amount: u8,
    pub falling: bool,
    pub source: bool,
}

/// Fluide présent dans un bloc (eau, lave, blocs immergés, algues...).
pub fn fluid_at<W: BlockGetter + ?Sized>(world: &W, pos: BlockPos) -> Option<Fluid> {
    let s = world.get(pos);
    let r = registry();
    if !r.has_flag(s, flags::FLUID) {
        return None;
    }
    let kind = if r.has_flag(s, flags::WATER) { FluidKind::Water } else { FluidKind::Lava };
    match r.prop_int(s, "level") {
        Some(l) if r.block_of(s).name == "water" || r.block_of(s).name == "lava" => {
            if l == 0 {
                Some(Fluid { kind, amount: 8, falling: false, source: true })
            } else if l >= 8 {
                Some(Fluid { kind, amount: 8, falling: true, source: false })
            } else {
                Some(Fluid { kind, amount: (8 - l) as u8, falling: false, source: false })
            }
        }
        _ => Some(Fluid { kind, amount: 8, falling: false, source: true }),
    }
}

/// Hauteur réelle du fluide (`getActualHeight`) : 1 si le même fluide est au-dessus.
pub fn fluid_height<W: BlockGetter + ?Sized>(world: &W, pos: BlockPos, f: &Fluid) -> f32 {
    match fluid_at(world, pos.up()) {
        Some(a) if a.kind == f.kind => 1.0,
        _ => f.amount as f32 / 9.0,
    }
}

fn blocks_motion(state: u16) -> bool {
    !registry().collision_shape(state).is_empty()
}

/// `FlowingFluid.getFlow` : direction du courant.
pub fn fluid_flow<W: BlockGetter + ?Sized>(world: &W, pos: BlockPos, f: &Fluid) -> DVec3 {
    let own = fluid_height(world, pos, f) as f64;
    // getHeight (pas getActualHeight) pour la référence, comme vanilla.
    let own_h = f.amount as f64 / 9.0;
    let _ = own;
    let (mut dx, mut dz) = (0.0f64, 0.0f64);
    for d in Direction::HORIZONTAL {
        let np = pos.relative(d);
        let nf = fluid_at(world, np);
        let same_or_empty = nf.map(|x| x.kind == f.kind).unwrap_or(true);
        if !same_or_empty {
            continue;
        }
        let h = nf.map(|x| x.amount as f64 / 9.0).unwrap_or(0.0);
        let mut f1 = 0.0;
        if h == 0.0 {
            if !blocks_motion(world.get(np)) {
                let below = fluid_at(world, np.down());
                if below.map(|x| x.kind == f.kind).unwrap_or(true) {
                    let hb = below.map(|x| x.amount as f64 / 9.0).unwrap_or(0.0);
                    if hb > 0.0 {
                        f1 = own_h - (hb - 0.8888889f32 as f64);
                    }
                }
            }
        } else if h > 0.0 {
            f1 = own_h - h;
        }
        if f1 != 0.0 {
            let (ox, _, oz) = d.offset();
            dx += ox as f64 * f1;
            dz += oz as f64 * f1;
        }
    }
    let mut v = DVec3::new(dx, 0.0, dz);
    if f.falling {
        for d in Direction::HORIZONTAL {
            let np = pos.relative(d);
            if causes_downward_current(world, np, d, f.kind) || causes_downward_current(world, np.up(), d, f.kind) {
                v = v.normalize_or_zero() + DVec3::new(0.0, -6.0, 0.0);
                break;
            }
        }
    }
    v.normalize_or_zero()
}

fn causes_downward_current<W: BlockGetter + ?Sized>(world: &W, pos: BlockPos, _side: Direction, kind: FluidKind) -> bool {
    if fluid_at(world, pos).map(|x| x.kind == kind).unwrap_or(false) {
        return false;
    }
    let s = world.get(pos);
    let n = registry().block_of(s).name.as_str();
    if n == "ice" || n == "packed_ice" || n == "blue_ice" || n == "frosted_ice" {
        return false;
    }
    registry().is_full_cube(s)
}

/// `Entity.handleFluidAcceleration` : renvoie (présent, hauteur immergée) et applique le courant.
fn handle_fluid<W: BlockGetter + ?Sized>(
    world: &W,
    aabb: &Aabb,
    kind: FluidKind,
    scale: f64,
    vel: &mut DVec3,
    pushed: bool,
) -> (bool, f64) {
    let bb = aabb.inflate(-0.001, -0.001, -0.001);
    let (x0, x1) = (bb.min.x.floor() as i32, bb.max.x.ceil() as i32);
    let (y0, y1) = (bb.min.y.floor() as i32, bb.max.y.ceil() as i32);
    let (z0, z1) = (bb.min.z.floor() as i32, bb.max.z.ceil() as i32);
    let mut depth = 0.0f64;
    let mut found = false;
    let mut push = DVec3::ZERO;
    let mut n = 0;
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                let p = BlockPos::new(x, y, z);
                let Some(f) = fluid_at(world, p) else { continue };
                if f.kind != kind {
                    continue;
                }
                let top = y as f64 + fluid_height(world, p, &f) as f64;
                if top >= bb.min.y {
                    found = true;
                    depth = depth.max(top - bb.min.y);
                    if pushed {
                        let mut flow = fluid_flow(world, p, &f);
                        if depth < 0.4 {
                            flow *= depth;
                        }
                        push += flow;
                        n += 1;
                    }
                }
            }
        }
    }
    if push.length() > 0.0 {
        if n > 0 {
            push /= n as f64;
        }
        push *= scale;
        if vel.x.abs() < 0.003 && vel.z.abs() < 0.003 && push.length() < 0.0045000000000000005 {
            push = push.normalize() * 0.0045000000000000005;
        }
        *vel += push;
    }
    (found, depth)
}

/// Contient un fluide quelconque (`containsAnyLiquid`).
fn contains_liquid<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb) -> bool {
    let (x0, x1) = (aabb.min.x.floor() as i32, aabb.max.x.ceil() as i32);
    let (y0, y1) = (aabb.min.y.floor() as i32, aabb.max.y.ceil() as i32);
    let (z0, z1) = (aabb.min.z.floor() as i32, aabb.max.z.ceil() as i32);
    for x in x0..x1 {
        for y in y0..y1 {
            for z in z0..z1 {
                if fluid_at(world, BlockPos::new(x, y, z)).is_some() {
                    return true;
                }
            }
        }
    }
    false
}

/// `isOffsetPositionInLiquid` vanilla (nom trompeur) : position libre de blocs ET de fluides.
fn is_free<W: BlockGetter + ?Sized>(world: &W, aabb: &Aabb) -> bool {
    no_collision(world, aabb) && !contains_liquid(world, aabb)
}

// ------------------------------------------------------------------ blocs spéciaux

/// Bloc sous les pieds pour l'adhérence (`getPositionUnderneath` : y - 0.5000001).
fn pos_underneath(pos: DVec3) -> BlockPos {
    BlockPos::from_vec(DVec3::new(pos.x, pos.y - 0.5000001, pos.z))
}

/// Bloc « sur lequel » se trouve l'entité (`getOnPosition` : y - 0.2, clôtures/murets en dessous).
pub fn on_position<W: BlockGetter + ?Sized>(world: &W, pos: DVec3) -> BlockPos {
    let p = BlockPos::from_vec(DVec3::new(pos.x, pos.y - 0.2f32 as f64, pos.z));
    if registry().is_air(world.get(p)) {
        let below = p.down();
        let b = world.get(below);
        let k = info(b).kind;
        if matches!(k, crate::block_info::Kind::Fence | crate::block_info::Kind::Wall | crate::block_info::Kind::FenceGate) {
            return below;
        }
    }
    p
}

/// `isOnLadder` : bloc grimpable aux pieds, ou trappe ouverte au-dessus d'une échelle de même orientation.
pub fn is_on_ladder<W: BlockGetter + ?Sized>(world: &W, pos: DVec3) -> bool {
    let p = BlockPos::from_vec(pos);
    let s = world.get(p);
    if info(s).climbable {
        return true;
    }
    if matches!(info(s).kind, crate::block_info::Kind::Trapdoor { .. }) && registry().prop_bool(s, "open") == Some(true) {
        let below = world.get(p.down());
        let r = registry();
        if r.block_of(below).name == "ladder" && r.prop(below, "facing") == r.prop(s, "facing") {
            return true;
        }
    }
    false
}

fn speed_factor<W: BlockGetter + ?Sized>(world: &W, pos: DVec3) -> f64 {
    let f = info(world.get(BlockPos::from_vec(pos))).speed_factor;
    if f == 1.0 {
        info(world.get(pos_underneath(pos))).speed_factor as f64
    } else {
        f as f64
    }
}

fn jump_factor<W: BlockGetter + ?Sized>(world: &W, pos: DVec3) -> f64 {
    let f = info(world.get(BlockPos::from_vec(pos))).jump_factor;
    if f == 1.0 {
        info(world.get(pos_underneath(pos))).jump_factor as f64
    } else {
        f as f64
    }
}

/// Multiplicateur de dégâts de chute du bloc d'atterrissage.
pub fn landing_multiplier<W: BlockGetter + ?Sized>(world: &W, pos: DVec3, sneaking: bool) -> f32 {
    match info(world.get(on_position(world, pos))).landing {
        Landing::Normal => 1.0,
        Landing::Slime => {
            if sneaking {
                1.0
            } else {
                0.0
            }
        }
        Landing::Bed => 0.5,
        Landing::Hay | Landing::Honey => 0.2,
    }
}

/// `MathHelper.epsilonEquals`.
#[inline]
fn eps_eq(a: f64, b: f64) -> bool {
    (b - a).abs() < 1.0e-5
}

// ------------------------------------------------------------------ joueur

/// `Entity.moveRelative` : accélération relative au yaw.
fn move_relative(vel: &mut DVec3, factor: f32, input: DVec3, yaw: f32) {
    let len2 = input.length_squared();
    if len2 < 1.0e-7 {
        return;
    }
    let v = if len2 > 1.0 { input.normalize() } else { input } * factor as f64;
    let rad = yaw * (std::f32::consts::PI / 180.0);
    let s = rad.sin() as f64;
    let c = rad.cos() as f64;
    *vel += DVec3::new(v.x * c - v.z * s, v.y, v.z * c + v.x * s);
}

/// Contexte d'un déplacement joueur.
#[derive(Clone, Copy)]
struct MoveCtx {
    flying: bool,
    /// Touche accroupir (`isSneaking` / `isSteppingCarefully`).
    sneak_key: bool,
}

/// `PlayerEntity.maybeBackOffFromEdge` : accroupi, on ne tombe pas d'un bord.
fn back_off_from_edge<W: BlockGetter + ?Sized>(world: &W, body: &PlayerBody, mut d: DVec3) -> DVec3 {
    let bb = body.aabb();
    let step = STEP_HEIGHT;
    let suitable = body.on_ground
        || ((body.fall_distance as f64) < step && !no_collision(world, &bb.offset(DVec3::new(0.0, body.fall_distance as f64 - step, 0.0))));
    if !suitable {
        return d;
    }
    let dec = |v: &mut f64| {
        if *v < 0.05 && *v >= -0.05 {
            *v = 0.0;
        } else if *v > 0.0 {
            *v -= 0.05;
        } else {
            *v += 0.05;
        }
    };
    let (mut x, mut z) = (d.x, d.z);
    while x != 0.0 && no_collision(world, &bb.offset(DVec3::new(x, -step, 0.0))) {
        dec(&mut x);
    }
    while z != 0.0 && no_collision(world, &bb.offset(DVec3::new(0.0, -step, z))) {
        dec(&mut z);
    }
    while x != 0.0 && z != 0.0 && no_collision(world, &bb.offset(DVec3::new(x, -step, z))) {
        dec(&mut x);
        dec(&mut z);
    }
    d.x = x;
    d.z = z;
    d
}

/// `Entity.move(MoverType.SELF, delta)` pour un joueur.
fn player_move<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody, delta: DVec3, ctx: MoveCtx) {
    let mut delta = delta;
    if body.stuck_speed.length_squared() > 1.0e-7 {
        delta *= body.stuck_speed;
        body.stuck_speed = DVec3::ZERO;
        body.vel = DVec3::ZERO;
    }
    if !ctx.flying && ctx.sneak_key {
        delta = back_off_from_edge(world, body, delta);
    }
    let actual = collide(world, &body.aabb(), delta, STEP_HEIGHT, body.on_ground);
    if actual.length_squared() > 1.0e-7 {
        body.pos += actual;
    }
    body.horizontal_collision = !eps_eq(delta.x, actual.x) || !eps_eq(delta.z, actual.z);
    body.vertical_collision = delta.y != actual.y;
    body.on_ground = body.vertical_collision && delta.y < 0.0;

    // updateFallState (LivingEntity : l'eau annule la chute).
    if !body.in_water {
        let mut tmp = DVec3::ZERO;
        let (w, _) = handle_fluid(world, &body.aabb(), FluidKind::Water, 0.0, &mut tmp, false);
        if w {
            body.fall_distance = 0.0;
        }
    }
    let on_pos = on_position(world, body.pos);
    let on_state = world.get(on_pos);
    if body.on_ground {
        if body.fall_distance > 0.0 {
            body.landed =
                Some(Landed { fall_distance: body.fall_distance, damage_multiplier: landing_multiplier(world, body.pos, ctx.sneak_key) });
        }
        body.fall_distance = 0.0;
    } else if actual.y < 0.0 {
        body.fall_distance -= actual.y as f32;
    }

    // Arrêt sur collision (bizarrerie vanilla conservée : la 2e affectation restaure X).
    let v1 = body.vel;
    if delta.x != actual.x {
        body.vel = DVec3::new(0.0, v1.y, v1.z);
    }
    if delta.z != actual.z {
        body.vel = DVec3::new(v1.x, v1.y, 0.0);
    }
    let landing = info(on_state).landing;
    if delta.y != actual.y {
        // Block.onLanded
        match landing {
            Landing::Slime if !ctx.sneak_key => {
                if body.vel.y < 0.0 {
                    body.vel.y = -body.vel.y;
                }
            }
            Landing::Bed if !ctx.sneak_key => {
                if body.vel.y < 0.0 {
                    body.vel.y = -body.vel.y * 0.66f32 as f64;
                }
            }
            _ => body.vel.y = 0.0,
        }
    }
    if body.on_ground && !ctx.sneak_key && landing == Landing::Slime {
        // SlimeBlock.onEntityWalk
        let d0 = body.vel.y.abs();
        if d0 < 0.1 {
            let d1 = 0.4 + d0 * 0.2;
            body.vel.x *= d1;
            body.vel.z *= d1;
        }
    }
    // doBlockCollisions
    block_collisions(world, body);
    // getSpeedFactor (ignoré en vol).
    if !ctx.flying {
        let f = speed_factor(world, body.pos);
        body.vel.x *= f;
        body.vel.z *= f;
    }
}

fn block_collisions<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody) {
    let bb = body.aabb().inflate(-0.001, -0.001, -0.001);
    let (x0, x1) = (bb.min.x.floor() as i32, bb.max.x.floor() as i32);
    let (y0, y1) = (bb.min.y.floor() as i32, bb.max.y.floor() as i32);
    let (z0, z1) = (bb.min.z.floor() as i32, bb.max.z.floor() as i32);
    for x in x0..=x1 {
        for y in y0..=y1 {
            for z in z0..=z1 {
                let p = BlockPos::new(x, y, z);
                let s = world.get(p);
                let bi = info(s);
                if let Some(m) = bi.stuck {
                    body.fall_distance = 0.0;
                    body.stuck_speed = m;
                } else if bi.landing == Landing::Honey {
                    honey_slide(body, p);
                }
            }
        }
    }
}

/// `HoneyBlockBlock.onEntityCollision` : glissade le long d'une paroi de miel.
fn honey_slide(body: &mut PlayerBody, p: BlockPos) {
    if body.on_ground || body.pos.y > p.y as f64 + 0.9375 - 1.0e-7 || body.vel.y >= -0.08 {
        return;
    }
    let d0 = (p.x as f64 + 0.5 - body.pos.x).abs();
    let d1 = (p.z as f64 + 0.5 - body.pos.z).abs();
    let d2 = 0.4375 + PlayerBody::WIDTH / 2.0;
    if d0 + 1.0e-7 > d2 || d1 + 1.0e-7 > d2 {
        let v = body.vel;
        if v.y < -0.13 {
            let k = -0.05 / v.y;
            body.vel = DVec3::new(v.x * k, -0.05, v.z * k);
        } else {
            body.vel = DVec3::new(v.x, -0.05, v.z);
        }
        body.fall_distance = 0.0;
    }
}

/// `func_233626_a_` : chute lente dans un fluide.
fn fluid_falling(gravity: f64, falling: bool, v: DVec3, sprinting: bool) -> DVec3 {
    if sprinting {
        return v;
    }
    let y = if falling && (v.y - 0.005).abs() >= 0.003 && (v.y - gravity / 16.0).abs() < 0.003 { -0.003 } else { v.y - gravity / 16.0 };
    DVec3::new(v.x, y, v.z)
}

/// Avance la simulation du joueur d'un tick (50 ms).
pub fn tick_player<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody, input: &MoveInput, abilities: &mut Abilities) {
    body.landed = None;
    if !(body.pos.is_finite() && body.vel.is_finite()) {
        body.vel = DVec3::ZERO;
        return;
    }
    if body.no_clip {
        tick_no_clip(body, input, abilities);
        return;
    }
    let flying = abilities.flying && abilities.may_fly;
    abilities.flying = flying;

    // --- Pose (PlayerEntity.updatePose) ---
    let stand = Aabb::for_entity(body.pos, PlayerBody::WIDTH, PlayerBody::HEIGHT).inflate(-1.0e-7, -1.0e-7, -1.0e-7);
    let crouch = Aabb::for_entity(body.pos, PlayerBody::WIDTH, PlayerBody::SNEAK_HEIGHT).inflate(-1.0e-7, -1.0e-7, -1.0e-7);
    let want_crouch = input.sneak && !flying;
    body.sneaking = want_crouch || (!no_collision(world, &stand) && no_collision(world, &crouch));

    // --- baseTick : fluides ---
    let mut vel = body.vel;
    let (in_water, wh) = handle_fluid(world, &body.aabb(), FluidKind::Water, 0.014, &mut vel, !flying);
    let (_, lh) = handle_fluid(world, &body.aabb(), FluidKind::Lava, 0.0023333333333333335, &mut vel, !flying);
    body.vel = vel;
    body.in_water = in_water;
    body.water_height = wh;
    body.lava_height = lh;
    body.in_lava = lh > 0.0;
    if body.in_water {
        body.fall_distance = 0.0;
    }
    if body.in_lava {
        body.fall_distance *= 0.5;
    }

    // --- Entrées ---
    let mut forward = if input.forward.is_finite() { input.forward.clamp(-1.0, 1.0) } else { 0.0 };
    let mut strafe = if input.strafe.is_finite() { input.strafe.clamp(-1.0, 1.0) } else { 0.0 };
    if body.sneaking {
        forward *= 0.3;
        strafe *= 0.3;
    }
    if body.using_item {
        forward *= 0.2;
        strafe *= 0.2;
    }
    // Sprint : avant >= 0.8, pas accroupi, pas d'objet utilisé, arrêt sur collision horizontale ou dans l'eau
    // (la nage rapide 1.13+ n'est pas implémentée). Le client coupe le sprint si faim <= 6.
    body.sprinting =
        input.sprint && forward >= 0.8 && !body.sneaking && !body.using_item && !body.horizontal_collision && (flying || !body.in_water);

    if body.in_water && input.sneak && !flying {
        body.vel.y -= 0.04f32 as f64;
    }
    if flying {
        let j = input.jump as i32 - input.sneak as i32;
        if j != 0 {
            body.vel.y += (j as f32 * abilities.fly_speed * 3.0) as f64;
        }
    }

    // --- LivingEntity.livingTick ---
    if body.jump_ticks > 0 {
        body.jump_ticks -= 1;
    }
    if body.vel.x.abs() < 0.003 {
        body.vel.x = 0.0;
    }
    if body.vel.y.abs() < 0.003 {
        body.vel.y = 0.0;
    }
    if body.vel.z.abs() < 0.003 {
        body.vel.z = 0.0;
    }
    if input.jump && !flying {
        let h = if body.in_lava { body.lava_height } else { body.water_height };
        let in_w = body.in_water && h > 0.0;
        if !in_w || (body.on_ground && h <= FLUID_JUMP_THRESHOLD) {
            if !body.in_lava || (body.on_ground && h <= FLUID_JUMP_THRESHOLD) {
                if (body.on_ground || (in_w && h <= FLUID_JUMP_THRESHOLD)) && body.jump_ticks == 0 {
                    jump(world, body);
                    body.jump_ticks = 10;
                }
            } else {
                body.vel.y += 0.04f32 as f64;
            }
        } else {
            body.vel.y += 0.04f32 as f64;
        }
    } else {
        body.jump_ticks = 0;
    }
    strafe *= 0.98;
    forward *= 0.98;
    let travel_in = DVec3::new(strafe as f64, 0.0, forward as f64);
    let ctx = MoveCtx { flying, sneak_key: input.sneak };

    // Vitesse de marche (attribut) : walk_speed, +30 % en sprint.
    let move_speed = (abilities.walk_speed as f64 * if body.sprinting { 1.3 } else { 1.0 }) as f32;

    if flying {
        let y0 = body.vel.y;
        let air = abilities.fly_speed * if body.sprinting { 2.0 } else { 1.0 };
        travel_ground(world, body, travel_in, move_speed, air, input, ctx);
        body.vel.y = y0 * 0.6;
        body.fall_distance = 0.0;
    } else if body.in_water {
        travel_water(world, body, travel_in, input, ctx);
    } else if body.in_lava {
        travel_lava(world, body, travel_in, ctx);
    } else {
        let air = if body.sprinting { 0.02f32 + 0.006f32 } else { 0.02 };
        travel_ground(world, body, travel_in, move_speed, air, input, ctx);
    }
    body.on_ladder = is_on_ladder(world, body.pos);
    if body.on_ground && abilities.flying {
        abilities.flying = false;
    }
}

/// Spectateur (1.16.5 `PlayerEntity.tick` : `noClip = isSpectator()`, `onGround = false`) : vol de créatif
/// (`travel` avec `abilities.isFlying`) mais `Entity.move` sans collision, sans fluide ni dégâts de chute.
fn tick_no_clip(body: &mut PlayerBody, input: &MoveInput, abilities: &mut Abilities) {
    abilities.flying = true;
    body.sneaking = false;
    body.in_water = false;
    body.in_lava = false;
    body.water_height = 0.0;
    body.lava_height = 0.0;
    body.on_ladder = false;
    body.fall_distance = 0.0;
    body.stuck_speed = DVec3::ZERO;
    let forward = if input.forward.is_finite() { input.forward.clamp(-1.0, 1.0) } else { 0.0 };
    let strafe = if input.strafe.is_finite() { input.strafe.clamp(-1.0, 1.0) } else { 0.0 };
    body.sprinting = input.sprint && forward >= 0.8;
    let mut vel = body.vel;
    let j = input.jump as i32 - input.sneak as i32;
    if j != 0 {
        vel.y += (j as f32 * abilities.fly_speed * 3.0) as f64;
    }
    for c in [&mut vel.x, &mut vel.y, &mut vel.z] {
        if c.abs() < 0.003 {
            *c = 0.0;
        }
    }
    let y0 = vel.y;
    let air = abilities.fly_speed * if body.sprinting { 2.0 } else { 1.0 };
    move_relative(&mut vel, air, DVec3::new((strafe * 0.98) as f64, 0.0, (forward * 0.98) as f64), body.yaw);
    if vel.is_finite() {
        body.pos += vel;
    }
    body.on_ground = false;
    body.horizontal_collision = false;
    body.vertical_collision = false;
    // Frottement de l'air (0.91) ; vertical : y0 × 0.6 comme le vol de créatif.
    body.vel = DVec3::new(vel.x * 0.91, y0 * 0.6, vel.z * 0.91);
}

/// `LivingEntity.jump`.
fn jump<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody) {
    // `getJumpUpwardsMotion` + `getJumpBoostModifier` (0.1 × (niveau + 1)).
    let f = JUMP_POWER * jump_factor(world, body.pos) + body.jump_boost as f64;
    body.vel.y = f;
    if body.sprinting {
        let rad = body.yaw * (std::f32::consts::PI / 180.0);
        body.vel.x += (-rad.sin() * 0.2) as f64;
        body.vel.z += (rad.cos() * 0.2) as f64;
    }
}

/// Branche « air/sol » de `LivingEntity.travel`.
fn travel_ground<W: BlockGetter + ?Sized>(
    world: &W,
    body: &mut PlayerBody,
    travel_in: DVec3,
    move_speed: f32,
    air_factor: f32,
    input: &MoveInput,
    ctx: MoveCtx,
) {
    let slip = info(world.get(pos_underneath(body.pos))).slipperiness;
    let friction = if body.on_ground { slip * 0.91 } else { 0.91 };
    // func_233633_a_ / getRelevantMoveFactor
    let factor = if body.on_ground { move_speed * (0.21600002f32 / (slip * slip * slip)) } else { air_factor };
    let mut vel = body.vel;
    move_relative(&mut vel, factor, travel_in, body.yaw);
    // handleOnClimbable
    if is_on_ladder(world, body.pos) {
        body.fall_distance = 0.0;
        let c = 0.15f32 as f64;
        vel.x = vel.x.clamp(-c, c);
        vel.z = vel.z.clamp(-c, c);
        vel.y = vel.y.max(-c);
        let scaffolding = registry().block_of(world.get(BlockPos::from_vec(body.pos))).name == "scaffolding";
        if vel.y < 0.0 && !scaffolding && input.sneak {
            vel.y = 0.0;
        }
    }
    body.vel = vel;
    player_move(world, body, vel, ctx);
    let mut v = body.vel;
    if (body.horizontal_collision || input.jump) && is_on_ladder(world, body.pos) {
        v.y = 0.2;
    }
    v.y -= GRAVITY;
    body.vel = DVec3::new(v.x * friction as f64, v.y * VERTICAL_DRAG, v.z * friction as f64);
}

fn travel_water<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody, travel_in: DVec3, _input: &MoveInput, ctx: MoveCtx) {
    let y0 = body.pos.y;
    let falling = body.vel.y <= 0.0;
    let f5 = if body.sprinting { 0.9f32 } else { 0.8f32 } as f64;
    let mut vel = body.vel;
    move_relative(&mut vel, 0.02, travel_in, body.yaw);
    body.vel = vel;
    player_move(world, body, vel, ctx);
    let mut v = body.vel;
    if body.horizontal_collision && is_on_ladder(world, body.pos) {
        v.y = 0.2;
    }
    v = DVec3::new(v.x * f5, v.y * 0.8f32 as f64, v.z * f5);
    v = fluid_falling(GRAVITY, falling, v, body.sprinting);
    body.vel = v;
    if body.horizontal_collision && is_free(world, &body.aabb().offset(DVec3::new(v.x, v.y + 0.6f32 as f64 - body.pos.y + y0, v.z))) {
        body.vel.y = 0.3f32 as f64;
    }
}

fn travel_lava<W: BlockGetter + ?Sized>(world: &W, body: &mut PlayerBody, travel_in: DVec3, ctx: MoveCtx) {
    let y0 = body.pos.y;
    let falling = body.vel.y <= 0.0;
    let mut vel = body.vel;
    move_relative(&mut vel, 0.02, travel_in, body.yaw);
    body.vel = vel;
    player_move(world, body, vel, ctx);
    if body.lava_height <= FLUID_JUMP_THRESHOLD {
        let v = body.vel;
        body.vel = fluid_falling(GRAVITY, falling, DVec3::new(v.x * 0.5, v.y * 0.8f32 as f64, v.z * 0.5), body.sprinting);
    } else {
        body.vel *= 0.5;
    }
    body.vel.y -= GRAVITY / 4.0;
    let v = body.vel;
    if body.horizontal_collision && is_free(world, &body.aabb().offset(DVec3::new(v.x, v.y + 0.6f32 as f64 - body.pos.y + y0, v.z))) {
        body.vel.y = 0.3f32 as f64;
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rustc_hash::FxHashMap;
    use voxel_core::{Chunk, ChunkPos};

    pub type TestWorld = FxHashMap<ChunkPos, Chunk>;

    /// Monde de test : chunks [-3, 3]² chargés, sol de pierre jusqu'à y = 63 inclus.
    pub fn flat_world(floor_y: i32) -> TestWorld {
        let mut w = TestWorld::default();
        for cx in -3..=3 {
            for cz in -3..=3 {
                let mut c = Chunk::new(ChunkPos::new(cx, cz));
                for x in 0..16 {
                    for z in 0..16 {
                        for y in 0..=floor_y {
                            c.set(x, y, z, 1);
                        }
                    }
                }
                w.insert(c.pos, c);
            }
        }
        w
    }

    pub fn set(w: &mut TestWorld, p: BlockPos, name: &str) {
        let s = registry().parse_state(name).unwrap_or_else(|| panic!("état {name}"));
        w.get_mut(&p.chunk()).unwrap().set_at(p, s);
    }

    fn run(w: &TestWorld, b: &mut PlayerBody, input: MoveInput, ab: &mut Abilities, ticks: usize) {
        for _ in 0..ticks {
            tick_player(w, b, &input, ab);
        }
    }

    #[test]
    fn free_fall_reaches_terminal_velocity() {
        let mut w = TestWorld::default();
        // Pas de chunk chargé sous le joueur => serait solide ; on charge une colonne d'air.
        w.insert(ChunkPos::new(0, 0), Chunk::new(ChunkPos::new(0, 0)));
        let mut b = PlayerBody::new(DVec3::new(8.5, 250.0, 8.5));
        let mut ab = Abilities::default();
        let mut max_v: f64 = 0.0;
        for _ in 0..300 {
            tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
            max_v = max_v.max(-b.vel.y);
        }
        assert!((max_v - 3.92).abs() < 0.02, "vitesse terminale {max_v}");
        assert!(b.fall_distance > 100.0);
    }

    #[test]
    fn jump_height_is_about_1_25() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput::default(), &mut ab, 3);
        assert!(b.on_ground);
        let jump = MoveInput { jump: true, ..Default::default() };
        tick_player(&w, &mut b, &jump, &mut ab);
        let mut max_y = b.pos.y;
        for _ in 0..20 {
            tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
            max_y = max_y.max(b.pos.y);
        }
        let h = max_y - 64.0;
        assert!((h - 1.2522).abs() < 0.01, "hauteur de saut {h}");
        assert!(b.on_ground);
        assert!((b.pos.y - 64.0).abs() < 1e-9);
    }

    #[test]
    fn walking_speeds_match_vanilla() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        // yaw 0 = sud = +Z
        let walk = MoveInput { forward: 1.0, ..Default::default() };
        run(&w, &mut b, walk, &mut ab, 40);
        let z0 = b.pos.z;
        run(&w, &mut b, walk, &mut ab, 20);
        let speed = b.pos.z - z0; // blocs / seconde
        assert!((speed - 4.317).abs() < 0.05, "marche {speed} m/s");
        let sprint = MoveInput { forward: 1.0, sprint: true, ..Default::default() };
        run(&w, &mut b, sprint, &mut ab, 40);
        let z0 = b.pos.z;
        run(&w, &mut b, sprint, &mut ab, 20);
        let speed = b.pos.z - z0;
        assert!((speed - 5.612).abs() < 0.06, "sprint {speed} m/s");
        let sneak = MoveInput { forward: 1.0, sneak: true, ..Default::default() };
        run(&w, &mut b, sneak, &mut ab, 40);
        let z0 = b.pos.z;
        run(&w, &mut b, sneak, &mut ab, 20);
        let speed = b.pos.z - z0;
        assert!((speed - 1.31).abs() < 0.05, "accroupi {speed} m/s");
        assert!(b.sneaking);
        assert!((b.aabb().size().y - 1.5).abs() < 1e-9);
    }

    #[test]
    fn walking_into_wall_stops_and_sets_collision() {
        let mut w = flat_world(63);
        for y in 64..67 {
            for x in -2..3 {
                set(&mut w, BlockPos::new(x, y, 3), "stone");
            }
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, sprint: true, ..Default::default() }, &mut ab, 40);
        assert!((b.pos.z - 2.7).abs() < 1e-6, "contre le mur : {}", b.pos.z);
        assert!(b.horizontal_collision);
        assert!(!b.sprinting, "le sprint s'arrête contre un mur");
        assert_eq!(b.vel.z, 0.0);
    }

    #[test]
    fn spectator_passes_through_walls() {
        let mut w = flat_world(63);
        for y in 64..67 {
            set(&mut w, BlockPos::new(0, y, 2), "stone");
        }
        let mut body = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities { may_fly: true, flying: true, ..Abilities::default() };
        let input = MoveInput { forward: 1.0, ..MoveInput::default() };
        // Sans noClip : le mur arrête le joueur.
        let mut solid = body;
        for _ in 0..40 {
            tick_player(&w, &mut solid, &input, &mut ab);
        }
        assert!(solid.pos.z < 1.71, "mur traversé sans spectateur : {}", solid.pos.z);
        // Spectateur : traverse le mur et descend dans le sol.
        body.no_clip = true;
        for _ in 0..40 {
            tick_player(&w, &mut body, &input, &mut ab);
        }
        assert!(body.pos.z > 3.0, "spectateur bloqué : {}", body.pos.z);
        let down = MoveInput { sneak: true, ..MoveInput::default() };
        let y = body.pos.y;
        for _ in 0..20 {
            tick_player(&w, &mut body, &down, &mut ab);
        }
        assert!(body.pos.y < 63.0 && body.pos.y < y, "spectateur arrêté par le sol : {}", body.pos.y);
        assert!(!body.on_ground && body.fall_distance == 0.0);
    }

    #[test]
    fn steps_onto_slab_but_not_full_block() {
        let mut w = flat_world(63);
        set(&mut w, BlockPos::new(0, 64, 2), "oak_slab[type=bottom]");
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 15);
        assert!((b.pos.y - 64.5).abs() < 1e-6, "monté sur la dalle : y={}", b.pos.y);
        assert!(b.pos.z > 2.0);
        // Bloc plein : pas de montée automatique.
        let mut w = flat_world(63);
        set(&mut w, BlockPos::new(0, 64, 2), "stone");
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 15);
        assert!((b.pos.y - 64.0).abs() < 1e-6);
        assert!((b.pos.z - 1.7).abs() < 1e-6);
    }

    #[test]
    fn negative_coordinates_collide_correctly() {
        let mut w = flat_world(63);
        for y in 64..67 {
            set(&mut w, BlockPos::new(-20, y, -20), "stone");
        }
        let mut b = PlayerBody::new(DVec3::new(-18.5, 64.0, -19.5));
        b.yaw = 90.0; // ouest = -X
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 30);
        assert!((b.pos.x - (-18.7)).abs() < 1e-6, "x = {}", b.pos.x);
        assert!(b.on_ground);
        assert!((b.pos.y - 64.0).abs() < 1e-9);
    }

    #[test]
    fn no_tunneling_at_high_speed() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 80.0, 0.5));
        b.vel = DVec3::new(0.0, -60.0, 0.0);
        b.fall_distance = 16.0;
        let mut ab = Abilities::default();
        tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
        assert!((b.pos.y - 64.0).abs() < 1e-9, "y = {}", b.pos.y);
        assert!(b.on_ground);
        let l = b.landed.expect("atterrissage");
        assert!(l.fall_distance >= 16.0);
        // Horizontal très rapide contre un mur fin (vitre).
        let mut w = flat_world(63);
        set(&mut w, BlockPos::new(0, 64, 5), "glass_pane[east=true,west=true]");
        set(&mut w, BlockPos::new(0, 65, 5), "glass_pane[east=true,west=true]");
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        b.on_ground = true;
        b.vel = DVec3::new(0.0, 0.0, 20.0);
        tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
        assert!(b.pos.z < 5.5, "traversé la vitre : z = {}", b.pos.z);
    }

    #[test]
    fn ice_is_slippery() {
        let mut w = flat_world(63);
        for z in -2..30 {
            set(&mut w, BlockPos::new(0, 63, z), "ice");
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 30);
        let v = b.vel.z;
        run(&w, &mut b, MoveInput::default(), &mut ab, 10);
        // Sur glace, la vitesse décroît de 0.98*0.91 par tick ; sur pierre (0.546) elle serait ~0.
        assert!(b.vel.z > v * 0.3, "glisse encore : {} (départ {v})", b.vel.z);
    }

    #[test]
    fn sneaking_prevents_falling_off_edges() {
        let mut w = flat_world(60);
        set(&mut w, BlockPos::new(0, 61, 0), "stone");
        let mut b = PlayerBody::new(DVec3::new(0.5, 62.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput::default(), &mut ab, 2);
        assert!(b.on_ground);
        run(&w, &mut b, MoveInput { forward: 1.0, sneak: true, ..Default::default() }, &mut ab, 60);
        assert!((b.pos.y - 62.0).abs() < 1e-9, "resté sur le bloc");
        assert!(b.pos.z <= 1.3 + 1e-6 && b.pos.z > 1.0, "au bord : z = {}", b.pos.z);
        // Sans accroupi : tombe.
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 30);
        assert!(b.pos.y < 62.0);
    }

    #[test]
    fn creative_flight() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 70.0, 0.5));
        let mut ab = Abilities { may_fly: true, flying: true, ..Default::default() };
        run(&w, &mut b, MoveInput::default(), &mut ab, 20);
        assert!((b.pos.y - 70.0).abs() < 1e-9, "pas de gravité en vol");
        run(&w, &mut b, MoveInput { jump: true, ..Default::default() }, &mut ab, 20);
        // Point fixe de v = (v + 0.15) * 0.6 : 0.225 b/tick.
        assert!((b.vel.y - 0.225).abs() < 0.001, "montée : {}", b.vel.y);
        let y = b.pos.y;
        // Le monde de test s'arrête à z = 64 (chunks non chargés = solides) : mesure sur ~45 blocs.
        run(&w, &mut b, MoveInput { forward: 1.0, sprint: true, ..Default::default() }, &mut ab, 25);
        let z0 = b.pos.z;
        run(&w, &mut b, MoveInput { forward: 1.0, sprint: true, ..Default::default() }, &mut ab, 20);
        let speed = b.pos.z - z0;
        // Déplacement par tick = v + a = a / 0.09 ≈ 1.089 b/t (21.8 m/s) en régime établi.
        assert!((speed - 21.8).abs() < 1.5, "vol sprint {speed} m/s");
        assert!(b.pos.y >= y);
        // Descente jusqu'au sol : le vol se désactive à l'atterrissage.
        run(&w, &mut b, MoveInput { sneak: true, ..Default::default() }, &mut ab, 200);
        assert!(b.on_ground);
        assert!(!ab.flying);
        assert_eq!(b.fall_distance, 0.0);
    }

    #[test]
    fn water_slows_and_buoys() {
        let mut w = flat_world(59);
        for x in -3..4 {
            for z in -3..4 {
                for y in 60..64 {
                    set(&mut w, BlockPos::new(x, y, z), "water");
                }
            }
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 62.0, 0.5));
        let mut ab = Abilities::default();
        tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
        assert!(b.in_water);
        run(&w, &mut b, MoveInput::default(), &mut ab, 40);
        // Chute lente : vitesse terminale ~ -0.02 b/tick dans l'eau.
        assert!(b.vel.y > -0.1, "chute lente dans l'eau : {}", b.vel.y);
        // Maintenir saut : remonte.
        let y = b.pos.y;
        run(&w, &mut b, MoveInput { jump: true, ..Default::default() }, &mut ab, 20);
        assert!(b.pos.y > y, "nage vers le haut");
        assert_eq!(b.fall_distance, 0.0);
    }

    #[test]
    fn ladder_climb_and_sneak_hold() {
        let mut w = flat_world(63);
        for y in 64..72 {
            set(&mut w, BlockPos::new(0, y, 1), "stone");
            set(&mut w, BlockPos::new(0, y, 0), "ladder[facing=north]");
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 20);
        assert!(b.pos.y > 66.0, "monte à l'échelle : {}", b.pos.y);
        assert!((b.vel.y - (0.2 - 0.08) * 0.98).abs() < 1e-6);
        // Accroupi : reste accroché.
        let y = b.pos.y;
        run(&w, &mut b, MoveInput { sneak: true, ..Default::default() }, &mut ab, 20);
        assert!((b.pos.y - y).abs() < 0.2, "accroché : {} vs {y}", b.pos.y);
        // Relâché : descente limitée à 0.15 b/tick.
        run(&w, &mut b, MoveInput::default(), &mut ab, 5);
        assert!(b.vel.y >= -0.15 * 0.98 - 0.08 - 1e-6);
        assert!(b.fall_distance <= 0.16, "chute remise à zéro sur l'échelle : {}", b.fall_distance);
    }

    #[test]
    fn cobweb_and_soul_sand_slow_down() {
        let mut w = flat_world(63);
        for z in 0..20 {
            set(&mut w, BlockPos::new(0, 64, z), "cobweb");
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 20);
        assert!(b.pos.z < 1.0, "toile : {}", b.pos.z);
        let mut w = flat_world(63);
        for z in -2..30 {
            set(&mut w, BlockPos::new(0, 63, z), "soul_sand");
        }
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        run(&w, &mut b, MoveInput::default(), &mut ab, 3);
        let z0 = b.pos.z;
        run(&w, &mut b, MoveInput { forward: 1.0, ..Default::default() }, &mut ab, 40);
        let speed = (b.pos.z - z0) / 2.0;
        assert!(speed < 2.5, "sable des âmes ralentit : {speed} m/s");
    }

    #[test]
    fn slime_bounces_and_cancels_damage() {
        let mut w = flat_world(63);
        set(&mut w, BlockPos::new(0, 63, 0), "slime_block");
        let mut b = PlayerBody::new(DVec3::new(0.5, 74.0, 0.5));
        let mut ab = Abilities::default();
        let mut landed = None;
        let mut bounced = false;
        for _ in 0..60 {
            tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
            if let Some(l) = b.landed {
                landed = Some(l);
            }
            if landed.is_some() && b.vel.y > 0.3 {
                bounced = true;
            }
        }
        let l = landed.expect("atterri");
        assert_eq!(l.damage_multiplier, 0.0);
        assert!(bounced, "rebond");
    }

    #[test]
    fn fall_distance_accumulates_and_reports_landing() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 74.0, 0.5));
        let mut ab = Abilities::default();
        let mut landed = None;
        for _ in 0..60 {
            tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
            if b.landed.is_some() {
                landed = b.landed;
            }
        }
        let l = landed.unwrap();
        // Comme vanilla, le dernier déplacement (celui qui touche le sol) n'est pas compté.
        assert!(l.fall_distance > 9.0 && l.fall_distance < 10.0, "chute {}", l.fall_distance);
        assert_eq!(l.damage_multiplier, 1.0);
        assert_eq!(b.fall_distance, 0.0);
    }

    #[test]
    fn hostile_inputs_do_not_panic() {
        let w = flat_world(63);
        let mut b = PlayerBody::new(DVec3::new(0.5, 64.0, 0.5));
        let mut ab = Abilities::default();
        let bad = MoveInput { forward: f32::NAN, strafe: f32::INFINITY, jump: true, sneak: true, sprint: true };
        run(&w, &mut b, bad, &mut ab, 5);
        assert!(b.pos.is_finite());
        b.vel = DVec3::new(f64::NAN, 0.0, 0.0);
        tick_player(&w, &mut b, &MoveInput::default(), &mut ab);
        assert!(b.vel.is_finite());
    }
}
