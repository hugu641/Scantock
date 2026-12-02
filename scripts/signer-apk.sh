#!/usr/bin/env bash
# Signe l'APK « release » produit par `tauri android build --apk`.
#
# Utilise la clé fournie par les variables KEYSTORE_B64 / KEYSTORE_PASSWORD /
# KEY_ALIAS / KEY_PASSWORD ; à défaut, génère une clé temporaire (l'APK reste
# installable, mais les mises à jour exigeront de désinstaller l'ancienne version).
#
# Usage : scripts/signer-apk.sh <fichier-de-sortie.apk>
set -euo pipefail

sortie="${1:-Scantock.apk}"
racine="$(cd "$(dirname "$0")/.." && pwd)"
dossier_apk="$racine/app/src-tauri/gen/android/app/build/outputs/apk"

apk="$(find "$dossier_apk" -name '*universal-release*.apk' | head -n 1)"
if [ -z "$apk" ]; then
    apk="$(find "$dossier_apk" -name '*release*.apk' | head -n 1)"
fi
if [ -z "$apk" ]; then
    echo "Aucun APK release trouvé dans $dossier_apk" >&2
    exit 1
fi
echo "APK : $apk"

outils="$(ls -d "${ANDROID_SDK_ROOT:-$ANDROID_HOME}"/build-tools/* | sort -V | tail -n 1)"
travail="$(mktemp -d)"
trap 'rm -rf "$travail"' EXIT

if [ -n "${KEYSTORE_B64:-}" ]; then
    echo "$KEYSTORE_B64" | base64 -d > "$travail/cle.jks"
    alias="${KEY_ALIAS:?KEY_ALIAS manquant}"
    mdp_store="${KEYSTORE_PASSWORD:?KEYSTORE_PASSWORD manquant}"
    mdp_cle="${KEY_PASSWORD:-$mdp_store}"
else
    echo "::warning::Aucune clé de signature configurée : utilisation d'une clé temporaire."
    alias="scantock"
    mdp_store="$(head -c 24 /dev/urandom | base64 | tr -dc 'A-Za-z0-9')"
    mdp_cle="$mdp_store"
    keytool -genkeypair -v -keystore "$travail/cle.jks" -alias "$alias" -keyalg RSA -keysize 2048 \
        -validity 10000 -storepass "$mdp_store" -keypass "$mdp_cle" \
        -dname "CN=Scantock, O=Scantock, C=FR" > /dev/null
fi

"$outils/zipalign" -f -p 4 "$apk" "$travail/aligne.apk"
"$outils/apksigner" sign --ks "$travail/cle.jks" --ks-key-alias "$alias" \
    --ks-pass "pass:$mdp_store" --key-pass "pass:$mdp_cle" \
    --out "$racine/$sortie" "$travail/aligne.apk"
"$outils/apksigner" verify --print-certs "$racine/$sortie"
echo "APK signé : $sortie"
