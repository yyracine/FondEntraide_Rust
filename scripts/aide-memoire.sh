#!/usr/bin/env bash
#
# Imprime l'aide-mémoire du caissier : `aide-memoire.html` → `aide-memoire.pdf`.
#
#     ./scripts/aide-memoire.sh [fichier-de-sortie]
#
# La feuille est posée à côté de la caisse : elle est imprimée par Edge en mode
# sans fenêtre, sans en-tête ni pied de page, puis contrôlée — une page, format
# A4, et les règles que le caissier doit y retrouver (adhésion, limite
# d'anticipation, refus d'un versement trop gros). Le contrôle demande `pypdf` ;
# sans lui, le PDF est écrit mais le script le dit.
#
# Le fichier produit n'est pas identique à l'octet près : Edge y inscrit la date
# d'impression. Ce qui doit rester identique, c'est la page.
#
# Variables reconnues : EDGE (binaire du navigateur), PYTHON (interpréteur du
# contrôle).

set -uo pipefail

cd "$(dirname "$0")/.." || exit 1

SOURCE="aide-memoire.html"
SORTIE="${1:-aide-memoire.pdf}"
PYTHON="${PYTHON:-python}"

if [ ! -f "$SOURCE" ]; then
  echo "$SOURCE introuvable : lancez le script depuis le dépôt." >&2
  exit 1
fi

# Edge ne comprend que des chemins Windows **absolus** : `cygpath -wa` les
# donne, y compris pour le PDF qui n'existe pas encore.
chemin_windows() {
  if command -v cygpath >/dev/null 2>&1; then cygpath -wa "$1"; else printf '%s' "$1"; fi
}

# Edge est le navigateur des postes du Fonds ; Chrome produirait la même page,
# mais autant viser celui qui est réellement installé.
if [ -z "${EDGE:-}" ]; then
  for candidat in \
    "/c/Program Files (x86)/Microsoft/Edge/Application/msedge.exe" \
    "/c/Program Files/Microsoft/Edge/Application/msedge.exe"
  do
    if [ -x "$candidat" ]; then
      EDGE="$candidat"
      break
    fi
  done
fi
if [ -z "${EDGE:-}" ] || [ ! -x "$EDGE" ]; then
  echo "Navigateur introuvable : installez Edge, ou donnez EDGE=/chemin/vers/msedge.exe." >&2
  exit 1
fi

# Profil jetable : Edge refuse de démarrer sur un profil déjà utilisé.
PROFIL="$(mktemp -d)"
trap 'rm -rf "$PROFIL"' EXIT

echo "Impression de $SOURCE → $SORTIE…"
if ! "$EDGE" \
  --headless=old \
  --disable-gpu \
  --no-first-run \
  --no-pdf-header-footer \
  --user-data-dir="$(chemin_windows "$PROFIL")" \
  --print-to-pdf="$(chemin_windows "$SORTIE")" \
  "file:///$(chemin_windows "$SOURCE" | tr '\\' '/')" >"$PROFIL/journal.txt" 2>&1
then
  echo "Échec de l'impression :" >&2
  tail -5 "$PROFIL/journal.txt" >&2
  exit 1
fi

if [ ! -s "$SORTIE" ]; then
  echo "Aucun PDF écrit : $SORTIE absent ou vide." >&2
  tail -5 "$PROFIL/journal.txt" >&2
  exit 1
fi

if "$PYTHON" -c 'import pypdf' >/dev/null 2>&1; then
  "$PYTHON" - "$(chemin_windows "$SORTIE" | tr '\\' '/')" <<'PY'
import sys

from pypdf import PdfReader

lecteur = PdfReader(sys.argv[1])
page = lecteur.pages[0]
largeur = float(page.mediabox.width)
hauteur = float(page.mediabox.height)
# L'extraction coupe les lignes de la feuille : on compare sur un texte dont
# les blancs sont ramenés à une espace, sinon une phrase à cheval sur deux
# lignes passerait pour absente.
texte = " ".join((page.extract_text() or "").split())

controles = [
    ("une seule page", len(lecteur.pages) == 1),
    ("format A4", abs(largeur - 595) < 2 and abs(hauteur - 842) < 2),
    ("nom du Fonds", "Fonds d'Entraide" in texte),
    ("tarif d'adhésion", "2 000 F" in texte and "6 premiers mois" in texte),
    ("limite d'anticipation", "un seul exercice" in texte),
    ("refus d'un versement trop gros", "ne trouvent pas de mensualité" in texte),
]

print(
    f"  {len(lecteur.pages)} page(s), {largeur:.0f}×{hauteur:.0f} pt, "
    f"{len(texte)} caractères extraits"
)
for nom, tenu in controles:
    print(f"  {'ok' if tenu else 'ÉCHEC'} — {nom}")

manques = [nom for nom, tenu in controles if not tenu]
if manques:
    print("Feuille non conforme : " + ", ".join(manques), file=sys.stderr)
    sys.exit(1)
PY
  if [ $? -ne 0 ]; then
    echo "Corrigez $SOURCE, puis relancez ce script." >&2
    exit 1
  fi
else
  echo "  Contrôle sauté : pypdf absent (python -m pip install pypdf)."
fi

echo "PDF à jour : $SORTIE"
