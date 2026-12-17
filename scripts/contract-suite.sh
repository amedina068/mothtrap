#!/usr/bin/env bash
# Runs the contract suite of the ingest protocol v1 against a rustybar server.
#
# The script clones the protocol repo at the tag of contract.lock into
# .rustybar-protocol/. It makes an owner, a project with its keys and an API
# token with the CLI of the server. It makes a second project and turns off
# its keys, for the scenario server_key_disabled. Then it runs the runner of
# the protocol repo with the reference-client driver.
#
# Usage:
#   scripts/contract-suite.sh --image rustybar:ci
#       Starts the image on a new volume, runs the suite, and removes the
#       container and the volume.
#   scripts/contract-suite.sh --container rustybar --url http://127.0.0.1:8080
#       Uses a running container, for example the "web" service of
#       docker compose.
#   scripts/contract-suite.sh --cli "target/debug/rustybar" --url http://127.0.0.1:8000
#       Uses a server on this machine, for example the dev server. The CLI
#       command must use the same database as the server.
#
# Other options:
#   --protocol-dir <dir>  Uses this checkout of the protocol repo, not the tag
#                         of contract.lock.
#   --port <port>         The host port of --image. The default is 48152.
#   Each option after "--" goes to the runner, for example
#   -- --scenario server_cors --verbose.
#
# The keys and the token go to the runner in environment variables. The
# script never prints them and never puts them in a command argument.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
image=""
container=""
cli=""
url=""
port=48152
protocol_dir=""
runner_args=()

while [ $# -gt 0 ]; do
    case "$1" in
        --image) image=$2; shift 2 ;;
        --container) container=$2; shift 2 ;;
        --cli) cli=$2; shift 2 ;;
        --url) url=$2; shift 2 ;;
        --port) port=$2; shift 2 ;;
        --protocol-dir) protocol_dir=$2; shift 2 ;;
        --) shift; runner_args=("$@"); break ;;
        *) echo "Unknown option: $1" >&2; exit 2 ;;
    esac
done

for tool in jq node npm git curl; do
    command -v "$tool" > /dev/null || { echo "The script needs $tool." >&2; exit 2; }
done

started=""
cleanup() {
    if [ -n "$started" ]; then
        docker rm -f "$started" > /dev/null 2>&1 || true
        docker volume rm "$started" > /dev/null 2>&1 || true
    fi
}
trap cleanup EXIT

# Prints the last lines of the log of the container. The server does not log
# keys, but the filter also hides each text in the form of a key.
show_logs() {
    if [ -n "$container" ]; then
        echo "The last lines of the log of $container:"
        docker logs --tail 40 "$container" 2>&1 | sed -E 's/rb([sp])_[0-9a-f]{32}/rb\1_[redacted]/g' || true
    fi
}

if [ -n "$image" ]; then
    container="rustybar-contract-$$"
    url="http://127.0.0.1:$port"
    started=$container
    docker run -d --name "$container" -p "127.0.0.1:$port:8080" -v "$container:/data" \
        -e APP_URL="$url" -e RUSTYBAR_API_RATE_LIMIT=100000 "$image" > /dev/null
fi

if [ -z "$url" ]; then
    echo "Give --image, or --url with --container or --cli." >&2
    exit 2
fi

if [ -n "$container" ]; then
    run_cli() { docker exec "$container" rustybar "$@"; }
elif [ -n "$cli" ]; then
    # The CLI command can have more than one word, so it is not quoted.
    # shellcheck disable=SC2086
    run_cli() { $cli "$@"; }
else
    echo "Give --container or --cli, so that the script can make the keys." >&2
    exit 2
fi

echo "Waiting for $url/up ..."
for attempt in $(seq 1 120); do
    if curl -fsS -o /dev/null "$url/up" 2> /dev/null; then break; fi
    if [ "$attempt" -eq 120 ]; then
        echo "The server did not answer on /up in 120 seconds."
        show_logs
        exit 1
    fi
    sleep 1
done

# The protocol repo at the tag of contract.lock.
if [ -z "$protocol_dir" ]; then
    repo=$(jq -r .protocol_repo "$root/contract.lock")
    ref=$(jq -r .protocol_ref "$root/contract.lock")
    protocol_dir="$root/.rustybar-protocol"
    if [ "$(git -C "$protocol_dir" describe --tags --exact-match 2> /dev/null || true)" != "$ref" ]; then
        rm -rf "$protocol_dir"
        echo "Cloning $repo at $ref ..."
        git -c advice.detachedHead=false clone --quiet --depth 1 --branch "$ref" \
            "https://github.com/$repo.git" "$protocol_dir"
    fi
fi
(cd "$protocol_dir/contract" && npm ci --silent --no-audit --no-fund)

# The CLI prints JSON with the keys. The script keeps the JSON in variables
# and gives it to jq on stdin. A failed command prints only its error codes.
cli_json() {
    local output
    if ! output=$(run_cli "$@" --json 2> /dev/null); then
        echo "rustybar $1 failed:" >&2
        printf '%s' "$output" | jq -c '.errors // "no JSON"' >&2 || true
        return 1
    fi
    printf '%s' "$output"
}

stamp=$(date +%s)
# A second run on the same server finds the owner and creates nothing.
cli_json install --name="Contract Owner" --email=contract-owner@example.com > /dev/null
project=$(cli_json project:create --name="contract $stamp")
token=$(cli_json token:create --name="contract $stamp" --abilities=issues:read --expires=1h)
disabled=$(cli_json project:create --name="contract disabled $stamp")

RUSTYBAR_CONTRACT_SERVER_KEY=$(printf '%s' "$project" | jq -r .data.project.rustybar.server_key)
RUSTYBAR_CONTRACT_BROWSER_KEY=$(printf '%s' "$project" | jq -r .data.project.rustybar.browser_key)
RUSTYBAR_CONTRACT_API_TOKEN=$(printf '%s' "$token" | jq -r .data.token.value)
export RUSTYBAR_CONTRACT_SERVER_KEY RUSTYBAR_CONTRACT_BROWSER_KEY RUSTYBAR_CONTRACT_API_TOKEN

# The CLI cannot turn off a key. With SQLite in a container, the script turns
# off the keys of the second project in the database. The new updated_at
# makes the key cache of the ingest load the change. With no such database,
# the runner skips server_key_disabled.
disabled_id=$(printf '%s' "$disabled" | jq -r .data.project.id)
if [ -n "$container" ] && docker exec "$container" sh -c 'command -v sqlite3 > /dev/null && test -f /data/database.sqlite'; then
    docker exec "$container" sqlite3 -cmd ".timeout 5000" /data/database.sqlite \
        "update project_keys set is_active = 0, updated_at = datetime('now', '+2 seconds') where project_id = $disabled_id;"
    RUSTYBAR_CONTRACT_DISABLED_SERVER_KEY=$(printf '%s' "$disabled" | jq -r .data.project.rustybar.server_key)
    RUSTYBAR_CONTRACT_DISABLED_BROWSER_KEY=$(printf '%s' "$disabled" | jq -r .data.project.rustybar.browser_key)
    export RUSTYBAR_CONTRACT_DISABLED_SERVER_KEY RUSTYBAR_CONTRACT_DISABLED_BROWSER_KEY
    # The key cache reloads on a timer of 5 seconds.
    sleep 8
fi

status=0
node "$protocol_dir/contract/runner/run.mjs" --server-url "$url" \
    --known-failures "$root/contract.lock" "${runner_args[@]}" || status=$?
if [ "$status" -ne 0 ]; then show_logs; fi
exit "$status"
