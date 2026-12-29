#!/bin/sh
# Tests the upgrade from an old image to a new image on the same /data
# volume. By default the old image is the v0.2.0 image (PHP). With
# --from-rust <tag>, the old image is a Rust image (v0.3.0 or later).
#
# The steps:
#   1. The old image makes the owner, a project, one issue and a Slack
#      channel. The issue comes from an event that the script sends to the
#      Sentry route of the old image with the DSN key of the project. The
#      images of v0.9.0 and later have no Sentry route, so the event goes to
#      /api/ingest/v1/batch with the browser key.
#      The old image encrypts the channel config with the key file.
#      The PHP image uses `rustybar:install` and tinker. A Rust image uses
#      `install` and `demo`. The images of v0.4.0 and older have the old
#      image name (ghcr.io/amedina068/rustybar) and the old CLI name
#      (rustybar). v0.5.0 renamed both to mothtrap.
#   2. The new image starts on the same volume with no APP_KEY. It must run
#      the new migrations and use the key file of the old image.
#   3. The owner logs in with the old password. The issue list shows the old
#      issue. The channel page reads the encrypted config of the old image.
#      Each old project has one server key, stored as a digest, and
#      one browser key. The keys of v0.4.0 and older start with rbs_ and
#      rbp_. The keys of v0.5.0 and later start with mts_ and mtp_. The
#      Keys page shows the server key only as a hint. A rotate of a server
#      key shows the new key one time.
#   4. v0.9.0 removed the Sentry route. The old DSN gets 404, and the worker
#      writes nothing for it. An event with the browser key of the project
#      to /api/ingest/v1/batch gets 202, and the worker writes a new issue.
#
# Usage: test-upgrade.sh <new image> [old image] [host port]
#        test-upgrade.sh --from-rust <tag> <new image> [host port]
# Examples:
#   test-upgrade.sh mothtrap:local
#   test-upgrade.sh --from-rust v0.4.0 mothtrap:local
#   test-upgrade.sh --from-rust v0.5.0 mothtrap:local
#   test-upgrade.sh --from-rust v0.6.0 mothtrap:local
#   test-upgrade.sh --from-rust v0.7.0 mothtrap:local
#   test-upgrade.sh --from-rust v0.8.0 mothtrap:local
#   test-upgrade.sh --from-rust v0.14.0 mothtrap:local
# The script needs docker, curl and python3. It removes its container and
# its volume at the end. It never prints a key.
set -eu

from_rust=
old_sentry_route=1
if [ "${1:-}" = "--from-rust" ]; then
    tag=${2:?Give the tag of the old Rust image, for example v0.3.7}
    from_rust=1
    shift 2
fi
new_image=${1:?Give the new image name, for example mothtrap:local}
# The images of v0.4.0 and older and their CLI have the old name rustybar.
old_cli=rustybar
if [ -n "$from_rust" ]; then
    case "$tag" in
        v0.3.* | v0.4.*) old_image="ghcr.io/amedina068/rustybar:${tag#v}" ;;
        *)
            old_image="ghcr.io/amedina068/mothtrap:${tag#v}"
            old_cli=mothtrap
            ;;
    esac
    case "$tag" in
        v0.[3-8].*) ;;
        *) old_sentry_route= ;;
    esac
    port=${2:-48161}
else
    old_image=${2:-ghcr.io/amedina068/rustybar:0.2.0}
    port=${3:-48161}
fi
name="mothtrap-upgrade-test-$$"
base="http://127.0.0.1:$port"
password="upgrade-password-1"
script_dir=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)

