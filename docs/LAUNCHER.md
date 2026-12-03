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

Journal du jeu : en plus de la page **Journal**, le jeu écrit `logs/latest.log` dans son dossier
(l'ancien devient `logs/previous.log`). Si un dossier `assets-1.16.5` est présent mais ne peut pas être
chargé, l'écran titre l'affiche en rouge au lieu de passer sans rien dire aux ressources originales.

## Mises à jour

Au démarrage (réglage dans **Options › Mises à jour**, activé par défaut), le launcher interroge
`https://api.github.com/repos/kofudev/minecraft-rust/releases/latest` (aucune donnée du joueur envoyée,
agent `Ferrocube-Launcher/<version>`) et compare le numéro de version au sien.
- **Installé** (`Ferrocube-Setup.exe`, désinstalleur `unins000.exe` à côté du launcher) : l'installateur de la
  nouvelle version est téléchargé en arrière-plan dans `%TEMP%\ferrocube-mise-a-jour`, son SHA-256 est comparé à
  `SHA256SUMS.txt` de la même version (refus et suppression s'il diffère, refus s'il n'y a pas d'empreinte),
  puis une carte « Mise à jour prête » propose **Installer** (désactivé pendant une partie). L'installateur part en
  silencieux (`/SILENT /SUPPRESSMSGBOXES /NORESTART /MAJ=1`), le launcher se ferme et l'installateur le rouvre.
  Une installation dans Program Files demande l'accord administrateur de Windows.
- **ZIP portable** : la carte signale la version et **Télécharger** ouvre sa page GitHub.
- **Compilé depuis les sources** (`target/`) : pas de vérification automatique.
Code : `crates/ferrocube-launcher/src/update.rs` (ureq + rustls, sha2). Test : `--update-api URL` remplace l'API
GitHub, force la vérification et le téléchargement (sans installation) et écrit le résultat sur la sortie standard.

## Pages

- **Jouer** (accueil) : image du jeu en plein cadre (capture originale, animée : dérive lente,
  braises, apparition en fondu ; animations coupées pendant une partie), pseudo (3 à 16 caractères
  `A-Z a-z 0-9 _`, enregistré dès qu'il est valide) et un seul bouton « Jouer » qui ouvre le jeu sur
  son écran titre (Solo, Multijoueur, Options). Aucun serveur n'est proposé ici : on rejoint un
  serveur depuis le menu Multijoueur du jeu ou la page **Serveurs**. Un encadré indique la partie en
  cours (processus, durée, arrêt forcé), la dernière sortie (code) ou pourquoi le lancement est impossible.
  Bandeau du bas : pseudo, état (prêt, jeu introuvable, partie en cours) et bouton « Jouer » en relief.
  Navigation dans la barre latérale (icônes pixel originales dessinées par le code) ; la carte du joueur en bas
  de la barre mène à la page Skin. Les autres pages ont un en-tête tiré de la même image, des cartes en deux
  colonnes et des états vides explicites ; les chemins longs sont raccourcis (`~`, milieu élidé, chemin complet au survol).
- **Compte** (![Compte](visuel/launcher-compte.png)) : créer son compte sur le serveur choisi, vérifier son mot de passe (« Se connecter »)
  ou en changer, sans entrer dans le monde. Il n'y a pas de compte central : chaque serveur garde ses
  comptes (`accounts.json`, Argon2id). Le mot de passe validé est transmis au jeu par « Rejoindre »
  (variable d'environnement `FERROCUBE_PASSWORD`, jamais sur la ligne de commande ni dans le journal).
  Il est oublié à la fermeture du launcher, sauf si « Retenir le mot de passe » est coché : il est alors
  enregistré **en clair** dans `launcher.json` (l'écran le dit). Échange : `voxel-net/src/account.rs`
  (en-tête `0xFFFFFFFD` puis JSON, indépendant du protocole de jeu, 1 s de pause après chaque refus).
- **Serveurs** : la même liste que le menu Multijoueur du jeu (`servers.json` du dossier du
  jeu, format `[{"name": …, "address": …}]`). Ajouter, modifier, supprimer (confirmation),
  rejoindre. L'état « En ligne · N ms » vient du ping de statut du serveur (le même que la
  liste Multijoueur du jeu) ; un serveur d'une autre version est signalé « version incompatible ».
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
| `--page jouer\|compte\|serveurs\|skin\|options\|journal` | page ouverte au démarrage |
| `--autolaunch solo\|N` | lance aussitôt le solo ou le N-ième serveur (après la réponse de `--account-test`) |
| `--account-test create\|login\|change` | remplit la page Compte avec `FERROCUBE_TEST_PASSWORD` (et `FERROCUBE_TEST_NEW_PASSWORD`) et envoie la demande au serveur présélectionné |
| `--screenshot F.png [--screenshot-delay S]` | capture réelle de la fenêtre après S secondes (1,5 par défaut) puis fermeture |
| `--export-logo F.png [--scale N]` | écrit le logo et quitte |

## Dépendances ajoutées

`eframe`/`egui` 0.31.1 (MIT OR Apache-2.0, sans les polices embarquées d'egui, sans `accesskit`),
`rfd` 0.17.2 (MIT, sélecteur de fichiers natif). Transitives notables : `webbrowser`/`url`/`idna`
(MIT OR Apache-2.0) qui tirent les données ICU4X (`icu_*`, `zerovec`…, licence Unicode-3.0,
permissive, déjà présente via `unicode-ident`).
