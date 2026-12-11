#!/bin/sh
# Installation depuis les sources, partie système : règle udev. À lancer avec sudo.
# Binaires et service utilisateur : scripts/install-user.sh (sans sudo).
# Inutile si le paquet .deb est installé (il fournit déjà la règle).
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Ce script doit être lancé avec sudo : sudo $0" >&2
    exit 1
fi

if dpkg-query -W -f '${Status}' addr 2>/dev/null | grep -q 'ok installed'; then
    echo "Le paquet addr est installé : il fournit déjà la règle udev, rien à faire."
    exit 0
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
