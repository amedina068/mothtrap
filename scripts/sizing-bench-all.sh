#!/usr/bin/env bash
# Runs all the cases of the sizing benchmark for the sizes of docs/benchmarks.md.
#
# Usage: IMAGE=<image> scripts/sizing-bench-all.sh [config ...]
# Configs: sqlite-1 sqlite-2 sqlite-4 pgsql-2 pgsql-4 (default: all of them).
#
# Each config first runs the max case. The other cases use the measured
# maximum: dashboard, restart and soak run at 50 % of it, and disk at 80 %.
# The results are JSON files in target/sizing/results (or $OUT).
# CASES gives the cases after max, for example CASES="steady burst".
# The CPU lists fit a host with 6 cores and 12 threads (CPU n and n+6 are one
# core). Change them for another host.
set -euo pipefail
cd "$(dirname "$0")/.."
OUT=${OUT:-target/sizing/results}
IMAGE=${IMAGE:-mothtrap:local}
CASES=${CASES:-steady burst dashboard restart soak disk}
# Before each case, wait until the 1-minute load of the host is below QUIET_LOAD,
# for QUIET_WAIT seconds at most. Other work on the host changes the results.
QUIET_LOAD=${QUIET_LOAD:-6}
QUIET_WAIT=${QUIET_WAIT:-900}
mkdir -p "$OUT"

wait_quiet() {
    local waited=0
    until awk -v max="$QUIET_LOAD" '{ exit !($1 < max) }' /proc/loadavg || [ "$waited" -ge "$QUIET_WAIT" ]; do
        sleep 10
        waited=$((waited + 10))
    done
    echo "$(date +%H:%M:%S) load $(cut -d' ' -f1-3 /proc/loadavg) after ${waited}s"
}

run_config() {
    local name=$1 cpus=$2 memory=$3 db=$4 app_set=$5 pg_set=$6 load_set=$7
    bench() {
        local case=$1
        shift
        wait_quiet
        echo "$(date +%H:%M:%S) $name $case $*"
        taskset -c "$load_set" python3 scripts/sizing-bench.py run --cpus "$cpus" --memory "$memory" \
            --db "$db" --app-cpuset "$app_set" --pg-cpuset "$pg_set" --case "$case" \
            --image "$IMAGE" --out "$OUT/$name-$case.json" "$@"
    }
    bench max
    # The sustained maximum: the median of the lower of the accepted and the written events each second.
    local max
    max=$(python3 -c 'import json, statistics, sys
runs = json.load(open(sys.argv[1]))["result"]["runs"]
print(round(statistics.median(min(r["accepted_per_s"], r["written_per_s_in_window"]) for r in runs)))' \
        "$OUT/$name-max.json")
    echo "$name: sustained max $max events/s"
    local case
    for case in $CASES; do
        case $case in
            steady | burst) bench "$case" ;;
            dashboard | restart | soak) bench "$case" --rate $((max / 2)) ;;
            disk) bench disk --rate $((max * 8 / 10)) ;;
            *) echo "Unknown case: $case" >&2; exit 2 ;;
        esac
    done
}

configs=("$@")
[ ${#configs[@]} -eq 0 ] && configs=(sqlite-1 sqlite-2 sqlite-4 pgsql-2 pgsql-4)
for config in "${configs[@]}"; do
    case $config in
        sqlite-1) run_config sqlite-1 1 1g sqlite 0 - 4,5,10,11 ;;
        sqlite-2) run_config sqlite-2 2 2g sqlite 0,1 - 4,5,10,11 ;;
        sqlite-4) run_config sqlite-4 4 4g sqlite 0-3 - 4,5,10,11 ;;
        pgsql-2) run_config pgsql-2 2 2g pgsql 0,1 2,3 4,5,10,11 ;;
        pgsql-4) run_config pgsql-4 4 4g pgsql 0-3 4,5,10,11 6-9 ;;
        *) echo "Unknown config: $config" >&2; exit 2 ;;
    esac
done
