# Minecraft-like 1.16.5 — pack d'exécution Claude Code
Projet de stage : 3 personnes, 3 semaines, Rust natif, jeu solo et multijoueur, génération procédurale. Cible fonctionnelle et visuelle Java Edition 1.16.5, pas les versions ultérieures.

## Démarrage (une instruction)
1. Extraire **tout** le ZIP, fichiers cachés compris, à la racine du dépôt du projet (ou dans un nouveau dossier). Ne pas écraser un fichier existant : fusionner CLAUDE.md si besoin. Fusionner obligatoirement `.gitignore.example` dans `.gitignore` (ou le copier si absent) avant toute récupération de ressources ou tout commit.
2. Ouvrir un terminal dans cette racine, avec Rust stable, Git et Claude Code installés. Vérifier `claude --version`, `rustc --version`, `cargo --version`. Windows : Visual Studio Build Tools C++ et pilote GPU ; Linux/macOS : voir les prérequis Bevy.
3. Lancer `claude` puis `/build-game` ou coller le contenu de `MASTER_PROMPT.md`. Autoriser les opérations nécessaires au cas par cas. Ne pas utiliser `--dangerously-skip-permissions`.
4. Optionnel : installer les MCP de `MCP.md` avant de lancer. Pour le mode équipe, activer explicitement l'option expérimentale indiquée dans ce fichier et relancer Claude.
5. En cas de quota, relancer Claude et `/resume-game`. L'état est dans `.project/`.

Le pack est un cahier des charges exécutable et des outils de préparation, **pas** un jeu déjà développé. Aucun fichier propriétaire de Mojang, modèle de jeu compilé ou clé API n'est fourni. Le développement est demandé au chef Claude et ses agents. Les scripts de préparation facultatifs utilisent Python 3.10+ standard ; le jeu, ses outils de production, le serveur et son client doivent être en Rust. Un import local autorisé est optionnel ; le jeu doit démarrer avec des assets originaux de secours même sans installation Minecraft. Le réseau ou les permissions peuvent nécessiter une intervention humaine.

Commencer par le prompt, pas par la lecture exhaustive de tous les documents. Le chef répartit les lectures par spécialité. Voir `docs/00_INDEX.md`.
