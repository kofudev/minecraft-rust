//! Disposition vanilla des fenêtres d'inventaire (positions des slots, textures, titres)
//! et numérotation des slots (ScreenHandler 1.16.5).
use voxel_net::WindowKind;

#[derive(Clone, Debug, PartialEq)]
pub struct Layout {
    /// Texture de fond (nom vanilla).
    pub texture: &'static str,
    pub w: i32,
    pub h: i32,
    /// Position (x, y) de chaque slot, dans l'ordre de numérotation vanilla.
    pub slots: Vec<(i32, i32)>,
    /// Titre de la fenêtre ; None = centré (fours) ; Some(x, y).
    pub title: Option<(i32, i32)>,
    pub title_y: i32,
    /// Libellé « Inventaire » (x, y), absent pour l'inventaire joueur.
    pub inv_label: Option<(i32, i32)>,
    /// Premier slot appartenant à l'inventaire du joueur (27 + 9 slots).
    pub player_start: usize,
    /// Slots de résultat (clic = prise du résultat, pas de dépôt).
    pub result_slots: Vec<usize>,
}

fn player_inv(slots: &mut Vec<(i32, i32)>, y0: i32) {
    for r in 0..3 {
        for c in 0..9 {
            slots.push((8 + c * 18, y0 + r * 18));
        }
    }
    for c in 0..9 {
        slots.push((8 + c * 18, y0 + 58));
    }
}

/// Disposition d'un type de fenêtre (None : interface non prise en charge par le client).
pub fn layout(kind: WindowKind) -> Option<Layout> {
    let mut s = Vec::new();
    Some(match kind {
        WindowKind::PlayerInventory => {
            s.push((154, 28));
            for i in 0..4 {
                s.push((98 + (i % 2) * 18, 18 + (i / 2) * 18));
            }
            for i in 0..4 {
                s.push((8, 8 + i * 18));
            }
            player_inv(&mut s, 84);
            s.push((77, 62));
            Layout {
                texture: "gui/container/inventory",
                w: 176,
                h: 166,
                slots: s,
                title: Some((97, 8)),
                title_y: 8,
                inv_label: None,
                player_start: 9,
                result_slots: vec![0],
            }
        }
        WindowKind::CraftingTable => {
            s.push((124, 35));
            for i in 0..9 {
                s.push((30 + (i % 3) * 18, 17 + (i / 3) * 18));
            }
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/crafting_table",
                w: 176,
                h: 166,
                slots: s,
                title: Some((29, 6)),
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 10,
                result_slots: vec![0],
            }
        }
        WindowKind::Furnace | WindowKind::BlastFurnace | WindowKind::Smoker => {
            s.extend_from_slice(&[(56, 17), (56, 53), (116, 35)]);
            player_inv(&mut s, 84);
            let texture = match kind {
                WindowKind::BlastFurnace => "gui/container/blast_furnace",
                WindowKind::Smoker => "gui/container/smoker",
                _ => "gui/container/furnace",
            };
            Layout {
                texture,
                w: 176,
                h: 166,
                slots: s,
                title: None,
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 3,
                result_slots: vec![2],
            }
        }
        WindowKind::Chest { rows } => {
            let rows = rows.clamp(1, 6) as i32;
            for r in 0..rows {
                for c in 0..9 {
                    s.push((8 + c * 18, 18 + r * 18));
                }
            }
            let off = (rows - 4) * 18;
            player_inv(&mut s, 103 + off);
            let h = 114 + rows * 18;
            Layout {
                texture: "gui/container/generic_54",
                w: 176,
                h,
                slots: s,
                title: Some((8, 6)),
                title_y: 6,
                inv_label: Some((8, h - 94)),
                player_start: (rows * 9) as usize,
                result_slots: vec![],
            }
        }
        WindowKind::ShulkerBox => {
            for r in 0..3 {
                for c in 0..9 {
                    s.push((8 + c * 18, 18 + r * 18));
                }
            }
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/shulker_box",
                w: 176,
                h: 166,
                slots: s,
                title: Some((8, 6)),
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 27,
                result_slots: vec![],
            }
        }
        WindowKind::Dispenser => {
            for i in 0..9 {
                s.push((62 + (i % 3) * 18, 17 + (i / 3) * 18));
            }
            player_inv(&mut s, 84);
            Layout {
                texture: "gui/container/dispenser",
                w: 176,
                h: 166,
                slots: s,
                title: None,
                title_y: 6,
                inv_label: Some((8, 72)),
                player_start: 9,
                result_slots: vec![],
            }
        }
        WindowKind::Hopper => {
            for i in 0..5 {
                s.push((44 + i * 18, 20));
            }
            player_inv(&mut s, 51);
            Layout {
                texture: "gui/container/hopper",
                w: 176,
                h: 133,
                slots: s,
                title: Some((8, 6)),
                title_y: 6,
                inv_label: Some((8, 39)),
                player_start: 5,
                result_slots: vec![],
            }
        }
        _ => return None,
    })
}

/// Slot de la fenêtre 0 correspondant à l'index de barre d'action (0..8).
pub fn hotbar_slot(i: u8) -> usize {
    36 + i as usize % 9
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vanilla_slot_layouts() {
        let inv = layout(WindowKind::PlayerInventory).unwrap();
        assert_eq!(inv.slots.len(), 46);
        assert_eq!(inv.slots[0], (154, 28)); // résultat
        assert_eq!(inv.slots[5], (8, 8)); // casque
        assert_eq!(inv.slots[9], (8, 84));
        assert_eq!(inv.slots[36], (8, 142)); // barre d'action
        assert_eq!(inv.slots[44], (152, 142));
        assert_eq!(inv.slots[45], (77, 62)); // main secondaire
        let ct = layout(WindowKind::CraftingTable).unwrap();
        assert_eq!(ct.slots.len(), 46);
        assert_eq!(ct.slots[1], (30, 17));
        assert_eq!(ct.slots[9], (66, 53));
        assert_eq!(ct.slots[37], (8, 142));
        let f = layout(WindowKind::Furnace).unwrap();
        assert_eq!(f.slots.len(), 39);
        assert_eq!(&f.slots[..3], &[(56, 17), (56, 53), (116, 35)]);
        let small = layout(WindowKind::Chest { rows: 3 }).unwrap();
        assert_eq!((small.slots.len(), small.h), (63, 168));
        assert_eq!(small.slots[27], (8, 85));
        assert_eq!(small.slots[54], (8, 143));
        let big = layout(WindowKind::Chest { rows: 6 }).unwrap();
        assert_eq!((big.slots.len(), big.h), (90, 222));
        assert_eq!(big.slots[54], (8, 139)); // 103 + (6 - 4) * 18
        assert_eq!(big.slots[81], (8, 197));
        assert_eq!(big.inv_label, Some((8, 128)));
        assert!(layout(WindowKind::Beacon).is_none());
    }
}
