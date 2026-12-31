#!/usr/bin/env bash
#
# Installs Mothtrap on a server with Docker.
#
#   curl -fsSL https://raw.githubusercontent.com/amedina068/mothtrap/main/install.sh | bash
#
# The script starts one container with one volume at /data. It asks for one
# value, the domain. Press Enter for localhost.
#
# Options:
#   --domain=<host>         Use this domain. The script does not ask.
#   --non-interactive       Ask nothing. Read the domain from APP_DOMAIN.
#   --env-file=<path>       Give the variables in this file to the container,
#                           for example the MAIL_* or the Postgres settings.
#   --network=<name>        Attach the container to this Docker network, for
#                           example the network of a webhook receiver.
#   --proxy=<server>        Run behind the web server of the host: nginx,
#                           apache, caddy or auto. It needs a domain.
#   --dry-run               Print each docker command. Change nothing.
#   --help                  Show this help.
#
# Environment variables:
#   APP_DOMAIN              The domain, for example errors.example.com.
#   MOTHTRAP_ENV_FILE       The same as --env-file.
#   MOTHTRAP_NETWORK        The same as --network. Default: none
#   MOTHTRAP_PROXY          The same as --proxy. Default: none
#   MOTHTRAP_IMAGE          The image. Default: ghcr.io/amedina068/mothtrap
#   MOTHTRAP_VERSION        The image tag. Default: latest
#   MOTHTRAP_CONTAINER      The container name. Default: mothtrap
#   MOTHTRAP_VOLUME         The volume name. Default: mothtrap
#   MOTHTRAP_HTTP_PORT      The HTTP port for localhost. Default: 8080
#   MOTHTRAP_LOG_FILE       The log file. Default: a new file with a random
#                           name in ${XDG_STATE_HOME:-~/.local/state}/mothtrap
#   MOTHTRAP_WAIT_SECONDS   The time limit for the first start. Default: 300
#
# Before v0.5.0, these variables started with RUSTYBAR_. The old names work
# until v1.0.0.
#
# An install of v0.4.0 or older has the container "rustybar" and the volume
# "rustybar". When no variable names the container or the volume, the script
# looks for them. It keeps the old volume, and it replaces the old container
# with the container "mothtrap".
#
# When nginx, Apache or Caddy holds port 80 or 443, the script can install
# Mothtrap behind that web server (proxy mode). The container then listens on
# 127.0.0.1 only, and the script writes a config for the web server to
# ./mothtrap-<server>.conf ($HOME when the current folder is not writable).
# It prints the commands that install the config. It does not change the web
# server itself.
#
# You can run the script again. It replaces the container and keeps the volume.
# This is also the upgrade procedure, also from v0.2.0 (the PHP image): the
# new image reads the same volume, the same app key file and the same
# variables, and runs the new migrations on its first start.
#
# All the code is in functions. The last line calls main, so a partial download
# runs nothing.

set -euo pipefail

# v0.5.0 renamed the RUSTYBAR_* variables to MOTHTRAP_*. The old names work
# until v1.0.0. setting reads MOTHTRAP_<name>, then RUSTYBAR_<name>, then the
# default. The script shows a warning for each old name that it reads.
OLD_NAMES=()
GIVEN=" "
setting() {
    local new="MOTHTRAP_$1" old="RUSTYBAR_$1"
    if [ -n "${!new:-}" ]; then
        printf -v "$new" '%s' "${!new}"
        GIVEN+="$1 "
    elif [ -n "${!old:-}" ]; then
        printf -v "$new" '%s' "${!old}"
        OLD_NAMES+=("$old")
        GIVEN+="$1 "
    else
        printf -v "$new" '%s' "$2"
    fi
}

# The container and the volume of an install of v0.4.0 or older.
OLD_INSTALL_NAME=rustybar

setting IMAGE ghcr.io/amedina068/mothtrap
setting VERSION latest
setting CONTAINER mothtrap
setting VOLUME mothtrap
setting HTTP_PORT 8080
setting LOG_FILE ""
setting WAIT_SECONDS 300
setting ENV_FILE ""
setting NETWORK ""

DRY_RUN=false
INTERACTIVE=true
DOMAIN="${APP_DOMAIN:-}"
DOMAIN_FROM_FLAG=false
TOTAL_STEPS=6
STEP=0
STEP_STARTED=0
INSTALL_STARTED=0
EXISTING_CONTAINER=false
# The container that the script replaces: MOTHTRAP_CONTAINER, or the
# container of an older install.
OLD_CONTAINER=""
PORTS=()
APP_URL=""
SETUP_URL=""
# Proxy mode: nginx, apache, caddy, or auto until the script finds the server.
PROXY="${MOTHTRAP_PROXY:-}"
PROXY_FILE=""
TRUSTED_PROXIES=""
# true when the env file sets APP_URL. Then the script passes no -e APP_URL,
# because -e wins over --env-file.
APP_URL_FROM_FILE=false

# ---------------------------------------------------------------------------
# Output
# ---------------------------------------------------------------------------

if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
    BOLD=$'\033[1m'
    DIM=$'\033[2m'
    RED=$'\033[31m'
    GREEN=$'\033[32m'
    YELLOW=$'\033[33m'
    RESET=$'\033[0m'
else
    BOLD=""
    DIM=""
    RED=""
    GREEN=""
    YELLOW=""
    RESET=""
fi

now_ms() {
    if [ -n "${EPOCHREALTIME:-}" ]; then
        local now="${EPOCHREALTIME/[.,]/}"
        echo $((now / 1000))
    else
        echo $((SECONDS * 1000))
    fi
}

elapsed() {
    local ms=$(($(now_ms) - $1))
    printf '%d.%ds' $((ms / 1000)) $(((ms % 1000) / 100))
}

log() {
    [ -n "$MOTHTRAP_LOG_FILE" ] || return 0
    printf '%s %s\n' "$(date '+%Y-%m-%dT%H:%M:%S')" "$*" >>"$MOTHTRAP_LOG_FILE"
}

# The container log holds the setup URL. The install log never holds the
# setup token.
hide_token() {
    sed -E 's#(setup\?token=)[A-Za-z0-9]+#\1<hidden>#g'
}

