//! Commandes de chat / console (`/gamemode`, `/tp`, `/time`, `/give`...).
use crate::server::Server;
use glam::DVec3;
use voxel_core::{registry, BlockGetter, BlockPos, Difficulty, Dimension, GameMode, ItemStack};
use voxel_net::{ChatKind, S2C};

const HELP: &str = "Commandes : /help, /list, /seed, /gamemode <mode> [joueur], /tp <x y z | joueur> [cible], /time set|add|query, \
/give <joueur> <objet> [n], /weather clear|rain|thunder, /kill [joueur], /difficulty <niv>, /spawnpoint [joueur] [x y z], \
/setworldspawn [x y z], /locate <structure>, /effect give|clear, /setblock <x y z> <bloc>, /fill <x1 y1 z1> <x2 y2 z2> <bloc>, /dimension <overworld|the_nether|the_end> (test, non vanilla), /say <msg>, /gamerule <règle> [valeur], /op /deop <joueur>, /plugins [list|reload], /save-all, /stop";

/// Exécute une commande (sans le '/'). `sender` = index de session, `None` = console.
pub fn execute(server: &mut Server, sender: Option<usize>, line: &str) -> Vec<String> {
    let args: Vec<&str> = line.split_whitespace().collect();
    let Some(&cmd) = args.first() else { return vec![] };
    let cmd = cmd.to_ascii_lowercase();
    let is_op = sender.map(|i| server.sessions.get(i).map(|s| s.op).unwrap_or(false)).unwrap_or(true);
    let public = crate::completion::PUBLIC.contains(&cmd.as_str());
    // Commandes des plugins (les commandes intégrées gardent la priorité).
    if !crate::completion::COMMAND_NAMES.contains(&cmd.as_str()) {
        return crate::plugins::run_command(server, sender, &cmd, &args[1..], is_op).unwrap_or_else(|| unknown_command(line));
    }
    // Vanilla : une commande hors de portée des droits est « inconnue » pour le joueur.
    if !public && !is_op {
        return unknown_command(line);
    }
    let name_of =
        |s: &Server, i: Option<usize>| i.and_then(|i| s.sessions.get(i)).map(|s| s.p.name.clone()).unwrap_or_else(|| "Server".into());
    // Résolution des cibles (nom, @s, @p, @a).
    let targets = |s: &Server, arg: Option<&str>| -> Result<Vec<usize>, String> {
        match arg {
            None | Some("@s") | Some("@p") => sender.map(|i| vec![i]).ok_or_else(|| "Cible requise depuis la console".to_string()),
            // @e : seules les entités joueurs sont ciblables par ces commandes (documenté).
            Some("@a") | Some("@e") => Ok((0..s.sessions.len()).collect()),
            Some("@r") => {
                if s.sessions.is_empty() {
                    return Err("Aucun joueur trouvé".into());
                }
                let n = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.subsec_nanos()).unwrap_or(0) as usize;
                Ok(vec![(n ^ (s.tick as usize).wrapping_mul(2654435761)) % s.sessions.len()])
            }
            Some(n) => s
                .sessions
                .iter()
                .position(|x| x.p.name.eq_ignore_ascii_case(n))
                .map(|i| vec![i])
                .ok_or_else(|| format!("Joueur introuvable : {n}")),
        }
    };
    let coord = |base: f64, a: &str| -> Option<f64> {
        // Tolère une virgule collée (« /tp -1080, ~, -1512 », écriture courante des coordonnées).
        let a = a.trim_end_matches(',');
        if let Some(rest) = a.strip_prefix('~') {
            Some(base + if rest.is_empty() { 0.0 } else { rest.parse::<f64>().ok()? })
        } else {
            a.parse::<f64>().ok()
        }
    };
    match cmd.as_str() {
        "help" => {
            let mut out = vec![HELP.to_string()];
            let extra: Vec<String> =
                server.plugins.lock().command_names().into_iter().filter(|(_, op)| is_op || !op).map(|(n, _)| format!("/{n}")).collect();
            if !extra.is_empty() {
                out.push(format!("Commandes des plugins : {}", extra.join(", ")));
            }
            out
        }
        "plugins" => crate::plugins::admin_command(server, &args[1..]),
        "list" => {
            let names: Vec<String> = server.sessions.iter().map(|s| s.p.name.clone()).collect();
            vec![format!("Il y a {} joueur(s) sur {} : {}", names.len(), server.opts.max_players, names.join(", "))]
        }
        "seed" => vec![format!("Graine : [{}]", server.meta.seed)],
        "say" => {
            let msg = format!("[{}] {}", name_of(server, sender), args[1..].join(" "));
            server.broadcast_chat(&msg, ChatKind::Chat);
            vec![]
        }
        "me" => {
            let msg = format!("* {} {}", name_of(server, sender), args[1..].join(" "));
            server.broadcast_chat(&msg, ChatKind::Chat);
            vec![]
        }
        "gamemode" => {
            let Some(mode) = args.get(1).and_then(|m| GameMode::from_name(m)) else {
                return vec!["Usage : /gamemode <survival|creative|adventure|spectator> [joueur]".into()];
            };
            match targets(server, args.get(2).copied()) {
                Ok(t) => t
                    .into_iter()
                    .map(|i| {
                        let s = &mut server.sessions[i];
                        s.p.set_game_mode(mode);
                        format!("Mode de jeu de {} : {}", s.p.name, mode.name())
                    })
                    .collect(),
                Err(e) => vec![e],
            }
        }
        // Commande de test NON vanilla : voyage comme par un portail (échelle 8, portail trouvé/créé,
        // plateforme de l'End) sans en exiger un.
        "dimension" => {
            let dest = match args.get(1).copied() {
                Some("overworld") => Dimension::Overworld,
                Some("the_nether") | Some("nether") => Dimension::Nether,
                Some("the_end") | Some("end") => Dimension::End,
                _ => return vec!["Usage : /dimension <overworld|the_nether|the_end>".into()],
            };
            let Some(i) = sender else { return vec!["/dimension : commande de joueur".into()] };
            let p = &mut server.sessions[i].p;
            if p.dead {
                return vec!["Vous êtes mort".into()];
            }
            p.portal.request =
                Some(voxel_game::portal::PortalRequest { dest, kind: voxel_game::portal::PortalKind::Command, axis: voxel_core::Axis::X });
            vec![format!("Transfert vers {}...", dest.name())]
        }
        "tp" | "teleport" => {
            let (who, dest): (Vec<usize>, Option<DVec3>) = match args.len() {
                2 => match targets(server, Some(args[1])) {
                    Ok(t) => {
                        let p = server.sessions[t[0]].p.body.pos;
                        (sender.map(|i| vec![i]).unwrap_or_default(), Some(p))
                    }
                    Err(e) => return vec![e],
                },
                3 => match (targets(server, Some(args[1])), targets(server, Some(args[2]))) {
                    (Ok(a), Ok(b)) => (a, Some(server.sessions[b[0]].p.body.pos)),
                    (Err(e), _) | (_, Err(e)) => return vec![e],
                },
                4 | 5 => {
                    let (who, off) = if args.len() == 5 {
                        match targets(server, Some(args[1])) {
                            Ok(t) => (t, 2),
                            Err(e) => return vec![e],
                        }
                    } else {
                        (sender.map(|i| vec![i]).unwrap_or_default(), 1)
                    };
                    let Some(&first) = who.first() else { return vec!["Cible requise".into()] };
                    let base = server.sessions[first].p.body.pos;
                    match (coord(base.x, args[off]), coord(base.y, args[off + 1]), coord(base.z, args[off + 2])) {
                        (Some(x), Some(y), Some(z)) if x.abs() < 3.0e7 && z.abs() < 3.0e7 && (-64.0..1024.0).contains(&y) => {
                            (who, Some(DVec3::new(x, y, z)))
                        }
                        _ => return vec!["Coordonnées invalides".into()],
                    }
                }
                _ => return vec!["Usage : /tp <x y z> | /tp <joueur> | /tp <joueur> <cible>".into()],
            };
            let Some(d) = dest else { return vec![] };
            who.into_iter()
                .map(|i| {
                    let s = &mut server.sessions[i];
                    s.p.teleport(d);
                    format!("{} téléporté en {:.1}, {:.1}, {:.1}", s.p.name, d.x, d.y, d.z)
                })
                .collect()
        }
        "time" => {
            let Some(level) = server.level_mut(voxel_core::Dimension::Overworld) else { return vec![] };
            match (args.get(1).copied(), args.get(2).copied()) {
                (Some("set"), Some(v)) => {
                    let t = match v {
                        "day" => 1000,
                        "noon" => 6000,
                        "night" => 13000,
                        "midnight" => 18000,
                        n => match n.parse::<u64>() {
                            Ok(x) => x,
                            Err(_) => return vec!["Heure invalide".into()],
                        },
                    };
                    // Vanilla : l'heure absolue remplace le jour courant.
                    for d in [voxel_core::Dimension::Overworld, voxel_core::Dimension::Nether, voxel_core::Dimension::End] {
                        if let Some(l) = server.level_mut(d) {
                            l.day_time = t;
                        }
                    }
                    vec![format!("Heure réglée sur {t}")]
                }
                (Some("add"), Some(v)) => match v.parse::<u64>() {
                    Ok(x) => {
                        level.day_time += x;
                        vec![format!("Heure avancée de {x}")]
                    }
                    Err(_) => vec!["Valeur invalide".into()],
                },
                (Some("query"), Some("daytime")) | (Some("query"), None) => vec![format!("Heure : {}", level.day_time % 24000)],
                (Some("query"), Some("gametime")) => vec![format!("Temps de jeu : {}", level.time)],
                _ => vec!["Usage : /time set <day|night|noon|midnight|n> | add <n> | query daytime".into()],
            }
        }
        "give" => {
            let (Some(who), Some(item)) = (args.get(1), args.get(2)) else {
                return vec!["Usage : /give <joueur> <objet> [quantité]".into()];
            };
            let Some(def) = registry().item_by_name(item) else { return vec![format!("Objet inconnu : {item}")] };
            let count = args.get(3).and_then(|c| c.parse::<u32>().ok()).unwrap_or(1).clamp(1, 6400);
            let id = def.id;
            let max = def.stack_size.max(1) as u32;
            match targets(server, Some(who)) {
                Ok(t) => t
                    .into_iter()
                    .map(|i| {
                        let dim = server.sessions[i].p.dimension;
                        let mut left = count;
                        while left > 0 {
                            let n = left.min(max);
                            left -= n;
                            let rest = server.sessions[i].p.inv.add(ItemStack::new(id, n as u8));
                            if !rest.is_empty() {
                                let pos = server.sessions[i].p.body.pos;
                                if let Some(l) = server.level_mut(dim) {
                                    l.entities.spawn_item(pos, DVec3::ZERO, rest, 0);
                                }
                            }
                        }
                        let s = &mut server.sessions[i];
                        s.p.send_inventory();
                        format!("Donné {count} [{}] à {}", def.display_name, s.p.name)
                    })
                    .collect(),
                Err(e) => vec![e],
            }
        }
        "weather" => {
            match args.get(1).copied() {
                Some("clear") => {
                    server.meta.raining = false;
                    server.meta.thundering = false;
                }
                Some("rain") => {
                    server.meta.raining = true;
                    server.meta.thundering = false;
                }
                Some("thunder") => {
                    server.meta.raining = true;
                    server.meta.thundering = true;
                }
                _ => return vec!["Usage : /weather clear|rain|thunder [durée]".into()],
            }
            let dur = args.get(2).and_then(|d| d.parse::<i32>().ok()).map(|s| s * 20).unwrap_or(6000);
            server.meta.rain_time = dur;
            server.send_weather();
            vec![format!("Météo : {}", args[1])]
        }
        "clear" => {
            // `/clear [cibles] [objet]` : vide l'inventaire (ou retire un objet) ; compte les objets retirés.
            let who = match targets(server, args.get(1).copied()) {
                Ok(t) => t,
                Err(e) => return vec![e],
            };
            let filter = args.get(2).map(|n| n.strip_prefix("minecraft:").unwrap_or(n).to_string());
            who.into_iter()
                .map(|i| {
                    let s = &mut server.sessions[i];
                    let inv = &mut s.p.inv;
                    let mut removed = 0u32;
                    for st in inv.main.iter_mut().chain(inv.armor.iter_mut()).chain(std::iter::once(&mut inv.offhand)) {
                        if !st.is_empty() && filter.as_deref().map(|f| st.name() == f).unwrap_or(true) {
                            removed += st.count as u32;
                            *st = ItemStack::EMPTY;
                        }
                    }
                    s.p.send_inventory();
                    if removed == 0 {
                        format!("Aucun objet trouvé chez {}", s.p.name)
                    } else {
                        format!("{removed} objet(s) retiré(s) de l'inventaire de {}", s.p.name)
                    }
                })
                .collect()
        }
        "summon" => {
            // `/summon <entité> [x y z]` (créatures de ce jeu ; pas de NBT).
            let Some(kind_name) = args.get(1) else { return vec!["Usage : /summon <entité> [x y z]".into()] };
            let kind_name = kind_name.strip_prefix("minecraft:").unwrap_or(kind_name);
            let kind = voxel_game::mob::MobKind::from_name(kind_name);
            if kind.is_none() && !matches!(kind_name, "end_crystal" | "ender_dragon") {
                return vec![format!("Entité inconnue : {kind_name}")];
            }
            let Some(i) = sender.filter(|&i| i < server.sessions.len()) else { return vec!["Commande réservée aux joueurs".into()] };
            let base = server.sessions[i].p.body.pos;
            let dim = server.sessions[i].p.dimension;
            let pos = if args.len() >= 5 {
                match (coord(base.x, args[2]), coord(base.y, args[3]), coord(base.z, args[4])) {
                    (Some(x), Some(y), Some(z)) if x.abs() < 3.0e7 && z.abs() < 3.0e7 && (-64.0..1024.0).contains(&y) => {
                        DVec3::new(x, y, z)
                    }
                    _ => return vec!["Coordonnées invalides".into()],
                }
            } else {
                base
            };
            let Some(w) = server.worlds.get_mut(&dim) else { return vec!["Dimension non chargée".into()] };
            match kind {
                Some(kind) => {
                    voxel_game::mob::spawn_mob(&mut w.level, kind, pos, 0.0);
                }
                // Cristal de l'End, dragon (hors combat de l'End : non géré par le gestionnaire).
                None => {
                    voxel_game::end::summon(&mut w.level, kind_name, pos);
                }
            }
            vec![format!("Nouvelle entité {kind_name} invoquée")]
        }
        "kill" if args.get(1).is_some_and(|a| a.starts_with("@e[type=") && a.contains("ender_dragon")) => {
            let dim = sender.filter(|&i| i < server.sessions.len()).map(|i| server.sessions[i].p.dimension).unwrap_or(Dimension::End);
            let n = server.worlds.get_mut(&dim).map(|w| voxel_game::end::kill_dragons(&mut w.level)).unwrap_or(0);
            vec![format!("{n} entité(s) tuée(s)")]
        }
        "kill" => match targets(server, args.get(1).copied()) {
            Ok(t) => t
                .into_iter()
                .map(|i| {
                    let dim = server.sessions[i].p.dimension;
                    let name = server.sessions[i].p.name.clone();
                    if let Some(w) = server.worlds.get_mut(&dim) {
                        server.sessions[i].p.die(&mut w.level, voxel_game::player::DamageCause::Kill);
                    }
                    format!("{name} a été tué")
                })
                .collect(),
            Err(e) => vec![e],
        },
        "difficulty" => match args.get(1).and_then(|d| Difficulty::from_name(d)) {
            Some(d) => {
                server.meta.difficulty = d;
                for w in server.worlds.values_mut() {
                    w.level.difficulty = d;
                }
                for s in &server.sessions {
                    let _ = s.conn.send(S2C::Difficulty { difficulty: d });
                }
                vec![format!("Difficulté : {}", d.name())]
            }
            None => vec![format!("Difficulté actuelle : {}", server.meta.difficulty.name())],
        },
        // /setblock x y z bloc[props] et /fill x1 y1 z1 x2 y2 z2 bloc[props] (vanilla 1.16.5, mode « replace »,
        // limite vanilla de 32768 blocs pour /fill).
        "setblock" | "fill" => {
            let need = if cmd == "setblock" { 5 } else { 8 };
            if args.len() < need {
                return vec![format!(
                    "Usage : /{cmd} {}",
                    if cmd == "setblock" { "<x y z> <bloc>" } else { "<x1 y1 z1> <x2 y2 z2> <bloc>" }
                )];
            }
            let Some(i) = sender.filter(|&i| i < server.sessions.len()) else { return vec!["Commande réservée aux joueurs".into()] };
            let base = server.sessions[i].p.body.pos;
            let dim = server.sessions[i].p.dimension;
            let parse = |a: &[&str]| -> Option<BlockPos> {
                Some(BlockPos::from_vec(DVec3::new(coord(base.x, a[0])?, coord(base.y, a[1])?, coord(base.z, a[2])?)))
            };
            let (Some(p1), p2) = (parse(&args[1..4]), if cmd == "fill" { parse(&args[4..7]) } else { parse(&args[1..4]) }) else {
                return vec!["Coordonnées invalides".into()];
            };
            let Some(p2) = p2 else { return vec!["Coordonnées invalides".into()] };
            let Some(state) = registry().parse_state(args[need - 1]) else { return vec![format!("Bloc inconnu : {}", args[need - 1])] };
            let (min, max) = (
                BlockPos::new(p1.x.min(p2.x), p1.y.min(p2.y), p1.z.min(p2.z)),
                BlockPos::new(p1.x.max(p2.x), p1.y.max(p2.y), p1.z.max(p2.z)),
            );
            let volume = (max.x - min.x + 1) as i64 * (max.y - min.y + 1) as i64 * (max.z - min.z + 1) as i64;
            if volume > 32768 {
                return vec![format!("Trop de blocs dans la zone (maximum 32768, demandé {volume})")];
            }
            let Some(w) = server.worlds.get_mut(&dim) else { return vec!["Dimension non chargée".into()] };
            let mut n = 0;
            for x in min.x..=max.x {
                for y in min.y.max(0)..=max.y.min(255) {
                    for z in min.z..=max.z {
                        let p = BlockPos::new(x, y, z);
                        if w.level.is_loaded(p)
                            && w.level.get(p) != state
                            && w.level.set_block(p, state, voxel_game::level::UPDATE_NEIGHBORS)
                        {
                            n += 1;
                        }
                    }
                }
            }
            if n == 0 {
                vec!["Aucun bloc modifié".into()]
            } else if cmd == "setblock" {
                vec![format!("Bloc modifié en {}, {}, {}", min.x, min.y, min.z)]
            } else {
                vec![format!("{n} bloc(s) remplacé(s)")]
            }
        }
        "spawnpoint" => {
            let t = match targets(server, args.get(1).copied()) {
                Ok(t) => t,
                Err(e) => return vec![e],
            };
            t.into_iter()
                .map(|i| {
                    let base = server.sessions[i].p.body.pos;
                    let pos = if args.len() >= 5 {
                        match (coord(base.x, args[2]), coord(base.y, args[3]), coord(base.z, args[4])) {
                            (Some(x), Some(y), Some(z)) => BlockPos::from_vec(DVec3::new(x, y, z)),
                            _ => return "Coordonnées invalides".to_string(),
                        }
                    } else {
                        BlockPos::from_vec(base)
                    };
                    let s = &mut server.sessions[i];
                    s.p.spawn = Some(pos);
                    format!("Point de réapparition de {} : {pos}", s.p.name)
                })
                .collect()
        }
        "setworldspawn" => {
            let base = sender.map(|i| server.sessions[i].p.body.pos).unwrap_or(DVec3::from_array(server.meta.spawn.map(|v| v as f64)));
            let pos = if args.len() >= 4 {
                match (coord(base.x, args[1]), coord(base.y, args[2]), coord(base.z, args[3])) {
                    (Some(x), Some(y), Some(z)) => BlockPos::from_vec(DVec3::new(x, y, z)),
                    _ => return vec!["Coordonnées invalides".into()],
                }
            } else {
                BlockPos::from_vec(base)
            };
            server.meta.spawn = [pos.x, pos.y, pos.z];
            vec![format!("Point d'apparition du monde : {pos}")]
        }
        "gamerule" => {
            let Some(rule) = args.get(1) else { return vec!["Usage : /gamerule <règle> [valeur]".into()] };
            let value = args.get(2).copied();
            let mut msgs = Vec::new();
            for w in server.worlds.values_mut() {
                let r = &mut w.level.rules;
                let b = |v: Option<&str>| v.and_then(|x| x.parse::<bool>().ok());
                let res: Result<String, String> = match *rule {
                    "doDaylightCycle" => set_bool(&mut r.do_daylight_cycle, b(value), value),
                    "doFireTick" => set_bool(&mut r.do_fire_tick, b(value), value),
                    "doMobSpawning" => set_bool(&mut r.do_mob_spawning, b(value), value),
                    "keepInventory" => set_bool(&mut r.keep_inventory, b(value), value),
                    "naturalRegeneration" => set_bool(&mut r.natural_regeneration, b(value), value),
                    "mobGriefing" => set_bool(&mut r.mob_griefing, b(value), value),
                    "doTileDrops" => set_bool(&mut r.do_tile_drops, b(value), value),
                    "doEntityDrops" => set_bool(&mut r.do_entity_drops, b(value), value),
                    "randomTickSpeed" => match value.map(|v| v.parse::<u32>()) {
                        None => Ok(r.random_tick_speed.to_string()),
                        Some(Ok(v)) if v <= 4096 => {
                            r.random_tick_speed = v;
                            Ok(v.to_string())
                        }
                        _ => Err("Valeur invalide".into()),
                    },
                    _ => Err(format!("Règle inconnue : {rule}")),
                };
                msgs = vec![match res {
                    Ok(v) => format!("{rule} = {v}"),
                    Err(e) => e,
                }];
            }
            server.meta.rules = server.worlds[&voxel_core::Dimension::Overworld].level.rules.clone();
            msgs
        }
        "locate" => {
            let Some(name) = args.get(1) else { return vec!["Usage : /locate <structure>".into()] };
            let (dim, pos) = match sender.and_then(|i| server.sessions.get(i)) {
                Some(s) => (s.p.dimension, s.p.body.pos),
                None => (Dimension::Overworld, DVec3::ZERO),
            };
            use crate::locate::Outcome;
            let shown = crate::locate::display_name(name);
            vec![match crate::locate::locate(name, dim, server.meta.seed, pos.x.floor() as i32, pos.z.floor() as i32) {
                Outcome::Found { x, z, dist } => format!("La structure {shown} la plus proche est en [{x}, ~, {z}] (à {dist} blocs)"),
                Outcome::NotFound => format!("Impossible de trouver la structure {shown} à une distance raisonnable"),
                Outcome::WrongDimension => {
                    format!("Impossible de trouver la structure {shown} : elle ne se génère pas dans cette dimension")
                }
                Outcome::NotGenerated => format!("Structure {shown} non générée dans cette version de Ferrocube"),
                Outcome::Unknown => format!("§cStructure inconnue : {name}"),
            }]
        }
        "effect" => {
            let usage = || {
                vec!["Usage : /effect give <cible> <effet> [secondes] [amplificateur] [masquerParticules] | /effect clear <cible> [effet]"
                    .to_string()]
            };
            let effect_of = |a: &str| {
                let n = a.strip_prefix("minecraft:").unwrap_or(a);
                voxel_game::potion::effect_id(n).filter(|_| !n.is_empty()).map(|id| voxel_game::potion::effect_name(id))
            };
            match args.get(1).copied() {
                Some("give") => {
                    let (Some(who), Some(en)) = (args.get(2), args.get(3)) else { return usage() };
                    let Some(name) = effect_of(en) else { return vec![format!("§cEffet inconnu : {en}")] };
                    let instant = matches!(name, "instant_health" | "instant_damage");
                    let secs = match args.get(4) {
                        None => None,
                        Some(v) => match v.parse::<i32>() {
                            Ok(n) if (1..=1_000_000).contains(&n) => Some(n),
                            _ => return vec!["§cLa durée doit être comprise entre 1 et 1000000 secondes".into()],
                        },
                    };
                    let amp = match args.get(5) {
                        None => 0u8,
                        Some(v) => match v.parse::<u8>() {
                            Ok(n) => n,
                            Err(_) => return vec!["§cL'amplificateur doit être compris entre 0 et 255".into()],
                        },
                    };
                    // Le dernier argument (masquer les particules) n'a pas de support protocolaire : validé puis ignoré.
                    if args.get(6).is_some_and(|h| h.parse::<bool>().is_err()) || args.len() > 7 {
                        return usage();
                    }
                    // Vanilla : instantané = 1 tick ; sinon secondes * 20 (30 s par défaut).
                    let ticks = if instant { 1 } else { secs.unwrap_or(30).saturating_mul(20) };
                    let t = match targets(server, Some(who)) {
                        Ok(t) => t,
                        Err(e) => return vec![e],
                    };
                    let label = voxel_game::potion::effect_name(voxel_game::potion::effect_id(name).unwrap_or(0));
                    let nice = registry()
                        .effects
                        .iter()
                        .find(|e| voxel_game::potion::effect_name(e.id) == label)
                        .map(|e| e.display_name.clone())
                        .unwrap_or_else(|| label.to_string());
                    let mut out = Vec::new();
                    for i in t {
                        let dim = server.sessions[i].p.dimension;
                        let Some(w) = server.worlds.get_mut(&dim) else { continue };
                        let p = &mut server.sessions[i].p;
                        if p.give_effect(&mut w.level, name, ticks, amp) {
                            out.push(format!("Effet {nice} appliqué à {}", p.name));
                        }
                    }
                    out
                }
                Some("clear") => {
                    let t = match targets(server, args.get(2).copied()) {
                        Ok(t) => t,
                        Err(e) => return vec![e],
                    };
                    match args.get(3).copied() {
                        None => t
                            .into_iter()
                            .map(|i| {
                                let p = &mut server.sessions[i].p;
                                if p.effects.is_empty() {
                                    format!("§cÉchec : {} n'a aucun effet à retirer", p.name)
                                } else {
                                    p.clear_effects();
                                    format!("Tous les effets de {} ont été retirés", p.name)
                                }
                            })
                            .collect(),
                        Some(en) => {
                            let Some(name) = effect_of(en) else { return vec![format!("§cEffet inconnu : {en}")] };
                            t.into_iter()
                                .map(|i| {
                                    let p = &mut server.sessions[i].p;
                                    if p.remove_effect(name) {
                                        format!("Effet {name} retiré de {}", p.name)
                                    } else {
                                        format!("§cÉchec : {} n'a pas l'effet {name}", p.name)
                                    }
                                })
                                .collect()
                        }
                    }
                }
                _ => usage(),
            }
        }
        "account" => {
            // Comptes du serveur dédié : `account reset <joueur>` efface le mot de passe (oublié) ;
            // le joueur en choisira un nouveau à sa prochaine connexion.
            match (args.get(1).copied(), args.get(2)) {
                (Some("reset"), Some(name)) if crate::storage::valid_username(name) => {
                    if server.accounts.reset(name) {
                        vec![format!("Compte de {name} réinitialisé : nouveau mot de passe à la prochaine connexion")]
                    } else {
                        vec![format!("Aucun compte pour {name}")]
                    }
                }
                (Some("count"), _) => vec![format!("{} compte(s) enregistré(s)", server.accounts.count())],
                _ => vec!["Usage : /account reset <joueur> | /account count".into()],
            }
        }
        "op" | "deop" => {
            let Some(name) = args.get(1) else { return vec![format!("Usage : /{cmd} <joueur>")] };
            if !crate::storage::valid_username(name) {
                return vec!["Nom invalide".into()];
            }
            let op = cmd == "op";
            server.opts.ops.retain(|o| !o.eq_ignore_ascii_case(name));
            if op {
                server.opts.ops.push(name.to_string());
            }
            for s in &mut server.sessions {
                if s.p.name.eq_ignore_ascii_case(name) {
                    s.op = op || server.opts.cheats_for_all;
                }
            }
            if let Some(path) = server.opts.ops_file.clone() {
                crate::config::write_ops(&path, &server.opts.ops);
            }
            vec![format!("{name} {}", if op { "est maintenant opérateur" } else { "n'est plus opérateur" })]
        }
        "save-all" => {
            server.save_all(true);
            vec!["Monde sauvegardé".into()]
        }
        "stop" => {
            if server.opts.integrated && sender.is_some() {
                return vec!["Utilisez « Sauvegarder et quitter » en solo".into()];
            }
            server.stop_requested = true;
            vec!["Arrêt du serveur...".into()]
        }
        _ => unknown_command(line),
    }
}

/// Message vanilla `command.unknown.command` + marque `command.context.here`.
fn unknown_command(line: &str) -> Vec<String> {
    vec!["§cCommande inconnue ou incomplète, voir les suggestions ci-dessous".into(), format!("§7/{}§c§o<--[ICI]", line.trim())]
}

fn set_bool(field: &mut bool, v: Option<bool>, raw: Option<&str>) -> Result<String, String> {
    match (v, raw) {
        (Some(b), _) => {
            *field = b;
            Ok(b.to_string())
        }
        (None, None) => Ok(field.to_string()),
        (None, Some(_)) => Err("Valeur booléenne attendue (true/false)".into()),
    }
}
