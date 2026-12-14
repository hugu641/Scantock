#!/usr/bin/env bash
# Installation de Scantock sur Linux, reliée au dépôt GitHub, avec mise à jour
# automatique (Docker + Git). Debian, Ubuntu, Raspberry Pi OS…
#
#   curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux-git.sh | sudo bash
#
# Avec un écran : Scantock en plein écran au démarrage (mode borne) :
#   curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux-git.sh | sudo bash -s -- --borne
#
# Ce que fait le script :
#   - installe Git et Docker si besoin ;
#   - clone le dépôt dans /opt/scantock et lance Scantock (redémarre tout seul au boot) ;
#   - toutes les 10 minutes, vérifie s'il existe une nouvelle version sur GitHub ;
#     si oui, la télécharge et met à jour tout seul (données sauvegardées avant).
#
# Options :
#   --borne [utilisateur]   Scantock en plein écran à l'ouverture de session
#   --dossier <chemin>      dossier d'installation (par défaut /opt/scantock)
#   --desinstaller          arrête Scantock et la mise à jour automatique (données conservées)
set -euo pipefail

DEPOT_URL="https://github.com/hugu641/Scantock.git"
DOSSIER="/opt/scantock"
borne=""
action="installer"

vert() { printf '\033[32m%s\033[0m\n' "$*"; }
gras() { printf '\033[1m%s\033[0m\n' "$*"; }
erreur() { printf '\033[31mErreur : %s\033[0m\n' "$*" >&2; exit 1; }

while [ $# -gt 0 ]; do
    case "$1" in
        --borne)
            if [ -n "${2:-}" ] && [ "${2#--}" = "$2" ]; then borne="$2"; shift 2
            else borne="${SUDO_USER:-}"; shift; fi
            [ -n "$borne" ] && [ "$borne" != "root" ] \
                || erreur "précisez l'utilisateur de la session graphique : --borne <utilisateur>" ;;
        --dossier) DOSSIER="${2:?}"; shift 2 ;;
        --desinstaller) action="desinstaller"; shift ;;
        -h|--help) sed -n '2,22p' "$0"; exit 0 ;;
        *) erreur "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || erreur "lancez ce script avec sudo"
command -v systemctl > /dev/null || erreur "systemd est nécessaire"

# ------------------------------------------------------------ Désinstallation
if [ "$action" = "desinstaller" ]; then
    systemctl disable --now scantock-maj.timer scantock-maj.path 2> /dev/null || true
    rm -f /etc/systemd/system/scantock-maj.service /etc/systemd/system/scantock-maj.timer \
        /etc/systemd/system/scantock-maj.path
    systemctl daemon-reload
    if [ -f "$DOSSIER/docker-compose.yml" ]; then (cd "$DOSSIER" && docker compose down) || true; fi
    vert "Scantock est arrêté et la mise à jour automatique désactivée."
    echo "Les données sont conservées dans $DOSSIER/data (supprimez le dossier $DOSSIER pour tout effacer)."
    exit 0
fi

# ------------------------------------------------------------ Prérequis
gras "1/5  Outils nécessaires (Git, Docker)…"
if command -v apt-get > /dev/null; then
    apt-get update -qq
    apt-get install -y -qq git curl ca-certificates > /dev/null
fi
command -v git > /dev/null || erreur "installez git, puis relancez"
if ! docker compose version > /dev/null 2>&1; then
    gras "     Installation de Docker (script officiel get.docker.com)…"
    curl -fsSL https://get.docker.com | sh
fi
systemctl enable --now docker > /dev/null 2>&1 || true
docker compose version > /dev/null 2>&1 || erreur "Docker Compose indisponible"

# ------------------------------------------------------------ Code source
gras "2/5  Récupération de Scantock depuis GitHub…"
if [ -d "$DOSSIER/.git" ]; then
    git -C "$DOSSIER" fetch --quiet origin main
    git -C "$DOSSIER" reset --hard --quiet origin/main
