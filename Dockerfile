# syntax=docker/dockerfile:1

# One image runs all of rustybar. One Rust binary (/app/rustybar) is the
# dashboard, the ingest of the SDKs, the queue worker and the scheduler.
# s6-overlay keeps these processes running:
#   - rustybar-web: the HTTP server on port 8080 (dashboard, ingest, /healthz)
#   - rustybar-queue: the queue worker (queue:work)
#   - rustybar-scheduler: the scheduler (schedule:work)
#   - rustybar-alerts: the alert dispatcher (alerts:dispatch --loop)
#   - rustybar-caddy: Caddy with automatic HTTPS, only when APP_DOMAIN is set
#   - rustybar-ready: prints the URL to open
# The oneshot rustybar-init runs first: it prepares /data, the app key and
# the migrations (deploy/docker/rustybar/init.sh).
#
# The volume /data holds the SQLite database, the app key, the storage
# folder, the spool of the ingest and the Caddy certificates. With no
# variables, the image runs SQLite on port 8080:
#
#   docker run -d -p 8080:8080 -v rustybar:/data ghcr.io/amedina068/rustybar
#
# docker-compose.yml also runs this image with Postgres 17 (the "postgres"
# profile).
ARG NODE_IMAGE=node:24-trixie-slim
ARG RUST_IMAGE=rust:1.99.1-slim-trixie
ARG CADDY_IMAGE=caddy:2.10-alpine
ARG RUNTIME_IMAGE=alpine:3.22
ARG ZIG_VERSION=0.15.2
ARG CARGO_ZIGBUILD_VERSION=0.24.1

############################################
# The frontend (Vite). The files in public/build are the same on each
# architecture, so this stage runs on the platform of the builder.
############################################
FROM --platform=$BUILDPLATFORM ${NODE_IMAGE} AS assets

WORKDIR /src

COPY package.json package-lock.json .npmrc ./
RUN --mount=type=cache,target=/root/.npm \
    npm ci --no-audit --no-fund

COPY vite.config.ts tsconfig.json tsconfig.node.json components.json ./
COPY resources/ ./resources/
COPY public/ ./public/
RUN npm run build

############################################
# The Rust binary: a static musl binary
#
# This stage runs on the platform of the builder, not on the target
# platform. cargo-zigbuild uses Zig as the C compiler and the linker for the
# musl target, so an arm64 image builds on an amd64 runner with no QEMU.
############################################
FROM --platform=$BUILDPLATFORM ${RUST_IMAGE} AS binary

ARG BUILDARCH
ARG TARGETARCH
ARG ZIG_VERSION
ARG CARGO_ZIGBUILD_VERSION

RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates curl xz-utils \
    && rm -rf /var/lib/apt/lists/*

# Zig and cargo-zigbuild for the architecture of the builder. The SHA-256
# sums come from ziglang.org/download/index.json and the GitHub release.
RUN set -eu; \
    case "$BUILDARCH" in \
        amd64) arch=x86_64; \
            zig_sum=02aa270f183da276e5b5920b1dac44a63f1a49e55050ebde3aecc9eb82f93239; \
            zigbuild_sum=32581c8e13f27a807bb244aaaac870522f5b51263c766cf77b1a99771ce9fa5c ;; \
        arm64) arch=aarch64; \
            zig_sum=958ed7d1e00d0ea76590d27666efbf7a932281b3d7ba0c6b01b0ff26498f667f; \
            zigbuild_sum=70bb4c9cc71a6d16211b9079996e3cd588671053312adeff4d043499ed887601 ;; \
        *) echo "The builder architecture $BUILDARCH is not supported." >&2; exit 1 ;; \
    esac; \
    curl -fsSL -o /tmp/zig.tar.xz "https://ziglang.org/download/${ZIG_VERSION}/zig-${arch}-linux-${ZIG_VERSION}.tar.xz"; \
    echo "${zig_sum}  /tmp/zig.tar.xz" | sha256sum -c -; \
    mkdir -p /opt/zig; \
    tar -xJf /tmp/zig.tar.xz -C /opt/zig --strip-components=1; \
    ln -s /opt/zig/zig /usr/local/bin/zig; \
    curl -fsSL -o /tmp/zigbuild.tar.xz "https://github.com/rust-cross/cargo-zigbuild/releases/download/v${CARGO_ZIGBUILD_VERSION}/cargo-zigbuild-${arch}-unknown-linux-gnu.tar.xz"; \
    echo "${zigbuild_sum}  /tmp/zigbuild.tar.xz" | sha256sum -c -; \
    tar -xJf /tmp/zigbuild.tar.xz -C /usr/local/bin --strip-components=1 "cargo-zigbuild-${arch}-unknown-linux-gnu/cargo-zigbuild"; \
    rm /tmp/zig.tar.xz /tmp/zigbuild.tar.xz

# Both musl targets, so the arm64 and the amd64 builds share this layer.
# musl-target prints the Rust target of a Docker architecture.
RUN rustup target add x86_64-unknown-linux-musl aarch64-unknown-linux-musl \
    && printf '%s\n' '#!/bin/sh' \
        'case "$1" in' \
        '    amd64) echo x86_64-unknown-linux-musl ;;' \
        '    arm64) echo aarch64-unknown-linux-musl ;;' \
        '    *) echo "The target architecture $1 is not supported." >&2; exit 1 ;;' \
        'esac' > /usr/local/bin/musl-target \
    && chmod 755 /usr/local/bin/musl-target

WORKDIR /src

# [profile.release] in Cargo.toml sets the release build. The binary keeps
# its symbol table, so a backtrace shows the function names.
ENV CARGO_TERM_COLOR=never

# The dependencies first, with an empty app, in a layer of their own. A
# change to the app code does not build them again. The target folder stays
# in the layer, so the cache of CI (type=gha) keeps the compiled
# dependencies.
#
# The amd64 and the arm64 builds use the same cargo registry cache. With
# sharing=locked, one build at a time uses it. Without the lock, the two
# builds unpack the same crate at the same time, and cargo fails with
# "File exists (os error 17)".
COPY Cargo.toml Cargo.lock build.rs ./
COPY .cargo/ ./.cargo/
COPY crates/ ./crates/
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    set -eu; \
    target="$(musl-target "$TARGETARCH")"; \
    mkdir -p src; \
    echo 'fn main() {}' > src/main.rs; \
    : > src/lib.rs; \
    cargo zigbuild --release --locked --target "$target" --bin rustybar; \
    rm -r src

# The build reads the migrations, the schema dump, the SDK snippets, the
# OpenAPI files, the Postman collection, the batch schema of the ingest
# protocol, the MCP tool lists and the demo events (tests/fixtures/events)
# at compile time.
COPY database/ ./database/
COPY docs/api/ ./docs/api/
COPY docs/ingest-v1.schema.json ./docs/ingest-v1.schema.json
COPY resources/data/ ./resources/data/
COPY resources/mcp/ ./resources/mcp/
COPY tests/fixtures/events/ ./tests/fixtures/events/
COPY src/ ./src/

# touch: the new source files must be newer than the build of the empty app.
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    set -eu; \
    target="$(musl-target "$TARGETARCH")"; \
    touch src/main.rs src/lib.rs build.rs; \
    cargo zigbuild --release --locked --target "$target" --bin rustybar; \
    cp "target/$target/release/rustybar" /rustybar

############################################
# The Caddy binary for automatic HTTPS
############################################
FROM ${CADDY_IMAGE} AS caddy

############################################
# Application image
############################################
FROM ${RUNTIME_IMAGE} AS app

# The release version. The publish workflow sets it from the git tag.
ARG APP_VERSION=dev
ENV APP_VERSION=${APP_VERSION}

# s6-overlay keeps the services running. curl is for the health check, the
# ready service and the commands of INSTALL.md. sqlite (the sqlite3 CLI) is
# for the compat suite and for backups. The user rustybar has the uid and the
# gid 33, as www-data in the v0.2.0 image, so an old /data volume stays
# writable after an upgrade.
RUN apk add --no-cache ca-certificates curl s6-overlay sqlite tzdata \
    && addgroup -S -g 33 rustybar \
    && adduser -S -D -H -u 33 -G rustybar -h /app -s /sbin/nologin rustybar \
    && mkdir -p /data /run \
    && chown rustybar:rustybar /data /run

COPY --from=caddy /usr/bin/caddy /usr/local/bin/caddy
COPY deploy/docker/Caddyfile /etc/caddy/Caddyfile

# --chmod also sets the mode of the new folder /etc/rustybar, so it must keep
# the x bit.
COPY --chmod=755 deploy/docker/rustybar/env.sh deploy/docker/rustybar/init.sh /etc/rustybar/
COPY --chmod=755 deploy/docker/rustybar/rustybar /usr/local/bin/rustybar
COPY deploy/docker/s6-rc.d/ /etc/s6-overlay/s6-rc.d/

# The app reads public/, resources/views/ and storage/ from APP_BASE_PATH.
# storage/ is a link to /data/storage, so the sessions and the files of the
# app stay in the volume.
WORKDIR /app
COPY --from=binary /rustybar /app/rustybar
COPY resources/views/ /app/resources/views/
COPY --from=assets /src/public/ /app/public/
RUN ln -s /data/storage /app/storage

USER rustybar

# The defaults for one container with SQLite. Each value can change with -e.
# APP_URL has no default here: env.sh derives it from APP_DOMAIN, or uses
# http://localhost:8080. SERVER_PORT has no default here: env.sh uses
# NGINX_HTTP_PORT (a v0.2.0 variable), else 8080.
ENV APP_NAME=rustybar \
    APP_ENV=production \
    APP_DEBUG=false \
    APP_BASE_PATH=/app \
    APP_KEY_FILE=/data/.secrets/app_key \
    SERVER_HOST=0.0.0.0 \
    SERVER_SHUTDOWN_TIMEOUT=5 \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    DB_DATABASE=/data/database.sqlite \
    QUEUE_CONNECTION=database \
    CACHE_STORE=database \
    SESSION_DRIVER=file \
    MAIL_MAILER=log \
    RUSTYBAR_SPOOL_DIR=/data/spool \
    S6_CMD_WAIT_FOR_SERVICES_MAXTIME=0 \
    S6_BEHAVIOUR_IF_STAGE2_FAILS=2 \
    S6_SERVICES_GRACETIME=8000 \
    S6_KILL_GRACETIME=500 \
    S6_VERBOSITY=1

VOLUME ["/data"]
EXPOSE 8080 80 443

# `docker stop` sends SIGTERM. s6 stops each service with SIGTERM. The server
# finishes the open requests (SERVER_SHUTDOWN_TIMEOUT, 5 s) and writes the
# spool one last time. s6 waits S6_SERVICES_GRACETIME (8 s) for the services.
STOPSIGNAL SIGTERM

# The start script runs the migrations before the server starts. During an
# upgrade of a large database, they can run for many minutes. While
# /run/rustybar/starting exists, the check passes with the output
# "waiting: rustybar runs the migrations", so the container does not become
# unhealthy.
HEALTHCHECK --interval=10s --timeout=3s --start-period=300s --start-interval=2s --retries=3 \
    CMD ["sh", "-c", "curl --silent --fail --output /dev/null http://127.0.0.1:${SERVER_PORT:-${NGINX_HTTP_PORT:-8080}}/up && exit 0; [ -e /run/rustybar/starting ] || exit 1; echo 'waiting: rustybar runs the migrations'"]

ENTRYPOINT ["/init"]
