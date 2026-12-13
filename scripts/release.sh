#!/bin/sh
# Prépare une nouvelle version d'ADDR (D74) :
#   scripts/release.sh
# Part de origin/master à jour, affiche la version actuelle et demande la nouvelle
# (X.Y ou X.Y.Z, strictement supérieure ; X.Y devient X.Y.0 car Cargo exige trois nombres).
# Crée la branche release/v<version>, écrit la version dans Cargo.toml et Cargo.lock,
# lance scripts/check.sh puis construit un .deb local pour vos essais. Après une dernière
# confirmation : commit et push de la branche. Il reste à ouvrir et merger la PR sur master :
# GitHub construit alors le .deb officiel et publie la release ; les interfaces installées
# la proposent à leur prochaine ouverture.
# Le .deb local ne fonctionne que sur une distribution au moins aussi récente que la vôtre ;
# celui de GitHub (Ubuntu 22.04) fonctionne partout.
# Note : `edition = "2024"` dans Cargo.toml est l'édition du langage Rust, pas une date.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"

die() { echo "$1" >&2; exit 1; }

git diff --quiet -- Cargo.toml Cargo.lock \
    || die "Cargo.toml ou Cargo.lock contient des modifications non commitées : commitez-les d'abord."

git fetch -q origin master || die "Impossible de récupérer origin/master."
CURRENT=$(git show origin/master:Cargo.toml | sed -n 's/^version = "\(.*\)"$/\1/p' | head -n 1)
echo "Version actuelle (master) : $CURRENT"
printf "Nouvelle version (X.Y ou X.Y.Z) : "
read -r NEW

N='(0|[1-9][0-9]*)'
if echo "$NEW" | grep -Eq "^$N\.$N$"; then
    NEW="$NEW.0"
    echo "Version complétée en $NEW (Cargo exige X.Y.Z)."
fi
echo "$NEW" | grep -Eq "^$N\.$N\.$N$" \
    || die "Format invalide : attendu X.Y ou X.Y.Z (ex. 0.3 ou 0.2.1)"
# Comparaison numérique champ par champ (0.10.0 > 0.9.0).
HIGHER=$(printf '%s\n%s\n' "$CURRENT" "$NEW" | sort -t . -k 1,1n -k 2,2n -k 3,3n | tail -n 1)
if [ "$NEW" = "$CURRENT" ] || [ "$HIGHER" != "$NEW" ]; then
    die "La version doit être supérieure à $CURRENT"
fi
if git ls-remote --exit-code --tags origin "refs/tags/v$NEW" >/dev/null 2>&1; then
    die "La release v$NEW existe déjà sur GitHub"
fi
BRANCH="release/v$NEW"
if git show-ref --verify --quiet "refs/heads/$BRANCH" \
    || git ls-remote --exit-code --heads origin "$BRANCH" >/dev/null 2>&1; then
    die "La branche $BRANCH existe déjà (en local ou sur GitHub)"
fi

# En cas d'échec ou de refus : version d'origine rétablie, retour sur la branche de départ,
# branche de release supprimée.
ORIG=$(git symbolic-ref --short -q HEAD || git rev-parse HEAD)
restore() {
    git checkout -q -- Cargo.toml Cargo.lock
    git switch -q "$ORIG" 2>/dev/null || git switch -q --detach "$ORIG"
    git branch -q -D "$BRANCH" 2>/dev/null || true
    echo "Annulé : retour sur $ORIG, branche $BRANCH supprimée." >&2
}
git switch -q -c "$BRANCH" origin/master || die "Impossible de créer $BRANCH (modifications locales en conflit ?)"
trap 'restore' EXIT

# Seule la première ligne `version =` ([workspace.package]) est modifiée.
sed -i "0,/^version = \"$CURRENT\"$/s//version = \"$NEW\"/" Cargo.toml
cargo update --workspace --quiet
scripts/check.sh
scripts/build-deb.sh

echo
echo "Version $NEW prête et vérifiée, .deb local construit."
printf "Commiter et pousser la branche %s sur GitHub ? [o/N] " "$BRANCH"
read -r OK
case "$OK" in
    o|O|oui|y|Y|yes) ;;
    *) exit 1 ;;
esac
git commit -q -m "chore(release): v$NEW" -- Cargo.toml Cargo.lock
git push -q -u origin "$BRANCH"
trap - EXIT

echo
echo "Branche $BRANCH poussée. Ouvrez la PR vers master et mergez-la :"
echo "GitHub publiera alors la release v$NEW."
