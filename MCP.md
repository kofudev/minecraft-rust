# MCP recommandés — Claude Code
Aucun MCP n'est requis pour compiler ou développer ce jeu. Claude Code dispose déjà du terminal, fichiers, Git et outils d'agents. Vérifier `claude mcp list` et `/mcp` après installation. Les connexions nécessitent parfois une authentification manuelle et peuvent être limitées par le plan. N'envoyer aucun secret à un MCP.

## 1. Context7 — fortement recommandé
Docs versionnées de Bevy, Tokio, Rust, Serde et autres crates. Installation officielle : https://context7.com/docs/installation
Dans Claude Code : `/plugin install context7@claude-plugins-official` si disponible, ou suivre `npx ctx7 setup` et OAuth. Demander explicitement la version du Cargo.lock. Si indisponible : docs.rs et sources de crate locales. Ne pas lire une API latest si version épinglée.

## 2. DeepWiki — recommandé
Comprendre Leafish, minecraft-data, Bevy et autres dépôts publics sans noyer le contexte. Docs : https://docs.devin.ai/work-with-devin/deepwiki-mcp . Endpoint HTTP public documenté : https://mcp.deepwiki.com/mcp .
`claude mcp add --transport http --scope project deepwiki https://mcp.deepwiki.com/mcp`
Les réponses sont des aides de recherche : vérifier le code et commit avant adoption. Si serveur indisponible, git clone ciblé ou WebFetch.

## 3. GitHub — facultatif, utile pour travail d'équipe
https://github.com/github/github-mcp-server ; https://code.claude.com/docs/en/mcp . Préférer `gh` CLI si déjà authentifié et nécessaire. Si MCP choisi, installer via instructions officielles et limiter aux droits de lecture/revue nécessaires. Ne jamais coller token en clair dans ce ZIP ni ouvrir/publier PR sans demande. Vérifier permissions OAuth.

## 4. Figma — facultatif pour UX seulement
`claude mcp add --transport http --scope project figma https://mcp.figma.com/mcp`
https://developers.figma.com/docs/figma-mcp-server/remote-server-installation/ . Authentifier via `/mcp`. Utiliser pour maquettes de menus ou design system si compte et fonctions d'écriture disponibles. Ne pas attendre Figma pour construire le moteur. Figma ne produit pas un renderer voxel ni les assets officiels.

## 5. Agent Teams — fonctionnalité Claude, pas un MCP
https://code.claude.com/docs/en/agent-teams ; expérimental. Mode standard recommandé d'abord. Pour activer avant démarrage :
PowerShell : `$env:CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS = "1"` puis `claude`.
Bash : `CLAUDE_CODE_EXPERIMENTAL_AGENT_TEAMS=1 claude`.
Ou fusionner l'objet `env` du fichier `config/agent-teams.settings.example.json` avec `.claude/settings.json` (ne pas écraser autres règles). Les rôles dans .claude/agents ne sont pas 20 sessions actives. Claude lance 3–5 équipiers actifs par vague, et retombe sur sous-agents standard si l'option échoue. L'utilisation des équipes multiplie le contexte et la consommation ; quota et support dépendent de Claude Code et de l'abonnement. Ne pas activer les permissions bypass.

## Inutile au départ
Filesystem MCP (fichiers natifs), terminal MCP, base Supabase, Notion, Playwright (jeu natif, pas web), sequential-thinking (orchestration native), Figma pour textures. Ne pas multiplier les serveurs ni installer de code inconnu. Aucune dépendance bloquante à une plateforme extérieure. Les tests GPU/jeu se font sur le poste, pas via navigateur.
