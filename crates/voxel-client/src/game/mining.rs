//! Vitesse de casse (`AbstractBlockState.calcBlockBreakingDelta` + `PlayerEntity.getBlockBreakingSpeed`).
use voxel_core::{registry, BlockStateId, ItemStack};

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

/// Multiplicateur de l'outil tenu pour ce bloc (1.0 si inefficace).
pub fn tool_speed(state: BlockStateId, tool: &ItemStack) -> f32 {
    let r = registry();
    let b = r.block_of(state);
    if tool.is_empty() {
        return 1.0;
    }
    b.material.as_ref().and_then(|m| r.tool_speeds.get(m)).and_then(|t| t.get(&tool.item)).copied().unwrap_or(1.0)
}

/// L'outil permet de récolter le bloc (`isToolRequired` / `isEffectiveOn`).
pub fn can_harvest(state: BlockStateId, tool: &ItemStack) -> bool {
    let b = registry().block_of(state);
    match &b.harvest_tools {
        None => true,
        Some(tools) => !tool.is_empty() && tools.contains(&tool.item),
    }
}

/// Progression ajoutée par tick (casse quand la somme atteint 1).
pub fn break_delta(state: BlockStateId, tool: &ItemStack, ctx: DigContext) -> f32 {
    let b = registry().block_of(state);
    let hardness = b.hardness;
    if hardness < 0.0 || !b.diggable && hardness != 0.0 {
        return 0.0;
    }
    if hardness == 0.0 {
        return 1.0;
    }
    let mut f = tool_speed(state, tool);
    if f > 1.0 {
        let eff = tool.enchantment_level("efficiency") as f32;
        if eff > 0.0 {
            f += eff * eff + 1.0;
        }
    }
    if let Some(a) = ctx.haste {
        f *= 1.0 + (a as f32 + 1.0) * 0.2;
    }
    if let Some(a) = ctx.fatigue {
        f *= match a {
            0 => 0.3,
            1 => 0.09,
            2 => 0.0027,
            _ => 8.1e-4,
        };
    }
    if ctx.submerged {
        f /= 5.0;
    }
    if !ctx.on_ground {
        f /= 5.0;
    }
    let div = if can_harvest(state, tool) { 30.0 } else { 100.0 };
    f / hardness / div
}

#[cfg(test)]
mod tests {
    use super::*;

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
