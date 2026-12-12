# syntax=docker/dockerfile:1

# One image runs all of rustybar. s6-overlay keeps these processes running:
#   - NGINX and PHP-FPM (the dashboard), from serversideup/php
#   - rustybar-ingest, the Rust server for the Sentry and Rollbar routes
#   - the queue worker (queue:work)
#   - the scheduler (schedule:work)
#   - the alert dispatcher (rustybar:alerts:dispatch --loop)
#   - Caddy with automatic HTTPS, only when APP_DOMAIN is set
#   - the ready service, which prints the URL to open
#
# The volume /data holds the SQLite database, the app key, the storage
# folder, the spool of the ingest and the Caddy certificates. With no
# variables, the image runs SQLite on port 8080:
#
#   docker run -d -p 8080:8080 -v rustybar:/data ghcr.io/amedina068/rustybar
#
# docker-compose.yml also runs this image with Postgres 17 (the "postgres"
# profile).
ARG PHP_IMAGE=serversideup/php:8.4-fpm-nginx-trixie-v5.1.2
ARG NODE_IMAGE=node:24-trixie-slim
ARG CADDY_IMAGE=caddy:2.10-alpine
# The same Rust version as ingest/rust-toolchain.toml.
ARG RUST_IMAGE=rust:1.99.1-slim-trixie
ARG ZIG_VERSION=0.15.2
ARG CARGO_ZIGBUILD_VERSION=0.24.1

############################################
# The Rust ingest: a static musl binary
#
# This stage runs on the platform of the builder, not on the target
# platform. cargo-zigbuild uses Zig as the C compiler and the linker for the
# musl target, so an arm64 image builds on an amd64 runner with no QEMU.
############################################
FROM --platform=$BUILDPLATFORM ${RUST_IMAGE} AS ingest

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

WORKDIR /src

# The toolchain of the image is the pinned toolchain. This variable makes
# rustup skip the components of rust-toolchain.toml (rustfmt and clippy),
# because the build does not need them.
ENV RUSTUP_TOOLCHAIN=1.99.1

COPY ingest/ ./

RUN --mount=type=cache,target=/usr/local/cargo/registry \
    --mount=type=cache,target=/src/target,sharing=locked \
    set -eu; \
    case "$TARGETARCH" in \
        amd64) target=x86_64-unknown-linux-musl ;; \
        arm64) target=aarch64-unknown-linux-musl ;; \
        *) echo "The target architecture $TARGETARCH is not supported." >&2; exit 1 ;; \
    esac; \
    rustup target add "$target"; \
    cargo zigbuild --release --locked --target "$target" --bin rustybar-ingest; \
    cp "target/$target/release/rustybar-ingest" /rustybar-ingest

############################################
# Base: PHP with NGINX. The image has each PHP extension that the
# composer.lock needs, so this stage installs no extension.
############################################
FROM ${PHP_IMAGE} AS base

############################################
# Composer dependencies, without dev packages
############################################
FROM base AS vendor

COPY --chown=www-data:www-data composer.json composer.lock ./
RUN composer install \
        --no-dev \
        --no-interaction \
        --no-progress \
        --no-scripts \
        --no-autoloader \
        --prefer-dist

############################################
# Frontend build (Vite). The Wayfinder plugin runs `php artisan`,
# so this stage has PHP and Node.
############################################
FROM ${NODE_IMAGE} AS node

FROM base AS assets

USER root
COPY --from=node /usr/local/bin/node /usr/local/bin/node
COPY --from=node /usr/local/lib/node_modules /usr/local/lib/node_modules
RUN ln -s /usr/local/lib/node_modules/npm/bin/npm-cli.js /usr/local/bin/npm \
    && ln -s /usr/local/lib/node_modules/npm/bin/npx-cli.js /usr/local/bin/npx
USER www-data

COPY --chown=www-data:www-data package.json package-lock.json .npmrc ./
RUN npm ci --no-audit --no-fund

COPY --chown=www-data:www-data . .
COPY --from=vendor --chown=www-data:www-data /var/www/html/vendor ./vendor
RUN composer dump-autoload --no-dev --optimize \
    && npm run build

############################################
# The Caddy binary for automatic HTTPS
############################################
FROM ${CADDY_IMAGE} AS caddy

############################################
# Application image
############################################
FROM base AS app

# The release version. The publish workflow sets it from the git tag.
ARG APP_VERSION=dev
ENV APP_VERSION=${APP_VERSION}

USER root