# Opens the install log with mode 600. Only the user can read it. The
# default is a new file with a random name in the state folder of the user.
# The script refuses a log path that is a symbolic link.
open_log() {
    umask 077

    if [ -n "$MOTHTRAP_LOG_FILE" ]; then
        if [ -L "$MOTHTRAP_LOG_FILE" ]; then
            local path="$MOTHTRAP_LOG_FILE"
            MOTHTRAP_LOG_FILE=""
            die "The log file $path is a symbolic link." "Remove the link, or set MOTHTRAP_LOG_FILE to a regular file."
        fi
        if { : >"$MOTHTRAP_LOG_FILE"; } 2>/dev/null && chmod 600 "$MOTHTRAP_LOG_FILE" 2>/dev/null; then
            return
        fi
    fi

    local dir="${XDG_STATE_HOME:-${HOME:-}/.local/state}/mothtrap"
    if [ -n "${XDG_STATE_HOME:-${HOME:-}}" ] && mkdir -p "$dir" 2>/dev/null && chmod 700 "$dir" 2>/dev/null \
        && MOTHTRAP_LOG_FILE="$(mktemp "$dir/install-XXXXXXXX" 2>/dev/null)"; then
        return
    fi

    MOTHTRAP_LOG_FILE="$(mktemp "${TMPDIR:-/tmp}/mothtrap-install-XXXXXXXX")"
}

info() {
    printf '      %s\n' "$*"
    log "INFO $*"
}

warn() {
    printf '      %s!%s %s\n' "$YELLOW" "$RESET" "$*"
    log "WARN $*"
}

die() {
    printf '\n%sError:%s %s\n' "$RED" "$RESET" "$1" >&2
    if [ -n "${2:-}" ]; then
        printf '%sFix:%s   %s\n' "$BOLD" "$RESET" "$2" >&2
    fi
    if [ -n "$MOTHTRAP_LOG_FILE" ]; then
        printf '%sLog:%s   %s\n' "$DIM" "$RESET" "$MOTHTRAP_LOG_FILE" >&2
    fi
    log "ERROR $1 ${2:-}"
    exit 1
}

# A failed check stops the install. In a dry run, the script shows a warning
# and continues, so that you can read all the commands.
check_failed() {
    if [ "$DRY_RUN" = true ]; then
        warn "$1 (without --dry-run, the install stops here)"
        return 0
    fi
    die "$1" "${2:-}"
}

step() {
    STEP=$((STEP + 1))
    STEP_STARTED=$(now_ms)
    printf '\n%s[%d/%d]%s %s\n' "$BOLD" "$STEP" "$TOTAL_STEPS" "$RESET" "$1"
    log "STEP $STEP/$TOTAL_STEPS $1"
}

step_done() {
    printf '      %s✓%s %s %s(%s)%s\n' "$GREEN" "$RESET" "${1:-Done}" "$DIM" "$(elapsed "$STEP_STARTED")" "$RESET"
}

# Runs a command that changes the system. In a dry run, it prints the command.
run() {
    log "RUN $*"
    if [ "$DRY_RUN" = true ]; then
        printf '      %s$ %s%s\n' "$DIM" "$*" "$RESET"
        return 0
    fi
    "$@" >>"$MOTHTRAP_LOG_FILE" 2>&1
}

# Runs a command that only reads. A dry run also runs it, and prints it.
probe() {
    log "PROBE $*"
    if [ "$DRY_RUN" = true ]; then
        printf '      %s$ %s%s\n' "$DIM" "$*" "$RESET" >&3
    fi
    "$@" 2>>"$MOTHTRAP_LOG_FILE"
}

usage() {
    cat <<'EOF'
Installs Mothtrap on a server with Docker.

Usage: install.sh [--domain=<host>] [--non-interactive] [--network=<name>] [--proxy=<server>] [--dry-run]

Options:
  --domain=<host>         Use this domain. The script does not ask.
  --non-interactive       Ask nothing. Read the domain from APP_DOMAIN.
  --env-file=<path>       Give the variables in this file to the container,
                          for example the MAIL_* or the Postgres settings.
  --network=<name>        Attach the container to this Docker network on each
                          run, for example the network of a webhook receiver.
  --proxy=<server>        Run behind the web server of the host: nginx, apache,
                          caddy or auto. It needs a domain. The container
                          listens on 127.0.0.1, and the script writes the
                          config of the web server to ./mothtrap-<server>.conf.
                          When port 80 or 443 is in use, the script finds the
                          web server and proposes this mode.
  --dry-run               Print each docker command. Change nothing.
  --help                  Show this help.

Environment variables:
  APP_DOMAIN              The domain. Empty means localhost.
  MOTHTRAP_ENV_FILE       The same as --env-file.
  MOTHTRAP_NETWORK        The same as --network. Default: none
  MOTHTRAP_PROXY          The same as --proxy. Default: none
  MOTHTRAP_IMAGE          Default: ghcr.io/amedina068/mothtrap
  MOTHTRAP_VERSION        Default: latest
  MOTHTRAP_CONTAINER      Default: mothtrap
  MOTHTRAP_VOLUME         Default: mothtrap, or the volume rustybar of an
                          older install
  MOTHTRAP_HTTP_PORT      The HTTP port for localhost and proxy mode.
                          Default: 8080, or the next free port
  MOTHTRAP_LOG_FILE       Default: a new file in ~/.local/state/mothtrap
  MOTHTRAP_WAIT_SECONDS   Default: 300

The old RUSTYBAR_* names of these variables work until v1.0.0.
EOF
}

# ---------------------------------------------------------------------------
# Input
# ---------------------------------------------------------------------------

