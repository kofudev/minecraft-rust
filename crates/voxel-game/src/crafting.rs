//! Fabrication 2x2 / 3x3 (`ShapedRecipe` / `ShapelessRecipe` 1.16.5).
//!
//! minecraft-data développe les tags (`#planks`...) en variantes distinctes ; on les refusionne
//! par case (ensemble d'objets acceptés) pour retrouver la sémantique vanilla des ingrédients
//! (planches d'essences mélangées acceptées). Les motifs sont normalisés (lignes/colonnes vides
//! retirées) et testés aussi en miroir horizontal, comme `ShapedRecipe.matches`.
use rustc_hash::FxHashMap;
use std::sync::{Arc, OnceLock, RwLock};
use voxel_core::registry::RecipeShape;
use voxel_core::{registry, ItemId, ItemStack};

/// Ingrédient : ensemble trié d'objets acceptés.
type Ingredient = Vec<ItemId>;

#[derive(Clone, Debug)]
pub struct Shaped {
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Option<Ingredient>>,
    pub result: ItemId,
    pub count: u8,
}

#[derive(Clone, Debug)]
pub struct Shapeless {
    pub ingredients: Vec<Ingredient>,
    pub result: ItemId,
    pub count: u8,
}

pub struct RecipeBook {
    pub shaped: Vec<Shaped>,
    pub shapeless: Vec<Shapeless>,
}

static BOOK: OnceLock<RecipeBook> = OnceLock::new();

/// Recettes ajoutées par des mods de données (`mods/<nom>/data/<ns>/recipes`), remplacées en bloc
/// à l'ouverture d'un serveur. Consultées APRÈS les recettes vanilla (qui gardent la priorité).
/// État global au processus : un seul serveur actif par processus en pratique (dédié ou solo).
static EXTRA: RwLock<Option<Arc<RecipeBook>>> = RwLock::new(None);

pub fn recipes() -> &'static RecipeBook {
    BOOK.get_or_init(build)
}

impl Shaped {
    /// Motif `width` x `height` (row-major) ; les lignes et colonnes vides sont retirées.
    /// `None` si le motif est vide ou de taille invalide.
    pub fn new(width: usize, height: usize, cells: Vec<Option<Vec<ItemId>>>, result: ItemId, count: u8) -> Option<Shaped> {
        if width == 0 || height == 0 || width > 3 || height > 3 || cells.len() != width * height {
            return None;
        }
        let (w, h, cells) = trim(width, height, &cells);
        (w > 0).then_some(Shaped { width: w, height: h, cells, result, count })
    }
}

/// Remplace les recettes de mods (liste vide : retire tout).
pub fn set_extra_recipes(shaped: Vec<Shaped>, shapeless: Vec<Shapeless>) {
    let book = (!shaped.is_empty() || !shapeless.is_empty()).then(|| Arc::new(RecipeBook { shaped, shapeless }));
    *EXTRA.write().unwrap_or_else(|e| e.into_inner()) = book;
}

