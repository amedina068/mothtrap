#!/usr/bin/env python3
"""Prints the Markdown tables of docs/benchmarks.md from the result files of
scripts/sizing-bench-all.sh.

Usage: sizing-report.py [results folder]   (default: target/sizing/results)
"""

import json
import os
import statistics
import sys

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
FOLDER = sys.argv[1] if len(sys.argv) > 1 else os.path.join(ROOT, "target", "sizing", "results")
CONFIGS = ["sqlite-1", "sqlite-2", "sqlite-4", "pgsql-2", "pgsql-4"]
NAMES = {
    "sqlite-1": "1 vCPU, 1 GB, SQLite",
    "sqlite-2": "2 vCPU, 2 GB, SQLite",
    "sqlite-4": "4 vCPU, 4 GB, SQLite",
    "pgsql-2": "2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB)",
    "pgsql-4": "4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB)",
}


def load(config, case):
    path = os.path.join(FOLDER, f"{config}-{case}.json")
    if not os.path.exists(path):
        return None
    with open(path) as f:
        return json.load(f)


def num(value, digits=0):
    if value is None:
        return "-"
    if isinstance(value, str):
        return value
    return f"{value:,.{digits}f}"


def mib(value):
    return f"{value / 2**20:,.0f} MiB"


def table(header, rows):
    out = ["| " + " | ".join(header) + " |", "|" + "|".join("---" for _ in header) + "|"]
    out += ["| " + " | ".join(str(c) for c in row) + " |" for row in rows]
    return "\n".join(out)


def sustained(run):
    return min(run["accepted_per_s"], run["written_per_s_in_window"])


