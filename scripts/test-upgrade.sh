#!/bin/sh
# Tests the upgrade from the v0.2.0 image (PHP) to a new image on the same
# /data volume.
#
# The steps:
#   1. The old image makes the owner, a project, one issue and a Slack
#      channel. Laravel PHP encrypts the channel config with the key file.
#   2. The new image starts on the same volume with no APP_KEY. It must run
#      the new migrations and use the key file of the old image.
#   3. The owner logs in with the old password. The issue list shows the old
#      issue. The channel page reads the encrypted config of the old image.
#   4. The old DSN still works: the worker writes a new issue.
#
# Usage: test-upgrade.sh <new image> [old image] [host port]
# The script needs docker, curl and python3. It removes its container and
# its volume at the end.
set -eu

new_image=${1:?Give the new image name, for example rustybar:local}
old_image=${2:-ghcr.io/amedina068/rustybar:0.2.0}
port=${3:-48161}
name="rustybar-upgrade-test-$$"
base="http://127.0.0.1:$port"
password="upgrade-password-1"
script_dir=$(cd "$(dirname "$0")" && pwd)

cleanup() {
    docker rm -f "$name" > /dev/null 2>&1 || true
    docker volume rm "$name" > /dev/null 2>&1 || true
}
trap cleanup EXIT

failed=0
pass() { echo "ok    $1"; }
fail() {
    echo "FAIL  $1"
    failed=1
}

start() {
    docker run -d --name "$name" -p "127.0.0.1:$port:8080" -v "$name:/data" \
        -e APP_URL="$base" "$1" > /dev/null
    attempt=0
    until curl -fsS -o /dev/null "$base/up" 2> /dev/null; do
        attempt=$((attempt + 1))
        if [ "$attempt" -gt 180 ]; then
            echo "$1 did not answer on /up in 180 seconds."
            docker logs "$name" 2>&1 | tail -30
            exit 1
        fi
        sleep 1
    done
}

# The ingest reads a new key within 5 seconds. Until then it answers 403.
send_event_until_200() {
    attempt=0
    while [ "$(send_event "$1" "$2")" != 200 ]; do
        attempt=$((attempt + 1))
        [ "$attempt" -lt 30 ] || return 1
        sleep 1
    done
}

send_event() {
    curl -s -o /dev/null -w '%{http_code}' -X POST "$base/api/1/store/" \
        -H 'Content-Type: application/json' \
        -H "X-Sentry-Auth: Sentry sentry_version=7, sentry_key=$1, sentry_client=upgrade-test/1.0" \
        -d "{\"platform\":\"python\",\"level\":\"error\",\"exception\":{\"values\":[{\"type\":\"UpgradeError\",\"value\":\"$2\"}]}}"
}

issue_count() {
    docker exec "$name" sqlite3 /data/database.sqlite 'select count(*) from issues'
}

wait_for_issues() {
    attempt=0
    while [ "$(issue_count)" -lt "$1" ] && [ "$attempt" -lt 30 ]; do
        attempt=$((attempt + 1))
        sleep 1
    done
    [ "$(issue_count)" -ge "$1" ]
}

# 1. The old image. It is the PHP image of v0.2.0, so it runs the PHP commands.
echo "Starting $old_image ..."
start "$old_image"
install=$(docker exec "$name" php artisan rustybar:install --name="Up Grade" \
    --email=upgrade@example.com --organization=Upgrade --project=Backend \
    --json --no-interaction 2> /dev/null)
key=$(printf '%s\n' "$install" | sed -n 's|.*"dsn": "http://\([0-9a-f]*\)@.*|\1|p')
if [ -z "$key" ]; then
    echo "rustybar:install of $old_image gave no DSN."
    exit 1
fi
docker exec "$name" php artisan tinker --execute "
    \$user = App\\Models\\User::first();
    \$user->password = Illuminate\\Support\\Facades\\Hash::make('$password');
    \$user->save();
    App\\Models\\NotificationChannel::create(['organization_id' => 1, 'type' => 'slack',
        'name' => 'Ops Slack', 'is_active' => true,
        'config' => ['url' => 'https://hooks.slack.com/services/T000/B000/upgrade']]);
" > /dev/null
if ! send_event_until_200 "$key" 'before the upgrade' || ! wait_for_issues 1; then
    echo "$old_image did not write the first issue."
    exit 1
fi
docker stop -t 30 "$name" > /dev/null
docker rm "$name" > /dev/null

# 2. The new image on the same volume.
echo "Starting $new_image on the same volume ..."
start "$new_image"
logs=$(docker logs "$name" 2>&1)
case "$logs" in
    *"made a new app key"*) fail "the new image made a new app key" ;;
    *) pass "the new image used the key file of the old image" ;;
esac
case "$logs" in
    *"migrations failed"*) fail "the migrations of the new image failed" ;;
    *) pass "the new image ran the migrations on the old database" ;;
esac

# 3. The old password, the old issue and the encrypted channel config.
if python3 -I "$script_dir/upgrade-check.py" "$base" upgrade@example.com "$password"; then
    pass "the owner logs in and sees the old issue and the old channel config"
else
    fail "the pages of the new image do not show the data of the old image"
fi

# 4. The old DSN.
if send_event_until_200 "$key" 'after the upgrade' && wait_for_issues 2; then
    pass "the old DSN works and the worker writes the new issue"
else
    fail "the new image did not write an event of the old DSN"
fi

exit "$failed"
