//! Raccourcis clavier/souris (KeyBinding vanilla), noms persistés, conflits, sensibilité.
//!
//! Les touches par défaut utilisent des codes **physiques** (`KeyCode`) : la position de W
//! sur un clavier QWERTY est celle de Z sur AZERTY, donc ZQSD fonctionne sans réglage.
use std::collections::BTreeMap;
use winit::keyboard::KeyCode;

/// Entrée liée à une action.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Binding {
    Key(KeyCode),
    /// Bouton souris : 0 gauche, 1 droit, 2 milieu, 3.. autres.
    Mouse(u8),
    None,
}

/// Actions configurables (ordre et catégories de l'écran Contrôles vanilla).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Action {
    Jump,
    Sneak,
    Sprint,
    Left,
    Right,
    Back,
    Forward,
    Attack,
    PickItem,
    Use,
    Drop,
    Hotbar(u8),
    Inventory,
    SwapOffhand,
    PlayerList,
    Chat,
    Command,
    Screenshot,
    TogglePerspective,
    Fullscreen,
}

pub const ALL_ACTIONS: [Action; 28] = [
    Action::Jump,
    Action::Sneak,
    Action::Sprint,
    Action::Left,
    Action::Right,
    Action::Back,
    Action::Forward,
    Action::Attack,
    Action::PickItem,
    Action::Use,
    Action::Drop,
    Action::Hotbar(0),
    Action::Hotbar(1),
    Action::Hotbar(2),
    Action::Hotbar(3),
    Action::Hotbar(4),
    Action::Hotbar(5),
    Action::Hotbar(6),
    Action::Hotbar(7),
    Action::Hotbar(8),
    Action::Inventory,
    Action::SwapOffhand,
    Action::PlayerList,
    Action::Chat,
    Action::Command,
    Action::Screenshot,
    Action::TogglePerspective,
    Action::Fullscreen,
];

impl Action {
    /// Identifiant persistant (nom de l'option vanilla `key_key.*`).
    pub fn id(self) -> String {
        match self {
            Action::Jump => "key.jump".into(),
            Action::Sneak => "key.sneak".into(),
            Action::Sprint => "key.sprint".into(),
            Action::Left => "key.left".into(),
            Action::Right => "key.right".into(),
            Action::Back => "key.back".into(),
            Action::Forward => "key.forward".into(),
            Action::Attack => "key.attack".into(),
            Action::PickItem => "key.pickItem".into(),
            Action::Use => "key.use".into(),
            Action::Drop => "key.drop".into(),
            Action::Hotbar(i) => format!("key.hotbar.{}", i + 1),
            Action::Inventory => "key.inventory".into(),
            Action::SwapOffhand => "key.swapOffhand".into(),
            Action::PlayerList => "key.playerlist".into(),
            Action::Chat => "key.chat".into(),
            Action::Command => "key.command".into(),
            Action::Screenshot => "key.screenshot".into(),
            Action::TogglePerspective => "key.togglePerspective".into(),
            Action::Fullscreen => "key.fullscreen".into(),
        }
    }
    /// Libellé français.
    pub fn label(self) -> String {
        match self {
            Action::Jump => "Sauter".into(),
            Action::Sneak => "S'accroupir".into(),
            Action::Sprint => "Courir".into(),
            Action::Left => "Aller à gauche".into(),
            Action::Right => "Aller à droite".into(),
            Action::Back => "Reculer".into(),
            Action::Forward => "Avancer".into(),
            Action::Attack => "Attaquer/Détruire".into(),
            Action::PickItem => "Choisir le bloc".into(),
            Action::Use => "Utiliser/Placer".into(),
            Action::Drop => "Jeter l'objet".into(),
            Action::Hotbar(i) => format!("Emplacement {} de la barre", i + 1),
            Action::Inventory => "Ouvrir l'inventaire".into(),
            Action::SwapOffhand => "Échanger les mains".into(),
            Action::PlayerList => "Liste des joueurs".into(),
            Action::Chat => "Ouvrir le tchat".into(),
            Action::Command => "Ouvrir une commande".into(),
            Action::Screenshot => "Capture d'écran".into(),
            Action::TogglePerspective => "Changer de perspective".into(),
            Action::Fullscreen => "Plein écran".into(),
        }
    }
    pub fn category(self) -> &'static str {
        match self {
            Action::Jump | Action::Sneak | Action::Sprint | Action::Left | Action::Right | Action::Back | Action::Forward => "Mouvement",
            Action::Attack | Action::PickItem | Action::Use => "Jeu",
            Action::Drop | Action::Hotbar(_) | Action::Inventory | Action::SwapOffhand => "Inventaire",
            Action::PlayerList | Action::Chat | Action::Command => "Multijoueur",
            _ => "Divers",
        }
    }
    pub fn default_binding(self) -> Binding {
        use KeyCode::*;
        Binding::Key(match self {
            Action::Jump => Space,
            Action::Sneak => ShiftLeft,
            Action::Sprint => ControlLeft,
            Action::Left => KeyA,
            Action::Right => KeyD,
            Action::Back => KeyS,
            Action::Forward => KeyW,
            Action::Attack => return Binding::Mouse(0),
            Action::PickItem => return Binding::Mouse(2),
            Action::Use => return Binding::Mouse(1),
            Action::Drop => KeyQ,
            Action::Hotbar(i) => [Digit1, Digit2, Digit3, Digit4, Digit5, Digit6, Digit7, Digit8, Digit9][i as usize % 9],
            Action::Inventory => KeyE,
            Action::SwapOffhand => KeyF,
            Action::PlayerList => Tab,
            Action::Chat => KeyT,
            Action::Command => Slash,
            Action::Screenshot => F2,
            Action::TogglePerspective => F5,
            Action::Fullscreen => F11,
        })
    }
}

