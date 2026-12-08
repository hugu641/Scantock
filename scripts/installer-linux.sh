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
#   --borne [utilisateur]       ce PC sert aussi de poste de scan : à l'ouverture de
#                               session, Scantock s'affiche en plein écran (mode borne)
#   --ecran-seulement           installe uniquement l'écran (raccourci, mode borne), sans
#                               le serveur (utilisé quand le serveur tourne dans Docker)
#
# Si un bureau graphique est présent, un raccourci « Scantock » est ajouté au menu.
#
# Relancer le script met simplement Scantock à jour (les données sont conservées).
set -euo pipefail

DEPOT="hugu641/Scantock"
BINAIRE="/usr/local/bin/scantock-server"
DONNEES="/var/lib/scantock"
CONFIG="/etc/scantock.env"
SERVICE="/etc/systemd/system/scantock.service"
UTILISATEUR="scantock"
LANCEUR="/usr/local/bin/scantock-ecran"
MENU="/usr/share/applications/scantock.desktop"
ICONE="/usr/share/icons/hicolor/scalable/apps/scantock.svg"
AUTOLOGIN_LIGHTDM="/etc/lightdm/lightdm.conf.d/50-scantock-borne.conf"

vert() { printf '\033[32m%s\033[0m\n' "$*"; }
gras() { printf '\033[1m%s\033[0m\n' "$*"; }
erreur() { printf '\033[31mErreur : %s\033[0m\n' "$*" >&2; exit 1; }

fichier=""
version="latest"
action="installer"
borne=""
ecran_seulement=""
while [ $# -gt 0 ]; do
    case "$1" in
        --fichier) fichier="${2:-}"; shift 2 ;;
        --version) version="${2:-}"; shift 2 ;;
        --desinstaller) action="desinstaller"; shift ;;
        --purger) action="purger"; shift ;;
        --borne)
            # Utilisateur de la session graphique : celui qui a lancé sudo, par défaut.
            if [ -n "${2:-}" ] && [ "${2#--}" = "$2" ]; then borne="$2"; shift 2
            else borne="${SUDO_USER:-}"; shift; fi
            [ -n "$borne" ] && [ "$borne" != "root" ] \
                || erreur "précisez l'utilisateur de la session graphique : --borne <utilisateur>"
            id "$borne" >/dev/null 2>&1 || erreur "utilisateur inconnu : $borne" ;;
        --ecran-seulement) ecran_seulement="oui"; shift ;;
        -h|--help) sed -n '2,23p' "$0"; exit 0 ;;
        *) erreur "option inconnue : $1" ;;
    esac
done

[ "$(id -u)" -eq 0 ] || erreur "lancez ce script avec sudo"
command -v systemctl >/dev/null || erreur "systemd est nécessaire (sinon, utilisez Docker : voir le README)"

