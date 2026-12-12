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
TOTAL=8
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

echo "But : vérifier les nouvelles options des Réglages d'ADDR. Durée : ~3 min. Pas de sudo."
echo "Pendant le test, la souris garde son comportement d'origine (Loadouts de test vides)."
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
ask "Bulle du repli" \
    "Attends 5 secondes, puis clique dans ce terminal (une fenêtre sans règle)." \
    "Une bulle « Repli » apparaît-elle ?" 'echo "actif=$(active)"'
ask "Bulles rapprochées" \
    "Clique dans Dolphin, puis tout de suite dans ce terminal." \
    "Vois-tu une bulle « Jeu » puis une bulle « Repli » ?" 'echo "actif=$(active)"'

start_gui
ask "Démarrage automatique (activer)" \
    "Une fenêtre ADDR s'est ouverte sur les Réglages. Section « Démarrage et fenêtre » : clique sur la case « Démarrer le démon à l'ouverture de session »." \
    "La case est-elle cochée ?" 'systemctl --user is-enabled addr-autostart.target'
ask "Démarrage automatique (couper)" \
    "Clique de nouveau sur cette case." \
    "La case est-elle décochée, sans bandeau rouge ?" 'systemctl --user is-enabled addr-autostart.target'
ask "Fermeture dans la zone de notification (case)" \
    "Clique sur la case « Fermer la fenêtre la réduit dans la zone de notification » (elle est cochée)." \
    "La case est-elle décochée ?" 'grep -c close_to_tray "$XDG_CONFIG_HOME/addr/config.toml"'
ask "Case avec texte (non-régression)" \
    "Page Loadouts → Loadout « Jeu » → règle « dolphin » : clique sur le mot « Contient »." \
    "La case « Contient » se décoche-t-elle ?" 'grep -A3 window_classes "$XDG_CONFIG_HOME/addr/loadouts/jeu.toml" | tr "\n" " "'

echo
echo "Bilan :"
cat "$RES"