/// Table nom persistant <-> code physique (noms winit).
const KEY_NAMES: &[(KeyCode, &str)] = {
    use KeyCode::*;
    &[
        (KeyA, "KeyA"),
        (KeyB, "KeyB"),
        (KeyC, "KeyC"),
        (KeyD, "KeyD"),
        (KeyE, "KeyE"),
        (KeyF, "KeyF"),
        (KeyG, "KeyG"),
        (KeyH, "KeyH"),
        (KeyI, "KeyI"),
        (KeyJ, "KeyJ"),
        (KeyK, "KeyK"),
        (KeyL, "KeyL"),
        (KeyM, "KeyM"),
        (KeyN, "KeyN"),
        (KeyO, "KeyO"),
        (KeyP, "KeyP"),
        (KeyQ, "KeyQ"),
        (KeyR, "KeyR"),
        (KeyS, "KeyS"),
        (KeyT, "KeyT"),
        (KeyU, "KeyU"),
        (KeyV, "KeyV"),
        (KeyW, "KeyW"),
        (KeyX, "KeyX"),
        (KeyY, "KeyY"),
        (KeyZ, "KeyZ"),
        (Digit0, "Digit0"),
        (Digit1, "Digit1"),
        (Digit2, "Digit2"),
        (Digit3, "Digit3"),
        (Digit4, "Digit4"),
        (Digit5, "Digit5"),
        (Digit6, "Digit6"),
        (Digit7, "Digit7"),
        (Digit8, "Digit8"),
        (Digit9, "Digit9"),
        (F1, "F1"),
        (F2, "F2"),
        (F3, "F3"),
        (F4, "F4"),
        (F5, "F5"),
        (F6, "F6"),
        (F7, "F7"),
        (F8, "F8"),
        (F9, "F9"),
        (F10, "F10"),
        (F11, "F11"),
        (F12, "F12"),
        (Space, "Space"),
        (Tab, "Tab"),
        (Enter, "Enter"),
        (Escape, "Escape"),
        (Backspace, "Backspace"),
        (CapsLock, "CapsLock"),
        (ShiftLeft, "ShiftLeft"),
        (ShiftRight, "ShiftRight"),
        (ControlLeft, "ControlLeft"),
        (ControlRight, "ControlRight"),
        (AltLeft, "AltLeft"),
        (AltRight, "AltRight"),
        (ArrowUp, "ArrowUp"),
        (ArrowDown, "ArrowDown"),
        (ArrowLeft, "ArrowLeft"),
        (ArrowRight, "ArrowRight"),
        (Insert, "Insert"),
        (Delete, "Delete"),
        (Home, "Home"),
        (End, "End"),
        (PageUp, "PageUp"),
        (PageDown, "PageDown"),
        (Minus, "Minus"),
        (Equal, "Equal"),
        (BracketLeft, "BracketLeft"),
        (BracketRight, "BracketRight"),
        (Backslash, "Backslash"),
        (Semicolon, "Semicolon"),
        (Quote, "Quote"),
        (Backquote, "Backquote"),
        (Comma, "Comma"),
        (Period, "Period"),
        (Slash, "Slash"),
        (IntlBackslash, "IntlBackslash"),
        (Numpad0, "Numpad0"),
        (Numpad1, "Numpad1"),
        (Numpad2, "Numpad2"),
        (Numpad3, "Numpad3"),
        (Numpad4, "Numpad4"),
        (Numpad5, "Numpad5"),
        (Numpad6, "Numpad6"),
        (Numpad7, "Numpad7"),
        (Numpad8, "Numpad8"),
        (Numpad9, "Numpad9"),
        (NumpadAdd, "NumpadAdd"),
        (NumpadSubtract, "NumpadSubtract"),
        (NumpadMultiply, "NumpadMultiply"),
        (NumpadDivide, "NumpadDivide"),
        (NumpadDecimal, "NumpadDecimal"),
        (NumpadEnter, "NumpadEnter"),
    ]
};