/// Recettes de mods actuellement installées (`None` si aucune).
pub fn extra_recipes() -> Option<Arc<RecipeBook>> {
    EXTRA.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Résultat d'une grille selon les seules recettes vanilla (détection des conflits de mods).
pub fn vanilla_craft_result(grid: &[ItemStack], w: usize, h: usize) -> ItemStack {
    match_book(recipes(), grid, w, h)
}

/// Retire les lignes et colonnes vides d'un motif.
fn trim<T: Clone>(w: usize, h: usize, cells: &[Option<T>]) -> (usize, usize, Vec<Option<T>>) {
    let filled = |x: usize, y: usize| cells[y * w + x].is_some();
    let rows: Vec<usize> = (0..h).filter(|&y| (0..w).any(|x| filled(x, y))).collect();
    let cols: Vec<usize> = (0..w).filter(|&x| (0..h).any(|y| filled(x, y))).collect();
    if rows.is_empty() {
        return (0, 0, Vec::new());
    }
    let (y0, y1) = (rows[0], *rows.last().unwrap());
    let (x0, x1) = (cols[0], *cols.last().unwrap());
    let (nw, nh) = (x1 - x0 + 1, y1 - y0 + 1);
    let mut out = Vec::with_capacity(nw * nh);
    for y in y0..=y1 {
        for x in x0..=x1 {
            out.push(cells[y * w + x].clone());
        }
    }
    (nw, nh, out)
}

fn build() -> RecipeBook {
    let r = registry();
    // Fusion des variantes : clé = (résultat, quantité, forme, masque de cases vides).
    type ShapeKey = (ItemId, u8, usize, usize, Vec<bool>);
    let mut shaped_map: FxHashMap<ShapeKey, Vec<Vec<ItemId>>> = FxHashMap::default();
    let mut shaped_order = Vec::new();
    let mut shapeless_map: FxHashMap<(ItemId, u8, usize), Vec<Vec<ItemId>>> = FxHashMap::default();
    let mut shapeless_order = Vec::new();
    for rec in &r.recipes {
        match &rec.shape {
            RecipeShape::Shaped { width, height, pattern } => {
                let (w, h, cells) = trim(*width as usize, *height as usize, pattern);
                if w == 0 {
                    continue;
                }
                let mask: Vec<bool> = cells.iter().map(|c| c.is_some()).collect();
                let key = (rec.result, rec.count, w, h, mask);
                let e = shaped_map.entry(key.clone()).or_insert_with(|| {
                    shaped_order.push(key.clone());
                    vec![Vec::new(); w * h]
                });
                for (i, c) in cells.iter().enumerate() {
                    if let Some(id) = c {
                        if !e[i].contains(id) {
                            e[i].push(*id);
                        }
                    }
                }
            }
            RecipeShape::Shapeless { ingredients } => {
                let key = (rec.result, rec.count, ingredients.len());
                let e = shapeless_map.entry(key).or_insert_with(|| {
                    shapeless_order.push(key);
                    vec![Vec::new(); ingredients.len()]
                });
                for (i, id) in ingredients.iter().enumerate() {
                    if !e[i].contains(id) {
                        e[i].push(*id);
                    }
                }
            }
        }
    }
    let shaped = shaped_order
        .into_iter()
        .map(|k| {
            let sets = &shaped_map[&k];
            let (result, count, width, height, mask) = k;
            let cells = mask.iter().zip(sets).map(|(&m, s)| if m { Some(s.clone()) } else { None }).collect();
            Shaped { width, height, cells, result, count }
        })
        .collect();
    let shapeless =
        shapeless_order.into_iter().map(|k| Shapeless { ingredients: shapeless_map[&k].clone(), result: k.0, count: k.1 }).collect();
    RecipeBook { shaped, shapeless }
}

fn shaped_matches(rec: &Shaped, w: usize, h: usize, cells: &[Option<ItemId>]) -> bool {
    if rec.width != w || rec.height != h {
        return false;
    }
    let check = |mirror: bool| {
        (0..h).all(|y| {
            (0..w).all(|x| {
                let rx = if mirror { w - 1 - x } else { x };
                match (&rec.cells[y * w + rx], cells[y * w + x]) {
                    (None, None) => true,
                    (Some(ing), Some(id)) => ing.contains(&id),
                    _ => false,
                }
            })
        })
    };
    check(false) || check(true)
}

fn shapeless_matches(rec: &Shapeless, items: &[ItemId]) -> bool {
    if rec.ingredients.len() != items.len() {
        return false;
    }
    // Appariement biparti (au plus 9 éléments) par retour arrière.
    fn assign(i: usize, items: &[ItemId], ings: &[Ingredient], used: &mut [bool]) -> bool {
        if i == items.len() {
            return true;
        }
        for (j, ing) in ings.iter().enumerate() {
            if !used[j] && ing.contains(&items[i]) {
                used[j] = true;
                if assign(i + 1, items, ings, used) {
                    return true;
                }
                used[j] = false;
            }
        }
        false
    }
    let mut used = vec![false; rec.ingredients.len()];
    assign(0, items, &rec.ingredients, &mut used)
}

/// Résultat de la grille `grid` (`w` x `h`, row-major) ; vide si aucune recette.
pub fn craft_result(grid: &[ItemStack], w: usize, h: usize) -> ItemStack {
    let r = match_book(recipes(), grid, w, h);
    if !r.is_empty() {
        return r;
    }
    match extra_recipes() {
        Some(book) => match_book(&book, grid, w, h),
        None => ItemStack::EMPTY,
    }
}

fn match_book(book: &RecipeBook, grid: &[ItemStack], w: usize, h: usize) -> ItemStack {
    if grid.len() < w * h || grid.iter().all(|s| s.is_empty()) {
        return ItemStack::EMPTY;
    }
    let cells: Vec<Option<ItemId>> = grid[..w * h].iter().map(|s| (!s.is_empty()).then_some(s.item)).collect();
    let (tw, th, trimmed) = trim(w, h, &cells);
    for rec in &book.shaped {
        if shaped_matches(rec, tw, th, &trimmed) {
            return ItemStack::new(rec.result, rec.count);
        }
    }
    let items: Vec<ItemId> = cells.iter().flatten().copied().collect();
    for rec in &book.shapeless {
        if shapeless_matches(rec, &items) {
            return ItemStack::new(rec.result, rec.count);
        }
    }
    ItemStack::EMPTY
}

/// Objet restant dans la grille après consommation (`Item.getContainerItem`).
pub fn container_item(item: ItemId) -> ItemStack {
    match registry().item(item).map(|d| d.name.as_str()) {
        Some("milk_bucket") | Some("water_bucket") | Some("lava_bucket") => ItemStack::of("bucket", 1),
        Some("honey_bottle") | Some("dragon_breath") => ItemStack::of("glass_bottle", 1),
        _ => ItemStack::EMPTY,
    }
}

/// Consomme un exemplaire de chaque case non vide (atomique). Renvoie les objets restants
/// qui n'ont pas pu rester dans la grille (à donner au joueur).
pub fn consume(grid: &mut [ItemStack]) -> Vec<ItemStack> {
    let mut extra = Vec::new();
    for s in grid.iter_mut() {
        if s.is_empty() {
            continue;
        }
        let rem = container_item(s.item);
        s.shrink(1);
        if !rem.is_empty() {
            if s.is_empty() {
                *s = rem;
            } else {
                extra.push(rem);
            }
        }
    }
    extra
}

#[cfg(test)]
mod tests {
    use super::*;

    fn g(names: &[&str]) -> Vec<ItemStack> {
        names.iter().map(|n| if n.is_empty() { ItemStack::EMPTY } else { ItemStack::of(n, 1) }).collect()
    }

    #[test]
    fn wood_to_pickaxe_chain() {
        // Bûche -> 4 planches (2x2, n'importe quelle case).
        let r = craft_result(&g(&["", "", "", "oak_log"]), 2, 2);
        assert_eq!((r.name(), r.count), ("oak_planks", 4));
        // Planches -> 4 bâtons, décalés dans la grille 3x3.
        let r = craft_result(&g(&["", "", "", "", "", "oak_planks", "", "", "oak_planks"]), 3, 3);
        assert_eq!((r.name(), r.count), ("stick", 4));
        // Établi avec planches d'essences mélangées (tag #planks vanilla).
        let r = craft_result(&g(&["oak_planks", "birch_planks", "spruce_planks", "oak_planks"]), 2, 2);
        assert_eq!(r.name(), "crafting_table");
        // Pioche en bois.
        let r = craft_result(&g(&["oak_planks", "oak_planks", "birch_planks", "", "stick", "", "", "stick", ""]), 3, 3);
        assert_eq!(r.name(), "wooden_pickaxe");
        // Recette 3x3 impossible en 2x2 ; recette introuvable.
        assert!(craft_result(&g(&["stick", "oak_planks", "", ""]), 2, 2).is_empty());
        assert!(craft_result(&g(&["dirt", "", "", "", "", "", "", "", "diamond"]), 3, 3).is_empty());
        assert!(craft_result(&g(&["", "", "", ""]), 2, 2).is_empty());
    }

    #[test]
    fn mirrored_and_shapeless() {
        // Hache en miroir (vanilla accepte les deux orientations).
        let a = craft_result(&g(&["oak_planks", "oak_planks", "", "oak_planks", "stick", "", "", "stick", ""]), 3, 3);
        let b = craft_result(&g(&["oak_planks", "oak_planks", "", "stick", "oak_planks", "", "stick", "", ""]), 3, 3);
        assert_eq!(a.name(), "wooden_axe");
        assert_eq!(b.name(), "wooden_axe", "miroir horizontal");
        // Sans forme : torche n'est pas sans forme, mais le pain/teinture oui (os -> poudre d'os x3).
        let r = craft_result(&g(&["", "bone", "", ""]), 2, 2);
        assert_eq!((r.name(), r.count), ("bone_meal", 3));
    }

    #[test]
    fn consume_is_atomic_and_returns_containers() {
        let mut grid = g(&["milk_bucket", "milk_bucket", "milk_bucket", "sugar", "egg", "sugar", "wheat", "wheat", "wheat"]);
        assert_eq!(craft_result(&grid, 3, 3).name(), "cake");
        let extra = consume(&mut grid);
        assert!(extra.is_empty());
        assert_eq!(grid[0].name(), "bucket");
        assert!(grid[3].is_empty() && grid[8].is_empty());
    }
}
