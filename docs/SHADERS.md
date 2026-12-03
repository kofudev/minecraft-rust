# Packs de shaders Ferrocube

Ferrocube accepte des **packs de shaders de post-traitement** écrits en **WGSL**. Ils s'appliquent à
l'image du monde (ciel, terrain, eau, entités, particules, nuages) avant l'interface. La main en
première personne et l'interface ne sont pas modifiées.

> **Les packs OptiFine / Iris ne sont PAS compatibles.** Ils sont écrits en GLSL pour le pipeline
> différé d'OptiFine (gbuffers, shadow, composite, `shaders.properties`, uniformes OptiFine). Ferrocube
> a son propre format, décrit ici : WGSL, passes plein écran uniquement, entrées listées plus bas.
> Copier un pack OptiFine dans `shaderpacks/` n'aura aucun effet (pas de `pack.json`) ou sera refusé.

## Utilisation

- Options > Paramètres vidéo > **Packs de shaders...**
  - **Aucun** : rendu d'origine. Aucune texture ni passe supplémentaire n'existe alors (coût nul).
  - Cliquer un pack l'active ; le choix est enregistré dans `options.json` (`shader_pack`,
    réglages dans `shader_params`).
  - Les **curseurs** du pack actif apparaissent sous la liste (réglages déclarés dans `pack.json`).
  - **Recharger** : relit le dossier et recompile le pack actif (rechargement à chaud).
  - **Ouvrir le dossier** : ouvre `shaderpacks/` dans l'explorateur.
