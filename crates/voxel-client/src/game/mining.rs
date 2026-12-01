//! Vitesse de casse : délègue à `voxel_game::items` (même calcul que le serveur autoritaire,
//! `PlayerEntity.getDigSpeed` / `getPlayerRelativeBlockHardness` vanilla).
use voxel_core::{BlockStateId, ItemStack};

/// Contexte du joueur influençant la casse.
#[derive(Clone, Copy, Debug, Default)]
pub struct DigContext {
    pub on_ground: bool,
    /// Yeux dans l'eau sans Affinité aquatique.
    pub submerged: bool,
    /// Amplificateur de Célérité / Fatigue (None = absent).
    pub haste: Option<u8>,
    pub fatigue: Option<u8>,
}

/// Progression ajoutée par tick (casse quand la somme atteint 1).
pub fn break_delta(state: BlockStateId, tool: &ItemStack, ctx: DigContext) -> f32 {
    let c = voxel_game::items::DigContext {
        on_ground: ctx.on_ground,
        in_water: ctx.submerged,
        aqua_affinity: false,
        haste: ctx.haste.map(|a| a + 1).unwrap_or(0),
        mining_fatigue: ctx.fatigue.map(|a| a + 1).unwrap_or(0),
    };
    voxel_game::items::break_progress_per_tick(tool, state, &c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use voxel_core::registry;

    #[test]
    fn vanilla_break_times() {
        let r = registry();
        let ground = DigContext { on_ground: true, ..Default::default() };
        // Pierre à la main : 1.5 de dureté, non récoltable -> 1/1.5/100 par tick = 150 ticks (7.5 s).
        let d = break_delta(r.default_state("stone"), &ItemStack::EMPTY, ground);
        assert!((1.0 / d - 150.0).abs() < 0.01, "{}", 1.0 / d);
        // Pioche en bois (vitesse 2, récoltable) : 2/1.5/30 -> 22.5 ticks.
        let d = break_delta(r.default_state("stone"), &ItemStack::of("wooden_pickaxe", 1), ground);
        assert!((1.0 / d - 22.5).abs() < 0.01);
        // Terre à la main : 0.5 -> 1/0.5/30 -> 15 ticks ; en l'air x5.
        let d = break_delta(r.default_state("dirt"), &ItemStack::EMPTY, ground);
        assert!((1.0 / d - 15.0).abs() < 0.01);
        let d2 = break_delta(r.default_state("dirt"), &ItemStack::EMPTY, DigContext::default());
        assert!((d / d2 - 5.0).abs() < 1e-3);
        assert_eq!(break_delta(r.default_state("bedrock"), &ItemStack::EMPTY, ground), 0.0);
        assert_eq!(break_delta(r.default_state("grass"), &ItemStack::EMPTY, ground), 1.0);
    }
}
