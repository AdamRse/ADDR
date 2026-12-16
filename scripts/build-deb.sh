#!/bin/sh
# Construit le paquet Debian/Ubuntu d'ADDR, sans sudo :
#   scripts/build-deb.sh             compile puis crée target/deb/addr_<version>_<arch>.deb
#   scripts/build-deb.sh --no-build  réutilise les binaires déjà compilés
# Installation : sudo dpkg -i target/deb/addr_<version>_<arch>.deb ; suppression : sudo addr-uninstall
# Le paquet dépend de la bibliothèque C de la machine qui le construit (D64).
set -eu
umask 022

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"

BUILD=1
case "${1:-}" in
    --no-build) BUILD=0 ;;
    "") ;;
    *) echo "Usage : $0 [--no-build]" >&2; exit 2 ;;
esac

for tool in dpkg-deb dpkg-shlibdeps; do
    command -v "$tool" >/dev/null || { echo "Outil manquant : $tool (paquet dpkg-dev)" >&2; exit 1; }
done

# Version du workspace ([workspace.package] de Cargo.toml).
VERSION=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
ARCH=$(dpkg --print-architecture)
APP_ID=io.github.adamrse.Addr
NAME="addr_${VERSION}_${ARCH}"
OUT="$ROOT/target/deb"
STAGE="$OUT/$NAME"

if [ "$BUILD" -eq 1 ]; then
    cargo build --release -p addr-cli -p addr-gui
    cargo build --profile daemon -p addr-daemon
fi
for bin in target/release/addr target/release/addr-gui target/daemon/addrd; do
    [ -x "$bin" ] || { echo "Binaire absent : $bin (relancez sans --no-build)" >&2; exit 1; }
done

rm -rf "$STAGE"
mkdir -p "$STAGE/DEBIAN"

# Fichiers installés (chemins standard des paquets : /usr/lib, /usr/share).
install -D -m 0755 target/release/addr "$STAGE/usr/bin/addr"
install -D -m 0755 target/daemon/addrd "$STAGE/usr/bin/addrd"
install -D -m 0755 target/release/addr-gui "$STAGE/usr/bin/addr-gui"
install -D -m 0755 scripts/uninstall-all.sh "$STAGE/usr/bin/addr-uninstall"
install -D -m 0644 packaging/udev/70-addr.rules "$STAGE/usr/lib/udev/rules.d/70-addr.rules"
mkdir -p "$STAGE/usr/lib/systemd/user" "$STAGE/usr/share/applications"
sed "s|@BINDIR@|/usr/bin|g" packaging/systemd/addrd.service > "$STAGE/usr/lib/systemd/user/addrd.service"
install -m 0644 packaging/systemd/addr-autostart.target "$STAGE/usr/lib/systemd/user/addr-autostart.target"
sed "s|@BINDIR@|/usr/bin|g" "packaging/desktop/$APP_ID.desktop" > "$STAGE/usr/share/applications/$APP_ID.desktop"
# Interface cachée à l'ouverture de session (elle décide seule de rester) ; fichier de /etc
# donc déclaré conffile.
mkdir -p "$STAGE/etc/xdg/autostart"
sed "s|@BINDIR@|/usr/bin|g" "packaging/desktop/$APP_ID-autostart.desktop" > "$STAGE/etc/xdg/autostart/$APP_ID-autostart.desktop"
echo "/etc/xdg/autostart/$APP_ID-autostart.desktop" > "$STAGE/DEBIAN/conffiles"
install -D -m 0644 images/icons/app-256.png "$STAGE/usr/share/icons/hicolor/256x256/apps/$APP_ID.png"
install -D -m 0644 "packaging/desktop/$APP_ID.metainfo.xml" "$STAGE/usr/share/metainfo/$APP_ID.metainfo.xml"
install -D -m 0644 packaging/deb/copyright "$STAGE/usr/share/doc/addr/copyright"
# Extension GNOME Shell de détection de fenêtre (activée par addrd).
GNOME_EXT=packaging/gnome/addr-window@adamrse.github.io
install -D -m 0644 -t "$STAGE/usr/share/gnome-shell/extensions/addr-window@adamrse.github.io" "$GNOME_EXT/metadata.json" "$GNOME_EXT/extension.js"

# Dépendances vers les bibliothèques liées, calculées par dpkg-shlibdeps (il exige un
# fichier debian/control dans le dossier courant : un dossier temporaire suffit).
WORK=$(mktemp -d)
trap 'rm -rf "$WORK"' EXIT
mkdir -p "$WORK/debian"
printf 'Source: addr\n\nPackage: addr\nArchitecture: any\n' > "$WORK/debian/control"
SHLIBS=$(cd "$WORK" && dpkg-shlibdeps -O \
    "$STAGE/usr/bin/addr" "$STAGE/usr/bin/addrd" "$STAGE/usr/bin/addr-gui" \
    | sed -n 's/^shlibs:Depends=//p')
[ -n "$SHLIBS" ] || { echo "dpkg-shlibdeps n'a trouvé aucune dépendance" >&2; exit 1; }

SIZE=$(du -sk --exclude=DEBIAN "$STAGE" | cut -f 1)
sed -e "s|@VERSION@|$VERSION|" -e "s|@ARCH@|$ARCH|" -e "s|@SIZE@|$SIZE|" -e "s|@SHLIBS@|$SHLIBS|" \
    packaging/deb/control > "$STAGE/DEBIAN/control"
for script in preinst postinst prerm postrm; do
    sed "s|@VERSION@|$VERSION|" "packaging/deb/$script" > "$STAGE/DEBIAN/$script"
    chmod 0755 "$STAGE/DEBIAN/$script"
done
(cd "$STAGE" && find usr -type f -exec md5sum {} + | sort -k 2 > DEBIAN/md5sums)

dpkg-deb --root-owner-group -Zxz --build "$STAGE" "$OUT/$NAME.deb" >/dev/null
rm -rf "$STAGE"
echo "Paquet : $OUT/$NAME.deb"
echo "Installation : sudo dpkg -i $OUT/$NAME.deb"
