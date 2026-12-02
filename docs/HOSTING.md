# Héberger un serveur Ferrocube

Le serveur dédié s'appelle `ferrocube-server`. Il n'a besoin ni de GPU ni de ressources Mojang. Il parle le
**protocole interne de Ferrocube** : on s'y connecte avec le client Ferrocube (`ferrocube --connect ...` ou le menu
Multijoueur), **pas** avec le Minecraft officiel.

> Sécurité : il n'y a **pas d'authentification** (pas de compte Mojang). N'importe qui connaissant l'adresse peut
> rejoindre avec le pseudo de son choix, y compris celui d'un opérateur absent. Ne l'ouvrez qu'à des joueurs de
> confiance ; préférez un VPN de jeu (Tailscale, ZeroTier, Radmin VPN…) à une ouverture de port publique.

## 1. Sur votre PC (le plus simple)

```bash
cargo build --release -p voxel-server
```

```bash
./target/release/ferrocube-server --dir serveur
```

Au premier lancement, `serveur/server.properties` et `serveur/ops.json` sont créés. Réglages utiles :

| Clé | Défaut | Rôle |
|---|---|---|
| `bind` | `127.0.0.1` | `0.0.0.0` pour accepter le réseau local / Internet |
| `server-port` | `25575` | port TCP |
| `level-name` | `world` | dossier du monde |
| `level-seed` | (vide) | graine (texte ou nombre) |
| `gamemode` / `difficulty` | `survival` / `normal` | mode et difficulté par défaut |
| `view-distance` | `10` | distance de vue maximale (chunks) |
| `max-players` | `20` | joueurs simultanés |
| `motd` | `Un serveur Ferrocube` | message |
| `require-password` | `true` | comptes : chaque pseudo choisit un mot de passe à sa première connexion (`accounts.json`, haché Argon2id) |

Console du serveur : `op <pseudo>`, `deop <pseudo>`, `list`, `say <message>`, `save-all`, `stop` (sauvegarde puis arrêt),
`account reset <pseudo>` (mot de passe oublié : le joueur en choisira un nouveau), `account count`.

### Comptes et skins

- **Comptes** : avec `require-password=true` (défaut du serveur dédié), le client demande un mot de passe à la connexion.
  La première fois, ce mot de passe **crée** le compte du pseudo sur ce serveur ; ensuite il doit correspondre. Le serveur
  ne garde qu'un hachage Argon2id dans `accounts.json`. Il n'y a pas de compte central (pas de compte Mojang) et le mot de
  passe circule **en clair** : ne pas réutiliser un mot de passe important, préférer un VPN.
- **Skins** : chaque joueur place un PNG **64x64** (format moderne, 32 Kio au plus) nommé `skin.png` dans le dossier du
  jeu (`%APPDATA%\.ferrocube` sous Windows, ou le dossier donné par `--game-dir`). Il est envoyé au serveur à la
  connexion et les autres joueurs le voient. Sans fichier : skin par défaut.

### Jouer à plusieurs

- **Même réseau local** : mettre `bind=0.0.0.0`, autoriser le port 25575/TCP dans le pare-feu (Windows : « Pare-feu
  Windows Defender → Règles de trafic entrant → Nouvelle règle → Port TCP 25575 »), puis les amis se connectent à
  `IP_LOCALE_DU_PC:25575` (ex. `192.168.1.20:25575`, voir `ipconfig` / `ip a`).
- **Par Internet, avec un VPN de jeu (recommandé)** : installer Tailscale (ou ZeroTier, Radmin VPN) chez tout le monde,
  `bind=0.0.0.0`, et se connecter à l'adresse VPN du PC hôte. Rien à ouvrir sur la box.
