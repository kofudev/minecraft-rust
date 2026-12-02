# Brief commun aux agents (lire en entier, ~2 min)

Projet : jeu voxel natif **Rust** fidèle à **Minecraft Java Edition 1.16.5** (nom du jeu : *Ferrocube*,
identité indépendante, pas de logo/marque Mojang). Racine : `/home/user/project`. Règles : `CLAUDE.md`.

## Architecture (workspace Cargo, ne pas modifier `Cargo.toml` racine sans passer par le chef)
- `voxel-core` : contrats partagés (positions, `Direction`, `Aabb`, registry vanilla 1.16.5 chargé depuis
  minecraft-data, `Chunk`/`Section`/`NibbleArray`, `ItemStack`, `BlockEntity`, raycast DDA, trait `BlockGetter`).
  **Propriété du chef** : demander toute modification ; ajouter des helpers dans votre crate si possible.
- `voxel-world` : génération (Overworld/Nether/End) + lumière.
- `voxel-game` : simulation autoritaire (physique, monde serveur, inventaires, craft, entités, comportements).
- `voxel-net` : messages `C2S`/`S2C` + framing borné (**contrat client/serveur**, propriété du chef).
- `voxel-server` : serveur (intégré + dédié `ferrocube-server`), connexions, persistance.
- `voxel-assets` : ressources (pack original généré + import local), atlas, modèles cuits, police, sons.
- `voxel-client` : binaire `ferrocube` (winit 0.30 + wgpu 24), rendu, UI, audio.

Les IDs numériques (états de blocs, items, biomes) sont **ceux de vanilla 1.16.5** (palette globale du
protocole 754). Ex. `registry().default_state("stone") == 1`. Utiliser `registry()` (voxel-core) :
`block_by_name`, `default_state`, `prop`, `with_prop`/`set_prop`, `state_with`, `collision_shape`,
`is_opaque`, `light_emission`, `light_opacity`, `item_by_name`, `item_to_block`, `recipes`, `foods`,
`tool_speeds`, `block_loot`, `biome_by_name` (+ couleurs de teinte par biome).

## Règles de fidélité
- Cible stricte 1.16.5 : aucun contenu 1.17+ (pas de deepslate, cuivre, améthyste, chèvres, axolotls, Y<0...).
- Reproduire les constantes/algorithmes vanilla 1.16.5 connus (citer la source/raison en commentaire bref).
- Aucun fichier Mojang (texture, son, modèle JSON, JAR) dans le dépôt. Tout asset par défaut est **original**.
- Aucune fonctionnalité simulée présentée comme faite ; pas de `todo!()`/`unimplemented!()` atteignable par le joueur.

## Règles de travail
- N'éditer **que** les fichiers/dossiers attribués. Besoin d'un changement ailleurs → le décrire dans le retour.
- Garder la crate **compilable en permanence** (d'autres agents compilent le workspace en parallèle).
  Travailler par incréments : écrire un module, `cargo check`, tester, continuer.
- Commandes (4 cœurs partagés entre plusieurs agents — rester sobre) :
  `CARGO_TARGET_DIR=<votre target> CARGO_BUILD_JOBS=2 cargo check -p <crate>` puis `cargo test -p <crate>`.
  Tests en `--release` seulement pour les mesures de perf. Pas de `cargo clean`. Pas de `cargo update`.
- Dépendances : n'ajouter une crate externe qu'en cas de vrai besoin, version épinglée, et le signaler.
- `cargo fmt` (rustfmt, max_width 140 via rustfmt.toml) et `cargo clippy` sur votre crate avant de rendre.
- Pas de `unsafe`. Pas de panique sur données externes (réseau, fichiers, packs importés).
- Ne pas committer (le chef intègre et commit). Ne pas pousser. Ne rien publier.
- **Règle de l'utilisateur** : aucune mention « Claude », « Anthropic » ni ligne `Co-Authored-By` dans le code, les docs ou les commits.
- Tests unitaires réels pour la logique (pas de tests factices). Ne jamais déclarer un test passé sans l'avoir exécuté.

## Format de retour (concis, < 60 lignes)
`TASK / état / fichiers modifiés / commandes exécutées et résultats (nb de tests) / preuve observable /
limites et écarts de fidélité connus / API publique exposée (signatures) / besoins vis-à-vis des autres crates`.
