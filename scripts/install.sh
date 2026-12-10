#!/bin/sh
# Installe les fichiers système d'ADDR. À lancer avec sudo depuis la racine du dépôt.
# Règle udev uniquement. Binaires et service utilisateur : scripts/install-user.sh (sans sudo).
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Ce script doit être lancé avec sudo : sudo $0" >&2
    exit 1
fi

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
RULE_SRC="$ROOT/packaging/udev/70-addr.rules"
RULE_DST="/etc/udev/rules.d/70-addr.rules"

install -D -m 0644 "$RULE_SRC" "$RULE_DST"
echo "Règle udev installée : $RULE_DST"

# Recharge les règles et les réapplique aux périphériques déjà branchés.
udevadm control --reload-rules
udevadm trigger --action=change --subsystem-match=hidraw --subsystem-match=input --subsystem-match=misc
udevadm settle
echo "Règles rechargées. Vérification : ls -l /dev/hidraw* doit montrer un '+' (ACL) sur les nœuds de la souris."
