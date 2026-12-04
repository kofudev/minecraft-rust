# État du projet
- Gate courante : **G5 (extension) en cours** (mis à jour le 2026-12-02 ; l'ancienne mention « G1 en cours » était périmée)
- Environnement : Linux, 4 cœurs, 15 Go RAM, rustc 1.97.0, Xvfb + Mesa llvmpipe (GL 4.5) / lavapipe (Vulkan 1.4)
  pour exécuter le client sans GPU physique. Réseau : crates.io/GitHub OK ; Mojang/wiki bloqués.
- Contrats posés par le chef : voxel-core (testé), voxel-net (testé), types voxel-assets, traits voxel-world,
  physique voxel-game (squelette). Voir `.project/AGENT_BRIEF.md` et `.project/DECISIONS.md`.
- Agents vague 1 (G1) : world (voxel-world), assets (textures/import/atlas/police/sons), models (modèles de blocs),
  sim (voxel-game + voxel-server), client-render, client-ui.
- Prochaine action : intégrer les retours de la vague 1, lancer le client sous Xvfb, capture réelle.
- Blocages : aucun.

## Journal
- 2026-12-01 : vague 1 lancée (6 agents). Interruption : limite d'usage 5 h atteinte par les 6 agents simultanément
  (travail partiel conservé : physique vanilla 18 tests, texgen blocs, gui draw/text/item, model_def). Reprise des 6 agents
  après réinitialisation avec consigne d'économie de tokens et de tranche verticale d'abord.
- Leçon : 6 agents Opus en parallèle épuisent le quota vite ; garder ≤ 4 agents lourds par vague ensuite.
- 2026-12-01 09:51 UTC : 2e limite d'usage atteinte par les 6 agents (~38,7 kLoC écrites). Checkpoint 2cbec18 (compile sauf
  erreur d'emprunt WIP dans client/audio.rs). Reprise des 6 agents.
- 2026-12-01 14:52 UTC : 3e limite d'usage (4 agents actifs). Checkpoint (+10,9 kLoC : serveur net/storage/genpool, écrans
  client, app). voxel-game WIP avec 4 erreurs d'emprunt (agent sim). Reprise des 4 agents (world, sim, render, ui).
- 2026-12-01 21:40 UTC : livrés et vérifiés — monde+lumière (b9f157a), assets+modèles (a7b761d), simulation+serveur (6d4a2f6),
  UI/client jouable bout-en-bout (vérifié par le chef : création monde, casse, inventaire, rechargement persistant),
  structures (1a6ba33), rendu 3D (ed851ee). En cours : entities-ai (mobs), fluids+redstone (Sonnet), security-reviewer (Sonnet, lecture seule).
  Chef : câblage particules/frappes de minage dans app.rs/session.rs/player.rs (à compiler quand voxel-game WIP compile).
- 2026-12-01 ~23:00 UTC : audit sécurité (Sonnet) → corrections H1-H5/M1-M3 par le chef (437a94b) ; fluides+redstone livrés
  (0f4c558) ; correctifs météo initiale et vue 3e personne (7ccf4fe) ; README rédigé. En cours : entities-ai, dimensions
  (Sonnet), fidelity-reviewer (Sonnet, lecture seule → docs/PARITY.md).
- 2026-12-02 02:12 UTC : 5e limite d'usage (vague 2 à peine démarrée : dimensions, fidelity-reviewer, enchanting, client-polish).
  Mobs intégrés (886cd0e). Nettoyage des target dirs d'agents terminés (−14 Go). Reprise des 4 agents.
- 2026-12-02 03:15 UTC : vague 2 livrée et vérifiée — dimensions (8c1353d, portail réel traversé), polish client (51e9dde),
  enchantement/enclume/alambic (commit enchanting), qualité (614a129 : fmt/clippy -D warnings/277 tests/release --locked),
  multijoueur réel 2 clients + serveur dédié release depuis dossier neuf (3dbbef5, bug --username corrigé), guide de démo.
  Vague 3 en cours : combat-items (Sonnet : arc, arbalète, bouclier, projectiles) et nether-mobs (Opus : piglins, hoglins,
  striders, ghasts, blazes, cubes de magma, squelettes wither + slimes, noyés, husks, strays, sorcières, loups...).
  Écarts connus à traiter ensuite : renommage à l'enclume (message C2S manquant + champ texte), potions jetables, villages (NBT).
- 2026-12-02 : **dépôt distant** `github.com/kofudev/minecraft-rust` (privé), branche `main` poussée à la demande de
  l'utilisateur. Branches `kofu`, `aurelien`, `vlad` existantes laissées intactes. **Règle utilisateur : aucun
  Co-Authored-By ni mention Claude dans les commits** ; auteur des commits = kofudev. Historique local réécrit en
  conséquence avant le premier push (aucun push forcé : fusion avec le commit initial du dépôt).

