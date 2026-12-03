//! Complétion de commandes (`C2S::TabComplete`) : arbre de syntaxe par commande, filtrage par préfixe.
//!
//! Comme `CommandSuggestionHelper` / Brigadier : on découpe le texte en mots, on retient les syntaxes
//! compatibles avec les mots déjà saisis et on propose les valeurs du nœud suivant. `start` est l'index
//! (en caractères, '/' compris) du mot courant. Les noms d'identifiants (blocs, objets, effets, structures)
//! sont proposés avec leur espace de noms `minecraft:` comme en vanilla, et filtrés par `matchesSubStr`
//! (début du chemin, de l'espace de noms ou de n'importe quel mot après un `_`).
use voxel_core::registry;

/// Nombre maximal de suggestions renvoyées.
pub const MAX_MATCHES: usize = 100;
/// Longueur maximale (en caractères) du texte analysé.
pub const MAX_TEXT: usize = 256;

#[derive(Clone, Copy)]
enum Arg {
    Lit(&'static str),
    /// Sélecteur (`@a @e @p @r @s`) ou nom de joueur.
    Target,
    /// Nom de joueur seulement.
    Player,
    Block,
    Item,
    Effect,
    Structure,
    Rule,
    Coord,
    /// Valeur libre, sans suggestion.
    Free,
}
use Arg::*;

const GAMEMODES: [&str; 4] = ["survival", "creative", "adventure", "spectator"];
const DIFFICULTIES: [&str; 4] = ["peaceful", "easy", "normal", "hard"];
const DIMENSIONS: [&str; 3] = ["overworld", "the_nether", "the_end"];
const WEATHER: [&str; 3] = ["clear", "rain", "thunder"];
const TIMES: [&str; 4] = ["day", "noon", "night", "midnight"];
const SELECTORS: [&str; 5] = ["@a", "@e", "@p", "@r", "@s"];

/// Règles de jeu gérées par `/gamerule`.
pub const RULES: [&str; 9] = [
    "doDaylightCycle",
    "doFireTick",
    "doMobSpawning",
    "keepInventory",
    "naturalRegeneration",
    "mobGriefing",
    "doTileDrops",
    "doEntityDrops",
    "randomTickSpeed",
];

/// Commandes ouvertes à tous les joueurs (le reste exige d'être opérateur).
pub const PUBLIC: [&str; 3] = ["help", "list", "me"];

/// Syntaxes d'une commande : chacune est une suite de nœuds.
fn syntaxes(cmd: &str) -> Vec<Vec<Arg>> {
    let mut v: Vec<Vec<Arg>> = Vec::new();
    match cmd {
        "gamemode" => {
            for m in GAMEMODES {
                v.push(vec![Lit(m), Target]);
            }
        }
        "tp" | "teleport" => {
            v.push(vec![Target]);
            v.push(vec![Target, Target]);
            v.push(vec![Coord, Coord, Coord]);
            v.push(vec![Target, Coord, Coord, Coord]);
        }
        "time" => {
            for t in TIMES {
                v.push(vec![Lit("set"), Lit(t)]);
            }
            v.push(vec![Lit("set"), Free]);
            v.push(vec![Lit("add"), Free]);
            for q in ["daytime", "gametime", "day"] {
                v.push(vec![Lit("query"), Lit(q)]);
            }
        }
        "give" => v.push(vec![Target, Item, Free]),
        "weather" => {
            for w in WEATHER {
                v.push(vec![Lit(w), Free]);
            }
        }
        "kill" => v.push(vec![Target]),
        "difficulty" => {
            for d in DIFFICULTIES {
                v.push(vec![Lit(d)]);
            }
        }
        "spawnpoint" => {
            v.push(vec![Target]);
            v.push(vec![Target, Coord, Coord, Coord]);
        }
        "setworldspawn" => v.push(vec![Coord, Coord, Coord]),
        "setblock" => v.push(vec![Coord, Coord, Coord, Block]),
        "fill" => v.push(vec![Coord, Coord, Coord, Coord, Coord, Coord, Block]),
        "dimension" => {
            for d in DIMENSIONS {
                v.push(vec![Lit(d)]);
            }
        }
        "gamerule" => {
            v.push(vec![Rule]);
            v.push(vec![Rule, Lit("true")]);
            v.push(vec![Rule, Lit("false")]);
        }
        "op" | "deop" => v.push(vec![Player]),
        "locate" => v.push(vec![Structure]),
        "effect" => {
            v.push(vec![Lit("give"), Target, Effect, Free, Free, Lit("true")]);
            v.push(vec![Lit("give"), Target, Effect, Free, Free, Lit("false")]);
            v.push(vec![Lit("clear"), Target, Effect]);
        }
        "plugins" => {
            v.push(vec![Lit("list")]);
            v.push(vec![Lit("reload")]);
        }
        _ => {}
    }
    v
}

/// Noms de toutes les commandes intégrées (les commandes des plugins s'y ajoutent à la complétion).
pub const COMMAND_NAMES: [&str; 29] = [
    "help",
    "list",
    "me",
    "seed",
    "say",
    "gamemode",
    "dimension",
    "tp",
    "teleport",
    "time",
    "give",
    "weather",
    "kill",
    "difficulty",
    "setblock",
    "fill",
    "spawnpoint",
    "setworldspawn",
    "gamerule",
    "op",
    "deop",
    "save-all",
    "stop",
    "locate",
    "effect",
    "plugins",
    "account",
    "summon",
    "clear",
];

/// `SharedSuggestionProvider.matchesSubStr` : `input` préfixe `candidate` à une frontière de mot.
fn matches_substr(input: &str, candidate: &str) -> bool {
    let mut i = 0;
    loop {
        if candidate[i..].starts_with(input) {
            return true;
        }
        match candidate[i..].find('_') {
            Some(j) => i += j + 1,
            None => return false,
        }
    }
}

/// Identifiant avec espace de noms : `input` peut être `chemin`, `minecraft:che`...
fn id_matches(input: &str, path: &str) -> bool {
    let full = format!("minecraft:{path}");
    if input.contains(':') {
        matches_substr(input, &full)
    } else {
        matches_substr(input, path) || full.starts_with(input)
    }
}

fn starts(input: &str, cand: &str) -> bool {
    cand.to_ascii_lowercase().starts_with(&input.to_ascii_lowercase())
}

fn suggest_arg(a: Arg, word: &str, players: &[String], out: &mut Vec<String>) {
    // Un état de bloc `[...]` en cours de saisie n'est pas complété.
    if word.contains('[') || word.contains('{') {
        return;
    }
    let w = word.to_ascii_lowercase();
    match a {
        Lit(s) => {
            if starts(word, s) {
                out.push(s.to_string());
            }
        }
        Target | Player => {
            if matches!(a, Target) {
                out.extend(SELECTORS.iter().filter(|s| starts(word, s)).map(|s| s.to_string()));
            }
            out.extend(players.iter().filter(|p| starts(word, p)).cloned());
        }
        Block => out.extend(registry().blocks.iter().filter(|b| id_matches(&w, &b.name)).map(|b| format!("minecraft:{}", b.name))),
        Item => out.extend(registry().items.iter().flatten().filter(|i| id_matches(&w, &i.name)).map(|i| format!("minecraft:{}", i.name))),
        Effect => out.extend(
            registry()
                .effects
                .iter()
                .map(|e| voxel_game::potion::effect_name(e.id))
                .filter(|n| !n.is_empty() && id_matches(&w, n))
                .map(|n| format!("minecraft:{n}")),
        ),
        Structure => out.extend(
            crate::locate::GENERATED
                .iter()
                .chain(crate::locate::UNGENERATED.iter())
                .filter(|n| id_matches(&w, n))
                .map(|n| format!("minecraft:{n}")),
        ),
        Rule => out.extend(RULES.iter().filter(|r| starts(word, r)).map(|r| r.to_string())),
        Coord => {
            if word.is_empty() {
                out.push("~".into());
            }
        }
        Free => {}
    }
}

fn accepts(a: Arg, word: &str) -> bool {
    match a {
        Lit(s) => s.eq_ignore_ascii_case(word),
        _ => !word.is_empty(),
    }
}

/// Complète `text` (avec son '/'). Renvoie (`start`, suggestions triées, 100 max).
pub fn complete(text: &str, is_op: bool, players: &[String]) -> (u16, Vec<String>) {
    complete_ext(text, is_op, players, &[])
}

/// Comme `complete`, avec les commandes des plugins (`(nom, réservée aux opérateurs)`), dont seul
/// le nom est complété.
pub fn complete_ext(text: &str, is_op: bool, players: &[String], extra: &[(String, bool)]) -> (u16, Vec<String>) {
    let chars: Vec<char> = text.chars().take(MAX_TEXT + 1).collect();
    if chars.len() > MAX_TEXT || chars.first() != Some(&'/') {
        return (0, Vec::new());
    }
    let body: String = chars[1..].iter().collect();
    let mut words: Vec<&str> = body.split(' ').collect();
    let word = words.pop().unwrap_or("");
    let start = (chars.len() - word.chars().count()) as u16;
    let mut out: Vec<String> = Vec::new();
    if words.is_empty() {
        out.extend(COMMAND_NAMES.iter().filter(|c| (is_op || PUBLIC.contains(c)) && starts(word, c)).map(|c| c.to_string()));
        out.extend(extra.iter().filter(|(c, op)| (is_op || !op) && starts(word, c)).map(|(c, _)| c.clone()));
    } else {
        let cmd = words[0].to_ascii_lowercase();
        if is_op || PUBLIC.contains(&cmd.as_str()) {
            let args = &words[1..];
            for syn in syntaxes(&cmd) {
                if args.len() < syn.len() && args.iter().zip(&syn).all(|(w, a)| accepts(*a, w)) {
                    suggest_arg(syn[args.len()], word, players, &mut out);
                }
            }
        }
    }
    out.sort_by_key(|s| s.to_ascii_lowercase());
    out.dedup();
    out.truncate(MAX_MATCHES);
    (start, out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn c(t: &str) -> (u16, Vec<String>) {
        complete(t, true, &["Alex".to_string(), "Steve".to_string()])
    }

    #[test]
    fn command_names() {
        let (s, m) = c("/gam");
        assert_eq!((s, m), (1, vec!["gamemode".to_string(), "gamerule".to_string()]));
        let (_, m) = complete("/", false, &[]);
        assert_eq!(m, vec!["help", "list", "me"]);
        assert!(complete("/gam", false, &[]).1.is_empty(), "commande réservée aux opérateurs");
    }

    #[test]
    fn gamemode_literals_and_start() {
        assert_eq!(c("/gamemode c"), (10, vec!["creative".to_string()]));
        assert_eq!(c("/gamemode ").1, ["adventure", "creative", "spectator", "survival"]);
        assert_eq!(c("/gamemode creative S"), (19, vec!["Steve".to_string()]));
    }

    #[test]
    fn selectors_and_players() {
        let (s, m) = c("/give @");
        assert_eq!(s, 6);
        assert_eq!(m, ["@a", "@e", "@p", "@r", "@s"]);
        let (_, m) = c("/give ");
        assert!(m.contains(&"Alex".to_string()) && m.contains(&"@p".to_string()));
        assert_eq!(c("/kill a").1, ["Alex"]);
        assert_eq!(c("/kill @a").1, ["@a"]);
    }

    #[test]
    fn block_names_with_optional_prefix() {
        let (s, m) = c("/setblock ~ ~ ~ minecraft:sto");
        assert_eq!(s, 16);
        assert!(m.contains(&"minecraft:stone".to_string()) && m.contains(&"minecraft:stone_bricks".to_string()));
        assert!(m.iter().all(|x| x.starts_with("minecraft:") && x.contains("sto")));
        let (_, m2) = c("/setblock ~ ~ ~ brick");
        assert!(m2.contains(&"minecraft:stone_bricks".to_string()), "mot après _");
        assert!(m.len() <= MAX_MATCHES);
        assert_eq!(c("/setblock ").1, ["~"]);
        assert_eq!(c("/setblock ~ ").1, ["~"]);
        assert!(c("/setblock ~ ~ ~ minecraft:stone[").1.is_empty());
    }

    #[test]
    fn items_effects_structures_rules_dimensions() {
        assert!(c("/give @s diamond_sw").1.contains(&"minecraft:diamond_sword".to_string()));
        assert_eq!(c("/effect give @s minecraft:spe").1, ["minecraft:speed"]);
        assert_eq!(c("/effect give @s speed 30 1 ").1, ["false", "true"]);
        assert!(c("/effect clear @s ").1.contains(&"minecraft:regeneration".to_string()));
        assert_eq!(c("/effect ").1, ["clear", "give"]);
        assert_eq!(c("/locate for").1, ["minecraft:fortress"]);
        assert!(c("/locate ").1.contains(&"minecraft:village".to_string()));
        assert_eq!(c("/gamerule keep").1, ["keepInventory"]);
        assert_eq!(c("/gamerule keepInventory t").1, ["true"]);
        assert_eq!(c("/dimension the").1, ["the_end", "the_nether"]);
        assert_eq!(c("/time set n").1, ["night", "noon"]);
        assert_eq!(c("/weather ").1, ["clear", "rain", "thunder"]);
        assert_eq!(c("/tp ").1.first().map(|s| s.as_str()), Some("@a"));
        assert!(c("/tp ").1.contains(&"~".to_string()));
    }

    #[test]
    fn bounds_and_garbage() {
        assert!(complete("gam", true, &[]).1.is_empty(), "sans '/'");
        assert!(complete(&format!("/{}", "a".repeat(300)), true, &[]).1.is_empty(), "texte trop long");
        assert!(c("/inconnue x").1.is_empty());
        assert!(c("/gamemode creative Steve extra").1.is_empty());
        let (_, m) = c("/give @s ");
        assert_eq!(m.len(), MAX_MATCHES, "plafond de 100 suggestions");
        let (s, _) = c("/gamemode é");
        assert_eq!(s, 10, "index en caractères");
    }
}
