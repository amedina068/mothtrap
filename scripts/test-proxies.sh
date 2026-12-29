#!/usr/bin/env bash
# Tests the Mothtrap image behind real nginx, Apache and Caddy servers, as
# `install.sh --proxy=<server>` installs it on a server that already runs a
# web server.
#
# The script starts the image one time with the flags of proxy mode:
# 127.0.0.1:<port>:8080, APP_URL=https://errors.example.com and
# TRUSTED_PROXIES=<gateway of the Docker bridge network>. Then it starts the
# three proxies as containers on the host network, as a web server on the
# host. Each proxy uses the config of install.sh (the function proxy_config).
# The script changes only the listen port of each proxy, and adds TLS:
#   - nginx and Apache get a TLS listener with a self-signed certificate. The
#     script writes these TLS lines by hand, in the place where certbot puts
#     its lines. They are not the output of certbot.
#   - Caddy gets `local_certs`, a local certificate authority, in place of a
#     public certificate.
#
# The checks, through each proxy over https (and /up over http):
#   - /up and /healthz answer 200. The login page answers 200 for the domain.
#   - A path with an encoded slash (%2F) gets to the app. The app answers
#     401 with JSON and the Mothtrap-Version header. A proxy that stops the
#     path answers 404 with HTML.
#   - /healthz shows its full JSON. The app shows it only to a loopback
#     client. The TCP peer of the app is the Docker gateway, so the app took
#     the client address 127.0.0.1 from X-Forwarded-For. A direct request to
#     the app port shows only the status.
#   - A client on the address of the host (not on the loopback) gets only the status of
#     /healthz, also with a forged "X-Forwarded-For: 127.0.0.1".
#   - The IP limit of the GitHub webhook counts each forwarded client address
#     on its own (nginx and Apache). Caddy replaces the X-Forwarded-For of an
#     untrusted client, so all its requests share one count.
#   - An ingest batch with the server key is accepted.
#   - A source map upload of 30 MB gets 201, not 413.
#   - A body over 50 MiB gets 413 from nginx and Apache. Behind Caddy, it
#     gets 413 from the app, or 502 when the app answers first.
#   - The redirect of / goes to https://errors.example.com/login. Thus the
#     app read X-Forwarded-Proto.
# At the end, `mothtrap doctor` must show the check trusted_proxies as ok.
#
# Usage: test-proxies.sh <image>
# The script needs docker, curl, openssl and python3. It uses random free
# ports above 20000, never 80, 443 or 8080. It removes its containers and its
# volumes at the end.
set -euo pipefail

image=${1:?Give the image name, for example mothtrap:local}
domain=errors.example.com
prefix="mothtrap-proxytest-$$"
app="$prefix-app"
script_dir=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
chmod 755 "$work"

cleanup() {
    docker rm -f -v "$app" "$prefix-nginx" "$prefix-apache" "$prefix-caddy" >/dev/null 2>&1 || true
    docker volume rm "$app" >/dev/null 2>&1 || true
    rm -rf "$work"
}
trap cleanup EXIT

failed=0
pass() { echo "ok    $1"; }
fail() {
    echo "FAIL  $1"
    failed=1
}

port_in_use() {
    (exec 3<>"/dev/tcp/127.0.0.1/$1") 2>/dev/null
}

used_ports=" "
# Writes a free port to the variable $1. A $(...) call runs in a subshell and
# loses the change of used_ports, so two proxies can get the same port.
free_port() {
    local port
    while true; do
        # Ports 20000 to 32767 stay below the Linux ephemeral range
        # (32768 to 60999), so an outgoing connection cannot take the
        # port between this check and the bind of the proxy.
        port=$((20000 + RANDOM % 12768))
        if [[ "$used_ports" != *" $port "* ]] && ! port_in_use "$port"; then
            used_ports+="$port "
            printf -v "$1" '%s' "$port"
            return
        fi
    done
}

free_port app_port
free_port nginx_port
free_port nginx_tls_port
free_port apache_port
free_port apache_tls_port
free_port caddy_http_port
free_port caddy_https_port

