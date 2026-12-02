#!/usr/bin/env bash
# Installation du serveur Scantock sur Linux (Debian, Ubuntu, Raspberry Pi OS…).
#
#   curl -fsSL https://raw.githubusercontent.com/hugu641/Scantock/main/scripts/installer-linux.sh | sudo bash
#
# Le serveur est installé comme service système : il démarre tout seul à l'allumage
# du PC et redémarre automatiquement en cas de problème.
#
# Options :
#   --fichier <archive.tar.gz>  installe depuis une archive déjà téléchargée
#   --version <vX.Y.Z>          installe une version précise (par défaut : la dernière)
#   --desinstaller              retire le service (les données sont conservées)
#   --purger                    retire le service ET supprime toutes les données
#
# Relancer le script met simplement Scantock à jour (les données sont conservées).
set -euo pipefail

DEPOT="hugu641/Scantock"
BINAIRE="/usr/local/bin/scantock-server"
DONNEES="/var/lib/scantock"
CONFIG="/etc/scantock.env"
SERVICE="/etc/systemd/system/scantock.service"
UTILISATEUR="scantock"

vert() { printf '\033[32m%s\033[0m\n' "$*"; }
gras() { printf '\033[1m%s\033[0m\n' "$*"; }
erreur() { printf '\033[31mErreur : %s\033[0m\n' "$*" >&2; exit 1; }

fichier=""
version="latest"
action="installer"
while [ $# -gt 0 ]; do
    case "$1" in
        --fichier) fichier="${2:-}"; shift 2 ;;
        --version) version="${2:-}"; shift 2 ;;
        --desinstaller) action="desinstaller"; shift ;;
        --purger) action="purger"; shift ;;
        -h|--help) sed -n '2,16p' "$0"; exit 0 ;;
        *) erreur "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || erreur "lancez ce script avec sudo"
command -v systemctl >/dev/null || erreur "systemd est nécessaire (sinon, utilisez Docker : voir le README)"

# ------------------------------------------------------------ Désinstallation
if [ "$action" != "installer" ]; then
    systemctl disable --now scantock 2>/dev/null || true
    rm -f "$SERVICE" "$BINAIRE"
    systemctl daemon-reload
    if [ "$action" = "purger" ]; then
        rm -rf "$DONNEES" "$CONFIG"
        userdel "$UTILISATEUR" 2>/dev/null || true
        vert "Scantock et toutes ses données ont été supprimés."
    else
        vert "Scantock a été désinstallé. Les données sont conservées dans $DONNEES."
    fi
    exit 0
fi

# ------------------------------------------------------------ Téléchargement
case "$(uname -m)" in
    x86_64|amd64) arch="x86_64" ;;
    aarch64|arm64) arch="arm64" ;;
    *) erreur "architecture non prise en charge : $(uname -m) (utilisez Docker)" ;;
esac

travail="$(mktemp -d)"
trap 'rm -rf "$travail"' EXIT

if [ -z "$fichier" ]; then
    command -v curl >/dev/null || erreur "curl est nécessaire : sudo apt install curl"
    if [ "$version" = "latest" ]; then
        api="https://api.github.com/repos/$DEPOT/releases/latest"
    else
        api="https://api.github.com/repos/$DEPOT/releases/tags/$version"
    fi
    gras "Recherche de la version de Scantock ($arch)…"
    url="$(curl -fsSL "$api" 2>/dev/null \
        | grep -o "\"browser_download_url\": *\"[^\"]*linux-$arch\.tar\.gz\"" \
        | head -n 1 | sed 's/.*"\(https[^"]*\)"/\1/')" || true
    [ -n "$url" ] || erreur "aucune version publiée trouvée sur https://github.com/$DEPOT/releases
Publiez une version (tag vX.Y.Z), ou utilisez Docker : voir le README."
    gras "Téléchargement de $url"
    curl -fL --progress-bar "$url" -o "$travail/scantock.tar.gz"
    fichier="$travail/scantock.tar.gz"
fi
[ -f "$fichier" ] || erreur "archive introuvable : $fichier"
tar xzf "$fichier" -C "$travail"
nouveau="$(find "$travail" -type f -name scantock-server | head -n 1)"
[ -n "$nouveau" ] || erreur "scantock-server absent de l'archive"

# ------------------------------------------------------------ Installation
id "$UTILISATEUR" >/dev/null 2>&1 \
    || useradd --system --home-dir "$DONNEES" --shell /usr/sbin/nologin "$UTILISATEUR"
mkdir -p "$DONNEES"
chown -R "$UTILISATEUR:$UTILISATEUR" "$DONNEES"
chmod 750 "$DONNEES"

systemctl stop scantock 2>/dev/null || true
install -m 0755 "$nouveau" "$BINAIRE"

if [ ! -f "$CONFIG" ]; then
    cat > "$CONFIG" <<'EOF'
# Configuration du serveur Scantock (voir le README pour toutes les options).
# Après modification : sudo systemctl restart scantock
SCANTOCK_HTTP_PORT=8080
SCANTOCK_HTTPS_PORT=8443
# SCANTOCK_URL_PUBLIQUE=https://192.168.1.10:8443
# SCANTOCK_TLS_CERT=/etc/scantock/cert.pem
# SCANTOCK_TLS_KEY=/etc/scantock/key.pem
EOF
fi

cat > "$SERVICE" <<EOF
[Unit]
Description=Scantock - gestion de stock par code-barres
After=network-online.target
Wants=network-online.target

[Service]
User=$UTILISATEUR
Group=$UTILISATEUR
EnvironmentFile=-$CONFIG
ExecStart=$BINAIRE --data-dir $DONNEES
Restart=always
RestartSec=3
# Durcissement
NoNewPrivileges=true
ProtectSystem=strict
ProtectHome=true
PrivateTmp=true
ReadWritePaths=$DONNEES

[Install]
WantedBy=multi-user.target
EOF

systemctl daemon-reload
systemctl enable --now scantock >/dev/null

# Pare-feu : ouverture des ports si ufw ou firewalld est actif.
if command -v ufw >/dev/null && ufw status 2>/dev/null | grep -q "Status: active"; then
    ufw allow 8080/tcp >/dev/null && ufw allow 8443/tcp >/dev/null && echo "Pare-feu (ufw) : ports 8080 et 8443 ouverts."
elif command -v firewall-cmd >/dev/null && firewall-cmd --state >/dev/null 2>&1; then
    firewall-cmd --permanent --add-port=8080/tcp --add-port=8443/tcp >/dev/null && firewall-cmd --reload >/dev/null \
        && echo "Pare-feu (firewalld) : ports 8080 et 8443 ouverts."
fi

# ------------------------------------------------------------ Vérification
for _ in $(seq 1 20); do
    curl -fsS -o /dev/null http://127.0.0.1:8080/api/v1/statut 2>/dev/null && break
    sleep 0.5
done
if ! systemctl is-active --quiet scantock; then
    journalctl -u scantock -n 20 --no-pager || true
    erreur "le service ne démarre pas (voir le journal ci-dessus)"
fi

ip="$(hostname -I 2>/dev/null | awk '{print $1}')"
echo
vert "✔ Scantock est installé et démarré."
echo
gras "  Sur ce PC :            http://localhost:8080"
[ -n "$ip" ] && gras "  Depuis les téléphones : https://$ip:8443"
echo
echo "  Il démarre automatiquement à chaque allumage du PC."
echo "  Données : $DONNEES   ·   Configuration : $CONFIG"
echo "  Journal : journalctl -u scantock -f"
echo "  Mise à jour : relancez cette commande. Désinstallation : ajoutez --desinstaller"
