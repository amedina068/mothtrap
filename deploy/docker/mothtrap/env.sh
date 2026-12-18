# The environment of each mothtrap process in the image. The wrapper
# /usr/local/bin/mothtrap, the start script and each s6 service source this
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

# v0.5.0 renamed the RUSTYBAR_* variables to MOTHTRAP_*. The old names work
# until v1.0.0. When only the old name of a variable of these scripts has a
# value, the new name gets that value. The app reads its own variables with
# the same fallback, logs a warning for each old name, and doctor lists them.
for mothtrap_name in DATA_DIR DB_WAIT_SECONDS MIGRATE ALERTS QUEUE_WORKER QUEUE_VERBOSE SCHEDULER; do
    eval "mothtrap_value=\"\${MOTHTRAP_${mothtrap_name}:-\${RUSTYBAR_${mothtrap_name}:-}}\""
    if [ -n "$mothtrap_value" ]; then
        export "MOTHTRAP_${mothtrap_name}=$mothtrap_value"
    fi
done
unset mothtrap_name mothtrap_value

mothtrap_data_dir="${MOTHTRAP_DATA_DIR:-/data}"

# The spool of the ingest stays in /data/spool. The image set this default
# as an ENV line before v0.5.0. A line in the Dockerfile cannot see the old
# name, so the default is here.
MOTHTRAP_SPOOL_DIR="${MOTHTRAP_SPOOL_DIR:-${RUSTYBAR_SPOOL_DIR:-/data/spool}}"
export MOTHTRAP_SPOOL_DIR

APP_KEY_FILE="${APP_KEY_FILE:-$mothtrap_data_dir/.secrets/app_key}"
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
