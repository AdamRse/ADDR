#!/bin/sh
# Retire ce qu'installe scripts/install-user.sh (sans sudo). Vos Loadouts
# (~/.config/addr) sont conservés.
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Lancez ce script SANS sudo." >&2
    exit 1
fi

BIN_DIR="$HOME/.local/bin"
UNIT="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user/addrd.service"

systemctl --user disable --now addrd.service 2>/dev/null || true
rm -f "$UNIT" "$BIN_DIR/addrd" "$BIN_DIR/addr"
systemctl --user daemon-reload
echo "ADDR retiré pour l'utilisateur (Loadouts conservés dans ~/.config/addr)."
