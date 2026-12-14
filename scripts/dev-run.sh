#!/usr/bin/env bash
# Lance la version de développement (démon + interface) à côté du paquet .deb installé,
# sans rien installer ni désinstaller :
#   - le démon du paquet est arrêté le temps de l'essai, puis relancé à la sortie
#     (Entrée, Ctrl+C ou fermeture du terminal) ;
#   - la configuration est une COPIE de ~/.config/addr (.tmp/dev-xdg/addr), conservée
#     d'un essai à l'autre : la version dev ne peut pas abîmer celle du paquet.
#
# Usage :
#   scripts/dev-run.sh                lance démon + interface dev (compile d'abord)
#   scripts/dev-run.sh --reset        idem, en recopiant d'abord la configuration réelle
#   scripts/dev-run.sh --real-config  idem, sur la vraie ~/.config/addr (sauvegardée avant)
#   scripts/dev-run.sh cli <args>     CLI dev sur la même configuration (démon dev lancé)
# Journaux du démon et de l'interface affichés dans ce terminal (RUST_LOG=debug pour le détail).
set -euo pipefail

if [ "$(id -u)" -eq 0 ]; then
    echo "Lancez ce script SANS sudo." >&2
    exit 1
fi

ROOT=$(cd -- "$(dirname -- "$0")/.." && pwd)
REAL_CONFIG="${XDG_CONFIG_HOME:-$HOME/.config}"
DEV_XDG="$ROOT/.tmp/dev-xdg"
BIN="$ROOT/target/debug"
SERVICE=addrd.service
DBUS_NAME=io.github.adamrse.Addr

MODE=run
RESET=0
REAL=0
case "${1:-}" in
    cli) MODE=cli; shift ;;
    --reset) RESET=1 ;;
    --real-config) REAL=1 ;;
    "") ;;
    *) sed -n '9,14p' "$0" >&2; exit 2 ;;
esac

# Dossier de configuration factice : tout ~/.config par liens (thème, disposition clavier
# kxkbrc…), sauf addr qui est une copie.
prepare_dev_xdg() {
    mkdir -p "$DEV_XDG"
    for entry in "$REAL_CONFIG"/* "$REAL_CONFIG"/.[!.]*; do
        [ -e "$entry" ] || continue
        name=$(basename -- "$entry")
        [ "$name" = addr ] && continue
        [ -e "$DEV_XDG/$name" ] || ln -s "$entry" "$DEV_XDG/$name"
    done
    if [ "$RESET" -eq 1 ] || [ ! -d "$DEV_XDG/addr" ]; then
        rm -rf "$DEV_XDG/addr"
        if [ -d "$REAL_CONFIG/addr" ]; then
            cp -a "$REAL_CONFIG/addr" "$DEV_XDG/addr"
            echo "Configuration copiée : $REAL_CONFIG/addr → $DEV_XDG/addr"
        fi
    fi
}

if [ "$REAL" -eq 1 ]; then
    CONFIG_HOME="$REAL_CONFIG"
else
    CONFIG_HOME="$DEV_XDG"
fi

if [ "$MODE" = cli ]; then
    [ -x "$BIN/addr" ] || { echo "Lancez d'abord scripts/dev-run.sh (compilation)." >&2; exit 1; }
    # La CLI dev lit la copie, sauf si le démon dev tourne sur la vraie configuration.
    if pgrep -f "^$BIN/addrd" >/dev/null && tr '\0' '\n' < "/proc/$(pgrep -f "^$BIN/addrd" | head -1)/environ" \
        | grep -qx "XDG_CONFIG_HOME=$REAL_CONFIG"; then
        CONFIG_HOME="$REAL_CONFIG"
    fi
    XDG_CONFIG_HOME="$CONFIG_HOME" exec "$BIN/addr" "$@"
fi

# --- Prérequis ---
if ! lsusb -d 1b1c:1b8b >/dev/null 2>&1 && ! lsusb -d 1b1c:1be3 >/dev/null 2>&1; then
    echo "Attention : souris Scimitar non détectée, le démon attendra son branchement."
fi
if pgrep -x addr-gui >/dev/null; then
    echo "L'interface ADDR (version installée) est ouverte."
    echo "Fermez-la (icône de la zone de notification → Quitter), puis appuyez sur Entrée."
    read -r _
fi

echo "== Compilation de la version dev (debug) =="
cd "$ROOT"
cargo build -p addr-daemon -p addr-gui -p addr-cli

if [ "$REAL" -eq 1 ]; then
    BACKUP="$ROOT/.tmp/backup/config-$(date +%Y%m%d-%H%M%S)"
    mkdir -p "$BACKUP"
    [ -d "$REAL_CONFIG/addr" ] && cp -a "$REAL_CONFIG/addr" "$BACKUP/"
    echo "Vraie configuration utilisée, sauvegardée dans $BACKUP"
else
    prepare_dev_xdg
fi

# --- Remise en état à la sortie, même après Ctrl+C ---
WAS_ACTIVE=0
systemctl --user is-active --quiet "$SERVICE" && WAS_ACTIVE=1
DAEMON_PID=""
GUI_PID=""
cleanup() {
    trap - EXIT INT TERM HUP
    echo
    echo "== Arrêt de la version dev =="
    [ -n "$GUI_PID" ] && kill "$GUI_PID" 2>/dev/null || true
    [ -n "$DAEMON_PID" ] && kill "$DAEMON_PID" 2>/dev/null || true
    [ -n "$DAEMON_PID" ] && wait "$DAEMON_PID" 2>/dev/null || true
    if [ "$WAS_ACTIVE" -eq 1 ]; then
        systemctl --user start "$SERVICE" && echo "Démon de la version installée relancé."
    fi
}
trap cleanup EXIT
trap 'exit 130' INT TERM HUP

if [ "$WAS_ACTIVE" -eq 1 ]; then
    systemctl --user stop "$SERVICE"
    echo "Démon de la version installée arrêté (relancé à la fin)."
fi

echo "== Démarrage du démon dev =="
XDG_CONFIG_HOME="$CONFIG_HOME" "$BIN/addrd" &
DAEMON_PID=$!
if ! timeout 10 gdbus wait --session "$DBUS_NAME" || ! kill -0 "$DAEMON_PID" 2>/dev/null; then
    echo "Le démon dev n'a pas démarré (voir son journal ci-dessus)." >&2
    exit 1
fi

echo "== Ouverture de l'interface dev =="
XDG_CONFIG_HOME="$CONFIG_HOME" ADDR_GUI_REPLACE=1 "$BIN/addr-gui" &
GUI_PID=$!

cat <<EOF

Version dev en marche (configuration : $CONFIG_HOME/addr).
  - CLI dev dans un autre terminal : scripts/dev-run.sh cli <commande>
  - Évitez l'option « Démarrer avec la session » des Réglages : elle agit sur la version installée.

Appuyez sur Entrée (ou Ctrl+C) pour tout arrêter et revenir à la version installée.
EOF
read -r _ || true