cleanup() {
    docker rm -f "$name" > /dev/null 2>&1 || true
    docker volume rm "$name" > /dev/null 2>&1 || true
    rm -rf "$work"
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

# The answer headers of the last event go to $work/headers.
send_event() {
    curl -s -o /dev/null -D "$work/headers" -w '%{http_code}' -X POST "$base/api/$project/store/" \
        -H 'Content-Type: application/json' \
        -H "X-Sentry-Auth: Sentry sentry_version=7, sentry_key=$1, sentry_client=upgrade-test/1.0" \
        -d "{\"platform\":\"python\",\"level\":\"error\",\"exception\":{\"values\":[{\"type\":\"UpgradeError\",\"value\":\"$2\"}]}}"
}

# Sends one event to the route of the protocol v1 with a browser key in the
# query, and prints the status. The key is not printed.
send_batch() {
    curl -s -o /dev/null -w '%{http_code}' -X POST "$base/api/ingest/v1/batch?key=$1" \
        -H 'Content-Type: application/json' \
        -d "{\"sdk\":{\"name\":\"mothtrap.upgrade-test\",\"version\":\"1.0.0\"},\"items\":[{\"type\":\"event\",\"data\":{\"platform\":\"python\",\"level\":\"error\",\"exceptions\":[{\"type\":\"UpgradeError\",\"message\":\"$2\"}]}}]}"
}

# The v1 route answers 202 for an accepted batch. The ingest reads the keys
# within 5 seconds. Until then it answers 403.
send_batch_until_202() {
    attempt=0
    while [ "$(send_batch "$1" "$2")" != 202 ]; do
        attempt=$((attempt + 1))
        [ "$attempt" -lt 30 ] || return 1
        sleep 1
    done
}

sql() {
    docker exec "$name" sqlite3 /data/database.sqlite "$1"
}

# Waits up to 30 seconds for an issue with this title.
wait_for_title() {
    attempt=0
    while [ "$(sql "select count(*) from issues where title = '$1'")" = 0 ] && [ "$attempt" -lt 30 ]; do
        attempt=$((attempt + 1))
        sleep 1
    done
    [ "$(sql "select count(*) from issues where title = '$1'")" != 0 ]
}

issue_count() {
    sql 'select count(*) from issues'
}

wait_for_issues() {
    attempt=0
    while [ "$(issue_count)" -lt "$1" ] && [ "$attempt" -lt 30 ]; do
        attempt=$((attempt + 1))
        sleep 1
    done
    [ "$(issue_count)" -ge "$1" ]
}

# 1. The old image.
echo "Starting $old_image ..."
start "$old_image"
if [ -n "$from_rust" ]; then
    # A Rust image. `install` prepares the instance. `demo` makes an owner
    # with a known password, 2 projects and an encrypted Slack channel
    # ("#errors on Slack"). The checks use the first demo project.
    email=ana@example.com
    channel="#errors on Slack"
    docker exec "$name" "$old_cli" install --name="Up Grade" --email=upgrade@example.com \
        --organization=Upgrade --project=Backend --json --no-interaction > /dev/null
    docker exec "$name" "$old_cli" demo --email="$email" --password="$password" --json > /dev/null
    project=$(sql "select p.id from projects p join organizations o on o.id = p.organization_id
        where o.slug <> 'upgrade' order by p.id limit 1")
    if [ -n "$old_sentry_route" ]; then
        key=$(sql "select public_key from project_keys where project_id = $project
            and kind = 'sentry' and is_active = 1 limit 1")
    else
        key=$(sql "select public_key from project_keys where project_id = $project
            and kind = 'rustybar' and scope = 'browser' and is_active = 1 order by id limit 1")
    fi
else
    # The PHP image of v0.2.0, so it runs the PHP commands.
    email=upgrade@example.com
    channel="Ops Slack"
    project=1
    install=$(docker exec "$name" php artisan rustybar:install --name="Up Grade" \
        --email="$email" --organization=Upgrade --project=Backend \
        --json --no-interaction 2> /dev/null)
    key=$(printf '%s\n' "$install" | sed -n 's|.*"dsn": "http://\([0-9a-f]*\)@.*|\1|p')
    docker exec "$name" php artisan tinker --execute "
        \$user = App\\Models\\User::first();
        \$user->password = Illuminate\\Support\\Facades\\Hash::make('$password');
        \$user->save();
        App\\Models\\NotificationChannel::create(['organization_id' => 1, 'type' => 'slack',
            'name' => '$channel', 'is_active' => true,
            'config' => ['url' => 'https://hooks.slack.com/services/T000/B000/upgrade']]);
    " > /dev/null
fi
if [ -z "$key" ]; then
    echo "$old_image gave no key."
    exit 1
fi
before=$(issue_count)
if [ -n "$old_sentry_route" ]; then
    first_event=send_event_until_200
else
    first_event=send_batch_until_202
fi
if ! "$first_event" "$key" 'before the upgrade' || ! wait_for_issues $((before + 1)); then
    echo "$old_image did not write the first issue."
    exit 1
fi
# The projects of the organization of the checked project. The owner sees them.
projects=$(sql "select group_concat(id) from (select id from projects where organization_id =
    (select organization_id from projects where id = $project) order by id)")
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

# 3. Each old project has one server key, stored as a digest, and one
#    browser key.
good=$(sql "select count(*) from projects p where
    (select count(*) from project_keys k where k.project_id = p.id and k.kind = 'rustybar'
        and k.scope = 'server'
        and (k.public_key glob 'rbs_????:sha256:*' or k.public_key glob 'mts_????:sha256:*')) = 1
    and (select count(*) from project_keys k where k.project_id = p.id and k.kind = 'rustybar'
        and k.scope = 'browser' and (k.public_key glob 'rbp_*' or k.public_key glob 'mtp_*')
        and length(k.public_key) = 36) = 1")
all=$(sql 'select count(*) from projects')
if [ "$good" = "$all" ]; then
    pass "each of the $all old projects has one server key (a digest) and one browser key"
else
    fail "only $good of the $all old projects have one server key and one browser key"
fi

# The old password, the old issue, the encrypted channel config, the keys on
# the Keys page and the rotate.
if python3 -I "$script_dir/upgrade-check.py" "$base" "$email" "$password" \
    --project "$project" --channel "$channel" --key-projects "$projects"; then
    pass "the owner logs in and sees the old issue and the old channel config"
    pass "the Keys page of each project ($projects) shows the server key as a hint"
    pass "a rotated server key shows one time"
else
    fail "the pages of the new image do not show the data of the old image"
fi

# 4. The new image has no Sentry route. The old DSN gets 404, and the
#    worker writes nothing for it. The browser key of the project sends an
#    event to the route of the protocol v1, and the worker writes a new issue.
status=$(send_event "$key" 'old DSN after the upgrade')
if [ "$status" = 404 ]; then
    pass "the old DSN route answers 404"
else
    fail "the old DSN route answers $status, expected 404"
fi
browser_key=$(sql "select public_key from project_keys where project_id = $project
    and kind = 'rustybar' and scope = 'browser' and is_active = 1 order by id limit 1")
if [ -z "$browser_key" ]; then
    fail "project $project has no active browser key"
elif send_batch_until_202 "$browser_key" 'after the upgrade' \
    && wait_for_title 'UpgradeError: after the upgrade'; then
    pass "the browser key sends an event to /api/ingest/v1/batch, and the worker writes the new issue"
else
    fail "the new image did not write an event of the browser key"
fi
# The worker wrote the event of the browser key, so it also had the time to
# write an event of the old DSN.
if [ "$(sql "select count(*) from issues where title like '%old DSN after the upgrade%'")" = 0 ]; then
    pass "the worker wrote nothing for the old DSN"
else
    fail "the worker wrote an issue for the old DSN"
fi

exit "$failed"
