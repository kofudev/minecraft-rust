# Architecture proposée
Cargo workspace, edition stable vérifiée. Le chef crée des crates initialement petites : `voxel-core` (types, registry, chunks, items, events), `voxel-world` (gen, streaming, light, mesh CPU), `voxel-game` (simulation, physics, inventory, entities), `voxel-net` (wire protocol), `voxel-server` (autorité et persistance), `voxel-client` (Bevy, rendu, UI, audio), `voxel-assets` (import et registry compilé), `xtask` (build/validation). Séparer davantage uniquement si les dépendances le justifient. Dépendances orientées vers core ; core sans Bevy, net sans renderer. Serveur headless sans wgpu. Pas de cycle.

Contrats à valider avant délégation :
- BlockPos(i32,i32,i32), ChunkPos(i32,i32), SectionY, WorldId/DimensionId ; positions de simulation en f64 si nécessaire, rendu relatif à la caméra en f32. `div_euclid(16)`, `rem_euclid(16)`.
- BlockStateId et ItemId stables pour une version de registry ; états canoniques avec propriétés triées, hash de registry partagé ; valeurs inconnues traitées explicitement. Air distinct de section non chargée.
- Section palette + indices ; commencer dense u16/u32 si justifié, API opaque pour optimiser. `ChunkSnapshot` immutable/Arc, révision monotone. `WorldQuery` pour collisions/raycast ; `WorldEdit` via serveur, pas via UI.
- Tick fixe 20 Hz serveur comme référence, rendu indépendant. Entrées `InputCommand{seq,tick,move,look,actions}`, état `PlayerSnapshot{ack_seq,tick,position,velocity,...}`, `ChunkSnapshot`, `BlockDelta{pos,state,revision}`, `InventorySnapshot`, `ActionResult`.
- Inventaire `ItemStack{id,count,metadata}` borné, conteneur et transactions atomiques, recettes shapées/shapeless, état validé par serveur. Coordonnées et slots vérifiés.
- Simulation partagée entre solo/serveur dédié : commandes identiques, même validation ; le mode local ne contourne pas l'autorité. Événements audio et particules émis par simulation, rendus par client.
- API assets : `AssetCatalog`, `BlockModel`, `TextureRef`, `CollisionShape`, `RecipeDef` ; erreurs typées, fallback explicite. Aucun I/O réseau dans un tick.

Arbitrages : commencer par des meshes par section et matériaux opaque/cutout/translucide. Thread pool borné pour CPU mesh et génération, upload GPU sur thread principal. Version des sauvegardes et migration explicite. Architecture détaillée dans ADRs `.project/DECISIONS.md`.