parse_args() {
    while [ $# -gt 0 ]; do
        case "$1" in
            --dry-run) DRY_RUN=true ;;
            --non-interactive) INTERACTIVE=false ;;
            --domain=*)
                DOMAIN="${1#*=}"
                DOMAIN_FROM_FLAG=true
                ;;
            --domain)
                [ $# -ge 2 ] || die "The option --domain needs a value." "Use --domain=errors.example.com"
                DOMAIN="$2"
                DOMAIN_FROM_FLAG=true
                shift
                ;;
            --env-file=*) MOTHTRAP_ENV_FILE="${1#*=}" ;;
            --env-file)
                [ $# -ge 2 ] || die "The option --env-file needs a value." "Use --env-file=/root/mothtrap.env"
                MOTHTRAP_ENV_FILE="$2"
                shift
                ;;
            --network=*) MOTHTRAP_NETWORK="${1#*=}" ;;
            --network)
                [ $# -ge 2 ] || die "The option --network needs a value." "Use --network=mail-net"
                MOTHTRAP_NETWORK="$2"
                shift
                ;;
            --proxy=*) PROXY="${1#*=}" ;;
            --proxy)
                [ $# -ge 2 ] || die "The option --proxy needs a value." "Use --proxy=nginx, --proxy=apache, --proxy=caddy or --proxy=auto."
                PROXY="$2"
                shift
                ;;
            -h | --help)
                usage
                exit 0
                ;;
            *) die "Unknown option: $1" "Run the script with --help to see the options." ;;
        esac
        shift
    done

    # A Docker network name: a letter or digit first, then letters, digits, _ . or -.
    if [ -n "$MOTHTRAP_NETWORK" ] && ! printf '%s' "$MOTHTRAP_NETWORK" | grep -Eq '^[A-Za-z0-9][A-Za-z0-9_.-]*$'; then
        die "\"$MOTHTRAP_NETWORK\" is not a valid Docker network name." "Use the name that docker network ls shows, for example mail-net."
    fi

    PROXY="$(printf '%s' "$PROXY" | tr '[:upper:]' '[:lower:]')"
    case "$PROXY" in
        "" | nginx | apache | caddy | auto) ;;
        *) die "\"$PROXY\" is not a valid value for --proxy." "Use --proxy=nginx, --proxy=apache, --proxy=caddy or --proxy=auto." ;;
    esac

    # With curl | bash, stdin is the script. The script reads the answer from
    # the terminal. If there is no terminal, it asks nothing.
    if [ "$INTERACTIVE" = true ] && ! { : </dev/tty; } 2>/dev/null; then
        INTERACTIVE=false
    fi
}

normalize_domain() {
    local value
    value="$(printf '%s' "$1" | tr '[:upper:]' '[:lower:]' | tr -d '[:space:]')"
    value="${value#http://}"
    value="${value#https://}"
    value="${value%%/*}"
    printf '%s' "$value"
}

ask_domain() {
    if [ "$INTERACTIVE" = true ] && [ "$DOMAIN_FROM_FLAG" = false ] && [ -z "$DOMAIN" ]; then
        printf '\n%sDomain%s for Mothtrap, for example errors.example.com.\n' "$BOLD" "$RESET"
        printf 'Press Enter for localhost: '
        read -r DOMAIN </dev/tty || DOMAIN=""
    fi

    DOMAIN="$(normalize_domain "$DOMAIN")"

    case "$DOMAIN" in
        "" | localhost | 127.0.0.1)
            DOMAIN="localhost"
            return
            ;;
    esac

    if ! printf '%s' "$DOMAIN" | grep -Eq '^([a-z0-9]([a-z0-9-]{0,61}[a-z0-9])?\.)+[a-z]{2,63}$'; then
        die "\"$DOMAIN\" is not a valid domain." "Use a domain like errors.example.com, or press Enter for localhost."
    fi
}

# ---------------------------------------------------------------------------
# Steps
# ---------------------------------------------------------------------------

check_system() {
    step "Check the system"

    local os arch
    os="$(uname -s)"
    arch="$(uname -m)"
    case "$arch" in
        x86_64 | amd64) arch="amd64" ;;
        aarch64 | arm64) arch="arm64" ;;
        *) check_failed "The CPU architecture $arch is not supported." "Use a server with amd64 or arm64." ;;
    esac
    info "System: $os $arch"

    if ! command -v docker >/dev/null 2>&1; then
        check_failed "Docker is not installed." "Install Docker: curl -fsSL https://get.docker.com | sh"
        step_done "Checked"
        return
    fi

    local docker_output
    if docker_output="$(probe docker info --format '{{.ServerVersion}}' 2>&1)"; then
        info "Docker: $docker_output"
    else
        case "$docker_output" in
            *"permission denied"*)
                check_failed "Your user cannot use Docker." "Run the script with sudo, or add your user to the docker group."
                ;;
            *)
                check_failed "The Docker daemon does not answer." "Start Docker: sudo systemctl start docker"
                ;;
        esac
    fi

    local compose_version
    if compose_version="$(probe docker compose version --short 2>/dev/null)"; then
        info "Docker Compose: $compose_version"
    else
        warn "Docker Compose v2 is not installed. You need it only for Postgres."
    fi

    if [ -r /proc/meminfo ]; then
        local memory_mb
        memory_mb=$(($(awk '/^MemTotal:/ { print $2 }' /proc/meminfo) / 1024))
        if [ "$memory_mb" -lt 900 ]; then
            warn "The server has $memory_mb MB of memory. Use 1 GB or more."
        fi
    fi

    if [ -n "$MOTHTRAP_ENV_FILE" ]; then
        if [ -r "$MOTHTRAP_ENV_FILE" ]; then
            info "Variables: $MOTHTRAP_ENV_FILE"
        else
            check_failed "The file $MOTHTRAP_ENV_FILE does not exist or is not readable." "Give the path of a readable file to --env-file."
        fi
    fi

    if [ -n "$MOTHTRAP_NETWORK" ]; then
        if probe docker network inspect "$MOTHTRAP_NETWORK" >/dev/null 2>&1; then
            info "Network: $MOTHTRAP_NETWORK"
        else
            check_failed "The Docker network $MOTHTRAP_NETWORK does not exist." "Create it: docker network create $MOTHTRAP_NETWORK"
        fi
    fi

    step_done "Docker is ready"
}

port_in_use() {
    local port="$1"
    if command -v ss >/dev/null 2>&1; then
        ss -ltnH "sport = :$port" 2>/dev/null | grep -q .
    elif command -v nc >/dev/null 2>&1; then
        nc -z 127.0.0.1 "$port" >/dev/null 2>&1
    else
        (exec 3<>"/dev/tcp/127.0.0.1/$port") 2>/dev/null
    fi
}

# Prints the host ports in the output of docker port for the old container.
# The new container gets these ports, so they are not "in use".
container_ports() {
    printf '%s\n' "$1" | sed -n 's/.*:\([0-9][0-9]*\)$/\1/p' | sort -u || true
}

# Prints the port on 127.0.0.1 of the host that the old container publishes
# for port 8080, or nothing.
old_loopback_port() {
    printf '%s\n' "$1" | sed -n 's#^8080/tcp -> 127\.0\.0\.1:\([0-9][0-9]*\)$#\1#p' | head -n 1 || true
}

