#!/bin/sh
# Formate le code, puis lance clippy et les tests unitaires de tout le workspace.
# Sortie volontairement courte : une ligne si tout va bien, sinon les erreurs utiles.
# Journal complet : outputs/check.log
#   scripts/check.sh
set -u

cd "$(dirname -- "$0")/.." || exit 1
command -v cargo >/dev/null 2>&1 || PATH="$HOME/.cargo/bin:$PATH"
MAX=80
LOG=outputs/check.log
mkdir -p outputs

# Affiche les premières lignes utiles (entrée standard), puis arrête le script.
fail() {
    echo "KO : $1"
    awk -v max="$MAX" 'NR <= max { print } END { if (NR > max) print "… " NR - max " lignes de plus" }'
    echo "Journal complet : $LOG"
    exit 1
}

cargo fmt --all >"$LOG" 2>&1 || fail fmt <"$LOG"

cargo clippy -q --workspace --all-targets -- -D warnings >"$LOG" 2>&1 || fail clippy <"$LOG"

if ! cargo test -q --workspace --no-fail-fast >"$LOG" 2>&1; then
    # Retire les lignes des suites réussies.
    grep -vE '^(running [0-9]+ tests?|test result: ok.*|[.i]+( [0-9]+/[0-9]+)?|)$' "$LOG" | fail tests
    exit 1 # `fail` tourne ici dans un sous-shell (tube) : son `exit` ne suffit pas.
fi

awk '/^test result:/ { n += $4 } END { print "OK : fmt, clippy, " n " tests" }' "$LOG"
