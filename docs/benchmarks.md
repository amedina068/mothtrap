# Sizing benchmarks

This file gives the method, the commands and the raw results of the load tests behind the server sizes in [INSTALL.md](../INSTALL.md#server-size). Run the same commands again to check the numbers on your own hardware.

The results are for the image of v0.12.0 and batches of the ingest protocol v1. The results of the images 0.3.4 to 0.4.0, with the payloads of the older routes, are in the Git history of this file.

## Summary

- One instance writes about 700 events each second on SQLite, and about 650 on Postgres. More vCPUs do not increase this limit much. One worker writes the events, one batch in each transaction.
- The disk of the test host is slow: one sync takes about 20 ms. With the data in memory, the same image wrote 956 events each second.
- Above the limit, the ingest keeps the events in the spool and writes them later. When the spool share of the project is full, it answers `429` with `Retry-After`.
- No case gave a `5xx`. A `docker restart` during the load lost none of the events with a `2xx` answer. The server answered again after 3 to 4 seconds.
- The app container used at most 412 MiB in all runs, and 267 MiB with the 1 GB limit. In the 15-minute runs, the memory did not grow without limit.
- One event used about 2.6 KB of database for these payloads, on SQLite and on Postgres. That is about 2.5 GiB for 1 million events.
- A new container answered after 4 seconds. With no load, it used about 80 MiB after 60 seconds.

## Method

### The host

| Item | Value |
|---|---|
| CPU | Intel Core i7-9750H, 6 cores and 12 threads, 2.6 GHz (4.5 GHz turbo) |
| Memory | 16 GB |
| Disk | NVMe SSD with btrfs on LUKS. `pg_test_fsync` gives about 50 `fdatasync` calls a second (20 ms each). |
| Software | Linux 7.2, Docker 29.9.2 with cgroup v2 |
| Date | 2026-12-27 |

The host is a laptop, not a dedicated server. Before each case, the runner waited until the 1-minute load average was below 4. The tables give the highest 1-minute load average during each run (`Host load`).

A cloud SSD or a local NVMe disk without encryption usually does an `fsync` in 1 ms or less. The ingest answers an SDK only after an `fsync` of the spool, so the latency floor on this host is about 20 ms. On SQLite, each write to the database also waits for the disk. On a faster disk, expect lower latencies and more events each second.

### The containers

- The image under test is `ghcr.io/amedina068/mothtrap:0.12.0` (`sha256:8408946410ea4c64567eb32dd94f1ac8e1500bd1ec35649c97158d68e3f6e2db`, 166 MB).
- Each run starts a new container on a new volume. The container gets `--cpus=N --cpuset-cpus=<N threads> --memory=M --memory-swap=M`. Thus it has no swap.
- With Postgres, `postgres:17-alpine` (17.12, default settings) runs in its own container. It gets the same CPU and memory limits as the app, on other CPU threads.
- The load generator runs on the host, on other CPU threads than the containers (`taskset`). It sends to the IP address of the container on port 8080. Thus no Caddy and no Docker proxy are in the path.
- The runner creates the owner with `mothtrap install`, and removes the rate limit and the issue limit of the project. A new project accepts 1,000 events a minute, and stores the details of 100 events a minute for each issue.

| Size | App CPU threads | Postgres CPU threads | Load generator CPU threads |
|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 0 | - | 4, 5, 10, 11 |
| 2 vCPU, 2 GB, SQLite | 0, 1 | - | 4, 5, 10, 11 |
| 4 vCPU, 4 GB, SQLite | 0 to 3 | - | 4, 5, 10, 11 |
| 2 vCPU, 2 GB, Postgres | 0, 1 | 2, 3 | 4, 5, 10, 11 |
| 4 vCPU, 4 GB, Postgres | 0 to 3 | 4, 5, 10, 11 | 6 to 9 |

On this CPU, thread n and thread n+6 are one core. In the last row, the load generator uses the second thread of the cores of the app.

### The payloads

Each request is one batch with one event, on the route `/api/ingest/v1/batch`. The load generator sends the three payloads in turn, one third each:

| Payload | Key | Size |
|---|---|---|
| Laravel (`tests/fixtures/raw/rustybar-laravel-request.json`) | Server key in the `Authorization` header | 4 KB |
| Browser (`tests/fixtures/raw/rustybar-browser-minified.json`) | Browser key in the query, `text/plain` | 3 KB |
| Python with 70 frames, source context and local variables (`scripts/load/python-deep.batch.json`) | Server key in the `Authorization` header | 62 KB |

- `scripts/load/make-python-deep-batch.py` makes the Python batch again.
- Each request has a new event id. Each payload has 20 exception types, so the load makes 60 issues.
- The mean event has 23 KB of JSON in the database. Many real events are smaller. Thus the disk numbers are on the safe side.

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
| `soak` | 15 minutes at 50 % of the sustained maximum. The runner samples the memory each second. |
| `disk` | 200,000 events at 80 % of the sustained maximum. Then the runner gives half of the events a `received_at` from an old date, and runs `mothtrap events:prune` (the retention job). Then 50,000 more events arrive. |

## Commands

You need Docker, Python 3.11 or later and `taskset`. The scripts install nothing on the host. They remove their containers, volumes and network at the end.

Run all the sizes and cases. The CPU lists in the script fit a host with 6 cores and 12 threads. Change them for another host.

```bash
export IMAGE=ghcr.io/amedina068/mothtrap:0.12.0
scripts/sizing-bench-all.sh                       # all sizes, about 4 hours
scripts/sizing-bench-all.sh sqlite-2 pgsql-2      # some sizes
CASES="steady burst" scripts/sizing-bench-all.sh sqlite-4   # max and some cases
python3 scripts/sizing-report.py                  # the tables of this file
```

Run one case:

```bash
taskset -c 4,5,10,11 python3 scripts/sizing-bench.py run \
  --image "$IMAGE" --cpus 2 --memory 2g --db sqlite --app-cpuset 0,1 \
  --case max --out target/sizing/results/sqlite-2-max.json
```

## Results

The tables come from `python3 scripts/sizing-report.py`. In the size names, "Postgres (+2 vCPU, 2 GB)" means that Postgres had its own 2 vCPU and 2 GB. The `soak` case did not run on 4 vCPUs. The `disk` case ran on 2 vCPUs only.

### Steady rates

#### 1 vCPU, 1 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 25 | 68 | 148 | 0 | 0 | 1 | 0.1 | 147 MiB | 12 % | 2.1 |
| 50 | 50 | 50 | 80 | 145 | 192 | 0 | 0 | 0 | 0.1 | 158 MiB | 31 % | 2.2 |
| 100 | 100 | 100 | 73 | 117 | 142 | 0 | 0 | 0 | 0.1 | 168 MiB | 35 % | 2.5 |
| 250 | 250 | 250 | 61 | 110 | 131 | 0 | 0 | 0 | 0.1 | 179 MiB | 45 % | 2.9 |
| 500 | 499 | 499 | 43 | 107 | 218 | 0 | 0 | 0 | 0.1 | 220 MiB | 67 % | 2.8 |
| max | 792 | 680 | 62 | 113 | 148 | 512 | 0 | 6,758 | 9.5 | 266 MiB | 85 % | 2.8 |

#### 2 vCPU, 2 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 25 | 65 | 74 | 0 | 0 | 0 | 0.1 | 99 MiB | 13 % | 2.1 |
| 50 | 50 | 50 | 78 | 124 | 144 | 0 | 0 | 0 | 0.1 | 109 MiB | 33 % | 2.8 |
| 100 | 100 | 100 | 69 | 123 | 156 | 0 | 0 | 0 | 0.1 | 125 MiB | 42 % | 3.1 |
| 250 | 249 | 248 | 60 | 124 | 191 | 0 | 0 | 52 | 0.1 | 150 MiB | 58 % | 3.8 |
| 500 | 498 | 490 | 55 | 244 | 340 | 0 | 0 | 472 | 0.6 | 214 MiB | 80 % | 3.8 |
| max | 909 | 729 | 58 | 129 | 181 | 512 | 0 | 10,880 | 13.7 | 222 MiB | 100 % | 2.6 |

#### 4 vCPU, 4 GB, SQLite

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 24 | 58 | 68 | 0 | 0 | 0 | 0.1 | 147 MiB | 14 % | 1.7 |
| 50 | 50 | 50 | 78 | 124 | 146 | 0 | 0 | 0 | 0.1 | 159 MiB | 38 % | 2.0 |
| 100 | 100 | 100 | 66 | 123 | 162 | 0 | 0 | 0 | 0.1 | 179 MiB | 51 % | 2.6 |
| 250 | 250 | 250 | 57 | 109 | 132 | 0 | 0 | 0 | 0.1 | 191 MiB | 68 % | 3.1 |
| 500 | 498 | 498 | 45 | 128 | 428 | 0 | 0 | 24 | 0.1 | 270 MiB | 94 % | 3.4 |
| max | 842 | 736 | 45 | 112 | 151 | 512 | 0 | 6,390 | 7.9 | 339 MiB | 103 % | 3.0 |

#### 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB)

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Postgres memory | Postgres CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 26 | 61 | 79 | 0 | 0 | 0 | 0.1 | 122 MiB | 12 % | 60 MiB | 7 % | 1.8 |
| 50 | 50 | 50 | 65 | 110 | 132 | 0 | 0 | 0 | 0.1 | 128 MiB | 33 % | 66 MiB | 14 % | 2.3 |
| 100 | 100 | 100 | 58 | 101 | 126 | 0 | 0 | 0 | 0.1 | 143 MiB | 43 % | 78 MiB | 12 % | 2.7 |
| 250 | 250 | 250 | 54 | 109 | 134 | 0 | 0 | 0 | 0.1 | 157 MiB | 55 % | 109 MiB | 12 % | 2.8 |
| 500 | 498 | 496 | 41 | 109 | 137 | 0 | 0 | 128 | 0.1 | 197 MiB | 70 % | 169 MiB | 20 % | 4.1 |
| max | 791 | 647 | 58 | 153 | 215 | 512 | 0 | 8,638 | 12.4 | 241 MiB | 74 % | 194 MiB | 27 % | 3.7 |

#### 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB)

| Rate | Accepted/s | Written/s | p50 ms | p95 ms | p99 ms | 429 | 5xx and errors | Spool at end | Empty after s | App memory | App CPU | Postgres memory | Postgres CPU | Host load |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 10 | 10 | 10 | 27 | 99 | 176 | 0 | 0 | 0 | 0.1 | 135 MiB | 12 % | 51 MiB | 6 % | 1.8 |
| 50 | 50 | 50 | 63 | 107 | 128 | 0 | 0 | 0 | 0.1 | 145 MiB | 33 % | 59 MiB | 15 % | 2.3 |
| 100 | 100 | 100 | 57 | 104 | 124 | 0 | 0 | 0 | 0.1 | 184 MiB | 47 % | 73 MiB | 13 % | 2.9 |
| 250 | 250 | 249 | 54 | 111 | 145 | 0 | 0 | 20 | 0.1 | 203 MiB | 62 % | 109 MiB | 13 % | 3.7 |
| 500 | 499 | 497 | 40 | 107 | 138 | 0 | 0 | 128 | 0.7 | 252 MiB | 76 % | 170 MiB | 22 % | 3.6 |
| max | 807 | 664 | 45 | 93 | 120 | 512 | 0 | 8,629 | 12.4 | 412 MiB | 81 % | 230 MiB | 28 % | 2.6 |

### Maximum

| Size | Accepted/s (3 runs) | Written/s (3 runs) | Sustained max (median) | 429 (3 runs) | Peak app memory | Host load |
|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 804 / 792 / 743 | 685 / 680 / 662 | 680 | 512 / 512 / 512 | 267 MiB | 3.9 |
| 2 vCPU, 2 GB, SQLite | 909 / 847 / 855 | 729 / 735 / 718 | 729 | 512 / 512 / 512 | 284 MiB | 2.7 |
| 4 vCPU, 4 GB, SQLite | 774 / 835 / 842 | 665 / 767 / 736 | 736 | 384 / 512 / 512 | 350 MiB | 3.0 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 693 / 791 / 750 | 612 / 647 / 662 | 647 | 491 / 512 / 512 | 255 MiB | 3.7 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 718 / 796 / 807 | 630 / 667 / 664 | 664 | 512 / 512 / 512 | 412 MiB | 2.6 |

### Burst

| Size | Accepted | 429 | p99 ms | Peak spool | Spool at end | Empty after s | All written after s |
|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 5,000 | 0 | 293 | 1,556 | 845 | 1.3 | 11.4 |
| 2 vCPU, 2 GB, SQLite | 5,000 | 0 | 258 | 1,393 | 706 | 0.6 | 10.7 |
| 4 vCPU, 4 GB, SQLite | 5,000 | 0 | 270 | 1,360 | 994 | 1.2 | 11.3 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 5,000 | 0 | 181 | 316 | 68 | 0.1 | 10.2 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 5,000 | 0 | 158 | 673 | 694 | 1.7 | 11.8 |

### Dashboard

| Size | Events/s | Issue list | Issue page | REST issue list | MCP list-issues | Not 200 | Ingest 5xx |
|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 340 | 12 / 17 | 17 / 25 | 7 / 11 | 6 / 11 | 0 | 0 |
| 2 vCPU, 2 GB, SQLite | 364 | 8 / 20 | 13 / 17 | 7 / 11 | 7 / 8 | 0 | 0 |
| 4 vCPU, 4 GB, SQLite | 368 | 7 / 17 | 9 / 11 | 7 / 8 | 7 / 8 | 0 | 0 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 323 | 10 / 23 | 13 / 23 | 8 / 9 | 7 / 8 | 0 | 0 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 332 | 10 / 16 | 16 / 26 | 8 / 12 | 7 / 11 | 0 | 0 |

### Disk

| Size | Events | Database | WAL | Bytes/event | JSON bytes/event | gzip bytes/event | 1 M events | Database before prune | Prune s | Database after prune | WAL after prune | Database after 50,000 more | All files after 50,000 more |
|---|---|---|---|---|---|---|---|---|---|---|---|---|---|
| 2 vCPU, 2 GB, SQLite | 200,000 | 505 MiB | 10 MiB | 2,646 | 23,230 | 1,790 | 2.5 GiB | 517 MiB | 33.0 | 517 MiB | 0 MiB | 517 MiB | 529 MiB |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 200,000 | 488 MiB | 624 MiB | 2,507 | 23,230 | 1,790 | 2.3 GiB | 586 MiB | 10.1 | 586 MiB | 896 MiB | 527 MiB | 1,446 MiB |

### Memory over 15 minutes

| Size | Events/s | Events | MiB at 1 min | 5 min | 10 min | 15 min | Peak MiB | MiB/min after 2 min | 5xx and errors |
|---|---|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 340 | 306,000 | 180 | 178 | 194 | 159 | 201 | -1.39 | 0 |
| 2 vCPU, 2 GB, SQLite | 364 | 327,600 | 140 | 153 | 207 | 155 | 211 | +2.44 | 0 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 323 | 290,700 | 146 | 158 | 167 | 173 | 176 | +0.84 | 0 |

### Restart

| Size | Events/s | 2xx answers | Stored | 2xx lost | Connection errors | 5xx | Failed requests, s after restart | Up after s |
|---|---|---|---|---|---|---|---|---|
| 1 vCPU, 1 GB, SQLite | 340 | 19,204 | 19,204 | 0 | 1,196 | 0 | 0.2 to 3.7 | 4.2 |
| 2 vCPU, 2 GB, SQLite | 364 | 20,556 | 20,556 | 0 | 1,284 | 0 | 0.2 to 3.7 | 4.1 |
| 4 vCPU, 4 GB, SQLite | 368 | 20,772 | 20,772 | 0 | 1,308 | 0 | 0.1 to 3.7 | 4.2 |
| 2 vCPU, 2 GB, Postgres (+2 vCPU, 2 GB) | 323 | 18,440 | 18,440 | 0 | 940 | 0 | 0.2 to 3.1 | 3.3 |
| 4 vCPU, 4 GB, Postgres (+4 vCPU, 4 GB) | 332 | 18,996 | 18,996 | 0 | 924 | 0 | 0.2 to 3.0 | 3.3 |

### The write rate of the versions

These runs compare the `max` and `burst` cases of the published images on 2 vCPU, 2 GB, SQLite. v0.9.2 and v0.12.0 ran two times each, in the order A B B A. The other versions ran one time.

| Image | Written/s (each run) | Median | Peak spool of a burst |
|---|---|---|---|
| v0.9.2 | 905 / 832 / 857 / 942 / 851 / 855 | 856 | 37 and 158 |
| v0.10.0 | 799 / 814 / 839 | 814 | 1,545 |
| v0.11.0 | 761 / 797 / 744 | 761 | 1,261 |
| v0.12.0 | 743 / 760 / 722 / 767 / 742 / 711 | 742 (-13 %) | 1,152 and 1,344 |

The next runs had the data in memory (`--tmpfs /data`), so a disk sync cost nothing:

| Image | Written/s (each run) | Median | Peak spool of a burst |
|---|---|---|---|
| v0.9.2 | 1,018 / 1,013 / 1,006 / 1,029 / 1,007 / 1,000 | 1,010 | 12 and 32 |
| v0.12.0 | 953 / 957 / 956 / 968 / 960 / 955 | 956 (-5 %) | 14 and 24 |

## Findings

1. **The ingest limit is the writer.** One worker writes the events in batches, one transaction for each batch. On SQLite with 1, 2 and 4 vCPUs, the limit was 680 to 736 events each second. On Postgres with 2 and 4 vCPUs, it was 647 to 664.
2. **On SQLite, each commit waits for the disk.** Since v0.10.0, SQLite uses `synchronous = FULL`, so a power loss does not lose accepted events. On this slow disk, the wait is a large part of the difference between v0.9.2 and v0.12.0. A burst also leaves more events in the spool for about 1 second.
3. **The new functions of v0.10.0 to v0.12.0 cost about 5 % of the write rate.** The runs with the data in memory show this part. The new grouping, the filter rules, the browser and system of each issue and the search are in this part.
4. **The retention job on SQLite is slow by design.** It removed 100,000 events in 33 seconds. It removes 1,000 events at a time and waits 100 ms between two deletes, so the ingest can write. On Postgres, the job took 10 seconds.
5. **The database file does not get smaller after the retention job.** New events use the free pages again. On SQLite, the WAL file has 0 bytes after the job.
6. **Postgres keeps up to about 1 GB of WAL.** With the default `max_wal_size` of 1 GB, `pg_wal` grew to 624 MiB at 200,000 events. After the retention job, it had 896 MiB.
7. **The dashboard, the REST API and the MCP server stay fast during the load.** The median was 6 to 17 ms at half of the maximum load. The slowest p95 was 26 ms.
8. **A project has two default limits.** It accepts 1,000 events each minute, and it stores the details of 100 events each minute for each issue. The tests removed both limits.
