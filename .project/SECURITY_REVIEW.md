# Revue de sécurité indépendante (security-reviewer)

Date : 2026-12-01. Mode lecture seule sur `crates/`. Preuves exécutées dans `/tmp/claude-0/secreview/`
(clients de sonde `probe/` et `imptest/` écrits pour la revue, fuzzer `fuzz/`, serveur réel
`target-sim/debug/ferrocube-server --dir /tmp/claude-0/secreview/world`, port 25999 local).
Les numéros de ligne sont ceux du code au moment de la revue (les fichiers évoluent : une autre équipe
modifie `voxel-game` en parallèle, `mob.rs` référençait des modules `ai`/`spawn` absents de `lib.rs`).
Pour fuzzer `inventory.rs`, j'ai compilé une COPIE réduite de `voxel-game` (`wscopy/`) ; le serveur réel a été testé tel quel.

Bilan : 0 critique, 5 hautes, 4 moyennes, 8 basses. Quatre hautes sont prouvées par exécution (H5 prouvée en vol créatif).

## Hautes

### H1. Crash serveur par n'importe quel client : débordement i32 dans `UseItemOn` (prouvé)
- `crates/voxel-game/src/player.rs:673` : `let target = pos.relative(face);` est calculé AVANT `is_loaded`/`in_reach`.
  `BlockPos::offset` (`voxel-core/src/pos.rs:28`) fait `self.x + dx` : `attempt to add with overflow` en profil dev
  (les builds de test/`target-sim` sont dev ; en release l'addition boucle silencieusement, donc pas de panique).
- Scénario : après le handshake (aucun droit requis), envoyer `C2S::UseItemOn{pos:(i32::MAX,64,0), face:East,..}`.
- Preuve : `./target/debug/probe overflow` -> `alive=false` ; `server.log` : `panicked at crates/voxel-core/src/pos.rs:28:19: attempt to add with overflow`.
  Le tick tourne sur le thread principal sans `catch_unwind` (seul `genpool.rs:147` en a un) : tout le serveur s'arrête.
- Correctif :
```diff
-        let target = pos.relative(face);
-        if !level.is_loaded(pos) || !pos.in_height() || !self.in_reach(pos, USE_RANGE_SQ) {
+        if !level.is_loaded(pos) || !pos.in_height() || !self.in_reach(pos, USE_RANGE_SQ) {
+            let target = pos.relative_wrapping(face); // ou checked_add ; rien si hors borne
             self.resync_block(level, pos);
             self.resync_block(level, target);
```
  Plus généralement : borner `|x|,|z| <= 3.0e7` et `0<=y<256` pour tout `BlockPos` C2S (une fonction `validate_pos`), ou passer `BlockPos::offset` en `wrapping_add`.

### H2. Crash serveur par un joueur créatif : `String::truncate(64)` sur frontière UTF-8 (prouvé, vaut aussi en release)
- `crates/voxel-game/src/player.rs:1061` (`handle_creative_set`) : `n.truncate(64)` panique si l'octet 64 n'est pas une frontière de caractère (`assertion failed: self.is_char_boundary(new_len)`).
- Scénario : en créatif, `CreativeSetSlot{slot:36, stack: stone x1 avec tag.display_name = "a"*63 + "é"}`.
- Preuve : `./target/debug/probe truncate` -> nouvelle connexion refusée ; `server.log` : `panicked at crates/voxel-game/src/player.rs:1061:19: assertion failed: self.is_char_boundary(new_len)`.
- Correctif :
```diff
-                n.truncate(64);
+                *n = n.chars().filter(|c| !c.is_control()).take(64).collect();
```
  Aucun autre `truncate` sur donnée client trouvé par grep ciblé dans le périmètre.

### H3. Gel du tick par un client : filtre de caractères de contrôle sur le thread principal + amplification LZ4 (prouvé)
- `crates/voxel-server/src/server.rs:576` : `text.chars().filter(|c| !c.is_control()).take(256)` ne s'arrête tôt que si les caractères sont imprimables.
  Un texte de ~4 Mo de `\u{1}` est parcouru en entier, jusqu'à 512 messages par session et par tick, sur le thread du tick. Idem `server.rs:1121` (`UpdateSign`, 4 lignes).
  `MAX_FRAME_SIZE = 4 Mo` s'applique aussi aux messages client (`frame.rs:7`) et LZ4 permet ~260x : une trame de 15 718 octets décompresse en 4 Mo.
  500 paquets/s autorisés (`net.rs:18`) = jusqu'à 2 Go/s décompressés + parcourus avec ~8 Mo/s de trafic réel.
- Preuve : `CTRL=1 ./target/debug/probe chatdos` (4 Mo de `\u{1}`, 1909 trames en 6 s) : le log serveur affiche
  `Le serveur ne suit pas : 71, 69, 71, 49 ticks sautés` (~260 ticks, environ 13 s de gel). Témoin sans caractères de contrôle (`'a'`, mêmes tailles) : 0 avertissement.
- Correctif :
```diff
 // frame.rs : limite asymétrique par sens
 pub const MAX_FRAME_SIZE: usize = 4 * 1024 * 1024;   // S2C (chunks)
+pub const MAX_C2S_FRAME: usize = 64 * 1024;          // C2S : trame ET taille décompressée déclarée
 // côté serveur : read_frame/decode_frame refusent len et declared > MAX_C2S_FRAME
 // server.rs
-let t: String = text.chars().filter(|c| !c.is_control()).take(256).collect();
+let t: String = text.chars().take(1024).filter(|c| !c.is_control()).take(256).collect();
```
  (borner AVANT de filtrer). Ajouter un budget d'octets/s par connexion en plus des 500 paquets/s.

### H4. Aucune authentification : usurpation de nom, vol de droits op, éjection de joueur (prouvé)
- `server.rs:385` (`login`) : un nouveau `Hello` avec le même nom (insensible à la casse) éjecte la session existante, et `op` dérive du nom seul (`ops.json`). Aucun secret.
- Preuve : `./target/debug/probe impersonate` : un client « Admin » sans secret exécute `/op Mallory` (réponse « Mallory est maintenant opérateur », `world/ops.json` réécrit avec `Mallory`) et `/say` ; un second « victim » éjecte « Victim » (« Vous vous êtes connecté depuis un autre endroit »).
- Atténué par `bind=127.0.0.1` par défaut (`config.rs`), mais `bind=0.0.0.0` est documenté pour le LAN.
- Correctif minimal : (a) jeton serveur dans `server.properties`, vérifié dans `Hello` (comparaison à temps constant), (b) refuser le nouveau login plutôt qu'éjecter l'ancien tant que l'ancien répond au keepalive, (c) `op` seulement pour connexions locales ou authentifiées, (d) liste blanche optionnelle. Documenter dans `docs/13_SECURITY.md` que le mode actuel équivaut à `online-mode=false`.

### H5. Aucun budget de mouvement par tick : vitesse illimitée (prouvé en vol créatif ; en survie par lecture du code)
- `player.rs:394` (`handle_move`) valide chaque paquet isolément (`max_h` 1.6 au sol / 3.0 en vol) mais `server.rs` traite jusqu'à 512 `Move` par session et par tick et le client peut en envoyer 500/s. Rien ne lie le déplacement au temps.
- Preuve : `./target/debug/probe speed` (créatif, `flying=true`) : 400 `Move` de 2.9 blocs en 3.94 s (~100 paquets/s), 0 correction : ~1000 blocs parcourus en 4 s (~270 blocs/s contre ~11 en vol vanilla). En survie : 1.6 x 500 = 800 blocs/s théoriques (non exécuté, `flying` impossible en survie).
- Correctif : budget par tick (`move_budget_h` rechargé de `max_h` à chaque tick serveur, plafonné à 5 ticks) :
```diff
+ if h > self.move_budget_h { self.teleport(old); return; }
+ self.move_budget_h -= h;
```

## Moyennes

### M1. Épuisement de connexions avant authentification et slowloris (prouvé)
- `net.rs:149` `accept_loop` : un thread OS par connexion, aucune limite globale ni par IP ; `net.rs:176` `HELLO_TIMEOUT` est un délai PAR LECTURE (`set_read_timeout`), pas total.
- Preuve : `probe slow` : 1 octet toutes les 8 s -> connexion toujours ouverte après 72 s (timeout annoncé : 10 s). `probe flood 900 20` : 651 threads et 5.9 Go de VmSize côté serveur en 12 s (RSS 32 Mo ; `read_frame` fait `vec![0u8; len]` jusqu'à 4 Mo dès l'en-tête, `frame.rs:81`, alloué paresseusement par l'OS).
- Correctif : compteur atomique de connexions pré-login (ex. 64 au total, 4 par IP), échéance absolue pour le `Hello` (vérifiée entre lectures), lecture du corps par `take(len).read_to_end` plutôt que `vec![0; len]`.

### M2. Import d'assets : mémoire non bornée en agrégat (prouvé)
- `voxel-assets/src/import.rs:259-286` : `decode_png` borne UNE image (8192x16384, 256 Mo) mais `load_pack` garde toutes les textures (jusqu'à 60 000 fichiers, `MAX_WALK`).
- Preuve : `imptest png 6` : 6 PNG 8192x8192 de 1.3 Mo chacun sur disque -> `VmHWM` 2.1 Go, 13 s. Extrapolation : ~60 fichiers = ~20 Go ; un pack hostile de quelques dizaines de Mo suffit à provoquer un OOM.
- Correctif :
```diff
-    lim.max_image_width = Some(8192); lim.max_image_height = Some(16384); lim.max_alloc = Some(256 << 20);
+    lim.max_image_width = Some(4096); lim.max_image_height = Some(4096); lim.max_alloc = Some(96 << 20);
 // load_pack : px_total += w*h ; if px_total > 64_000_000 { return Err(Limit) }
```

### M3. Champs de pile créatifs non bornés ni validés (non prouvé)
- `player.rs:1055-1066` : seuls `display_name`, `enchantments`, `stored_enchantments` sont tronqués. `potion: Option<String>` (jusqu'à 4 Mo), `repair_cost: u32`, niveaux/ids d'enchantement, `color` ne sont pas validés ; persistés dans `playerdata/*.json` et renvoyés aux autres joueurs ; une pile > `MAX_FRAME_SIZE` fait échouer `encode_frame` et coupe la connexion du destinataire (`writer_loop`).
- Correctif : valider `potion` contre le registre, `repair_cost <= 63`, niveau d'enchantement et id connus, taille JSON totale par pile <= 2 Ko.

### M4. Spam d'entités objet / diffusion sans quota (non prouvé)
- `CreativeSetSlot{slot:-1}` (`player.rs:1070`), `DropHeld`, `SwingArm` (`server.rs:553`) ne sont limités que par les 500 paquets/s globaux et diffusés aux voisins ; pas de plafond d'entités objet visible dans le périmètre. Essai `probe dropspam` : mon client ne lisait pas les S2C et a été éjecté « Client trop lent » (la contre-pression S2C fonctionne), le serveur n'est pas tombé ; l'effet sur le nombre d'entités n'est PAS prouvé.
- Correctif : cooldown de drop (ex. 4/s), plafond d'entités objet par chunk, quotas par type de paquet.

## Basses
1. Chat : `§` non filtré (`server.rs:576`) : injection de codes de formatage/couleur, usurpation visuelle de messages système.
2. Chat sans cadence propre : jusqu'à 500 messages/s diffusés à tous (`server.rs:581`).
3. Joueur refusé « serveur plein » (`server.rs:390`) : le thread lecteur reste jusqu'au timeout de 30 s.
4. `login` éjecte l'ancienne session AVANT le contrôle `max_players` (`server.rs:385-390`).
5. `PlayerInventory` désérialisé depuis `playerdata/*.json` sans contrôle de forme (`inventory.rs:20`) : un fichier modifié avec `main: []` provoquerait un panic par indexation à la connexion du joueur (attaque locale uniquement). Valider les longueurs (36/4/4) dans `read_player`.
6. `storage::write_atomic` (`storage.rs:131`) : pas de `fsync` du dossier parent, nom `.tmp` fixe, fenêtre sans fichier principal entre `path -> .bak` et `tmp -> path` (couverte à la lecture par le repli `.bak`).
7. Import zip : un jar de 490 Ko écrit 503 Mo sur disque (ratio ~1000x, dans `max_total = 512 Mo`, mémoire pic 67 Mo) ; noms ne différant que par la casse s'écrasent sous Windows/macOS ; si `1.16.5.json` est absent le jar est accepté sans vérification SHA1 (message affiché, pas de refus).
8. `ferrocube-import` : nettoyage `remove_dir_all(&a.out)` après échec si le dossier n'existait pas : acceptable, sans contrôle de lien symbolique créé entre-temps.

## Vérifié sans défaut (avec méthode)
- Clics d'inventaire : fuzz maison, 400 000 clics aléatoires par configuration (slots -999/-1/i16::MIN/i16::MAX/hors bornes, boutons 0..255, 7 modes, fenêtres Player/Crafting/Furnace/Coffre 3 et 6 lignes, survie et créatif) : 0 panique, 0 violation de conservation des objets (hors crafts/fonte, 46 pas sautés). Commande : `/tmp/claude-0/secreview/target/debug/fuzz 400000`. Limite : conservation comptée par id d'objet, pas par tag/dégâts ; copie réduite de `voxel-game`.
- `CreativeSetSlot` : hors créatif refusé, item inexistant / `count > max_stack` / `damage > max_damage` refusés, slot hors 1..=45 refusé, count 0 traité comme vide.
- `Move` : NaN/infini/énorme (`> 3e7`, `y > 1e4`) corrigé par téléportation, collisions re-simulées, `delta.y < -12` refusé.
- Traversée de chemin : `valid_username` (ASCII 3..16) seule source de nom de fichier ; `level-name` via `sanitize_folder_name` (ASCII, `truncate` sûr) ; `safe_component` pour `delete_world`. Revue de code seulement (non exécuté).
- `Chunk::decode` / régions : tailles déclarées bornées (8 Mo), palettes et indices contrôlés, entrées hors bornes ignorées, CRC vérifié. Revue de code seulement.
- Zip slip : `safe_relative` rejette `..`, `/`, `\`, `:`, NUL, segments vides ; entrées validées avant toute écriture ; entrée « lien symbolique » extraite comme fichier régulier (vérifié par `imptest zip`) ; lecture bornée indépendante de la taille annoncée.
- Réseau : en-tête de trame borné à 4 Mo, en-tête LZ4 borné avant décompression, `bincode::with_limit`, drapeaux invalides refusés ; 500 paquets/s ; file S2C bornée (16384) avec déconnexion « Client trop lent » (observé) ; handshake strict (protocole, hash registry, nom) ; keepalive 15/30 s.

## Commandes de reproduction
```
cd /tmp/claude-0/secreview
ferrocube-server --dir world            # server.properties : port 25999, gamemode=creative, ops.json ["Admin"]
./target/debug/probe truncate|overflow|speed|impersonate|slow|flood N SECS|chatdos (CTRL=1)|dropspam
./target/debug/fuzz 400000
./target/debug/imptest png 6 ; ./target/debug/imptest zip
```
