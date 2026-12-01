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