given() {
    [[ "$GIVEN" == *" $1 "* ]]
}

# An install of v0.4.0 or older has the container and the volume "rustybar".
# When no variable names the volume, and only the old volume exists, the
# script keeps the old volume. When no variable names the container, and
# only the old container exists, the script replaces the old container.
find_old_install() {
    if ! given VOLUME && ! probe docker volume inspect "$MOTHTRAP_VOLUME" >/dev/null 2>&1 \
        && probe docker volume inspect "$OLD_INSTALL_NAME" >/dev/null 2>&1; then
        MOTHTRAP_VOLUME="$OLD_INSTALL_NAME"
        info "The volume \"$OLD_INSTALL_NAME\" of an older install exists. The script keeps it."
    fi
    if ! given CONTAINER && ! probe docker container inspect "$MOTHTRAP_CONTAINER" >/dev/null 2>&1 \
        && probe docker container inspect "$OLD_INSTALL_NAME" >/dev/null 2>&1; then
        OLD_CONTAINER="$OLD_INSTALL_NAME"
    fi
}

check_ports() {
    step "Check the ports"

    if command -v docker >/dev/null 2>&1; then
        find_old_install
        if probe docker container inspect "$MOTHTRAP_CONTAINER" >/dev/null 2>&1; then
            EXISTING_CONTAINER=true
            OLD_CONTAINER="$MOTHTRAP_CONTAINER"
            info "The container \"$MOTHTRAP_CONTAINER\" exists. The script replaces it. The data in the volume stays."
        elif [ -n "$OLD_CONTAINER" ]; then
            EXISTING_CONTAINER=true
            info "The container \"$OLD_CONTAINER\" of an older install exists. The script replaces it with \"$MOTHTRAP_CONTAINER\". The data in the volume stays."
        fi
    fi

    local owned=" " port_lines="" old_port=""
    if [ "$EXISTING_CONTAINER" = true ]; then
        port_lines="$(probe docker port "$OLD_CONTAINER" 2>/dev/null || true)"
        owned=" $(container_ports "$port_lines" | tr '\n' ' ') "
        old_port="$(old_loopback_port "$port_lines")"
    fi
    # An upgrade keeps the port of the old container, so the config of the web
    # server stays right. MOTHTRAP_HTTP_PORT wins when you set it.
    if [ -n "$old_port" ] && ! given HTTP_PORT; then
        MOTHTRAP_HTTP_PORT="$old_port"
    fi

    if [ "$DOMAIN" = "localhost" ]; then
        pick_port "$owned"
        if [ -n "$old_port" ] && [ "$old_port" != "$MOTHTRAP_HTTP_PORT" ]; then
            warn "The port changed from $old_port to $MOTHTRAP_HTTP_PORT."
        fi
        APP_URL="http://localhost:$MOTHTRAP_HTTP_PORT"
        app_url_from_env_file
        step_done "Port $MOTHTRAP_HTTP_PORT is free"
        return
    fi

    if [ -z "$PROXY" ]; then
        detect_proxy "$owned"
    fi

    if [ -n "$PROXY" ]; then
        if [ "$PROXY" = "auto" ]; then
            resolve_auto_proxy "$owned"
        fi
        pick_port "$owned"
        if [ -n "$old_port" ] && [ "$old_port" != "$MOTHTRAP_HTTP_PORT" ]; then
            warn "The port changed from $old_port to $MOTHTRAP_HTTP_PORT. Install the new $(server_label "$PROXY") config, and reload $(server_label "$PROXY")."
        fi
        # The port never changes the URL: the web server answers on 443.
        APP_URL="https://$DOMAIN"
        app_url_from_env_file
        find_trusted_proxies
        if [ -n "$(env_file_value APP_DOMAIN)" ]; then
            warn "The env file sets APP_DOMAIN. Then the image also starts its own Caddy. Remove APP_DOMAIN from the env file."
        fi
        choose_proxy_file
        check_dns
        step_done "Port $MOTHTRAP_HTTP_PORT is free. Mothtrap runs behind $(server_label "$PROXY")"
        return
    fi

    local port
    for port in 80 443; do
        if [[ "$owned" != *" $port "* ]] && port_in_use "$port"; then
            check_failed "Port $port is in use. Automatic HTTPS needs ports 80 and 443." "Stop the web server on this port, for example: sudo systemctl stop nginx"
        fi
    done
    PORTS=("80:80" "443:443" "443:443/udp")
    APP_URL="https://$DOMAIN"

    check_dns
    step_done "Ports 80 and 443 are free"
}

# Finds the first free port from MOTHTRAP_HTTP_PORT up, in 20 steps. A port of
# the old container is free, because the new container gets it. The container
# listens on the loopback interface of the host only.
pick_port() {
    local owned="$1" port="$MOTHTRAP_HTTP_PORT" last=$((MOTHTRAP_HTTP_PORT + 20))
    while [ "$port" -le "$last" ]; do
        if [[ "$owned" == *" $port "* ]] || ! port_in_use "$port"; then
            break
        fi
        port=$((port + 1))
    done
    if [ "$port" -gt "$last" ]; then
        check_failed "The ports $MOTHTRAP_HTTP_PORT to $last are in use." "Set MOTHTRAP_HTTP_PORT to a free port."
        port="$MOTHTRAP_HTTP_PORT"
    elif [ "$port" != "$MOTHTRAP_HTTP_PORT" ]; then
        warn "Port $MOTHTRAP_HTTP_PORT is in use. The script uses port $port."
    fi
    MOTHTRAP_HTTP_PORT="$port"
    PORTS=("127.0.0.1:$MOTHTRAP_HTTP_PORT:8080")
}

# Prints the value of one variable of the env file, or nothing. Docker reads
# the file with no quotes and with no expansion, and it removes the spaces at
# the start of a line. The last line for a name wins.
env_file_value() {
    if [ -z "$MOTHTRAP_ENV_FILE" ] || [ ! -r "$MOTHTRAP_ENV_FILE" ]; then
        return 0
    fi
    sed -n "s/^[[:space:]]*$1=//p" "$MOTHTRAP_ENV_FILE" | tail -n 1 | tr -d '\r'
}

