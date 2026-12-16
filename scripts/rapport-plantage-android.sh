#!/usr/bin/env bash
# Installe le rapport de plantage dans l'application Android : copie
# app/android/RapportPlantage.kt à côté de MainActivity.kt (avec le bon paquet)
# et le branche dans MainActivity.onCreate.
#
# À lancer depuis la racine du dépôt, après `tauri android init` (qui régénère
# le projet Android) et avant `tauri android build`. Idempotent.
set -euo pipefail

racine="$(cd "$(dirname "$0")/.." && pwd)"
android="$racine/app/src-tauri/gen/android"
source_kt="$racine/app/android/RapportPlantage.kt"

activite="$(find "$android/app/src/main" -name MainActivity.kt -not -path "*/build/*" | head -n 1)"
if [ -z "$activite" ]; then
    echo "MainActivity.kt introuvable. Lancez d'abord « tauri android init »." >&2
    exit 1
fi
dossier="$(dirname "$activite")"
paquet="$(sed -n 's/^package[[:space:]]\+\([A-Za-z0-9_.]\+\).*/\1/p' "$activite" | head -n 1)"
if [ -z "$paquet" ]; then
    echo "Paquet de MainActivity.kt introuvable." >&2
    exit 1
fi

# 1) Copie du rapport de plantage, avec le paquet de l'application.
sed "s/^package .*/package $paquet/" "$source_kt" > "$dossier/RapportPlantage.kt"

# 2) Branchement dans MainActivity.onCreate.
if grep -q "RapportPlantage" "$activite"; then
    echo "Rapport de plantage déjà branché."
else
    python3 - "$activite" <<'PY'
import re, sys
chemin = sys.argv[1]
s = open(chemin, encoding="utf-8").read()
appel = re.search(r"^(\s*)super\.onCreate\(savedInstanceState\)\s*$", s, re.M)
if not appel:
    sys.exit("super.onCreate(savedInstanceState) introuvable dans MainActivity.kt")
indent = appel.group(1)
avant = f"{indent}RapportPlantage.installer(this)\n"
apres = f"\n{indent}RapportPlantage.afficherSiPresent(this)"
debut = s.rfind("\n", 0, appel.start()) + 1
s = s[:debut] + avant + s[debut:appel.end()] + apres + s[appel.end():]
open(chemin, "w", encoding="utf-8").write(s)
PY
    echo "Rapport de plantage branché dans MainActivity."
fi
echo "Rapport de plantage installé ($paquet)."
