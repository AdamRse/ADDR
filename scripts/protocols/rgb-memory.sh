#!/bin/bash
# Protocole de test : couleurs fixes, import et enregistrement dans la mémoire de la souris
# (Scimitar RGB Elite 1b1c:1b8b).
# Configuration de test séparée (outputs/cfg) : tes Loadouts ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin ; les couleurs
# enregistrées d'origine sont réécrites dans la souris (même après Ctrl+C).
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/rgb-memory-result.log
mkdir -p "$OUT" "$ROOT/.tmp/backup"
: > "$RES"
: > "$OUT/cli.log"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/debug/addrd
GUI=$ROOT/target/debug/addr-gui
DPID=
GPID=
SAVED_ORIG=0

stop_daemon() {
    [ -n "$DPID" ] && kill "$DPID" 2>/dev/null && wait "$DPID" 2>/dev/null
    DPID=
}
start_daemon() {
    RUST_LOG=debug timeout 1200 "$ADDRD" >> "$OUT/addrd.log" 2>&1 &
    DPID=$!
    sleep 2
}
cleanup() {
    [ -n "$GPID" ] && kill "$GPID" 2>/dev/null
    stop_daemon
    # Couleurs enregistrées d'origine (lues au début dans le Loadout « orig »).
    if [ "$SAVED_ORIG" = 1 ] && lsusb -d 1b1c:1b8b >/dev/null; then
        "$ADDR" rgb save --loadout orig >> "$OUT/cli.log" 2>&1 \
            && echo "Couleurs d'origine réécrites dans la souris." \
            || echo "ATTENTION : couleurs d'origine non réécrites (voir outputs/cli.log)."
    fi
    systemctl --user start addrd 2>/dev/null
    echo
    echo "Démon installé relancé. Résultats : outputs/rgb-memory-result.log. Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }
stored() { "$ADDR" rgb 2>/dev/null | grep "enregistrées" | sed 's/.*: //'; }

N=0
TOTAL=9
ask() { # ask "titre" "action" "question"
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo "   $2"
    read -r -p "   $3 (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c | mémoire : $(stored)"
}
check() { # check "titre" "résultat" : relevé automatique, sans question
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1 (automatique) : $2"
    log "Essai $N $1 -> $2"
}
run() {
    echo "\$ addr $*" >> "$OUT/cli.log"
    "$ADDR" "$@" >> "$OUT/cli.log" 2>&1
    sleep 0.7
}

echo "But : vérifier les couleurs fixes, l'import et l'enregistrement des couleurs dans la souris. Durée : ~5 min."
echo "Pas de sudo. Tes Loadouts ne sont pas modifiés (configuration de test séparée)."
lsusb -d 1b1c:1b8b >/dev/null || { echo "Souris 1b8b absente : branche-la puis relance."; exit 1; }
pgrep -x ckb-next-daemon >/dev/null && { echo "Arrête ckb-next d'abord."; exit 1; }
if pgrep -x addr-gui >/dev/null; then
    echo "Ferme l'interface ADDR (y compris son icône dans la zone de notification), puis relance."
    exit 1
fi

echo "Compilation…"
if ! cargo build -q -p addr-daemon -p addr-cli -p addr-gui > "$OUT/build.log" 2>&1; then
    echo "Échec de compilation (outputs/build.log)"
    exit 1
fi
systemctl --user stop addrd
: > "$OUT/addrd.log"

# Sauvegarde des couleurs enregistrées d'origine (lecture directe, démon arrêté).
run loadout new orig
run rgb import --loadout orig
if ! grep -q "^\[rgb\." "$XDG_CONFIG_HOME/addr/loadouts/orig.toml" 2>/dev/null; then
    echo "Lecture des couleurs de la souris impossible (outputs/cli.log)."
    exit 1
fi
cp "$XDG_CONFIG_HOME/addr/loadouts/orig.toml" "$ROOT/.tmp/backup/rgb-orig-$(date +%Y%m%d-%H%M%S).toml"
SAVED_ORIG=1
ORIG=$(stored)
log "Couleurs enregistrées d'origine : $ORIG"

start_daemon
kill -0 "$DPID" 2>/dev/null || { echo "Le démon n'a pas démarré (outputs/addrd.log)"; exit 1; }

ask "Loadout sans couleurs" \
    "Le Loadout actif n'a pas de couleurs : il affiche celles enregistrées dans la souris ($ORIG)." \
    "Regarde la souris : l'avant, la molette, le côté et le logo sont-ils de cette couleur, FIXES (plus d'arc-en-ciel) ?"

run loadout new vert
run loadout use vert
run rgb set all '#00ff00'
ask "Couleurs du Loadout" \
    "Le Loadout « vert » est actif, toutes ses zones en vert (sauf l'indicateur DPI)." \
    "L'avant, la molette, le côté et le logo sont-ils verts ?"

run rgb save --loadout vert
run loadout use default
got=$(stored)
check "Enregistrement par le démon" "mémoire : $got (attendu : front #00ff00 · logo #00ff00 · wheel #00ff00 · side #00ff00)"
ask "Nouvelles couleurs de la souris" \
    "Les couleurs de « vert » sont enregistrées dans la souris ; le Loadout actif est revenu à « Défaut » (sans couleurs)." \
    "La souris est-elle toujours verte (Défaut affiche maintenant les couleurs de la souris) ?"

stop_daemon
echo
echo "== Essai $((N + 1))/$TOTAL : Démon arrêté. Regarde la souris pendant 5 secondes."
read -r -p "   Que montre-t-elle ? v = vert fixe, a = arc-en-ciel / animé, x = autre : " a
c=""
[ "$a" != v ] && read -r -p "   Décris (zones, couleurs) : " c
N=$((N + 1))
log "Essai $N Démon arrêté -> $a $c | mémoire : $(stored)"

echo
echo "== Essai $((N + 1))/$TOTAL : Rebranchement, démon arrêté"
echo "   Débranche la souris, attends 3 secondes, rebranche-la (utilise le pavé tactile ou une autre souris)."
read -r -p "   Appuie sur Entrée une fois rebranchée. " _
sleep 2
read -r -p "   Que montre-t-elle ? v = vert fixe, a = arc-en-ciel / animé, x = autre : " a
c=""
[ "$a" != v ] && read -r -p "   Décris (zones, couleurs) : " c
N=$((N + 1))
log "Essai $N Rebranchement démon arrêté -> $a $c | mémoire : $(stored)"

start_daemon
run loadout new gui
run rgb set all '#0040ff' --loadout gui
run loadout use gui
ADDR_GUI_PAGE=rgb timeout 600 "$GUI" > "$OUT/gui.log" 2>&1 &
GPID=$!
sleep 2
ask "Interface : enregistrer" \
    "L'interface est ouverte sur la page RGB, Loadout « gui » (bleu). Clique sur la pastille ROUGE de la palette (zone Avant choisie), puis sur « Enregistrer dans la souris » en bas de la page (fais défiler si besoin)." \
    "Un bandeau vert « Couleurs enregistrées dans la souris » s'affiche-t-il, et l'avant de la souris est-il rouge ?"
got=$(stored)
check "Mémoire après l'interface" "mémoire : $got (attendu : front #ff0000, les autres #0040ff)"
kill "$GPID" 2>/dev/null
GPID=

run loadout new imp
run rgb import --loadout imp
check "Import (CLI)" "$(grep -c 'effect = "static"' "$XDG_CONFIG_HOME/addr/loadouts/imp.toml") zones importées (attendu : 4) ; $("$ADDR" rgb --loadout imp 2>/dev/null | grep Éclairage)"

echo
echo "Bilan :"
cat "$RES"
