#!/usr/bin/env python3
"""The load test of the ingest.

Image mode: the script starts the Mothtrap image with 2 CPUs and 1 GiB of
memory, on SQLite or on Postgres 17. Then it sends a batch of the ingest
protocol v1 with one Laravel event from tests/fixtures through NGINX at
increasing rates, with oha in a container. The batch goes to
/api/ingest/v1/batch with the server key KEY in the Authorization header.

Native mode: the script sends the same batch to a server that already
runs on this host, for example `taskset -c 0,1 target/release/mothtrap`.
The caller seeds project 1 with the server key KEY and turns the default
rate limit off (MOTHTRAP_DEFAULT_RATE_LIMIT=0). The database keeps only the
digest of a server key: `key_digest(KEY)` in this script gives it. The key
row has kind 'rustybar' and scope 'server'. oha runs in a container on the
host network.

For each rate, it reports the accepted requests each second, the p99
latency of the route, the processed events each second (until the spool is
empty), and the most memory of the container or of the process.

Usage:
  load-test.py <image> <sqlite|pgsql> [seconds for each rate]
  load-test.py --native <base url> <server pid> [seconds for each rate]

The base URL serves /api/ingest/v1/batch and /healthz, for example
http://127.0.0.1:8000. The script needs docker. In image mode, it removes
its containers, volume and network at the end.
"""

import base64
import hashlib
import json
import os
import subprocess
import sys
import tempfile
import threading
import time

NATIVE = sys.argv[1] == "--native"
IMAGE = None if NATIVE else sys.argv[1]
DRIVER = "native" if NATIVE else sys.argv[2]
BASE_URL = sys.argv[2].rstrip("/") if NATIVE else None
PID = int(sys.argv[3]) if NATIVE else None
SECONDS = int(sys.argv[4 if NATIVE else 3]) if len(sys.argv) > (4 if NATIVE else 3) else 30
# 0 means no rate limit in oha. LOAD_TEST_RATES changes the list, for example "250,1000,0".
RATES = [int(rate) for rate in os.environ.get("LOAD_TEST_RATES", "250,500,1000,2000,4000,0").split(",")]
OHA = "ghcr.io/hatoo/oha:1.17.0"
NET = "mothtrap-ingest-load"
APP = "mothtrap-ingest-load-app"
PG = "mothtrap-ingest-load-pg"
# A server key of the protocol v1. It is a test value for the load test only.
KEY = "mts_5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c"
ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")


def key_digest(key):
    """The stored value of a server key, as actions::project_keys::digest makes it: the
    prefix, the last 4 characters, ":sha256:" and the base64url SHA-256 of the key."""
    hashed = base64.urlsafe_b64encode(hashlib.sha256(key.encode()).digest()).rstrip(b"=").decode()
    return f"{key[:4]}{key[-4:]}:sha256:{hashed}"


def sh(*args, check=True):
    result = subprocess.run(args, capture_output=True, text=True)
    if check and result.returncode != 0:
        raise SystemExit(f"{' '.join(args[:4])} failed: {result.stderr.strip()[:500]}")
    return result.stdout.strip()


def cleanup():
    for name in (APP, PG):
        sh("docker", "rm", "-f", name, check=False)
    sh("docker", "volume", "rm", APP, check=False)
    sh("docker", "network", "rm", NET, check=False)


def health():
    if NATIVE:
        out = sh("curl", "-s", f"{BASE_URL}/healthz")
    else:
        out = sh("docker", "exec", APP, "curl", "-s", "http://127.0.0.1:8080/healthz")
    return json.loads(out)["ingest"]


def sql(statement):
    if DRIVER == "sqlite":
        sh("docker", "exec", APP, "sqlite3", "/data/database.sqlite", statement)
    else:
        sh("docker", "exec", PG, "psql", "-U", "postgres", "-d", "mothtrap", "-c", statement)


def memory_mib():
    if NATIVE:
        with open(f"/proc/{PID}/status") as f:
            for line in f:
                if line.startswith("VmRSS:"):
                    return int(line.split()[1]) / 1024
        return 0.0
    usage = sh("docker", "stats", "--no-stream", "--format", "{{.MemUsage}}", APP)
    value = usage.split("/")[0].strip()
    units = {"KiB": 1 / 1024, "MiB": 1, "GiB": 1024}
    return float(value[:-3]) * units.get(value[-3:], 1)


def ready(args):
    return subprocess.run(args, capture_output=True).returncode == 0


