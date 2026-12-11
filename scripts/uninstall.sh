#!/bin/sh
# Retire la règle udev installée par install.sh. À lancer avec sudo.
# Paquet .deb : sudo apt remove addr (ce script ne le concerne pas).
set -eu

if [ "$(id -u)" -ne 0 ]; then
    echo "Ce script doit être lancé avec sudo : sudo $0" >&2
    exit 1
fi

rm -f /etc/udev/rules.d/70-addr.rules
udevadm control --reload-rules
udevadm trigger --action=change --subsystem-match=hidraw --subsystem-match=input --subsystem-match=misc
echo "ADDR désinstallé (règle udev retirée)."
