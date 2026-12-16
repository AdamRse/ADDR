#!/bin/sh
# Vérifie le paquet .deb dans un conteneur Docker vierge (sans sudo, réseau requis pour apt) :
# dépendances par apt, puis installation par dpkg -i (comme l'utilisateur), fichiers,
# binaires, service, ckb-next coupé puis rétabli, mises à jour (plus récente, plus
# ancienne refusée, même version), et désinstallation complète par
# addr-uninstall sans aucun fichier laissé ni trace dans dpkg.
#   scripts/test-deb.sh [PAQUET.deb] [IMAGE]
# Par défaut : le paquet de target/deb/ et l'image de la distribution qui l'a construit.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
DEB=${1:-$(ls -t "$ROOT"/target/deb/addr_*.deb 2>/dev/null | head -n 1)}
[ -f "${DEB:-}" ] || { echo "Aucun paquet : lancez d'abord scripts/build-deb.sh" >&2; exit 1; }
# shellcheck disable=SC1091
IMAGE=${2:-$(. /etc/os-release && echo "$ID:$VERSION_ID")}
command -v docker >/dev/null || { echo "Docker est requis" >&2; exit 1; }

echo "Paquet : $DEB"
echo "Image  : $IMAGE"
DEB_DIR=$(CDPATH= cd -- "$(dirname -- "$DEB")" && pwd)
docker run --rm -i -e DEBIAN_FRONTEND=noninteractive \
    -v "$DEB_DIR:/pkg:ro" "$IMAGE" sh -s "$(basename "$DEB")" <<'EOF'
set -eu
DEB="/pkg/$1"
fail() { echo "ÉCHEC : $*" >&2; exit 1; }
ok() { echo "  ok  $*"; }

# Inventaire du système, hors fichiers tenus par apt/dpkg et journaux.
snapshot() {
    find / -xdev \( -path /proc -o -path /sys -o -path /dev -o -path /tmp -o -path /pkg \
        -o -path /var/lib/dpkg -o -path /var/lib/apt -o -path /var/cache -o -path /var/log \
        -o -path /root \) -prune -o -print | sort
}

echo "== Installation"
apt-get update -qq >/dev/null
# Dépendances déjà présentes sur un bureau Ubuntu, absentes de l'image Docker.
DEPS=$(dpkg-deb -f "$DEB" Depends | sed 's/([^)]*)//g; s/,/ /g')
# shellcheck disable=SC2086
apt-get install -y -qq --no-install-recommends $DEPS >/dev/null 2>&1 || apt-get install -y $DEPS
# Faux ckb-next activé, utilisateur avec ses Loadouts : doivent survivre au cycle complet.
printf '[Service]\nExecStart=/bin/true\n[Install]\nWantedBy=multi-user.target\n' \
    > /etc/systemd/system/ckb-next-daemon.service
systemctl enable ckb-next-daemon >/dev/null 2>&1
useradd -m tester
mkdir -p /home/tester/.config/addr /home/tester/.local/bin /etc/udev/rules.d && echo 'x' > /home/tester/.config/addr/config.toml
# Référence : une installation puis purge (dossiers communs créés une fois pour toutes).
dpkg -i "$DEB" >/dev/null 2>&1
dpkg --purge addr >/dev/null
[ "$(systemctl is-enabled ckb-next-daemon)" = enabled ] || fail "ckb-next non rétabli par la purge"
snapshot > /tmp/before

echo "== Réinstallation sur un système propre (dpkg -i)"
dpkg -i "$DEB" >/tmp/dpkg.log 2>&1 || { cat /tmp/dpkg.log; fail "dpkg -i"; }
dpkg -s addr | grep -q '^Status: install ok installed' || fail "paquet non installé"
ok "dpkg : installé"

