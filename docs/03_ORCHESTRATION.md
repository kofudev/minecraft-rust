# Plan d'exécution et orchestration
Le chef fixe contrats, dépendances, branche de travail et gates. Chaque agent reçoit ID tâche, objectif, interfaces, répertoire exclusif, dépendances, commande de test, budget et format de retour. Les agents de recherche ne modifient pas le code. Les agents d'implémentation ne modifient pas Cargo.toml racine sans demande au chef. Aucun agent n'écrase le travail des autres. Si worktrees, intégrer les commits/diffs vérifiés avant de considérer la tâche faite.

| Gate | Entrée | Travaux parallèles possibles | Sortie obligatoire |
|---|---|---|---|
| G0 | dépôt inspecté | architect, reference-researcher, asset-data-engineer | contrats, sources/licences, versions, cargo check |
| G1 | core compilable | worldgen, voxel-renderer, physics-player, ui-designer | lancement, marche/saut, monde visible, casse/pose, save/load |
| G2 | tranche verticale | inventory-crafting, gameplay-survival, ui-designer, audio-effects | gameplay survie/créatif fonctionnel, commandes testées |
| G3 | commandes communes | network-server, persistence, security-reviewer | serveur dédié, 2 clients synchronisés, reconnexion |
| G4 | P0 stable | lighting-fluids, entities-ai, fidelity-reviewer, performance-engineer | améliorations P1 prouvées, régressions vertes |
| G5 | P1 stable | dimensions, gameplay-survival, network-server selon backlog | extensions réelles, pas de régression P0 |
| G6 | état intégrable | qa-verifier, security-reviewer, fidelity-reviewer | build, tests, démo, README, tableau de parité |

### Mode standard
Utiliser les sous-agents déclarés dans `.claude/agents/` via l'outil natif Agent. Limiter à 3 travaux actifs, recherches indépendantes en parallèle. Le chef fait les intégrations. Les agents peuvent être appelés plusieurs fois. Ne pas supposer qu'un agent a accès au contexte de son parent : passer les fichiers nécessaires et les contrats.
### Mode intensif
Activer Agent Teams explicitement via MCP.md. Former 3–5 teammates par vague, pas 18 sessions actives. Le chef donne zones exclusives, vérifie les messages et attend les résultats avant la gate. Les équipes sont expérimentales ; si l'outil ou la coordination échoue revenir au mode standard, puis au séquentiel. Les agents QA ne valident pas leur propre code. Le chef seul marque un item done après preuve.
### Contrôle de consommation
Éviter de donner le prompt entier à chaque agent. Faire lire un doc technique précis et 1–3 fichiers utiles. Recherches courtes, pas de dumps de 50k lignes. Un seul cargo build lourd par cible à la fois (locks et RAM), tests ciblés d'abord. Préférer un modèle intermédiaire pour implémentations indépendantes, modèle principal pour contrats et révisions ; respecter l'accès réel et le budget. Après deux tentatives infructueuses sur un bug, changer d'hypothèse et demander une revue ciblée. Pas de boucle infinie.
### Format de retour
`TASK / état / fichiers modifiés / commandes et résultats / preuve observable / limites / prochaine dépendance`. Le chef consigne dans `.project/`. Si quota/compaction : sauvegarder état, relancer `/resume-game`.
