#!/command/with-contenv sh
# Prepares rustybar before s6 starts the services. The s6 oneshot
# rustybar-init runs this script one time on each start. Each longrun
# service depends on it. If the script fails, the container stops
# (S6_BEHAVIOUR_IF_STAGE2_FAILS=2).
#
# The /data volume holds:
#   /data/.secrets/app_key      the app key (mode 600), made on the first start
#   /data/.secrets/setup_nonce  the nonce of the setup token
#   /data/database.sqlite       the SQLite database
#   /data/storage               the storage folder of the app (/app/storage)
#   /data/spool                 the events that the ingest accepted, before
#                               the ingest worker writes them to the database
#   /data/caddy                 the TLS certificates, when APP_DOMAIN is set
#
# The steps:
#   1. Check that /data is writable, and make the folders.
#   2. Wait for the database.
#   3. The app key. A value in APP_KEY wins. Else the key file gives the key.
#      With no key, the script makes a key file only when the database is
#      empty. A database with data and no key stops the start, because a new
#      key cannot read the encrypted data.
#   4. Run the migrations (migrate --force).
#   5. Make a new setup token, so a setup URL from an old log stops working.
set -eu

configured_cache_store="${CACHE_STORE:-}"

. /etc/rustybar/env.sh

run_dir=/run/rustybar
mkdir -p "$run_dir"
date +%s > "$run_dir/started-at"
# The health check passes while this file exists. The migrations of a large
# database can run for many minutes.
touch "$run_dir/starting"

data_dir="$rustybar_data_dir"

fail() {
    echo "❌ $1"
    shift
    for line in "$@"; do
        echo "   $line"
    done
    exit 1
}

# 1. The data folder.
if ! mkdir -p "$data_dir" 2>/dev/null || ! [ -w "$data_dir" ]; then
    fail "rustybar cannot write to $data_dir." \
        "The container runs as the user $(id -u):$(id -g)." \
        "Use a named volume: -v rustybar:$data_dir" \
        "For a host folder, give it to that user: chown -R $(id -u):$(id -g) <folder>"
fi

(umask 077 && mkdir -p "$data_dir/.secrets")

if ! mkdir -p \
    "$data_dir/spool" \
    "$data_dir/caddy" \
    "$data_dir/storage/app/private" \
    "$data_dir/storage/app/public" \
    "$data_dir/storage/framework/sessions" \
    "$data_dir/storage/logs" 2>/dev/null; then
    fail "rustybar cannot make the folders in $data_dir." \
        "Give the folder to the user $(id -u):$(id -g): chown -R $(id -u):$(id -g) <folder>"
fi

# The v0.2.0 image used CACHE_STORE=file. env.sh changes it to database.
if [ "$configured_cache_store" = "file" ]; then
    echo "⚠️ CACHE_STORE=file is not supported. rustybar uses CACHE_STORE=database. Remove CACHE_STORE from your settings."
fi

# The "postgres" profile of docker-compose.yml starts a service with the name
# postgres. The app uses it only with the Postgres block of .env.example.
# Only a container on a Compose or user network (the Docker DNS server
# 127.0.0.11) can see that service, so the script looks up the name only
# there. The lookup has a time limit of 1 second. On some hosts, the DNS
# server does not answer for this name, and the lookup took 10 seconds.
if [ "${DB_CONNECTION:-sqlite}" = "sqlite" ] \
    && grep -q '^nameserver 127\.0\.0\.11' /etc/resolv.conf 2> /dev/null \
    && timeout 1 getent hosts postgres > /dev/null 2>&1; then
    echo "⚠️ The postgres service runs, but DB_CONNECTION is sqlite, so rustybar uses SQLite."
    echo "   To use Postgres, set the Postgres block of .env.example in .env. Then start the stack again."
fi

# 2. Wait for the database. migrate:status also tells if the database has
# data: each migration that ran has the status "ran".
# The command connects only to the database of the DB_* settings (for
# Postgres, DB_HOST or DATABASE_URL). A host that drops the packets does not
# answer a connection. Each attempt has a time limit of 5 seconds, so the
# wait stops after the time limit of the setting.
wait_seconds="${RUSTYBAR_DB_WAIT_SECONDS:-${AUTORUN_LARAVEL_MIGRATION_TIMEOUT:-300}}"
wait_start="$(date +%s)"
until status="$(timeout 5 /app/rustybar migrate:status --no-interaction 2>&1)"; do
    waited=$(($(date +%s) - wait_start))
    if [ "$waited" -ge "$wait_seconds" ]; then
        printf '%s\n' "$status" | tail -n 5
        fail "rustybar cannot read the database after ${wait_seconds} seconds." \
            "Check the DB_* settings. For Postgres, check that the server runs."
    fi
    if [ -z "${told_wait:-}" ]; then
        echo "⏳ rustybar waits for the database."
        told_wait=true
    fi
    sleep 1
done

populated=false
if printf '%s\n' "$status" | grep -Eq '[[:space:]]ran[[:space:]]*$'; then
    populated=true
fi

# 3. The app key.
if [ -z "${APP_KEY:-}" ]; then
    if [ "$populated" = true ]; then
        fail "The database has data, but rustybar has no app key." \
            "The key encrypts the sessions, the two-factor secrets and the notification settings." \
            "Restore the key file $APP_KEY_FILE from your backup of the $data_dir volume," \
            "or set APP_KEY to the key of this database. rustybar does not make a new key for a database with data."
    fi

    key="$(/app/rustybar key:generate --show --no-interaction 2>/dev/null | tr -d '\r\n' || true)"
    case "$key" in
        base64:*) ;;
        *) key="base64:$(head -c 32 /dev/urandom | base64 | tr -d '\n')" ;;
    esac

    (
        umask 077
        mkdir -p "$(dirname "$APP_KEY_FILE")"
        printf '%s\n' "$key" > "$APP_KEY_FILE.tmp"
        mv "$APP_KEY_FILE.tmp" "$APP_KEY_FILE"
    )
    APP_KEY="$key"
    export APP_KEY
    echo "🔑 rustybar made a new app key in $APP_KEY_FILE. Back up the $data_dir volume."
    echo "   The key encrypts the sessions and the notification settings."
fi

# 4. The migrations. Set RUSTYBAR_MIGRATE=false when another container runs
# them. AUTORUN_ENABLED=false of the v0.2.0 image has the same effect.
if [ "${RUSTYBAR_MIGRATE:-${AUTORUN_ENABLED:-true}}" = "true" ]; then
    if ! /app/rustybar migrate --force --no-interaction; then
        fail "The migrations failed. Read the lines above."
    fi
fi

# 5. A new setup token on each start. The ready service prints the new URL.
/app/rustybar setup-url --rotate --no-interaction > /dev/null 2>&1 \
    || echo "⚠️ rustybar cannot make a new setup token. The old setup URL still works."

rm -f "$run_dir/starting"
