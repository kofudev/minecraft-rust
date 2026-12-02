# Démo en 5 minutes (soutenance)

Toutes les étapes ci-dessous ont été exécutées réellement pendant le développement (voir `.project/EVIDENCE.md`
et `docs/screenshots/`). Prévoir un PC avec GPU (le rendu logiciel fonctionne mais est lent).

## 0. Préparation (avant la soutenance)

```bash
cargo build --release --workspace
```

Copier `target/release/ferrocube` et `target/release/ferrocube-server` dans un dossier de démo (aucune ressource
Mojang n'est nécessaire : le pack original est intégré au binaire).

## 1. Menu et création de monde (1 min)

1. Lancer `ferrocube`. Montrer l'écran titre (logo original, panorama animé du monde rendu en direct).
2. **Solo → Créer un nouveau monde** : nom « Demo », graine `42`, mode Survie. Montrer **Options → Paramètres vidéo**
   (distance de rendu, graphismes, lumière lisse) : les changements sont appliqués immédiatement et sauvegardés.
3. Pendant le chargement : expliquer la génération 1.16.5 (bruit `NoiseChunkGenerator`, pile de layers de biomes,
   grottes, minerais, arbres, structures) sur un pool de threads côté serveur intégré.

## 2. Survie : casser, fabriquer, poser (1 min 30)

1. Casser un tronc à la main (progression de casse vanilla), ramasser les bûches.
2. **E** : inventaire, craft 2x2 bûche → planches → table de craft ; poser la table, clic droit : grille 3x3,
   bâtons puis pioche en bois (shift-clic, glisser-répartir).
3. Montrer le HUD (cœurs, faim, barre d'XP), **F3** (coordonnées, biome, chunks, FPS mesurés), **F5** (3e personne).

## 3. Créatif et fidélité (1 min)

1. `/gamemode creative`, inventaire créatif (onglets vanilla, recherche), voler (double espace).
2. Montrer l'eau qui coule (seau), un circuit levier → poussière → lampe, un piston.
3. `/time set 13000` : coucher de soleil, étoiles, lightmap de nuit ; mobs hostiles la nuit.
4. Portail du Nether : `/fill ~3 ~-1 ~-1 ~3 ~3 ~2 minecraft:obsidian`, `/fill ~3 ~ ~ ~3 ~2 ~1 minecraft:air`,
   `/setblock ~3 ~ ~ minecraft:fire`, marcher dedans → Nether.

## 4. Sauvegarde et reprise (30 s)

**Échap → Sauvegarder et quitter**, relancer le monde : les blocs modifiés, l'inventaire et la position sont conservés.

## 5. Multijoueur LAN (1 min)

```bash
./ferrocube-server --dir serveur
```

(dans `serveur/server.properties`, `bind=0.0.0.0` pour le réseau local ; taper `op <pseudo>` dans la console)

Sur deux PC (ou deux fenêtres) :

```bash
./ferrocube --username Alice --connect IP_DU_SERVEUR:25575
```

```bash
./ferrocube --username Bob --connect IP_DU_SERVEUR:25575
```

Alice pose des blocs : Bob les voit immédiatement (serveur autoritaire, deltas de blocs). **Tab** : liste des joueurs.
Taper `stop` dans la console du serveur : sauvegarde puis arrêt propre.

## Points d'architecture à expliquer

- Workspace Rust en 7 crates (`voxel-core` → registry vanilla 1.16.5 aux IDs du protocole 754, `voxel-world`,
  `voxel-game`, `voxel-net`, `voxel-server`, `voxel-assets`, `voxel-client`), sans dépendance de rendu côté serveur.
- Serveur autoritaire à 20 Hz : le solo utilise le même serveur dans un thread (mêmes messages), le client prédit
  son mouvement avec le même code de physique et le serveur valide/corrige.
- Rendu wgpu maison : maillage par section 16³ sur threads, AO et lumière lisse vanilla, couches opaque/découpe/translucide.
- Ressources : pack original généré au démarrage, dispositions UV d'un resource pack 1.16.5 → import local optionnel.
- Qualité : 277+ tests, clippy sans avertissement, audit de sécurité et revue de fidélité indépendants.

## Limites à annoncer honnêtement

Voir `docs/PARITY.md` : pas de compatibilité réseau/sauvegarde vanilla, identité de graine non prouvée, pas de
villages/bastions (templates NBT), pas de dragon, pas d'avancements ni de musique ; serveur sans authentification
(LAN de confiance uniquement).
