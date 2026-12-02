#!/bin/sh
# Point d'entrée de l'image Docker : corrige les droits du volume /data
# (souvent créé par Docker en root), puis lance le serveur en utilisateur non privilégié.
set -e

if [ "$(id -u)" = "0" ]; then
    if [ "$(stat -c %u /data)" != "1000" ]; then
        chown -R 1000:1000 /data
    fi
    exec setpriv --reuid=1000 --regid=1000 --init-groups "$@"
fi
exec "$@"