# An APP_URL in the env file wins over the default URL of the mode.
app_url_from_env_file() {
    local value
    value="$(env_file_value APP_URL)"
    if [ -n "$value" ]; then
        APP_URL="${value%/}"
        APP_URL_FROM_FILE=true
        info "APP_URL: $APP_URL (from $MOTHTRAP_ENV_FILE)"
    fi
}

server_label() {
    case "$1" in
        apache) echo "Apache" ;;
        caddy) echo "Caddy" ;;
        *) echo "nginx" ;;
    esac
}

# Prints nginx, apache or caddy for the name of a web server process.
server_kind() {
    case "$1" in
        nginx | openresty) echo "nginx" ;;
        apache2 | httpd) echo "apache" ;;
        caddy) echo "caddy" ;;
        *) return 1 ;;
    esac
}

# The /proc folder. The tests set MOTHTRAP_PROC_ROOT to a fake folder.
PROC_ROOT="${MOTHTRAP_PROC_ROOT:-/proc}"

# A process of the host, not of a container. pgrep also finds the processes
# of the containers, and their cgroup names the container runtime.
host_process() {
    ! grep -qE 'docker|containerd|kubepods|libpod|podman|lxc' "$PROC_ROOT/$1/cgroup" 2>/dev/null
}

# Prints the kind of the web server that runs on the host, or nothing when no
# web server runs, or when web servers of two kinds run.
running_web_server() {
    command -v pgrep >/dev/null 2>&1 || return 0
    local found="" name kind pid
    for name in nginx openresty apache2 httpd caddy; do
        for pid in $(pgrep -x "$name" 2>/dev/null || true); do
            host_process "$pid" || continue
            kind="$(server_kind "$name")"
            if [ -n "$found" ] && [ "$found" != "$kind" ]; then
                return 0
            fi
            found="$kind"
            break
        done
    done
    printf '%s' "$found"
}

# Prints the name of the process on a port, or nothing. ss shows the process
# only to root.
port_process() {
    command -v ss >/dev/null 2>&1 || return 0
    ss -ltnpH "sport = :$1" 2>/dev/null | grep -o 'users:(("[^"]*"' | head -n 1 | sed 's/^users:(("//; s/"$//' || true
}

# Prints the kind of the web server on a port, "other:<name>" for another
# process, or nothing. When ss shows no process, the script looks for the
# web servers of the host.
port_owner() {
    local name
    name="$(port_process "$1")"
    if [ -n "$name" ]; then
        server_kind "$name" || echo "other:$name"
        return 0
    fi
    running_web_server
}

# The text of a busy port, with the name of the process when ss shows it.
busy_port_text() {
    case "$2" in
        other:*) printf 'Port %s is in use. The process is %s, not nginx, Apache or Caddy.' "$1" "${2#other:}" ;;
        *) printf 'Port %s is in use.' "$1" ;;
    esac
}

# Domain mode with a web server on port 80 or 443: in a terminal, the script
# asks to install behind that web server. With no terminal, it switches to
# proxy mode for nginx, Apache or Caddy, and stops for another process.
detect_proxy() {
    local owned="$1" port owner answer
    for port in 80 443; do
        if [[ "$owned" == *" $port "* ]] || ! port_in_use "$port"; then
            continue
        fi
        owner="$(port_owner "$port")"

        case "$owner" in
            nginx | apache | caddy) ;;
            *)
                # Another process, or a process that the script cannot find.
                # The default answer is no.
                if [ "$INTERACTIVE" = true ]; then
                    printf '\n      %s\n      If a web server on this host sends the traffic of the domain, type its name (nginx, apache or caddy).\n      Press Enter to stop: ' "$(busy_port_text "$port" "$owner")"
                    read -r answer </dev/tty || answer=""
                    answer="$(printf '%s' "$answer" | tr '[:upper:]' '[:lower:]' | tr -d '[:space:]')"
                    log "ASK web server, answer: $answer"
                    case "$answer" in
                        nginx | apache | caddy)
                            PROXY="$answer"
                            return
                            ;;
                    esac
                fi
                check_failed "$(busy_port_text "$port" "$owner") Automatic HTTPS needs ports 80 and 443." "Run the script again with --proxy=nginx, --proxy=apache or --proxy=caddy for the web server that sends the traffic. Or stop the process on this port."
                return
                ;;
        esac

        if [ "$INTERACTIVE" = true ]; then
            printf '\n      Port %s is in use by %s. Install Mothtrap behind %s? [Y/n] ' "$port" "$(server_label "$owner")" "$(server_label "$owner")"
            read -r answer </dev/tty || answer=""
            log "ASK proxy mode, answer: $answer"
            case "$answer" in
                [Nn]*)
                    check_failed "Port $port is in use. Automatic HTTPS needs ports 80 and 443." "Stop the web server on this port, for example: sudo systemctl stop nginx"
                    return
                    ;;
            esac
            PROXY="$owner"
            return
        fi

        warn "Port $port is in use by $(server_label "$owner"). The script installs Mothtrap behind $(server_label "$owner")."
        PROXY="$owner"
        return
    done
}

# --proxy=auto: the web server on port 80 or 443, or the web server that runs.
# When ss shows another process on the port, for example docker-proxy, the
# script does not guess: pgrep also finds a web server in a container.
resolve_auto_proxy() {
    local owned="$1" port owner busy=false
    for port in 80 443; do
        if [[ "$owned" == *" $port "* ]] || ! port_in_use "$port"; then
            continue
        fi
        busy=true
        owner="$(port_owner "$port")"
        case "$owner" in
            nginx | apache | caddy)
                PROXY="$owner"
                info "Web server: $(server_label "$PROXY") on port $port"
                return
                ;;
            other:*)
                die "$(busy_port_text "$port" "$owner")" "Run the script again with --proxy=nginx, --proxy=apache or --proxy=caddy for the web server that sends the traffic."
                ;;
        esac
    done

    owner="$(running_web_server)"
    if [ -n "$owner" ]; then
        PROXY="$owner"
        info "Web server: $(server_label "$PROXY")"
    elif [ "$busy" = true ]; then
        PROXY="nginx"
        warn "The script cannot find the web server on port 80 or 443. It writes a config for nginx."
    else
        die "The script found no nginx, Apache or Caddy on this server." "Use --proxy=nginx, --proxy=apache or --proxy=caddy."
    fi
}

