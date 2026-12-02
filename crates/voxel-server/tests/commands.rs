//! Commandes réelles sur un serveur intégré : /locate, /effect, complétion, commande inconnue.
use std::time::{Duration, Instant};
use voxel_core::GameMode;
use voxel_net::{C2S, S2C};
use voxel_server::{start_integrated, ClientLink, WorldSettings};

struct Cli {
    link: ClientLink,
    chat: Vec<String>,
    effects: Vec<(u16, u8, i32, bool)>,
    tab: Vec<(u32, u16, Vec<String>)>,
    logged: bool,
}

impl Cli {
    fn pump(&mut self, secs: f32, mut stop: impl FnMut(&Cli) -> bool) -> bool {
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end {
            if let Ok(m) = self.link.rx.recv_timeout(Duration::from_millis(20)) {
                match m {
                    S2C::Login(_) => self.logged = true,
                    S2C::Chat { text, .. } => self.chat.push(text),
                    S2C::Effect { id, amplifier, duration, remove } => self.effects.push((id, amplifier, duration, remove)),
                    S2C::TabCompleteResult { id, start, matches } => self.tab.push((id, start, matches)),
                    _ => {}
                }
            }
            if stop(self) {
                return true;
            }
        }
        stop(self)
    }
    fn say(&mut self, t: &str) {
        let n = self.chat.len();
        self.link.tx.send(C2S::Chat { text: t.into() }).unwrap();
        assert!(self.pump(60.0, |c| c.chat.len() > n), "réponse à {t}");
    }
}

#[test]
fn locate_effect_and_completion_on_a_real_server() {
    let dir = std::env::temp_dir().join(format!("fc-cmd-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = WorldSettings {
        name: "Cmd".into(),
        seed: Some(2024),
        game_mode: GameMode::Survival,
        username: "Eve".into(),
        view_distance: 2,
        ..Default::default()
    };
    let (_srv, link) = start_integrated(&dir, settings).expect("solo");
    let mut c = Cli { link, chat: vec![], effects: vec![], tab: vec![], logged: false };
    assert!(c.pump(30.0, |c| c.logged));

    // /locate
    c.say("/locate stronghold");
    let l = c.chat.last().unwrap().clone();
    assert!(l.starts_with("La structure Stronghold la plus proche est en [") && l.contains(", ~, ") && l.contains(" blocs)"), "{l}");
    c.say("/locate village");
    assert_eq!(c.chat.last().unwrap(), "Structure village non générée dans cette version de Ferrocube");
    c.say("/locate fortress");
    assert!(c.chat.last().unwrap().contains("dimension"), "{}", c.chat.last().unwrap());

    // /effect give / clear
    c.say("/effect give @s minecraft:speed 10 1");
    assert!(c.chat.last().unwrap().contains("appliqué"), "{}", c.chat.last().unwrap());
    c.pump(5.0, |c| c.effects.iter().any(|e| e.0 == 1));
    assert!(c.effects.iter().any(|e| e.0 == 1 && e.1 == 1 && e.2 == 200 && !e.3), "{:?}", c.effects);
    c.say("/effect give @s regeneration");
    c.pump(5.0, |c| c.effects.iter().any(|e| e.0 == 10));
    assert!(c.effects.iter().any(|e| e.0 == 10 && e.2 == 600), "durée par défaut 30 s : {:?}", c.effects);
    c.say("/effect clear @s speed");
    c.pump(5.0, |c| c.effects.iter().any(|e| e.0 == 1 && e.3));
    assert!(c.effects.iter().any(|e| e.0 == 1 && e.3), "retrait envoyé");
    c.say("/effect clear @s");
    c.pump(5.0, |c| c.effects.iter().any(|e| e.0 == 10 && e.3));
    assert!(c.effects.iter().any(|e| e.0 == 10 && e.3));
    c.say("/effect clear @s");
    assert!(c.chat.last().unwrap().contains("Échec"));
    c.say("/effect give @s nimporte");
    assert!(c.chat.last().unwrap().contains("Effet inconnu"));

    // /tp avec des virgules collées aux coordonnées (écriture courante).
    c.say("/tp @p -1080, ~, -1512");
    assert!(c.chat.last().unwrap().contains("téléporté en -1080.0,"), "{}", c.chat.last().unwrap());

    c.say("/summon pig ~2 ~ ~2");
    assert_eq!(c.chat.last().unwrap(), "Nouvelle entité pig invoquée");
    c.say("/summon licorne");
    assert!(c.chat.last().unwrap().contains("Entité inconnue"));

    // Commande inconnue : message vanilla rouge.
    c.say("/bidule 1 2");
    let n = c.chat.len();
    c.pump(5.0, |c| c.chat.len() > n);
    assert!(c.chat[n - 1].starts_with("§cCommande inconnue ou incomplète") && c.chat[n].contains("<--[ICI]"), "{:?}", c.chat);

    // Complétion via le protocole.
    let mut id = 0;
    let mut ask = |c: &mut Cli, text: &str| -> (u16, Vec<String>) {
        id += 1;
        std::thread::sleep(Duration::from_millis(150));
        c.link.tx.send(C2S::TabComplete { id, text: text.into() }).unwrap();
        assert!(c.pump(10.0, |c| c.tab.iter().any(|t| t.0 == id)));
        let t = c.tab.iter().find(|t| t.0 == id).unwrap();
        (t.1, t.2.clone())
    };
    assert_eq!(ask(&mut c, "/gam").1, ["gamemode", "gamerule"]);
    assert_eq!(ask(&mut c, "/gamemode c"), (10, vec!["creative".to_string()]));
    assert_eq!(ask(&mut c, "/give @").1, ["@a", "@e", "@p", "@r", "@s"]);
    let (s, m) = ask(&mut c, "/setblock ~ ~ ~ minecraft:sto");
    assert_eq!(s, 16);
    assert!(m.contains(&"minecraft:stone".to_string()));
    assert!(ask(&mut c, "/give Ev").1.contains(&"Eve".to_string()));
}
