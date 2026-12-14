#!/usr/bin/env bash
# Mise à jour de Scantock (installation Docker + Git sous Linux).
#
# Lancé toutes les 10 minutes par la minuterie systemd « scantock-maj.timer »
# (créée par scripts/installer-linux-git.sh), ou à la main :
#   sudo /opt/scantock/scripts/linux/mise-a-jour.sh [--forcer]
#
# Déroulement :
#   1. vérifie sur GitHub s'il existe une nouvelle version (sinon, ne fait rien) ;
#   2. compile la nouvelle version pendant que l'ancienne continue de tourner
#      (si la compilation échoue, rien ne change) ;
#   3. sauvegarde le dossier data (les 5 dernières sauvegardes sont conservées) ;
#   4. redémarre Scantock sur la nouvelle version et vérifie qu'il répond.
# Tout est noté dans maj-auto.log (dossier de Scantock) et dans le journal systemd.
set -uo pipefail

RACINE="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$RACINE" || exit 1
JOURNAL="$RACINE/maj-auto.log"
VERSION="$RACINE/.version-deployee"
ECHEC="$RACINE/.version-echouee"
SAUVEGARDES="$RACINE/sauvegardes"
forcer=""
[ "${1:-}" = "--forcer" ] && forcer="oui"

DERNIER=""
noter() {
    local ligne
    ligne="$(date '+%Y-%m-%d %H:%M:%S')  $*"
    echo "$ligne" >> "$JOURNAL"
    echo "$*"
    DERNIER="$*"
}

# Message de routine (vérification toutes les 10 min) : affiché et remonté à la page,
# mais écrit dans le journal seulement s'il diffère de la dernière ligne (pas de doublons).
signaler() {
    DERNIER="$*"
    echo "$*"
    if [ "$(tail -n 1 "$JOURNAL" 2> /dev/null | cut -c22-)" != "$*" ]; then
        echo "$(date '+%Y-%m-%d %H:%M:%S')  $*" >> "$JOURNAL"
    fi
}

# Résultat lisible par la page Réglages › Mises à jour (data/.maj-resultat).
ecrire_resultat() {
    local code=$1 succes="true" message version
    [ "$code" -ne 0 ] && succes="false"
    message="$(printf '%s' "$DERNIER" | sed 's/\\/\\\\/g; s/"/\\"/g')"
    version="$(cat "$VERSION" 2> /dev/null || true)"
    if [ -d "$RACINE/data" ]; then
        printf '{"date":"%s","succes":%s,"message":"%s","version":"%s"}\n' \
            "$(date -u '+%Y-%m-%dT%H:%M:%SZ')" "$succes" "$message" "$version" \
            > "$RACINE/data/.maj-resultat" 2> /dev/null || true
    fi
}

# Une seule mise à jour à la fois.
exec 9> "$RACINE/.maj-en-cours"
if ! flock -n 9; then
    echo "Une mise à jour est déjà en cours."
    exit 0
fi
# En sortant : résultat pour la page, et journal limité à 500 lignes.
terminer() {
    local code=$?
    ecrire_resultat "$code"
    [ -f "$JOURNAL" ] && tail -n 500 "$JOURNAL" > "$JOURNAL.tmp" && mv "$JOURNAL.tmp" "$JOURNAL"
}
trap terminer EXIT

# Demande faite depuis la page (bouton « Mettre à jour maintenant ») : prise en charge.
rm -f "$RACINE/data/.demande-maj"

# Surveillance instantanée de ce fichier de demande (ajoutée aux anciennes installations).
if [ "$(id -u)" -eq 0 ] && [ -f /etc/systemd/system/scantock-maj.service ] \
    && [ ! -f /etc/systemd/system/scantock-maj.path ]; then
    cat > /etc/systemd/system/scantock-maj.path <<FIN
[Unit]
Description=Demande de mise à jour de Scantock depuis la page Réglages

[Path]
PathExists=$RACINE/data/.demande-maj
Unit=scantock-maj.service

[Install]
WantedBy=multi-user.target
FIN
    systemctl daemon-reload && systemctl enable --now scantock-maj.path > /dev/null 2>&1 || true
fi

# Vérification toutes les 10 minutes (les anciennes installations vérifiaient chaque nuit).
MINUTERIE=/etc/systemd/system/scantock-maj.timer
if [ "$(id -u)" -eq 0 ] && [ -f "$MINUTERIE" ] && ! grep -q '^OnUnitActiveSec=10min' "$MINUTERIE"; then
    cat > "$MINUTERIE" <<'FIN'
