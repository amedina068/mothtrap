#!/usr/bin/env python3
"""The sizing benchmark of the rustybar image. docs/benchmarks.md gives the
method, the commands and the results.

The script starts the image in a container with a CPU and a memory limit, on
a new volume, on SQLite or on Postgres 17 (in its own container). Then it
sends a mix of three real SDK payloads to the ingest routes and measures one
case. Run the script itself on other CPUs than the containers, with taskset.

Usage:
  sizing-bench.py run --cpus N --memory SIZE --db sqlite|pgsql --case CASE
                      [--app-cpuset LIST] [--pg-cpuset LIST] [--rate N]
                      [--image IMAGE] [--out FILE]
  sizing-bench.py attack PLAN RATE SECONDS CONNECTIONS COUNT OUT START   (one load process)

Cases:
  steady     60 s at 10, 50, 100, 250 and 500 events/s.
  max        60 s with 128 connections and no rate limit, 3 times. After a
             429, a connection waits for Retry-After, as the SDKs do.
  burst      5,000 events in 10 s. Measures the time to empty the spool.
  dashboard  The issue list, an issue page, the REST API and MCP list-issues,
             50 requests each, while --rate events/s run. A page counts the
             HTML and the Inertia requests of its deferred props.
  disk       200,000 events at --rate events/s, then the size of the data.
             Then the retention job removes half of the events, and 50,000
             more events arrive.
  soak       15 minutes (or --seconds) at --rate events/s. Samples the memory
             each second.
  restart    60 s at --rate events/s, with `docker restart` after 20 s. Then
             checks that each event with a 2xx answer is in the database.

The payloads, one third each, with 20 exception types each (60 issues):
  - rollbar-laravel: tests/fixtures/raw/rollbar-laravel-critical.json to /api/1/item/
  - Sentry browser: tests/fixtures/raw/sentry-browser-error.envelope to /api/<id>/envelope/
  - Sentry Python: scripts/load/sentry-python-deep.envelope (70 frames, 63 KB)
Each request has a new event id. The script removes its containers, volumes
and network at the end.
"""

import argparse
import http.cookiejar
import asyncio
import json
import os
import resource
import statistics
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.request
import uuid

ROOT = os.path.normpath(os.path.join(os.path.dirname(os.path.abspath(__file__)), ".."))
NET, APP, PG = "sizing-net", "sizing-app", "sizing-pg"
APP_VOLUME, PG_VOLUME = "sizing-data", "sizing-pgdata"
SENTRY_MARK = "f" * 32
ROLLBAR_MARK = "ffffffff-ffff-4fff-bfff-ffffffffffff"
VARIANTS = 20
LOAD_PROCS = 4


def sh(*args, check=True, timeout=600):
    result = subprocess.run(args, capture_output=True, text=True, timeout=timeout)
    if check and result.returncode != 0:
        raise SystemExit(f"{' '.join(args[:5])} failed: {result.stderr.strip()[:800]}")
    return result.stdout.strip()


# ---------------------------------------------------------------- payloads


def read(path):
    with open(os.path.join(ROOT, path), "rb") as f:
        return f.read()


def envelope_body(raw, key, error_type, variant):
    """An envelope with SENTRY_MARK as the event id, the key of the project and
    a new exception type, so each variant is one issue."""
    lines = raw.rstrip(b"\n").split(b"\n")
    header = json.loads(lines[0])
    header["event_id"] = SENTRY_MARK
    header.get("trace", {})["public_key"] = key
    header.pop("dsn", None)
    event = json.loads(lines[2])
    event["event_id"] = SENTRY_MARK
    for value in event["exception"]["values"]:
        if value["type"] == error_type:
            value["type"] = f"{error_type}{variant:02d}"
    payload = json.dumps(event, separators=(",", ":")).encode()
    item = json.loads(lines[1])
    if "length" in item:
        item["length"] = len(payload)
    return b"\n".join([json.dumps(header).encode(), json.dumps(item).encode(), payload]) + b"\n"


def rollbar_body(raw, variant):
    item = json.loads(raw)
    item.pop("access_token", None)
    item["data"]["uuid"] = ROLLBAR_MARK
    item["data"]["body"]["trace"]["exception"]["class"] = f"App\\Exceptions\\CheckoutFailed{variant:02d}"
    return json.dumps(item).encode()


