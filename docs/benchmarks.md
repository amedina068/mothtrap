# Sizing benchmarks

This file gives the method, the commands and the raw results of the load tests behind the server sizes in [INSTALL.md](../INSTALL.md#server-size). Run the same commands again to check the numbers on your own hardware.

All the runs in this file sent Sentry and Rollbar payloads to the routes of v0.8.0 and older. v0.9.0 removed these routes, so the scripts of this file do not work against a v0.9.0 image. The numbers stay as a record of the older images. This file has no run with batches of the ingest protocol v1 yet.

## Summary

- One instance writes about 750 to 800 events each second on SQLite, and about 700 on Postgres. More vCPUs do not increase this limit. One worker writes the events, one batch in each transaction.
- The writer fails first, not the memory and not the disk. At the limit on SQLite, the app uses about one CPU, also with 2 or 4 vCPUs. On Postgres, the app used 74 % of one CPU and Postgres 28 %, so the round trips of the worker set the limit.
- Above the limit, the ingest keeps the events in the spool and writes them later. When the spool share of the project is full, it answers `429` with `Retry-After: 10`.
- No case gave a `5xx`. A `docker restart` during the load lost none of the events with a `2xx` answer.
- The app container used less than 800 MiB in all runs, and less than 700 MiB with the 1 GB limit. In a 45-minute run, the memory followed the spool backlog and went down after it. It did not grow without limit.
- One event used about 2.5 KB of database for these payloads, on SQLite and on Postgres. That is 2.4 GiB for 1 million events.
- Under load, the dashboard pages answered in less than 35 ms (p95). On Postgres, the REST issue list and MCP `list-issues` of v0.3.4 needed about 165 ms (p50). Finding 3 gives the cause.
- Other work on the host lowers the limit a lot. In a first run with a busy host, 1 vCPU wrote only 220 events each second at a planned rate of 250.

## Method

### The host

| Item | Value |
|---|---|
| CPU | Intel Core i7-9750H, 6 cores and 12 threads, 2.6 GHz (4.5 GHz turbo) |
| Memory | 16 GB |
| Disk | NVMe SSD with btrfs on LUKS. `pg_test_fsync` gives about 50 `fdatasync` calls a second (20 ms each). |
| Software | Linux 7.2, Docker 29.9.2 with cgroup v2 |
| Date | 2026-12-15 and 2026-12-16 |

The host is a shared laptop, not a dedicated server. Other work ran during the tests, for example Rust builds. Before each case, the runner waited until the 1-minute load average was below 6, for 15 minutes at most. The tables give the highest 1-minute load average during each run (`Host load`). A load of 12 or more means that the run shared the CPUs with other work.

A cloud SSD or a local NVMe disk without encryption usually does an `fsync` in 1 ms or less. The ingest answers an SDK only after an `fsync` of the spool, so the latency floor on this host is about 20 ms. On a faster disk, expect lower latencies.

### The containers

- The image under test is `ghcr.io/amedina068/rustybar:0.3.4` (`sha256:579a47823af98505379fb674671d1f3212e5398777b9948bd953ce895c9dc8bd`, 157 MB).
- Each run starts a new container on a new volume. The container gets `--cpus=N --cpuset-cpus=<N threads> --memory=M --memory-swap=M`. Thus it has no swap.
- With Postgres, `postgres:17-alpine` (17.12, default settings) runs in its own container. It gets the same CPU and memory limits as the app, on other CPU threads.
- The load generator runs on the host, on other CPU threads than the containers (`taskset`). It sends to the IP address of the container on port 8080. Thus no Caddy and no Docker proxy are in the path.
- The runner creates the owner with `mothtrap install`, and removes the rate limit of the project. A new project has a limit of 1,000 events a minute.

| Size | App CPU threads | Postgres CPU threads | Load generator CPU threads |
|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 0 | - | 4, 5, 10, 11 |
| 2 vCPU, 2 GB, SQLite | 0, 1 | - | 4, 5, 10, 11 |
| 4 vCPU, 4 GB, SQLite | 0 to 3 | - | 4, 5, 10, 11 |
| 2 vCPU, 2 GB, Postgres | 0, 1 | 2, 3 | 4, 5, 10, 11 |
| 4 vCPU, 4 GB, Postgres | 0 to 3 | 4, 5, 10, 11 | 6 to 9 |

On this CPU, thread n and thread n+6 are one core. In the last row, the load generator uses the second thread of the cores of the app.

### The payloads

Each request is one event. The load generator sends the three payloads in turn, one third each. v0.9.0 removed the three routes of this table:

| Payload | Route | Size |
|---|---|---|
| A rollbar-laravel item (`tests/fixtures/raw/rollbar-laravel-critical.json`) | `/api/1/item/` with `X-Rollbar-Access-Token` | 3.6 KB |
| A Sentry browser envelope (`tests/fixtures/raw/sentry-browser-error.envelope`) | `/api/<id>/envelope/?sentry_key=...`, `text/plain` | 2.2 KB |
| A Sentry Python envelope with 70 frames, source context and local variables (`scripts/load/sentry-python-deep.envelope`) | `/api/<id>/envelope/` with `X-Sentry-Auth` | 63 KB |

- The real Sentry Python SDK 2.19.2 made the Python envelope. `scripts/load/make-sentry-python-envelope.py` makes it again.
- Each request has a new event id. Each payload has 20 exception types, so the load makes 60 issues.
- The mean request is 23 KB. Many real events are smaller. Thus the disk numbers are on the safe side.

### The measures

| Measure | Meaning |
|---|---|
| Rate | The planned events each second. The requests leave on a fixed schedule (an open model). `max` is 128 connections that send as fast as the server answers. After a `429`, a connection waits for `Retry-After`, as the SDKs do. |
| Accepted/s | The `2xx` answers each second. |
| Written/s | The events that the worker wrote to the database each second, during the send window (`totals.processed` of `/healthz`). |
| p50, p95, p99 | The latency of the `2xx` answers, from the planned send time. Thus a queue in the client counts too. |
| 429 | The `429` answers. |
| 5xx and errors | The `5xx` answers, plus the connection errors and the timeouts (30 s). |
| Spool at end | The events in the spool that the worker did not write yet, at the end of the send window. |
| Empty after s | The seconds from the end of the send window until the spool is empty. |
| App memory | The peak memory of the app container: the cgroup memory without the inactive file cache, as `docker stats` shows it. It includes the anonymous memory and the active file cache. |
| CPU | The mean CPU use of the container. 100 % is one CPU. |

The `max` case runs 3 times. The tables give the median run. The sustained maximum is the median of the lower value of accepted/s and written/s.

### The cases

| Case | What it does |
|---|---|
| `steady` | 60 s at 10, 50, 100, 250 and 500 events a second. After each rate, the runner waits until the spool is empty. |
| `max` | 60 s with 128 connections, 3 times. |
| `burst` | 5,000 events in 10 s. |
| `dashboard` | 150 s at 50 % of the sustained maximum. After 40 s, the runner requests the issue list, an issue page, the REST issue list and the MCP tool `list-issues`, 50 times each, one request at a time. A page counts the HTML and the Inertia requests of its deferred props. |
| `restart` | 60 s at 50 % of the sustained maximum. After 21.5 s, `docker restart`. Then the runner reads all the event ids in the database, and compares them with the event ids that got a `2xx`. |
| `soak` | 15 minutes at 50 % of the sustained maximum. The runner samples the memory each second. One more run on 1 vCPU took 45 minutes (`--seconds 2700`). |
| `disk` | 200,000 events at 80 % of the sustained maximum. Then the runner gives half of the events a `received_at` from 2026-08-01, and runs `mothtrap events:prune` (the retention job). Then 50,000 more events arrive. |

## Commands

You need Docker, Python 3.11 or later and `taskset`. The scripts install nothing on the host. They remove their containers, volumes and network at the end.

Run all the sizes and cases. The CPU lists in the script fit a host with 6 cores and 12 threads. Change them for another host.

```bash
scripts/sizing-bench-all.sh                       # all sizes, about 5 hours
scripts/sizing-bench-all.sh sqlite-2 pgsql-2      # some sizes
python3 scripts/sizing-report.py                  # the tables of this file
```

Run one case:

```bash
taskset -c 4,5,10,11 python3 scripts/sizing-bench.py run \
  --cpus 2 --memory 2g --db sqlite --app-cpuset 0,1 --case max \
  --out target/sizing/results/sqlite-2-max.json

taskset -c 4,5,10,11 python3 scripts/sizing-bench.py run \
  --cpus 2 --memory 2g --db pgsql --app-cpuset 0,1 --pg-cpuset 2,3 \
  --case soak --rate 400 --out target/sizing/results/pgsql-2-soak.json
```

Make the Python envelope again:

```bash
python3 -m venv target/bench-venv
target/bench-venv/bin/pip install sentry-sdk==2.19.2
target/bench-venv/bin/python scripts/load/make-sentry-python-envelope.py \
  target/bench-gen scripts/load/sentry-python-deep.envelope
```

## Results

The tables come from `python3 scripts/sizing-report.py`. In the size names, "Postgres (+2 vCPU, 2 GB)" means that Postgres had its own 2 vCPU and 2 GB.

### Steady rates

#### 1 vCPU, 1 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 26 | 28 | 0 | 0 | 0 | 0.1 | 116 MiB | 9 % | 1.9 |
| 50 | 50 | 50 | 33 | 65 | 98 | 0 | 0 | 0 | 0.1 | 140 MiB | 28 % | 2.0 |
| 100 | 100 | 100 | 39 | 69 | 108 | 0 | 0 | 0 | 0.1 | 178 MiB | 33 % | 2.4 |
| 250 | 250 | 250 | 35 | 80 | 109 | 0 | 0 | 0 | 0.1 | 170 MiB | 43 % | 2.7 |
| 500 | 499 | 499 | 39 | 92 | 114 | 0 | 0 | 0 | 0.1 | 230 MiB | 62 % | 2.7 |
| max | 804 | 749 | 49 | 85 | 104 | 512 | 0 | 3,300 | 4.2 | 620 MiB | 89 % | 2.5 |

#### 2 vCPU, 2 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 26 | 44 | 0 | 0 | 0 | 0.1 | 125 MiB | 9 % | 2.2 |
| 50 | 50 | 50 | 32 | 67 | 104 | 0 | 0 | 0 | 0.1 | 164 MiB | 29 % | 1.6 |
| 100 | 100 | 100 | 39 | 83 | 125 | 0 | 0 | 0 | 0.1 | 213 MiB | 38 % | 2.4 |
| 250 | 250 | 250 | 34 | 86 | 116 | 0 | 0 | 0 | 0.1 | 198 MiB | 52 % | 2.5 |
| 500 | 499 | 499 | 36 | 90 | 118 | 0 | 0 | 0 | 0.1 | 351 MiB | 73 % | 2.5 |
| max | 883 | 790 | 44 | 73 | 93 | 512 | 0 | 5,579 | 6.8 | 640 MiB | 101 % | 8.9 |

#### 4 vCPU, 4 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 26 | 40 | 0 | 0 | 0 | 0.1 | 119 MiB | 9 % | 1.6 |
| 50 | 50 | 50 | 33 | 67 | 104 | 0 | 0 | 0 | 0.1 | 142 MiB | 33 % | 1.9 |
| 100 | 100 | 100 | 31 | 74 | 111 | 0 | 0 | 0 | 0.1 | 191 MiB | 45 % | 1.9 |
| 250 | 250 | 250 | 35 | 82 | 108 | 0 | 0 | 0 | 0.1 | 211 MiB | 64 % | 3.1 |
| 500 | 499 | 499 | 38 | 123 | 188 | 0 | 0 | 0 | 0.1 | 482 MiB | 81 % | 3.5 |
| max | 915 | 807 | 42 | 78 | 99 | 512 | 0 | 6,501 | 7.9 | 725 MiB | 101 % | 2.5 |

#### 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB)

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Postgres memory | Postgres CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 56 | 71 | 0 | 0 | 0 | 0.1 | 117 MiB | 9 % | 45 MiB | 5 % | 1.8 |
| 50 | 50 | 50 | 71 | 116 | 130 | 0 | 0 | 0 | 0.1 | 133 MiB | 24 % | 52 MiB | 11 % | 2.4 |
| 100 | 100 | 100 | 63 | 109 | 127 | 0 | 0 | 0 | 0.1 | 158 MiB | 34 % | 67 MiB | 11 % | 2.9 |
| 250 | 249 | 249 | 56 | 106 | 139 | 0 | 0 | 0 | 0.1 | 168 MiB | 48 % | 102 MiB | 12 % | 2.9 |
| 500 | 498 | 498 | 40 | 98 | 119 | 0 | 0 | 16 | 0.1 | 251 MiB | 64 % | 168 MiB | 20 % | 2.9 |
| max | 806 | 691 | 44 | 92 | 121 | 512 | 0 | 6,908 | 9.0 | 531 MiB | 71 % | 209 MiB | 28 % | 2.3 |

#### 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB)

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Postgres memory | Postgres CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 51 | 70 | 0 | 0 | 0 | 0.1 | 120 MiB | 8 % | 46 MiB | 4 % | 2.1 |
| 50 | 50 | 50 | 68 | 110 | 127 | 0 | 0 | 0 | 0.1 | 140 MiB | 27 % | 53 MiB | 12 % | 2.1 |
| 100 | 100 | 100 | 59 | 107 | 124 | 0 | 0 | 4 | 0.1 | 164 MiB | 38 % | 67 MiB | 11 % | 2.3 |
| 250 | 250 | 250 | 54 | 100 | 121 | 0 | 0 | 0 | 0.1 | 183 MiB | 52 % | 102 MiB | 12 % | 2.5 |
| 500 | 499 | 496 | 41 | 101 | 122 | 0 | 0 | 164 | 0.6 | 273 MiB | 67 % | 165 MiB | 21 % | 3.3 |
| max | 835 | 700 | 43 | 93 | 111 | 512 | 0 | 8,136 | 10.7 | 425 MiB | 74 % | 173 MiB | 28 % | 2.2 |

### Maximum

| Size | Accepted/s (3 runs) | Written/s (3 runs) | Sustained max (median) | 429 (3 runs) | Peak app memory | Host load |
|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 846 / 804 / 780 | 791 / 749 / 723 | 749 | 512 / 512 / 510 | 662 MiB | 2.5 |
| 2 vCPU, 2 GB, SQLite | 657 / 883 / 856 | 494 / 790 / 801 | 790 | 640 / 512 / 512 | 734 MiB | 11.1 |
| 4 vCPU, 4 GB, SQLite | 946 / 915 / 900 | 882 / 807 / 780 | 807 | 512 / 512 / 512 | 771 MiB | 2.6 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 755 / 806 / 794 | 666 / 691 / 699 | 691 | 512 / 512 / 512 | 604 MiB | 2.3 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 728 / 835 / 837 | 655 / 700 / 708 | 700 | 512 / 512 / 512 | 538 MiB | 2.8 |

### Burst

| Size | Accepted | 429 | p99 ms | Peak spool | Spool at end | Empty after s | All written after s |
|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 5,000 | 0 | 94 | 81 | 0 | 0.1 | 10.2 |
| 2 vCPU, 2 GB, SQLite | 5,000 | 0 | 116 | 76 | 0 | 0.1 | 10.2 |
| 4 vCPU, 4 GB, SQLite | 5,000 | 0 | 108 | 30 | 0 | 0.1 | 10.2 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 5,000 | 0 | 154 | 407 | 100 | 0.6 | 10.8 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 5,000 | 0 | 178 | 260 | 140 | 0.6 | 10.7 |

### Dashboard

| Size | Events/s | Issue list | Issue page | REST issue list | MCP list-issues | Not 200 | Ingest 5xx |
|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 374 | 11 / 17 | 13 / 20 | 7 / 88 | 8 / 115 | 0 | 0 |
| 2 vCPU, 2 GB, SQLite | 395 | 7 / 13 | 10 / 17 | 7 / 72 | 7 / 68 | 0 | 0 |
| 4 vCPU, 4 GB, SQLite | 403 | 7 / 11 | 11 / 34 | 7 / 16 | 7 / 106 | 0 | 0 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 345 | 8 / 14 | 10 / 14 | 165 / 217 | 165 / 232 | 0 | 0 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 350 | 10 / 16 | 16 / 21 | 163 / 198 | 163 / 203 | 0 | 0 |

### Disk

| Size | Events | Database | WAL | Bytes/event | JSON bytes/event | gzip bytes/event | 1 M events | Database before prune | Prune s | Database after prune | WAL after prune | Database after 50,000 more | All files after 50,000 more |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 200,000 | 499 MiB | 5 MiB | 2,615 | 22,649 | 1,793 | 2.4 GiB | 505 MiB | 9.6 | 505 MiB | 94 MiB | 505 MiB | 600 MiB |
| 2 vCPU, 2 GB, SQLite | 200,000 | 503 MiB | 9 MiB | 2,636 | 22,649 | 1,792 | 2.5 GiB | - | 9.1 | 509 MiB | 395 MiB (with the UPDATE) | 509 MiB | 905 MiB |
| 4 vCPU, 4 GB, SQLite | 200,000 | 499 MiB | 6 MiB | 2,616 | 22,649 | 1,792 | 2.4 GiB | - | 10.6 | 505 MiB | 393 MiB (with the UPDATE) | 505 MiB | 899 MiB |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 200,000 | 483 MiB | 592 MiB | 2,485 | 22,649 | 1,793 | 2.3 GiB | - | 14.3 | 582 MiB | 960 MiB (with the UPDATE) | 684 MiB | 1,698 MiB |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 200,000 | 480 MiB | 592 MiB | 2,471 | 22,649 | 1,793 | 2.3 GiB | 578 MiB | 5.0 | 578 MiB | 896 MiB | 553 MiB | 1,472 MiB |

### Memory over 15 minutes

| Size | Events/s | Events | MiB at 1 min | 5 min | 10 min | 15 min | Peak MiB | MiB/min after 2 min | 5xx and errors |
|---|---|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 374 | 336,600 | 195 | 204 | 194 | 313 | 313 | +6.95 | 0 |
| 2 vCPU, 2 GB, SQLite | 395 | 355,500 | 456 | 505 | 432 | 430 | 515 | -5.15 | 0 |
| 4 vCPU, 4 GB, SQLite | 403 | 362,700 | 216 | 291 | 297 | 294 | 307 | +0.65 | 0 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 345 | 310,500 | 172 | 202 | 190 | 220 | 224 | +1.89 | 0 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 350 | 315,000 | 170 | 202 | 232 | 252 | 261 | +6.27 | 0 |

### Restart

| Size | Events/s | 2xx answers | Stored | 2xx lost | Connection errors | 5xx | Failed requests, s after restart | Up after s |
|---|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 374 | 17,772 | 17,772 | 0 | 4,668 | 0 | 0.2 to 12.6 | 12.9 |
| 2 vCPU, 2 GB, SQLite | 395 | 18,756 | 18,756 | 0 | 4,944 | 0 | 0.2 to 12.7 | 12.9 |
| 4 vCPU, 4 GB, SQLite | 403 | 19,178 | 19,178 | 0 | 5,002 | 0 | 0.2 to 12.6 | 12.8 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 345 | 19,856 | 19,856 | 0 | 844 | 0 | 0.1 to 2.6 | 2.9 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 350 | 20,100 | 20,100 | 0 | 900 | 0 | 0.1 to 2.7 | 2.9 |

### The first run of 1 vCPU, on a busy host

This run came before the load gate of the runner. Rust builds of another project ran on the host at the same time (`Host load` up to 41). The rates of 250 and 500 events each second did not hold. The `max` row is the median of 3 runs.

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 23 | 43 | 60 | 0 | 0 | 0 | 0.1 | 109 MiB | 6 % | 5.0 |
| 50 | 50 | 50 | 31 | 80 | 106 | 0 | 0 | 0 | 0.1 | 126 MiB | 20 % | 3.5 |
| 100 | 100 | 100 | 40 | 84 | 125 | 0 | 0 | 0 | 0.1 | 171 MiB | 26 % | 3.9 |
| 250 | 231 | 220 | 54 | 221 | 667 | 0 | 0 | 712 | 0.9 | 276 MiB | 59 % | 18.7 |
| 500 | 334 | 149 | 151 | 1,717 | 1,884 | 9,592 | 0 | 11,319 | 40.2 | 302 MiB | 86 % | 41.1 |
| max | 622 | 500 | 55 | 160 | 244 | 512 | 0 | 7,337 | 14.3 | 474 MiB | 92 % | 25.0 |

### 45 minutes at 200 events each second on 1 vCPU

This run checks the memory over a longer time. The host was busy during the run (`Host load` up to 26). Thus the spool had a backlog at times, and the ingest answered `429` to 19,478 of 540,000 requests (3.6 %).

| Measure | Value |
|---|---|
| Accepted, written | 520,522, 520,522 (192.5 each second) |
| p50, p95, p99 | 43 ms, 157 ms, 506 ms |
| `429`, `5xx` and errors | 19,478, 0 |
| Peak spool | 11,834 events |
| Peak app memory | 459 MiB |
| Anonymous memory of the container at 0, 5, 10, 15, 20, 25, 30, 35 and 40 minutes | 71, 255, 336, 357, 381, 391, 373, 352 and 327 MiB |
| Anonymous memory of the web process, every 5 minutes | 125, 238, 275, 329, 329, 359, 320, 297 and 301 MiB |

The scheduler, the queue worker and the alerts process stayed at 14 to 18 MiB each.

### v0.3.6 update

v0.3.6 corrects findings 2 to 5 (PRs #133 to #136). These runs repeat some cases with an image of `main` after the fixes (commit `29ca4f5`), on the same host and with the same commands. They ran on 2026-12-16 from 08:43 to 09:07, with a host load of 2 to 6 at the start of each case.

| Measure | Size | v0.3.4 | v0.3.6 |
|---|---|---|---|
| Restart: failed requests, s after restart | 2 vCPU, 2 GB, SQLite | 0.2 to 12.7 | 0.2 to 3.6 |
| Restart: up after s | 2 vCPU, 2 GB, SQLite | 12.9 | 4.2 |
| Restart: connection errors | 2 vCPU, 2 GB, SQLite | 4,944 | 1,376 |
| Restart: up after s | 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 2.9 | 3.0 |
| REST issue list, p50 / p95 ms | 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 165 / 217 | 16 / 67 |
| MCP `list-issues`, p50 / p95 ms | 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 165 / 232 | 14 / 25 |
| REST issue list, p50 / p95 ms | 2 vCPU, 2 GB, SQLite | 7 / 72 | 8 / 15 |
| MCP `list-issues`, p50 / p95 ms | 2 vCPU, 2 GB, SQLite | 7 / 68 | 7 / 10 |
| WAL after prune | 1 vCPU, 1 GB, SQLite | 94 MiB | 0 MiB |

- The restart case runs on a user network, so the start script still does the DNS lookup of `postgres`, with its new time limit of 1 second. On the default bridge, `scripts/test-image.sh` measured 2.6 s from `docker restart` to `/up` on this host.
- No `2xx` answer was lost in the restart runs.
- The dashboard runs had the same ingest load as before: 345 events each second on Postgres and 395 on SQLite, with no `5xx`.
- The disk run on 1 vCPU had a busy host (load up to 14), so it stored fewer events than the first run. The prune removed 46,010 events. The WAL file had 160 MiB after the `UPDATE` that ages the events, and 0 bytes after `events:prune`.
- The maximum write rate did not drop, but this host could not measure it again with a good accuracy. Other work used the host during the runs (load 6 to 74). v0.3.6 wrote 610 events each second (median of 3, load up to 8). Later runs of v0.3.4 on the busy host wrote 278 and 343 (load up to 25 and 13). In two runs one after the other at a load of about 70, v0.3.4 wrote 91 and v0.3.6 wrote 131. No run showed v0.3.6 slower than v0.3.4. The median of 790 events each second in "Maximum" came from a quiet host. Run the `max` case again on a quiet host to get the new number.

### v0.3.7 update

v0.3.7 has a release profile in `Cargo.toml` (PR #173): thin LTO, one codegen unit, `strip = "debuginfo"` and `overflow-checks = true`. These runs compare the `max` case of two images. Each image came from `docker build` of its own commit on this host: the tag `v0.3.6`, and `main` before the release (commit `5c2fdbc`). The cases ran on 2026-12-17 from 02:34 to 03:06, two times for each image and size, in the order A B B A. The highest 1-minute load in a case was 2.0 to 4.5.

| Size | Image | Written/s (6 runs) | Median |
|---|---|---|---|
| 2 vCPU, 2 GB, SQLite | v0.3.6 | 899 / 824 / 818 / 905 / 830 / 801 | 827 |
| 2 vCPU, 2 GB, SQLite | v0.3.7 (`5c2fdbc`) | 919 / 832 / 832 / 946 / 864 / 832 | 848 (+2.5 %) |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | v0.3.6 | 675 / 708 / 704 / 675 / 708 / 699 | 701 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | v0.3.7 (`5c2fdbc`) | 618 / 691 / 708 / 687 / 715 / 708 | 700 (-0.3 %) |

- The release profile did not make the ingest slower. The difference is smaller than the spread between the runs of one image.
- No run had a `5xx` answer or a dropped event. Each run had 478 to 512 answers `429`, as in the runs of v0.3.4.
- On this quiet host, v0.3.6 wrote 827 events each second on SQLite and 701 on Postgres. "Maximum" has 790 and 691 for v0.3.4.

### v0.4.0 update

v0.4.0 changes the path of the worker: the PII rules of the SDKs with the text and URL regexes (#194), the lookups of the grouping bridge (#193), the v1 normalizer and spool record version 2 (#190, #192). These runs compare the `max` case of two images. Each image came from `docker build` of its own commit on this host: the tag `v0.3.7`, and `main` before the release (commit `63eb74b`). The load still sends the Sentry and Rollbar payloads, so the projects get their legacy keys (`install --legacy-keys`). The v0.3.7 image ran with the same script without this option. The cases ran on 2026-12-17 from 19:23 to 19:58 UTC, two times for each image and size, in the order A B B A. Before each case, the runner waited until the 1-minute load was below 4. The highest 1-minute load in a case was 2.6 to 4.4.

| Size | Image | Written/s (6 runs) | Median |
|---|---|---|---|
| 2 vCPU, 2 GB, SQLite | v0.3.7 | 889 / 793 / 770 / 828 / 752 / 764 | 781 |
| 2 vCPU, 2 GB, SQLite | v0.4.0 (`63eb74b`) | 873 / 769 / 739 / 869 / 733 / 745 | 757 (-3.2 %) |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | v0.3.7 | 431 / 434 / 472 / 401 / 416 / 467 | 432 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | v0.4.0 (`63eb74b`) | 430 / 434 / 434 / 381 / 444 / 408 | 432 (-0.2 %) |

- The new worker path did not make the ingest slower by more than the spread between the runs of one image. On SQLite, the app used one CPU (99 to 105 %) with both images. On Postgres, the app used 66 to 71 % and Postgres 32 to 36 %, with both images.
- No run had a `5xx` answer or a dropped event. Each run had 512 to 640 answers `429`.
- On Postgres, both images wrote about 430 events each second, not about 700 as in the v0.3.7 update. The drop is the same for the two images, so its cause is on the host, not in the code.
- A first series of these cases, from 18:38 to 19:15 UTC, had a busy host (1-minute load up to 22). Its runs of one image differed by a factor of 3, so it is not in the table.

## Findings

1. **The ingest limit is the writer.** One worker writes the events in batches, one transaction for each batch. The limit was 749 to 807 events each second on SQLite at 1, 2 and 4 vCPUs, and 691 to 700 on Postgres at 2 and 4 vCPUs. On SQLite at the limit, the app used one CPU (101 % with 2 and 4 vCPUs). On Postgres, the app used 71 to 74 % and Postgres 28 %, so the worker waited for the round trips to Postgres.
2. **A restart on SQLite stops the ingest for about 13 s, on Postgres for about 3 s.** The start script runs `getent hosts postgres` when `DB_CONNECTION` is `sqlite` (`deploy/docker/mothtrap/init.sh`). On this host, the DNS server does not answer for the name `postgres`, and the lookup takes 10.01 s in the image, on the default bridge and on a user network (`time getent hosts postgres`). A DNS server that answers `NXDOMAIN` at once removes this wait. PR #133 (after v0.3.5) corrects the script: it does the lookup only on a Docker network with the Docker DNS server, with a time limit of 1 second.
3. **A REST or MCP request writes to the database 3 or 4 times before it reads.** A trace of one `GET /api/v1/projects/1/issues` on Postgres shows writes to `cache_locks` and `cache` (the API rate limit, in the `database` cache store) and `UPDATE personal_access_tokens` (`last_used_at`, `src/services/api_tokens.rs`). Each commit waits for the WAL `fsync`, behind the commits of the ingest. On this disk, that is 50 to 80 ms for each commit, so the p50 is about 165 ms on Postgres. On SQLite the p50 is 7 to 8 ms. The ingest keys write `last_used_at` at most one time each minute. The API tokens write it on each request. PR #134 (after v0.3.5) corrects this: the API rate limits count in memory, and a token writes `last_used_at` at most one time each minute.
4. **A `429` for a full spool comes after the full decode of the body.** The Sentry and Rollbar handlers check the spool after they decode and parse the event (`src/ingest/http/sentry.rs`, `src/ingest/http/rollbar.rs`). v0.9.0 removed these handlers. A client that does not wait for `Retry-After` thus costs CPU. In a first test with such clients on 1 vCPU, the server answered 174,316 `429` in 60 s and wrote 216 events each second. With clients that wait for `Retry-After`, the same size wrote 500 to 749 events each second. The host was busy during the first test, so part of the drop has another cause.
5. **The SQLite WAL file keeps its largest size.** The app sets no `journal_size_limit`. After the retention job removed 100,000 events (in batches of 5,000), the WAL file stayed at 94 MiB. One large transaction (the `UPDATE` of 100,000 rows that ages the events in this test) left a WAL file of 346 MiB. PR #136 (after v0.3.5) corrects this: each SQLite connection sets `journal_size_limit` to 64 MiB, and `events:prune` ends with `PRAGMA wal_checkpoint(TRUNCATE)`. The database file does not get smaller after the retention job. New events use the free pages again: 50,000 new events did not make the file larger.
6. **Postgres keeps up to about 1 GB of WAL.** `pg_wal` grew to 592 MiB at 200,000 events and to 896 MiB after the test, with the default `max_wal_size` of 1 GB.
7. **The memory follows the backlog, and it goes down after it.** In 3 of the 5 runs of 15 minutes, the memory was flat. In 2 runs, it went up in steps (from 160 to 250 MiB at minute 13 on 1 vCPU, and from 148 to 205 MiB on 4 vCPU Postgres). In the 45-minute run, the web process went up to 359 MiB while the spool had a backlog, and down to 300 MiB after it. No run showed a steady climb. A run of some hours on a quiet host is still necessary to exclude a slow leak.
8. **A new project accepts 1,000 events each minute.** This is the default rate limit of `CreateProject`. The tests removed it. A real project that sends more than about 17 events each second needs a higher limit.

### Faults of the method that the final runs do not have

- The runner first changed the rate limit of the project with an `UPDATE` that did not change `updated_at`. The ingest reloads its cache of keys and limits only when the row count or `MAX(updated_at)` changes. In one run, the old limit stayed, and the ingest answered `429` with "The key or the project is over its rate limit". The runner now also sets `updated_at`. That run is not in the results.
- In the first `max` runs, the clients did not wait for `Retry-After` (see finding 4). Now they wait.
- The first runs of the 2 and 4 vCPU SQLite and the 2 vCPU Postgres `disk` case have no measure between the `UPDATE` that ages the events and the prune. Their "WAL after prune" includes the WAL of the `UPDATE`. The 1 vCPU SQLite and 4 vCPU Postgres runs measure the two steps apart.
