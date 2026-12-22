#!/usr/bin/env bash
# Boot one isolated Mothtrap instance for the QA persona council.
#
# Usage: qa/up.sh <name> <port>
#
# The instance has its own container, its own /data volume (its own SQLite
# database) and its own host port. The script seeds the demo data and the
# persona accounts. Progress goes to stderr. The instance facts go to stdout
# as one JSON object, so `qa/up.sh qa-ux 18082 > instance.json` works.
#
# Environment:
#   QA_IMAGE   The image to run. Default: mothtrap-qa:local. If the image
#              does not exist, the script builds it from this checkout.
#   QA_SOURCE  A checkout to build the image from, for example a fix
#              worktree. The image gets the tag mothtrap-qa:<name>.
#   QA_BOOT_TIMEOUT  Seconds to wait for /up. Default: 300.
#   QA_EMPTY   If 1, do not seed. The instance has no user, and the JSON
#              gives the setup URL. Use it to test the first setup page.
set -euo pipefail

if [[ $# -ne 2 ]]; then
    echo "Usage: qa/up.sh <name> <port>" >&2
    exit 2
fi

NAME="$1"
PORT="$2"
VOLUME="${NAME}-data"
URL="http://localhost:${PORT}"
REPO_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
TIMEOUT="${QA_BOOT_TIMEOUT:-300}"

# The persona accounts. These are test passwords for a local instance only.
OWNER_EMAIL="ana@example.com"
ADMIN_EMAIL="ben@example.com"
MEMBER_EMAIL="cleo@example.com"
OUTSIDER_EMAIL="omar@example.com"
OWNER_PASSWORD="Qa-Owner-Pass-2026!"
ADMIN_PASSWORD="Qa-Admin-Pass-2026!"
MEMBER_PASSWORD="Qa-Member-Pass-2026!"
OUTSIDER_PASSWORD="Qa-Outsider-Pass-2026!"

log() { printf '[qa-up %s] %s\n' "$NAME" "$*" >&2; }
fail() { log "ERROR: $*"; exit 1; }

[[ "$NAME" =~ ^[a-z0-9][a-z0-9_.-]*$ ]] || fail "The name must use a-z, 0-9, '.', '_' or '-'."
[[ "$PORT" =~ ^[0-9]+$ ]] || fail "The port must be a number."
command -v docker >/dev/null || fail "Docker is not installed."
command -v jq >/dev/null || fail "jq is not installed."

if docker container inspect "$NAME" >/dev/null 2>&1; then
    fail "A container with the name $NAME exists. Run qa/down.sh $NAME first."
fi
if docker volume inspect "$VOLUME" >/dev/null 2>&1; then
    fail "A volume with the name $VOLUME exists. Run qa/down.sh $NAME first."
fi
if (exec 3<>"/dev/tcp/127.0.0.1/${PORT}") 2>/dev/null; then
    fail "Port $PORT is in use. Select another port."
fi

# 1. Select or build the image.
if [[ -n "${QA_SOURCE:-}" ]]; then
    IMAGE="mothtrap-qa:${NAME}"
    log "Building $IMAGE from $QA_SOURCE."
    docker build -q -t "$IMAGE" --build-arg APP_VERSION="qa-${NAME}" "$QA_SOURCE" >&2
else
    IMAGE="${QA_IMAGE:-mothtrap-qa:local}"
    if ! docker image inspect "$IMAGE" >/dev/null 2>&1; then
        if [[ "$IMAGE" == mothtrap-qa:* ]]; then
            log "Building $IMAGE from $REPO_ROOT. The first build takes several minutes."
            docker build -q -t "$IMAGE" --build-arg APP_VERSION=qa-local "$REPO_ROOT" >&2
        else
            log "Pulling $IMAGE."
            docker pull -q "$IMAGE" >&2
        fi
    fi
fi

# 2. Start the container with its own volume and port.
docker volume create --label qa.council=1 "$VOLUME" >/dev/null
log "Starting $NAME on $URL with image $IMAGE."
docker run -d \
    --name "$NAME" \
    --label qa.council=1 \
    --label "qa.volume=$VOLUME" \
    -p "127.0.0.1:${PORT}:8080" \
    -e APP_URL="$URL" \
    -v "${VOLUME}:/data" \
    "$IMAGE" >/dev/null

# 3. Wait for the health route.
START=$(date +%s)
until [[ "$(curl -s -o /dev/null -w '%{http_code}' "$URL/up" || true)" == "200" ]]; do
    if [[ "$(docker inspect -f '{{.State.Running}}' "$NAME" 2>/dev/null)" != "true" ]]; then
        docker logs --tail 40 "$NAME" >&2 || true
        fail "The container stopped. Read the log above."
    fi
    if (( $(date +%s) - START > TIMEOUT )); then
        docker logs --tail 40 "$NAME" >&2 || true
        fail "The app did not answer 200 on $URL/up in $TIMEOUT seconds."
    fi
    sleep 2
done
log "The app is up after $(( $(date +%s) - START )) seconds."

mothtrap_cmd() { docker exec -i "$NAME" mothtrap "$@"; }

if [[ "${QA_EMPTY:-0}" == "1" ]]; then
    SETUP_URL=$(mothtrap_cmd setup-url --json 2>/dev/null | jq -r '.data.url // empty')
    [[ -n "$SETUP_URL" ]] || fail "setup-url returned no URL."
    log "Ready. The instance is empty. Open the setup URL."
    jq -n --arg name "$NAME" --arg url "$URL" --arg image "$IMAGE" --arg volume "$VOLUME" \
        --arg setup_url "$SETUP_URL" \
        --arg cli "docker exec -i $NAME mothtrap" --arg mail_log "docker logs $NAME" \
        '{name: $name, url: $url, setup_url: $setup_url, image: $image, container: $name,
          volume: $volume, cli: $cli, mail_log: $mail_log, empty: true, accounts: {}, projects: []}'
    exit 0
fi

# 4. The instance owner and the second organization. install must
#    run before demo, because the demo users are not instance owners.
INSTALL_JSON=$(mothtrap_cmd install --name="Omar Outsider" --email="$OUTSIDER_EMAIL" \
    --organization="Other Corp" --project="Other API" --json 2>/dev/null) \
    || fail "install failed: $INSTALL_JSON"
OTHER_SERVER_KEY=$(jq -r '.data.project.mothtrap.server_key // empty' <<<"$INSTALL_JSON")
[[ -n "$OTHER_SERVER_KEY" ]] || fail "install returned no server key."

# 5. The demo organization: Example Inc with Ana (owner), Ben (admin) and
#    Cleo (member), 2 projects and about 30 issues. The binary holds the
#    event templates of the demo, so the image needs no tests/ folder.
DEMO_JSON=$(mothtrap_cmd demo --email="$OWNER_EMAIL" --password="$OWNER_PASSWORD" --json 2>/dev/null) \
    || fail "demo failed: $DEMO_JSON"

# 6. Known passwords for the other persona accounts. user:password
#    makes a one-time reset link. The script opens the link and posts the new
#    password to the reset form, as a person does in the browser.
set_password() {
    local email="$1" password="$2" link_json reset_url token jar xsrf status
    link_json=$(mothtrap_cmd user:password "$email" --json 2>/dev/null) \
        || fail "user:password failed for $email: $link_json"
    reset_url=$(jq -r '.data.reset_url // empty' <<<"$link_json")
    [[ -n "$reset_url" ]] || fail "user:password returned no link for $email."
    token="${reset_url#*/reset-password/}"
    token="${token%%\?*}"

    jar=$(mktemp)
    curl -s -o /dev/null -c "$jar" -b "$jar" "$reset_url"
    xsrf=$(awk '$6 == "XSRF-TOKEN" { print $7 }' "$jar")
    xsrf=$(printf '%b' "${xsrf//%/\\x}")
    status=$(jq -n --arg token "$token" --arg email "$email" --arg password "$password" \
        '{token: $token, email: $email, password: $password, password_confirmation: $password}' |
        curl -s -o /dev/null -w '%{http_code} %{redirect_url}' -c "$jar" -b "$jar" \
            -H 'Content-Type: application/json' -H "X-XSRF-TOKEN: $xsrf" \
            --data @- "$URL/reset-password")
    rm -f "$jar"
    [[ "$status" =~ ^30[23]\ .*/login$ ]] || fail "Could not set the password of $email (HTTP $status)."
}

set_password "$ADMIN_EMAIL" "$ADMIN_PASSWORD"
set_password "$MEMBER_EMAIL" "$MEMBER_PASSWORD"
set_password "$OUTSIDER_EMAIL" "$OUTSIDER_PASSWORD"

# 7. The keys of the demo projects.
STOREFRONT_JSON=$(mothtrap_cmd project:keys example-demo/storefront --json 2>/dev/null) \
    || fail "Could not read the keys of example-demo/storefront."
CHECKOUT_JSON=$(mothtrap_cmd project:keys example-demo/checkout-web --json 2>/dev/null) \
    || fail "Could not read the keys of example-demo/checkout-web."

# The database keeps only the digest of a server key. Thus project:keys gives
# only the hint of the server key of a demo project. install gives the full
# server key of "Other API" one time.
project_facts() {
    jq -c --arg org "$2" '{
        id: .data.project.id,
        name: .data.project.name,
        slug: .data.project.slug,
        organization: $org,
        mothtrap_url: .data.mothtrap.url,
        ingest_url: (.data.mothtrap.url + "/api/ingest/v1/batch"),
        browser_key: .data.mothtrap.browser_key,
        server_key_hint: .data.mothtrap.server_key_hint,
        server_key: null
    }' <<<"$1"
}

