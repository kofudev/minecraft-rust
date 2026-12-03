//! Messages client -> serveur (`C2S`) et serveur -> client (`S2C`).
//!
//! Le serveur est autoritaire : le client envoie des intentions (creuser, poser, cliquer
//! un slot) et sa position simulée localement ; le serveur valide (vitesse, distance,
//! droits, slots) et renvoie l'état de vérité. Toute réponse refusée est corrigée par
//! un message d'état (BlockUpdate, SetSlot, PlayerPosition).

use glam::{DVec3, Vec3};
use serde::{Deserialize, Serialize};
use voxel_core::{BlockPos, BlockStateId, ChunkPos, Difficulty, Dimension, Direction, GameMode, Hand, ItemStack};

pub type EntityId = u32;

// ------------------------------------------------------------------ C2S

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum C2S {
    /// Premier message obligatoire.
    Hello {
        protocol: u32,
        registry_hash: u64,
        username: String,
        view_distance: u8,
        /// Mot de passe du compte sur ce serveur (vide si le serveur n'en demande pas). Envoyé en clair :
        /// réseau de confiance ou VPN uniquement (pas de chiffrement).
        password: String,
        /// Skin du joueur (PNG 64x64, au plus `MAX_SKIN_BYTES`) ; vide = skin par défaut.
        skin: Vec<u8>,
    },
    KeepAlive {
        id: u64,
    },
    /// Position simulée par le client à chaque tick (20 Hz). Le serveur valide.
    Move {
        pos: DVec3,
        yaw: f32,
        pitch: f32,
        on_ground: bool,
    },
    /// Accusé de réception d'une téléportation/correction.
    TeleportAck {
        id: u32,
    },
    /// États d'entrée persistants.
    PlayerState {
        sneaking: bool,
        sprinting: bool,
        flying: bool,
    },
    Dig {
        action: DigAction,
        pos: BlockPos,
        face: Direction,
    },
    /// Clic droit sur un bloc (placement, interaction : porte, coffre, table...).
    UseItemOn {
        pos: BlockPos,
        face: Direction,
        cursor: Vec3,
        hand: Hand,
        inside: bool,
    },
    /// Clic droit dans le vide (manger, boire, lancer, arc...).
    UseItem {
        hand: Hand,
    },
    /// Relâchement du clic droit (arc, nourriture interrompue).
    ReleaseUseItem,
    SwingArm {
        hand: Hand,
    },
    AttackEntity {
        id: EntityId,
    },
    InteractEntity {
        id: EntityId,
        hand: Hand,
    },
    SelectHotbar {
        slot: u8,
    },
    /// Échange main principale / secondaire (touche F).
    SwapHands,
    /// Jette l'objet tenu (Q) ; `whole_stack` avec Ctrl.
    DropHeld {
        whole_stack: bool,
    },
    /// Clic dans une fenêtre d'inventaire (sémantique vanilla, résolue par le serveur).
    ClickSlot {
        window: u8,
        slot: i16,
        button: u8,
        mode: ClickMode,
    },
    CloseWindow {
        window: u8,
    },
    /// Mode créatif uniquement : place une pile arbitraire dans un slot d'inventaire joueur.
    CreativeSetSlot {
        slot: i16,
        stack: ItemStack,
    },
    /// Choix de recette (pierre taillée, etc.) ou bouton d'une fenêtre.
    WindowButton {
        window: u8,
        button: u8,
    },
    /// Texte de panneau.
    UpdateSign {
        pos: BlockPos,
        lines: [String; 4],
    },
    /// Message de chat ou commande (préfixe '/').
    Chat {
        text: String,
    },
    /// Demande de réapparition après la mort.
    Respawn,
    Settings {
        view_distance: u8,
    },
    /// Quitter le lit.
    LeaveBed,
    /// Le client quitte proprement.
    Disconnect,
    /// Molette sur un bloc (survie : sélectionne l'objet s'il est dans l'inventaire ; créatif : le fournit).
    PickBlock {
        pos: BlockPos,
    },
    /// Demande de complétion de commande (texte saisi, avec '/'), comme `CTabCompletePacket` vanilla.
    TabComplete {
        id: u32,
        text: String,
    },
    /// Nom saisi dans l'enclume (`CRenameItemPacket` vanilla, 35 caractères max).
    RenameItem {
        name: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum DigAction {
    Start,
    Abort,
    Finish,
}

/// Modes de clic vanilla (ClickType).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ClickMode {
    /// Clic gauche (button 0) / droit (button 1).
    Pickup,
    /// Shift + clic.
    QuickMove,
    /// Touche 1..9 sur un slot (button = index hotbar 0..8, ou 40 = main secondaire, comme vanilla 1.16).
    Swap,
    /// Clic molette en créatif (copie).
    Clone,
    /// Q sur un slot (button 0 = 1 objet, 1 = pile).
    Throw,
    /// Glisser (button : 0/4/8 début, 1/5/9 ajout, 2/6/10 fin).
    QuickCraft,
    /// Double-clic : rassembler.
    PickupAll,
}

// ------------------------------------------------------------------ S2C

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum S2C {
    /// Réponse au Hello accepté.
    Login(LoginInfo),
    Disconnect {
        reason: String,
    },
    /// Skin d'un joueur (PNG 64x64) : envoyée à tous à sa connexion, et les skins déjà connues au nouvel arrivant.
    PlayerSkin {
        name: String,
        png: Vec<u8>,
    },
    KeepAlive {
        id: u64,
    },
    /// Données d'une colonne : `Chunk::encode` compressé LZ4 (`lz4_flex::compress_prepend_size`).
    ChunkData {
        pos: ChunkPos,
        data: Vec<u8>,
    },
    UnloadChunk {
        pos: ChunkPos,
    },
    BlockUpdate {
        pos: BlockPos,
        state: BlockStateId,
    },
    MultiBlockUpdate {
        updates: Vec<(BlockPos, BlockStateId)>,
    },
    /// Lumière recalculée d'une section (16³) : 2048 octets sky + 2048 block (nibbles).
    LightUpdate {
        pos: ChunkPos,
        section: u8,
        sky: Vec<u8>,
        block: Vec<u8>,
    },
    /// Entité de bloc (coffre, panneau...) sérialisée en JSON de `voxel_core::BlockEntity`.
    BlockEntityData {
        pos: BlockPos,
        json: String,
    },
    /// Correction / téléportation du joueur local (le client doit répondre TeleportAck).
    PlayerPosition {
        pos: DVec3,
        yaw: f32,
        pitch: f32,
        teleport_id: u32,
    },
    Health {
        health: f32,
        food: u8,
        saturation: f32,
    },
    Experience {
        progress: f32,
        level: u32,
        total: u32,
    },
    GameModeChanged {
        mode: GameMode,
    },
    Abilities {
        flying: bool,
        may_fly: bool,
        instabuild: bool,
        invulnerable: bool,
        fly_speed: f32,
        walk_speed: f32,
    },
    /// Contenu complet d'une fenêtre (0 = inventaire joueur, 46 slots vanilla).
    WindowItems {
        window: u8,
        slots: Vec<ItemStack>,
        carried: ItemStack,
    },
    SetSlot {
        window: u8,
        slot: i16,
        stack: ItemStack,
    },
    /// Objet tenu par le curseur.
    SetCarried {
        stack: ItemStack,
    },
    OpenWindow {
        window: u8,
        kind: WindowKind,
        title: String,
    },
    /// Propriété de fenêtre (progression four, etc.).
    WindowProperty {
        window: u8,
        property: u16,
        value: i16,
    },
    CloseWindow {
        window: u8,
    },
    HeldSlot {
        slot: u8,
    },
    SpawnEntity(EntitySpawn),
    /// Mouvement absolu (interpolé côté client).
    EntityMove {
        id: EntityId,
        pos: DVec3,
        yaw: f32,
        pitch: f32,
        head_yaw: f32,
        on_ground: bool,
    },
    EntityVelocity {
        id: EntityId,
        vel: DVec3,
    },
    EntityMeta {
        id: EntityId,
        meta: EntityMeta,
    },
    /// Équipement visible : 0 main, 1 main secondaire, 2 pieds, 3 jambes, 4 torse, 5 tête.
    EntityEquipment {
        id: EntityId,
        slots: Vec<(u8, ItemStack)>,
    },
    EntityEvent {
        id: EntityId,
        event: EntityEvent,
    },
    RemoveEntities {
        ids: Vec<EntityId>,
    },
    /// Ramassage : animation de l'objet vers le collecteur.
    CollectItem {
        item: EntityId,
        collector: EntityId,
        count: u8,
    },
    Time {
        world_age: u64,
        day_time: u64,
    },
    Weather {
        rain: f32,
        thunder: f32,
    },
    Chat {
        text: String,
        kind: ChatKind,
    },
    Sound {
        name: String,
        pos: DVec3,
        volume: f32,
        pitch: f32,
        category: SoundCategory,
    },
    Particles {
        kind: ParticleKind,
        pos: DVec3,
        spread: Vec3,
        speed: f32,
        count: u16,
    },
    /// Progression de casse visible par les autres (stage 0..9, >9 = effacer).
    BlockBreakProgress {
        breaker: EntityId,
        pos: BlockPos,
        stage: u8,
    },
    /// Évènement de bloc (ouverture coffre, note...).
    BlockEvent {
        pos: BlockPos,
        kind: u8,
        param: u8,
    },
    /// Explosion (effets client + recul).
    Explosion {
        pos: DVec3,
        power: f32,
        knockback: DVec3,
        destroyed: Vec<BlockPos>,
    },
    PlayerListAdd {
        id: EntityId,
        name: String,
        mode: GameMode,
    },
    PlayerListRemove {
        id: EntityId,
    },
    /// Latence d'un joueur en millisecondes (mesurée par le keepalive), pour la liste Tab.
    PlayerListPing {
        id: EntityId,
        ms: u32,
    },
    /// Changement de dimension / réapparition : le client vide son monde.
    Respawn {
        dimension: Dimension,
        mode: GameMode,
    },
    /// Mort du joueur local (écran de mort).
    Death {
        message: String,
    },
    /// Effets de potion actifs.
    Effect {
        id: u16,
        amplifier: u8,
        duration: i32,
        remove: bool,
    },
    /// Écran de titre (ex. fin de jeu), sous-titre.
    Title {
        title: String,
        subtitle: String,
    },
    /// Le serveur demande l'ouverture de l'éditeur de panneau.
    OpenSignEditor {
        pos: BlockPos,
    },
    Difficulty {
        difficulty: Difficulty,
    },
    /// Réserve d'air du joueur local (0..300 ticks), pour les bulles du HUD (protocole v2).
    Air {
        air: i16,
    },
    /// Suggestions de complétion : `start` = index (en caractères) du début du mot remplacé.
    TabCompleteResult {
        id: u32,
        start: u16,
        matches: Vec<String>,
    },
    /// Barre de boss (`SUpdateBossInfoPacket`, protocole v6) : ajout / mise à jour, ou retrait si
    /// `remove`. `color` : 0 rose, 1 bleu, 2 rouge, 3 vert, 4 jaune, 5 violet, 6 blanc ; `overlay` :
    /// 0 pleine, 1..4 = 6/10/12/20 segments ; `flags` : 1 assombrir le ciel, 2 musique de boss, 4 brouillard.
    BossBar {
        id: u32,
        name: String,
        progress: f32,
        color: u8,
        overlay: u8,
        flags: u8,
        remove: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct LoginInfo {
    pub entity_id: EntityId,
    pub username: String,
    pub game_mode: GameMode,
    pub dimension: Dimension,
    pub difficulty: Difficulty,
    pub spawn: BlockPos,
    pub pos: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub world_age: u64,
    pub day_time: u64,
    pub view_distance: u8,
    pub hardcore: bool,
    pub world_name: String,
    /// Graine (affichée dans F3 en solo ; 0 si le serveur la masque).
    pub seed: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum WindowKind {
    /// Inventaire joueur (fenêtre 0, toujours ouverte).
    PlayerInventory,
    CraftingTable,
    Furnace,
    BlastFurnace,
    Smoker,
    /// Coffre de `rows` lignes (3 ou 6), baril, coffre de l'Ender.
    Chest {
        rows: u8,
    },
    ShulkerBox,
    Dispenser,
    Hopper,
    EnchantingTable,
    Anvil,
    BrewingStand,
    Stonecutter,
    Grindstone,
    Smithing,
    Loom,
    CartographyTable,
    Merchant,
    Beacon,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct EntitySpawn {
    pub id: EntityId,
    pub kind: EntityKind,
    pub pos: DVec3,
    pub vel: DVec3,
    pub yaw: f32,
    pub pitch: f32,
    pub head_yaw: f32,
    pub meta: EntityMeta,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum EntityKind {
    Player {
        name: String,
    },
    /// Mob ou objet par nom de type vanilla (ex. "zombie", "pig", "arrow").
    Typed {
        type_name: String,
    },
    Item {
        stack: ItemStack,
    },
    FallingBlock {
        state: BlockStateId,
    },
    ExperienceOrb {
        value: u16,
    },
}

/// Métadonnées visibles d'entité (sous-ensemble du DataTracker vanilla).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct EntityMeta {
    pub on_fire: bool,
    pub sneaking: bool,
    pub sprinting: bool,
    pub swimming: bool,
    pub invisible: bool,
    pub baby: bool,
    pub health: f32,
    pub max_health: f32,
    /// Variante (couleur de mouton, type de villageois, chat...).
    pub variant: u32,
    pub custom_name: Option<String>,
    /// Pose : 0 debout, 1 dort, 2 nage, 3 mort.
    pub pose: u8,
    /// Mouton tondu, creeper chargé, etc.
    pub flags: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum EntityEvent {
    SwingMainHand,
    SwingOffHand,
    Hurt,
    Death,
    CriticalHit,
    EatingParticles,
    /// Mouton qui mange de l'herbe, golem qui offre une fleur...
    Special(u8),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ChatKind {
    Chat,
    System,
    /// Barre d'action (au-dessus de la hotbar).
    ActionBar,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SoundCategory {
    Master,
    Music,
    Records,
    Weather,
    Blocks,
    Hostile,
    Neutral,
    Players,
    Ambient,
    Voice,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub enum ParticleKind {
    /// Débris de bloc (casse).
    Block(BlockStateId),
    Item(u16),
    Smoke,
    LargeSmoke,
    Flame,
    Explosion,
    Splash,
    Bubble,
    Crit,
    Heart,
    AngryVillager,
    HappyVillager,
    Portal,
    Lava,
    DripWater,
    DripLava,
    Note,
    Enchant,
    Poof,
    Dust {
        r: f32,
        g: f32,
        b: f32,
    },
}

impl C2S {
    /// Nom court pour les journaux (pas de contenu utilisateur).
    pub fn kind(&self) -> &'static str {
        match self {
            C2S::Hello { .. } => "Hello",
            C2S::KeepAlive { .. } => "KeepAlive",
            C2S::Move { .. } => "Move",
            C2S::TeleportAck { .. } => "TeleportAck",
            C2S::PlayerState { .. } => "PlayerState",
            C2S::Dig { .. } => "Dig",
            C2S::UseItemOn { .. } => "UseItemOn",
            C2S::UseItem { .. } => "UseItem",
            C2S::ReleaseUseItem => "ReleaseUseItem",
            C2S::SwingArm { .. } => "SwingArm",
            C2S::AttackEntity { .. } => "AttackEntity",
            C2S::InteractEntity { .. } => "InteractEntity",
            C2S::SelectHotbar { .. } => "SelectHotbar",
            C2S::SwapHands => "SwapHands",
            C2S::DropHeld { .. } => "DropHeld",
            C2S::ClickSlot { .. } => "ClickSlot",
            C2S::CloseWindow { .. } => "CloseWindow",
            C2S::CreativeSetSlot { .. } => "CreativeSetSlot",
            C2S::WindowButton { .. } => "WindowButton",
            C2S::UpdateSign { .. } => "UpdateSign",
            C2S::Chat { .. } => "Chat",
            C2S::Respawn => "Respawn",
            C2S::Settings { .. } => "Settings",
            C2S::LeaveBed => "LeaveBed",
            C2S::Disconnect => "Disconnect",
            C2S::PickBlock { .. } => "PickBlock",
            C2S::TabComplete { .. } => "TabComplete",
            C2S::RenameItem { .. } => "RenameItem",
        }
    }
}
