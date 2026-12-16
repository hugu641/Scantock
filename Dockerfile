# syntax=docker/dockerfile:1
#
# Image du serveur Scantock (headless).
# Multi-architecture (linux/amd64, linux/arm64) par compilation croisée :
# la compilation Rust tourne toujours sur l'architecture de la machine de build.

# ---------------------------------------------------------------- Interface web
FROM --platform=$BUILDPLATFORM node:22-bookworm-slim AS frontend
WORKDIR /src/frontend
COPY frontend/package.json frontend/package-lock.json ./
# Connexions lentes ou IPv6 défaillant : npm peut s'arrêter avec « Exit handler
# never called! ». On privilégie l'IPv4, on limite les connexions simultanées,
# on garde les paquets déjà téléchargés (cache) et on réessaie jusqu'à 3 fois.
ENV NODE_OPTIONS=--dns-result-order=ipv4first
RUN --mount=type=cache,target=/root/.npm \
    npm config set fetch-retries 5 \
    && npm config set fetch-retry-mintimeout 20000 \
    && npm config set fetch-retry-maxtimeout 120000 \
    && npm config set fetch-timeout 600000 \
    && npm config set maxsockets 4 \
    && for essai in 1 2 3; do \
         npm ci --no-audit --no-fund --prefer-offline && exit 0; \
         echo "npm ci a échoué (essai $essai/3), nouvel essai dans 15 s…"; sleep 15; \
       done; exit 1
COPY frontend/ ./
RUN npm run build

# ---------------------------------------------------------------- Serveur Rust
FROM --platform=$BUILDPLATFORM rust:1-bookworm AS serveur
ARG TARGETARCH
# Commit Git compilé (transmis par les scripts de mise à jour).
ARG SCANTOCK_COMMIT=""
WORKDIR /src
RUN set -eux; \
    case "$TARGETARCH" in \
      amd64) cible=x86_64-unknown-linux-gnu ;; \
      arm64) cible=aarch64-unknown-linux-gnu; \
             apt-get update; apt-get install -y --no-install-recommends gcc-aarch64-linux-gnu libc6-dev-arm64-cross; \
             rm -rf /var/lib/apt/lists/* ;; \
      *) echo "architecture non prise en charge : $TARGETARCH"; exit 1 ;; \
    esac; \
    echo "$cible" > /cible; \
    rustup target add "$cible"
ENV CARGO_TARGET_AARCH64_UNKNOWN_LINUX_GNU_LINKER=aarch64-linux-gnu-gcc \
    CC_aarch64_unknown_linux_gnu=aarch64-linux-gnu-gcc \
    SCANTOCK_FRONTEND_DIST=/src/frontend/dist \
    SCANTOCK_COMMIT=$SCANTOCK_COMMIT
COPY Cargo.toml Cargo.lock ./
COPY crates ./crates
# L'application Tauri n'est pas nécessaire pour le serveur : on la retire du workspace.
RUN sed -i 's|, "app/src-tauri"||' Cargo.toml
COPY --from=frontend /src/frontend/dist ./frontend/dist
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target \
    cargo build --release -p scantock-server --target "$(cat /cible)" \
    && cp "target/$(cat /cible)/release/scantock-server" /scantock-server

# ---------------------------------------------------------------- Image finale
FROM debian:bookworm-slim
RUN apt-get update \
    && apt-get install -y --no-install-recommends tzdata ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 1000 --home-dir /data --shell /usr/sbin/nologin scantock \
    && mkdir -p /data && chown scantock:scantock /data
COPY --from=serveur /scantock-server /usr/local/bin/scantock-server
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
# Retire d'éventuelles fins de ligne Windows (CRLF) ajoutées par Git sous Windows.
RUN sed -i 's/\r$//' /usr/local/bin/entrypoint.sh && chmod 0755 /usr/local/bin/entrypoint.sh
ENV SCANTOCK_DATA_DIR=/data \
    SCANTOCK_HTTP_PORT=8080 \
    SCANTOCK_HTTPS_PORT=8443 \
    TZ=Europe/Paris
VOLUME ["/data"]
EXPOSE 8080 8443
LABEL org.opencontainers.image.title="Scantock" \
      org.opencontainers.image.description="Gestion de stock par code-barres / QR code, auto-hébergée" \
      org.opencontainers.image.source="https://github.com/hugu641/Scantock" \
      org.opencontainers.image.licenses="MIT"
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
CMD ["scantock-server"]