# The config text of install.sh, for one server and the app port.
installer_config() {
    # shellcheck disable=SC2034 # proxy_config reads these variables.
    local PROXY="$1" DOMAIN="$domain" MOTHTRAP_HTTP_PORT="$app_port"
    # The nginx config has a "}" line, so the function ends where the next
    # function starts.
    eval "$(sed -n '/^proxy_config() {$/,/^proxy_commands() {$/p' "$script_dir/../install.sh" | sed '$d')"
    proxy_config
}

# The app: the flags of install.sh in proxy mode.
gateway=$(docker network inspect bridge --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}' | awk '{ print $1 }')
docker run -d --name "$app" -p "127.0.0.1:$app_port:8080" -v "$app:/data" \
    -e "MOTHTRAP_CONTAINER=$app" -e "APP_URL=https://$domain" -e "TRUSTED_PROXIES=$gateway" \
    "$image" >/dev/null

echo "Waiting for the app on 127.0.0.1:$app_port ..."
attempt=0
until curl -fsS -o /dev/null "http://127.0.0.1:$app_port/up" 2>/dev/null; do
    attempt=$((attempt + 1))
    if [ "$attempt" -gt 180 ]; then
        echo "The image did not answer on /up in 180 seconds."
        docker logs "$app" 2>&1 | tail -30
        exit 1
    fi
    sleep 1
done

install_json=$(docker exec "$app" mothtrap install --name=QA --email=qa@example.com --project=QA \
    --with-token=agent --json --no-interaction)
read -r app_url server_key api_token project_id < <(printf '%s' "$install_json" | python3 -c '
import json, sys
data = json.load(sys.stdin)["data"]
project = data["project"]
print(data["app_url"], project["mothtrap"]["server_key"], data["token"]["value"], project["id"])
')
if [ "$app_url" = "https://$domain" ]; then
    pass "install gives the app URL https://$domain"
else
    fail "install gives the app URL $app_url, expected https://$domain"
fi

# The request bodies.
python3 - "$work" <<'PYTHON'
import json, os, sys

work = sys.argv[1]
source_map = {
    "version": 3,
    "file": "app.js",
    "sources": ["app.ts"],
    "names": [],
    "mappings": "AAAA",
    "sourcesContent": ["a" * 30_000_000],
}
with open(os.path.join(work, "app.js.map"), "w") as f:
    json.dump(source_map, f)
batch = {
    "sdk": {"name": "curl", "version": "1"},
    "items": [{"type": "event", "data": {"level": "error", "message": {"formatted": "Proxy test event"}}}],
}
with open(os.path.join(work, "batch.json"), "w") as f:
    json.dump(batch, f)
PYTHON
# A body over the limit of 50 MiB (52,428,800 bytes) of the app.
head -c 55000000 /dev/zero >"$work/body-55mb"

# A self-signed certificate for nginx and Apache, in place of certbot.
mkdir "$work/certs"
openssl req -x509 -newkey rsa:2048 -nodes -days 1 -subj "/CN=$domain" \
    -addext "subjectAltName=DNS:$domain" \
    -keyout "$work/certs/key.pem" -out "$work/certs/cert.pem" 2>/dev/null
chmod 644 "$work/certs/key.pem"

# nginx: the installer config on a high port, in place of the default site.
# certbot --nginx adds its TLS lines to the same server block. The script
# writes similar lines by hand. They are not the output of certbot.
installer_config nginx | sed -e "s/listen 80;/listen $nginx_port;/" \
    -e "s/listen \[::\]:80;/listen [::]:$nginx_port;\n    listen $nginx_tls_port ssl;\n    ssl_certificate \/certs\/cert.pem;\n    ssl_certificate_key \/certs\/key.pem;/" \
    >"$work/nginx.conf"
docker run -d --name "$prefix-nginx" --network host -v "$work/certs:/certs:ro" \
    -v "$work/nginx.conf:/etc/nginx/conf.d/default.conf:ro" nginx:1.27-alpine >/dev/null

# Apache: the httpd.conf of the image with the modules of the installer
# commands (proxy, proxy_http and headers) and of certbot (ssl), the listen
# ports, and the installer config. certbot --apache copies the virtual host
# to a TLS virtual host. The second copy here is a TLS virtual host that the
# script makes by hand. It is not the output of certbot.
docker run --rm httpd:2.4-alpine cat /usr/local/apache2/conf/httpd.conf \
    | sed -e "s/^Listen 80$/Listen $apache_port\nListen $apache_tls_port/" \
        -e 's/^#\(LoadModule proxy_module \)/\1/' \
        -e 's/^#\(LoadModule proxy_http_module \)/\1/' \
        -e 's/^#\(LoadModule headers_module \)/\1/' \
        -e 's/^#\(LoadModule ssl_module \)/\1/' \
        -e 's/^#\(LoadModule socache_shmcb_module \)/\1/' \
        >"$work/httpd.conf"
echo "Include conf/extra/mothtrap.conf" >>"$work/httpd.conf"
{
    installer_config apache | sed "s/<VirtualHost \*:80>/<VirtualHost *:$apache_port>/"
    installer_config apache | sed -e "s/<VirtualHost \*:80>/<VirtualHost *:$apache_tls_port>/" \
        -e 's/^\(    ServerName .*\)$/\1\n    SSLEngine on\n    SSLCertificateFile \/certs\/cert.pem\n    SSLCertificateKeyFile \/certs\/key.pem/'
} >"$work/apache.conf"
docker run -d --name "$prefix-apache" --network host -v "$work/certs:/certs:ro" \
    -v "$work/httpd.conf:/usr/local/apache2/conf/httpd.conf:ro" \
    -v "$work/apache.conf:/usr/local/apache2/conf/extra/mothtrap.conf:ro" httpd:2.4-alpine >/dev/null

# Caddy: global options for the ports and `local_certs` (a local certificate
# authority in place of a public certificate), then the installer config with
# no change.
{
    printf '{\n\tadmin off\n\thttp_port %s\n\thttps_port %s\n\tlocal_certs\n\tskip_install_trust\n}\n\n' \
        "$caddy_http_port" "$caddy_https_port"
    installer_config caddy
} >"$work/Caddyfile"
docker run -d --name "$prefix-caddy" --network host \
    -v "$work/Caddyfile:/etc/caddy/Caddyfile:ro" caddy:2-alpine >/dev/null

# The https port of each proxy.
tls_port() {
    case "$1" in
        nginx) echo "$nginx_tls_port" ;;
        apache) echo "$apache_tls_port" ;;
        caddy) echo "$caddy_https_port" ;;
    esac
}

