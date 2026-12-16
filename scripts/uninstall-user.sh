#!/bin/sh
# Retire ce qu'installe scripts/install-user.sh (sans sudo). Vos Loadouts
# (~/.config/addr) sont conservés. Si le paquet .deb est installé, son démon reprend la main.
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Lancez ce script SANS sudo." >&2
    exit 1
fi

BIN_DIR="$HOME/.local/bin"
UNIT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/systemd/user"
LEGACY_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_ID=io.github.adamrse.Addr

systemctl --user stop addrd.service 2>/dev/null || true
systemctl --user disable addr-autostart.target 2>/dev/null || true
rm -f "$UNIT_DIR/addrd.service" "$UNIT_DIR/addr-autostart.target" \
    "$LEGACY_DIR/addrd.service" "$LEGACY_DIR/default.target.wants/addrd.service" "$BIN_DIR/addrd" "$BIN_DIR/addr" "$BIN_DIR/addr-gui"
rm -rf "$DATA_DIR/gnome-shell/extensions/addr-window@adamrse.github.io"
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/$APP_ID-autostart.desktop"
rm -f "$DATA_DIR/applications/$APP_ID.desktop" "$DATA_DIR/icons/hicolor/256x256/apps/$APP_ID.png" "$DATA_DIR/icons/hicolor/scalable/apps/$APP_ID.svg"
systemctl --user daemon-reload
if dpkg-query -W -f '${Status}' addr 2>/dev/null | grep -q 'ok installed'; then
    systemctl --user start addrd.service && echo "Démon du paquet (/usr/bin/addrd) lancé."
fi
echo "ADDR retiré pour l'utilisateur (Loadouts conservés dans ~/.config/addr)."
