#!/bin/sh
# Installe ADDR pour l'utilisateur courant, sans sudo : compile, copie `addr` et `addrd`
# dans ~/.local/bin, installe le service systemd utilisateur, l'active et le (re)démarre.
# À relancer après chaque modification du code. La règle udev reste à installer une fois
# avec : sudo scripts/install.sh
set -eu

if [ "$(id -u)" -eq 0 ]; then
    echo "Ce script s'installe pour votre utilisateur : lancez-le SANS sudo." >&2
    exit 1
fi

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
BIN_DIR="$HOME/.local/bin"
UNIT_DIR="${XDG_CONFIG_HOME:-$HOME/.config}/systemd/user"

cd "$ROOT"
cargo build --release -p addr-daemon -p addr-cli

install -D -m 0755 target/release/addrd "$BIN_DIR/addrd"
install -D -m 0755 target/release/addr "$BIN_DIR/addr"
mkdir -p "$UNIT_DIR"
sed "s|@BINDIR@|$BIN_DIR|g" packaging/systemd/addrd.service > "$UNIT_DIR/addrd.service"
echo "Installé : $BIN_DIR/addr, $BIN_DIR/addrd, $UNIT_DIR/addrd.service"

systemctl --user daemon-reload
systemctl --user enable addrd.service
# restart : prend le nouveau binaire si le démon tournait déjà.
systemctl --user restart addrd.service
echo "Démon actif et lancé à chaque connexion. État : systemctl --user status addrd"

case ":$PATH:" in
    *":$BIN_DIR:"*) ;;
    *) echo "Attention : $BIN_DIR n'est pas dans votre PATH (ajoutez-le pour taper « addr »)." ;;
esac