# curl through one proxy over https, with the Host header of the domain.
through() {
    local proxy="$1"
    shift
    curl -sS -k --resolve "$domain:$(tls_port "$proxy"):127.0.0.1" -H "Host: $domain" "$@"
}

# A client that is not on the loopback: curl sends from the address of the
# host on its own network, and the proxies listen on all the interfaces of
# the host. A firewall often blocks a container that calls a port of the
# host, so the client is not a container.
host_address=$(ip -4 route get 1.1.1.1 2>/dev/null | sed -n 's/.* src \([0-9.]*\).*/\1/p' || true)
from_outside() {
    local proxy="$1"
    shift
    curl -sS -k -m 20 --interface "$host_address" \
        --resolve "$domain:$(tls_port "$proxy"):$host_address" -H "Host: $domain" "$@"
}

# The webhook counts of three requests: two from the client $2 and one from
# the client $3, as X-Forwarded-For.
webhook_counts() {
    local proxy="$1" client counts=""
    for client in "$2" "$2" "$3"; do
        through "$proxy" -o /dev/null -D "$work/headers" -X POST "$base/api/integrations/github/webhook" \
            -H "X-Forwarded-For: $client" -H 'Content-Type: application/json' -d '{}' >/dev/null
        counts+="$(header "$work/headers" x-ratelimit-remaining) "
    done
    echo "$counts"
}

# The value of a header in the file of curl -D.
header() {
    tr -d '\r' <"$1" | awk -v name="$(printf '%s' "$2" | tr '[:upper:]' '[:lower:]')" \
        'tolower($1) == name ":" { print $2 }' | tail -n 1
}