- **Par Internet, en ouvrant un port** : redirection du port TCP 25575 de la box vers le PC hôte (interface de la box,
  « NAT / PAT » ou « Redirection de ports »), puis connexion à `IP_PUBLIQUE:25575`. À éviter sans besoin (pas d'auth).
- **Solo ouvert au LAN** : dans le jeu, **Échap → Ouvrir au LAN** publie le monde solo en cours sur le réseau local.

## 2. Docker

```bash
docker build -f deploy/docker/Dockerfile -t ferrocube-server .
```

```bash
docker run -d --name ferrocube -p 25575:25575 -v ferrocube-data:/data ferrocube-server
```

Le monde, `server.properties`, `ops.json` et les dossiers `plugins/` et `mods/` sont dans le volume `ferrocube-data`.
Arrêt propre : `docker stop ferrocube` (le serveur intercepte SIGTERM : sauvegarde puis arrêt). Opérateurs au
démarrage : ajouter `--ops Alice,Bob` à la fin de `docker run ... ferrocube-server`. Sur une machine à peu de mémoire,
limiter la compilation : `docker build --build-arg JOBS=2 ...`.

## 3. Pterodactyl (« egg »)

Il n'existe pas d'egg officiel (Ferrocube est un jeu indépendant) : le dépôt en fournit un,
[`deploy/pterodactyl/egg-ferrocube.json`](../deploy/pterodactyl/egg-ferrocube.json).

1. Panel admin → **Nests → Import Egg** → choisir `egg-ferrocube.json`. Image d'exécution :
   `ghcr.io/parkervcp/yolks:debian` (Debian 13, glibc 2.41). L'image `ghcr.io/pterodactyl/yolks:debian` (Debian 10,
   glibc 2.28) ne convient **pas** : un binaire compilé sous Debian 12 n'y démarre pas (vérifié). Un binaire fourni par
   **URL du binaire** doit être compilé contre une glibc ≤ 2.41 (par exemple avec l'image Docker de ce dépôt).
2. Créer un serveur avec cet egg, allouer un port (il est écrit automatiquement dans `server-port`, avec `bind=0.0.0.0`).
3. Variables : soit **URL du binaire** (lien direct vers un `ferrocube-server` Linux x86_64 que vous avez compilé),
   soit compilation depuis **Dépôt Git** + **Branche** ; si le dépôt est privé, renseigner **Jeton GitHub** (jeton en
   lecture seule ; il reste dans le panel). Mode, difficulté, graine, nom du monde, joueurs max, distance de vue,
   MOTD et **Opérateurs** (pseudos séparés par des virgules, ajoutés à `ops.json` à chaque démarrage, jamais retirés)
   sont modifiables.
4. Démarrer : le panel attend le message « Serveur prêt », la commande d'arrêt est `stop` (sauvegarde puis arrêt ;
   le bouton « Kill » du panel, lui, coupe sans sauvegarder). Le monde est dans le dossier du serveur (`/home/container`),
   conservé entre les redémarrages et les réinstallations.
5. Plugins et mods : déposer les fichiers dans `plugins/` et `mods/` via le gestionnaire de fichiers du panel (voir
   [PLUGINS.md](PLUGINS.md)), puis `plugins reload` dans la console.

La compilation à l'installation prend quelques minutes (conteneur `rust:1-bookworm`) ; un binaire précompilé est plus rapide.


### Vérifié le 02/12/2026 (Docker Desktop sous Windows)

- Image construite (`docker build --build-arg JOBS=2`), serveur démarré depuis un volume neuf, client Ferrocube connecté
  (`--connect 127.0.0.1:25575`), blocs posés, `docker stop` (sauvegarde en 1 s, code 0), redémarrage : blocs retrouvés.
- Commande de démarrage de l'egg dans `ghcr.io/parkervcp/yolks:debian` avec un `server.properties` tel que Wings
  l'écrit : port, graine, nom du monde et opérateurs appliqués ; « Serveur prêt » affiché ; `stop` sur l'entrée standard
  sauvegarde puis arrête.
- **Non testé** : import dans un vrai panel Pterodactyl / Wings, et le script d'installation (compilation depuis Git :
  il compile la branche `main` publiée, qui doit contenir l'option `--ops` ; téléchargement d'un binaire).