for f in /usr/bin/addr /usr/bin/addrd /usr/bin/addr-gui /usr/bin/addr-uninstall \
    /usr/lib/udev/rules.d/70-addr.rules /usr/lib/systemd/user/addrd.service \
    /usr/lib/systemd/user/addr-autostart.target \
    /usr/share/applications/io.github.adamrse.Addr.desktop \
    /etc/xdg/autostart/io.github.adamrse.Addr-autostart.desktop \
    /usr/share/icons/hicolor/256x256/apps/io.github.adamrse.Addr.png \
    /usr/share/metainfo/io.github.adamrse.Addr.metainfo.xml /usr/share/doc/addr/copyright \
    /usr/share/gnome-shell/extensions/addr-window@adamrse.github.io/metadata.json \
    /usr/share/gnome-shell/extensions/addr-window@adamrse.github.io/extension.js; do
    [ -e "$f" ] || fail "fichier manquant : $f"
done
ok "fichiers présents"

for b in addr addrd addr-gui; do
    if ldd "/usr/bin/$b" | grep -q 'not found'; then ldd "/usr/bin/$b"; fail "$b : bibliothèque manquante"; fi
done
# Bibliothèques chargées à l'exécution par la fenêtre (Wayland).
for lib in libwayland-client.so.0 libwayland-cursor.so.0; do
    ldconfig -p | grep -q "$lib" || fail "$lib absente"
done
ok "bibliothèques résolues"

grep -q '^ExecStart=/usr/bin/addrd$' /usr/lib/systemd/user/addrd.service || fail "ExecStart du service"
grep -q '^Exec=/usr/bin/addr-gui$' /usr/share/applications/io.github.adamrse.Addr.desktop || fail "Exec du .desktop"
grep -q '^Exec=/usr/bin/addr-gui --autostart$' /etc/xdg/autostart/io.github.adamrse.Addr-autostart.desktop || fail "Exec de l'entrée autostart"
[ "$(systemctl --global is-enabled addr-autostart.target)" = enabled ] || fail "démarrage automatique non activé pour les utilisateurs"
[ ! -e /etc/systemd/user/default.target.wants/addrd.service ] || fail "ancien lien direct vers le démon"
ok "service utilisateur activé pour tous, chemins /usr/bin"

[ "$(systemctl is-enabled ckb-next-daemon)" = disabled ] || fail "ckb-next toujours activé"
grep -q 'arrêté et désactivé' /tmp/dpkg.log || fail "message ckb-next absent"
ok "ckb-next désactivé automatiquement"

# udevadm verify n'existe que depuis systemd 253 (absent d'Ubuntu 22.04, image de la CI).
if udevadm verify --help >/dev/null 2>&1; then
    udevadm verify /usr/lib/udev/rules.d/70-addr.rules >/dev/null 2>&1 || fail "règle udev invalide"
    ok "règle udev valide"
else
    ok "règle udev non vérifiée (udevadm verify absent de cette version de systemd)"
fi

export HOME=/tmp/home XDG_CONFIG_HOME=/tmp/home/.config
mkdir -p "$HOME"
addr --version | grep -q "$(dpkg-query -W -f '${Version}' addr)" || fail "addr --version"
addr probe --no-hid >/dev/null 2>&1 || true   # pas de souris dans le conteneur : il doit juste démarrer
addr loadout list | grep -q default || fail "addr loadout list"
addr layout label KEY_Q --layout fr | grep -q A || fail "addr layout (xkb-data)"
ok "addr fonctionne (Loadouts, layouts)"
# Sans bus de session, addrd doit s'arrêter seul avec une erreur (pas de blocage).
code=0
timeout 10 addrd >/dev/null 2>&1 || code=$?
[ "$code" -ne 124 ] || fail "addrd bloqué sans bus de session"
ok "addrd démarre et s'arrête proprement sans session (code $code)"
rm -rf /tmp/home