# ------------------------------------------------------------ Désinstallation
if [ "$action" != "installer" ]; then
    systemctl disable --now scantock 2>/dev/null || true
    rm -f "$SERVICE" "$BINAIRE" "$LANCEUR" "$MENU" "$ICONE" "$AUTOLOGIN_LIGHTDM"
    rm -f /home/*/.config/autostart/scantock-borne.desktop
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

if [ -z "$ecran_seulement" ]; then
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

fi # fin de l'installation du serveur (absente en mode --ecran-seulement)

# ------------------------------------------------------------ Écran (poste de scan)
# Lanceur : attend le serveur puis ouvre Scantock dans un navigateur, en fenêtre
# d'application, ou en plein écran avec --kiosque.
cat > "$LANCEUR" <<'FIN_LANCEUR'
#!/bin/sh
# Ouvre l'interface Scantock de ce PC. Option --kiosque : plein écran (Alt+F4 pour quitter).
[ -f /etc/scantock.env ] && . /etc/scantock.env
PORT="${SCANTOCK_HTTP_PORT:-8080}"
URL="http://localhost:$PORT/"
kiosque=0; [ "${1:-}" = "--kiosque" ] && kiosque=1

# Attend que le serveur réponde (démarrage du PC).
i=0
while [ $i -lt 90 ]; do
    if command -v curl >/dev/null; then curl -fs -o /dev/null "${URL}api/v1/statut" && break
    else bash -c "exec 3<>/dev/tcp/127.0.0.1/$PORT" 2>/dev/null && break; fi
    i=$((i + 1)); sleep 1
done

# Écran toujours allumé en mode borne.
if [ $kiosque -eq 1 ] && command -v xset >/dev/null; then xset s off -dpms 2>/dev/null || true; fi

for nav in chromium chromium-browser google-chrome google-chrome-stable; do
    if command -v "$nav" >/dev/null; then
        set -- --user-data-dir="$HOME/.local/share/scantock-ecran" --no-first-run --noerrdialogs \
            --disable-infobars --disable-session-crashed-bubble --password-store=basic \
            --check-for-update-interval=31536000
        if [ $kiosque -eq 1 ]; then exec "$nav" "$@" --kiosk "$URL"; fi
        exec "$nav" "$@" --app="$URL"
    fi
done
for nav in firefox-esr firefox; do
    if command -v "$nav" >/dev/null; then
        if [ $kiosque -eq 1 ]; then exec "$nav" --kiosk "$URL"; fi
        exec "$nav" --new-window "$URL"
    fi
done
command -v xdg-open >/dev/null && exec xdg-open "$URL"
echo "Aucun navigateur trouvé : ouvrez $URL" >&2
exit 1
FIN_LANCEUR
chmod 0755 "$LANCEUR"

# Icône et entrée de menu (utiles si un bureau graphique est installé).
mkdir -p "$(dirname "$ICONE")" /usr/share/applications
cat > "$ICONE" <<'FIN_ICONE'
<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 64 64"><rect width="64" height="64" rx="14" fill="#0f766e"/><path d="M14 22 32 13l18 9v20l-18 9-18-9z" fill="#ccfbf1"/><path d="M14 22l18 9 18-9M32 31v20" stroke="#0f766e" stroke-width="3" fill="none"/><path d="M20 38v6M24 39v6M27 40v6" stroke="#0f766e" stroke-width="2"/></svg>
FIN_ICONE
cat > "$MENU" <<FIN_MENU
[Desktop Entry]
Type=Application
Name=Scantock
Comment=Gestion de stock par code-barres
Exec=$LANCEUR
Icon=scantock
Terminal=false
Categories=Office;
FIN_MENU

autologin=""
if [ -n "$borne" ]; then
    # Un navigateur est nécessaire ; on en installe un si besoin.
    if ! command -v chromium >/dev/null && ! command -v chromium-browser >/dev/null \
        && ! command -v google-chrome >/dev/null && ! command -v firefox-esr >/dev/null \
        && ! command -v firefox >/dev/null; then
        command -v apt-get >/dev/null || erreur "installez un navigateur (Chromium ou Firefox), puis relancez"
        gras "Installation d'un navigateur…"
        apt-get update -qq && { apt-get install -y -qq chromium || apt-get install -y -qq firefox-esr; } \
            || erreur "installation du navigateur impossible"
    fi
    maison="$(getent passwd "$borne" | cut -d: -f6)"
    groupe="$(id -gn "$borne")"
    install -d -o "$borne" -g "$groupe" "$maison/.config" "$maison/.config/autostart"
    cat > "$maison/.config/autostart/scantock-borne.desktop" <<FIN_AUTO
[Desktop Entry]
Type=Application
Name=Scantock (borne)
Comment=Affiche Scantock en plein écran à l'ouverture de session
Exec=$LANCEUR --kiosque
X-GNOME-Autostart-enabled=true
FIN_AUTO
    chown "$borne:$groupe" "$maison/.config/autostart/scantock-borne.desktop"

    # Ouverture de session automatique : la borne redémarre seule après une coupure.
    if [ -d /etc/lightdm ]; then
        mkdir -p "$(dirname "$AUTOLOGIN_LIGHTDM")"
        printf '[Seat:*]\nautologin-user=%s\nautologin-user-timeout=0\n' "$borne" > "$AUTOLOGIN_LIGHTDM"
        autologin="oui"
    elif [ -f /etc/gdm3/custom.conf ]; then
        sed -i -e '/^[[:space:]]*#*[[:space:]]*AutomaticLoginEnable/d' \
            -e '/^[[:space:]]*#*[[:space:]]*AutomaticLogin[[:space:]]*=/d' /etc/gdm3/custom.conf
        sed -i "/^\[daemon\]/a AutomaticLoginEnable=true\nAutomaticLogin=$borne" /etc/gdm3/custom.conf
        autologin="oui"
    fi
fi

if [ -n "$ecran_seulement" ]; then
    vert "✔ Écran Scantock installé (menu « Scantock », commande scantock-ecran)."
    [ -n "$borne" ] && echo "  Mode borne activé pour « $borne » : redémarrez le PC pour l'activer."
    exit 0
fi

ip="$(hostname -I 2>/dev/null | awk '{print $1}')"
echo
vert "✔ Scantock est installé et démarré."
echo
gras "  Sur ce PC :            http://localhost:8080"
[ -n "$ip" ] && gras "  Depuis les téléphones : https://$ip:8443"
echo
echo "  Il démarre automatiquement à chaque allumage du PC."
if [ -n "$borne" ]; then
    echo "  Mode borne : à l'ouverture de session de « $borne », Scantock s'affiche en plein écran"
    echo "  (Alt+F4 pour en sortir). Redémarrez le PC pour l'activer."
    if [ -n "$autologin" ]; then echo "  La session de « $borne » s'ouvre automatiquement au démarrage."
    else echo "  Activez la connexion automatique de « $borne » dans les réglages du système."; fi
else
    echo "  Ouvrir Scantock sur ce PC : menu « Scantock », ou la commande scantock-ecran"
fi
echo "  Données : $DONNEES   ·   Configuration : $CONFIG"
echo "  Journal : journalctl -u scantock -f"
echo "  Mise à jour : relancez cette commande. Désinstallation : ajoutez --desinstaller"