for proxy in nginx apache caddy; do
    base="https://$domain:$(tls_port "$proxy")"

    attempt=0
    until [ "$(through "$proxy" -o /dev/null -w '%{http_code}' "$base/up" 2>/dev/null)" = "200" ]; do
        attempt=$((attempt + 1))
        if [ "$attempt" -gt 30 ]; then
            fail "$proxy: /up did not answer 200 in 30 seconds"
            docker logs "$prefix-$proxy" 2>&1 | tail -20
            continue 2
        fi
        sleep 1
    done
    pass "$proxy: /up answers 200 over https"

    case "$proxy" in
        nginx) plain=$nginx_port ;;
        apache) plain=$apache_port ;;
        *) plain="" ;;
    esac
    if [ -n "$plain" ]; then
        code=$(curl -sS -o /dev/null -w '%{http_code}' -H "Host: $domain" "http://127.0.0.1:$plain/up")
        if [ "$code" = "200" ]; then
            pass "$proxy: /up answers 200 over http, before certbot"
        else
            fail "$proxy: /up answered $code over http"
        fi
    fi

    health=$(through "$proxy" "$base/healthz")
    case "$health" in
        *'"version"'*) pass "$proxy: /healthz shows the full JSON, so the app took the client 127.0.0.1 from X-Forwarded-For" ;;
        *) fail "$proxy: /healthz showed $health, so the app did not trust the forwarded client" ;;
    esac

    # A client that is not on the loopback gets only the status, also when it
    # forges its address.
    if [ -z "$host_address" ]; then
        fail "$proxy: the host has no address outside the loopback for the client check"
    fi
    for forged in "" "127.0.0.1"; do
        [ -n "$host_address" ] || break
        health=$(from_outside "$proxy" ${forged:+-H "X-Forwarded-For: $forged"} "$base/healthz" 2>&1 || true)
        if [ "$health" = '{"status":"ok"}' ]; then
            pass "$proxy: the client $host_address gets only the status of /healthz${forged:+ (forged X-Forwarded-For: $forged)}"
        else
            fail "$proxy: the client $host_address got \"$health\" from /healthz${forged:+ (forged X-Forwarded-For: $forged)}"
        fi
    done

    code=$(through "$proxy" -o "$work/login.html" -w '%{http_code}' "$base/login")
    if [ "$code" = "200" ]; then
        pass "$proxy: the login page answers 200 for $domain"
    else
        fail "$proxy: the login page answered $code"
        head -c 300 "$work/login.html"
        echo
    fi

    # The {project} form organization-slug%2Fproject-slug and a release
    # version with a slash have an encoded slash. With no token, the app
    # answers 401 with JSON and the Mothtrap-Version header (v0.7.0 and
    # later). A proxy that stops the path answers 404 with HTML.
    code=$(through "$proxy" -o "$work/answer" -D "$work/headers" -w '%{http_code}' "$base/api/v1/projects/acme%2Fweb")
    version=$(header "$work/headers" mothtrap-version)
    if [ "$code" = "401" ] && { [ -n "$version" ] || python3 -c 'import json, sys; json.load(open(sys.argv[1]))' "$work/answer" 2>/dev/null; }; then
        pass "$proxy: a path with %2F gets to the app (401 from the app)"
    else
        fail "$proxy: a path with %2F got $code${version:+ (Mothtrap-Version $version)}, expected 401 from the app"
        head -c 300 "$work/answer"
        echo
    fi

    through "$proxy" -o /dev/null -D "$work/headers" "$base/" >/dev/null
    location=$(header "$work/headers" location)
    if [ "$location" = "https://$domain/login" ]; then
        pass "$proxy: the redirect of / goes to $location"
    else
        fail "$proxy: the redirect of / goes to \"$location\", expected https://$domain/login"
    fi

    # The ingest loads changed project keys every 5 seconds. A key that
    # `mothtrap install` made a moment ago can get 403 invalid_key at first.
    # Thus the script sends the batch again for up to 20 seconds.
    for _ in $(seq 1 20); do
        code=$(through "$proxy" -o "$work/answer" -w '%{http_code}' -X POST "$base/api/ingest/v1/batch" \
            -H "Authorization: Bearer $server_key" -H 'Content-Type: application/json' \
            --data-binary @"$work/batch.json")
        if [ "$code" != "403" ] || ! grep -q invalid_key "$work/answer"; then
            break
        fi
        sleep 1
    done
    case "$code" in
        200 | 202) pass "$proxy: the ingest batch is accepted ($code)" ;;
        *)
            fail "$proxy: the ingest batch got $code"
            head -c 300 "$work/answer"
            echo
            ;;
    esac

    # The SDKs do not send "Expect: 100-continue". curl sends it for a large
    # body, so the empty header turns it off.
    code=$(through "$proxy" -o "$work/answer" -w '%{http_code}' -H 'Expect:' -X POST \
        "$base/api/v1/projects/$project_id/source-maps" -H "Authorization: Bearer $api_token" \
        -F "release=proxy-test" -F "url_prefix=~/build/" -F "files[]=@$work/app.js.map")
    if [ "$code" = "201" ]; then
        pass "$proxy: a source map upload of 30 MB gets 201"
    else
        fail "$proxy: a source map upload of 30 MB got $code"
        head -c 300 "$work/answer"
        echo
    fi

    code=$(through "$proxy" -o "$work/answer" -w '%{http_code}' -H 'Expect:' -X POST \
        "$base/api/v1/projects/$project_id/source-maps" -H "Authorization: Bearer $api_token" \
        -H 'Content-Type: application/octet-stream' --data-binary @"$work/body-55mb")
    # Caddy has no body limit. The app answers 413 before it reads the body
    # and closes the connection. If Caddy is still sending the body, Caddy
    # answers 502. The README documents both answers.
    if [ "$code" = "413" ]; then
        pass "$proxy: a body of 55 MB gets 413"
    elif [ "$proxy" = "caddy" ] && [ "$code" = "502" ]; then
        pass "$proxy: a body of 55 MB gets 502 (the app answered 413 before Caddy sent the whole body)"
    else
        fail "$proxy: a body of 55 MB got $code, expected 413"
        head -c 300 "$work/answer"
        echo
    fi

    # The GitHub webhook counts the requests of each client address. nginx
    # and Apache add the address of the client (127.0.0.1, a trusted
    # address) after the X-Forwarded-For of the request, so the app takes the
    # address that the request gives. Each proxy and each attempt uses its
    # own client addresses. A second attempt covers a new minute of the limit
    # between two requests.
    case "$proxy" in
        nginx) net=10 ;;
        apache) net=20 ;;
        *) net=30 ;;
    esac
    result=""
    for attempt in 1 2; do
        read -r first second other < <(webhook_counts "$proxy" "203.0.113.$((net + attempt))" "203.0.113.$((net + attempt + 5))")
        counts="$first, $second, $other"
        if [ -z "$first" ] || [ -z "$second" ] || [ -z "$other" ]; then
            result="fail: a webhook answer has no X-RateLimit-Remaining header ($counts)"
            break
        elif [ "$proxy" = "caddy" ]; then
            if [ "$other" = $((second - 1)) ] && [ "$second" = $((first - 1)) ]; then
                result="pass: Caddy replaces the X-Forwarded-For of the client, so the requests share one count ($counts)"
                break
            fi
        elif [ "$second" = $((first - 1)) ] && [ "$other" -gt "$second" ]; then
            result="pass: the webhook limit counts each forwarded client address on its own ($counts)"
            break
        fi
        result="fail: the webhook counts are $counts"
    done
    case "$result" in
        pass:*) pass "$proxy: ${result#pass: }" ;;
        *) fail "$proxy: ${result#fail: }" ;;
    esac
done

doctor=$(docker exec "$app" mothtrap doctor --json --no-interaction || true)
status=$(printf '%s' "$doctor" | python3 -c '
import json, sys
checks = json.load(sys.stdin)["data"]["checks"]
print(next((c["status"] for c in checks if c["id"] == "trusted_proxies"), "missing"))
')
if [ "$status" = "ok" ]; then
    pass "doctor: trusted_proxies is ok"
else
    fail "doctor: trusted_proxies is $status"
fi

# A direct request to the app port comes from the Docker gateway with no
# X-Forwarded-For, so /healthz shows only the status. This check comes after
# the doctor check, because the v0.6.0 image records this request as a
# request from an untrusted private address.
direct=$(curl -sS "http://127.0.0.1:$app_port/healthz")
if [ "$direct" = '{"status":"ok"}' ]; then
    pass "direct: /healthz shows only the status to the Docker gateway"
else
    fail "direct: /healthz showed $direct"
fi

if [ "$failed" -ne 0 ]; then
    echo "The proxy test failed."
    docker logs "$app" 2>&1 | tail -20
    exit 1
fi
echo "The proxy test passed."
