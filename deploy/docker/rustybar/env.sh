# The environment of each rustybar process in the image. The wrapper
# /usr/local/bin/rustybar, the start script and each s6 service source this
# file. It keeps the variables of the v0.2.0 image (PHP) working:
#
#   APP_KEY        When it is empty, the key file APP_KEY_FILE gives the key.
#   APP_URL        When it is empty: https://<APP_DOMAIN>, else
#                  http://localhost:8080.
#   SERVER_PORT    When it is empty: NGINX_HTTP_PORT, else 8080.
#   CACHE_STORE    The Rust app has no "file" store. "file" becomes
#                  "database". The start script prints one warning line.
#   DATABASE_URL   When it is empty: DB_URL.
#
# The file sets variables only. It prints nothing, and it does not stop the
# shell that sources it.

rustybar_data_dir="${RUSTYBAR_DATA_DIR:-/data}"

APP_KEY_FILE="${APP_KEY_FILE:-$rustybar_data_dir/.secrets/app_key}"
export APP_KEY_FILE

if [ -z "${APP_KEY:-}" ] && [ -r "$APP_KEY_FILE" ] && [ -s "$APP_KEY_FILE" ]; then
    APP_KEY="$(tr -d '\r\n' < "$APP_KEY_FILE")"
    export APP_KEY
fi

if [ -z "${APP_URL:-}" ]; then
    if [ -n "${APP_DOMAIN:-}" ]; then
        APP_URL="https://${APP_DOMAIN}"
    else
        APP_URL="http://localhost:8080"
    fi
    export APP_URL
fi

SERVER_PORT="${SERVER_PORT:-${NGINX_HTTP_PORT:-8080}}"
export SERVER_PORT

if [ "${CACHE_STORE:-}" = "file" ]; then
    CACHE_STORE=database
    export CACHE_STORE
fi

if [ -z "${DATABASE_URL:-}" ] && [ -n "${DB_URL:-}" ]; then
    DATABASE_URL="$DB_URL"
    export DATABASE_URL
fi