# The web server on the host reaches the container from the gateway of the
# Docker network of the container, not from 127.0.0.1. With --network, the
# container is only on that network, so the published port uses its gateway.
# The app trusts X-Forwarded-For only from the loopback and from
# TRUSTED_PROXIES. The script never uses "*".
find_trusted_proxies() {
    local value
    value="$(env_file_value TRUSTED_PROXIES)"
    if [ -n "$value" ]; then
        info "TRUSTED_PROXIES: from $MOTHTRAP_ENV_FILE"
        case ",${value// /}," in
            *",*,"* | *",0.0.0.0/0,"* | *",::/0,"*)
                warn "TRUSTED_PROXIES in the env file trusts each address. Then each client that reaches the port can forge its address. Set the gateway of the Docker network."
                ;;
        esac
        return
    fi

    local network="${MOTHTRAP_NETWORK:-bridge}" gateways gateway
    read -r -a gateways <<<"$(probe docker network inspect --format '{{range .IPAM.Config}}{{.Gateway}} {{end}}' "$network" 2>/dev/null || true)"
    for gateway in ${gateways[@]+"${gateways[@]}"}; do
        case ",$TRUSTED_PROXIES," in
            *",$gateway,"*) ;;
            *) TRUSTED_PROXIES="${TRUSTED_PROXIES:+$TRUSTED_PROXIES,}$gateway" ;;
        esac
    done

    if [ -n "$TRUSTED_PROXIES" ]; then
        info "TRUSTED_PROXIES: $TRUSTED_PROXIES (the gateway of the Docker network)"
    else
        warn "The script cannot read the gateway of the Docker network. Set TRUSTED_PROXIES in the env file, for example TRUSTED_PROXIES=172.17.0.1."
    fi
}

# Shows a warning when DNS has no record for the domain.
# DNS can change after the install, so a missing record does not stop it.
check_dns() {
    command -v getent >/dev/null 2>&1 || return 0

    if ! getent ahosts "$DOMAIN" >/dev/null 2>&1; then
        warn "DNS has no record for $DOMAIN. Add an A record that points to this server."
    fi
}

pull_image() {
    step "Download the image $MOTHTRAP_IMAGE:$MOTHTRAP_VERSION"

    if run docker pull "$MOTHTRAP_IMAGE:$MOTHTRAP_VERSION"; then
        step_done "Downloaded"
        return
    fi

    if probe docker image inspect "$MOTHTRAP_IMAGE:$MOTHTRAP_VERSION" >/dev/null 2>&1; then
        warn "The download failed. The script uses the local copy of the image."
        step_done "Local image"
        return
    fi

    die "Docker cannot download $MOTHTRAP_IMAGE:$MOTHTRAP_VERSION." "Make sure that the server can reach ghcr.io. Then run the script again."
}

start_container() {
    step "Start the container"

    if [ "$EXISTING_CONTAINER" = true ]; then
        run docker rm -f "$OLD_CONTAINER" || die "Docker cannot remove the old container \"$OLD_CONTAINER\"."
    fi

    run docker volume create "$MOTHTRAP_VOLUME" || die "Docker cannot create the volume \"$MOTHTRAP_VOLUME\"."

    local args=(docker run -d --name "$MOTHTRAP_CONTAINER" --restart unless-stopped)
    # Each run makes a new container, so the script attaches the network each time.
    if [ -n "$MOTHTRAP_NETWORK" ]; then
        args+=(--network "$MOTHTRAP_NETWORK")
    fi
    local port
    for port in "${PORTS[@]}"; do
        args+=(-p "$port")
    done
    args+=(-v "$MOTHTRAP_VOLUME:/data")
    # The app prints this name in the commands that it shows, for example mcp:connect.
    args+=(-e "MOTHTRAP_CONTAINER=$MOTHTRAP_CONTAINER")
    if [ -n "$MOTHTRAP_ENV_FILE" ]; then
        args+=(--env-file "$MOTHTRAP_ENV_FILE")
    fi
    # -e wins over --env-file, so an APP_URL of the env file gets no -e.
    if [ "$DOMAIN" = "localhost" ]; then
        if [ "$MOTHTRAP_HTTP_PORT" != "8080" ] && [ "$APP_URL_FROM_FILE" = false ]; then
            args+=(-e "APP_URL=$APP_URL")
        fi
    elif [ -n "$PROXY" ]; then
        # No APP_DOMAIN: the bundled Caddy stays off.
        if [ "$APP_URL_FROM_FILE" = false ]; then
            args+=(-e "APP_URL=$APP_URL")
        fi
        if [ -n "$TRUSTED_PROXIES" ]; then
            args+=(-e "TRUSTED_PROXIES=$TRUSTED_PROXIES")
        fi
    else
        args+=(-e "APP_DOMAIN=$DOMAIN")
    fi
    args+=("$MOTHTRAP_IMAGE:$MOTHTRAP_VERSION")

    run "${args[@]}" || die "Docker cannot start the container." "Read the log. Then run the script again."
    step_done "Started \"$MOTHTRAP_CONTAINER\""
}

wait_until_ready() {
    step "Wait until the app is ready"

    if [ "$DRY_RUN" = true ]; then
        printf '      %s$ docker exec %s curl -fsS http://127.0.0.1:8080/up%s\n' "$DIM" "$MOTHTRAP_CONTAINER" "$RESET"
        step_done "Skipped in a dry run"
        return
    fi

    if [ "$EXISTING_CONTAINER" = false ]; then
        info "The first start creates the database and the secrets."
    else
        info "The new container keeps the volume. It runs the new migrations first."
    fi
    local deadline=$((SECONDS + MOTHTRAP_WAIT_SECONDS))
    while [ "$SECONDS" -lt "$deadline" ]; do
        if [ "$(docker inspect -f '{{.State.Running}}' "$MOTHTRAP_CONTAINER" 2>/dev/null)" != "true" ]; then
            docker logs --tail 40 "$MOTHTRAP_CONTAINER" 2>&1 | hide_token >>"$MOTHTRAP_LOG_FILE" || true
            die "The container stopped." "Read the log of the container: docker logs $MOTHTRAP_CONTAINER"
        fi
        if docker exec "$MOTHTRAP_CONTAINER" curl -fsS -o /dev/null http://127.0.0.1:8080/up >/dev/null 2>&1; then
            step_done "The app answers"
            return
        fi
        sleep 1
    done

    docker logs --tail 40 "$MOTHTRAP_CONTAINER" 2>&1 | hide_token >>"$MOTHTRAP_LOG_FILE" || true
    die "The app did not answer in $MOTHTRAP_WAIT_SECONDS seconds." "Read the log of the container: docker logs $MOTHTRAP_CONTAINER"
}

