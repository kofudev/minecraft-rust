use crate::item::ItemStack;
use serde::{Deserialize, Serialize};

/// Données attachées à un bloc (coffres, fours, panneaux...). Le comportement est dans voxel-game.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum BlockEntity {
    /// Coffre, coffre piégé, baril, shulker : `items.len()` = taille du conteneur.
    Container {
        kind: ContainerKind,
        items: Vec<ItemStack>,
        custom_name: Option<String>,
    },
    /// Four, fumoir, haut-fourneau. Slots : 0 = entrée, 1 = combustible, 2 = sortie.
    Furnace {
        kind: FurnaceKind,
        items: [ItemStack; 3],
        burn_time: u16,
        burn_total: u16,
        cook_time: u16,
        cook_total: u16,
        xp: f32,
    },
    Sign {
        lines: [String; 4],
        color: String,
    },
    /// Générateur de monstres.
    Spawner {
        entity: String,
        delay: i16,
    },
    /// Note block / jukebox / autres : données libres.
    Jukebox {
        record: ItemStack,
    },
    Bed {
        color: String,
    },
    Brewing {
        items: [ItemStack; 5],
        brew_time: u16,
        fuel: u8,
    },
    EnchantingTable,
    EnderChest,
    Beacon {
        levels: u8,
    },
    Other {
        id: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ContainerKind {
    Chest,
    TrappedChest,
    Barrel,
    ShulkerBox,
    Dispenser,
    Dropper,
    Hopper,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum FurnaceKind {
    Furnace,
    Smoker,
    BlastFurnace,
}