def median_run(data):
    runs = sorted(data["result"]["runs"], key=sustained)
    return runs[len(runs) // 2]


def rate_row(r, pg):
    row = [r["rate"] if r["rate"] == "max" else int(r["rate"]), num(r["accepted_per_s"]),
           num(r["written_per_s_in_window"]), num(r["p50_ms"]), num(r["p95_ms"]), num(r["p99_ms"]),
           num(r["status_429"]), num(r["status_5xx"] + r["errors"]), num(r["spool_pending_at_end"]),
           num(r["drain_s"], 1), f"{r['app']['mem_peak_mib']} MiB", f"{r['app']['cpu_avg_pct']} %"]
    if pg:
        row += [f"{r['pg']['mem_peak_mib']} MiB", f"{r['pg']['cpu_avg_pct']} %"]
    return row + [num(r["host_load1_max"], 1)]


def steady():
    for config in CONFIGS:
        data, top = load(config, "steady"), load(config, "max")
        if not data:
            continue
        pg = config.startswith("pgsql")
        header = ["Rate", "Accepted/s", "Written/s", "p50 ms", "p95 ms", "p99 ms", "429", "5xx and errors",
                  "Spool at end", "Empty after s", "App memory", "App CPU"]
        if pg:
            header += ["Postgres memory", "Postgres CPU"]
        header += ["Host load"]
        rows = [rate_row(r, pg) for r in data["result"]]
        if top:
            rows.append(rate_row(median_run(top), pg))
        print(f"#### {NAMES[config]}\n")
        print(table(header, rows))
        print()


def maxima():
    rows = []
    for config in CONFIGS:
        data = load(config, "max")
        if not data:
            continue
        runs = data["result"]["runs"]
        values = [sustained(r) for r in runs]
        rows.append([NAMES[config], " / ".join(num(r["accepted_per_s"]) for r in runs),
                     " / ".join(num(r["written_per_s_in_window"]) for r in runs),
                     num(statistics.median(values)), " / ".join(num(r["status_429"]) for r in runs),
                     num(max(r["app"]["mem_peak_mib"] for r in runs)) + " MiB",
                     num(data["host_load1_max"], 1)])
    print(table(["Size", "Accepted/s (3 runs)", "Written/s (3 runs)", "Sustained max (median)", "429 (3 runs)",
                 "Peak app memory", "Host load"], rows))
    print()


def burst():
    rows = []
    for config in CONFIGS:
        data = load(config, "burst")
        if not data:
            continue
        r = data["result"]
        rows.append([NAMES[config], num(r["accepted"]), num(r["status_429"]), num(r["p99_ms"]),
                     num(r["pending_peak"]), num(r["spool_pending_at_end"]), num(r["drain_s"], 1),
                     num(r["seconds"] + (r["drain_s"] or 0), 1)])
    print(table(["Size", "Accepted", "429", "p99 ms", "Peak spool", "Spool at end", "Empty after s",
                 "All written after s"], rows))
    print()


def dashboard():
    rows = []
    for config in CONFIGS:
        data = load(config, "dashboard")
        if not data:
            continue
        r = data["result"]
        cells = []
        bad = 0
        for name in ("issue_list", "issue_page", "api_issue_list", "mcp_list_issues"):
            cells.append(f"{num(r[name]['p50_ms'])} / {num(r[name]['p95_ms'])}")
            bad += sum(v for k, v in r[name]["codes"].items() if k != "200")
        rows.append([NAMES[config], num(data["rate"]), *cells, bad, num(r["load"]["status_5xx"])])
    print(table(["Size", "Events/s", "Issue list", "Issue page", "REST issue list", "MCP list-issues",
                 "Not 200", "Ingest 5xx"], rows))
    print()


def parts(size, db):
    """The bytes of the database file, of the WAL and of all the database files."""
    files = size["files"]
    if db == "sqlite":
        main = files.get("/data/database.sqlite", 0)
        wal = files.get("/data/database.sqlite-wal", 0)
        return main, wal, main + wal + files.get("/data/database.sqlite-shm", 0)
    return files["database"], files["wal_dir"], files["pgdata_dir"]


def disk():
    rows = []
    for config in CONFIGS:
        data = load(config, "disk")
        if not data:
            continue
        r, db = data["result"], data["db"]
        events = r["full_counts"]["events"]
        per_event = (parts(r["full"], db)[0] - parts(r["empty"], db)[0]) / events
        before = r.get("before_prune")
        rows.append([NAMES[config], num(events), mib(parts(r["full"], db)[0]), mib(parts(r["full"], db)[1]),
                     num(per_event), num(r["full_counts"]["json_bytes"] / events),
                     num(r["full_counts"]["gzip_bytes"] / events), f"{per_event * 1e6 / 2**30:,.1f} GiB",
                     mib(parts(before, db)[0]) if before else "-", num(r["prune_seconds"], 1),
                     mib(parts(r["after_prune"], db)[0]),
                     # An old result has no measure between the UPDATE that ages the events and the prune.
                     mib(parts(r["after_prune"], db)[1]) + ("" if before else " (with the UPDATE)"),
                     mib(parts(r["after_refill"], db)[0]), mib(parts(r["after_refill"], db)[2])])
    print(table(["Size", "Events", "Database", "WAL", "Bytes/event", "JSON bytes/event", "gzip bytes/event",
                 "1 M events", "Database before prune", "Prune s", "Database after prune", "WAL after prune",
                 "Database after 50,000 more", "All files after 50,000 more"], rows))
    print()


def soak():
    rows = []
    for config in CONFIGS:
        data = load(config, "soak")
        if not data:
            continue
        series = data["result"]["memory_mib_series"]

        def at(second):
            return min(series, key=lambda s: abs(s[0] - second))[1]

        late = [s for s in series if s[0] >= 120]
        slope = 0.0
        if len(late) > 2:
            slope = statistics.linear_regression([s[0] / 60 for s in late], [s[1] for s in late]).slope
        load_row = data["result"]["load"]
        rows.append([NAMES[config], num(data["rate"]), num(load_row["written"]), num(at(60)), num(at(300)),
                     num(at(600)), num(at(900)), num(max(s[1] for s in series)), f"{slope:+.2f}",
                     num(load_row["status_5xx"] + load_row["errors"])])
    print(table(["Size", "Events/s", "Events", "MiB at 1 min", "5 min", "10 min", "15 min", "Peak MiB",
                 "MiB/min after 2 min", "5xx and errors"], rows))
    print()


def restart():
    rows = []
    for config in CONFIGS:
        data = load(config, "restart")
        if not data:
            continue
        r = data["result"]
        window = r["failed_requests_window_s"]
        rows.append([NAMES[config], num(data["rate"]), num(r["acked"]), num(r["stored"]), r["acked_missing"],
                     num(r["load"]["errors"]), num(r["load"]["status_5xx"]),
                     f"{window[0]} to {window[1]}" if window else "-", num(r["restart"]["up_after_s"], 1)])
    print(table(["Size", "Events/s", "2xx answers", "Stored", "2xx lost", "Connection errors", "5xx",
                 "Failed requests, s after restart", "Up after s"], rows))
    print()


for title, fn in [("Steady rates", steady), ("Maximum", maxima), ("Burst", burst), ("Dashboard", dashboard),
                  ("Disk", disk), ("Memory over 15 minutes", soak), ("Restart", restart)]:
    print(f"### {title}\n")
    fn()
