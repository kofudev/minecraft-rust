//! Plugins Rhai et mods de données sur un vrai serveur (ticks manuels, joueurs en mémoire) :
//! plugin d'exemple, tchat annulé, commande personnalisée, permissions, `loop {}` interrompu,
//! plugins invalides refusés, casse/pose annulées, mort et départ, recettes de mods.
use glam::Vec3;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use voxel_core::{registry, BlockGetter, BlockPos, Dimension, Direction, GameMode, Hand, ItemStack};
use voxel_net::{DigAction, LoginInfo, C2S, S2C};
use voxel_server::{ClientLink, Server, ServerOptions, WorldSettings};

const EXAMPLE_PLUGIN: &str = include_str!("../../../examples/server/plugins/exemple-bienvenue.rhai");
const EXAMPLE_PERMS: &str = include_str!("../../../examples/server/plugins/permissions.json");
const EXAMPLE_RECIPES: [(&str, &str); 3] = [
    ("selle.json", include_str!("../../../examples/server/mods/exemple-recettes/data/exemple/recipes/selle.json")),
    ("toile_araignee.json", include_str!("../../../examples/server/mods/exemple-recettes/data/exemple/recipes/toile_araignee.json")),
    ("cuir_fume.json", include_str!("../../../examples/server/mods/exemple-recettes/data/exemple/recipes/cuir_fume.json")),
];

fn tmp(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("fc-plugins-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// Serveur avec `plugins/` (fichiers donnés) ; « Op » est opérateur.
fn open(dir: &Path, files: &[(&str, &str)], mode: GameMode, mods: Option<PathBuf>) -> Server {
    let pdir = dir.join("plugins");
    std::fs::create_dir_all(&pdir).unwrap();
    for (name, src) in files {
        std::fs::write(pdir.join(name), src).unwrap();
    }
    let opts = ServerOptions {
        view_distance: 2,
        gen_threads: 1,
        ops: vec!["Op".into()],
        plugins_dir: Some(pdir),
        mods_dir: mods,
        ..Default::default()
    };
    let settings = WorldSettings { name: "Plugins".into(), seed: Some(4242), game_mode: mode, ..Default::default() };
    Server::open(&dir.join("world"), &settings, opts).expect("serveur")
}

struct Cli {
    link: ClientLink,
    chat: Vec<String>,
    tab: Vec<(u32, Vec<String>)>,
    login: Option<LoginInfo>,
}

impl Cli {
    fn new(srv: &Server, name: &str) -> Self {
        Self { link: srv.connect_local(name, 2).unwrap(), chat: Vec::new(), tab: Vec::new(), login: None }
    }
    fn pump(&mut self) {
        while let Ok(m) = self.link.rx.try_recv() {
            match m {
                S2C::Login(l) => self.login = Some(l),
                S2C::Chat { text, .. } => self.chat.push(text),
                S2C::TabCompleteResult { id, matches, .. } => self.tab.push((id, matches)),
                S2C::PlayerPosition { teleport_id, .. } => {
                    let _ = self.link.tx.send(C2S::TeleportAck { id: teleport_id });
                }
                _ => {}
            }
        }
    }
    fn has(&self, s: &str) -> bool {
        self.chat.iter().any(|l| l.contains(s))
    }
    fn send(&self, m: C2S) {
        self.link.tx.send(m).unwrap();
    }
    fn say(&self, t: &str) {
        self.send(C2S::Chat { text: t.into() });
    }
}

/// Fait tourner le serveur jusqu'à `pred` (ou `secs` secondes).
fn until(srv: &mut Server, c: &mut Cli, secs: u64, mut pred: impl FnMut(&Server, &Cli) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        srv.tick_once();
        c.pump();
        if pred(srv, c) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(2));
    }
    false
}

fn ticks(srv: &mut Server, c: &mut Cli, n: usize) {
    for _ in 0..n {
        srv.tick_once();
        c.pump();
    }
}

fn console(srv: &mut Server, line: &str) -> Vec<String> {
    let n = srv.console_out.len();
    srv.control().console.send(line.into()).unwrap();
    srv.tick_once();
    srv.console_out[n..].to_vec()
}

fn feet(c: &Cli) -> BlockPos {
    BlockPos::from_vec(c.login.as_ref().unwrap().pos)
}

