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
