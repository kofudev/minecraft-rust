# Ferrocube — jeu voxel natif en Rust, fidèle à Minecraft Java Edition 1.16.5

Ferrocube est un jeu de bac à sable voxel **entièrement écrit en Rust** (client, serveur, outils), qui reproduit
le plus fidèlement possible le comportement, la génération et l'interface de **Minecraft Java Edition 1.16.5**
(et rien d'ultérieur). Projet de stage, identité indépendante : aucun logo, nom ni fichier Mojang n'est inclus.

- Monde procédural 1.16.5 (algorithmes `NoiseChunkGenerator`, pile de *layers* de biomes, grottes, ravins,
  minerais, arbres, structures par code), Overworld, Nether et End.
- Rendu 3D voxel natif (wgpu) : lumière lisse et AO vanilla, lightmap jour/nuit, eau/lave, ciel, nuages,
  entités, particules, météo.
- Survie et créatif, inventaires vanilla (clics, craft 2x2/3x3, four, coffres, créatif), santé/faim.
- Serveur **autoritaire** : solo via serveur intégré, multijoueur via serveur dédié `ferrocube-server`
  (comptes avec mot de passe, skins, tchat, liste Tab avec ping, plugins Rhai, egg Pterodactyl).
- **Launcher** natif : pseudo, skin, serveurs, création de compte, journal du jeu.
- Packs de **shaders** (post-traitement WGSL), l'End avec son dragon, enchantements, potions, alambic.
- Sauvegardes persistantes, options persistées, interface fidèle (écrans, HUD, F3, chat).

## Télécharger et jouer

- **Windows** : installateur [Ferrocube-Setup.exe](https://github.com/kofudev/minecraft-rust/releases/latest/download/Ferrocube-Setup.exe),
  puis **Ferrocube** dans le menu Démarrer (le launcher). Sans installation :
  [Ferrocube-windows-x64.zip](https://github.com/kofudev/minecraft-rust/releases/latest/download/Ferrocube-windows-x64.zip)
  (jeu, launcher et serveur), lancez `ferrocube-launcher.exe`. Les programmes ne sont pas signés :
  si Windows les bloque, « Informations complémentaires » puis « Exécuter quand même ».
- **Serveur Linux** : [ferrocube-server-linux-x64.tar.gz](https://github.com/kofudev/minecraft-rust/releases/latest/download/ferrocube-server-linux-x64.tar.gz)
  (Debian 12 ou plus récent), guide : [`docs/HOSTING.md`](docs/HOSTING.md).
- Toutes les versions : [Releases](https://github.com/kofudev/minecraft-rust/releases) · site : <https://ferrocube.varelia.fr>.
- **Serveur public** : `play.ferrocube.varelia.fr:57014`. Dans le launcher : page *Serveurs* pour l'ajouter,
  page *Compte* pour créer son compte, puis *Rejoindre* (ou *Jouer* puis *Multijoueur* dans le jeu).

> État réel, preuves et écarts : voir [`docs/PARITY.md`](docs/PARITY.md) (matrice de parité),
> [`.project/EVIDENCE.md`](.project/EVIDENCE.md) (tests et captures exécutés) et la section *Limites* ci-dessous.
> Guide de démonstration en 5 minutes : [`docs/DEMO.md`](docs/DEMO.md).

## Captures (jeu réellement lancé, ressources originales)

| | |
|---|---|
| ![Survie, animaux et monstres](docs/visuel/mobs-couleurs-riches.jpg) | ![L'End et ses piliers](docs/visuel/end-ile-piliers-cristaux.png) |
| ![Coucher de soleil en forêt, pack Brume et rayons](docs/visuel/foret-coucher-brume.jpg) | ![Forêt en plein jour, pack Couleurs riches](docs/visuel/foret-couleurs-riches.jpg) |
| ![Launcher : accueil](docs/visuel/launcher.png) | ![Liste multijoueur](docs/visuel/multijoueur-liste.png) |
| ![Tchat et coordonnées cliquables](docs/visuel/tchat-coordonnees.png) | ![Liste des joueurs (Tab)](docs/visuel/liste-tab.png) |

Autres captures, avant/après : [`docs/visuel/`](docs/visuel/README.md). Premières captures (01/12, rendu logiciel) :
[`docs/screenshots/`](docs/screenshots/).

## Prérequis

- Rust stable ≥ 1.89 (`rustup`), Git.
- **Windows** : Visual Studio Build Tools (C++), pilote GPU à jour (DX12 ou Vulkan).
- **Linux** : `sudo apt install libasound2-dev libudev-dev libxkbcommon-dev libwayland-dev pkg-config`
  et un pilote Vulkan ou OpenGL (Mesa convient).
- macOS : non testé (best effort, Metal via wgpu).

## Lancer le jeu

```bash
cargo run --release -p voxel-client
```

Le binaire s'appelle `ferrocube` (`target/release/ferrocube`). Les données (sauvegardes, options, captures) vont dans
`~/.ferrocube` (Linux/macOS) ou `%APPDATA%\.ferrocube` (Windows), modifiable avec `--game-dir DIR` ou `FERROCUBE_DIR`.

Raccourcis utiles en ligne de commande :

```bash
cargo run --release -p voxel-client -- --quickplay MonMonde --seed 1234 --gamemode creative
```

```bash
cargo run --release -p voxel-client -- --connect 192.168.1.20:25575 --username Kofu
```

## Multijoueur (LAN)

Serveur dédié (crée `server.properties` et `ops.json` au premier lancement) :

```bash
cargo run --release -p voxel-server -- --dir ./serveur
```

Par défaut le serveur n'écoute que sur `127.0.0.1:25575`. Pour le LAN, mettre `bind=0.0.0.0` dans
`serveur/server.properties` (clés : `server-port`, `bind`, `level-name`, `level-seed`, `gamemode`, `difficulty`,
`view-distance`, `max-players`, `motd`). Console : `list`, `say`, `op`, `stop` (sauvegarde puis arrêt).
En solo, **Pause → Ouvrir au LAN** publie le monde intégré.

**Sécurité** : pas de compte Mojang ni de TLS. Avec `require-password=true` (défaut du serveur dédié), chaque joueur a
un compte (mot de passe haché Argon2id dans `accounts.json`), mais le mot de passe circule **en clair** : n'utilisez pas
un mot de passe servant ailleurs. Voir [`.project/SECURITY_REVIEW.md`](.project/SECURITY_REVIEW.md) et
[`docs/HOSTING.md`](docs/HOSTING.md).

## Contrôles (par défaut, modifiables dans Options → Contrôles)

| Action | Touche | Action | Touche |
|---|---|---|---|
| Avancer / reculer / gauche / droite | W S A D (positions physiques : Z S Q D en AZERTY) | Inventaire | E |
| Sauter / voler (double espace en créatif) | Espace | Jeter l'objet | Q (Ctrl+Q : la pile) |
| S'accroupir | Maj gauche | Main secondaire | F |
| Sprinter | Ctrl gauche (ou double avant) | Tchat / commande | T / `/` |
| Casser / attaquer | Clic gauche | Liste des joueurs | Tab |
| Poser / utiliser | Clic droit | Capture d'écran | F2 |
| Choisir le bloc visé | Clic molette | Perspective | F5 |
| Barre d'objets | 1–9, molette | Masquer l'interface / débogage | F1 / F3 |
| Pause | Échap | Plein écran | F11 |

Commandes (solo avec triche, ou opérateur) : `/gamemode`, `/tp`, `/time set|add`, `/give`, `/seed`, `/weather`,
`/kill`, `/difficulty`, `/spawnpoint`, `/gamerule`, `/say`, `/list`, `/op`, `/help`.

## Ressources : pack original et import local optionnel

Le jeu démarre **sans aucun fichier Mojang** : textures, police, interface et sons sont générés procéduralement
(dessins originaux respectant les dispositions d'un resource pack 1.16.5). Si vous possédez Minecraft Java 1.16.5,
vous pouvez importer **localement** vos propres ressources pour une fidélité visuelle maximale (elles ne sont jamais
copiées dans le dépôt ni redistribuées ; vérifiez que votre usage est conforme aux conditions de Mojang) :

```bash
cargo run --release -p voxel-assets --bin ferrocube-import -- --minecraft-dir ~/.minecraft --out ~/.ferrocube/assets-1.16.5 --confirm-rights
```

(ou `--jar chemin/vers/1.16.5.jar`). Le client utilise automatiquement `<dossier de jeu>/assets-1.16.5` s'il existe,
ou `--assets-dir DIR`.

## Développement

Workspace Cargo (`crates/`) :

| Crate | Rôle |
|---|---|
| `voxel-core` | Contrats partagés : coordonnées, registry vanilla 1.16.5 (minecraft-data, IDs du protocole 754), chunks, items, raycast |
| `voxel-world` | Génération (Overworld/Nether/End, structures) et moteur de lumière |
| `voxel-game` | Simulation autoritaire : physique, blocs, inventaires, craft, fluides, redstone, entités |
| `voxel-net` | Protocole interne versionné (messages, trames bornées, LZ4) |
| `voxel-server` | Serveur intégré et dédié, connexions, persistance |
| `voxel-assets` | Pack original généré, import local, atlas, modèles de blocs cuits |
| `voxel-client` | Binaire `ferrocube` : fenêtre winit, rendu wgpu, interface, audio |
| `ferrocube-launcher` | Binaire `ferrocube-launcher` : launcher de bureau (egui), comptes, skin, serveurs |

```bash
cargo fmt --all -- --check
```

```bash
cargo clippy --workspace --all-targets -- -D warnings
```

```bash
cargo test --workspace
```

Automatisation sans écran (preuves, CI locale) : le client accepte `--script fichier` (commandes par tick : `waitfor
ingame`, `key`, `look`, `click`, `chat`, `screenshot`, `quit`… documentées dans
`crates/voxel-client/src/game/script.rs`). Exemple sous Linux sans GPU :

```bash
Xvfb :99 -screen 0 1280x720x24 &
```

```bash
DISPLAY=:99 cargo run -p voxel-client -- --game-dir /tmp/fc --quickplay Test --seed 42 --script mon_script.txt
```

Organisation et décisions : [`.project/DECISIONS.md`](.project/DECISIONS.md) (ADR), état de reprise
[`.project/STATE.md`](.project/STATE.md), backlog [`.project/backlog.csv`](.project/backlog.csv).

## Limites connues (résumé honnête)

- Pas de compatibilité avec le protocole réseau vanilla 754 ni avec le format Anvil : protocole et sauvegardes internes.
- La génération reprend les algorithmes 1.16.5 mais n'a pas été comparée à des mondes vanilla de référence : l'identité
  « même graine = même monde » n'est **pas** prouvée.
- Absents à ce jour : villages, bastions et autres structures à templates NBT, cités de l'End et shulkers, villageois
  et commerce, avancements, musique (pack original silencieux). Détail : `docs/PARITY.md`.
- Mods Java (Forge/Fabric) non exécutables : runtime 100 % Rust ; plugins Rhai et mods de recettes à la place.
- Exécutables Windows non signés (avertissement SmartScreen).

## Licences et provenance

Code : MIT OR Apache-2.0 ([`LICENSE-MIT`](LICENSE-MIT)). Données de registry : PrismarineJS/minecraft-data (MIT), commit épinglé
(`crates/voxel-core/data/mc1165/PROVENANCE.md`, `.project/SOURCES.lock.json`). Aucune ressource Mojang n'est incluse.
« Minecraft » est une marque de Mojang/Microsoft ; ce projet n'y est pas affilié.
