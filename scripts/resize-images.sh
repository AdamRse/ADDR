#!/bin/sh
# Génère les images réduites utilisées par ADDR (images/icons/) à partir des originaux
# (images/logos/). Taille maximale : la plus grande taille réellement affichée (256 px, icône
# du menu des applications). À relancer après avoir changé un original.
#   scripts/resize-images.sh
# Outils : ffmpeg (obligatoire), oxipng ou optipng (facultatif, allège encore les PNG).
set -eu

cd "$(dirname -- "$0")/.."

if ! command -v ffmpeg >/dev/null 2>&1; then
    echo "ffmpeg est introuvable. Installe-le avec :"
    echo "  sudo apt install ffmpeg"
    exit 1
fi

SRC=images/logos
DST=images/icons
mkdir -p "$DST"

# resize <original> <sortie> <taille en px>
resize() {
    ffmpeg -loglevel error -y -i "$SRC/$1" -vf "scale=$3:$3:flags=lanczos" "$DST/$2"
    if command -v oxipng >/dev/null 2>&1; then
        oxipng -q -o 4 --strip safe "$DST/$2"
    elif command -v optipng >/dev/null 2>&1; then
        optipng -quiet -o5 -strip all "$DST/$2"
    fi
    echo "$DST/$2 : $(wc -c <"$DST/$2") octets"
}

# Icône de l'application (menu, fenêtre) : logo en couleur.
resize logo_colored.png app-256.png 256
# Logo de la barre latérale : silhouette blanche, recolorée par le thème (affichée ~40 px,
# 128 px couvrent les écrans HiDPI jusqu'à x3).
resize logo_white.png sidebar-128.png 128
