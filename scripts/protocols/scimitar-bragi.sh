#!/bin/bash
# Protocole de test : démon ADDR avec la Scimitar RGB Elite 1b1c:1be3 (protocole Bragi).
# Configuration de test séparée (outputs/cfg) : tes Loadouts ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin (même après Ctrl+C).
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/scimitar-bragi-result.log
mkdir -p "$OUT"
: > "$RES"
: > "$OUT/cli.log"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/debug/addrd
DPID=

cleanup() {
    [ -n "$DPID" ] && kill "$DPID" 2>/dev/null && wait "$DPID" 2>/dev/null
    # Fréquence d'origine (1000 Hz), si le test l'a changée.
    if [ -x "$ADDR" ] && lsusb -d 1b1c:1be3 >/dev/null \
        && ! "$ADDR" probe 2>/dev/null | grep -q "Polling    : 1000 Hz"; then
        "$ADDR" polling set 1000 >/dev/null 2>&1
        sleep 2
    fi
    systemctl --user start addrd 2>/dev/null
    echo
    echo "Démon installé relancé. Résultats : outputs/scimitar-bragi-result.log. Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }

# Lecture seule : mode, DPI et polling de la nouvelle souris.
state() { "$ADDR" probe 2>/dev/null | grep -E "^  (Mode|DPI|Polling) " | tr -s ' ' | tr '\n' ' '; }

N=0
TOTAL=13
ask() { # ask "titre" "action" "question"
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
    echo "   $2"
    read -r -p "   $3 (o/n) " a
    c=""
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c | $(state)"
}
check() { # check "titre" : relevé automatique, sans question
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1 (automatique)"
    log "Essai $N $1 -> $(state)"
}
apply() {
    "$@" >> "$OUT/cli.log" 2>&1
    sleep 0.7
}

echo "But : vérifier qu'ADDR pilote la NOUVELLE souris (boutons, DPI, couleurs). Durée : ~6 min."
echo "Pas de sudo. Tes Loadouts ne sont pas modifiés (configuration de test séparée)."
lsusb -d 1b1c:1be3 >/dev/null || { echo "Nouvelle souris absente : branche-la puis relance."; exit 1; }
if lsusb -d 1b1c:1b8b >/dev/null; then
    echo
    echo "Débranche l'ANCIENNE souris : ADDR ne pilote qu'une souris à la fois et choisirait l'ancienne."
    echo "Utilise la nouvelle pendant tout le test. Appuie sur Entrée une fois débranchée."
    read -r
    if lsusb -d 1b1c:1b8b >/dev/null; then
        echo "L'ancienne souris est toujours branchée."
        exit 1
    fi
fi
if pgrep -x ckb-next-daemon >/dev/null; then
    echo "Arrête ckb-next d'abord."
    exit 1
fi

echo "Compilation…"
if ! cargo build -q -p addr-daemon -p addr-cli > "$OUT/build.log" 2>&1; then
    echo "Échec de compilation (outputs/build.log)"
    exit 1
fi
systemctl --user stop addrd
RUST_LOG=debug timeout 1200 "$ADDRD" > "$OUT/addrd.log" 2>&1 &
DPID=$!
sleep 2
if ! kill -0 "$DPID" 2>/dev/null; then
    echo "Le démon n'a pas démarré (outputs/addrd.log)"
    exit 1
fi
log "FixedButtons : $(busctl --user get-property io.github.adamrse.Addr /io/github/adamrse/Addr io.github.adamrse.Addr1 FixedButtons 2>&1)"

check "Loadout vide : mode matériel attendu"

ask "Loadout vide" \
    "Appuie 1 fois sur le bouton DPI le plus proche de la molette. Rien d'autre." \
    "Le DPI a-t-il changé comme d'habitude (témoin ou vitesse du pointeur) ?"

apply "$ADDR" bind side_1 key b
ask "remap d'un latéral (mode matériel)" \
    "Clique dans ce terminal, puis appuie 1 fois sur le latéral 1, puis 1 fois sur le latéral 2." \
    "Le terminal a-t-il reçu « b » (latéral 1) puis « é » (latéral 2, comme d'habitude) ?"

apply "$ADDR" dpi stages 800:#00ff00 1600:#0000ff 3200
check "paliers 800/1600/3200 : mode logiciel et DPI 800 attendus"

ask "latéraux en mode logiciel" \
    "Clique dans ce terminal, appuie 1 fois sur le latéral 1, puis 1 fois sur le latéral 2. Bouge la souris, fais un clic gauche." \
    "« b » puis « é » sont apparus, et pointeur + clic gauche fonctionnent ?"

ask "DPI arrière (palier suivant)" \
    "Appuie 1 fois sur le bouton DPI le plus en arrière, puis bouge la souris." \
    "Le pointeur est-il devenu plus rapide ?"

ask "DPI avant (retour au palier 1)" \
    "Appuie 1 fois sur le bouton DPI le plus proche de la molette, puis bouge la souris." \
    "Le pointeur est-il redevenu lent ?"

apply "$ADDR" rgb set all '#ff0000'
ask "couleurs" \
    "Regarde la souris." \
    "Avant, logo, molette et côté sont rouges, et le témoin DPI est vert ?"

ask "couleur du témoin DPI" \
    "Appuie 1 fois sur le bouton DPI le plus en arrière, puis regarde le témoin DPI." \
    "Le témoin DPI est-il devenu bleu ?"

apply "$ADDR" bind dpi_up dpi shift 400
N=$((N + 1))
echo
echo "== Essai $N/$TOTAL : DPI temporaire"
echo "   MAINTIENS le bouton DPI le plus proche de la molette, et appuie sur Entrée au clavier PENDANT que tu le tiens."
read -r
log "Essai $N DPI temporaire (maintenu, 400 attendu) -> $(state)"
read -r -p "   Relâche le bouton, puis Entrée. " _
log "Essai $N DPI temporaire (relâché, 1600 attendu) -> $(state)"

apply "$ADDR" rgb reset
ask "retour à l'éclairage de la souris" \
    "Regarde la souris." \
    "L'éclairage d'origine de la souris est-il revenu (plus de rouge partout) ?"

apply "$ADDR" polling set 500
sleep 3
check "polling 500 Hz : reconnexion puis Loadout réappliqué (mode logiciel attendu)"

apply "$ADDR" polling set 1000
sleep 3
apply "$ADDR" polling unset
apply "$ADDR" dpi reset
apply "$ADDR" unbind dpi_up
sleep 1
check "Loadout sans DPI : mode matériel attendu"

ask "retour au mode matériel" \
    "Appuie 1 fois sur le bouton DPI le plus proche de la molette, regarde la souris." \
    "Comportement normal (éclairage d'origine, le bouton DPI change le DPI) ?"

echo
echo "Fin des essais. Tu peux rebrancher l'ancienne souris."