read_setup_url() {
    step "Read the setup URL"

    if [ "$DRY_RUN" = true ]; then
        printf '      %s$ docker exec %s mothtrap setup-url%s\n' "$DIM" "$MOTHTRAP_CONTAINER" "$RESET"
        SETUP_URL="$APP_URL/setup?token=<token>"
        step_done "Skipped in a dry run"
        return
    fi

    local output
    # The setup URL goes to the terminal only, never to the log.
    output="$(docker exec "$MOTHTRAP_CONTAINER" mothtrap setup-url --no-interaction 2>/dev/null || true)"
    SETUP_URL="$(printf '%s\n' "$output" | grep -Eo 'https?://[^[:space:]"]+/setup\?token=[A-Za-z0-9]+' | head -n 1 || true)"

    if [ -n "$SETUP_URL" ]; then
        # The app builds the URL from its own APP_URL. Show the URL that the
        # operator can open from the browser.
        SETUP_URL="$APP_URL/setup?${SETUP_URL#*\?}"
        step_done "Found"
    else
        step_done "An owner account exists"
    fi
}

# Prints the config of the web server. The README has the same text for
# errors.example.com and port 8080, and tests/install_docs.rs compares them.
proxy_config() {
    local port="$MOTHTRAP_HTTP_PORT" domain="$DOMAIN"
    case "$PROXY" in
        nginx)
            cat <<EOF
# Mothtrap behind nginx. The README of Mothtrap has the install steps.
# The links of these pages hold a secret, so the access log does not get them.
map \$uri \$mothtrap_log {
    default 1;
    ~^/(setup|invitations/|reset-password/|login/link/|auth/oidc/callback|integrations/github/) 0;
}
# The combined format without the Referer. The Referer of an asset is the link of its page.
log_format mothtrap '\$remote_addr - \$remote_user [\$time_local] "\$request" '
                    '\$status \$body_bytes_sent "-" "\$http_user_agent"';

server {
    listen 80;
    listen [::]:80;
    server_name $domain;
    access_log /var/log/nginx/access.log mothtrap if=\$mothtrap_log;

    # The source map upload of Mothtrap accepts up to 50 MiB.
    client_max_body_size 50m;

    location / {
        proxy_pass http://127.0.0.1:$port;
        proxy_http_version 1.1;
        proxy_set_header Host \$host;
        proxy_set_header X-Forwarded-For \$proxy_add_x_forwarded_for;
        proxy_set_header X-Forwarded-Proto \$scheme;
        proxy_set_header X-Real-IP \$remote_addr;
        proxy_read_timeout 300s;
        proxy_send_timeout 300s;
    }
}
EOF
            ;;
        apache)
            cat <<EOF
# Mothtrap behind Apache. The README of Mothtrap has the install steps.
# The config needs the modules proxy, proxy_http, headers and alias.
<VirtualHost *:80>
    ServerName $domain
    # Some links of Mothtrap hold a secret, so this site writes no access log.
    CustomLog /dev/null common

    ProxyPreserveHost On
    ProxyRequests Off
    ProxyTimeout 300
    # A project path and a release version can have an encoded slash (%2F).
    # By default, Apache answers 404 for %2F. NoDecode accepts %2F and keeps
    # it encoded. nocanon sends the raw path to the app, as nginx and Caddy
    # do. The app parses and checks its own path.
    AllowEncodedSlashes NoDecode
    # certbot --apache answers its challenge from a file on this server.
    ProxyPass /.well-known/acme-challenge/ !
    ProxyPass / http://127.0.0.1:$port/ nocanon
    ProxyPassReverse / http://127.0.0.1:$port/
    RequestHeader set X-Forwarded-Proto expr=%{REQUEST_SCHEME}

    # The source map upload of Mothtrap accepts up to 50 MiB. Apache sends
    # the body to the app before LimitRequestBody stops it, so the If block
    # answers 413 for a larger Content-Length.
    LimitRequestBody 52428800
    <If "%{HTTP:Content-Length} -gt 52428800">
        Redirect 413
    </If>
</VirtualHost>
EOF
            ;;
        caddy)
            cat <<EOF
# Mothtrap behind Caddy. The README of Mothtrap has the install steps.
# Caddy gets the TLS certificate of the domain.
$domain {
    reverse_proxy 127.0.0.1:$port
}
EOF
            ;;
    esac
}

# Prints the commands that install the config of the web server. They add one
# site and change no other site.
proxy_commands() {
    local file label
    # The path is quoted, so a folder with a space works.
    file="$(printf '%q' "$PROXY_FILE")"
    label="$(server_label "$PROXY")"
    printf 'Install the %s config. It adds one site and changes no other site.\n' "$label"
    case "$PROXY" in
        nginx)
            cat <<EOF
On Debian and Ubuntu:
  sudo install -m 644 $file /etc/nginx/sites-available/mothtrap.conf
  sudo ln -sf /etc/nginx/sites-available/mothtrap.conf /etc/nginx/sites-enabled/mothtrap.conf
On RHEL, Rocky Linux, AlmaLinux and Fedora:
  sudo install -m 644 $file /etc/nginx/conf.d/mothtrap.conf
  sudo setsebool -P httpd_can_network_connect 1
Then test the config, reload nginx and get the TLS certificate:
  sudo nginx -t
  sudo systemctl reload nginx
  sudo certbot --nginx -d $DOMAIN
EOF
            ;;
        apache)
            cat <<EOF
On Debian and Ubuntu:
  sudo install -m 644 $file /etc/apache2/sites-available/mothtrap.conf
  sudo a2enmod proxy proxy_http headers
  sudo a2ensite mothtrap
  sudo apache2ctl configtest
  sudo systemctl restart apache2
On RHEL, Rocky Linux, AlmaLinux and Fedora:
  sudo install -m 644 $file /etc/httpd/conf.d/mothtrap.conf
  sudo setsebool -P httpd_can_network_connect 1
  sudo apachectl configtest
  sudo systemctl reload httpd
Then get the TLS certificate:
  sudo certbot --apache -d $DOMAIN