[Unit]
Description=Vérification des mises à jour de Scantock toutes les 10 minutes

[Timer]
OnBootSec=2min
OnUnitActiveSec=10min
AccuracySec=30s
Persistent=true

[Install]
WantedBy=timers.target
FIN
    systemctl daemon-reload && systemctl restart --no-block scantock-maj.timer > /dev/null 2>&1 || true
    noter "Vérification automatique des mises à jour : toutes les 10 minutes."
fi

if ! docker info > /dev/null 2>&1; then
    signaler "Docker n'est pas démarré : mise à jour reportée."
    exit 0
fi

if ! git fetch --quiet origin main > /dev/null 2>&1; then
    signaler "GitHub injoignable (pas de connexion Internet ?) : mise à jour reportée."
    exit 0
fi
distante="$(git rev-parse origin/main)"
deployee="$(cat "$VERSION" 2> /dev/null || true)"
if [ "$distante" = "$deployee" ] && [ -z "$forcer" ]; then
    signaler "Déjà à jour (version ${distante:0:7})."
    exit 0
fi
# Une version dont la compilation a échoué n'est retentée qu'au bout de 6 heures
# (ou avec --forcer) : inutile de recompiler toutes les 10 minutes sur un vieux PC.
if [ -z "$forcer" ] && [ "$(cat "$ECHEC" 2> /dev/null)" = "$distante" ] \
    && [ -n "$(find "$ECHEC" -mmin -360 2> /dev/null)" ]; then
    signaler "La version ${distante:0:7} n'a pas pu être compilée : nouvel essai dans quelques heures (ou « mise-a-jour.sh --forcer »)."
    exit 1
fi
noter "Nouvelle version ${distante:0:7} : $(git log -1 --format='%s' origin/main)"

# Le code local suit exactement GitHub ; .env et data ne sont pas suivis par Git.
if ! git reset --hard --quiet origin/main; then
    noter "Impossible de récupérer le code (git reset) : mise à jour annulée."
    exit 1
fi

noter "Compilation de la nouvelle version (peut être longue sur un vieux PC)…"
# La version compilée est inscrite dans le serveur (affichée dans Réglages).
export SCANTOCK_COMMIT="$distante"
if ! docker compose build > "$RACINE/.derniere-compilation.log" 2>&1; then
    echo "$distante" > "$ECHEC"
    noter "ÉCHEC de la compilation : l'ancienne version reste en service (détails : .derniere-compilation.log)."
    exit 1
fi

# Sauvegarde cohérente : serveur arrêté quelques secondes.
docker compose stop > /dev/null 2>&1
if [ -d "$RACINE/data" ]; then
    mkdir -p "$SAUVEGARDES"
    cible="$SAUVEGARDES/avant-maj-$(date '+%Y%m%d-%H%M%S')"
    cp -a "$RACINE/data" "$cible"
    noter "Données sauvegardées dans $cible"
    ls -1d "$SAUVEGARDES"/avant-maj-* 2> /dev/null | sort -r | tail -n +6 | xargs -r rm -rf
fi

if ! docker compose up -d > /dev/null 2>&1; then
    noter "ÉCHEC du redémarrage : vérifiez « docker compose logs scantock »."
    exit 1
fi

# Le serveur répond-il ? (curl, ou à défaut une requête HTTP minimale en bash)
repond() {
    if command -v curl > /dev/null; then
        curl -fsS -o /dev/null "http://localhost:$1/api/v1/statut"
    else
        (exec 3<> "/dev/tcp/127.0.0.1/$1" \
            && printf 'GET /api/v1/statut HTTP/1.0\r\nHost: localhost\r\n\r\n' >&3 \
            && head -n 1 <&3 | grep -q ' 200 ') 2> /dev/null
    fi
}

port="$(sed -n 's/^[[:space:]]*SCANTOCK_PORT_HTTP[[:space:]]*=[[:space:]]*\([0-9]*\).*/\1/p' .env 2> /dev/null | head -n 1)"
port="${port:-8080}"
for _ in $(seq 1 30); do
    sleep 2
    if repond "$port"; then
        echo "$distante" > "$VERSION"
        rm -f "$ECHEC"
        noter "Mise à jour terminée : Scantock tourne sur la version ${distante:0:7}."
        exit 0
    fi
done
noter "ATTENTION : Scantock ne répond pas après la mise à jour. Consultez « docker compose logs scantock »."
exit 1
