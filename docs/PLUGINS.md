# Plugins et mods de serveur

Ferrocube propose deux façons d'étendre un serveur, sans recompiler le jeu :

- les **plugins** : des scripts [Rhai](https://rhai.rs) (`plugins/*.rhai`) qui réagissent aux événements (connexion, tchat, blocs…) et ajoutent des commandes ;
- les **mods de données** : des recettes au format *data pack* de Minecraft Java 1.16.5 (`mods/<nom>/data/<espace>/recipes/*.json`).

Les deux fonctionnent sur le serveur dédié (`ferrocube-server`) et sur le solo (serveur intégré). Le client n'a rien à installer : tout s'exécute sur le serveur.

## Où placer les fichiers

| Serveur | Plugins | Mods |
|---|---|---|
| Dédié | `plugins/` à côté de `server.properties` | `mods/` à côté de `server.properties` |
| Solo | `plugins/` dans le dossier du monde (`saves/<monde>/plugins/`) | `saves/<monde>/mods/` |

Les dossiers ne sont pas créés automatiquement : créez-les. Les exemples du dépôt sont dans `examples/server/` :

```text
examples/server/
├── plugins/
│   ├── exemple-bienvenue.rhai   message de bienvenue, /spawninfo, filtre de mots du tchat
│   └── permissions.json         accorde « world.read » à l'exemple
└── mods/
    └── exemple-recettes/data/exemple/recipes/
        ├── selle.json           selle (cuir, ficelle, fer)
        ├── toile_araignee.json  toile d'araignée (5 ficelles)
        └── cuir_fume.json       chair putréfiée -> cuir (fumoir)
```

Pour les essayer sur un serveur dédié (PowerShell, depuis la racine du dépôt, `C:\serveur` étant le dossier du serveur) :

```powershell
Copy-Item -Recurse examples\server\plugins C:\serveur\plugins
Copy-Item -Recurse examples\server\mods C:\serveur\mods
```

Sous Linux : `cp -r examples/server/plugins examples/server/mods /chemin/du/serveur/`. Redémarrez le serveur (ou tapez `plugins reload` dans la console pour les plugins ; les mods ne sont lus qu'au démarrage).

## Écrire son premier plugin

### 1. Le fichier

Créez `plugins/salut.rhai`. Le nom du fichier (sans `.rhai`) est le nom du plugin : lettres, chiffres, `_`, `-`, `.` (64 caractères au plus).

```rhai
fn on_join(player) {
    send_message(player.name, "Salut " + player.name + " !");
}
```

Tapez `plugins reload` dans la console du serveur (ou `/plugins reload` en jeu si vous êtes opérateur). La console affiche `Plugin « salut » chargé (permissions : messages et commandes)`. Connectez-vous : le message apparaît.

### 2. Une commande

Les commandes s'enregistrent **au chargement**, dans le code de haut niveau ou dans une fonction `init()` :

```rhai
fn init() {
    // register_command(nom, fonction, réservée_aux_ops, description)
    register_command("ping", "ping", false, "Répond pong");
}

// Une fonction de commande reçoit le joueur et le tableau des mots qui suivent.
fn ping(player, args) {
    if args.len() > 0 {
        `pong ${args[0]}, ${player.name}`   // la valeur renvoyée est affichée à l'expéditeur
    } else {
        "pong"
    }
}
```

`/ping` est maintenant proposé par la complétion Tab. Une fonction de commande peut renvoyer une chaîne (une ligne), un tableau de chaînes (plusieurs lignes) ou rien.

### 3. Annuler un événement

Les événements annulables s'arrêtent quand un gestionnaire renvoie `false` :

```rhai
fn on_chat(player, message) {
    if message.contains("pub") {
        send_message(player.name, "Pas de publicité ici.");
        return false;               // le message n'est pas diffusé
    }
    message.to_upper()              // une chaîne REMPLACE le message (tchat uniquement)
}
```

### 4. Garder un état

Les fonctions Rhai ne voient pas les variables de haut niveau. Chaque plugin dispose d'une table `this`, conservée entre les appels (perdue au rechargement, jamais sauvegardée sur disque) :

```rhai
fn init() { this.connexions = 0; }
fn on_join(player) { this.connexions += 1; log("connexions : " + this.connexions); }
```

### 5. Demander des permissions

Par défaut un plugin peut seulement envoyer des messages, écrire dans le journal et enregistrer des commandes. Pour lire le monde, le modifier ou agir sur les joueurs, l'**administrateur** l'accorde dans `plugins/permissions.json` :

```json
{
  "salut": ["world.read"],
  "outils": ["world.read", "world.write", "players.modify"]
}
```

Puis `plugins reload`. Un appel sans la permission échoue avec une erreur claire (`permission refusée : « world.write » non accordée…`), visible dans la console et, pour une commande, chez le joueur.

## Événements

Définissez dans le script les fonctions qui vous intéressent (nom ET nombre de paramètres exacts). Les plugins sont appelés dans l'ordre alphabétique de leur nom ; dès qu'un plugin annule, les suivants ne sont pas appelés.

| Fonction | Quand | Annulable |
|---|---|---|
| `on_join(player)` | un joueur vient de se connecter | non |
| `on_quit(player, raison)` | un joueur vient de partir | non |
| `on_chat(player, message)` | message de tchat (hors commande) | `false` annule ; une chaîne remplace le texte |
| `on_command(player, ligne)` | un joueur tape une commande (`ligne` sans `/`) | `false` annule la commande |
| `on_block_break(player, bloc, x, y, z)` | un joueur va casser un bloc | `false` annule (le bloc est rétabli) |
| `on_block_place(player, bloc, x, y, z)` | un joueur va poser un bloc | `false` annule (bloc et objet rétablis) |
| `on_death(player, message)` | un joueur vient de mourir | non |

- `player` est une table : `name`, `x`, `y`, `z` (nombres à virgule), `health`, `dimension` (`"overworld"`, `"the_nether"`, `"the_end"`), `mode` (`"survival"`…), `op` (booléen), `console` (vrai pour la console).
- `bloc` est l'état complet, par exemple `"minecraft:stone"` ou `"minecraft:oak_stairs[facing=north,half=bottom,shape=straight,waterlogged=false]"`.
- `on_block_break` / `on_block_place` couvrent la casse et la pose de blocs par les joueurs. Les seaux, le briquet, la houe, la poudre d'os et l'extinction d'un feu ne passent pas par ces événements.
- `on_command` ne concerne que les joueurs (pas la console).
- Une erreur dans un gestionnaire est journalisée et n'annule rien.

## API

Les fonctions marquées *file* n'agissent pas immédiatement : l'action est mise en file et appliquée par le serveur juste après l'appel (dans le même tick). Les arguments sont validés à l'appel ; une valeur invalide lève une erreur.

| Fonction | Permission | Effet |
|---|---|---|
| `log(texte)` | aucune | écrit dans le journal du serveur (`print` aussi) |
| `send_message(nom, texte)` | aucune | *file* : message à un joueur (`"Server"` : console) |
| `broadcast(texte)` | aucune | *file* : message à tous |
| `register_command(nom, fonction)` | aucune | commande `/nom` → `fonction(player, args)` (au chargement seulement) |
| `register_command(nom, fonction, op)` | aucune | idem ; `op = true` : réservée aux opérateurs |
| `register_command(nom, fonction, op, description)` | aucune | idem avec description |
| `has_permission(p)` | aucune | `true` si la permission est accordée |
| `players()` | `world.read` | tableau des joueurs connectés (tables `player`) |
| `player(nom)` | `world.read` | table du joueur, ou `()` s'il n'est pas connecté |
| `get_block(dimension, x, y, z)` | `world.read` | état du bloc, ou `()` si le chunk n'est pas chargé |
| `get_block(x, y, z)` | `world.read` | idem dans l'Overworld |
| `set_block(dimension, x, y, z, bloc)` | `world.write` | *file* : pose `bloc` (`"minecraft:stone"`, propriétés `[...]` permises) ; ignoré si le chunk n'est pas chargé |
| `set_block(x, y, z, bloc)` | `world.write` | idem dans l'Overworld |
| `give(nom, objet, quantité)` | `players.modify` | *file* : donne `1..=640` objets (le surplus tombe au sol) |
| `teleport(nom, x, y, z)` | `players.modify` | *file* : téléporte dans la dimension actuelle du joueur |

Les coordonnées acceptent entiers ou nombres à virgule. Les noms d'objets et de blocs sont ceux du registre 1.16.5 (`minecraft:` facultatif).

Commandes : un plugin ne peut pas remplacer une commande intégrée ni une commande déjà enregistrée par un autre plugin (32 commandes au plus par plugin, noms `[a-z0-9_-]`). Une commande réservée aux opérateurs est « inconnue » pour les autres joueurs, comme en vanilla.

## Administration et rechargement

- `plugins` (ou `plugins list`) : plugins actifs, permissions, commandes, plugins refusés ou désactivés et la raison.
- `plugins reload` : relit `permissions.json` et tous les scripts. L'état `this` et les commandes sont remis à zéro.

Ces commandes sont réservées à la console et aux opérateurs. Au rechargement comme au démarrage, un plugin invalide (erreur de compilation, erreur dans le code de haut niveau ou dans `init()`, nom de fichier invalide, script de plus de 256 Kio) est **refusé avec un message** ; ses commandes et ses actions de chargement sont annulées, et les autres plugins se chargent normalement.

## Bac à sable et limites

Les scripts s'exécutent dans le thread du serveur, avec des limites strictes :

- **Aucun accès disque ni réseau** : Rhai ne fournit aucune fonction de fichier ou de réseau ; `import` et `eval` sont désactivés et aucun module n'est chargeable.
- **Durée** : 25 ms par appel d'événement ou de commande, 250 ms pour le chargement. Un `loop {}` est interrompu à la limite sans figer le serveur. Après 3 dépassements consécutifs, le plugin est **désactivé** jusqu'au prochain `plugins reload`.
- **Opérations** : 2 000 000 par appel ; profondeur d'appel 32 ; profondeur d'expression 64.
- **Tailles** : chaînes 16 Kio, tableaux 4096 éléments, tables 1024 clés ; 256 actions en file par appel ; messages tronqués à 1024 caractères.
- **Nombre** : 64 plugins au plus.
- Lecture du monde : pendant `on_block_break` / `on_block_place`, seule la dimension de l'événement est lisible ; ailleurs, les trois dimensions le sont (chunks chargés uniquement).

Les plugins restent du code exécuté par votre serveur : n'installez que des scripts dont vous comprenez le contenu, et n'accordez que les permissions nécessaires.

## Mods de données (recettes)

Chaque sous-dossier de `mods/` est un mod. Ferrocube lit `mods/<nom>/data/<espace>/recipes/**/*.json` au démarrage du serveur (noms de dossiers et de fichiers en `[a-z0-9_.-]`).

Types de recette pris en charge, au format vanilla 1.16.5 :

```json
{
  "type": "minecraft:crafting_shaped",
  "pattern": ["LLL", "LSL", "I I"],
  "key": {
    "L": { "item": "minecraft:leather" },
    "S": { "item": "minecraft:string" },
    "I": { "item": "minecraft:iron_ingot" }
  },
  "result": { "item": "minecraft:saddle", "count": 1 }
}
```

- `minecraft:crafting_shaped` (motif 1×1 à 3×3, aussi accepté en miroir comme en vanilla) ;
- `minecraft:crafting_shapeless` (`"ingredients"`, 1 à 9) ;
- `minecraft:smelting` (four), `minecraft:blasting` (haut-fourneau), `minecraft:smoking` (fumoir) : `"ingredient"`, `"result"` (chaîne), `"experience"`. `"cookingtime"` est ignoré (durée vanilla du four).

Un ingrédient est `{"item": "..."}` ou une liste de tels objets (`[{"item": "a"}, {"item": "b"}]` : l'un ou l'autre).

**Limites importantes :**

- **Aucun nouveau bloc ni nouvel objet.** Le registre de blocs et d'objets est celui de 1.16.5 et son empreinte est vérifiée par le protocole à la connexion : un mod ne peut utiliser que des objets existants. Un objet inconnu ou d'un autre espace de noms que `minecraft` est refusé.
- Les **tags** (`{"tag": "minecraft:planks"}`) ne sont pas pris en charge : listez les objets.
- Non pris en charge : `campfire_cooking`, `stonecutting`, `smithing`, `crafting_special_*`.
- Les recettes vanilla restent prioritaires : une recette de mod masquée par une recette vanilla (même grille ou même entrée de cuisson) est refusée. Une recette vanilla ne peut pas être remplacée ou supprimée.
- Une recette invalide est refusée avec un avertissement dans le journal (`mods : recette exemple:x (mon-mod) refusée : …`) ; les autres se chargent.
- Bornes : 64 mods, 4096 fichiers de recette, 64 Kio par fichier, 4 niveaux de sous-dossiers ; liens symboliques ignorés.
- Les mods ne sont lus qu'au démarrage (pas de rechargement à chaud). En solo, ce sont ceux du monde ouvert.
