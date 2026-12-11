#!/bin/sh
# Vérifie le paquet .deb dans un conteneur Docker vierge (sans sudo, réseau requis pour apt) :
# installation par apt (dépendances résolues), fichiers, binaires, service, puis
# suppression complète (purge) sans aucun fichier laissé, et réinstallation.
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

echo "== Installation (avec dépendances)"
apt-get update -qq >/dev/null
apt-get install -y -qq "$DEB" >/dev/null 2>&1 || apt-get install -y "$DEB"
# Référence : dépendances installées, paquet retiré.
apt-get purge -y -qq addr >/dev/null
snapshot > /tmp/before

echo "== Réinstallation sur un système propre"
apt-get install -y -qq "$DEB" >/dev/null
dpkg -s addr | grep -q '^Status: install ok installed' || fail "paquet non installé"
ok "dpkg : installé"

for f in /usr/bin/addr /usr/bin/addrd /usr/bin/addr-gui \
    /usr/lib/udev/rules.d/70-addr.rules /usr/lib/systemd/user/addrd.service \
    /usr/share/applications/io.github.adamrse.Addr.desktop \
    /usr/share/icons/hicolor/scalable/apps/io.github.adamrse.Addr.svg \
    /usr/share/metainfo/io.github.adamrse.Addr.metainfo.xml /usr/share/doc/addr/copyright; do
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
[ "$(systemctl --global is-enabled addrd.service)" = enabled ] || fail "service non activé pour les utilisateurs"
ok "service utilisateur activé pour tous, chemins /usr/bin"

udevadm verify /usr/lib/udev/rules.d/70-addr.rules >/dev/null 2>&1 || fail "règle udev invalide"
ok "règle udev valide"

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

echo "== Suppression complète"
apt-get purge -y -qq addr >/dev/null
[ ! -e /etc/systemd/user/default.target.wants/addrd.service ] || fail "lien d'activation laissé"
snapshot > /tmp/after
if ! diff /tmp/before /tmp/after; then fail "fichiers laissés ou retirés par la purge (ci-dessus)"; fi
ok "aucun fichier laissé"

echo "Paquet vérifié : installation, fonctionnement de base et suppression propres."
EOF
