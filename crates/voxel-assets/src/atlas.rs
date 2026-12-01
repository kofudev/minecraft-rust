//! Atlas de textures (blocs + items), avec animations.
use image::RgbaImage;
use rustc_hash::FxHashMap;

/// Emplacement d'une texture dans l'atlas. UV normalisées [0,1].
#[derive(Clone, Debug, PartialEq)]
pub struct AtlasSprite {
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
    pub u0: f32,
    pub v0: f32,
    pub u1: f32,
    pub v1: f32,
    /// Animation (eau, lave, feu, portail...) : le client copie la frame courante à (x, y).
    pub animation: Option<SpriteAnimation>,
}

impl AtlasSprite {
    /// UV interpolée pour des coordonnées de texture vanilla en pixels 0..16.
    #[inline]
    pub fn uv(&self, u16px: f32, v16px: f32) -> [f32; 2] {
        [self.u0 + (self.u1 - self.u0) * (u16px / 16.0), self.v0 + (self.v1 - self.v0) * (v16px / 16.0)]
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct SpriteAnimation {
    /// Images de chaque frame (taille w x h du sprite).
    pub frames: Vec<RgbaImage>,
    /// Séquence (index de frame, durée en ticks).
    pub sequence: Vec<(u32, u32)>,
    pub interpolate: bool,
}

pub struct TextureAtlas {
    pub width: u32,
    pub height: u32,
    /// Image niveau 0 (RGBA8). Le client génère les mipmaps (4 niveaux comme vanilla).
    pub image: RgbaImage,
    pub sprites: FxHashMap<String, AtlasSprite>,
    pub missing: AtlasSprite,
}

impl TextureAtlas {
    /// Sprite par nom vanilla ("block/stone", "item/stick") ; sprite manquant sinon.
    pub fn sprite(&self, name: &str) -> &AtlasSprite {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        self.sprites.get(name).unwrap_or(&self.missing)
    }
    pub fn has(&self, name: &str) -> bool {
        self.sprites.contains_key(name.strip_prefix("minecraft:").unwrap_or(name))
    }
}

/// Alignement des sprites dans l'atlas : 16 px, ce qui suffit pour 4 niveaux de mipmaps
/// (16 -> 1 px) sans qu'un texel de mip ne mélange deux sprites (comme l'atlas vanilla).
pub const ALIGN: u32 = 16;
/// Côté maximal de l'atlas (garde-fou contre un pack importé démesuré).
pub const MAX_SIZE: u32 = 8192;

/// Construit l'atlas à partir des textures `names` présentes dans `pack` (animations lues
/// dans `pack.mcmeta`), plus [`crate::fallback::extra_atlas_textures`] (étapes de casse,
/// fluides, feu...) lorsqu'elles sont présentes, et un sprite `missing` (damier magenta/noir).
/// Déterministe : ordre de placement par taille décroissante puis par nom.
pub fn build_atlas(pack: &crate::RawPack, names: &[String]) -> TextureAtlas {
    // Sprite = (nom, image de la frame 0, animation).
    let mut entries: Vec<(String, RgbaImage, Option<SpriteAnimation>)> = Vec::new();
    let mut seen = rustc_hash::FxHashSet::default();
    let extra = crate::fallback::extra_atlas_textures();
    for name in names.iter().chain(extra.iter()) {
        let name = name.strip_prefix("minecraft:").unwrap_or(name);
        if name == "missing" || !seen.insert(name.to_string()) {
            continue;
        }
        let Some(img) = pack.textures.get(name) else { continue };
        if img.width() == 0 || img.height() == 0 || img.width() > MAX_SIZE / 4 || img.height() > MAX_SIZE * 8 {
            log::warn!("texture {name} ignorée (taille {}x{})", img.width(), img.height());
            continue;
        }
        let (frame0, anim) = match pack.mcmeta.get(name).and_then(|m| parse_animation(m, img)) {
            Some(a) => (a.frames[a.sequence.first().map(|s| s.0 as usize).unwrap_or(0).min(a.frames.len() - 1)].clone(), Some(a)),
            None => (img.clone(), None),
        };
        entries.push((name.to_string(), frame0, anim));
    }
    entries.push(("missing".into(), crate::fallback::missing_texture(), None));
    // Tri : hauteur décroissante, largeur décroissante, nom (déterminisme).
    entries.sort_by(|a, b| (slot(b.1.height()), slot(b.1.width()), &a.0).cmp(&(slot(a.1.height()), slot(a.1.width()), &b.0)));
    let area: u64 = entries.iter().map(|e| slot(e.1.width()) as u64 * slot(e.1.height()) as u64).sum();
    let max_w = entries.iter().map(|e| slot(e.1.width())).max().unwrap_or(ALIGN);
    let mut width = ((area as f64).sqrt().ceil() as u32).next_power_of_two().max(max_w.next_power_of_two()).max(ALIGN);
    let (placements, mut height) = loop {
        let (p, h) = shelf_pack(&entries, width);
        if h <= width * 2 || width >= MAX_SIZE {
            break (p, h);
        }
        width *= 2;
    };
    height = height.next_power_of_two().max(ALIGN);
    if height > MAX_SIZE {
        log::warn!("atlas tronqué : {width}x{height} > {MAX_SIZE}");
    }
    let mut image = RgbaImage::new(width, height.min(MAX_SIZE));
    let mut sprites = FxHashMap::default();
    let mut missing = None;
    for ((name, img, anim), (x, y)) in entries.into_iter().zip(placements) {
        let (w, h) = (img.width(), img.height());
        if y + slot(h) > image.height() {
            continue;
        }
        blit_padded(&mut image, &img, x, y);
        let sp = AtlasSprite {
            x,
            y,
            w,
            h,
            u0: x as f32 / width as f32,
            v0: y as f32 / image.height() as f32,
            u1: (x + w) as f32 / width as f32,
            v1: (y + h) as f32 / image.height() as f32,
            animation: anim,
        };
        if name == "missing" {
            missing = Some(sp);
        } else {
            sprites.insert(name, sp);
        }
    }
    let missing = missing.unwrap_or(AtlasSprite { x: 0, y: 0, w: 16, h: 16, u0: 0.0, v0: 0.0, u1: 0.0, v1: 0.0, animation: None });
    TextureAtlas { width, height: image.height(), image, sprites, missing }
}

/// Taille d'emplacement arrondie à l'alignement.
fn slot(v: u32) -> u32 {
    v.div_ceil(ALIGN).max(1) * ALIGN
}

/// Rangement par étagères (entrées triées par hauteur décroissante).
fn shelf_pack(entries: &[(String, RgbaImage, Option<SpriteAnimation>)], width: u32) -> (Vec<(u32, u32)>, u32) {
    let (mut x, mut y, mut shelf_h) = (0u32, 0u32, 0u32);
    let mut out = Vec::with_capacity(entries.len());
    for e in entries {
        let (w, h) = (slot(e.1.width()).min(width), slot(e.1.height()));
        if x + w > width {
            x = 0;
            y += shelf_h;
            shelf_h = 0;
        }
        out.push((x, y));
        x += w;
        shelf_h = shelf_h.max(h);
    }
    (out, y + shelf_h)
}

/// Copie le sprite et prolonge ses bords jusqu'à la fin de son emplacement aligné
/// (limite le saignement des mipmaps pour les tailles non multiples de 16).
fn blit_padded(dst: &mut RgbaImage, src: &RgbaImage, x: u32, y: u32) {
    let (w, h) = (src.width(), src.height());
    let (sw, sh) = (slot(w), slot(h));
    for dy in 0..sh {
        for dx in 0..sw {
            let (px, py) = (x + dx, y + dy);
            if px < dst.width() && py < dst.height() {
                dst.put_pixel(px, py, *src.get_pixel(dx.min(w - 1), dy.min(h - 1)));
            }
        }
    }
}

/// Lit un `.png.mcmeta` vanilla et découpe les frames de `img`.
/// Taille de frame : `width`/`height` explicites, sinon carré de côté min(l, h)
/// (`AnimationMetadataSection.getFrameSize` 1.16.5). Frames en ordre ligne par ligne.
/// `frametime` par défaut 1 ; entrées de `frames` : entier ou `{index, time}` ; index
/// invalides ignorés. Renvoie None si pas d'animation exploitable (une seule frame).
pub fn parse_animation(mcmeta: &str, img: &RgbaImage) -> Option<SpriteAnimation> {
    let v: serde_json::Value = serde_json::from_str(mcmeta).ok()?;
    let a = v.get("animation")?;
    let num = |k: &str| a.get(k).and_then(|x| x.as_u64()).map(|x| x.min(u32::MAX as u64) as u32);
    let (iw, ih) = (img.width(), img.height());
    let (fw, fh) = match (num("width"), num("height")) {
        (Some(w), Some(h)) => (w, h),
        (Some(w), None) => (w, ih),
        (None, Some(h)) => (iw, h),
        (None, None) => (iw.min(ih), iw.min(ih)),
    };
    if fw == 0 || fh == 0 || fw > iw || fh > ih {
        return None;
    }
    let (cols, rows) = (iw / fw, ih / fh);
    let count = (cols * rows).min(1024);
    if count < 2 {
        return None;
    }
    let frames: Vec<RgbaImage> =
        (0..count).map(|i| image::imageops::crop_imm(img, (i % cols) * fw, (i / cols) * fh, fw, fh).to_image()).collect();
    let default_time = num("frametime").unwrap_or(1).max(1);
    let mut sequence = Vec::new();
    match a.get("frames").and_then(|f| f.as_array()) {
        Some(list) => {
            for f in list.iter().take(4096) {
                let (idx, t) = if let Some(i) = f.as_u64() {
                    (i, default_time)
                } else {
                    let i = f.get("index").and_then(|x| x.as_u64());
                    let t = f.get("time").and_then(|x| x.as_u64()).map(|t| t.clamp(1, u32::MAX as u64) as u32).unwrap_or(default_time);
                    match i {
                        Some(i) => (i, t),
                        None => continue,
                    }
                };
                if idx < count as u64 {
                    sequence.push((idx as u32, t));
                }
            }
        }
        None => sequence.extend((0..count).map(|i| (i, default_time))),
    }
    if sequence.is_empty() {
        return None;
    }
    let interpolate = a.get("interpolate").and_then(|x| x.as_bool()).unwrap_or(false);
    Some(SpriteAnimation { frames, sequence, interpolate })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::RawPack;

    fn pack_with(names: &[(&str, u32, u32)]) -> RawPack {
        let mut p = RawPack::default();
        for (n, w, h) in names {
            p.textures.insert(n.to_string(), RgbaImage::from_pixel(*w, *h, image::Rgba([10, 20, 30, 255])));
        }
        p
    }

    #[test]
    fn sans_chevauchement_aligne_puissance_de_deux() {
        let mut list = vec![("block/a", 16, 16), ("block/b", 32, 32), ("block/c", 8, 8), ("block/d", 64, 16), ("block/e", 16, 48)];
        let many: Vec<String> = (0..300).map(|i| format!("block/x{i}")).collect();
        for n in &many {
            list.push((n.as_str(), 16, 16));
        }
        let pack = pack_with(&list);
        let names: Vec<String> = list.iter().map(|l| l.0.to_string()).collect();
        let atlas = build_atlas(&pack, &names);
        assert!(atlas.width.is_power_of_two() && atlas.height.is_power_of_two());
        assert_eq!(atlas.sprites.len(), names.len());
        let mut rects: Vec<(u32, u32, u32, u32)> = atlas.sprites.values().map(|s| (s.x, s.y, slot(s.w), slot(s.h))).collect();
        rects.push((atlas.missing.x, atlas.missing.y, 16, 16));
        for (i, a) in rects.iter().enumerate() {
            assert_eq!(a.0 % ALIGN, 0);
            assert_eq!(a.1 % ALIGN, 0);
            assert!(a.0 + a.2 <= atlas.width && a.1 + a.3 <= atlas.height);
            for b in &rects[i + 1..] {
                let disjoint = a.0 + a.2 <= b.0 || b.0 + b.2 <= a.0 || a.1 + a.3 <= b.1 || b.1 + b.3 <= a.1;
                assert!(disjoint, "{a:?} chevauche {b:?}");
            }
        }
        let s = atlas.sprite("block/b");
        assert_eq!((s.w, s.h), (32, 32));
        assert!((s.u1 - s.u0 - 32.0 / atlas.width as f32).abs() < 1e-6);
        // Le sprite manquant est un damier magenta/noir.
        let m = &atlas.missing;
        assert_eq!(atlas.image.get_pixel(m.x + 8, m.y).0, [248, 0, 248, 255]);
        assert!(std::ptr::eq(atlas.sprite("block/inconnu"), &atlas.missing));
    }

    #[test]
    fn animations_decoupees() {
        let mut pack = RawPack::default();
        let mut strip = RgbaImage::new(16, 64);
        for f in 0..4u32 {
            for y in 0..16 {
                for x in 0..16 {
                    strip.put_pixel(x, f * 16 + y, image::Rgba([f as u8 * 50, 0, 0, 255]));
                }
            }
        }
        pack.textures.insert("block/anim".into(), strip.clone());
        pack.mcmeta.insert(
            "block/anim".into(),
            r#"{"animation":{"frametime":3,"frames":[2,{"index":0,"time":7},9,1],"interpolate":true}}"#.into(),
        );
        pack.textures.insert("block/simple".into(), strip);
        pack.mcmeta.insert("block/simple".into(), r#"{"animation":{}}"#.into());
        let atlas = build_atlas(&pack, &["block/anim".into(), "block/simple".into()]);
        let s = atlas.sprite("block/anim");
        assert_eq!((s.w, s.h), (16, 16));
        let a = s.animation.as_ref().unwrap();
        assert_eq!(a.frames.len(), 4);
        assert_eq!(a.sequence, vec![(2, 3), (0, 7), (1, 3)]);
        assert!(a.interpolate);
        // Frame affichée au repos = première de la séquence (index 2).
        assert_eq!(atlas.image.get_pixel(s.x, s.y).0[0], 100);
        let b = atlas.sprite("block/simple").animation.as_ref().unwrap();
        assert_eq!(b.sequence, vec![(0, 1), (1, 1), (2, 1), (3, 1)]);
        // mcmeta invalide : texture non animée, sans panique.
        assert!(parse_animation("{pas du json", &RgbaImage::new(16, 32)).is_none());
        assert!(parse_animation(r#"{"animation":{"width":0}}"#, &RgbaImage::new(16, 32)).is_none());
    }
}
