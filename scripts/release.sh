#!/bin/sh
# Prépare une nouvelle version d'ADDR (D74) :
#   scripts/release.sh
# Affiche la version actuelle, demande la nouvelle (X.Y.Z, strictement supérieure),
# l'écrit dans Cargo.toml et Cargo.lock, lance scripts/check.sh puis construit un .deb
# local pour vos essais. Ensuite : commit, push, puis merge sur master. GitHub construit
# alors le .deb officiel et publie la release ; les interfaces installées la proposent
# à leur prochaine ouverture.
# Le .deb local ne fonctionne que sur une distribution au moins aussi récente que la vôtre ;
# celui de GitHub (Ubuntu 22.04) fonctionne partout.
set -eu

ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
cd "$ROOT"
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"

if ! git diff --quiet -- Cargo.toml Cargo.lock; then
    echo "Cargo.toml ou Cargo.lock contient des modifications non commitées : commitez-les d'abord." >&2
    exit 1
fi

CURRENT=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
echo "Version actuelle : $CURRENT"
printf "Nouvelle version (X.Y.Z) : "
read -r NEW

echo "$NEW" | grep -Eq '^(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)\.(0|[1-9][0-9]*)$' \
    || { echo "Format invalide : attendu X.Y.Z (ex. 0.2.0)" >&2; exit 1; }
# Comparaison numérique champ par champ (0.10.0 > 0.9.0).
HIGHER=$(printf '%s\n%s\n' "$CURRENT" "$NEW" | sort -t . -k 1,1n -k 2,2n -k 3,3n | tail -n 1)
if [ "$NEW" = "$CURRENT" ] || [ "$HIGHER" != "$NEW" ]; then
    echo "La version doit être supérieure à $CURRENT" >&2
    exit 1
fi
if git ls-remote --exit-code --tags origin "refs/tags/v$NEW" >/dev/null 2>&1; then
    echo "La release v$NEW existe déjà sur GitHub" >&2
    exit 1
fi

# En cas d'échec, Cargo.toml et Cargo.lock retrouvent leur version d'origine.
restore() { git checkout -q -- Cargo.toml Cargo.lock; echo "Échec : version $CURRENT rétablie." >&2; }
trap 'restore' EXIT

# Seule la première ligne `version =` ([workspace.package]) est modifiée.
sed -i "0,/^version = \"$CURRENT\"$/s//version = \"$NEW\"/" Cargo.toml
cargo update --workspace --quiet
scripts/check.sh
scripts/build-deb.sh
trap - EXIT

echo
echo "Version $NEW prête. Étapes suivantes :"
echo "  git commit -am \"chore(release): v$NEW\""
echo "  git push, puis merge sur master : GitHub publie la release v$NEW."
