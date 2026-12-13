#!/bin/bash
# Protocole de test : enregistreur de séquence (éditeur de binding), avec la vraie souris.
# Configuration de test séparée (outputs/cfg) : tes Loadouts ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin (même après Ctrl+C).
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/sequence-recorder-result.log
mkdir -p "$OUT"
: > "$RES"
: > "$OUT/cli.log"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/daemon/addrd
GUI=$ROOT/target/debug/addr-gui
DPID=
GPID=

cleanup() {
    [ -n "$GPID" ] && kill "$GPID" 2>/dev/null
    [ -n "$DPID" ] && kill "$DPID" 2>/dev/null && wait "$DPID" 2>/dev/null
    systemctl --user start addrd 2>/dev/null
    echo
    echo "=== Bilan ==="
    cat "$RES"
    echo
    echo "Démon installé relancé. Résultats : outputs/sequence-recorder-result.log. Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }

N=0
TOTAL=4
ask() { # ask "titre" "action" "question"
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo -e "   $2"
    read -r -p "   $3 (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c"
}
replay() { # replay "titre" "attendu" : le latéral 7 tape dans le terminal
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo "   Clique dans CE terminal, appuie 1 fois sur le bouton latéral 7 de la souris,"
    echo "   attends la fin de la frappe, puis appuie sur Entrée."
    read -r -p "   Texte reçu : " line
    read -r -p "   Le rythme de la frappe était-il celui enregistré ? (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> reçu « $line » (attendu « $2 »), rythme : $a $c"
}
start_daemon() {
    RUST_LOG=debug timeout 3600 "$ADDRD" >> "$OUT/addrd.log" 2>&1 &
    DPID=$!
    sleep 2
    kill -0 "$DPID" 2>/dev/null || { echo "Le démon n'a pas démarré (outputs/addrd.log)"; exit 1; }
}
start_gui() { # interface de test ouverte sur l'éditeur du latéral 7
    env ADDR_GUI_REPLACE=1 ADDR_GUI_PAGE=buttons ADDR_GUI_EDIT=side_7 \
        timeout 3600 "$GUI" >> "$OUT/gui.log" 2>&1 &
    GPID=$!
}
stop_gui() { kill "$GPID" 2>/dev/null; wait "$GPID" 2>/dev/null; GPID=; }
dump() { # copie du Loadout enregistré
    log "  binding du latéral 7 :"
    grep -h -A12 'side_7' "$XDG_CONFIG_HOME"/addr/loadouts/*.toml | sed 's/^/    /' >> "$RES"
}

echo "But : vérifier l'enregistreur de séquence (touches, clics, molette, délais)."
echo "Durée : ~3 min. Pas de sudo. Si l'interface ADDR est ouverte, elle sera fermée."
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

# Latéral 7 : binding de départ, remplacé par une séquence pendant le test.
"$ADDR" bind side_7 --label "Test" exec -- true >> "$OUT/cli.log" 2>&1

systemctl --user stop addrd
start_daemon

start_gui
ask "délais fixes et correction" \
    "L'éditeur du « Latéral 7 » s'ouvre. Choisis le type d'action « Séquence ». Coche « Délais fixes », mets 50\n   dans le champ ms. Clique « Démarrer l'enregistrement », tape un A majuscule (Shift + a), clique « Arrêter ».\n   Attendu : 3 pas (Appuyer Maj, Taper A, Relâcher Maj), tous à 50 ms.\n   Corrige à la main le délai du pas 2 : mets 500. Clique « Enregistrer » en bas." \
    "Les 3 pas étaient-ils corrects, et l'enregistrement accepté sans erreur ni plantage ?"
dump
stop_gui

replay "rejeu A" "A"

start_gui
ask "alignement" \
    "L'éditeur est rouvert. Décoche « Délais fixes ». Démarre l'enregistrement, tape une quinzaine de touches,\n   fais 2 clics et 2 crans de molette dans le cadre, arrête. Fais défiler toute la liste des pas." \
    "Toutes les lignes sont-elles alignées en colonnes (listes, touche, délai, flèches) ?"
stop_gui

ask "textes" \
    "Rien à faire : réponds « o » si tous les textes vus étaient clairs, « n » sinon." \
    "Les textes (boutons, cadre rouge, aides) étaient-ils clairs ?"
