#!/bin/sh
# Désinstallation complète d'ADDR, sans rien laisser. À lancer avec sudo :
#   sudo addr-uninstall             (fourni par le paquet .deb)
#   sudo scripts/uninstall-all.sh   (depuis les sources)
# - démon arrêté pour toutes les sessions : la souris retrouve ses réglages d'origine ;
# - paquet purgé : plus aucune trace dans la base dpkg/apt (`dpkg -l addr` vide),
#   ckb-next rétabli s'il avait été coupé à l'installation ;
# - installation de développement retirée : règle udev de /etc, commandes, menu et
#   service de l'utilisateur qui lance sudo.
# Seule question : effacer aussi les Loadouts (~/.config/addr), non par défaut.
set -eu

UNIT=addrd.service
APP_ID=io.github.adamrse.Addr

if [ "$(id -u)" -ne 0 ]; then
    echo "Ce script doit être lancé avec sudo : sudo $0" >&2
    exit 1
fi

# Utilisateur qui a lancé sudo : fichiers de développement et Loadouts.
USER_NAME=${SUDO_USER:-}
[ "$USER_NAME" != root ] || USER_NAME=
USER_HOME=
if [ -n "$USER_NAME" ]; then
    USER_HOME=$(getent passwd "$USER_NAME" | cut -d: -f6)
fi

# Utilisateurs connectés (gestionnaire systemd utilisateur en cours).
session_users() {
    loginctl list-users --no-legend 2>/dev/null | awk '{print $2}' || true
}

# 1. Démon arrêté partout (paquet ou développement).
for user in $(session_users); do
    systemctl --user -M "$user@" stop "$UNIT" >/dev/null 2>&1 || true
done

# 2. Paquet purgé, y compris s'il ne reste que sa configuration (état « rc »).
if dpkg-query -W addr >/dev/null 2>&1; then
    dpkg --purge addr >/dev/null
    echo "Paquet addr purgé."
fi

# 3. Installation de développement (install.sh et install-user.sh).
rm -f /etc/udev/rules.d/70-addr.rules
if [ -n "$USER_HOME" ]; then
    systemctl --user -M "$USER_NAME@" disable addr-autostart.target >/dev/null 2>&1 || true
    # Unités (anciennes et nouvelles places), lien et masque du démarrage automatique.
    rm -f "$USER_HOME/.config/systemd/user/$UNIT" \
        "$USER_HOME/.config/systemd/user/default.target.wants/$UNIT" \
        "$USER_HOME/.config/systemd/user/addr-autostart.target" \
        "$USER_HOME/.config/systemd/user/default.target.wants/addr-autostart.target" \
        "$USER_HOME/.local/share/systemd/user/$UNIT" \
        "$USER_HOME/.local/share/systemd/user/addr-autostart.target" \
        "$USER_HOME/.local/bin/addr" "$USER_HOME/.local/bin/addrd" "$USER_HOME/.local/bin/addr-gui" \
        "$USER_HOME/.local/share/applications/$APP_ID.desktop" \
        "$USER_HOME/.config/autostart/$APP_ID-autostart.desktop" \
        "$USER_HOME/.local/share/icons/hicolor/256x256/apps/$APP_ID.png" \
        "$USER_HOME/.local/share/icons/hicolor/scalable/apps/$APP_ID.svg"
    rm -rf "$USER_HOME/.local/share/gnome-shell/extensions/addr-window@adamrse.github.io"
    systemctl --user -M "$USER_NAME@" daemon-reload >/dev/null 2>&1 || true
fi
if command -v udevadm >/dev/null 2>&1; then
    udevadm control --reload-rules 2>/dev/null || true
    udevadm trigger --action=change --subsystem-match=hidraw \
        --subsystem-match=input --subsystem-match=misc 2>/dev/null || true
fi

# 4. Loadouts : seule question, non par défaut (et sans terminal).
CONFIG="$USER_HOME/.config/addr"
if [ -n "$USER_HOME" ] && [ -d "$CONFIG" ]; then
    answer=n
    if [ -t 0 ]; then
        printf 'Supprimer aussi vos Loadouts et réglages (%s) ? [o/N] ' "$CONFIG"
        read -r answer || answer=n
    fi
    case "$answer" in
    [oOyY]*) rm -rf "$CONFIG" && echo "Loadouts supprimés." ;;
    *) echo "Loadouts conservés dans $CONFIG." ;;
    esac
fi
echo "ADDR est entièrement désinstallé."
