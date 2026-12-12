#!/bin/bash
# Protocole de test : intensité des LED (par zone et générale), Scimitar 1b1c:1b8b.
# Configuration de test séparée (outputs/cfg) : tes Loadouts ne sont pas touchés.
# Le démon installé est arrêté pendant le test et relancé à la fin (même après Ctrl+C) ;
# il réapplique alors tes propres couleurs.
set -u
cd "$(dirname "$0")/../.."
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/led-brightness-result.log
mkdir -p "$OUT"
: > "$RES"
: > "$OUT/cli.log"
export XDG_CONFIG_HOME=$OUT/cfg
rm -rf "$XDG_CONFIG_HOME"
ADDR=$ROOT/target/debug/addr
ADDRD=$ROOT/target/debug/addrd
GUI=$ROOT/target/debug/addr-gui
DPID=
GPID=

cleanup() {
    [ -n "$GPID" ] && kill "$GPID" 2>/dev/null && wait "$GPID" 2>/dev/null
    [ -n "$DPID" ] && kill "$DPID" 2>/dev/null && wait "$DPID" 2>/dev/null
    systemctl --user start addrd 2>/dev/null
    echo
    echo "Démon installé relancé (tes couleurs reviennent). Résultats : outputs/led-brightness-result.log."
    echo "Préviens l'agent."
}
trap cleanup EXIT
trap 'exit 130' INT TERM

log() { echo "$*" >> "$RES"; }

# Temps CPU (ticks) consommé par un processus.
ticks() { awk '{print $14 + $15}' "/proc/$1/stat" 2>/dev/null || echo 0; }

N=0
TOTAL=8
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
apply() {
    "$@" >> "$OUT/cli.log" 2>&1
    sleep 0.7
}

echo "But : vérifier l'intensité des LED (ligne de commande puis interface). Durée : ~4 min."
echo "Pas de sudo. Tes Loadouts ne sont pas modifiés (configuration de test séparée)."
lsusb -d 1b1c:1b8b >/dev/null || { echo "Souris 1b1c:1b8b absente : branche-la puis relance."; exit 1; }
if pgrep -x ckb-next-daemon >/dev/null; then
    echo "Arrête ckb-next d'abord."
    exit 1
fi
if pgrep -x addr-gui >/dev/null; then
    echo "Ferme l'interface ADDR (et son icône près de l'horloge) d'abord."
    exit 1
fi

echo "Compilation…"
if ! cargo build -q -p addr-daemon -p addr-cli -p addr-gui > "$OUT/build.log" 2>&1; then
    echo "Échec de compilation (outputs/build.log)."
    exit 1
fi
systemctl --user stop addrd 2>/dev/null
RUST_LOG=debug timeout 900 "$ADDRD" > "$OUT/addrd.log" 2>&1 &
DPID=$!
sleep 2

# Point de départ : les 5 zones en rouge, pleine intensité.
apply "$ADDR" rgb set all '#ff0000'
apply "$ADDR" rgb set dpi '#ff0000'
ask "Départ" "Regarde la souris : avant, molette, indicateur DPI, côté et logo." \
    "Toutes les LED sont-elles rouges et bien vives ?"

apply "$ADDR" rgb brightness all 15
apply "$ADDR" rgb brightness dpi 15
ask "Intensité 15 %" "Regarde la souris (rien à toucher)." \
    "Toutes les LED sont-elles toujours rouges mais nettement plus sombres ?"

apply "$ADDR" rgb brightness logo 100
ask "Logo seul à 100 %" "Regarde le logo (à l'arrière) puis les autres zones." \
    "Le logo est-il redevenu vif, les autres zones restant sombres ?"

apply "$ADDR" rgb brightness all 0
apply "$ADDR" rgb brightness dpi 0
ask "Intensité 0 %" "Regarde la souris." "Toutes les LED sont-elles éteintes ?"

apply "$ADDR" rgb brightness all 100
apply "$ADDR" rgb brightness dpi 100
"$ADDR" rgb >> "$OUT/cli.log" 2>&1

echo
echo "L'interface va s'ouvrir sur la page RGB (elle se ferme seule à la fin du test)."
ADDR_GUI_PAGE=rgb timeout 600 "$GUI" > "$OUT/gui.log" 2>&1 &
GPID=$!
sleep 3

ask "Intensité générale en direct" \
    "Dans l'interface, sous les zones, fais glisser lentement le curseur « Intensité générale » de droite à gauche, puis de gauche à droite." \
    "Les LED suivent-elles le curseur en direct, sans à-coup ni retard après avoir lâché ?"

ask "Zone seule" \
    "Mets « Intensité générale » vers 30 %, puis fais glisser à fond à droite le curseur « Intensité » de la ligne Molette." \
    "Seule la molette redevient vive, et « Intensité générale » affiche « variable » ?"

ask "Le dernier réglage prévaut" \
    "Fais glisser « Intensité générale » vers 50 %." \
    "Toutes les zones, molette comprise, passent-elles à la même intensité (50 %) ?"

ask "Aperçu" \
    "Compare l'aperçu de la souris (à gauche) et les pastilles de couleur des lignes avec la vraie souris." \
    "L'aperçu et les pastilles sont-ils assombris comme les LED ?"

echo
echo "Mesure de la consommation au repos : ne touche à rien pendant 5 secondes…"
d0=$(ticks "$DPID"); g0=$(ticks "$GPID")
sleep 5
log "CPU au repos sur 5 s (ticks, 100/s) : démon $(( $(ticks "$DPID") - d0 )), interface $(( $(ticks "$GPID") - g0 ))"
echo
echo "Bilan :"
cat "$RES"
