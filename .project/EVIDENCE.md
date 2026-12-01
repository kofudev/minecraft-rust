# Preuves (date / commit / tâche / commande / résultat / limite)

| Date | Commit | Tâche | Commande | Résultat | Limite |
|---|---|---|---|---|---|
| 2026-12-01 | 25869dc | T003 contrats core | `cargo test -p voxel-core` | 12 tests OK (IDs vanilla : 17112 états, stone=1, grass_block=9, oak_stairs défaut=1965) | — |
| 2026-12-01 | 25869dc | T020 framing | `cargo test -p voxel-net` | 2 tests OK (trames compressées, trames hostiles/surdimensionnées refusées sans panique) | fuzz léger seulement |
| 2026-12-01 | 100cd5b | T001 préflight GPU | `DISPLAY=:99 ferrocube --render-test --screenshot ...` | Fenêtre wgpu (Vulkan lavapipe/llvmpipe sous Xvfb), capture PNG réelle écrite | GPU logiciel, pas de mesure FPS représentative |
| 2026-12-01 | a7b761d | T004/T027 pack original + import | `cargo test -p voxel-assets` | 57 tests OK ; pack généré 2336 textures + 305 évènements sonores en 172 ms (release, mesuré par l'agent) ; aperçus `run/asset-preview/` relus par le chef | textures à sous-régions complexes approximées |
| 2026-12-01 | a7b761d | T028 modèles | idem | 17112/17112 états cuits ; 16948 dédiés + 164 cube_all ; 0 générique ; chargeur JSON testé sur mini-pack synthétique | uvlock sans rotation UV ; entités de bloc approchées |
| 2026-12-01 | b9f157a | T006/T030/T031 monde + lumière | `cargo test -p voxel-world` | 19 tests OK (+6 ignorés de mesure) ; 4,5 ms/chunk Overworld release (mesure agent, machine partagée) | pas de fixtures vanilla : identité de graine non prouvée ; structures absentes |
| 2026-12-01 | b9f157a | T007 rendu (en cours) | `ferrocube --render-test --seed 42 --camera 8,95,8,135,25` sous Xvfb | Capture réelle `docs/screenshots/2026-12-01_render-test_seed42_tundra.png` : toundra enneigée, sapins, mares gelées, brouillard | rendu logiciel llvmpipe ; FPS non mesurés |