def plan(ctx):
    """The request templates of each kind and variant. A template is the bytes
    before and after the event id."""
    pid, key, token = ctx["project_id"], ctx["sentry_key"], ctx["rollbar_token"]
    browser = read("tests/fixtures/raw/sentry-browser-error.envelope")
    python = read("scripts/load/sentry-python-deep.envelope")
    rollbar = read("tests/fixtures/raw/rollbar-laravel-critical.json")
    kinds = []
    for name in ("rollbar", "browser", "python"):
        variants = []
        for v in range(VARIANTS):
            if name == "rollbar":
                body, mark = rollbar_body(rollbar, v), ROLLBAR_MARK
                head = ("POST /api/1/item/ HTTP/1.1\r\nHost: localhost\r\n"
                        f"Content-Type: application/json\r\nX-Rollbar-Access-Token: {token}\r\n")
            elif name == "browser":
                body, mark = envelope_body(browser, key, "TypeError", v), SENTRY_MARK
                head = (f"POST /api/{pid}/envelope/?sentry_key={key}&sentry_version=7"
                        "&sentry_client=sentry.javascript.browser%2F10.30.0 HTTP/1.1\r\nHost: localhost\r\n"
                        "Content-Type: text/plain;charset=UTF-8\r\nOrigin: https://shop.example.com\r\n")
            else:
                body, mark = envelope_body(python, key, "ValueError", v), SENTRY_MARK
                head = (f"POST /api/{pid}/envelope/ HTTP/1.1\r\nHost: localhost\r\n"
                        "Content-Type: application/x-sentry-envelope\r\n"
                        f"X-Sentry-Auth: Sentry sentry_version=7, sentry_key={key}, "
                        "sentry_client=sentry.python/2.19.2\r\n")
            head += f"Content-Length: {len(body)}\r\n\r\n"
            parts = (head.encode() + body).split(mark.encode())
            variants.append({"parts": [p.decode("latin-1") for p in parts], "dashed": name == "rollbar"})
        kinds.append(variants)
    return {"ip": ctx["ip"], "kinds": kinds}


# ---------------------------------------------------------------- load process


async def read_response(reader):
    head = await reader.readuntil(b"\r\n\r\n")
    lines = head.decode("latin-1").split("\r\n")
    status = int(lines[0].split()[1])
    headers = {}
    for line in lines[1:]:
        if ":" in line:
            k, v = line.split(":", 1)
            headers[k.strip().lower()] = v.strip().lower()
    if "content-length" in headers:
        await reader.readexactly(int(headers["content-length"]))
    elif headers.get("transfer-encoding") == "chunked":
        while True:
            size = int((await reader.readuntil(b"\r\n")).strip(), 16)
            await reader.readexactly(size + 2)
            if size == 0:
                break
    retry = headers.get("retry-after", "")
    return status, headers.get("connection") == "close", int(retry) if retry.isdigit() else 0


