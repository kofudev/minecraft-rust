# Revue visuelle (étape H) — avant / après

Toutes les images sont de vraies sorties du code (aucune ressource Mojang, dessins originaux).

- Planches de textures : `cargo run -p voxel-assets --example sheet -- <sortie.png> item:diamond_sword block:enchanting_table_top ...`
  (« avant » = même outil compilé sur le commit 27d624c dans un dossier cible séparé).
- Captures en jeu : client Windows réel (GPU, Vulkan), `--render-test --seed 3` avec `FERROCUBE_RENDER_DEMO=1`,
  et une partie créative scriptée (`--quickplay visuel --seed 3 --gamemode creative --script ...`) pour la table.

## Jugé laid et changé

| Élément | Avant | Après |
|---|---|---|
| Épées | lame d'un pixel, garde courte, manche fil de fer (`avant-items.png`) | lame de 3 tons sur 3 px, garde dans le ton sombre du matériau, poignée et pommeau, contour sombre teinté (`apres-items.png`) |
| Pioches, haches, pelles, houes | manche en pointillés diagonaux (pixels qui ne se touchent que par les coins), têtes minuscules | manche plein de 2 px (clair/sombre), tête en arc (pioche), lame large (hache), pelle arrondie, contour |
| Icônes d'armure | silhouettes creuses d'un pixel | pièces pleines (reflet / teinte / ombre / contour), plastron à épaulières, bottes à bout |
| Armure portée | boîtes entièrement recouvertes : casque qui cache tout le visage, bras couverts jusqu'à la main, « bottes » sur toute la jambe | visage dégagé, épaulières courtes, bottes basses (4 px), jambières de la taille aux chevilles, arêtes éclairées / ombrées et rivets (`apres-armures-zoom.png`) |
| Table d'enchantement (bloc) | tissu des côtés hors de la zone visible (le modèle fait 12 px de haut) : côtés en obsidienne nue ; dessus = carré beige | drapé pourpre à franges dorées visible, dessus en tissu bordé d'or avec diamants aux coins (`apres-blocs.png`) |
| Livre de la table | absent | livre 3D flottant (`BookModel` 1.16.5, texture originale) qui monte et descend, s'ouvre et se tourne vers le joueur à moins de 3 blocs, pages qui tournent (`apres-table-livre.png`) |
| Interface de la table | rectangle violet | livre ouvert dessiné sur un halo violet (`apres-table-interface.png`) |

## Revue sans changement (jugé acceptable)

- Mobs (`revue-mobs-nether.png`, `revue-mobs-overworld.png`, `apres-scene-armures.png`) : piglins, hoglin, zoglin,
  strider froid, cube de magma, squelette wither, ghast, sorcière, loup, husk, stray, animaux et monstres de base.
  Formes conformes aux modèles 1.16.5 ; textures simples mais lisibles. Pistes non faites : peau du joueur et bras
  en première personne en aplat de couleur, textures de hoglin/piglin peu détaillées.

## Non vérifié

- Pas de comparaison pixel à pixel avec la version vanilla (aucune installation de référence).
- Reflet d'enchantement sur les objets tenus ou au sol (le reflet existe seulement dans les icônes de l'interface).
