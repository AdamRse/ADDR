#!/bin/bash
# Protocole de test : nouvelles options des Réglages (repli, notifications, accent, taille du
# texte, thème système, layout, démarrage automatique, sauvegarde, zone de notification,
# instance unique, « Vérifier maintenant »).
# Configuration de test séparée (outputs/cfg) : tes Loadouts et réglages ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin (même après Ctrl+C).
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/settings-options-result.log
mkdir -p "$OUT"
: > "$RES"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/daemon/addrd
GUI=$ROOT/target/debug/addr-gui
UNITS=${XDG_DATA_HOME:-$HOME/.local/share}/systemd/user
TARGET_CREATED=
SCHEME=$(kreadconfig6 --group General --key ColorScheme 2>/dev/null)
SCHEME_CHANGED=

cleanup() {
    pkill -f "^$GUI" 2>/dev/null
    pkill -f "^$ADDRD" 2>/dev/null
    if [ -n "$SCHEME_CHANGED" ] && [ -n "$SCHEME" ]; then
        plasma-apply-colorscheme "$SCHEME" >/dev/null 2>&1
    fi
    if [ -n "$TARGET_CREATED" ]; then
        systemctl --user unmask addr-autostart.target >/dev/null 2>&1
        systemctl --user disable addr-autostart.target >/dev/null 2>&1
        rm -f "$UNITS/addr-autostart.target"
        systemctl --user daemon-reload
    fi
    systemctl --user start addrd 2>/dev/null
    echo
    echo "Démon installé relancé, couleurs du bureau rétablies."
    echo "Résultats : outputs/settings-options-result.log. Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }
active() {
    busctl --user get-property io.github.adamrse.Addr /io/github/adamrse/Addr \
        io.github.adamrse.Addr1 ActiveLoadout 2>/dev/null | awk '{print $2}'
}

N=0
TOTAL=16
ask() { # ask "titre" "action" "question" ['commande de relevé', lancée après la réponse]
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo "   $2"
    read -r -p "   $3 (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c | $(eval "${4:-true}" 2>&1)"
}
note() { # note "titre" "relevé" : essai automatique, sans question
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1 (automatique) : $2"
    log "Essai $N $1 -> $2"
}
start_gui() { # start_gui [VAR=valeur…] : interface de test, page Réglages
    env ADDR_GUI_PAGE=settings "$@" timeout 1800 "$GUI" >> "$OUT/gui.log" 2>&1 &
    sleep 2
}

echo "But : vérifier les nouvelles options des Réglages d'ADDR. Durée : ~10 min. Pas de sudo."
echo "Pendant le test, la souris garde son comportement d'origine (Loadouts de test vides)."
echo "Les couleurs du bureau passeront en clair quelques secondes (essai du thème Système)."
if pgrep -x ckb-next-daemon >/dev/null; then
    echo "Arrête ckb-next d'abord."
    exit 1
fi
if pgrep -x addr-gui >/dev/null; then
    echo "Ferme d'abord ta fenêtre ADDR (l'interface installée), puis relance ce script."
    exit 1
fi
mouse=$(lsusb -d 1b1c:1b8b; lsusb -d 1b1c:1be3)
log "Souris : ${mouse:-absente}"

echo "Compilation (1 à 2 min)…"
if ! { cargo build -q --profile daemon -p addr-daemon && cargo build -q -p addr-gui -p addr-cli; } \
    > "$OUT/build.log" 2>&1; then
    echo "Échec de compilation (outputs/build.log)"
    exit 1
fi

systemctl --user stop addrd

# Configuration de test : « Jeu » s'applique dans Dolphin, « Repli » revient en le quittant.
{
    "$ADDR" loadout new Bureau
    "$ADDR" loadout new Jeu
    "$ADDR" loadout new Repli
    "$ADDR" loadout use bureau
    "$ADDR" window add dolphin --contains --loadout jeu
} > "$OUT/cli.log" 2>&1
cat >> "$XDG_CONFIG_HOME/addr/config.toml" <<'EOF'
fallback_loadout = "repli"
notifications = true
close_to_tray = true
EOF

# Cible de démarrage automatique (absente du paquet installé, ajoutée le temps du test).
if [ ! -e /usr/lib/systemd/user/addr-autostart.target ] && [ ! -e "$UNITS/addr-autostart.target" ]; then
    mkdir -p "$UNITS"
    cp packaging/systemd/addr-autostart.target "$UNITS/"
    TARGET_CREATED=1
    systemctl --user daemon-reload
fi

RUST_LOG=info timeout 1800 "$ADDRD" > "$OUT/addrd.log" 2>&1 &
sleep 2
if ! pgrep -f "^$ADDRD" >/dev/null; then
    echo "Le démon de test n'a pas démarré (outputs/addrd.log)"
    exit 1
fi
note "Mémoire du démon" "RSS $(ps -o rss= -p "$(pgrep -nf "^$ADDRD")") Ko (budget 5120)"

ask "Bulle en entrant dans un jeu" \
    "Ouvre Dolphin (le gestionnaire de fichiers) et clique dans sa fenêtre." \
    "Une bulle « Jeu » apparaît-elle (près de l'horloge) ?" 'echo "actif=$(active)"'
ask "Repli en quittant le jeu" \
    "Clique dans ce terminal (une fenêtre sans règle)." \
    "Une bulle « Repli » apparaît-elle ?" 'echo "actif=$(active)"'

start_gui
ask "Couleur d'accent" \
    "Une fenêtre ADDR s'est ouverte sur les Réglages. Dans « Apparence », clique sur la pastille orange." \
    "Les boutons principaux et les cases cochées deviennent-ils orange ?"
ask "Taille du texte" \
    "Toujours dans « Apparence » : « Taille du texte » → « Grande »." \
    "Tout le texte grandit-il, sans rien de coupé ni de chevauché ?"
echo
echo "   (Les couleurs du bureau passent en clair…)"
plasma-apply-colorscheme BreezeLight >/dev/null 2>&1 && SCHEME_CHANGED=1
sleep 2
ask "Thème Système (clair)" \
    "Regarde la fenêtre ADDR (thème « Système » par défaut)." \
    "Est-elle passée en clair toute seule ?"
plasma-apply-colorscheme "${SCHEME:-BreezeDark}" >/dev/null 2>&1 && SCHEME_CHANGED=
sleep 2
ask "Thème Système (retour)" \
    "Le bureau est revenu à ses couleurs." \
    "La fenêtre ADDR est-elle revenue en sombre ?"
ask "Layout forcé" \
    "Section « Clavier » : choisis « Anglais américain (QWERTY) ». Puis page Boutons → clique un bouton latéral → ouvre le clavier visuel." \
    "La 1re rangée de lettres commence-t-elle par Q W E R T Y ? (ensuite Annuler, puis reviens aux Réglages)" \
    'grep keyboard_layout "$XDG_CONFIG_HOME/addr/config.toml"'
ask "Démarrage automatique (activer)" \
    "Section « Démarrage et fenêtre » : coche « Démarrer le démon à l'ouverture de session »." \
    "La case est-elle cochée ?" 'systemctl --user is-enabled addr-autostart.target'
ask "Démarrage automatique (couper)" \
    "Décoche cette même case." \
    "La case est-elle décochée, sans message d'erreur rouge ?" \
    'systemctl --user is-enabled addr-autostart.target'
ask "Sauvegarde" \
    "Section « Sauvegarde » : « Sauvegarder… », puis enregistre le fichier proposé dans ton dossier personnel." \
    "Un bandeau vert « Sauvegarde écrite dans … » apparaît-il ?"
"$ADDR" loadout rm bureau >> "$OUT/cli.log" 2>&1
ask "Restauration" \
    "Le Loadout « Bureau » vient d'être supprimé. « Restaurer… » → « Choisir le fichier… » → le fichier sauvegardé." \
    "Un bandeau vert « Sauvegarde restaurée » apparaît-il, et « Bureau » est-il revenu (sélecteur en haut) ?" \
    '"$ADDR" loadout list | tr "\n" " "'
ask "Fermer dans la zone de notification" \
    "Ferme la fenêtre ADDR avec sa croix ✕ (en haut à droite)." \
    "La fenêtre disparaît-elle, avec l'icône souris d'ADDR près de l'horloge (peut-être sous la flèche ^ des icônes cachées) ?" \
    'pgrep -f "^$GUI" >/dev/null && echo "interface vivante" || echo "interface arrêtée"'
ask "Rouvrir par l'icône" \
    "Clique (clic gauche) sur cette icône." \
    "La fenêtre ADDR réapparaît-elle ?"
timeout 10 "$GUI" >> "$OUT/gui.log" 2>&1
second=$?
ask "Une seule interface" \
    "Le script vient de lancer ADDR une 2e fois." \
    "Y a-t-il toujours UNE seule fenêtre ADDR ?" 'echo "2e lancement : code $second, interfaces=$(pgrep -cf "^$GUI")"'
ask "Quitter par le menu" \
    "Clic droit sur l'icône ADDR → « Quitter »." \
    "La fenêtre et l'icône disparaissent-elles ?" \
    'pgrep -f "^$GUI" >/dev/null && echo "interface vivante" || echo "interface arrêtée"'

start_gui ADDR_GUI_UPDATE_FROM=0.0.1
ask "Vérifier maintenant" \
    "Une fenêtre ADDR s'est rouverte. Section « Mises à jour » : clique « Vérifier »." \
    "Un bandeau « Nouvelle version d'ADDR disponible » apparaît-il en haut ? (ne clique pas sur Installer)"

echo
echo "Bilan :"
cat "$RES"
