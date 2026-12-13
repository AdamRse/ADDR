#!/bin/sh
# Teste les backends de détection de fenêtre (Sway, Hyprland, GNOME) dans Docker, avec des
# compositeurs sans écran : rien n'est installé sur la machine. Hyprland utilise le GPU
# (/dev/dri) pour s'afficher dans un GNOME sans écran.
#   scripts/window-backends/run.sh [sway|hyprland|gnome]...   (tous par défaut)
# Résultats : outputs/window-backends/. Rien à faire pendant le test ; l'image Docker est
# supprimée à la fin (reconstruite au lancement suivant).
set -u
cd "$(dirname -- "$0")/../.." || exit 1
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
OUT=outputs/window-backends
rm -rf "$OUT" && mkdir -p "$OUT"
cargo build -q --release -p addr-cli && cargo build -q --profile daemon -p addr-daemon || exit 1
docker build -q -t addr-window-test scripts/window-backends >/dev/null || exit 1
GROUPS_DRI=$(stat -c '--group-add %g' /dev/dri/renderD* 2>/dev/null | sort -u)
FAIL=0
for c in "${@:-sway hyprland gnome}"; do
    for one in $c; do
        # shellcheck disable=SC2086
        timeout 120 docker run --rm --device /dev/dri $GROUPS_DRI \
            -v "$PWD:/src:ro" -v "$PWD/$OUT:/out" -u "$(id -u):$(id -g)" \
            addr-window-test bash /src/scripts/window-backends/scenario.sh "$one" || FAIL=1
    done
done
docker rmi addr-window-test >/dev/null
[ "$FAIL" -eq 0 ] && echo "Tous les essais passent." || echo "Échecs : voir $OUT/"
exit "$FAIL"
