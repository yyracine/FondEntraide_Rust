#!/usr/bin/env bash
#
# Enchaîne les vérifications du dépôt : formatage, clippy, conformité de la base
# de test, tests du cœur, tests de la coquille, test de fumée de l'interface.
#
#     ./scripts/verifier.sh
#
# Toutes les étapes sont exécutées même si l'une échoue : on voit l'ensemble
# d'un coup, et le code de sortie vaut 1 dès qu'une étape a échoué. Chaque
# étape écrit son journal dans un dossier temporaire supprimé à la fin ; seule
# la fin d'un journal en échec est recopiée à l'écran.
#
# Cas Windows : quand l'application est ouverte, `fonds-app.exe` verrouille
# `target-gnu/debug/build/fonds-app/…/libresource.a` et la coquille ne peut
# plus être recompilée (« os error 32 »). Les étapes qui la compilent
# repassent alors par un dossier séparé, `target-clippy/`, pour ne pas obliger
# à fermer la caisse ; il se supprime sans risque et sert de cache aux fois
# suivantes.
#
# Variables reconnues : CARGO (binaire cargo), CARGO_TARGET_DIR (dossier de
# compilation habituel, `target-gnu` par défaut), CIBLE_REPLI (dossier de
# secours, `target-clippy`), TOOLCHAIN_GNU et TOOLCHAIN_FMT.

set -uo pipefail

cd "$(dirname "$0")/.." || exit 1

export PATH="/c/msys64/mingw64/bin:$HOME/.cargo/bin:$PATH"
CARGO="${CARGO:-cargo}"
CIBLE="${CARGO_TARGET_DIR:-target-gnu}"
REPLI="${CIBLE_REPLI:-target-clippy}"
# fmt n'existe que dans la toolchain MSVC de ce poste ; le reste compile en GNU,
# comme la version livrée.
TOOLCHAIN_GNU="${TOOLCHAIN_GNU:-stable-x86_64-pc-windows-gnu}"
TOOLCHAIN_FMT="${TOOLCHAIN_FMT:-stable-x86_64-pc-windows-msvc}"

JOURNAUX="$(mktemp -d)"
trap 'rm -rf "$JOURNAUX"' EXIT
ECHECS=0
ETAPES=0

signaler_echec() {
  echo "   ÉCHEC — fin du journal :"
  tail -40 "$2" | sed 's/^/   /'
  ECHECS=$((ECHECS + 1))
}

## Une étape sans compilation de la coquille : un seul essai.
etape() {
  local nom="$1"
  shift
  ETAPES=$((ETAPES + 1))
  printf '\n── %s\n' "$nom"
  if "$@" >"$JOURNAUX/$nom.log" 2>&1; then
    echo "   ok"
    return 0
  fi
  signaler_echec "$nom" "$JOURNAUX/$nom.log"
  return 1
}

## Une étape qui compile la coquille : reprise dans `$REPLI` si le verrou de
## `libresource.a` est la seule cause de l'échec.
etape_cargo() {
  local nom="$1"
  shift
  ETAPES=$((ETAPES + 1))
  printf '\n── %s\n' "$nom"
  if CARGO_TARGET_DIR="$CIBLE" "$@" >"$JOURNAUX/$nom.log" 2>&1; then
    echo "   ok"
    return 0
  fi

  if grep -qiE "os error 32|utilisé par un autre processus|failed to run custom build command" \
    "$JOURNAUX/$nom.log"; then
    echo "   l'application verrouille $CIBLE : nouvelle tentative dans $REPLI/"
    if CARGO_TARGET_DIR="$REPLI" "$@" >"$JOURNAUX/$nom-repli.log" 2>&1; then
      echo "   ok (dossier de compilation séparé)"
      return 0
    fi
    signaler_echec "$nom" "$JOURNAUX/$nom-repli.log"
    return 1
  fi

  signaler_echec "$nom" "$JOURNAUX/$nom.log"
  return 1
}

application_ouverte() {
  command -v tasklist >/dev/null 2>&1 || return 1
  tasklist //FI "IMAGENAME eq fonds-app.exe" 2>/dev/null | grep -qi "fonds-app.exe"
}

echo "Vérifications — $(date '+%d/%m/%Y %H:%M')"
if application_ouverte; then
  echo "L'application est ouverte : les étapes qui recompilent la coquille"
  echo "passeront par $REPLI/ (plus lent la première fois)."
fi

etape fmt \
  "$CARGO" "+$TOOLCHAIN_FMT" fmt --all --check
etape_cargo clippy \
  "$CARGO" "+$TOOLCHAIN_GNU" clippy --workspace --all-targets -- -D warnings
etape base-test \
  python scripts/base_test.py --verifier
etape_cargo tests-coeur \
  "$CARGO" "+$TOOLCHAIN_GNU" test -p fonds-core
etape_cargo tests-coquille \
  "$CARGO" "+$TOOLCHAIN_GNU" test -p fonds-app
etape fumee \
  node tests/ui/fumee.mjs

printf '\n'
if [ "$ECHECS" -ne 0 ]; then
  echo "Échec : $ECHECS étape(s) sur $ETAPES."
  exit 1
fi
echo "Toutes les vérifications passent ($ETAPES étapes)."
