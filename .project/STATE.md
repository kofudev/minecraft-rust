# État du projet
- Gate courante : **G0 terminée → G1 en cours** (2026-12-01)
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