def start():
    sh("docker", "network", "create", NET)
    env = []
    if DRIVER == "pgsql":
        sh("docker", "run", "-d", "--name", PG, "--network", NET, "--cpus", "2",
           "--memory", "1g", "-e", "POSTGRES_PASSWORD=load", "-e", "POSTGRES_DB=mothtrap",
           "postgres:17-alpine")
        for _ in range(60):
            if ready(["docker", "exec", PG, "pg_isready", "-U", "postgres"]):
                break
            time.sleep(1)
        time.sleep(3)
        env = ["-e", "DB_CONNECTION=pgsql", "-e", f"DB_HOST={PG}", "-e", "DB_PORT=5432",
               "-e", "DB_DATABASE=mothtrap", "-e", "DB_USERNAME=postgres",
               "-e", "DB_PASSWORD=load"]
    # One project sends all the load, so the default rate limit is off.
    env += ["-e", "MOTHTRAP_DEFAULT_RATE_LIMIT=0"]
    sh("docker", "run", "-d", "--name", APP, "--network", NET, "--cpus", "2",
       "--memory", "1g", "-v", f"{APP}:/data", *env, IMAGE)
    for _ in range(300):
        if ready(["docker", "exec", APP, "curl", "-fs", "-o", "/dev/null",
                  "http://127.0.0.1:8080/up"]):
            break
        time.sleep(1)
    else:
        print(sh("docker", "logs", APP, check=False))
        raise SystemExit("The image did not start.")

    now = "2026-12-11 09:00:00"
    sql("INSERT INTO organizations (id, name, slug, created_at, updated_at) "
        f"VALUES (900, 'Example', 'load', '{now}', '{now}')")
    sql("INSERT INTO projects (id, organization_id, name, slug, created_at, updated_at) "
        f"VALUES (1, 900, 'Shop', 'shop', '{now}', '{now}')")
    sql("INSERT INTO project_keys (project_id, name, kind, public_key, scope, is_active, created_at, "
        f"updated_at) VALUES (1, 'Server', 'rustybar', '{key_digest(KEY)}', 'server', '1', '{now}', '{now}')")
    # The ingest checks the keys every 5 seconds.
    time.sleep(7)


def body_file():
    """The Laravel batch of the fixtures, with no item id and no times, so each
    request is a new event with the time of the server."""
    path = os.path.join(ROOT, "tests/fixtures/raw/rustybar-laravel-request.json")
    with open(path) as f:
        batch = json.load(f)
    batch.pop("sent_at", None)
    for item in batch["items"]:
        item.pop("id", None)
        item["data"].pop("timestamp", None)
    body = json.dumps(batch, separators=(",", ":")).encode()
    work = tempfile.mkdtemp(dir=os.environ.get("LOAD_TEST_DIR"))
    with open(os.path.join(work, "batch.json"), "wb") as f:
        f.write(body)
    # oha runs as another user in its container.
    os.chmod(work, 0o755)
    os.chmod(os.path.join(work, "batch.json"), 0o644)
    return work, len(body)


def run_rate(rate, work):
    start_total = health()["totals"]["processed"]
    peak = {"memory": 0.0, "pending": 0}
    running = [True]

    def sample():
        while running[0]:
            try:
                peak["memory"] = max(peak["memory"], memory_mib())
                peak["pending"] = max(peak["pending"], health()["spool"]["pending_events"])
            except (ValueError, KeyError, SystemExit):
                pass
            time.sleep(1)

    sampler = threading.Thread(target=sample)
    sampler.start()
    started = time.time()
    # In native mode, oha runs on other CPUs than the server (LOAD_TEST_OHA_CPUS).
    placement = ["--network", "host", "--cpuset-cpus", os.environ.get("LOAD_TEST_OHA_CPUS", "4-7")] if NATIVE else ["--network", NET]
    args = ["docker", "run", "--rm", *placement, "-v", f"{work}:/work:ro", OHA,
            "-z", f"{SECONDS}s", "-c", "64", "--no-tui", "--output-format", "json",
            "-m", "POST", "-T", "application/json", "-H", f"Authorization: Bearer {KEY}",
            "-D", "/work/batch.json"]
    if rate:
        args += ["-q", str(rate), "--latency-correction"]
    target = BASE_URL if NATIVE else f"http://{APP}:8080"
    args.append(f"{target}/api/ingest/v1/batch")
    report = json.loads(sh(*args))
    sent_end = time.time()
    while health()["spool"]["pending_events"] > 0 and time.time() - sent_end < 900:
        time.sleep(0.5)
    drained = time.time()
    running[0] = False
    sampler.join()

    processed = health()["totals"]["processed"] - start_total
    codes = report.get("statusCodeDistribution", {})
    # The v1 route answers 202 for an accepted batch.
    ok = int(codes.get("202", 0))
    return {
        "rate": rate or "max",
        "accepted_per_s": round(ok / SECONDS),
        "other_codes": {k: v for k, v in codes.items() if k != "202"},
        "p50_ms": round(report["latencyPercentiles"]["p50"] * 1000, 1),
        "p99_ms": round(report["latencyPercentiles"]["p99"] * 1000, 1),
        "processed_per_s": round(processed / (drained - started)),
        "drain_s": round(drained - sent_end, 1),
        "peak_pending": peak["pending"],
        "peak_memory_mib": round(peak["memory"]),
    }


def main():
    if not NATIVE:
        cleanup()
        start()
    work, size = body_file()
    print(f"{DRIVER}: the body is {size} bytes. Each rate runs for {SECONDS} s.", flush=True)
    rows = []
    for rate in RATES:
        rows.append(run_rate(rate, work))
        print(json.dumps(rows[-1]), flush=True)
    print(f"Total processed: {health()['totals']['processed']}")


try:
    main()
finally:
    if not NATIVE:
        cleanup()
