# Matrice de parité Ferrocube vs Java 1.16.5 (revue indépendante `fidelity-reviewer`, 2026-12-02)

Méthode : lecture du code (`crates/`), `cargo test --workspace --no-fail-fast` (target-fid), jeu lancé sous Xvfb/llvmpipe (`--seed 777 --gamemode survival --script`), 10+ captures relues dans `run/fidelity/` (+ `run/ui/` existantes), comparaison à la mémoire de 1.16.5 (pas d'installation vanilla de référence disponible : aucune ligne « visuelle » ne peut être `verified` au sens pixel-à-pixel). Pas de pourcentage global publié : les décomptes ci-dessous sont des lignes de cette matrice (numérateur/dénominateur explicites), pas une couverture de fonctionnalités vanilla.

Statuts : `not-started`, `partial`, `implemented-unverified` (code présent, pas de test/capture prouvant la parité), `verified` (test nommé exécuté ou valeur recoupée avec données vanilla connues), `blocked`.

## Résultats de tests réels (cette revue)
`cargo test --workspace --no-fail-fast` : 10 binaires de tests avec tests, **239 passés, 0 échec, 9 ignorés** (voxel-assets 57, voxel-client 49, voxel-core 12, voxel-game 85, voxel-net 3, voxel-server 5 + intégration 5 + perf ignoré, voxel-world 18 dont 6+ ignorés de mesure — répartition exacte du dernier bloc non relevée). Un run antérieur a vu `integration::oversized_frame_and_bad_hello_disconnect_cleanly` ÉCHOUER (1/5) ; le run suivant l'a passé : **test instable** (probable course sur la déconnexion). Un build intermédiaire a échoué à cause du travail en cours de `crates/voxel-game/src/portal.rs` (autre agent), résolu ensuite.
Limites : les tests prouvent la cohérence interne/valeurs, pas l'identité avec une sortie vanilla (aucune fixture vanilla de chunk/graine).

## Axe 1 — Visuel / UX
| Fonctionnalité | Statut | Preuve | Écarts connus vs vanilla |
|---|---|---|---|
| Ciel jour/crépuscule/nuit, étoiles, soleil/lune | implemented-unverified | `run/fidelity/01,02,03` ; `render/sky.rs` | Crépuscule rouge-violet plausible ; soleil rendu en carré jaune au crépuscule (OK vanilla) ; teintes non mesurées |
| Brouillard distance/Nether/eau | implemented-unverified | `render/env.rs:88`, `render/mod.rs:545` | non comparé numériquement |
| Teintes de biome herbe/feuillage/eau | partial | `registry.rs:1098` (swamp eau=0x617B64 testé en données) ; capture 01 | Capture 01 (marais : nénuphars + lianes) montre eau bleu vif et herbe vert vif : teinte marais **non visible** (probable non appliquée à l'eau/herbe ou biome différent) — à vérifier |
| AO / ombrage de face | implemented-unverified | `render/mesher.rs`, captures | non comparé |
| Lightmap (lumière bloc/ciel) | implemented-unverified | capture 03, 04 | grottes sans lumière = noir total (vanilla : quasi noir aussi, gamma 0) |
| Nuages | implemented-unverified | `sky.rs:316` capture 01 | non mesuré (hauteur 128 ?) |
| Fluides (surface, flux, teinte) | partial | capture 01 ; T032 backlog dit not-started mais `fluid.rs` existe | texture animée/flux non vérifiés |
| Entités (modèles mobs) | partial | `render/entity_models.rs` | 9 mobs seulement |
| Main / objet tenu | partial | capture 01 (bras) | bras sans manche/skin Steve ; objet tenu non vérifié |
| Particules | implemented-unverified | `render/particles.rs` ; EVIDENCE : « non branchées » (ancien) | état actuel non revérifié |
| Météo (pluie/neige) | implemented-unverified | capture 09 (stries de pluie visibles, ciel assombri) | vitesse/ambiance non comparées |
| Écran titre / options / mondes | implemented-unverified | `run/ui/01..11` | panorama/logo originaux (pas d'asset Mojang) : écart voulu |
| HUD (cœurs, faim, barre, XP) | implemented-unverified | captures 01, 03 | barre d'XP vide, positions proches de vanilla ; pas de mesure en px |
| Inventaire joueur | partial | capture 05/10 | **aperçu du joueur = rectangle noir** ; surbrillance fixe de la 5e case de la rangée haute (survol ?) |
| Inventaires créatif/coffre/four/table | implemented-unverified | `run/ui/22,43,44,45,60-62` | onglets créatif non comparés |
| F3 debug | implemented-unverified | `run/ui/34_debug.png` | contenu différent de vanilla |
| Chat | implemented-unverified | captures (messages, fond semi-transparent) | messages de mort en **anglais** (« fell from a high place ») alors que l'UI est en français (capture 09) |
| Échelle GUI / police | partial | `settings.rs:13` `gui_scale` | police bitmap originale (pas la police Mojang) : formes différentes |
| Menu pause | implemented-unverified | capture 06 | — |

## Axe 2 — Registry de données
| Fonctionnalité | Statut | Preuve | Écarts |
|---|---|---|---|
| IDs d'états de blocs 1.16.5 | verified (échantillon) | `voxel-core` tests : 17112 états, stone=1, grass_block=9, oak_stairs=1965 | seuls quelques IDs testés ; pas de comparaison exhaustive à `blocks.json` |
| Items / durabilités | verified (échantillon) | `registry.rs:1049` diamond_pickaxe=1561 | les autres non testés unitairement |
| Biomes + couleurs | verified (échantillon) | `registry.rs:1098` | idem |
| Recettes (craft/four) | partial | `smelting.rs` test `recipes_and_fuels`, `crafting.rs` | couverture des recettes vanilla non chiffrée (pas de décompte vs 1.16.5) |
| Loot tables / structures | partial | `structures/loot.rs` | coffres de mineshaft : « coffres » au lieu de coffres-wagonnets (`mineshaft.rs:3`) |
| Modèles de blocs (17112 états cuits) | implemented-unverified | EVIDENCE T028 | `uvlock` sans rotation UV (`model_bake.rs:4`) ; pas de shrink UV |
| Textures/pack | implemented-unverified | 2336 textures originales générées (EVIDENCE) | textures originales, pas vanilla : écart de style voulu |
| Contenu post-1.16.5 | verified (absence) | grep `deepslate|copper|amethyst|axolotl|azalea|candle|glow_|dripstone|lush|powder_snow|goat|tuff|calcite` : 0 occurrence hors faux positifs (`flush`, `mossy_cobblestone`) | RAS |

## Axe 3 — Comportement
| Fonctionnalité | Statut | Preuve | Écarts |
|---|---|---|---|
| Marche 4,317 / sprint 5,612 / sneak 1,31 m/s | verified | test `walking_speeds_match_vanilla` (`physics.rs:1019`) | valeurs vanilla correctes |
| Gravité 0,08 / drag 0,98 / saut 0,42 / step 0,6 / hitbox 0,6×1,8 / yeux 1,62 (1,27 sneak) | verified | `physics.rs:16-100` recoupé | correct 1.16.5 |
| Casse (temps) | verified | `items.rs:258-264` : main/pierre 150 t, pioche bois 23, diamant 6, hache pierre/bûche 15 | recalculé à la main = vanilla |
| Dégâts armes/armures | verified (échantillon) | `items.rs:283-286` (épée diamant 7, hache fer 9, plastron diamant 8/2) | — |
| Fuel du four | verified | `smelting.rs:141-196` + test `recipes_and_fuels` (charbon 1600, lave 20000, dalle 150, bâton 100) | valeurs recoupées OK |
| Four (cuisson, XP) | implemented-unverified | `smelting.rs` tests | pas de test de toutes recettes |
| Coffre | implemented-unverified | `run/ui/45`, intégration serveur | coffre double non vérifié |
| Table de craft | implemented-unverified | `run/ui/42,43` | — |
| Placement/casse autoritaires | verified | tests intégration serveur (pose A → BlockUpdate B, refus hors portée) ; portées 36/64 (`player.rs:22-24`) = vanilla | — |
| Faim/santé/chute/noyade/mort | implemented-unverified | capture 09 (mort par chute + écran mort) ; `player.rs`, `mob.rs` | chiffres de faim (épuisement) non testés |
| Mobs : 9 types (cochon, vache, mouton, poulet, zombie, squelette, creeper, araignée, enderman) | partial | attributs `mob.rs:83-91` recoupés (PV/vitesse/dégâts/follow) ; `ai/tests.rs` ; spawn caps 70 monstres, /289 (`spawn.rs:48-301`) | 9 types sur ~70 de 1.16.5 ; backlog T035/T036 `in-progress` |
| Fluides (eau 5 t, lave 30 t / 10 Nether, portées) | verified (valeurs) | `fluid.rs:67-79` ; tests `lava_reaction_obsidian_cobble_stone`, `nether_lava_is_faster_and_farther` | backlog T032 encore `not-started` (périmé) |
| Redstone (poussière, torches, répéteur ×2 t, comparateur, plaques, boutons) | implemented-unverified | `redstone.rs`, `redstone.rs:517` délais répéteur = delay×2 | « priorités de ticks ignorées, TNT inerte, pas de note blocks, pas de rail détecteur » (`redstone.rs:8`) ; backlog T044 not-started (périmé) |
| Pistons / distributeurs | implemented-unverified | `redstone/piston.rs`, `dispenser.rs` | déplacement immédiat, pas de bloc 36 (`redstone.rs:8`) |
| Croissance (cultures, arbres) | implemented-unverified | `growth.rs` | pas d'abeilles |
| Explosions | implemented-unverified | `explosion.rs` | TNT inerte |
| Dimensions / portails | partial | générateurs Nether/End (`features/nether.rs`,`end.rs`), `portal.rs` en cours (autre agent) | transfert de joueur entre dimensions non prouvé ; dragon absent |
| Commandes | partial | `commands.rs` : help list seed say me gamemode tp time give weather kill difficulty spawnpoint setworldspawn gamerule op/deop stop | ~15 sur ~60 vanilla ; pas de sélecteurs complets (non vérifié) ; `/give` utilise le nom du joueur (le pseudo `Fid` a été refusé car pseudo quickplay ≠ nom attendu, `Player` OK) |
| Enchantements | partial | `items.rs:129` lit `efficiency` seulement | pas de table d'enchantement ni enclume |
| Potions, XP, villageois, pêche, élevage, avancements | not-started | backlog T046-T048,T052 ; grep : aucun `villager`, `ender_dragon` | — |
| Rails/wagonnets | not-started | T045 | — |
| Audio | implemented-unverified | `audio.rs`, 305 évènements générés | non entendu (Xvfb sans carte son, erreurs ALSA) ; sons originaux synthétisés |

## Axe 4 — Génération
| Fonctionnalité | Statut | Preuve | Écarts |
|---|---|---|---|
| Terrain Overworld, couches de biomes | implemented-unverified | `layers.rs`, `terrain.rs`, `gen.rs` ; EVIDENCE T006 | **identité de graine Java non prouvée** (pas de fixtures) |
| Biomes / surfaces | implemented-unverified | `biome.rs`, `surface.rs` | idem |
| Grottes/ravins (carvers) | implemented-unverified | `carver.rs` ; capture 04/08 | capture : réseau de tunnels très large/ouvert à y=30 (sous (0,0)), rendu noir, vue partielle (chunks non finis ?) — non conclu |
| Minerais | implemented-unverified | `features/ore.rs` | — |
| Arbres / végétation / lacs | implemented-unverified | `features/tree.rs`, `vegetation.rs`, `lake.rs` ; capture 01 (chênes marais + lianes) | « lumière<13 approximée » (`vegetation.rs:96`) |
| Structures : donjons, mineshafts, strongholds, scattered (temples…), fortress | partial | `structures/*` ; T049 in-progress | `mineshaft.rs:3` écarts ; stronghold approx. `findBiomeHorizontal` ; **absents** : villages, bastions, avant-postes, monuments, manoir, épaves, ruines océaniques, trésors |
| Nether / End (terrain) | implemented-unverified | `features/nether.rs`, `end.rs` | non visité |
| Lumière ciel/bloc | verified (cohérence) | tests `voxel-world` light (T031) | pas de comparaison vanilla |
| Perf génération | partial | 4,5 ms/chunk release (agent, EVIDENCE) | machine partagée |

## Axe 5 — Format de sauvegarde
| Fonctionnalité | Statut | Preuve | Écarts |
|---|---|---|---|
| Save/load interne (régions) | verified | tests `voxel-server` (région corrompue gérée, redémarrage = bloc) | format propre, non Anvil |
| Anvil / NBT / level.dat / playerdata vanilla | not-started | T050 | monde non ouvrable par vanilla |
| Objets au sol / entités persistés | implemented-unverified | « en cours » (EVIDENCE) | non revérifié |

## Axe 6 — Réseau vanilla
| Fonctionnalité | Statut | Preuve | Écarts |
|---|---|---|---|
| Protocole interne (TCP, trames compressées, handshake) | verified | tests `voxel-net` (3), intégration serveur (5) | **n'est pas le protocole 754** |
| Compat. client/serveur vanilla 754 | not-started | T051 | incompatible |
| Sécurité réseau (trames hostiles) | partial | test `oversized_frame_and_bad_hello_disconnect_cleanly` (**instable : 1 échec observé**) ; T026 not-started | pas de fuzz |

## Décompte des lignes de cette matrice (dénominateur = lignes ci-dessus, 64 lignes ; statut principal, les mentions « (échantillon/valeurs/cohérence) » comptées avec `verified`)
`verified` 14/64 ; `partial` 15/64 ; `implemented-unverified` 31/64 ; `not-started` 4/64 ; `blocked` 0/64 (comptage awk du premier mot de la colonne statut ; certaines lignes `not-started` regroupent plusieurs fonctionnalités). Ces ratios portent sur des lignes de matrice, pas sur le contenu vanilla. Le `backlog.csv` est en retard sur le code : T032, T044 (not-started) ont du code et des tests, T029/T041 à réévaluer.

## Fonctionnalités 1.16.5 importantes absentes
Villages et villageois/commerce, bastions/forteresses de piglins et piglins, monuments/guardians, manoirs/pillagers, épaves, ruines, trésors enterrés, enchantement/enclume/potions/alchimie, dragon de l'End et portails End, wither, pêche, élevage, abeilles/nids, loups/chevaux/chats/renards/etc., noyés/phantoms/slimes/blazes/ghasts, rails/wagonnets, blocs de notes, TNT actif, avancements, commandes avancées/sélecteurs, protocole 754, Anvil.

## Valeurs numériques
Aucune valeur incorrecte trouvée dans l'échantillon (vitesses, saut, gravité, durabilité diamant, temps de casse, fuels, tick fluides, délai répéteur, attributs de 9 mobs, spawn cap 70, portées 36/64). Niveau de certitude : élevé (mémoire de 1.16.5 + calculs). Non vérifiés : `render_distance` défaut 8 (vanilla 12 ; `settings.rs:43`, réglage utilisateur, pas une erreur), `view_distance` serveur 10 (vanilla serveur dédié 10 : OK).

## Correctifs du chef après revue (2026-12-02)
- Écart n°1 « teinte des marais non visible » : **faux positif**. La capture 01 est prise à la frontière plaines/marais
  (biome stocké vérifié par sonde : spawn graine 777 = plaines, marais à partir du chunk z ≤ -5). Capture au cœur du marais
  (`docs/screenshots/2026-12-02_swamp_tint.png`, /tp 232 75 -104) : eau 0x617B64 trouble et nénuphars sombres conformes.
- Écart n°3 « messages de mort en anglais » : traduits en français (textes originaux, pas les chaînes fr_fr de Mojang).
- Écart « pseudo du quickplay » : le pseudo vient de `--username` / des options (défaut « Player »), `--quickplay` ne nomme que le monde. Comportement voulu, documenté dans le README.
