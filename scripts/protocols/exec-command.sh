#!/bin/bash
# Protocole de test : action « Lancer une commande » (Exec), avec la vraie souris.
# Configuration de test séparée (outputs/cfg) : tes Loadouts ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin (même après Ctrl+C).
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/exec-command-result.log
HITS=$OUT/exec-hits.log
mkdir -p "$OUT"
: > "$RES"
: > "$HITS"
: > "$OUT/cli.log"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/daemon/addrd
GUI=$ROOT/target/debug/addr-gui
MARK=6013
DPID=
GPID=

cleanup() {
    [ -n "$GPID" ] && kill "$GPID" 2>/dev/null
    [ -n "$DPID" ] && kill "$DPID" 2>/dev/null && wait "$DPID" 2>/dev/null
    pkill -f "sleep $MARK" 2>/dev/null
    systemctl --user start addrd 2>/dev/null
    echo
    echo "=== Bilan ==="
    cat "$RES"
    echo
    echo "Démon installé relancé. Résultats : outputs/exec-command-result.log. Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }
hits() { wc -l < "$HITS" | tr -d ' '; }

N=0
TOTAL=7
ask() { # ask "titre" "action" "question"
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo "   $2"
    read -r -p "   $3 (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c"
}
start_daemon() {
    RUST_LOG=debug timeout 900 "$ADDRD" >> "$OUT/addrd.log" 2>&1 &
    DPID=$!
    sleep 2
    kill -0 "$DPID" 2>/dev/null || { echo "Le démon n'a pas démarré (outputs/addrd.log)"; exit 1; }
}
start_gui() { # start_gui VAR=valeur… : interface de test en arrière-plan
    env ADDR_GUI_REPLACE=1 "$@" timeout 600 "$GUI" >> "$OUT/gui.log" 2>&1 &
    GPID=$!
}
stop_gui() { kill "$GPID" 2>/dev/null; wait "$GPID" 2>/dev/null; GPID=; }

echo "But : vérifier qu'un bouton de la souris lance une commande, et la confirmation à l'import."
echo "Durée : ~5 min. Pas de sudo. Si l'interface ADDR est ouverte, elle sera fermée."
lsusb -d 1b1c:1b8b >/dev/null || lsusb -d 1b1c:1be3 >/dev/null \
    || { echo "Souris absente : branche-la puis relance."; exit 1; }
if pgrep -x ckb-next-daemon >/dev/null; then
    echo "Arrête ckb-next d'abord."
    exit 1
fi

echo "Compilation (1 à 3 min)…"
if ! { cargo build -q --profile daemon -p addr-daemon && cargo build -q -p addr-cli -p addr-gui; } \
    > "$OUT/build.log" 2>&1; then
    echo "Échec de compilation (outputs/build.log)"
    exit 1
fi

# Latéral 7 : ajoute une ligne à exec-hits.log et affiche une bulle. Latéral 8 : un programme
# qui dure (pour vérifier qu'il survit à l'arrêt du démon).
"$ADDR" bind side_7 --label "Test" exec -- sh -c \
    'date +%T.%N >> "$1"; notify-send ADDR "Commande lancée par le latéral 7"' sh "$HITS" \
    >> "$OUT/cli.log" 2>&1
"$ADDR" bind side_8 exec -- sleep "$MARK" >> "$OUT/cli.log" 2>&1
cat > "$OUT/exec-import.toml" <<'TOML'
schema_version = 2
name = "Import test"

[bindings.side_5]
action = { type = "exec", program = "notify-send", args = ["ADDR", "Bonjour"] }
TOML

systemctl --user stop addrd
start_daemon
log "RSS au démarrage : $(grep VmRSS /proc/$DPID/status | tr -s ' ')"

ask "un appui" \
    "Appuie 1 fois sur le bouton latéral 7, puis attends 2 secondes." \
    "Une bulle « Commande lancée par le latéral 7 » est-elle apparue ?"
log "  lancements comptés : $(hits) (attendu 1)"

ask "appuis rapides" \
    "Appuie 3 fois rapidement sur le latéral 7, puis attends 2 secondes." \
    "Trois nouvelles bulles sont-elles apparues ?"
log "  lancements comptés : $(hits) (attendu 4)"

N=$((N + 1))
echo
echo "== Essai $N/$TOTAL : programme indépendant du démon"
echo "   Appuie 1 fois sur le latéral 8 (rien de visible), puis appuie sur Entrée ici."
read -r
log "RSS après les appuis : $(grep VmRSS /proc/$DPID/status | tr -s ' ')"
before=$(pgrep -fc "sleep $MARK")
kill "$DPID"; wait "$DPID" 2>/dev/null; DPID=
sleep 1
after=$(pgrep -fc "sleep $MARK")
log "Essai $N programme indépendant -> lancé : $before, après arrêt du démon : $after (attendu 1 et 1)"
log "  unité : $(systemctl --user list-units --plain --no-legend 'run-*' | grep -i addr | head -1)"
pkill -f "sleep $MARK"

start_daemon
start_gui ADDR_GUI_PAGE=buttons ADDR_GUI_EDIT=side_7
ask "éditeur" \
    "Une fenêtre ADDR s'ouvre sur l'éditeur du « Latéral 7 » (attends quelques secondes)." \
    "L'action affichée est-elle « Lancer une commande », avec la commande « sh -c … » dans le champ ?"
stop_gui

start_gui ADDR_GUI_PAGE=loadouts
ask "import refusé" \
    "Dans la fenêtre ADDR : bouton « Importer », choisis le fichier $OUT/exec-import.toml. Une fenêtre doit lister « side_5 : notify-send ADDR Bonjour ». Clique « Annuler »." \
    "La fenêtre listait-elle bien cette commande, et a-t-elle disparu après « Annuler » ?"
log "  Loadout créé après Annuler : $([ -f "$XDG_CONFIG_HOME/addr/loadouts/import-test.toml" ] && echo oui || echo non) (attendu non)"

ask "import accepté" \
    "Recommence l'import du même fichier, et clique cette fois « Importer quand même »." \
    "Le Loadout « Import test » apparaît-il dans la liste ?"
log "  Loadout créé : $([ -f "$XDG_CONFIG_HOME/addr/loadouts/import-test.toml" ] && echo oui || echo non) (attendu oui)"

ask "textes" \
    "Rien à faire : réponds « o » si tous les textes vus étaient clairs, « n » sinon." \
    "Les textes (aide sous le champ, fenêtre de confirmation) étaient-ils clairs ?"
stop_gui