echo "== Mises à jour (paquet plus récent, plus ancien, même version)"
# Copie du paquet sous une version plus récente (contrôle et preinst modifiés).
V=$(dpkg-deb -f "$DEB" Version)
NEWV="$V+test1"
dpkg-deb -R "$DEB" /tmp/repack
sed -i "s/^Version: .*/Version: $NEWV/" /tmp/repack/DEBIAN/control
sed -i "s|^    new=\".*\"|    new=\"$NEWV\"|" /tmp/repack/DEBIAN/preinst
dpkg-deb --root-owner-group -b /tmp/repack /tmp/newer.deb >/dev/null
rm -rf /tmp/repack
# Installation d'avant la cible addr-autostart.target (<= 0.2.0) : lien direct vers le démon.
systemctl --global disable addr-autostart.target >/dev/null 2>&1
mkdir -p /etc/systemd/user/default.target.wants
ln -sf /usr/lib/systemd/user/addrd.service /etc/systemd/user/default.target.wants/addrd.service
dpkg -i /tmp/newer.deb >/tmp/up.log 2>&1 </dev/null || { cat /tmp/up.log; fail "mise à jour"; }
[ ! -e /etc/systemd/user/default.target.wants/addrd.service ] || fail "ancien lien gardé par la mise à jour"
[ "$(dpkg-query -W -f '${Version}' addr)" = "$NEWV" ] || fail "version après mise à jour"
grep -q "mise à jour $V → $NEWV" /tmp/up.log || { cat /tmp/up.log; fail "message de mise à jour"; }
[ "$(systemctl --global is-enabled addr-autostart.target)" = enabled ] || fail "démarrage automatique désactivé par la mise à jour"
[ "$(systemctl is-enabled ckb-next-daemon)" = disabled ] || fail "ckb-next réactivé par la mise à jour"
ok "mise à jour $V → $NEWV"
if dpkg -i "$DEB" >/tmp/down.log 2>&1 </dev/null; then fail "retour à une version plus ancienne accepté"; fi
grep -q "version installée ($NEWV) est plus récente que ce paquet ($V)" /tmp/down.log || { cat /tmp/down.log; fail "message de refus"; }
dpkg -s addr | grep -q '^Status: install ok installed' || fail "paquet abîmé par le refus"
[ "$(dpkg-query -W -f '${Version}' addr)" = "$NEWV" ] || fail "version changée par le refus"
[ -x /usr/bin/addrd ] || fail "fichiers retirés par le refus"
ok "version plus ancienne refusée, installation intacte"
dpkg -i /tmp/newer.deb >/tmp/same.log 2>&1 </dev/null || { cat /tmp/same.log; fail "réinstallation"; }
grep -q "réinstallation de la version $NEWV" /tmp/same.log || { cat /tmp/same.log; fail "message de réinstallation"; }
ok "même version réinstallée (sans terminal, sans question)"
rm -f /tmp/newer.deb

echo "== Désinstallation complète (addr-uninstall)"
# Fichiers d'une installation de développement de l'utilisateur qui lance sudo.
touch /home/tester/.local/bin/addrd /etc/udev/rules.d/70-addr.rules
SUDO_USER=tester addr-uninstall </dev/null >/tmp/uninstall.log 2>&1 || { cat /tmp/uninstall.log; fail "addr-uninstall"; }
! dpkg-query -W addr >/dev/null 2>&1 || fail "addr encore connu de dpkg"
[ ! -e /etc/systemd/user/default.target.wants/addrd.service ] || fail "lien d'activation laissé"
[ ! -e /etc/systemd/user/default.target.wants/addr-autostart.target ] || fail "lien du démarrage automatique laissé"
[ ! -e /etc/xdg/autostart/io.github.adamrse.Addr-autostart.desktop ] || fail "entrée autostart de l'interface laissée"
[ "$(systemctl is-enabled ckb-next-daemon)" = enabled ] || fail "ckb-next non rétabli"
grep -q 'Loadouts conservés' /tmp/uninstall.log || fail "Loadouts non conservés sans terminal"
ok "paquet purgé, ckb-next rétabli, Loadouts conservés"
snapshot > /tmp/after
if ! diff /tmp/before /tmp/after; then fail "fichiers laissés ou retirés par la désinstallation (ci-dessus)"; fi
ok "aucun fichier laissé"

echo "Paquet vérifié : installation par dpkg, fonctionnement de base et désinstallation complète propres."
EOF
