#!/bin/sh
# Génère les images réduites utilisées par ADDR (images/icons/) à partir des originaux
# (images/logos/, images/layers/, images/actions/). Taille maximale : la plus grande taille réellement affichée
# (x2 pour les écrans HiDPI si besoin). À relancer après avoir changé un original.
#   scripts/resize-images.sh
# Outils : ffmpeg (obligatoire), oxipng ou optipng (facultatif, allège encore les PNG).
set -eu

cd "$(dirname -- "$0")/.."

if ! command -v ffmpeg >/dev/null 2>&1; then
    echo "ffmpeg est introuvable. Installe-le avec :"
    echo "  sudo apt install ffmpeg"
    exit 1
fi

DST=images/icons
mkdir -p "$DST"

# resize <original> <sortie> <largeur> [hauteur] (carré si la hauteur est omise)
resize() {
    ffmpeg -loglevel error -y -i "images/$1" -vf "scale=$3:${4:-$3}:flags=lanczos" "$DST/$2"
    if command -v oxipng >/dev/null 2>&1; then
        oxipng -q -o 4 --strip safe "$DST/$2"
    elif command -v optipng >/dev/null 2>&1; then
        optipng -quiet -o5 -strip all "$DST/$2"
    fi
    echo "$DST/$2 : $(wc -c <"$DST/$2") octets"
}

# Icône de l'application (menu, fenêtre) : logo en couleur.
resize logos/logo_colored.png app-256.png 256
# Logo de la barre latérale : silhouette blanche, recolorée par le thème (affichée ~40 px,
# 128 px couvrent les écrans HiDPI jusqu'à x3).
resize logos/logo_white.png sidebar-128.png 128
# Calque de l'aperçu RGB (672 × 1024 → 11/16, proportions exactes) : affiché ~234 × 357 px
# (texte 14 px), 462 × 704 couvrent les écrans HiDPI x2. Les zones de `lighting.slint` sont en
# pixels de cette image.
resize layers/mouse-RGB-layer.png mouse-rgb-462.png 462 704
# Icônes du choix d'action de l'éditeur de bouton : silhouettes blanches, teintées par le thème
# (affichées 24 px, 72 px couvrent les écrans HiDPI jusqu'à x3).
mkdir -p "$DST/actions"
for f in images/actions/*.png; do
    name=$(basename "$f" .png)
    resize "actions/$name.png" "actions/$name-72.png" 72
done
