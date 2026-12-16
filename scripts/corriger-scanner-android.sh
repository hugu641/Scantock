#!/usr/bin/env bash
# Corrige le crash de la caméra (scan de code-barres) sur Android.
#
# Le plugin tauri-plugin-barcode-scanner dépend de
# « com.google.android.gms:play-services-mlkit-barcode-scanning » : cette
# variante télécharge le modèle ML Kit via Google Play Services à la première
# utilisation. Sur les appareils sans Play Services fiable (certains Xiaomi,
# ROM dégooglisées, etc.), la caméra s'ouvre puis l'application plante.
#
# ML Kit propose le MÊME scanner avec le modèle EMBARQUÉ dans l'APK :
# « com.google.mlkit:barcode-scanning ». Ce paquet ajoute le modèle embarqué
# ET tire la variante Play Services en dépendance (elle fournit l'API utilisée
# par le plugin). Il suffit donc de l'AJOUTER au module applicatif : ML Kit
# détecte alors le modèle embarqué et ne télécharge plus rien (fonctionne hors
# ligne, sans Play Services). On ne retire ni ne substitue aucune dépendance,
# pour ne pas casser la compilation du plugin.
#
# À lancer depuis la racine du dépôt, après `tauri android init` (qui régénère
# le projet Android) et avant `tauri android build`.
set -euo pipefail

racine="$(cd "$(dirname "$0")/.." && pwd)"
fichier="$racine/app/src-tauri/gen/android/app/build.gradle.kts"

if [ ! -f "$fichier" ]; then
    echo "Projet Android introuvable ($fichier). Lancez d'abord « tauri android init »." >&2
    exit 1
fi

if grep -q "com.google.mlkit:barcode-scanning" "$fichier"; then
    echo "Correctif scanner déjà appliqué."
    exit 0
fi

cat >> "$fichier" <<'GRADLE'

// Scanner de code-barres : embarquer le modèle ML Kit dans l'APK pour éviter le
// téléchargement via Google Play Services (qui plante la caméra sur les
// appareils sans Play Services fiable). L'API reste celle du plugin ; ce paquet
// ne fait qu'ajouter le modèle embarqué.
dependencies {
    implementation("com.google.mlkit:barcode-scanning:17.3.0")
}
GRADLE

echo "Correctif scanner appliqué : modèle ML Kit embarqué."
