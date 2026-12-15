# Fonctions communes aux protocoles de test guidés (à sourcer, pas à lancer).
#
#   #!/bin/bash
#   SLUG=mon-sujet TOTAL=5
#   . "$(dirname "$0")/lib.sh"
#   restore() { ...; }          # facultatif : rétablit l'état d'origine (appelé même après Ctrl+C)
#   state() { ...; }            # facultatif : relevé automatique ajouté à chaque réponse
#   need_mouse 1be3; need_no_ckb; test_config
#   ask "titre" "action à faire" "question fermée ?"
#
# Fournit ROOT (racine du dépôt, dossier courant), OUT (outputs/), RES (fichier de résultats).
# Le bilan est affiché à la fin, avec la consigne de prévenir l'agent.

set -u
cd "$(dirname "${BASH_SOURCE[0]}")/../.." || exit 1
ROOT=$PWD
OUT=$ROOT/outputs
RES=$OUT/${SLUG:?SLUG non défini}-result.log
TOTAL=${TOTAL:-?}
N=0
mkdir -p "$OUT"
: > "$RES"

restore() { :; }
state() { :; }

_finish() {
    restore
    echo
    echo "== Bilan"
    cat "$RES"
    echo
    echo "Résultats : outputs/$SLUG-result.log. Préviens l'agent."
}
trap _finish EXIT
trap 'exit 130' INT TERM

# Ajoute une ligne au fichier de résultats.
log() { echo "$*" >> "$RES"; }

_step() {
    N=$((N + 1))
    echo
    echo "== Essai $N/$TOTAL : $1"
}

# ask "titre" "action" "question" : réponse o/n, commentaire facultatif si ce n'est pas « o ».
ask() {
    _step "$1"
    echo "   $2"
    local a c=""
    read -r -p "   $3 (o/n) " a
    [ "$a" != o ] && read -r -p "   Commentaire (facultatif) : " c
    log "Essai $N $1 -> $a $c | $(state)"
}

# measure "titre" "action" "question" : réponse libre (une valeur mesurée).
measure() {
    _step "$1"
    echo "   $2"
    local v
    read -r -p "   $3 : " v
    log "Essai $N $1 -> $v | $(state)"
}

# check "titre" : relevé automatique, sans question.
check() {
    _step "$1 (automatique)"
    log "Essai $N $1 -> $(state)"
}

# run cmd… : lance une commande, sortie dans outputs/run.log.
run() { "$@" >> "$OUT/run.log" 2>&1; }

# need_mouse 1b8b|1be3 : arrête le script si cette souris n'est pas branchée.
need_mouse() {
    lsusb -d "1b1c:$1" > /dev/null || {
        echo "Souris 1b1c:$1 absente : branche-la puis relance."
        exit 1
    }
}

# need_no_ckb : arrête le script si ckb-next tourne.
need_no_ckb() {
    if pgrep -x ckb-next-daemon > /dev/null; then
        echo "Arrête ckb-next d'abord."
        exit 1
    fi
}

# test_config : configuration ADDR vide dans outputs/cfg (les vrais Loadouts ne sont pas touchés).
test_config() {
    export XDG_CONFIG_HOME=$OUT/cfg
    rm -rf "$XDG_CONFIG_HOME"
}
