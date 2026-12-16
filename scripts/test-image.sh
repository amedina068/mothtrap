#!/bin/sh
# Tests the rustybar image from the outside, as an operator uses it.
#
# The checks:
#   - The first start makes the key file (mode 600) and the setup URL.
#   - The ingest gives early answers to large bodies: 401, 403, 413 and 429.
#     It never answers 502. A gzip bomb with no key is not decoded.
#   - /healthz shows only the status to a remote client, and the full JSON
#     on the loopback of the container. /ingest/healthz is the same route.
#   - The worker writes an event to the database.
#   - During an upgrade, the ingest waits for the schema and keeps the
#     events in the spool.
#   - The health check shows "waiting" while the start script runs, and the
#     container does not become unhealthy.
#   - A database with data and no app key stops the start.
#   - CACHE_STORE=file prints one warning line.
#   - `docker stop` takes less than 3 seconds (the median of 3 runs), and the
#     events that the ingest accepted just before the stop are in the
#     database after the start.
#   - On SQLite, /up answers less than 5 seconds after `docker restart`
#     starts (the median of 3 runs).
#
# Usage: test-image.sh <image> [host port]
# The script needs docker, curl and python3. It removes its containers and
# its volumes at the end.
set -eu

image=${1:?Give the image name, for example rustybar:local}
port=${2:-48151}
name="rustybar-image-test-$$"
slow="$name-slow"
nokey="$name-nokey"
work=$(mktemp -d)
base="http://127.0.0.1:$port"
script_dir=$(cd "$(dirname "$0")" && pwd)

cleanup() {
    docker rm -f "$name" "$slow" "$nokey" > /dev/null 2>&1 || true
    docker volume rm "$name" "$slow" "$nokey" > /dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

docker run -d --name "$name" -p "127.0.0.1:$port:8080" -v "$name:/data" \
    -e CACHE_STORE=file "$image" > /dev/null

wait_up() {
    echo "Waiting for $base/up ..."
    attempt=0
    until curl -fsS -o /dev/null "$base/up" 2> /dev/null; do
        attempt=$((attempt + 1))
        if [ "$attempt" -gt 180 ]; then
            echo "The image did not answer on /up in 180 seconds."
            docker logs "$name" 2>&1 | tail -30
            exit 1
        fi
        sleep 1
    done
}
wait_up

failed=0
pass() { echo "ok    $1"; }
fail() {
    echo "FAIL  $1"
    failed=1
}

# The first start: the key file, the setup URL and the ready lines.
mode=$(docker exec "$name" stat -c '%a %u' /data/.secrets/app_key 2> /dev/null || true)
if [ "$mode" = "600 33" ]; then
    pass "the first start made the key file with mode 600 for the uid 33"
else
    fail "the key file has the mode and owner \"$mode\", expected \"600 33\""
fi
setup_url=$(docker exec "$name" rustybar setup-url --no-interaction)
case "$setup_url" in
    http://localhost:8080/setup\?token=*) pass "setup-url gives the setup URL" ;;
    *) fail "setup-url gave no setup URL: $setup_url" ;;
esac
# The image has no php command.
if docker exec "$name" sh -c 'command -v php' > /dev/null 2>&1; then
    fail "the image has a php command"
else
    pass "the image has no php command"
fi
sleep 1
logs=$(docker logs "$name" 2>&1)
if printf '%s\n' "$logs" | grep -q '✓ rustybar is ready' && printf '%s\n' "$logs" | grep -qF "→ Open $setup_url"; then
    pass "the log shows the ready line and the setup URL"
else
    fail "the log has no ready line with the setup URL"
fi
warnings=$(printf '%s\n' "$logs" | grep -c 'CACHE_STORE=file is not supported' || true)
if [ "$warnings" = "1" ]; then
    pass "CACHE_STORE=file prints one warning line"
else
    fail "CACHE_STORE=file printed $warnings warning lines, expected 1"
fi

sentry_key=5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c
limited_key=6a4b2c1d9e8f7a6b5c4d3e2f1a0b9c8d
rollbar_token=1a2b3c4d5e6f7a8b9c0d1e2f3a4b5c6d
now="2026-12-11 09:00:00"
sql() { docker exec "$name" sqlite3 -cmd ".timeout 10000" /data/database.sqlite "$1"; }
sql "
INSERT INTO organizations (id, name, slug, created_at, updated_at) VALUES (900, 'Example', 'example-test', '$now', '$now');
INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) VALUES (900, 900, 'Shop', 'shop', '$now', '$now');
INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, rate_limit_per_minute, created_at, updated_at) VALUES
  (900, 'Default', 'sentry', '$sentry_key', NULL, 1, NULL, '$now', '$now'),
  (900, 'Limited', 'sentry', '$limited_key', NULL, 1, 1, '$now', '$now'),
  (900, 'Server', 'rollbar', '$rollbar_token', 'post_server_item', 1, NULL, '$now', '$now');