- 2026-12-02 (reprise, Windows 11, GPU réel, Docker Desktop) : état réel revérifié sur 27d624c : la compilation passe ; `cargo test --workspace` vert ; clippy 1.99 signalait 5 lints (corrigés). Commits locaux, **non poussés** (accord de Tomy requis, dépôt public) :
  67057c2 fermeture propre des connexions (cause racine du test instable : course garde/écrivain + RST ; 20/20 exécutions OK) ;
  a943ae3 qualité visuelle (icônes armes/outils/armures, armure portée, table d'enchantement, livre 3D flottant, avant/après `docs/visuel/`) ;
  527e8de plugins Rhai en bac à sable + mods de recettes (`docs/PLUGINS.md`) ; 6df647f egg Pterodactyl testé sous Docker ; 0cf8400 potions jetables.
  Reste : villages, potions persistantes, nouveaux blocs/objets par mod, resource packs (T058), revérif. A/C/D/E/F/G du prompt de reprise, CI distante, import réel dans un panel Pterodactyl.
  Machine : ~2-5 Go de RAM libre → compiler avec `CARGO_PROFILE_DEV_DEBUG=line-tables-only` et `-j 2` (sinon OOM de rustc).
- 2026-12-03 (suite de la reprise, Windows) : commits locaux non poussés depuis 88f4270 : /tp, œufs et fioles ; comptes avec mot de passe et skins (protocole v5) ; tchat (copier-coller, coordonnées cliquables), liste Tab avec ping ; déploiement Pterodactyl VPS Varelia (serveur 129, port 57014, binaire a4c090f) ; feu, casse et blocs (sous-agent) ; raccourcis F3, /summon ; launcher + logo (sous-agent) ; import local 1.16.5 parallèle, musiques à la demande ; d8d34f4 : End (dragon, piliers, passerelles), packs de shaders WGSL, liste multijoueur avec statut, armure au clic droit, aperçu joueur créatif, icône 3D des coffres, rééquipement de la main, /clear (protocole v6). `cargo test --workspace` : 393 passés, 0 échec, 9 ignorés ; fmt et clippy propres.
  Ressources Mojang 1.16.5 : jonction locale %APPDATA%\.ferrocube\assets-1.16.5 -> C:\Users\kofu\minecraft-assets-1.16.5 (hors dépôt). Poussé sur GitHub (e5f1a3a) avec l'accord de Tomy. Serveur du VPS mis à jour le 03/12 en v6 (binaire e5f1a3a, sha256 d7f2aedb…) ; vérifié par une vraie connexion.
  Restent : cités de l'End/shulkers, mods Java (impossible tels quels : portage natif à choisir), autres versions (hors règle 1.16.5).
- 2026-12-03 (après-midi) : comptes depuis le launcher (47f6bd0 : créer, se connecter, changer le mot de passe ; demande hors partie 0xFFFFFFFD ; mot de passe transmis au jeu par FERROCUBE_PASSWORD ; test de joignabilité par ping de statut). Site statique `site/` (d27a98b) installé sur le VPS dans /var/www/ferrocube + vhost nginx ferrocube.varelia.fr (HTTP, derrière Cloudflare), **en ligne en HTTPS** depuis le 03/12 (DNS créés par Tomy, certificat Let's Encrypt) ; `play.ferrocube` encore proxifié par Cloudflare, à passer en « DNS uniquement » pour le port du jeu. Version **v0.1.0 publiée** sur GitHub (c8119a8) : ZIP Windows (jeu, launcher, serveur, licences) et serveur Linux, testés hors dépôt ; README avec téléchargement et nouvelles captures ; description du dépôt. `cargo test --workspace` : 394 passés, 0 échec, 9 ignorés ; fmt et clippy propres.
  Serveur du VPS mis à jour vers c8119a8 (accord de Tomy) : demande de compte du launcher vérifiée sur le serveur réel. Reste : `play.ferrocube` en DNS uniquement (Tomy).
- 2026-12-03 (fin d'après-midi) : installateur Windows `Ferrocube-Setup.exe` (Inno Setup 6, `deploy/release/ferrocube.iss`, icône originale `ferrocube.ico`) : installation par utilisateur, raccourci « Ferrocube » vers le launcher, désinstallation propre qui garde `%APPDATA%\.ferrocube`. Testé : installation silencieuse, launcher installé qui trouve et lance le jeu, désinstallation. Ajouté à la release v0.1.0 (ZIP et SHA256SUMS rafraîchis) ; le bouton principal du site et le README donnent l'installateur, le ZIP devient la version portable.
- 2026-12-03 (soir) : launcher refait (v0.1.1) : image originale du jeu en plein cadre, animée (dérive lente, braises, fondu
  d'entrée, halo du bouton ; animations coupées pendant une partie), onglets en haut, carte joueur, un seul bouton « Jouer »
  vers l'écran titre (plus de choix de serveur sur l'accueil, demande de Tomy). Jeu : journal `logs/latest.log` dans le dossier
  du jeu, panique journalisée, et dossier `assets-1.16.5` présent mais illisible signalé en rouge sur l'écran titre au lieu d'un
  repli silencieux. Plainte « plus de textures ni de sons » : non reproduite (le jeu installé charge 2048 textures et 949 sons
  avec le dossier de Tomy) ; volume général trouvé à 0 % dans options.json, remis à 100 %. Cause du repli observé à 12 h 57 inconnue.
- 2026-12-03 (soir, suite) : mises à jour automatiques du launcher (demande de Tomy) : vérification GitHub au démarrage,
  téléchargement en arrière-plan de Ferrocube-Setup.exe vérifié par SHA256SUMS.txt, carte « Installer » (installateur
  silencieux /MAJ=1 qui rouvre le launcher) ; ZIP portable : lien vers la page de la version. Dépendances ajoutées : ureq 3
  (rustls/ring, webpki-roots) et sha2 0.10, MIT/Apache.
- 2026-12-03 (soir, fin) : version **v0.1.1** publiée (tag sur 5460937) : installateur, ZIP, serveur Linux, SHA256SUMS. Les
  mises à jour automatiques marchent à partir de la 0.1.1 (Tomy doit installer la 0.1.1 à la main une fois). Site : texte du
  bouton « Jouer » à jour dans le dépôt, pas redéployé sur le VPS (accord de Tomy requis). Serveur du VPS inchangé (protocole 6).
- 2026-12-03 (nuit) : demandes de Tomy traitées. Bouclier : nom « Bouclier », modèle 3D (main, blocage, sol, icône) et
  texture originale. Noms français originaux pour tous les objets et blocs (`voxel-core/data/noms_fr.tsv`). Accents de
  la police 1.16.5 importée complétés par la police originale. Spectateur : traverse les murs (noClip). Torches murales :
  déjà accrochées au mur (vérifié en jeu, aucun changement). Forteresse : portage de `StrongholdPieces` (pièces, portes,
  bibliothèque, prison, salles, portail aux cadres tournés vers le centre), visitée en spectateur (graine 1). Launcher
  refait de A à Z : barre latérale à icônes pixel, en-têtes illustrés, cartes en colonnes, états vides, chemins raccourcis.
  Version 0.1.2 préparée. Limite : pose « blocage » du bouclier non transmise aux autres joueurs (vue 3e personne).
- 2026-12-03 (nuit, fin) : version **v0.1.2 publiée** (tag sur ea21425) : installateur, ZIP, serveur Linux, SHA256SUMS ;
  `releases/latest/download/*` en 200, empreintes conformes. Launcher release vérifié (page Serveurs, serveur public « En ligne »).
  Les launchers 0.1.1 installés proposent la mise à jour. Serveur du VPS et site inchangés (accord de Tomy requis).
- 2026-12-04 (nuit) : plainte de Tomy « textures et sons plus les bons » après la mise à jour 0.1.2 : `logs/latest.log`
  montre « pack importé ignoré : dossier introuvable ou invalide » au premier lancement juste après l'installation (22 h 01),
  alors que la jonction `assets-1.16.5` et sa cible sont intactes ; relancé ensuite, le jeu installé charge bien le pack
  (2048 textures, 949 sons). Même symptôme qu'à 12 h 57 (aussi juste après une installation). Cause exacte non prouvée.
  Correctif local (non poussé) : nouvel essai pendant ~2 s et raison du système dans le message. Premier chargement après
  installation très lent (100 s, puis 17 s ; analyse antivirus probable, non prouvée).
- 2026-12-04 : version **v0.1.3 publiée** avec l'accord de Tomy (tag sur 8aecc41) : correctif du pack importé ignoré
  après une mise à jour (nouvel essai ~2 s, raison du système journalisée). 402 tests OK, clippy 0 ; jeu release lancé
  avec une jonction vers le dossier de Tomy : pack importé chargé. `releases/latest/download/*` en 200, empreintes conformes.
- 2026-12-04 : **cause trouvée** du pack importé ignoré : `logs/latest.log` (0.1.3) donne l'erreur Windows 448 « point de
  montage non approuvé ». Le launcher relancé par l'installateur hérite de la protection RedirectionGuard, qui interdit de
  traverser une jonction créée par l'utilisateur (`assets-1.16.5` chez Tomy) ; le jeu qu'il lance aussi. Reproduit avec un
  programme jetable qui active cette protection : `metadata` échoue (448), le chargement corrigé (cible de la jonction lue
  sans la traverser) charge 2048 textures. Contournement immédiat : rouvrir le launcher depuis son raccourci.
- 2026-12-04 : version **v0.1.4 publiée** avec l'accord de Tomy (tag sur 8de46e0) : jonction `assets-1.16.5` lue sans
  la traverser (erreur 448 RedirectionGuard). 403 tests OK, clippy 0. `releases/latest/download/*` en 200, empreintes
  conformes (téléchargées de nouveau). Parcours installateur → launcher → jeu non rejoué : à confirmer à la prochaine mise à jour de Tomy.