async def attack_main(plan_path, rate, seconds, conns, count, out, start_at):
    """One load process. With a rate, the requests leave on a fixed schedule
    (an open model), and the latency counts from the planned time. With rate 0,
    each connection sends the next request when it gets the answer. After a 429,
    it waits for Retry-After, as the SDKs do."""
    with open(plan_path) as f:
        p = json.load(f)
    kinds = [[{"parts": [s.encode("latin-1") for s in v["parts"]], "dashed": v["dashed"]} for v in k]
             for k in p["kinds"]]
    queue = asyncio.Queue()
    records = []
    dropped = [0]
    loop_start = time.monotonic() + max(0.0, start_at - time.time())
    deadline = loop_start + seconds
    sent = [0]

    def next_item(sched):
        i = sent[0]
        sent[0] += 1
        return sched, i % 3, (i // 3) % VARIANTS

    async def worker():
        reader = writer = None
        while True:
            if rate:
                item = await queue.get()
                if item is None or time.monotonic() > deadline + 30:
                    break
            else:
                now = time.monotonic()
                if now >= deadline or (count and sent[0] >= count):
                    break
                item = next_item(now)
            sched, kind, variant = item
            template = kinds[kind][variant]
            eid = uuid.uuid4()
            text = (str(eid) if template["dashed"] else eid.hex).encode()
            request = text.join(template["parts"])
            t0 = time.monotonic()
            status, retry_after = 0, 0
            try:
                if writer is None:
                    reader, writer = await asyncio.wait_for(asyncio.open_connection(p["ip"], 8080), 5)
                writer.write(request)
                await writer.drain()
                status, close, retry_after = await asyncio.wait_for(read_response(reader), 30)
                if close:
                    writer.close()
                    writer = None
            except (OSError, asyncio.IncompleteReadError, asyncio.TimeoutError, ValueError, IndexError):
                if writer is not None:
                    writer.close()
                writer = None
                await asyncio.sleep(0.05)
            t1 = time.monotonic()
            if not rate and status == 429:
                # Like an SDK, this connection sends nothing until Retry-After is over.
                await asyncio.sleep(max(0.0, min(retry_after, deadline - t1)))
            records.append((round(sched - loop_start, 4), round((t1 - sched) * 1000, 2), status, kind,
                            eid.hex, round(t0 - loop_start, 4)))
        if writer is not None:
            writer.close()

    await asyncio.sleep(max(0.0, loop_start - time.monotonic()))
    workers = [asyncio.create_task(worker()) for _ in range(conns)]
    if rate:
        total = int(rate * seconds) if not count else min(count, int(rate * seconds))
        n = 0
        while n < total:
            now = time.monotonic()
            due = min(total, int((now - loop_start) * rate) + 1)
            while n < due:
                # More than 5 seconds of waiting requests: the server is too slow.
                if queue.qsize() > rate * 5:
                    dropped[0] += 1
                else:
                    queue.put_nowait(next_item(loop_start + n / rate))
                n += 1
            await asyncio.sleep(0.002)
        for _ in workers:
            queue.put_nowait(None)
    await asyncio.gather(*workers)
    with open(out, "w") as f:
        json.dump({"records": records, "client_dropped": dropped[0]}, f)


# ---------------------------------------------------------------- containers


def cgroup(name):
    cid = sh("docker", "inspect", "-f", "{{.Id}}", name)
    return f"/sys/fs/cgroup/system.slice/docker-{cid}.scope"


def read_kv(path):
    with open(path) as f:
        return {k: int(v) for k, v in (line.split() for line in f)}


def cleanup():
    for name in (APP, PG):
        sh("docker", "rm", "-f", "-v", name, check=False)
    for volume in (APP_VOLUME, PG_VOLUME):
        sh("docker", "volume", "rm", volume, check=False)
    sh("docker", "network", "rm", NET, check=False)


def sql(ctx, statement):
    if ctx["db"] == "sqlite":
        return sh("docker", "exec", APP, "sqlite3", "/data/database.sqlite", statement, timeout=3600)
    return sh("docker", "exec", PG, "psql", "-U", "postgres", "-d", "rustybar", "-Atc", statement, timeout=3600)


def wait_up(timeout=300):
    for _ in range(timeout):
        if subprocess.run(["docker", "exec", APP, "curl", "-fs", "-o", "/dev/null",
                           "http://127.0.0.1:8080/up"], capture_output=True).returncode == 0:
            return
        time.sleep(1)
    print(sh("docker", "logs", "--tail", "40", APP, check=False))
    raise SystemExit("The image did not start.")


def start(args):
    cleanup()
    sh("docker", "network", "create", NET)
    env = ["-e", "MOTHTRAP_DEFAULT_RATE_LIMIT=0"]
    if args.db == "pgsql":
        sh("docker", "run", "-d", "--name", PG, "--network", NET, "--cpus", str(args.cpus),
           "--cpuset-cpus", args.pg_cpuset, "--memory", args.memory, "--memory-swap", args.memory,
           "-v", f"{PG_VOLUME}:/var/lib/postgresql/data",
           "-e", "POSTGRES_PASSWORD=bench", "-e", "POSTGRES_DB=rustybar", "postgres:17-alpine")
        for _ in range(60):
            if subprocess.run(["docker", "exec", PG, "pg_isready", "-U", "postgres", "-d", "rustybar"],
                              capture_output=True).returncode == 0:
                break
            time.sleep(1)
        time.sleep(3)
        env += ["-e", "DB_CONNECTION=pgsql", "-e", f"DB_HOST={PG}", "-e", "DB_PORT=5432",
                "-e", "DB_DATABASE=rustybar", "-e", "DB_USERNAME=postgres", "-e", "DB_PASSWORD=bench"]
    sh("docker", "run", "-d", "--name", APP, "--network", NET, "--cpus", str(args.cpus),
       "--cpuset-cpus", args.app_cpuset, "--memory", args.memory, "--memory-swap", args.memory,
       "-v", f"{APP_VOLUME}:/data", *env, args.image)
    wait_up()
    out = sh("docker", "exec", APP, "rustybar", "install", "--name=Load Test", "--email=load@example.com",
             "--project=Load", "--legacy-keys", "--with-token=bench", "--json", "--no-interaction")
    data = json.loads(out)["data"]
    dsn = data["project"]["dsn"]
    ctx = {
        "db": args.db,
        "ip": sh("docker", "inspect", "-f", "{{range .NetworkSettings.Networks}}{{.IPAddress}}{{end}}", APP),
        "project_id": data["project"]["id"],
        "sentry_key": dsn.split("//")[1].split("@")[0],
        "rollbar_token": data["project"]["rollbar"]["access_token"],
        "api_token": data["token"]["value"],
        "login_path": "/" + data["login_url"].split("/", 3)[3],
    }
    # One project gets all the events, so it gets no rate limit. A new project has 1,000 a minute.
    # The ingest reloads the keys and the limits when MAX(updated_at) changes. It checks every 5 seconds.
    stamp = time.strftime("%Y-%m-%d %H:%M:%S", time.gmtime(time.time() + 2))
    sql(ctx, f"UPDATE projects SET rate_limit_per_minute = NULL, updated_at = '{stamp}' "
             f"WHERE id = {ctx['project_id']}")
    time.sleep(8)
    return ctx


def health():
    return json.loads(sh("docker", "exec", APP, "curl", "-s", "http://127.0.0.1:8080/healthz"))["ingest"]


def wait_drain(limit=1800):
    started = time.time()
    while time.time() - started < limit:
        try:
            if health()["spool"]["pending_events"] == 0:
                return round(time.time() - started, 1)
        except (ValueError, KeyError, SystemExit):
            pass
        time.sleep(0.5)
    return None


class Sampler:
    """Samples the CPU and the memory of the containers each second, and the
    spool every 5 seconds."""

    def __init__(self, db):
        self.paths = {APP: cgroup(APP)}
        if db == "pgsql":
            self.paths[PG] = cgroup(PG)
        self.samples = []
        self.running = True
        self.thread = threading.Thread(target=self.loop, daemon=True)
        self.thread.start()

    @staticmethod
    def host_cpu():
        with open("/proc/stat") as f:
            fields = [int(x) for x in f.readline().split()[1:]]
        return sum(fields), fields[3] + fields[4]

    @staticmethod
    def container(path):
        usage = read_kv(f"{path}/cpu.stat")["usage_usec"]
        stat = read_kv(f"{path}/memory.stat")
        with open(f"{path}/memory.current") as f:
            current = int(f.read())
        rss = 0
        with open(f"{path}/cgroup.procs") as f:
            for pid in f.read().split():
                try:
                    with open(f"/proc/{pid}/status") as s:
                        for line in s:
                            if line.startswith("VmRSS:"):
                                rss += int(line.split()[1]) * 1024
                except OSError:
                    pass
        return usage, current - stat.get("inactive_file", 0), rss, stat.get("anon", 0)

    def loop(self):
        last = {}
        last_host = self.host_cpu()
        tick = 0
        while self.running:
            now = time.time()
            row = {"t": now}
            for name, path in self.paths.items():
                try:
                    usage, mem, rss, anon = self.container(path)
                except OSError:
                    # The container restarts: its cgroup has a new path.
                    try:
                        self.paths[name] = path = cgroup(name)
                    except SystemExit:
                        pass
                    last.pop(name, None)
                    continue
                prev = last.get(name)
                cpu = None if prev is None else (usage - prev[0]) / ((now - prev[1]) * 1e6) * 100
                last[name] = (usage, now)
                row[name] = {"cpu": cpu, "mem": mem, "rss": rss, "anon": anon}
            total, idle = self.host_cpu()
            row["host_cpu"] = 100 * (1 - (idle - last_host[1]) / max(1, total - last_host[0]))
            last_host = (total, idle)
            with open("/proc/loadavg") as f:
                row["load1"] = float(f.read().split()[0])
            if tick % 5 == 0:
                try:
                    row["pending"] = health()["spool"]["pending_events"]
                except (ValueError, KeyError, SystemExit, subprocess.TimeoutExpired):
                    pass
            tick += 1
            self.samples.append(row)
            time.sleep(max(0.0, 1 - (time.time() - now)))

    def window(self, start, end):
        rows = [r for r in self.samples if start <= r["t"] <= end]
        out = {}
        for name in self.paths:
            vals = [r[name] for r in rows if name in r]
            cpus = [v["cpu"] for v in vals if v["cpu"] is not None]
            key = "app" if name == APP else "pg"
            out[key] = {
                "cpu_avg_pct": round(statistics.mean(cpus)) if cpus else None,
                "cpu_peak_pct": round(max(cpus)) if cpus else None,
                "mem_peak_mib": round(max((v["mem"] for v in vals), default=0) / 2**20),
                "rss_peak_mib": round(max((v["rss"] for v in vals), default=0) / 2**20),
                "anon_peak_mib": round(max((v["anon"] for v in vals), default=0) / 2**20),
            }
        pend = [r["pending"] for r in rows if "pending" in r]
        out["pending_peak"] = max(pend, default=0)
        out["host_cpu_avg_pct"] = round(statistics.mean([r["host_cpu"] for r in rows])) if rows else None
        out["host_load1_max"] = max((r["load1"] for r in rows), default=None)
        return out

    def stop(self):
        self.running = False
        self.thread.join()


# ---------------------------------------------------------------- load runs


def attack(args, ctx, rate, seconds, count=0, conns=64):
    """Runs the load processes and returns their records."""
    work = os.path.join(args.work, "attack")
    os.makedirs(work, exist_ok=True)
    plan_path = os.path.join(work, "plan.json")
    if not os.path.exists(plan_path):
        with open(plan_path, "w") as f:
            json.dump(plan(ctx), f)
    procs = 1 if rate and rate < 100 else LOAD_PROCS
    usage = resource.getrusage(resource.RUSAGE_CHILDREN)
    start_at = time.time() + 1.5
    running = []
    for i in range(procs):
        out = os.path.join(work, f"out-{i}.json")
        per_count = (count // procs + (1 if i < count % procs else 0)) if count else 0
        running.append((out, subprocess.Popen([
            sys.executable, os.path.abspath(__file__), "attack", plan_path, str(rate / procs),
            str(seconds), str(max(1, conns // procs)), str(per_count), out, str(start_at)])))
    records, dropped = [], 0
    for out, proc in running:
        if proc.wait() != 0:
            raise SystemExit("A load process failed.")
        with open(out) as f:
            data = json.load(f)
        records += data["records"]
        dropped += data["client_dropped"]
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = (after.ru_utime + after.ru_stime) - (usage.ru_utime + usage.ru_stime)
    load_cpu = round(100 * cpu / max(1.0, time.time() - start_at))
    return {"records": records, "client_dropped": dropped, "start": start_at, "load_cpu_pct": load_cpu}


def pct(values, q):
    if not values:
        return None
    values = sorted(values)
    return round(values[min(len(values) - 1, int(q * len(values)))], 1)


def summarize(result, seconds):
    recs = result["records"]
    codes = {}
    for r in recs:
        codes[r[2]] = codes.get(r[2], 0) + 1
    ok = [r for r in recs if 200 <= r[2] < 300]
    lat = [r[1] for r in ok]
    return {
        "sent": len(recs),
        "accepted": len(ok),
        "accepted_per_s": round(len(ok) / seconds, 1),
        "p50_ms": pct(lat, 0.50), "p95_ms": pct(lat, 0.95), "p99_ms": pct(lat, 0.99),
        "status_429": codes.get(429, 0),
        "status_5xx": sum(v for k, v in codes.items() if k >= 500),
        "errors": codes.get(0, 0),
        "other_codes": {str(k): v for k, v in codes.items() if not (200 <= k < 300) and k not in (0, 429) and k < 500},
        "client_dropped": result["client_dropped"],
        "load_cpu_pct": result["load_cpu_pct"],
    }


def measured_run(args, ctx, sampler, rate, seconds, count=0, conns=64):
    before = health()["totals"]
    t0 = time.time()
    result = attack(args, ctx, rate, seconds, count=count, conns=conns)
    t_sent = time.time()
    h = health()
    end_pending = h["spool"]["pending_events"]
    window = max(1.0, t_sent - result["start"])
    drain = wait_drain()
    t_end = time.time()
    after = health()["totals"]
    row = {"rate": rate or "max", "seconds": round(window, 1)}
    row.update(summarize(result, window))
    row["written_per_s_in_window"] = round((h["totals"]["processed"] - before["processed"]) / window, 1)
    row["written"] = after["processed"] - before["processed"]
    row["written_per_s_until_empty"] = round(row["written"] / max(1.0, t_end - result["start"]), 1)
    row["spool_pending_at_end"] = end_pending
    row["drain_s"] = drain
    row["dropped"] = after["dropped"] - before["dropped"]
    row.update(sampler.window(t0, t_end))
    print(json.dumps(row), flush=True)
    return row, result


def case_steady(args, ctx, sampler):
    return [measured_run(args, ctx, sampler, rate, 60)[0] for rate in (10, 50, 100, 250, 500)]


def case_max(args, ctx, sampler):
    rows = [measured_run(args, ctx, sampler, 0, 60, conns=128)[0] for _ in range(3)]
    keys = ("accepted_per_s", "written_per_s_in_window", "written_per_s_until_empty", "p50_ms", "p95_ms", "p99_ms")
    return {"runs": rows, "median": {k: statistics.median(r[k] for r in rows) for k in keys}}


def case_burst(args, ctx, sampler):
    row, result = measured_run(args, ctx, sampler, 500, 10)
    oks = [r for r in result["records"] if 200 <= r[2] < 300]
    row["last_answer_s"] = round(max(r[5] + r[1] / 1000 for r in oks), 1) if oks else None
    return row


def timed_request(ctx, method, path, headers=None, body=None, opener=None):
    req = urllib.request.Request(f"http://{ctx['ip']}:8080{path}", data=body, method=method,
                                 headers={"Host": "localhost", **(headers or {})})
    t0 = time.monotonic()
    try:
        with (opener or urllib.request.build_opener()).open(req, timeout=60) as resp:
            content = resp.read()
            status = resp.status
    except urllib.error.HTTPError as error:
        content, status = error.read(), error.code
    return status, (time.monotonic() - t0) * 1000, content


def page_load(ctx, path, opener):
    """A dashboard page as a browser loads it: the HTML, then one Inertia request for each group
    of deferred props. Returns the worst status, the sum of the times and the bytes."""
    status, ms, content = timed_request(ctx, "GET", path, opener=opener)
    size = len(content)
    if status != 200:
        return status, ms, size
    html = content.decode()
    start = html.index('type="application/json">') + len('type="application/json">')
    page = json.loads(html[start:html.index("</script>", start)])
    for props in (page.get("deferredProps") or {}).values():
        headers = {"X-Inertia": "true", "X-Inertia-Version": page["version"], "X-Requested-With": "XMLHttpRequest",
                   "X-Inertia-Partial-Component": page["component"], "X-Inertia-Partial-Data": ",".join(props)}
        part_status, part_ms, part = timed_request(ctx, "GET", path, headers=headers, opener=opener)
        ms += part_ms
        size += len(part)
        if part_status != 200 or not all(prop in json.loads(part)["props"] for prop in props):
            return part_status if part_status != 200 else 598, ms, size
    return status, ms, size


def case_dashboard(args, ctx, sampler):
    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    load = {}
    thread = threading.Thread(target=lambda: load.update(measured=measured_run(args, ctx, sampler, args.rate, 150)))
    thread.start()
    time.sleep(40)
    timed_request(ctx, "GET", ctx["login_path"], opener=opener)
    bearer = {"Authorization": f"Bearer {ctx['api_token']}", "Accept": "application/json"}
    pid = ctx["project_id"]
    status, _, content = timed_request(ctx, "GET", f"/api/v1/projects/{pid}/issues", headers=bearer)
    issue = json.loads(content)["data"][0]["id"]
    mcp_body = json.dumps({"jsonrpc": "2.0", "id": 1, "method": "tools/call",
                           "params": {"name": "list-issues", "arguments": {"project": str(pid)}}}).encode()
    checks = {
        "issue_list": lambda: page_load(ctx, f"/projects/{pid}/issues", opener),
        "issue_page": lambda: page_load(ctx, f"/projects/{pid}/issues/{issue}", opener),
        "api_issue_list": lambda: timed_request(ctx, "GET", f"/api/v1/projects/{pid}/issues", headers=bearer),
        "mcp_list_issues": lambda: timed_request(ctx, "POST", "/mcp", body=mcp_body, headers={
            **bearer, "Content-Type": "application/json", "Accept": "application/json, text/event-stream"}),
    }
    out = {}
    for name, call in checks.items():
        times, codes, size = [], {}, 0
        for _ in range(50):
            status, ms, content = call()
            if name == "mcp_list_issues" and b'"isError":true' in content:
                status = 599
            codes[status] = codes.get(status, 0) + 1
            times.append(ms)
            size = content if isinstance(content, int) else len(content)
        out[name] = {"p50_ms": pct(times, 0.5), "p95_ms": pct(times, 0.95), "max_ms": round(max(times), 1),
                     "bytes": size, "codes": {str(k): v for k, v in codes.items()}}
        print(name, json.dumps(out[name]), flush=True)
    thread.join()
    out["load"] = load["measured"][0]
    return out


def data_size(ctx):
    if ctx["db"] == "sqlite":
        files = sh("docker", "exec", APP, "sh", "-c",
                   "du -sb /data/database.sqlite /data/database.sqlite-wal /data/database.sqlite-shm "
                   "/data/spool /data 2>/dev/null; true")
        sizes = {line.split()[1]: int(line.split()[0]) for line in files.splitlines()}
        pages = sql(ctx, "PRAGMA page_count; PRAGMA freelist_count; PRAGMA page_size; PRAGMA journal_mode; "
                         "PRAGMA auto_vacuum;").split()
        return {"files": sizes, "page_count": int(pages[0]), "freelist_count": int(pages[1]),
                "page_size": int(pages[2]), "journal_mode": pages[3], "auto_vacuum": int(pages[4])}
    sizes = {
        "database": int(sql(ctx, "SELECT pg_database_size('rustybar')")),
        "events_table": int(sql(ctx, "SELECT pg_total_relation_size('events')")),
        "pgdata_dir": int(sh("docker", "exec", PG, "du", "-sb", "/var/lib/postgresql/data").split()[0]),
        "wal_dir": int(sh("docker", "exec", PG, "du", "-sb", "/var/lib/postgresql/data/pg_wal").split()[0]),
    }
    app = sh("docker", "exec", APP, "du", "-sb", "/data", "/data/spool")
    sizes.update({line.split()[1]: int(line.split()[0]) for line in app.splitlines()})
    return {"files": sizes}


def counts(ctx):
    row = sql(ctx, "SELECT count(*), coalesce(sum(payload_size),0), coalesce(sum(length(payload)),0) FROM events")
    n, raw, stored = [int(x) for x in row.replace("|", " ").split()]
    return {"events": n, "json_bytes": raw, "gzip_bytes": stored}


def case_disk(args, ctx, sampler):
    if ctx["db"] == "sqlite":
        sql(ctx, "PRAGMA wal_checkpoint(TRUNCATE);")
    empty = data_size(ctx)
    row, _ = measured_run(args, ctx, sampler, args.rate, 200000 / args.rate + 1, count=200000)
    time.sleep(10)
    full = data_size(ctx)
    full_counts = counts(ctx)
    if ctx["db"] == "sqlite":
        sql(ctx, "PRAGMA wal_checkpoint(TRUNCATE);")
    full_checkpoint = data_size(ctx)
    # The retention job: half of the events are older than 90 days. The UPDATE that ages them
    # also writes to the WAL, so the runner measures, then checkpoints (SQLite) or vacuums
    # (Postgres) before the prune. Then "after_prune" shows the prune alone.
    sql(ctx, "UPDATE events SET received_at = '2026-08-01 00:00:00' WHERE id % 2 = 0")
    after_age = data_size(ctx)
    if ctx["db"] == "sqlite":
        sql(ctx, "PRAGMA wal_checkpoint(TRUNCATE);")
    else:
        sql(ctx, "VACUUM events")
        sql(ctx, "CHECKPOINT")
    before_prune = data_size(ctx)
    t0 = time.time()
    prune = json.loads(sh("docker", "exec", APP, "rustybar", "events:prune", "--json", "--no-interaction",
                          timeout=3600))
    prune_s = round(time.time() - t0, 1)
    after_prune = data_size(ctx)
    after_prune_counts = counts(ctx)
    refill, _ = measured_run(args, ctx, sampler, args.rate, 50000 / args.rate + 1, count=50000)
    time.sleep(10)
    after_refill = data_size(ctx)
    return {"load": row, "empty": empty, "full": full, "full_after_checkpoint": full_checkpoint,
            "full_counts": full_counts, "after_age": after_age, "before_prune": before_prune,
            "prune_seconds": prune_s, "prune": prune.get("data"),
            "after_prune": after_prune, "after_prune_counts": after_prune_counts,
            "refill_load": refill, "after_refill": after_refill, "after_refill_counts": counts(ctx)}


def case_soak(args, ctx, sampler):
    row, _ = measured_run(args, ctx, sampler, args.rate, args.seconds)
    start = sampler.samples[0]["t"]
    series = [(round(r["t"] - start), round(r[APP]["mem"] / 2**20, 1), round(r[APP]["rss"] / 2**20, 1),
               round(r[APP]["anon"] / 2**20, 1))
              for r in sampler.samples if APP in r]
    return {"load": row, "memory_mib_series": series[::10]}


def case_restart(args, ctx, sampler):
    restart = {}

    def restarter():
        time.sleep(21.5)
        t0 = time.time()
        sh("docker", "restart", APP)
        restart["docker_restart_s"] = round(time.time() - t0, 1)
        wait_up()
        restart["up_after_s"] = round(time.time() - t0, 1)
        restart["restart_at"] = t0

    thread = threading.Thread(target=restarter)
    thread.start()
    result = attack(args, ctx, args.rate, 60)
    thread.join()
    time.sleep(8)
    drain = wait_drain()
    summary = summarize(result, 60)
    acked = {r[4] for r in result["records"] if 200 <= r[2] < 300}
    stored = set(sql(ctx, "SELECT replace(event_id, '-', '') FROM events" if ctx["db"] == "sqlite"
                     else "SELECT replace(event_id::text, '-', '') FROM events").split())
    missing = acked - stored
    rel = restart["restart_at"] - result["start"]
    fails = sorted(r[5] for r in result["records"] if not (200 <= r[2] < 300))
    out = {"load": summary, "restart": restart, "drain_s": drain, "acked": len(acked),
           "stored": len(stored), "acked_missing": len(missing), "missing_sample": sorted(missing)[:5],
           "stored_not_acked": len(stored - acked),
           "failed_requests_window_s": [round(fails[0] - rel, 1), round(fails[-1] - rel, 1)] if fails else None,
           "app_log_tail": sh("docker", "logs", "--tail", "15", APP, check=False)[-3000:]}
    print(json.dumps({k: v for k, v in out.items() if k != "app_log_tail"}), flush=True)
    return out


CASES = {"steady": case_steady, "max": case_max, "burst": case_burst, "dashboard": case_dashboard,
         "disk": case_disk, "soak": case_soak, "restart": case_restart}


def run(args):
    args.work = os.path.abspath(args.work)
    os.makedirs(os.path.join(args.work, "attack"), exist_ok=True)
    plan_path = os.path.join(args.work, "attack", "plan.json")
    if os.path.exists(plan_path):
        os.remove(plan_path)
    try:
        ctx = start(args)
        sampler = Sampler(args.db)
        t0 = time.time()
        result = CASES[args.case](args, ctx, sampler)
        sampler.stop()
        whole = sampler.window(t0, time.time())
        report = {
            "case": args.case, "cpus": args.cpus, "memory": args.memory, "db": args.db, "image": args.image,
            "rate": args.rate, "app_cpuset": args.app_cpuset, "pg_cpuset": args.pg_cpuset,
            "load_cpus": sorted(os.sched_getaffinity(0)),
            "started": time.strftime("%Y-%m-%dT%H:%M:%S", time.localtime(t0)),
            "host_cpu_avg_pct": whole["host_cpu_avg_pct"], "host_load1_max": whole["host_load1_max"],
            "result": result,
        }
        with open(args.out, "w") as f:
            json.dump(report, f, indent=1)
    finally:
        if not args.keep:
            cleanup()


def main():
    if len(sys.argv) > 1 and sys.argv[1] == "attack":
        plan_path, rate, seconds, conns, count, out, start_at = sys.argv[2:9]
        asyncio.run(attack_main(plan_path, float(rate), float(seconds), int(conns), int(count), out,
                                float(start_at)))
        return
    parser = argparse.ArgumentParser()
    parser.add_argument("command", choices=["run"])
    parser.add_argument("--cpus", type=int, required=True)
    parser.add_argument("--memory", required=True)
    parser.add_argument("--db", choices=["sqlite", "pgsql"], default="sqlite")
    parser.add_argument("--case", choices=sorted(CASES), required=True)
    parser.add_argument("--rate", type=float, default=0)
    parser.add_argument("--seconds", type=int, default=900, help="The length of the soak case.")
    parser.add_argument("--app-cpuset", default="0")
    parser.add_argument("--pg-cpuset", default="2,3")
    parser.add_argument("--image", default="ghcr.io/amedina068/rustybar:0.3.4")
    parser.add_argument("--work", default=os.path.join(ROOT, "target", "sizing"))
    parser.add_argument("--out", required=True)
    parser.add_argument("--keep", action="store_true", help="Keep the containers at the end.")
    run(parser.parse_args())


main()