else
    mkdir -p "$(dirname "$DOSSIER")"
    git clone --quiet "$DEPOT_URL" "$DOSSIER"
fi
cd "$DOSSIER"
chmod +x scripts/linux/mise-a-jour.sh scripts/installer-linux.sh

# Réglages locaux : adresse de ce PC pour le QR code des téléphones.
ip="$(hostname -I 2> /dev/null | awk '{print $1}')"
if [ ! -f .env ]; then
    {
        echo "# Réglages locaux de Scantock (non suivis par Git)."
        [ -n "$ip" ] && echo "SCANTOCK_URL_PUBLIQUE=https://$ip:8443"
        echo "TZ=$(cat /etc/timezone 2> /dev/null || echo Europe/Paris)"
    } > .env
fi

# Ancienne installation « binaire » : on reprend ses données et on l'arrête.
if systemctl list-unit-files scantock.service > /dev/null 2>&1 \
    && systemctl cat scantock.service > /dev/null 2>&1; then
    systemctl disable --now scantock > /dev/null 2>&1 || true
    if [ ! -d data ] && [ -d /var/lib/scantock ]; then
        cp -a /var/lib/scantock data
        echo "     Données de l'ancienne installation reprises (/var/lib/scantock)."
    fi
fi

# ------------------------------------------------------------ Premier lancement
gras "3/5  Compilation de Scantock (de quelques minutes à près d'une heure sur un vieux PC)…"
docker compose build
./scripts/linux/mise-a-jour.sh --forcer > /dev/null || erreur "le démarrage a échoué (voir $DOSSIER/maj-auto.log)"

# ------------------------------------------------------------ Mise à jour automatique
gras "4/5  Mise à jour automatique…"
cat > /etc/systemd/system/scantock-maj.service <<EOF
[Unit]
Description=Mise à jour de Scantock depuis GitHub
After=network-online.target docker.service
Wants=network-online.target

[Service]
Type=oneshot
ExecStart=$DOSSIER/scripts/linux/mise-a-jour.sh
Nice=10
EOF
cat > /etc/systemd/system/scantock-maj.timer <<'EOF'
[Unit]
Description=Vérification des mises à jour de Scantock toutes les 10 minutes

[Timer]
OnBootSec=2min
OnUnitActiveSec=10min
AccuracySec=30s
Persistent=true

[Install]
WantedBy=timers.target
EOF
cat > /etc/systemd/system/scantock-maj.path <<EOF
[Unit]
Description=Demande de mise à jour de Scantock depuis la page Réglages

[Path]
PathExists=$DOSSIER/data/.demande-maj
Unit=scantock-maj.service

[Install]
WantedBy=multi-user.target
EOF
systemctl daemon-reload
systemctl enable --now scantock-maj.timer > /dev/null
systemctl enable --now scantock-maj.path > /dev/null

# ------------------------------------------------------------ Écran
gras "5/5  Écran…"
if [ -n "$borne" ]; then
    bash scripts/installer-linux.sh --ecran-seulement --borne "$borne"
elif ls /usr/share/xsessions/*.desktop > /dev/null 2>&1; then
    bash scripts/installer-linux.sh --ecran-seulement > /dev/null
fi

echo
vert "✔ Scantock est installé, démarré et relié à GitHub."
echo
gras "  Sur ce PC :            http://localhost:8080"
[ -n "$ip" ] && gras "  Depuis les téléphones : https://$ip:8443"
echo
echo "  Démarrage automatique à l'allumage du PC."
echo "  Mise à jour automatique : vérifiée toutes les 10 minutes (données sauvegardées dans $DOSSIER/sauvegardes)."
echo "  Journal des mises à jour : $DOSSIER/maj-auto.log"
echo "  Mettre à jour tout de suite : sudo $DOSSIER/scripts/linux/mise-a-jour.sh"
echo "  Réglages : $DOSSIER/.env   ·   Désinstallation : relancez ce script avec --desinstaller"