"
# The ingest reads the keys again every 5 seconds.
sleep 7

# The request bodies.
python3 - "$work" << 'PYTHON'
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
        pass "$label: $actual"
    else
        fail "$label: expected $expected, got $actual"
        head -c 300 "$work/answer"
        echo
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
    fail "the 429 has no Retry-After or X-Sentry-Rate-Limits header"
fi
check "403 for a gzip bomb with no key (no decode)" 403 \
    --data-binary @"$work/bomb.gz" -H 'Content-Type: application/x-sentry-envelope' \
    -H 'Content-Encoding: gzip' --max-time 5 "$base/api/900/envelope/"
check "403 for a gzip bomb with an unknown key (no decode)" 403 \
    --data-binary @"$work/bomb.gz" -H 'Content-Type: application/x-sentry-envelope' \
    -H 'Content-Encoding: gzip' --max-time 5 \
    "$base/api/900/envelope/?sentry_key=00000000000000000000000000000000"

# A remote client gets only the status. The loopback of the container gets
# the full JSON (docs/ingest-health.md).
for path in /healthz /ingest/healthz; do
    public=$(curl -s "$base$path")
    if [ "$public" = '{"status":"ok"}' ]; then
        pass "$path shows only the status to a remote client"
    else
        fail "$path shows more than the status to a remote client: $public"
    fi
done
if docker exec "$name" curl -s http://127.0.0.1:8080/healthz | grep -q '"version"'; then
    pass "127.0.0.1:8080/healthz in the container shows the full JSON"
else
    fail "127.0.0.1:8080/healthz in the container does not show the full JSON"
fi

check "200 for a small event" 200 \
    --data-binary @"$work/event-small" -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$sentry_key"

# The worker writes the event to the database.
sleep 3
issues=$(sql "SELECT COUNT(*) FROM issues WHERE project_id = 900 AND title = 'Image test'")
if [ "$issues" = "1" ]; then
    pass "the worker wrote the issue"
else
    fail "the worker did not write the issue ($issues rows)"
fi

# The ingest waits for the schema. Without the row of the expected
# migration, the server does not exit, /up answers, the events stay in the
# spool, and the worker writes them when the row is back. A restart of the
# web service starts a new worker, which checks the schema again.
marker=$(sed -n 's/^pub const EXPECTED_MIGRATION: &str = "\(.*\)";/\1/p' "$script_dir/../src/ingest/store/schema.rs")
web_pid() { docker exec "$name" s6-svstat -p /run/service/rustybar-web; }
sql "DELETE FROM migrations WHERE migration = '$marker'"
docker exec "$name" s6-svc -r /run/service/rustybar-web
sleep 3
wait_up
pid=$(web_pid)
check "200 for an event while the ingest waits for the schema" 200 \
    --data-binary '{"message":"Schema wait test","platform":"python"}' -H 'Content-Type: application/json' \
    "$base/api/900/store/?sentry_key=$sentry_key"
check "200 for /up while the ingest waits for the schema" 200 "$base/up"
sleep 3
if docker logs "$name" 2>&1 | grep -q 'waiting for the schema' \
    && docker exec "$name" curl -s http://127.0.0.1:8080/healthz | grep -q '"status":"waiting"' \
    && [ "$(web_pid)" = "$pid" ]; then
    pass "the ingest waits for the schema and does not restart"
else
    fail "the ingest does not wait for the schema"
fi
sql "INSERT INTO migrations (migration, batch) VALUES ('$marker', 1)"
attempt=0
until [ "$(sql "SELECT COUNT(*) FROM issues WHERE title = 'Schema wait test'")" = "1" ] || [ "$attempt" -ge 40 ]; do
    attempt=$((attempt + 1))
    sleep 1
done
if [ "$attempt" -lt 40 ] && [ "$(web_pid)" = "$pid" ]; then
    pass "the worker wrote the event $attempt s after the schema was ready, with no restart"
else
    fail "the worker did not write the event after the schema was ready ($attempt s)"
    docker logs "$name" 2>&1 | grep -i 'schema\|worker' | tail -5
fi

