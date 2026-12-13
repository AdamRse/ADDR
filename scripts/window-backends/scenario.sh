#!/bin/bash
# Exécuté DANS le conteneur par run.sh : addrd puis un compositeur sans écran, fenêtres foot.
# Vérifie par D-Bus (WindowBackend, ActiveWindow, ActiveLoadout) chaque changement de focus.
#   scenario.sh sway|hyprland|gnome
set -u
C=$1
OUT=/out
UUID=addr-window@adamrse.github.io
export PATH=/src/target/daemon:/src/target/release:$PATH
export XDG_RUNTIME_DIR=/tmp/rt XDG_CONFIG_HOME=/tmp/cfg RUST_LOG=info
unset XDG_CURRENT_DESKTOP WAYLAND_DISPLAY

if [ "${2:-}" != inner ]; then
    mkdir -p -m700 "$XDG_RUNTIME_DIR"
    # Bus « système » factice : GNOME Shell refuse de démarrer sans.
    dbus-daemon --session --address=unix:path=/tmp/sysbus --fork >/dev/null
    export DBUS_SYSTEM_BUS_ADDRESS=unix:path=/tmp/sysbus
    addr loadout new Alpha >/dev/null && addr loadout new Beta >/dev/null &&
        addr window add alpha --loadout alpha >/dev/null &&
        addr window add beta --loadout beta >/dev/null || { echo "KO   $C : Loadouts de test"; exit 1; }
    if [ "$C" = hyprland ]; then
        # Hyprland a besoin d'un écran : il tourne dans une fenêtre de GNOME sans écran,
        # sur un autre bus de session (addrd ne doit voir que Hyprland).
        dbus-run-session -- gnome-shell --headless --virtual-monitor 1280x800 >"$OUT/hyprland-host.log" 2>&1 &
        for _ in $(seq 50); do [ -S "$XDG_RUNTIME_DIR/wayland-0" ] && break; sleep 0.2; done
        sleep 3
    fi
    if [ "$C" = gnome ]; then
        mkdir -p ~/.local/share/gnome-shell/extensions
        cp -r "/src/packaging/gnome/$UUID" ~/.local/share/gnome-shell/extensions/
    fi
    exec dbus-run-session -- bash "$0" "$C" inner
fi

FAIL=0
prop() {
    gdbus call --session -d io.github.adamrse.Addr -o /io/github/adamrse/Addr \
        -m org.freedesktop.DBus.Properties.Get io.github.adamrse.Addr1 "$1" 2>/dev/null
}
# expect PROPRIÉTÉ TEXTE_ATTENDU LIBELLÉ (attente bornée à 10 s)
expect() {
    local v=""
    for _ in $(seq 50); do
        v=$(prop "$1")
        [[ $v == *"$2"* ]] && { echo "OK   $C : $3"; return; }
        sleep 0.2
    done
    echo "KO   $C : $3 ($1 = ${v:-absent}, attendu : $2)"
    FAIL=1
}
start_addrd() {
    addrd >>"$OUT/$C-addrd.log" 2>&1 &
    ADDRD=$!
    expect Version "'" "addrd démarré"
}
# Dernier socket Wayland créé (celui du compositeur testé).
display() { ls -t "$XDG_RUNTIME_DIR" | grep -E '^wayland-[0-9]+$' | head -1; }
window() { WAYLAND_DISPLAY=$DISPLAY_NAME foot --app-id="$1" >/dev/null 2>&1 & }

# 1. Démon lancé avant le compositeur (ouverture de session) : il doit attendre son socket.
start_addrd
case $C in
    sway) printf 'output * bg #000000 solid_color\n' >/tmp/sway.conf
          WLR_BACKENDS=headless WLR_RENDERER=pixman WLR_LIBINPUT_NO_DEVICES=1 \
              sway -c /tmp/sway.conf >"$OUT/sway.log" 2>&1 & ;;
    hyprland) printf 'misc {\n disable_hyprland_logo = true\n}\n' >/tmp/h.conf
          WAYLAND_DISPLAY=wayland-0 Hyprland -c /tmp/h.conf >"$OUT/hyprland.log" 2>&1 & ;;
    gnome) gnome-shell --headless --virtual-monitor 1280x800 >"$OUT/gnome.log" 2>&1 & ;;
esac
expect WindowBackend "'$C'" "backend détecté après le démarrage du compositeur"
DISPLAY_NAME=$(display)

# 2. Changements de focus.
window alpha; A=$!
expect ActiveWindow "'alpha'" "fenêtre alpha active"
expect ActiveLoadout "'alpha'" "Loadout alpha appliqué"
window beta; B=$!
expect ActiveWindow "'beta'" "fenêtre beta active"
expect ActiveLoadout "'beta'" "Loadout beta appliqué"
kill $B
expect ActiveWindow "'alpha'" "beta fermée : retour à alpha"

# 3. Démon relancé avec une fenêtre déjà active : il doit la lire aussitôt.
kill -TERM $ADDRD; wait $ADDRD
start_addrd
expect WindowBackend "'$C'" "backend détecté au redémarrage du démon"
expect ActiveWindow "'alpha'" "fenêtre déjà active lue au démarrage"

# 4. Plus aucune fenêtre : retour au Loadout de base.
kill $A
expect ActiveWindow "('', '')" "aucune fenêtre"
expect ActiveLoadout "'default'" "Loadout de base rétabli"

# Mémoire du démon (budget : RSS < 5 Mo), sans souris.
grep VmRSS "/proc/$ADDRD/status" >"$OUT/$C-rss.txt"
kill -TERM $ADDRD; wait $ADDRD
exit $FAIL