- **F3+T** recharge les ressources *et* le pack de shaders actif ; le résultat (ou l'erreur) s'affiche
  dans le tchat.
- Un pack invalide (JSON, WGSL, validation naga ou wgpu) est **refusé sans planter** : le jeu revient
  au rendu d'origine et le message (`fichier.wgsl:ligne:colonne : erreur`) s'affiche dans l'écran des
  packs et dans le journal.

Dossier : `<dossier du jeu>/shaderpacks/` (Windows : `%APPDATA%\.ferrocube\shaderpacks`). Trois packs
d'exemple (`couleurs-riches`, `brume-rayons`, `halo-onde`) y sont copiés au lancement s'ils sont
absents ; leurs sources sont dans `assets/shaderpacks/` du dépôt.

Pour les captures et mesures : `FERROCUBE_SHADERPACK=<id>` (ou `aucun`) force un pack sans toucher aux
options.

## Format d'un pack

Un pack est un **dossier** (`shaderpacks/<id>/`, l'id est le nom du dossier) contenant :

```
mon-pack/
  pack.json
  passe1.wgsl
  passe2.wgsl
```

Les archives `.zip` ne sont pas lues : décompressez le pack dans un dossier.

### `pack.json`

```json
{
  "name": "Mon pack",
  "description": "Ce que fait le pack (400 caractères max.).",
  "author": "Moi",
  "passes": [
    { "shader": "flou.wgsl", "entry": "fs_main", "scale": 0.5 },
    { "shader": "final.wgsl" }
  ],
  "params": [
    { "id": "force", "label": "Force", "min": 0.0, "max": 2.0, "default": 1.0, "step": 0.05 }
  ]
}
```

| Champ | Règle |
|---|---|
| `name` | 1 à 64 caractères. |
| `passes` | 1 à 8 passes exécutées dans l'ordre. |
| `passes[].shader` | nom de fichier simple `.wgsl` du dossier (pas de `/`, `\`, `..`), 256 Kio max. |
| `passes[].entry` | point d'entrée `@fragment` (défaut `fs_main`). |
| `passes[].scale` | échelle de résolution de la sortie, 0.1 à 1 (défaut 1). **La dernière passe doit valoir 1** : elle écrit l'image finale. |
| `params` | 16 au plus. `id` en `[a-z0-9_]` (32 car. max.), `label` 1 à 40 car., `min < max`, `default` dans `[min, max]`, `step ≥ 0` (0 = continu). |

### Chaînage des passes

- La passe 1 lit la scène ; chaque passe suivante lit la sortie de la précédente (`fc_input`) et
  peut toujours relire la scène d'origine (`fc_scene`) et la profondeur (`fc_depth`).
- Les sorties intermédiaires sont des textures `Rgba16Float` (valeurs > 1 permises), alternées en
  ping-pong par échelle ; la dernière passe écrit dans l'image finale (8 bits, bornée à 0..1).

## Entrées disponibles (prélude)

Le moteur **ajoute après votre code** un prélude WGSL. N'écrivez pas de `@group/@binding` vous-même ;
les noms `fc`, `fc_*`, `FcFrame`, `FcVertex` et `param_*` sont réservés. Les numéros de ligne des
erreurs correspondent à votre fichier.

Ressources :

| Nom | Type | Contenu |
|---|---|---|
| `fc_scene` | `texture_2d<f32>` | image du monde (sans main ni interface) |
| `fc_input` | `texture_2d<f32>` | sortie de la passe précédente (= scène pour la passe 1) |
| `fc_depth` | `texture_depth_2d` | profondeur reverse-Z (1 = plan proche, **0 = ciel/infini**) |
| `fc_linear`, `fc_nearest` | `sampler` | filtrage linéaire / au plus proche, bords bornés |
| `fc` | `FcFrame` (uniforme) | voir ci-dessous |

`FcFrame` :

| Champ | Contenu |
|---|---|
| `resolution` | sortie de cette passe : largeur, hauteur, 1/largeur, 1/hauteur |
| `scene_size` | scène plein écran : largeur, hauteur, 1/largeur, 1/hauteur |
| `time` | secondes (20 ticks/s), n° d'image, heure du jour 0..1 (0 = 6 h, 0.25 = midi), phase de lune 0..7 |
| `camera_pos` | position monde de l'œil (xyz) ; `w` = 1 sous l'eau |
| `camera_dir` | direction de vue (xyz) ; `w` = 1 dans la lave |
| `sun_dir` | direction du soleil (xyz, même calcul que le ciel) ; `w` = angle céleste 0..1 |
| `world` | pluie 0..1, orage 0..1, dimension (0 Overworld, 1 Nether, 2 End), luminosité du soleil |
| `fog_color`, `sky_color` | couleurs du brouillard et du ciel vanilla de l'image |
| `fog` | brouillard vanilla : début, fin, mode (0 linéaire, 1 exp2), densité |
| `view_proj`, `inv_view_proj` | matrices **relatives à l'œil** (rotation + projection reverse-Z infinie) |
| `params` | valeurs des paramètres (utilisez `param_<id>()`) |

Fonctions utilitaires : `fc_scene_color(uv)`, `fc_input_color(uv)` (échantillonnage niveau 0, utilisable
partout), `fc_depth_at(uv)`, `fc_is_sky(uv)`, `fc_view_pos(uv)` (position relative à l'œil),
`fc_world_pos(uv)`, `fc_distance(uv)` (1e6 pour le ciel), `fc_view_dir(uv)`, `fc_project_dir(dir)`
(direction -> `uv` écran, `z > 0` si devant), `fc_luma(rgb)`, `fc_time()`, `fc_day_time()`,
`fc_rain()`, `fc_thunder()`, `fc_dimension()`, `fc_sun_brightness()`, `fc_underwater()`,
`fc_in_lava()`, `fc_param(i)` et `param_<id>()` pour chaque paramètre déclaré.

Le sommet plein écran (`fc_vs`) est fourni ; votre fragment reçoit `FcVertex` (`uv` de 0,0 en haut à
gauche à 1,1 en bas à droite) et renvoie `@location(0) vec4<f32>`.

Conseil : utilisez `textureSampleLevel` / les fonctions `fc_*_color` plutôt que `textureSample` dans
des branches ou des boucles (la validation d'uniformité de WGSL refuserait le shader).

## Écrire son premier pack

1. Créez `shaderpacks/sepia/pack.json` :

```json
{
  "name": "Sépia",
  "description": "Image ancienne.",
  "passes": [ { "shader": "sepia.wgsl" } ],
  "params": [ { "id": "amount", "label": "Intensité", "min": 0, "max": 1, "default": 0.8, "step": 0.05 } ]
}
```

2. Créez `shaderpacks/sepia/sepia.wgsl` :

```wgsl
@fragment
fn fs_main(in: FcVertex) -> @location(0) vec4<f32> {
    let c = fc_scene_color(in.uv).rgb;
    let l = fc_luma(c);
    let sepia = vec3<f32>(l * 1.07, l * 0.74, l * 0.43);
    return vec4<f32>(mix(c, sepia, param_amount()), 1.0);
}
```

3. En jeu : Options > Paramètres vidéo > Packs de shaders... > **Recharger**, puis cliquez « Sépia ».
   Modifiez le `.wgsl`, sauvegardez, appuyez sur **F3+T** : le changement est visible tout de suite.
   Une faute de frappe (`fc_lumaa` au lieu de `fc_luma`) affiche le message ci-dessous et le jeu
   continue avec le rendu d'origine (exemple vérifié en jeu le 2026-12-03) :

   ```text
   Pack « sepia » refusé : sepia.wgsl:4:13 : no definition in scope for identifier: `fc_lumaa`
   ```

## Packs d'exemple

| Pack | Passes | Effet |
|---|---|---|
| `couleurs-riches` | 1 | courbe filmique, contraste, saturation, virage chaud/froid |
| `brume-rayons` | 2 (rayons à 1/2 rés.) | brume de hauteur éclairée côté soleil, rayons crépusculaires à l'écran (Overworld) |
| `halo-onde` | 4 (extraction 1/2 rés., 2 flous 1/4 rés.) | halo lumineux (bloom), vignette, ondulation sous l'eau |

Captures réelles (client Windows, Vulkan, `--render-test --seed 3`, 1280x720), avant -> après :

| Scène | Avant | Après |
|---|---|---|
| Démo (`FERROCUBE_RENDER_DEMO=1`) | `shader-avant-demo.png` | `shader-couleurs-riches.png` |
| Coucher de soleil (`FERROCUBE_RENDER_TIME=12300`, `--camera 0.5,80,0.5,90,-8`) | `shader-avant-coucher.png` | `shader-brume-rayons-coucher.png`, `shader-couleurs-riches-coucher.png`, `shader-halo-onde-coucher.png` |
| Sous l'eau (`FERROCUBE_RENDER_UNDERWATER=1`) | `shader-avant-eau.png` | `shader-halo-onde-eau.png` |
| Écran Options > Packs de shaders | | `shader-ecran-packs.png` |

Exemple : `FERROCUBE_SHADERPACK=brume-rayons FERROCUBE_RENDER_TIME=12300 ferrocube --render-test --seed 3 --camera 0.5,80,0.5,90,-8 --screenshot x.png --screenshot-frame 600`.

## Performance mesurée

Sans pack actif, le rendu est identique à avant : aucune texture intermédiaire, aucune passe, aucun
uniforme envoyé (la chaîne n'existe pas).

Mesure du coût GPU de la chaîne seule : `FERROCUBE_SHADERPACK_BENCH=1` exécute 200 fois la chaîne
toutes les 300 images (GPU vidé avant et après) et journalise le temps par image. Scène de démo
(`FERROCUBE_RENDER_DEMO=1 ferrocube --render-test --seed 3`), build release, NVIDIA GeForce RTX 3050
Laptop (Vulkan), VSync désactivée, 2026-12-03, 5 mesures par cas :

| Pack | 1280x720 | 1920x1080 |
|---|---|---|
| aucun | 0 (pas de passe) | 0 (pas de passe) |
| `couleurs-riches` | 0,086 ms | 0,161 ms |
| `brume-rayons` | 0,133 ms | 0,212 ms |
| `halo-onde` | 0,296 ms | 0,345 ms |

Image complète (médiane du temps mural, même scène) : sans pack 1,44 ms (~690 i/s) à 1280x720 et
2,09 ms (~480 i/s) à 1920x1080. Les temps muraux varient beaucoup d'une exécution à l'autre sur ce PC
(autres compilations en parallèle : de 130 à 330 i/s pour la même configuration), c'est pourquoi le
coût est mesuré isolément ci-dessus. Le mode `--render-test` n'est plus plafonné à 60 i/s (il suit
`max_fps`, comme en partie) pour permettre ces mesures.

## Sécurité et limites

- Le WGSL est validé par naga (analyse + validation) avant toute création GPU, puis la création des
  pipelines est encadrée par des portées d'erreur wgpu : un pack invalide ne fait jamais planter le jeu.
- Tailles bornées (`pack.json` 64 Kio, shader 256 Kio, 8 passes, 16 paramètres, 64 packs listés) ;
  noms de fichiers restreints au dossier du pack.
- Un shader valide mais très lent (boucle énorme) peut faire chuter les images/s ou déclencher une
  réinitialisation du pilote : il n'y a pas de limite de temps GPU. Revenez à « Aucun ».
- Pas d'accès aux gbuffers (normales, matériaux), aux ombres ni à la géométrie : uniquement du
  post-traitement écran à partir de la couleur et de la profondeur.
- La profondeur de l'eau translucide masque celle du fond ; nuages et particules n'écrivent pas de
  profondeur (ils comptent comme « ciel » ou comme la surface derrière eux).
