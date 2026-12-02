# Ferrocube Launcher

Application de bureau native (Rust, `eframe`/`egui` sur `wgpu` 24) qui prépare le profil du
joueur et lance le jeu `ferrocube`. Aucune webview, aucun runtime Java/JS/Python.

![Launcher](visuel/launcher.png)

## Compiler et lancer

```powershell
cargo build --release -p voxel-client        # le jeu (ferrocube.exe)
cargo run --release -p ferrocube-launcher    # le launcher
```

Le launcher cherche `ferrocube(.exe)` à côté de lui, puis dans `target/release` et `target/debug`
(dossiers parents du launcher et du dossier courant). Un autre emplacement se choisit dans
**Options › Exécutable du jeu** (la liste des emplacements examinés y est affichée).

## Pages

- **Jouer** : pseudo (3 à 16 caractères `A-Z a-z 0-9 _`, enregistré dès qu'il est valide),
  « Jouer en solo » (écran titre du jeu) et « Rejoindre » le serveur choisi. Un encadré
  indique la partie en cours (processus, durée, arrêt forcé), la dernière sortie (code) ou
  pourquoi le lancement est impossible.
- **Serveurs** : la même liste que le menu Multijoueur du jeu (`servers.json` du dossier du
  jeu, format `[{"name": …, "address": …}]`). Ajouter, modifier, supprimer (confirmation),
  rejoindre. L'état « Joignable · N ms » est un simple test de connexion TCP au port
  (défaut 25575), pas une interrogation du protocole du jeu.
- **Skin** : choix d'un PNG 64x64 (32 Kio au plus, même règle que le serveur), aperçu de face
  avec les calques, copie en `skin.png` ; l'ancienne skin est gardée en `skin-precedente.png`.
  « Revenir à la skin par défaut » retire `skin.png` (avec la même sauvegarde).
- **Options** : dossier du jeu (défaut `FERROCUBE_DIR`, sinon `%APPDATA%\.ferrocube` sous
  Windows, comme le client), exécutable, arguments supplémentaires transmis au jeu (ex.
  `--width 1280 --height 720`, guillemets pour les chemins avec espaces), aperçu exact de la
  commande, réduction du launcher pendant la partie. Pas de réglage de mémoire : le jeu est natif.
- **Journal** : sortie standard et d'erreur du jeu lancé (5 000 lignes au plus), copier/effacer.

Commande lancée : `ferrocube --game-dir <dossier> --username <pseudo> [--connect <adresse>] [arguments]`.
Fermer le launcher pendant une partie demande confirmation (le journal passe par lui).

Réglages du launcher : `launcher.json` dans le dossier du jeu par défaut. Si aucun pseudo n'y
est encore enregistré, celui de `options.json` du jeu est repris.

## Polices

Le launcher n'embarque aucune police : il utilise celles du système (Segoe UI, Consolas/Cascadia
Mono sous Windows ; DejaVu/Noto/Liberation sous Linux ; Arial sous macOS). Sans police trouvée,
il l'indique et accepte un fichier `.ttf` via `FERROCUBE_LAUNCHER_FONT`.

## Logo

Le logo (cube de plaques de fer rivetées gagné par la rouille + mot « FERROCUBE » en lettres
pixel 5x7) est original et généré par le code (`crates/ferrocube-launcher/src/logo.rs`). Il sert
d'icône de fenêtre et d'en-tête. Export :

```powershell
cargo run --release -p ferrocube-launcher -- --export-logo docs/visuel/logo-ferrocube.png --scale 2
```

## Options de ligne de commande (tests, preuves)

| Option | Effet |
| --- | --- |
| `--game-dir DIR` | dossier du jeu pour cette session |
| `--page jouer\|serveurs\|skin\|options\|journal` | page ouverte au démarrage |
| `--autolaunch solo\|N` | lance aussitôt le solo ou le N-ième serveur |
| `--screenshot F.png [--screenshot-delay S]` | capture réelle de la fenêtre après S secondes (1,5 par défaut) puis fermeture |
| `--export-logo F.png [--scale N]` | écrit le logo et quitte |

## Dépendances ajoutées

`eframe`/`egui` 0.31.1 (MIT OR Apache-2.0, sans les polices embarquées d'egui, sans `accesskit`),
`rfd` 0.17.2 (MIT, sélecteur de fichiers natif). Transitives notables : `webbrowser`/`url`/`idna`
(MIT OR Apache-2.0) qui tirent les données ICU4X (`icu_*`, `zerovec`…, licence Unicode-3.0,
permissive, déjà présente via `unicode-ident`).
