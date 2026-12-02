// Plugin d'exemple Ferrocube (voir docs/PLUGINS.md).
// - message de bienvenue à la connexion ;
// - commande /spawninfo : position, dimension et vie du joueur ;
// - tchat : les messages contenant un mot interdit sont annulés.
//
// Permissions : aucune n'est nécessaire pour ce plugin (messages et commandes sont toujours
// permis). Avec « world.read » dans plugins/permissions.json, /spawninfo indique aussi le
// nombre de joueurs connectés et le bloc sous les pieds.

// Exécuté une fois au chargement : enregistre les commandes et prépare l'état du plugin.
fn init() {
    register_command("spawninfo", "cmd_spawninfo", false, "Votre position, dimension et vie");
    // `this` est une table propre au plugin, conservée entre les appels (perdue au rechargement).
    this.arrivees = 0;
}

// Liste des mots refusés dans le tchat (en minuscules).
fn mots_interdits() {
    ["idiot", "nul", "triche"]
}

fn on_join(player) {
    this.arrivees += 1;
    send_message(player.name, "Bienvenue sur le serveur, " + player.name + " ! Tapez /spawninfo pour savoir où vous êtes.");
    log(player.name + " est le visiteur n°" + this.arrivees + " depuis le chargement");
}

fn on_quit(player, raison) {
    log(player.name + " est parti (" + raison + ")");
}

// Renvoyer `false` annule le message ; renvoyer une chaîne le remplace ; sinon il passe.
fn on_chat(player, message) {
    let bas = message.to_lower();
    for mot in mots_interdits() {
        if bas.contains(mot) {
            send_message(player.name, "Message bloqué : le mot « " + mot + " » est interdit ici.");
            return false;
        }
    }
    true
}

// Commande personnalisée : `args` est un tableau des mots qui suivent la commande.
fn cmd_spawninfo(player, args) {
    if player.console {
        return "Cette commande est réservée aux joueurs.";
    }
    let lignes = [
        "Position : " + player.x.floor().to_int() + ", " + player.y.floor().to_int() + ", " + player.z.floor().to_int(),
        "Dimension : " + player.dimension + " ; vie : " + player.health,
    ];
    if has_permission("world.read") {
        lignes.push("Joueurs connectés : " + players().len());
        let sous = get_block(player.dimension, player.x, player.y - 1.0, player.z);
        if sous != () {
            lignes.push("Bloc sous vos pieds : " + sous);
        }
    }
    lignes
}
