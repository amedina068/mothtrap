#!/usr/bin/env bash
# Remove a rustybar instance of the QA persona council and its data.
#
# Usage:
#   qa/down.sh <name>    Removes the container <name> and the volume <name>-data.
#   qa/down.sh --all     Removes every container and volume with the label qa.council=1.
#
# The script touches only council instances. It refuses a container that
# does not have the label qa.council=1.
set -uo pipefail

log() { printf '[qa-down] %s\n' "$*" >&2; }

remove_one() {
    local name="$1"
    local volume="${name}-data"

    if docker container inspect "$name" >/dev/null 2>&1; then
        if [[ "$(docker inspect -f '{{ index .Config.Labels "qa.council" }}' "$name")" != "1" ]]; then
            log "SKIP: the container $name is not a council instance."
            return 1
        fi
        volume="$(docker inspect -f '{{ index .Config.Labels "qa.volume" }}' "$name")"
        docker rm -f "$name" >/dev/null && log "Removed the container $name."
    else
        log "No container with the name $name."
    fi

    if docker volume inspect "$volume" >/dev/null 2>&1; then
        if [[ "$(docker volume inspect -f '{{ index .Labels "qa.council" }}' "$volume")" != "1" ]]; then
            log "SKIP: the volume $volume is not a council volume."
            return 1
        fi
        docker volume rm "$volume" >/dev/null && log "Removed the volume $volume."
    fi
    return 0
}

if [[ $# -ne 1 ]]; then
    echo "Usage: qa/down.sh <name> | --all" >&2
    exit 2
fi

if [[ "$1" == "--all" ]]; then
    status=0
    for name in $(docker ps -a --filter label=qa.council=1 --format '{{.Names}}'); do
        remove_one "$name" || status=1
    done
    for volume in $(docker volume ls -q --filter label=qa.council=1); do
        docker volume rm "$volume" >/dev/null && log "Removed the volume $volume."
    done
    exit "$status"
fi

remove_one "$1"