pub fn key_name(k: KeyCode) -> Option<&'static str> {
    KEY_NAMES.iter().find(|(c, _)| *c == k).map(|(_, n)| *n)
}

pub fn key_from_name(s: &str) -> Option<KeyCode> {
    KEY_NAMES.iter().find(|(_, n)| *n == s).map(|(c, _)| *c)
}

impl Binding {
    /// Forme persistée : "KeyW", "Mouse0", "None".
    pub fn to_config(self) -> String {
        match self {
            Binding::Key(k) => key_name(k).unwrap_or("None").to_string(),
            Binding::Mouse(b) => format!("Mouse{b}"),
            Binding::None => "None".into(),
        }
    }
    pub fn from_config(s: &str) -> Option<Binding> {
        if s == "None" {
            return Some(Binding::None);
        }
        if let Some(n) = s.strip_prefix("Mouse") {
            return n.parse().ok().map(Binding::Mouse);
        }
        key_from_name(s).map(Binding::Key)
    }
    /// Nom affiché (français). `layout` : caractère réellement produit par la touche
    /// physique sur la disposition de l'utilisateur, s'il a été observé.
    pub fn display(self, layout: Option<&str>) -> String {
        use KeyCode::*;
        match self {
            Binding::None => "Aucune".into(),
            Binding::Mouse(0) => "Clic gauche".into(),
            Binding::Mouse(1) => "Clic droit".into(),
            Binding::Mouse(2) => "Clic molette".into(),
            Binding::Mouse(b) => format!("Bouton {}", b + 1),
            Binding::Key(k) => {
                let fixed = match k {
                    Space => "Espace",
                    Tab => "Tab",
                    Enter => "Entrée",
                    Escape => "Échap",
                    Backspace => "Retour arrière",
                    CapsLock => "Verr. Maj",
                    ShiftLeft => "Maj gauche",
                    ShiftRight => "Maj droite",
                    ControlLeft => "Ctrl gauche",
                    ControlRight => "Ctrl droit",
                    AltLeft => "Alt gauche",
                    AltRight => "Alt droit",
                    ArrowUp => "Haut",
                    ArrowDown => "Bas",
                    ArrowLeft => "Gauche",
                    ArrowRight => "Droite",
                    Delete => "Suppr",
                    Insert => "Inser",
                    Home => "Début",
                    End => "Fin",
                    PageUp => "Page préc.",
                    PageDown => "Page suiv.",
                    _ => "",
                };
                if !fixed.is_empty() {
                    return fixed.into();
                }
                if let Some(l) = layout.filter(|l| !l.trim().is_empty()) {
                    return l.to_uppercase();
                }
                let n = key_name(k).unwrap_or("?");
                n.strip_prefix("Key").or_else(|| n.strip_prefix("Digit")).map(|s| s.to_string()).unwrap_or_else(|| match k {
                    Slash => "/".into(),
                    Minus => "-".into(),
                    Equal => "=".into(),
                    Comma => ",".into(),
                    Period => ".".into(),
                    Semicolon => ";".into(),
                    Quote => "'".into(),
                    Backquote => "`".into(),
                    BracketLeft => "[".into(),
                    BracketRight => "]".into(),
                    Backslash => "\\".into(),
                    _ => n.replace("Numpad", "Pavé num. "),
                })
            }
        }
    }
}

/// Raccourcis actifs.
#[derive(Clone, Debug, PartialEq)]
pub struct KeyBindings {
    pub map: BTreeMap<Action, Binding>,
}