#[test]
fn example_plugin_welcome_chat_filter_command_and_completion() {
    let dir = tmp("example");
    let mort =
        "fn on_death(p, msg) { broadcast(\"RIP \" + p.name); }\nfn on_quit(p, r) { send_message(\"Server\", \"départ de \" + p.name); }";
    let mut srv = open(
        &dir,
        &[("exemple-bienvenue.rhai", EXAMPLE_PLUGIN), ("permissions.json", EXAMPLE_PERMS), ("mort.rhai", mort)],
        GameMode::Survival,
        None,
    );
    let mut c = Cli::new(&srv, "Alice");
    assert!(until(&mut srv, &mut c, 30, |_, c| c.has("Bienvenue sur le serveur, Alice")), "bienvenue : {:?}", c.chat);

    // Tchat : mot interdit annulé, message normal diffusé.
    c.say("Tu es NUL");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("Message bloqué")), "{:?}", c.chat);
    ticks(&mut srv, &mut c, 3);
    assert!(!c.has("<Alice> Tu es NUL"), "message annulé : {:?}", c.chat);
    c.say("bonjour");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("<Alice> bonjour")), "{:?}", c.chat);

    // Commande personnalisée (world.read accordé : joueurs connectés).
    c.say("/spawninfo");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("Joueurs connectés : 1")), "{:?}", c.chat);
    assert!(c.has("Position : ") && c.has("Dimension : overworld"), "{:?}", c.chat);

    // Complétion : commande de plugin proposée à un non-opérateur, pas les commandes réservées.
    std::thread::sleep(Duration::from_millis(10));
    ticks(&mut srv, &mut c, 3);
    c.send(C2S::TabComplete { id: 7, text: "/spawn".into() });
    assert!(until(&mut srv, &mut c, 5, |_, c| c.tab.iter().any(|t| t.0 == 7)));
    assert_eq!(c.tab.iter().find(|t| t.0 == 7).unwrap().1, vec!["spawninfo".to_string()]);

    // Liste des plugins (console).
    let out = console(&mut srv, "plugins");
    assert!(out.iter().any(|l| l.contains("exemple-bienvenue : actif") && l.contains("world.read") && l.contains("/spawninfo")), "{out:?}");

    // Mort puis départ.
    console(&mut srv, "kill Alice");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("RIP Alice")), "{:?}", c.chat);
    c.send(C2S::Disconnect);
    assert!(until(&mut srv, &mut c, 5, |s, _| s.console_out.iter().any(|l| l == "départ de Alice")), "{:?}", srv.console_out);
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn write_actions_refused_without_permission_then_accepted_after_reload() {
    let dir = tmp("perms");
    let src = r#"
        fn init() { register_command("dore", "dore"); register_command("cadeau", "cadeau"); }
        fn dore(p, args) { set_block(p.dimension, p.x, 200, p.z, "minecraft:gold_block"); "posé" }
        fn cadeau(p, args) { give(p.name, "minecraft:diamond", 3); "donné" }
    "#;
    let mut srv = open(&dir, &[("outils.rhai", src)], GameMode::Survival, None);
    let mut c = Cli::new(&srv, "Alice");
    assert!(until(&mut srv, &mut c, 30, |s, c| c.login.is_some() && s.level(Dimension::Overworld).unwrap().is_loaded(feet(c))));
    let target = BlockPos::new(feet(&c).x, 200, feet(&c).z);
    let gold = registry().default_state("gold_block");

    c.say("/dore");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("permission refusée")), "{:?}", c.chat);
    assert!(c.has("world.write"));
    ticks(&mut srv, &mut c, 2);
    assert_ne!(srv.level(Dimension::Overworld).unwrap().get(target), gold, "aucune écriture sans permission");
    c.say("/cadeau");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("players.modify")), "{:?}", c.chat);

    // L'administrateur accorde les permissions puis recharge à chaud.
    std::fs::write(dir.join("plugins/permissions.json"), r#"{ "outils": ["world.write", "players.modify"] }"#).unwrap();
    let out = console(&mut srv, "plugins reload");
    assert!(out.iter().any(|l| l.contains("« outils » chargé") && l.contains("world.write")), "{out:?}");
    c.say("/dore");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("posé")), "{:?}", c.chat);
    assert!(until(&mut srv, &mut c, 2, |s, _| s.level(Dimension::Overworld).unwrap().get(target) == gold), "bloc posé par la file");
    c.say("/cadeau");
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has("donné")), "{:?}", c.chat);
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn infinite_loop_is_cut_without_freezing_and_other_plugins_still_run() {
    let dir = tmp("loop");
    let files = [("boucle.rhai", "fn on_chat(p, m) { loop { } }"), ("suite.rhai", "fn on_chat(p, m) { m + \" !\" }")];
    let mut srv = open(&dir, &files, GameMode::Survival, None);
    let mut c = Cli::new(&srv, "Alice");
    assert!(until(&mut srv, &mut c, 30, |_, c| c.login.is_some()));
    for i in 0..3 {
        c.say(&format!("salut{i}"));
        let t = Instant::now();
        srv.tick_once();
        c.pump();
        assert!(t.elapsed() < Duration::from_millis(1500), "tick figé : {:?}", t.elapsed());
        assert!(until(&mut srv, &mut c, 5, |_, c| c.has(&format!("<Alice> salut{i} !"))), "{:?}", c.chat);
    }
    let out = console(&mut srv, "plugins");
    assert!(out.iter().any(|l| l.contains("boucle : désactivé")), "{out:?}");
    assert!(out.iter().any(|l| l.contains("suite : actif")), "{out:?}");
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn invalid_plugins_are_refused_and_others_load() {
    let dir = tmp("invalid");
    let files = [
        ("a-syntaxe.rhai", "fn x( {"),
        ("b-init.rhai", "fn c(p, a) { \"b\" }\nfn init() { register_command(\"cmdb\", \"c\"); throw \"boum\"; }"),
        ("c-ok.rhai", "fn c(p, a) { \"ok \" + a.len() }\nfn init() { register_command(\"okcmd\", \"c\"); }"),
        ("d mauvais nom.rhai", "fn c(p, a) {}"),
        ("e-perms-inconnue.txt", "pas un script"),
    ];
    let mut srv = open(&dir, &files, GameMode::Survival, None);
    let out = console(&mut srv, "plugins");
    assert!(out.iter().any(|l| l.contains("a-syntaxe : refusé") && l.contains("compilation")), "{out:?}");
    assert!(out.iter().any(|l| l.contains("b-init : refusé") && l.contains("boum")), "{out:?}");
    assert!(out.iter().any(|l| l.contains("d mauvais nom : refusé")), "{out:?}");
    assert!(out.iter().any(|l| l.contains("c-ok : actif")), "{out:?}");
    assert_eq!(console(&mut srv, "okcmd x y"), vec!["ok 2".to_string()]);
    assert!(console(&mut srv, "cmdb")[0].contains("Commande inconnue"), "commande du plugin refusé retirée");
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn block_break_and_place_can_be_cancelled() {
    let dir = tmp("blocks");
    let src = r#"
        fn on_block_break(p, b, x, y, z) {
            if b.contains("gold_block") { send_message(p.name, `protégé ${x} ${y} ${z}`); return false; }
            true
        }
        fn on_block_place(p, b, x, y, z) { b != "minecraft:stone" }
    "#;
    let mut srv = open(&dir, &[("protection.rhai", src)], GameMode::Creative, None);
    let mut c = Cli::new(&srv, "Alice");
    assert!(
        until(&mut srv, &mut c, 30, |s, c| c.login.is_some() && s.level(Dimension::Overworld).unwrap().is_loaded(feet(c).offset(2, 0, 2)))
    );
    let f = feet(&c);
    let (gold, dirt, air) = (registry().default_state("gold_block"), registry().default_state("dirt"), registry().default_state("air"));
    let protected = f.offset(2, 0, 0);
    let free = f.offset(-2, 0, 0);
    {
        let l = srv.level_mut(Dimension::Overworld).unwrap();
        l.set_block(protected, gold, 0);
        l.set_block(protected.up(), air, 0);
        l.set_block(free, dirt, 0);
    }
    // Casse annulée (créatif : instantanée), casse permise.
    c.send(C2S::Dig { action: DigAction::Start, pos: protected, face: Direction::Up });
    let msg = format!("protégé {} {} {}", protected.x, protected.y, protected.z);
    assert!(until(&mut srv, &mut c, 5, |_, c| c.has(&msg)), "{:?}", c.chat);
    assert_eq!(srv.level(Dimension::Overworld).unwrap().get(protected), gold, "casse annulée");
    c.send(C2S::Dig { action: DigAction::Start, pos: free, face: Direction::Up });
    assert!(until(&mut srv, &mut c, 5, |s, _| s.level(Dimension::Overworld).unwrap().get(free) != dirt), "casse permise");

    // Pose de pierre annulée, pose de terre permise.
    let place = C2S::UseItemOn { pos: protected, face: Direction::Up, cursor: Vec3::new(0.5, 1.0, 0.5), hand: Hand::Main, inside: false };
    c.send(C2S::CreativeSetSlot { slot: 36, stack: ItemStack::of("stone", 1) });
    c.send(place.clone());
    ticks(&mut srv, &mut c, 5);
    assert_eq!(srv.level(Dimension::Overworld).unwrap().get(protected.up()), air, "pose annulée");
    c.send(C2S::CreativeSetSlot { slot: 36, stack: ItemStack::of("dirt", 1) });
    c.send(place);
    assert!(until(&mut srv, &mut c, 5, |s, _| s.level(Dimension::Overworld).unwrap().get(protected.up()) == dirt), "pose permise");
    drop(srv);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn mod_recipes_load_and_invalid_ones_are_refused() {
    let dir = tmp("mods");
    let mods = dir.join("mods");
    let rdir = mods.join("exemple-recettes/data/exemple/recipes");
    std::fs::create_dir_all(&rdir).unwrap();
    for (n, t) in EXAMPLE_RECIPES {
        std::fs::write(rdir.join(n), t).unwrap();
    }
    let bad = mods.join("casse/data/casse/recipes");
    std::fs::create_dir_all(&bad).unwrap();
    std::fs::write(
        bad.join("objet_inconnu.json"),
        r#"{"type":"minecraft:crafting_shapeless","ingredients":[{"item":"minecraft:dirt"}],"result":{"item":"monmod:rubis"}}"#,
    )
    .unwrap();
    std::fs::write(bad.join("json_casse.json"), "{ pas du json").unwrap();
    std::fs::write(
        bad.join("tag.json"),
        r#"{"type":"crafting_shapeless","ingredients":[{"tag":"minecraft:planks"}],"result":{"item":"stick"}}"#,
    )
    .unwrap();

    let r = voxel_server::mods::load(&mods);
    assert_eq!(r.mods, ["casse", "exemple-recettes"]);
    assert_eq!(r.ids, ["exemple:cuir_fume", "exemple:selle", "exemple:toile_araignee"], "{:?}", r.warnings);
    assert_eq!(r.warnings.len(), 3, "{:?}", r.warnings);
    assert!(r.warnings.iter().any(|w| w.contains("casse:objet_inconnu") && w.contains("monmod:rubis")));
    assert!(r.warnings.iter().any(|w| w.contains("casse:tag") && w.contains("tags")));

    // Installées à l'ouverture du serveur : fabrication et cuisson réelles.
    let srv = open(&dir, &[], GameMode::Survival, Some(mods));
    let g = |names: &[&str]| -> Vec<ItemStack> {
        names.iter().map(|n| if n.is_empty() { ItemStack::EMPTY } else { ItemStack::of(n, 1) }).collect()
    };
    let saddle = voxel_game::crafting::craft_result(
        &g(&["leather", "leather", "leather", "leather", "string", "leather", "iron_ingot", "", "iron_ingot"]),
        3,
        3,
    );
    assert_eq!(saddle.name(), "saddle");
    let web = voxel_game::crafting::craft_result(&g(&["string", "", "string", "", "string", "", "string", "", "string"]), 3, 3);
    assert_eq!(web.name(), "cobweb");
    // Les recettes vanilla restent prioritaires et intactes.
    assert_eq!(voxel_game::crafting::craft_result(&g(&["", "", "", "oak_log"]), 2, 2).name(), "oak_planks");
    use voxel_game::smelting::{smelt_result, FurnaceType};
    let flesh = registry().item_id("rotten_flesh");
    assert_eq!(smelt_result(FurnaceType::Smoker, flesh).map(|(s, _)| s.name().to_string()), Some("leather".into()));
    assert!(smelt_result(FurnaceType::Furnace, flesh).is_none(), "type « smoking » : fumoir seulement");
    drop(srv);
    voxel_server::mods::install(&Default::default());
    assert!(voxel_game::crafting::craft_result(&g(&["string", "", "string", "", "string", "", "string", "", "string"]), 3, 3).is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
