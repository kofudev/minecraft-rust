use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum GameMode {
    #[default]
    Survival,
    Creative,
    Adventure,
    Spectator,
}

impl GameMode {
    pub fn name(self) -> &'static str {
        match self {
            GameMode::Survival => "survival",
            GameMode::Creative => "creative",
            GameMode::Adventure => "adventure",
            GameMode::Spectator => "spectator",
        }
    }
    pub fn from_name(s: &str) -> Option<GameMode> {
        Some(match s {
            "survival" | "s" | "0" => GameMode::Survival,
            "creative" | "c" | "1" => GameMode::Creative,
            "adventure" | "a" | "2" => GameMode::Adventure,
            "spectator" | "sp" | "3" => GameMode::Spectator,
            _ => return None,
        })
    }
    /// Casse instantanée, vol, inventaire infini.
    pub fn is_creative(self) -> bool {
        self == GameMode::Creative
    }
    pub fn takes_damage(self) -> bool {
        matches!(self, GameMode::Survival | GameMode::Adventure)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Difficulty {
    Peaceful,
    Easy,
    #[default]
    Normal,
    Hard,
}

impl Difficulty {
    pub fn name(self) -> &'static str {
        match self {
            Difficulty::Peaceful => "peaceful",
            Difficulty::Easy => "easy",
            Difficulty::Normal => "normal",
            Difficulty::Hard => "hard",
        }
    }
    pub fn from_name(s: &str) -> Option<Difficulty> {
        Some(match s {
            "peaceful" | "0" => Difficulty::Peaceful,
            "easy" | "1" => Difficulty::Easy,
            "normal" | "2" => Difficulty::Normal,
            "hard" | "3" => Difficulty::Hard,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize, Default)]
pub enum Dimension {
    #[default]
    Overworld,
    Nether,
    End,
}

impl Dimension {
    pub fn name(self) -> &'static str {
        match self {
            Dimension::Overworld => "minecraft:overworld",
            Dimension::Nether => "minecraft:the_nether",
            Dimension::End => "minecraft:the_end",
        }
    }
    pub fn dir_name(self) -> &'static str {
        match self {
            Dimension::Overworld => "overworld",
            Dimension::Nether => "DIM-1",
            Dimension::End => "DIM1",
        }
    }
    /// Lumière du ciel présente : DimensionType 1.16.5 `has_skylight` vrai seulement pour l'Overworld.
    pub fn has_skylight(self) -> bool {
        self == Dimension::Overworld
    }
    /// Plafond de bedrock (Nether).
    pub fn has_ceiling(self) -> bool {
        self == Dimension::Nether
    }
    /// Échelle des coordonnées (Nether : 8).
    pub fn coordinate_scale(self) -> f64 {
        if self == Dimension::Nether {
            8.0
        } else {
            1.0
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub enum Hand {
    #[default]
    Main,
    Off,
}
