#!/bin/sh
# Installe ADDR pour l'utilisateur courant, sans sudo : compile, copie `addr`, `addrd` et
# `addr-gui` dans ~/.local/bin, ajoute ADDR au menu des applications, installe le service
# systemd utilisateur (~/.local/share/systemd/user, pour que les Réglages puissent masquer
# le démarrage automatique dans ~/.config), l'active et le (re)démarre.
# À relancer après chaque modification du code. La règle udev reste à installer une fois
# avec : sudo scripts/install.sh
# Le paquet .deb installé, cette installation le masquerait pour vous (~/.local/bin passe
# avant /usr/bin, votre service avant celui du paquet) : refusé sauf avec --force.
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Ce script s'installe pour votre utilisateur : lancez-le SANS sudo." >&2
    exit 1
fi

FORCE=0
case "${1:-}" in
    --force) FORCE=1 ;;
    "") ;;
    *) echo "Usage : $0 [--force]" >&2; exit 2 ;;
esac
if [ "$FORCE" -eq 0 ] && dpkg-query -W -f '${Status}' addr 2>/dev/null | grep -q 'ok installed'; then
    echo "Le paquet addr est installé : cette installation de développement le masquerait." >&2
    echo "Retirez-le (sudo dpkg -r addr) ou relancez avec --force." >&2
    exit 1
fi

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN_DIR="$HOME/.local/bin"
UNIT_DIR="${XDG_DATA_HOME:-$HOME/.local/share}/systemd/user"
# Emplacement et lien des versions <= 0.2.0, retirés.
LEGACY_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"
DATA_DIR="${XDG_DATA_HOME:-$HOME/.local/share}"
APP_ID=io.github.adamrse.Addr

cd "$ROOT"
cargo build --release -p addr-cli -p addr-gui
cargo build --profile daemon -p addr-daemon

install -D -m 0755 target/daemon/addrd "$BIN_DIR/addrd"
install -D -m 0755 target/release/addr "$BIN_DIR/addr"
install -D -m 0755 target/release/addr-gui "$BIN_DIR/addr-gui"
mkdir -p "$DATA_DIR/applications"
sed "s|@BINDIR@|$BIN_DIR|g" "packaging/desktop/$APP_ID.desktop" > "$DATA_DIR/applications/$APP_ID.desktop"
AUTOSTART_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/autostart"
mkdir -p "$AUTOSTART_DIR"
sed "s|@BINDIR@|$BIN_DIR|g" "packaging/desktop/$APP_ID-autostart.desktop" > "$AUTOSTART_DIR/$APP_ID-autostart.desktop"
install -D -m 0644 images/icons/app-256.png "$DATA_DIR/icons/hicolor/256x256/apps/$APP_ID.png"
# Extension GNOME Shell de détection de fenêtre (activée par addrd ; vue par GNOME à la
# prochaine ouverture de session).
GNOME_EXT=packaging/gnome/addr-window@adamrse.github.io
install -D -m 0644 -t "$DATA_DIR/gnome-shell/extensions/addr-window@adamrse.github.io" "$GNOME_EXT/metadata.json" "$GNOME_EXT/extension.js"
command -v update-desktop-database >/dev/null && update-desktop-database "$DATA_DIR/applications" || true
echo "Installé : $BIN_DIR/addr-gui, ADDR dans le menu des applications"
mkdir -p "$UNIT_DIR"
rm -f "$LEGACY_DIR/addrd.service" "$LEGACY_DIR/default.target.wants/addrd.service"
sed "s|@BINDIR@|$BIN_DIR|g" packaging/systemd/addrd.service > "$UNIT_DIR/addrd.service"
install -m 0644 packaging/systemd/addr-autostart.target "$UNIT_DIR/addr-autostart.target"
echo "Installé : $BIN_DIR/addr, $BIN_DIR/addrd, $UNIT_DIR/addrd.service"

systemctl --user daemon-reload
# Démarrage automatique : activé, sauf si l'utilisateur l'a coupé (cible masquée).
if [ "$(systemctl --user is-enabled addr-autostart.target 2>/dev/null)" != masked ]; then
    systemctl --user enable addr-autostart.target
fi
# restart : prend le nouveau binaire si le démon tournait déjà.
systemctl --user restart addrd.service
echo "Démon actif et lancé à chaque connexion. État : systemctl --user status addrd"

case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Attention : $BIN_DIR n'est pas dans votre PATH (ajoutez-le pour taper « addr »)." ;;
esac