impl KeyBindings {
    pub fn defaults() -> Self {
        KeyBindings { map: ALL_ACTIONS.iter().map(|&a| (a, a.default_binding())).collect() }
    }
    /// Applique la configuration persistée (clés inconnues ignorées, jamais de panique).
    pub fn from_config(cfg: &BTreeMap<String, String>) -> Self {
        let mut kb = Self::defaults();
        for a in ALL_ACTIONS {
            if let Some(b) = cfg.get(&a.id()).and_then(|s| Binding::from_config(s)) {
                kb.map.insert(a, b);
            }
        }
        kb
    }
    pub fn to_config(&self) -> BTreeMap<String, String> {
        self.map.iter().map(|(a, b)| (a.id(), b.to_config())).collect()
    }
    pub fn get(&self, a: Action) -> Binding {
        self.map.get(&a).copied().unwrap_or(Binding::None)
    }
    /// Action(s) déclenchée(s) par une touche.
    pub fn actions_for(&self, b: Binding) -> impl Iterator<Item = Action> + '_ {
        self.map.iter().filter(move |(_, v)| **v == b && b != Binding::None).map(|(a, _)| *a)
    }
    /// Vrai si une autre action utilise la même entrée (affichée en rouge, comme vanilla).
    pub fn conflicts(&self, a: Action) -> bool {
        let b = self.get(a);
        b != Binding::None && self.map.iter().any(|(o, v)| *o != a && *v == b)
    }
}

/// Facteur de sensibilité vanilla (`MouseHandler.updateMouse`) : `f = s*0.6+0.2 ; f³*8`.
pub fn mouse_factor(sensitivity: f64) -> f64 {
    let f = sensitivity * 0.6 + 0.2;
    f * f * f * 8.0
}

/// Variation (yaw, pitch) en degrés pour un déplacement brut (pixels) de la souris :
/// `changeLookDirection(dx*f, dy*f*inv)` multiplie ensuite par 0.15.
pub fn look_delta(dx: f64, dy: f64, sensitivity: f64, invert: bool) -> (f32, f32) {
    let k = mouse_factor(sensitivity);
    let inv = if invert { -1.0 } else { 1.0 };
    ((dx * k * 0.15) as f32, (dy * k * inv * 0.15) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn physical_defaults_are_layout_independent() {
        let kb = KeyBindings::defaults();
        // Avancer = touche physique W (Z sur AZERTY), gauche = A physique (Q sur AZERTY).
        assert_eq!(kb.get(Action::Forward), Binding::Key(KeyCode::KeyW));
        assert_eq!(kb.get(Action::Left), Binding::Key(KeyCode::KeyA));
        assert_eq!(kb.get(Action::Attack), Binding::Mouse(0));
        assert_eq!(Binding::Key(KeyCode::KeyW).display(Some("z")), "Z");
        assert_eq!(Binding::Key(KeyCode::KeyW).display(None), "W");
        assert_eq!(Binding::Key(KeyCode::ShiftLeft).display(Some("")), "Maj gauche");
        assert!(ALL_ACTIONS.iter().all(|a| !kb.conflicts(*a)), "aucun conflit par défaut");
    }

    #[test]
    fn config_roundtrip_and_conflicts() {
        for (k, n) in KEY_NAMES {
            assert_eq!(Binding::from_config(n), Some(Binding::Key(*k)));
            assert_eq!(Binding::Key(*k).to_config(), *n);
        }
        assert_eq!(Binding::from_config("Mouse3"), Some(Binding::Mouse(3)));
        assert_eq!(Binding::from_config("n'importe quoi"), None);
        let mut kb = KeyBindings::defaults();
        kb.map.insert(Action::Jump, Binding::Key(KeyCode::KeyW));
        assert!(kb.conflicts(Action::Jump) && kb.conflicts(Action::Forward));
        assert!(!kb.conflicts(Action::Back));
        let cfg = kb.to_config();
        assert_eq!(KeyBindings::from_config(&cfg), kb);
        let mut bad = BTreeMap::new();
        bad.insert("key.jump".to_string(), "???".to_string());
        assert_eq!(KeyBindings::from_config(&bad).get(Action::Jump), Binding::Key(KeyCode::Space));
    }

    #[test]
    fn vanilla_mouse_sensitivity() {
        // Sensibilité 100 % : f = 0.8 -> 0.512*8 = 4.096 ; 10 px -> 6.144°.
        let (y, p) = look_delta(10.0, -5.0, 1.0, false);
        assert!((y - 6.144).abs() < 1e-4);
        assert!((p + 3.072).abs() < 1e-4);
        let (_, p) = look_delta(0.0, 10.0, 0.5, true);
        assert!(p < 0.0);
        assert!((mouse_factor(0.5) - 1.0).abs() < 1e-9, "50 % : f=0.5 -> 1.0");
    }
}
