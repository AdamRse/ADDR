# Compositeurs sans écran pour tester les backends de détection de fenêtre d'addrd.
# Rien n'est installé sur la machine hôte : voir scripts/window-backends/run.sh.
# sway perd sa capacité cap_sys_nice, refusée par Docker.
FROM archlinux:latest
RUN pacman -Syu --noconfirm --needed \
        hyprland sway gnome-shell foot dbus glib2 mesa ttf-dejavu socat libcap \
    && pacman -Scc --noconfirm \
    && setcap -r /usr/bin/sway
RUN useradd -m tester
USER tester
WORKDIR /home/tester
