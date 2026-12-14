#!/bin/sh
# Sends requests through NGINX to the ingest in the rustybar image, and
# checks the status code of each answer.
#
# The cases are early answers to large bodies: 401, 403, 413 and 429.
# NGINX must give these codes to the SDK. It must not answer 502. The
# script also sends a gzip bomb with no key, and checks that the health
# route of NGINX shows no detail. It also checks that the NGINX access log
# keeps no setup token, no login link and no invitation token.
#
# During an upgrade, the ingest waits for the schema and keeps the events
# in the spool. A second container runs a migration of 20 seconds with a
# start period of 1 second, and its health check must not become unhealthy.
#
# At the end, the script measures `docker stop` three times. The median
# must be less than 3 seconds, and the events that the ingest accepted just
# before the stop must be in the database after the start.
#
# Usage: test-image.sh <image> [host port]
# The script needs docker, curl and python3. It removes its container and
# its volume at the end.
set -eu

image=${1:?Give the image name, for example rustybar:local}
port=${2:-48151}
name="rustybar-ingest-image-test-$$"
slow="$name-slow"
work=$(mktemp -d)
base="http://127.0.0.1:$port"

cleanup() {
    docker rm -f "$name" "$slow" > /dev/null 2>&1 || true
    docker volume rm "$name" "$slow" > /dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

docker run -d --name "$name" -p "127.0.0.1:$port:8080" -v "$name:/data" "$image" > /dev/null

wait_up() {
    echo "Waiting for $base/up ..."
    attempt=0
    until curl -fsS -o /dev/null "$base/up" 2> /dev/null; do
        attempt=$((attempt + 1))
        if [ "$attempt" -gt 180 ]; then
            echo "The image did not answer on /up in 180 seconds."
            docker logs "$name" | tail -30
            exit 1
        fi
        sleep 1
    done
}
wait_up

failed=0

# The access log keeps no setup token, no login link and no invitation token.
# A browser sends the page URL as the Referer of the POST, so the check sends
# it too. The ready service prints the setup URL on purpose, so only the
# access log lines count (the lines with "HTTP/").
setup_url=$(docker exec "$name" php artisan rustybar:setup-url --no-ansi)
setup_token=${setup_url##*token=}
link_nonce=0123456789abcdefghijABCDEFGHIJ0123456789
link_signature=f00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeedf00dfeed
invite_token=Inv1te0123456789abcdefghijklmnopqrstuvwx
if [ -z "$setup_token" ] || [ "$setup_token" = "$setup_url" ]; then
    echo "FAIL  rustybar:setup-url gave no setup URL: $setup_url"
    failed=1
fi
curl -s -o /dev/null "$base/setup?token=$setup_token"
curl -s -o /dev/null -X POST -H "Referer: $base/setup?token=$setup_token" "$base/setup"
curl -s -o /dev/null "$base/login/link/1/$link_nonce?expires=1&signature=$link_signature"
curl -s -o /dev/null "$base/invitations/$invite_token"
curl -s -o /dev/null -X POST -H "Referer: $base/invitations/$invite_token" "$base/invitations/$invite_token"
sleep 1
access_log=$(docker logs "$name" 2>&1 | grep -F 'HTTP/' || true)
if printf '%s\n' "$access_log" | grep -qF -e "$setup_token" -e "$link_nonce" -e "$link_signature" -e "$invite_token"; then
    echo "FAIL  the access log keeps the setup token, the login link or the invitation token"
    failed=1
elif printf '%s\n' "$access_log" | grep -qF '"GET /setup HTTP/1.1" 302' \
    && printf '%s\n' "$access_log" | grep -qF '"POST /setup HTTP/1.1"' \
    && printf '%s\n' "$access_log" | grep -qF "\"$base/setup\"" \
    && printf '%s\n' "$access_log" | grep -qF '"GET /login/link/1/[redacted] HTTP/1.1"' \
    && printf '%s\n' "$access_log" | grep -qF '"GET /invitations/[redacted] HTTP/1.1"' \
    && printf '%s\n' "$access_log" | grep -qF '"POST /invitations/[redacted] HTTP/1.1"' \
    && printf '%s\n' "$access_log" | grep -qF "\"$base/invitations/[redacted]\""; then
    echo "ok    the access log keeps no setup token, no login link and no invitation token"
else
    echo "FAIL  the access log does not show the setup, login link and invitation requests"
    printf '%s\n' "$access_log" | tail -5
    failed=1
fi

sentry_key=5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c
limited_key=6a4b2c1d9e8f7a6b5c4d3e2f1a0b9c8d
rollbar_token=1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d
now="2026-12-11 09:00:00"
docker exec "$name" sqlite3 -cmd ".timeout 10000" /data/database.sqlite "
INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (900, 'Example', 'example-test', '$now', '$now');
INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (900, 900, 'Shop', 'shop', '$now', '$now');
INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, rate_limit_per_minute, created_at, updated_at) VALUES
  (900, 'Default', 'sentry', '$sentry_key', NULL, 1, NULL, '$now', '$now'),
  (900, 'Limited', 'sentry', '$limited_key', NULL, 1, 1, '$now', '$now'),
  (900, 'Server', 'rollbar', '$rollbar_token', 'post_server_item', 1, NULL, '$now', '$now');
"
# The ingest checks the keys every 5 seconds.
sleep 7

# The request bodies.
python3 - "$work" <<'PYTHON'
import gzip, json, os, sys

work = sys.argv[1]


def envelope(event):
    data = json.dumps(event).encode()
    header = json.dumps({"type": "event", "length": len(data)}).encode()
    return b"{}\n" + header + b"\n" + data + b"\n"


def write(name, data):
    with open(os.path.join(work, name), "wb") as f:
        f.write(data)


attachment = b'{"type":"attachment","length":5000000}\n' + b"a" * 5_000_000 + b"\n"
write("envelope-6mb", envelope({"message": "x" * 900_000}) + attachment)
write("event-2mb.envelope", envelope({"message": "x" * 2_000_000}))
write("event-400kb", json.dumps({"message": "x" * 400_000}).encode())
write("event-900kb", json.dumps({"message": "x" * 900_000}).encode())
write("event-5mb", json.dumps({"message": "x" * 5_000_000}).encode())
write("item-2mb", json.dumps({"data": {"body": {"message": {"body": "x" * 2_000_000}}}}).encode())
write("item-500kb", json.dumps({"data": {"body": {"message": {"body": "x" * 500_000}}}}).encode())
write("body-60mb", b"x" * 60 * 1024 * 1024)
write("event-small", json.dumps({"message": "Image test", "platform": "python"}).encode())

# A gzip body of about 1 MiB that decodes to about 1 GiB of "{}" lines.
member = gzip.compress(b"{}\n" * 350_000, 9)
write("bomb.gz", member * (1024 * 1024 // len(member)))
PYTHON

check() {
    label=$1
    expected=$2
    shift 2
    # The SDKs do not send "Expect: 100-continue". curl sends it for a large
    # body, so the empty header turns it off.
    actual=$(curl -s -o "$work/answer" -D "$work/headers" -w '%{http_code}' -H 'Expect:' "$@")
    if [ "$actual" = "$expected" ]; then
        echo "ok    $label: $actual"
    else
        echo "FAIL  $label: expected $expected, got $actual"
        head -c 300 "$work/answer"
        echo
        failed=1
    fi
}

check "403 for an envelope of 6 MB with an unknown key" 403 \
    --data-binary @"$work/envelope-6mb" -H 'Content-Type: application/x-sentry-envelope' \
    "$base/api/900/envelope/?sentry_key=00000000000000000000000000000000"
check "403 for a store body of 900 KB with no key" 403 \
    --data-binary @"$work/event-900kb" -H 'Content-Type: application/json' \
    "$base/api/900/store/"
check "413 for a store body of 5 MB with no key (the size check comes first)" 413 \
    --data-binary @"$work/event-5mb" -H 'Content-Type: application/json' \
    "$base/api/900/store/"
check "413 for an envelope event of 2 MB" 413 \
    --data-binary @"$work/event-2mb.envelope" -H 'Content-Type: text/plain' \
    "$base/api/900/envelope/?sentry_key=$sentry_key"
check "413 for a Rollbar item of 2 MB" 413 \
    --data-binary @"$work/item-2mb" -H 'Content-Type: application/json' \
    -H "X-Rollbar-Access-Token: $rollbar_token" "$base/api/1/item/"
check "401 for a Rollbar item of 500 KB with no token" 401 \
    --data-binary @"$work/item-500kb" -H 'Content-Type: application/json' \
    "$base/api/1/item/"
check "413 for a body of 60 MB" 413 \
    --data-binary @"$work/body-60mb" -H 'Content-Type: text/plain' \
    "$base/api/900/envelope/?sentry_key=$sentry_key"
check "200 for the first event of a key with a limit of 1" 200 \
    --data-binary @"$work/event-400kb" -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$limited_key"
check "429 for the second event of that key" 429 \
    --data-binary @"$work/event-400kb" -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$limited_key"
if ! grep -qi '^retry-after:' "$work/headers" || ! grep -qi '^x-sentry-rate-limits:' "$work/headers"; then
    echo "FAIL  the 429 has no Retry-After or X-Sentry-Rate-Limits header"
    failed=1
fi
check "403 for a gzip bomb with no key (no decode)" 403 \
    --data-binary @"$work/bomb.gz" -H 'Content-Type: application/x-sentry-envelope' \
    -H 'Content-Encoding: gzip' --max-time 5 "$base/api/900/envelope/"
check "403 for a gzip bomb with an unknown key (no decode)" 403 \
    --data-binary @"$work/bomb.gz" -H 'Content-Type: application/x-sentry-envelope' \
    -H 'Content-Encoding: gzip' --max-time 5 \
    "$base/api/900/envelope/?sentry_key=00000000000000000000000000000000"

# The health route of NGINX shows only the status. The app reads the full
# JSON on 127.0.0.1:8081.
public=$(curl -s "$base/ingest/healthz")
if [ "$public" = '{"status":"ok"}' ]; then
    echo "ok    /ingest/healthz shows only the status"
else
    echo "FAIL  /ingest/healthz shows more than the status: $public"
    failed=1
fi
if docker exec "$name" curl -s http://127.0.0.1:8081/healthz | grep -q '"version"'; then
    echo "ok    127.0.0.1:8081/healthz shows the full JSON"
else
    echo "FAIL  127.0.0.1:8081/healthz does not show the full JSON"
    failed=1
fi

check "200 for a small event" 200 \
    --data-binary @"$work/event-small" -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$sentry_key"

# The worker writes the event to the database.
sleep 3
issues=$(docker exec "$name" sqlite3 -cmd ".timeout 10000" /data/database.sqlite \
    "SELECT COUNT(*) FROM issues WHERE project_id = 900 AND title = 'Image test'")
if [ "$issues" = "1" ]; then
    echo "ok    the worker wrote the issue"
else
    echo "FAIL  the worker did not write the issue ($issues rows)"
    failed=1
fi

# The ingest waits for the schema. Without the row of the expected
# migration, the ingest does not exit, /up answers, the events stay in the
# spool, and the worker writes them when the row is back.
marker=$(sed -n 's/^pub const EXPECTED_MIGRATION: &str = "\(.*\)";/\1/p' "$(dirname "$0")/../crates/ingest-db/src/schema.rs")
sql() { docker exec "$name" sqlite3 -cmd ".timeout 10000" /data/database.sqlite "$1"; }
sql "DELETE FROM migrations WHERE migration = '$marker'"
docker exec "$name" /command/s6-svc -r /run/service/rustybar-ingest
sleep 3
pid=$(docker exec "$name" pgrep -x rustybar-ingest || true)
check "200 for an event while the ingest waits for the schema" 200 \
    --data-binary '{"message":"Schema wait test","platform":"python"}' -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$sentry_key"
check "200 for /up while the ingest waits for the schema" 200 "$base/up"
sleep 3
if docker logs "$name" 2>&1 | grep -q 'waiting for the schema' \
    && docker exec "$name" curl -s http://127.0.0.1:8081/healthz | grep -q '"status":"waiting"' \
    && [ "$(docker exec "$name" pgrep -x rustybar-ingest || true)" = "$pid" ]; then
    echo "ok    the ingest waits for the schema and does not restart"
else
    echo "FAIL  the ingest does not wait for the schema"
    failed=1
fi
sql "INSERT INTO migrations (migration, batch) VALUES ('$marker', 1)"
attempt=0
until [ "$(sql "SELECT COUNT(*) FROM issues WHERE title = 'Schema wait test'")" = "1" ] || [ "$attempt" -ge 15 ]; do
    attempt=$((attempt + 1))
    sleep 1
done
if [ "$attempt" -lt 15 ] && [ "$(docker exec "$name" pgrep -x rustybar-ingest || true)" = "$pid" ]; then
    echo "ok    the worker wrote the event $attempt s after the schema was ready, with no restart"
else
    echo "FAIL  the worker did not write the event after the schema was ready ($attempt s)"
    docker logs "$name" 2>&1 | grep -i 'schema\|worker' | tail -5
    failed=1
fi

# A long migration does not make the container unhealthy. The second
# container has a migration of 20 seconds and a start period of 1 second.
# It uses 3 retries, as the image does: the services need a few seconds
# after the migration, and 3 retries of 2 s are far less than 20 s.
cat > "$work/slow.php" << 'PHP'
<?php

use Illuminate\Database\Migrations\Migration;

return new class extends Migration
{
    public function up(): void
    {
        sleep(20);
    }
};
PHP
chmod 644 "$work/slow.php"
docker run -d --name "$slow" -v "$slow:/data" \
    -v "$work/slow.php:/var/www/html/database/migrations/2099_01_01_000000_slow_test.php:ro" \
    --health-start-period=1s --health-start-interval=1s --health-interval=2s --health-retries=3 \
    "$image" > /dev/null
# Docker keeps only the last 5 health check results, so the loop reads the
# output at each step. The "waiting" text is gone after the migration ends.
states=""
outputs=""
attempt=0
until docker exec "$slow" curl -fsS -o /dev/null http://127.0.0.1:8080/up 2> /dev/null; do
    attempt=$((attempt + 1))
    [ "$attempt" -gt 180 ] && break
    states="$states $(docker inspect --format '{{.State.Health.Status}}' "$slow")"
    outputs="$outputs $(docker inspect --format '{{range .State.Health.Log}}{{.Output}}{{end}}' "$slow")"
    sleep 1
done
if [ "$attempt" -le 180 ] && ! printf '%s' "$states" | grep -q unhealthy \
    && printf '%s' "$outputs" | grep -q 'waiting: the entrypoint runs the migrations'; then
    echo "ok    the health check shows waiting during a migration of 20 seconds"
else
    echo "FAIL  the health check during a migration of 20 seconds (attempts: $attempt):$states"
    failed=1
fi
docker rm -f "$slow" > /dev/null

# docker stop must take less than 3 seconds (the median of 3 runs). Before
# the first stop, the ingest accepts 20 events. They must be in the
# database after the start.
stop_events="SELECT COUNT(*) FROM events WHERE issue_id IN (SELECT id FROM issues WHERE title = 'Stop test')"
events_before=$(sql "$stop_events")
sent=0
while [ "$sent" -lt 20 ]; do
    check "200 for a stop test event" 200 --data-binary '{"message":"Stop test","platform":"python"}' \
        -H 'Content-Type: application/json' "$base/api/900/store/?sentry_key=$sentry_key" > /dev/null
    sent=$((sent + 1))
done
times=""
for run in 1 2 3; do
    started=$(date +%s%N)
    docker stop "$name" > /dev/null
    times="$times $(( ($(date +%s%N) - started) / 1000000 ))"
    docker start "$name" > /dev/null
    wait_up
done
median=$(printf '%s\n' $times | sort -n | sed -n 2p)
if [ "$median" -lt 3000 ]; then
    echo "ok    docker stop takes $median ms (the median of$times ms)"
else
    echo "FAIL  docker stop takes $median ms (the median of$times ms). The limit is 3000 ms."
    failed=1
fi
attempt=0
events_after=0
while [ "$attempt" -lt 20 ] && [ "$events_after" -ne $((events_before + 20)) ]; do
    sleep 1
    attempt=$((attempt + 1))
    events_after=$(sql "$stop_events")
done
if [ "$events_after" -eq $((events_before + 20)) ]; then
    echo "ok    the 20 events from before the stop are in the database"
else
    echo "FAIL  the database has $((events_after - events_before)) of the 20 events from before the stop"
    failed=1
fi

if [ "$failed" -ne 0 ]; then
    echo "The NGINX and ingest errors:"
    docker logs "$name" 2>&1 | grep -i 'upstream\|error' | tail -10
    exit 1
fi
echo "All checks passed."