STOREFRONT=$(project_facts "$STOREFRONT_JSON" "Example Inc")
CHECKOUT=$(project_facts "$CHECKOUT_JSON" "Example Inc")
OTHER=$(jq -c '{
    id: .data.project.id,
    name: .data.project.name,
    slug: .data.project.slug,
    organization: "Other Corp",
    mothtrap_url: .data.project.mothtrap.url,
    ingest_url: (.data.project.mothtrap.url + "/api/ingest/v1/batch"),
    browser_key: .data.project.mothtrap.browser_key,
    server_key_hint: .data.project.mothtrap.server_key_hint,
    server_key: .data.project.mothtrap.server_key
}' <<<"$INSTALL_JSON")

log "Ready. Log in at $URL/login."

jq -n \
    --arg name "$NAME" \
    --arg url "$URL" \
    --arg image "$IMAGE" \
    --arg volume "$VOLUME" \
    --arg cli "docker exec -i $NAME mothtrap" \
    --arg owner_email "$OWNER_EMAIL" --arg owner_password "$OWNER_PASSWORD" \
    --arg admin_email "$ADMIN_EMAIL" --arg admin_password "$ADMIN_PASSWORD" \
    --arg member_email "$MEMBER_EMAIL" --arg member_password "$MEMBER_PASSWORD" \
    --arg outsider_email "$OUTSIDER_EMAIL" --arg outsider_password "$OUTSIDER_PASSWORD" \
    --argjson storefront "$STOREFRONT" \
    --argjson checkout "$CHECKOUT" \
    --argjson other "$OTHER" \
    '{
        name: $name,
        url: $url,
        login_url: ($url + "/login"),
        image: $image,
        container: $name,
        volume: $volume,
        cli: $cli,
        mail_log: ("docker logs " + $name),
        mail: "MAIL_MAILER=log. The app writes emails to the container log. No email leaves the instance.",
        accounts: {
            owner: {email: $owner_email, password: $owner_password, organization: "Example Inc", role: "owner"},
            admin: {email: $admin_email, password: $admin_password, organization: "Example Inc", role: "admin"},
            member: {email: $member_email, password: $member_password, organization: "Example Inc", role: "member"},
            outsider: {email: $outsider_email, password: $outsider_password, organization: "Other Corp", role: "owner", instance_owner: true}
        },
        pending_invitation: "dev@example.com (member of Example Inc)",
        projects: [$storefront, $checkout, $other],
        ingest_url: $storefront.ingest_url,
        browser_key: $storefront.browser_key
    }'
