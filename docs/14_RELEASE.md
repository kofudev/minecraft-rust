# Livraison
README : prérequis OS, commandes `cargo run -p voxel-client`, `cargo run -p voxel-server -- ...` adaptées aux binaires réels, config, clavier, solo/LAN, import optionnel, dépannage, licences, limites. Installer uniquement dépendances requises. Dossier release avec exécutable compilé sur OS cible si possible, assets originaux, config exemple, licence/NOTICE, aucun cache propriétaire. Vérifier lancement depuis un dossier neuf hors dépôt. CI artefacts seulement si compilés. Rapport de parité et evidence. Ne pas publier sur GitHub sans permission. Nom et logo indépendants, pas d'apparence officielle. Soutenance : schéma, contributions humaines, tests, difficultés, vidéo/captures réelles si disponibles.

## Publier une version (procédure réelle)

1. Commit propre, `cargo fmt --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`.
2. Docker Desktop lancé, puis `powershell -NoProfile -ExecutionPolicy Bypass -File deploy/release/build-release.ps1 -Jobs 2`.
   Le script refuse un dépôt modifié et produit dans `dist/` (ignoré par Git) :
   `Ferrocube-windows-x64.zip` (jeu, launcher, serveur, `LISEZMOI.txt`, `LICENSE-MIT`, `BIBLIOTHEQUES-TIERCES.txt`),
   `ferrocube-server-linux-x64.tar.gz` (compilé sous Debian 12 par `deploy/docker/Dockerfile`), `SHA256SUMS.txt` et,
   si Inno Setup 6 est installé, `Ferrocube-Setup.exe` (`deploy/release/ferrocube.iss` : installation par utilisateur,
   raccourci « Ferrocube » vers le launcher, désinstallation qui garde `%APPDATA%\.ferrocube`).
3. Tester le ZIP depuis un dossier neuf hors dépôt (launcher, solo, multijoueur).
4. Avec l'accord de Tomy : tag `vX.Y.Z` puis release GitHub avec ces trois fichiers. Les noms ne portent pas
   de numéro de version : le site (`site/`) pointe vers `releases/latest/download/<fichier>`.

Site : `site/` (HTML et CSS statiques, sans script ni ressource externe), servi sur le VPS depuis
`/var/www/ferrocube` (nginx, derrière Cloudflare). Mise à jour : recopier `site/` dans ce dossier.