# The database clients: sqlite3 for SQLite, and psql (postgresql-client) for
# Postgres. Laravel uses them to load a schema dump.
RUN apt-get update \
    && apt-get install -y --no-install-recommends \
        postgresql-client \
        sqlite3 \
    && rm -rf /var/lib/apt/lists/* /var/cache/apt/archives/*

COPY --from=ingest /rustybar-ingest /usr/local/bin/rustybar-ingest
COPY --from=caddy /usr/bin/caddy /usr/local/bin/caddy
COPY deploy/docker/Caddyfile /etc/caddy/Caddyfile

# serversideup/php includes each file in /etc/nginx/server-opts.d in the
# server block. This file sends the ingest routes to rustybar-ingest.
COPY deploy/docker/nginx/rustybar-ingest.conf /etc/nginx/server-opts.d/rustybar-ingest.conf

# The access log keeps no setup token and no login link. The file in
# conf.d removes them from the request line and the Referer. The log format
# "main" of the base image uses its variables. The grep stops the build if a
# new base image changes the log format.
COPY deploy/docker/nginx/rustybar-access-log.conf /etc/nginx/conf.d/rustybar-access-log.conf
RUN sed -i \
        -e 's/"\$request"/"$rustybar_log_request"/' \
        -e 's/"\$http_referer"/"$rustybar_log_referer"/' \
        /etc/nginx/nginx.conf.template \
    && grep -q '"\$rustybar_log_request"' /etc/nginx/nginx.conf.template \
    && grep -q '"\$rustybar_log_referer"' /etc/nginx/nginx.conf.template

# The image entrypoint runs these scripts at start, before s6 starts the
# services: 05 prepares /data, 50 (serversideup) runs the migrations, and 60
# prepares the instance.
COPY --chmod=755 deploy/docker/entrypoint.d/ /etc/entrypoint.d/

# The s6 services. Each one is a longrun that depends on "base". The ready
# service prints the last lines of the boot log, so it starts after the web
# server, the ingest, the queue worker and the scheduler.
COPY --chmod=755 deploy/docker/s6-rc.d/ /etc/s6-overlay/s6-rc.d/
RUN for service in rustybar-ingest rustybar-queue rustybar-scheduler rustybar-alerts rustybar-caddy rustybar-ready; do \
        echo longrun > "/etc/s6-overlay/s6-rc.d/${service}/type" \
        && mkdir -p "/etc/s6-overlay/s6-rc.d/${service}/dependencies.d" \
        && touch "/etc/s6-overlay/s6-rc.d/${service}/dependencies.d/base" \
        && touch "/etc/s6-overlay/user-bundles.d/user/contents.d/${service}"; \
    done \
    && for service in nginx php-fpm rustybar-ingest rustybar-queue rustybar-scheduler; do \
        touch "/etc/s6-overlay/s6-rc.d/rustybar-ready/dependencies.d/${service}"; \
    done \
    && mkdir -p /data/storage/app /data/spool \
    && chown -R www-data:www-data /data

USER www-data

# The defaults for one container with SQLite. Each value can change with -e.
# APP_URL has no default here: config/app.php derives it from APP_DOMAIN, or
# uses http://localhost:8080.
ENV APP_NAME=rustybar \
    APP_ENV=production \
    APP_DEBUG=false \
    APP_KEY_FILE=/data/.secrets/app_key \
    LARAVEL_STORAGE_PATH=/data/storage \
    LOG_CHANNEL=stderr \
    DB_CONNECTION=sqlite \
    DB_DATABASE=/data/database.sqlite \
    QUEUE_CONNECTION=database \
    CACHE_STORE=file \
    SESSION_DRIVER=file \
    MAIL_MAILER=log \
    INERTIA_SSR_ENABLED=false \
    AUTORUN_ENABLED=true \
    AUTORUN_LARAVEL_MIGRATION_ISOLATION=true \
    AUTORUN_LARAVEL_MIGRATION_TIMEOUT=300 \
    RUSTYBAR_PREPARE_ON_START=true \
    RUSTYBAR_INGEST_ADDR=127.0.0.1:8081 \
    RUSTYBAR_INGEST_HEALTH_URL=http://127.0.0.1:8081/healthz \
    PHP_OPCACHE_ENABLE=1 \
    HEALTHCHECK_PATH=/up \
    SHOW_WELCOME_MESSAGE=false \
    S6_KILL_GRACETIME=500

COPY --chown=www-data:www-data . .
COPY --from=vendor --chown=www-data:www-data /var/www/html/vendor ./vendor
COPY --from=assets --chown=www-data:www-data /var/www/html/public/build ./public/build

RUN composer dump-autoload --no-dev --optimize \
    && mkdir -p storage/app/public storage/framework/cache/data storage/framework/sessions storage/framework/views storage/logs bootstrap/cache

VOLUME ["/data"]
EXPOSE 8080 80 443

# `docker stop` sends SIGTERM. s6 stops each service with its own signal
# (SIGQUIT for NGINX and PHP-FPM, SIGTERM for the others), and each one
# stops in less than one second. The ingest writes its spool position
# first. The base image uses SIGQUIT, but s6 does not stop on SIGQUIT, so
# Docker killed the container after 10 seconds. After the services stop,
# s6 waits S6_KILL_GRACETIME (500 ms, not 3 s) for the other processes.
STOPSIGNAL SIGTERM

# /up also checks the ingest. The entrypoint runs the migrations before the
# web server starts, with no time limit. During an upgrade of a large
# database, they can run for many minutes. While the entrypoint runs (it is
# process 1 until it starts s6), the check passes with the output
# "waiting: the entrypoint runs the migrations", so the container does not
# become unhealthy. AUTORUN_LARAVEL_MIGRATION_TIMEOUT is only the wait for
# the database connection.
HEALTHCHECK --interval=10s --timeout=3s --start-period=300s --start-interval=2s --retries=3 \
    CMD ["sh", "-c", "curl --silent --fail --output /dev/null http://127.0.0.1:${NGINX_HTTP_PORT:-8080}${HEALTHCHECK_PATH} && exit 0; grep -q serversideup-entrypoint /proc/1/cmdline || exit 1; echo 'waiting: the entrypoint runs the migrations'"]
