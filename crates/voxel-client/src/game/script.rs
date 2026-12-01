//! Script d'automatisation des tests (`--script fichier`) : une commande par ligne,
//! exécutée par tick client (20 Hz). Lignes vides et `#` ignorées.
//!
//! ```text
//! wait 40                  # attendre 40 ticks
//! waitfor ingame 600       # attendre l'entrée en jeu (ou un écran : waitfor screen pause)
//! key KeyW down|up|press   # touche physique (noms winit)
//! look 90 20 | turn 10 0   # orientation absolue / relative (degrés)
//! click left|right|middle [down|up]
//! mouse 120 80             # souris en pixels GUI
//! button Solo              # clique le bouton visible portant ce libellé
//! select 3                 # emplacement de barre (1..9)
//! chat /time set day       # envoie un message / une commande
//! type texte               # tape du texte dans le champ actif
//! open inventory|chat|pause|options|creative|title
//! screenshot run/ui/x.png
//! log message | quit
//! ```
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Cmd {
    Wait(u32),
    WaitFor { what: String, timeout: u32 },
    Key { name: String, state: KeyState },
    Look(f32, f32),
    Turn(f32, f32),
    Click { button: u8, state: KeyState },
    Mouse(i32, i32),
    Button(String),
    Select(u8),
    Chat(String),
    Type(String),
    Open(String),
    Screenshot(PathBuf),
    Log(String),
    Quit,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum KeyState {
    Down,
    Up,
    Press,
}

fn state(s: Option<&str>) -> Result<KeyState, String> {
    match s.unwrap_or("press") {
        "down" => Ok(KeyState::Down),
        "up" => Ok(KeyState::Up),
        "press" => Ok(KeyState::Press),
        o => Err(format!("état de touche inconnu : {o}")),
    }
}

pub fn parse_line(line: &str) -> Result<Option<Cmd>, String> {
    let line = line.trim();
    if line.is_empty() || line.starts_with('#') {
        return Ok(None);
    }
    let (cmd, rest) = line.split_once(char::is_whitespace).unwrap_or((line, ""));
    let rest = rest.trim();
    let args: Vec<&str> = rest.split_whitespace().collect();
    let num = |i: usize| -> Result<f32, String> {
        args.get(i).ok_or(format!("{cmd} : argument {} manquant", i + 1))?.parse::<f32>().map_err(|_| format!("{cmd} : nombre invalide"))
    };
    Ok(Some(match cmd {
        "wait" => Cmd::Wait(num(0)? as u32),
        "waitfor" => Cmd::WaitFor {
            what: match args.first() {
                Some(&"screen") => format!("screen {}", args.get(1).ok_or("waitfor screen : nom manquant")?),
                Some(w) => w.to_string(),
                None => return Err("waitfor : cible manquante".into()),
            },
            timeout: args.last().and_then(|t| t.parse().ok()).unwrap_or(1200),
        },
        "key" => Cmd::Key { name: args.first().ok_or("key : nom manquant")?.to_string(), state: state(args.get(1).copied())? },
        "look" => Cmd::Look(num(0)?, num(1)?),
        "turn" => Cmd::Turn(num(0)?, num(1)?),
        "click" => Cmd::Click {
            button: match args.first().copied().unwrap_or("left") {
                "left" => 0,
                "right" => 1,
                "middle" => 2,
                o => return Err(format!("bouton inconnu : {o}")),
            },
            state: state(args.get(1).copied())?,
        },
        "mouse" => Cmd::Mouse(num(0)? as i32, num(1)? as i32),
        "button" => Cmd::Button(rest.to_string()),
        "select" => {
            let n = num(0)? as i32;
            if !(1..=9).contains(&n) {
                return Err("select : 1..9".into());
            }
            Cmd::Select((n - 1) as u8)
        }
        "chat" => Cmd::Chat(rest.to_string()),
        "type" => Cmd::Type(rest.to_string()),
        "open" => Cmd::Open(args.first().ok_or("open : écran manquant")?.to_string()),
        "screenshot" => Cmd::Screenshot(PathBuf::from(args.first().ok_or("screenshot : chemin manquant")?)),
        "log" => Cmd::Log(rest.to_string()),
        "quit" => Cmd::Quit,
        o => return Err(format!("commande inconnue : {o}")),
    }))
}

pub fn parse(text: &str) -> Result<Vec<Cmd>, String> {
    let mut out = Vec::new();
    for (i, l) in text.lines().enumerate() {
        match parse_line(l) {
            Ok(Some(c)) => out.push(c),
            Ok(None) => {}
            Err(e) => return Err(format!("ligne {} : {e}", i + 1)),
        }
    }
    Ok(out)
}

/// Exécuteur : renvoie les commandes à appliquer à ce tick.
pub struct Script {
    cmds: Vec<Cmd>,
    pc: usize,
    wait: u32,
    waitfor_ticks: u32,
}

impl Script {
    pub fn load(path: &Path) -> Result<Script, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{} : {e}", path.display()))?;
        Ok(Script { cmds: parse(&text)?, pc: 0, wait: 0, waitfor_ticks: 0 })
    }
    pub fn from_cmds(cmds: Vec<Cmd>) -> Script {
        Script { cmds, pc: 0, wait: 0, waitfor_ticks: 0 }
    }
    pub fn done(&self) -> bool {
        self.pc >= self.cmds.len()
    }
    /// Avance d'un tick. `cond(what)` indique si une condition `waitfor` est remplie.
    pub fn step(&mut self, cond: &dyn Fn(&str) -> bool) -> Vec<Cmd> {
        let mut out = Vec::new();
        if self.wait > 0 {
            self.wait -= 1;
            return out;
        }
        while let Some(c) = self.cmds.get(self.pc).cloned() {
            match c {
                Cmd::Wait(n) => {
                    self.pc += 1;
                    if n > 0 {
                        self.wait = n - 1;
                        return out;
                    }
                }
                Cmd::WaitFor { ref what, timeout } => {
                    if cond(what) || self.wait_elapsed(timeout) {
                        self.pc += 1;
                        self.waitfor_ticks = 0;
                        continue;
                    }
                    return out;
                }
                other => {
                    self.pc += 1;
                    out.push(other.clone());
                    // Une capture ou un clic de bouton termine le tick (laisse l'écran se dessiner).
                    if matches!(other, Cmd::Screenshot(_) | Cmd::Button(_) | Cmd::Open(_)) {
                        return out;
                    }
                }
            }
        }
        out
    }
    fn wait_elapsed(&mut self, timeout: u32) -> bool {
        self.waitfor_ticks += 1;
        if self.waitfor_ticks >= timeout {
            log::warn!("script : délai d'attente dépassé ({timeout} ticks)");
            true
        } else {
            false
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_commands() {
        let s = "# test\nwait 20\nkey KeyW down\nlook 90 -10.5\nclick right\nselect 3\nchat /time set day\nbutton Options…\nopen inventory\nwaitfor screen pause 100\nscreenshot run/ui/a.png\nquit\n";
        let c = parse(s).unwrap();
        assert_eq!(c[0], Cmd::Wait(20));
        assert_eq!(c[1], Cmd::Key { name: "KeyW".into(), state: KeyState::Down });
        assert_eq!(c[2], Cmd::Look(90.0, -10.5));
        assert_eq!(c[3], Cmd::Click { button: 1, state: KeyState::Press });
        assert_eq!(c[4], Cmd::Select(2));
        assert_eq!(c[5], Cmd::Chat("/time set day".into()));
        assert_eq!(c[6], Cmd::Button("Options…".into()));
        assert_eq!(c[7], Cmd::Open("inventory".into()));
        assert_eq!(c[8], Cmd::WaitFor { what: "screen pause".into(), timeout: 100 });
        assert_eq!(c[9], Cmd::Screenshot("run/ui/a.png".into()));
        assert_eq!(c[10], Cmd::Quit);
        assert!(parse("select 12").is_err());
        assert!(parse("frobnicate").unwrap_err().contains("ligne 1"));
        assert!(parse("look 1").is_err());
    }

    #[test]
    fn runner_waits_and_batches() {
        let mut s = Script::from_cmds(parse("log a\nwait 2\nlog b\nwaitfor ingame 5\nlog c").unwrap());
        assert_eq!(s.step(&|_| false), vec![Cmd::Log("a".into())]);
        assert!(s.step(&|_| false).is_empty()); // 2e tick d'attente
        assert_eq!(s.step(&|_| false), vec![Cmd::Log("b".into())]);
        assert!(s.step(&|_| false).is_empty());
        assert_eq!(s.step(&|w| w == "ingame"), vec![Cmd::Log("c".into())]);
        assert!(s.done());
    }
}