# The health check passes while the start script runs. The second container
# waits 20 seconds for a Postgres server that does not answer, with a start
# period of 1 second. The health check must show "waiting" and must not
# become unhealthy. Then the start script stops the container.
docker run -d --name "$slow" -v "$slow:/data" \
    -e DB_CONNECTION=pgsql -e DB_HOST=192.0.2.1 -e RUSTYBAR_DB_WAIT_SECONDS=20 \
    --health-start-period=1s --health-start-interval=1s --health-interval=2s --health-retries=3 \
    "$image" > /dev/null
states=""
outputs=""
attempt=0
while [ "$(docker inspect --format '{{.State.Running}}' "$slow")" = "true" ] && [ "$attempt" -lt 60 ]; do
    attempt=$((attempt + 1))
    states="$states $(docker inspect --format '{{.State.Health.Status}}' "$slow")"
    outputs="$outputs $(docker inspect --format '{{range .State.Health.Log}}{{.Output}}{{end}}' "$slow")"
    sleep 1
done
if ! printf '%s' "$states" | grep -q unhealthy \
    && printf '%s' "$outputs" | grep -q 'waiting: rustybar runs the migrations'; then
    pass "the health check shows waiting while the start script runs"
else
    fail "the health check while the start script runs (attempts: $attempt):$states"
fi
if [ "$(docker inspect --format '{{.State.Running}}' "$slow")" = "false" ] \
    && docker logs "$slow" 2>&1 | grep -q 'rustybar cannot read the database after 20 seconds'; then
    pass "the container stops when the database does not answer"
else
    fail "the container does not stop when the database does not answer"
    docker logs "$slow" 2>&1 | tail -5
fi
docker rm -f "$slow" > /dev/null

# A database with data and no app key: the start stops, and the script does
# not make a new key. The volume gets the database of the first container
# with no key file.
docker run --rm -v "$name:/from:ro" -v "$nokey:/data" --entrypoint sh "$image" \
    -c 'cp /from/database.sqlite /data/database.sqlite' > /dev/null
docker run -d --name "$nokey" -v "$nokey:/data" "$image" > /dev/null
attempt=0
while [ "$(docker inspect --format '{{.State.Running}}' "$nokey")" = "true" ] && [ "$attempt" -lt 60 ]; do
    attempt=$((attempt + 1))
    sleep 1
done
if [ "$(docker inspect --format '{{.State.Running}}' "$nokey")" = "false" ] \
    && docker logs "$nokey" 2>&1 | grep -q 'The database has data, but rustybar has no app key' \
    && ! docker run --rm -v "$nokey:/data" --entrypoint test "$image" -e /data/.secrets/app_key; then
    pass "a database with data and no app key stops the start, and no key file is made"
else
    fail "a database with data and no app key did not stop the start"
    docker logs "$nokey" 2>&1 | tail -5
fi
docker rm -f "$nokey" > /dev/null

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
    pass "docker stop takes $median ms (the median of$times ms)"
else
    fail "docker stop takes $median ms (the median of$times ms). The limit is 3000 ms."
fi
attempt=0
events_after=0
while [ "$attempt" -lt 20 ] && [ "$events_after" -ne $((events_before + 20)) ]; do
    sleep 1
    attempt=$((attempt + 1))
    events_after=$(sql "$stop_events")
done
if [ "$events_after" -eq $((events_before + 20)) ]; then
    pass "the 20 events from before the stop are in the database"
else
    fail "the database has $((events_after - events_before)) of the 20 events from before the stop"
fi

# A restart on SQLite: /up must answer less than 5 seconds after
# `docker restart` starts (the median of 3 runs). The time includes the stop.
# The start script must not wait for a DNS lookup that gets no answer.
times=""
for run in 1 2 3; do
    started=$(date +%s%N)
    docker restart "$name" > /dev/null
    attempt=0
    until curl -fsS -o /dev/null "$base/up" 2> /dev/null || [ "$attempt" -ge 600 ]; do
        attempt=$((attempt + 1))
        sleep 0.1
    done
    times="$times $(( ($(date +%s%N) - started) / 1000000 ))"
done
median=$(printf '%s\n' $times | sort -n | sed -n 2p)
if [ "$median" -lt 5000 ]; then
    pass "/up answers $median ms after the start of docker restart (the median of$times ms)"
else
    fail "/up answers $median ms after the start of docker restart (the median of$times ms). The limit is 5000 ms."
fi

if [ "$failed" -ne 0 ]; then
    echo "The last errors of the container:"
    docker logs "$name" 2>&1 | grep -i 'error' | tail -10
    exit 1
fi
echo "All checks passed."
