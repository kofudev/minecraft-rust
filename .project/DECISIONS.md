# ADR — décisions d'architecture

## ADR-001 (2026-12-01) Moteur : rendu natif wgpu 24 + winit 0.30, pas Bevy
- Contexte : 4 cœurs, builds parallèles de plusieurs agents, fidélité visuelle vanilla (pas de PBR), GUI vanilla.
- Décision : moteur maison sur `wgpu` 24.0.5 (Vulkan/DX12/Metal/GL) + `winit` 0.30.13. Pas de Bevy.
- Raisons : compilation 2-3x plus rapide, API stable connue, contrôle total du pipeline (lightmap, fog,
  AO, couches opaque/cutout/translucide comme vanilla), GUI dessinée en sprites aux coordonnées vanilla.
- Alternatives : Bevy 0.1x (ECS/UI pratiques mais compile lourde, API mouvante, UI non pixel-perfect) ;
  miniquad (léger mais limité). Réversible : le rendu est isolé dans `voxel-client`.
- Impact : simulation sans ECS générique (structures Rust simples, comme le code vanilla orienté objet).

## ADR-002 Registry = IDs vanilla 1.16.5 (minecraft-data, MIT)
- Données `blocks/items/recipes/biomes/...` embarquées (voir `crates/voxel-core/data/mc1165/PROVENANCE.md`).
- Les BlockStateId sont la palette globale vanilla (17112 états) → ouverture future vers le protocole 754.
- Limite : loot de minecraft-data approximatif → corrigé à la main côté gameplay quand nécessaire.

## ADR-003 Protocole interne + serveur autoritaire
- TCP, trames `u32 longueur + drapeaux + bincode (LZ4 si > 512 o)`, taille max 4 Mio, threads std + crossbeam
  (pas de Tokio : simple, auditable, suffisant pour un LAN de quelques joueurs).
- Solo = serveur intégré dans un thread, mêmes messages via canaux mémoire (aucun contournement d'autorité).
- Mouvement : le client simule (même code `voxel-game::physics`) et envoie sa position ; le serveur valide
  (vitesse, collisions, distance) et corrige par téléportation — modèle vanilla.
- Lumière calculée par le serveur et transmise (chunks + mises à jour de sections).
- Pas d'authentification (LAN) ; ne pas exposer sur Internet. Protocole 754 = P2 séparé.

## ADR-004 Ressources : disposition « resource pack vanilla »
- Le code client utilise les noms et coordonnées UV vanilla (`gui/widgets`, `gui/icons`, `block/stone`...).
- Pack par défaut : textures/sons **originaux générés procéduralement** respectant ces dispositions.
- Import local optionnel d'un JAR 1.16.5 légitime de l'utilisateur vers `.local-assets/` (jamais commité ni
  redistribué) → fidélité visuelle maximale sans changer le code.
- Pas de téléchargement automatique du JAR (règle du pack + droits non confirmés ; hôtes Mojang bloqués ici).

## ADR-005 Sauvegardes : format interne versionné
- `level.json` (seed, temps, règles, version), régions 32x32 chunks `r.X.Z.fcr` (index + chunks LZ4),
  `players/<nom>.json`, écriture atomique temp+rename. Anvil/NBT = P2 (DataVersion 2586).

## ADR-006 Nom et identité
- Nom « Ferrocube », logo original. Aucune marque Mojang dans l'UI.

## ADR-007 Extension : Rhai pour les plugins, data packs de recettes pour les mods (2026-12-02)
- Plugins serveur en Rhai (pur Rust, sans accès disque/réseau par défaut, limites d'opérations et de temps) plutôt que WebAssembly : intégration simple, scripts lisibles, bac à sable suffisant pour un LAN de confiance.
- Mods de contenu limités aux recettes au format data pack 1.16.5 : ajouter blocs/objets changerait le registre dont le hash est vérifié par le protocole (réversible plus tard avec un registre étendu négocié).
- Écritures des plugins via une file appliquée par le serveur, soumises à `plugins/permissions.json`.

## ADR-008 Egg Pterodactyl sur ghcr.io/parkervcp/yolks:debian (2026-12-02)
- `ghcr.io/pterodactyl/yolks:debian` est en Debian 10 (glibc 2.28) : un binaire compilé sous Debian 12 n'y démarre pas (vérifié). Image retenue : parkervcp/yolks:debian (Debian 13, glibc 2.41).

## ADR-009 Shaders, statut réseau, mods Java (2026-12-03)
- Packs de shaders : format propre (pack.json + post-traitement WGSL validé par naga), non compatible OptiFine/Iris (GLSL différé).
- Ping de statut : en-tête magique 0xFFFFFFFE + réponse JSON, indépendant de PROTOCOL_VERSION, pour afficher « Version incompatible ».
- Mods Java (Forge/Fabric, ex. Create) : non exécutables (ils appellent le code Java de Minecraft/Forge, non redistribuable ; runtime 100 % Rust). Alternative : import des ressources/données d'un .jar et portage natif d'un mod choisi.

## ADR-010 Comptes depuis le launcher, site et versions publiées (2026-12-03)
- Pas de compte central (il faudrait un service d'authentification et une base de mots de passe hébergée) : le launcher parle au serveur choisi par une demande « compte » hors partie (en-tête 0xFFFFFFFD + JSON, indépendante de PROTOCOL_VERSION) : créer, vérifier, changer le mot de passe. Réversible : un service central pourra s'ajouter plus tard.
- Mot de passe transmis au jeu par la variable d'environnement FERROCUBE_PASSWORD (pas la ligne de commande, lisible par les autres programmes). Retenu sur disque seulement si le joueur coche la case, en clair dans launcher.json (dit à l'écran) ; sinon oublié à la fermeture.
- Site statique `site/` sans script ni ressource externe, sur le VPS derrière Cloudflare (ferrocube.varelia.fr). Le jeu passe par un nom séparé en « DNS uniquement » (play.ferrocube.varelia.fr) : le proxy Cloudflare ne relaie pas le TCP du jeu.
- Archives de version sans numéro dans le nom, pour que le site pointe vers releases/latest/download. Exécutables non signés (avertissement SmartScreen documenté).

## ADR-011 Noms français, police importée, forteresse, launcher 0.1.2 (2026-12-03)
- Noms d'objets et de blocs en français : table originale `voxel-core/data/noms_fr.tsv` (1077 noms écrits pour Ferrocube, pas le `fr_fr.json` de Mojang), chargée par `include_str!` ; un id absent garde son nom anglais. Réversible : un fichier de langue importé pourra la remplacer plus tard.
- Police 1.16.5 importée : `ascii.png` n'a plus les lettres accentuées (elles sont dans `accented.png`, placées par `default.json`, absent du dossier de Tomy). Les cellules vides de caractères connus reçoivent le glyphe de la police originale mise à l'échelle. Le chargement de `default.json` + `accented.png` reste à faire.
- Forteresse : portage de `StrongholdPieces` (pièces, poids, limites, portes, contenu de `addComponentParts`). Écart gardé : un seul générateur aléatoire pour les blocs de toute la structure (vanilla : un par chunk).
- Spectateur : `noClip` (mouvement sans collision), comme vanilla.
- Launcher : barre latérale au lieu des onglets du haut, icônes en pixel art dessinées par le code (aucune police d'icônes ni image externe), en-têtes tirés de la capture d'accueil originale.