EOF
            ;;
        caddy)
            cat <<EOF
  sudo mkdir -p /etc/caddy/sites
  sudo install -m 644 $file /etc/caddy/sites/mothtrap.caddy
  grep -qxF 'import /etc/caddy/sites/*.caddy' /etc/caddy/Caddyfile || printf '\nimport /etc/caddy/sites/*.caddy\n' | sudo tee -a /etc/caddy/Caddyfile
  sudo caddy validate --config /etc/caddy/Caddyfile --adapter caddyfile
  sudo systemctl reload caddy
Caddy gets the TLS certificate on the first request.
EOF
            ;;
    esac
    cat <<EOF
Then check the proxy:
  docker exec $MOTHTRAP_CONTAINER mothtrap doctor
EOF
}

# Selects the file of the config: ./mothtrap-<server>.conf, or the same name
# in the home folder when the current folder is not writable. The check runs
# before the script changes anything.
choose_proxy_file() {
    local name="mothtrap-$PROXY.conf" dir
    for dir in "$PWD" "${HOME:-}"; do
        if [ -n "$dir" ] && [ -d "$dir" ] && [ -w "$dir" ]; then
            PROXY_FILE="$dir/$name"
            break
        fi
    done
    if [ -z "$PROXY_FILE" ]; then
        PROXY_FILE="$PWD/$name"
        check_failed "The script cannot write the $(server_label "$PROXY") config to $PWD or to ${HOME:-the home folder}." "Run the script in a folder that you can write to."
    elif [ -L "$PROXY_FILE" ]; then
        check_failed "The file $PROXY_FILE is a symbolic link." "Remove the link. Then run the script again."
    fi
}

# Writes the config of the web server to PROXY_FILE. A dry run prints it.
write_proxy_config() {
    [ -n "$PROXY" ] || return 0

    printf '\n'
    if [ "$DRY_RUN" = true ]; then
        info "Without --dry-run, the script writes the $(server_label "$PROXY") config to $PROXY_FILE:"
        proxy_config | sed 's/^/        /'
        return
    fi

    if [ -L "$PROXY_FILE" ]; then
        die "The file $PROXY_FILE is a symbolic link." "Remove the link. Then run the script again."
    fi
    proxy_config >"$PROXY_FILE" || die "The script cannot write $PROXY_FILE." "Run the script in a folder that you can write to."
    log "WROTE $PROXY_FILE"
    info "The $(server_label "$PROXY") config is in $PROXY_FILE."
}

summary() {
    local seconds=$((($(now_ms) - INSTALL_STARTED) / 1000))
    local lines=()

    if [ "$DRY_RUN" = true ]; then
        lines+=("Dry run complete. The script changed nothing.")
    else
        lines+=("Mothtrap is ready. Installed in ${seconds}s.")
    fi
    lines+=("")
    lines+=("App:        $APP_URL")
    if [ -n "$SETUP_URL" ]; then
        lines+=("Setup URL:  $SETUP_URL")
    else
        lines+=("Log in:     $APP_URL/login")
    fi
    if [ -n "$PROXY" ]; then
        lines+=("Proxy:      $(server_label "$PROXY") to 127.0.0.1:$MOTHTRAP_HTTP_PORT")
        lines+=("Config:     $PROXY_FILE")
        lines+=("")
        lines+=("Install the $(server_label "$PROXY") config with the commands below.")
    fi
    lines+=("")
    lines+=("Back up the /data volume (\"$MOTHTRAP_VOLUME\").")
    lines+=("It holds the database, the event spool and APP_KEY.")
    lines+=("APP_KEY encrypts the notification settings.")
    lines+=("")
    if [ -n "$SETUP_URL" ]; then
        lines+=("Next: open the setup URL and create the owner account.")
        lines+=("Then the app shows the keys of the first project.")
    else
        lines+=("An owner account exists. Log in with it.")
    fi
    if [ "$DOMAIN" != "localhost" ]; then
        lines+=("")
        lines+=("DNS: point $DOMAIN to this server.")
    else
        lines+=("")
        lines+=("The app listens on 127.0.0.1 only. From another computer, use")
        lines+=("a domain, or an SSH tunnel: ssh -L $MOTHTRAP_HTTP_PORT:127.0.0.1:$MOTHTRAP_HTTP_PORT <server>")
    fi
    lines+=("")
    lines+=("Connect an AI agent:")
    lines+=("  docker exec $MOTHTRAP_CONTAINER mothtrap mcp:connect --client=claude")

    local width=0 line
    for line in "${lines[@]}"; do
        if [ "${#line}" -gt "$width" ]; then
            width=${#line}
        fi
    done

    local border
    border="$(printf '%*s' $((width + 4)) '' | sed 's/ /─/g')"
    printf '\n┌%s┐\n' "$border"
    for line in "${lines[@]}"; do
        printf '│  %-*s  │\n' "$width" "$line"
    done
    printf '└%s┘\n' "$border"
    if [ -n "$PROXY" ]; then
        printf '\n'
        proxy_commands
        printf '\n'
    fi
    printf '%sInstall log: %s%s\n\n' "$DIM" "$MOTHTRAP_LOG_FILE" "$RESET"
}

main() {
    # File descriptor 3 is the terminal. probe prints to it, also when the
    # caller captures the output of the command.
    exec 3>&1
    parse_args "$@"
    open_log
    INSTALL_STARTED=$(now_ms)
    log "START mothtrap install, dry run: $DRY_RUN"

    printf '%sMothtrap installer%s\n' "$BOLD" "$RESET"
    if [ "$DRY_RUN" = true ]; then
        printf '%sDry run: the script prints the commands and changes nothing.%s\n' "$YELLOW" "$RESET"
    fi

    local name
    for name in ${OLD_NAMES[@]+"${OLD_NAMES[@]}"}; do
        warn "$name is an old name. Use MOTHTRAP_${name#RUSTYBAR_}. The old names work until v1.0.0."
    done

    ask_domain
    log "DOMAIN $DOMAIN"
    if [ -n "$PROXY" ] && [ "$DOMAIN" = "localhost" ]; then
        die "The option --proxy needs a domain." "Add --domain=errors.example.com, or set APP_DOMAIN."
    fi

    check_system
    check_ports
    pull_image
    start_container
    wait_until_ready
    read_setup_url
    write_proxy_config
    summary
    log "DONE"
}

main "$@"
