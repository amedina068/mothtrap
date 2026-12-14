"""The orchestrator of the SDK compat suite. compat/run.sh calls it.

It starts rustybar on a new volume, creates the owner with rustybar:install,
creates one project for each target, runs each case container, and checks
what rustybar stored. It prints a pass/fail table and writes results.json
and results.md to the output folder.

The exit code is 0 when every check passes, 1 when a check fails, and 2 when
the suite itself cannot run (for example, Docker is not available).
"""

from __future__ import annotations

import argparse
import concurrent.futures
import datetime as dt
import json
import os
import re
import secrets
import shutil
import subprocess
import sys
import time
from dataclasses import asdict, dataclass, field
from pathlib import Path
from typing import Any

from harness import checks, plan
from harness.store import DbStore, DockerSqlite, Instance, Project, StoreError, docker_artisan, route_through_proxy

COMPAT = Path(__file__).resolve().parents[1]
REPO = COMPAT.parent
COMPOSE = ["docker", "compose", "-p", "rustybar-compat", "-f", str(COMPAT / "compose.yml")]
CORE = "rustybar-compat-core"
NETWORK = "rustybar-compat"
BASE_URL = "http://rustybar:8080"
ENVIRONMENT = "compat"
KEY_RATE_LIMIT = 2
BURST = 6
CHECK_NAMES = ["sdk_200", "issue", "stacktrace", "context", "pii", "dedupe", "rate_limit"]


class SuiteError(Exception):
    """The suite cannot run. This is not a failed check."""


@dataclass
class Row:
    target: str
    sdk: str
    scenario: str
    check: str
    status: str
    message: str = ""


@dataclass
class Run:
    out: Path
    image: str
    latest: bool
    capture: bool = False
    started: str = field(default_factory=lambda: dt.datetime.now(dt.UTC).strftime("%Y-%m-%d %H:%M:%S UTC"))
    rows: list[Row] = field(default_factory=list)
    versions: dict[str, dict[str, str]] = field(default_factory=dict)
    notes: list[str] = field(default_factory=list)

    def add(self, target: str, sdk: str, scenario: str, check: str, result: checks.Result) -> None:
        self.rows.append(Row(target, sdk, scenario, check, result.status, result.message))


def log(message: str) -> None:
    print(f"[compat] {message}", file=sys.stderr, flush=True)


def sh(command: list[str], timeout: int = 900, env: dict[str, str] | None = None, check: bool = True) -> subprocess.CompletedProcess:
    result = subprocess.run(command, capture_output=True, text=True, timeout=timeout, env=env)
    if check and result.returncode != 0:
        tail = (result.stderr or result.stdout).strip().splitlines()[-15:]
        raise SuiteError(f"`{' '.join(command[:6])}` failed with exit code {result.returncode}:\n" + "\n".join(tail))
    return result


# Stack -----------------------------------------------------------------


def compose_env(run: Run) -> dict[str, str]:
    env = dict(os.environ)
    env.update(
        {
            "RUSTYBAR_IMAGE": run.image,
            "COMPAT_LOG_DIR": str(run.out / "proxy"),
            "COMPAT_UID": str(os.getuid()),
            "COMPAT_GID": str(os.getgid()),
            "COMPAT_CAPTURE_DIR": "/log/bodies" if run.capture else "",
        }
    )
    return env


def start_stack(run: Run) -> None:
    (run.out / "proxy").mkdir(parents=True, exist_ok=True)
    env = compose_env(run)
    sh(COMPOSE + ["down", "-v", "--remove-orphans"], env=env, check=False)
    log(f"Start rustybar ({run.image}) on a new volume, and the proxy.")
    sh(COMPOSE + ["up", "-d", "--build", "--force-recreate"], env=env, timeout=1200)


def stop_stack(run: Run) -> None:
    logs = sh(COMPOSE + ["logs", "--no-color"], env=compose_env(run), check=False)
    (run.out / "stack.log").write_text(logs.stdout + logs.stderr)
    sh(COMPOSE + ["down", "-v", "--remove-orphans"], env=compose_env(run), check=False)


def wait_ready(timeout: int = 300) -> float:
    started = time.time()
    while time.time() - started < timeout:
        result = sh(["docker", "exec", CORE, "curl", "-fsS", "-o", "/dev/null", "http://127.0.0.1:8080/up"], check=False, timeout=10)
        if result.returncode == 0:
            return time.time() - started
        state = sh(["docker", "inspect", "-f", "{{.State.Status}}", CORE], check=False).stdout.strip()
        if state not in ("running", "created", ""):
            raise SuiteError(f"The rustybar container stopped (state {state}). Read the log of {CORE}.")
        time.sleep(2)
    raise SuiteError(f"rustybar did not answer on /up after {timeout} s.")


def install() -> dict[str, Any]:
    result = sh(
        ["docker", "exec", CORE, "php", "artisan", "rustybar:install", "--name=Compat Owner",
         "--email=compat@example.com", "--organization=Compat", "--project=Compat harness", "--json"],
        check=False,
        timeout=120,
    )
    try:
        return json.loads(result.stdout)
    except json.JSONDecodeError as error:
        raise SuiteError(
            f"rustybar:install --json did not write JSON (exit {result.returncode}): {result.stdout[:300]}{result.stderr[:300]}"
        ) from error


# Harness case ------------------------------------------------------------


def harness_checks(run: Run, envelope: dict[str, Any], store: DbStore, ready_seconds: float) -> None:
    """The checks that pass with no ingest route: the install output, /healthz, the proxy and the database read."""
    target, sdk = "harness", "rustybar image"
    data = envelope.get("data") or {}
    project = data.get("project") or {}
    problems = []
    if not envelope.get("ok"):
        problems.append(f"ok is {envelope.get('ok')!r}, errors: {envelope.get('errors')}")
    if not re.match(r"^https?://[0-9a-f]{32}@[^/]+/(.*/)?\d+$", project.get("dsn") or ""):
        problems.append(f"project.dsn is {project.get('dsn')!r}, expected http://<32 hex>@host/<id>")
    rollbar = project.get("rollbar") or {}
    if not re.match(r"^[0-9a-f]{32}$", rollbar.get("access_token") or ""):
        problems.append("project.rollbar.access_token is not 32 hex characters")
    if not str(rollbar.get("endpoint") or "").endswith("/api/1/"):
        problems.append(f"project.rollbar.endpoint is {rollbar.get('endpoint')!r}, expected <app url>/api/1/")
    if str(rollbar.get("item_url") or "") != str(rollbar.get("endpoint") or "") + "item/":
        problems.append(f"project.rollbar.item_url is {rollbar.get('item_url')!r}, expected <endpoint>item/")
    result = (
        checks.Result(checks.FAIL, "; ".join(problems))
        if problems
        else checks.Result(checks.PASS, f"owner, DSN and Rollbar token; /up after {ready_seconds:.0f} s")
    )
    run.add(target, sdk, "install", "install", result)

    probe = (
        "import json,urllib.request,urllib.error\n"
        "try:\n"
        "    r=urllib.request.urlopen('http://rustybar:8080/healthz',timeout=10); code=r.status; body=r.read()\n"
        "except urllib.error.HTTPError as e:\n"
        "    code=e.code; body=e.read()\n"
        "print(json.dumps({'status': code, 'body': body.decode('utf-8','replace')}))"
    )
    result = sh(["docker", "run", "--rm", "--network", NETWORK, "rustybar-compat-proxy:local", "python3", "-c", probe], check=False, timeout=60)
    try:
        answer = json.loads(result.stdout)
        body = json.loads(answer["body"])
        health = checks.public_health(answer["status"], body)
    except (json.JSONDecodeError, KeyError) as error:
        health = checks.Result(checks.FAIL, f"GET /healthz through the proxy failed: {(result.stdout + result.stderr).strip()[-200:]} ({error})")
    run.add(target, sdk, "healthz", "healthz", health)

    # Only a client on the loopback gets the full JSON (docs/ingest-health.md).
    result = sh(["docker", "exec", CORE, "curl", "-s", "-w", "\\n%{http_code}", "http://127.0.0.1:8000/healthz"], check=False, timeout=30)
    body_text, _, code = result.stdout.rstrip().rpartition("\n")
    try:
        full = checks.health(int(code), json.loads(body_text))
    except ValueError as error:
        full = checks.Result(checks.FAIL, f"GET http://127.0.0.1:8000/healthz in the container failed: {result.stdout[-200:]} ({error})")
    run.add(target, sdk, "healthz", "healthz_full", full)

    logged = [r for r in read_proxy_log(run) if r["path"] == "/healthz"]
    ok = bool(logged) and logged[-1]["status"] == 200
    message = "the proxy logged GET /healthz 200" if ok else "the proxy log has no /healthz 200"
    run.add(target, sdk, "healthz", "proxy_log", checks.Result(checks.PASS if ok else checks.FAIL, message))

    try:
        rows = store.sql.query(f"select id, name from projects where id = {int(project.get('id') or 0)}")
        ok = bool(rows)
        message = f"read the project {rows[0]['id']} from the database" if ok else "the install project is not in the database"
    except StoreError as error:
        ok, message = False, str(error)
    run.add(target, sdk, "database", "db_read", checks.Result(checks.PASS if ok else checks.FAIL, message))


# Cases ---------------------------------------------------------------------


def read_proxy_log(run: Run) -> list[dict[str, Any]]:
    path = run.out / "proxy" / "requests.jsonl"
    if not path.is_file():
        return []
    return [json.loads(line) for line in path.read_text().splitlines() if line.strip()]


def build_case(case: plan.Case, latest: bool) -> tuple[str, str | None]:
    image = f"rustybar-compat-case-{case.name}:local"
    command = ["docker", "build", "-t", image, "-f", str(case.folder / "Dockerfile")]
    if latest:
        command += ["--build-arg", "COMPAT_LATEST=1", "--no-cache"]
    command.append(str(COMPAT / "cases"))
    result = sh(command, check=False, timeout=1800)
    if result.returncode != 0:
        return image, "\n".join((result.stderr or result.stdout).strip().splitlines()[-12:])
    return image, None


def target_endpoints(target: plan.Target, project: Project, tag: str) -> dict[str, Any]:
    """The values of rustybar:project:create (connectionDetails), with the proxy prefix in each URL."""
    return {
        "project_id": project.id,
        "sentry_dsn": route_through_proxy(project.dsn, tag, target.mode),
        "rollbar_token": project.rollbar_token,
        "rollbar_client_token": project.rollbar_client_token,
        "rollbar_endpoint": route_through_proxy(project.rollbar_endpoint, tag, target.mode),
        "rollbar_item_url": route_through_proxy(project.rollbar_item_url, tag, target.mode),
    }


def case_environment(case: plan.Case, targets: list[dict[str, Any]], secret: dict[str, str]) -> dict[str, str]:
    env = {
        "COMPAT_CASE": case.name,
        "COMPAT_ENVIRONMENT": ENVIRONMENT,
        "COMPAT_RELEASE": f"{case.name}@1.0.0",
        "COMPAT_BURST": str(BURST),
        "COMPAT_SECRET_PASSWORD": secret["password"],
        "COMPAT_SECRET_COOKIE": secret["cookie"],
        "COMPAT_SECRET_TOKEN": secret["token"],
        "COMPAT_TARGETS": json.dumps(targets),
    }
    if len(targets) == 1:
        first = targets[0]
        env.update(
            {
                "COMPAT_SENTRY_DSN": first["sentry_dsn"],
                "COMPAT_ROLLBAR_TOKEN": first["rollbar_token"],
                "COMPAT_ROLLBAR_CLIENT_TOKEN": first["rollbar_client_token"],
                "COMPAT_ROLLBAR_ENDPOINT": first["rollbar_endpoint"],
                "COMPAT_ROLLBAR_ITEM_URL": first["rollbar_item_url"],
            }
        )
        limited = first.get("limited")
        if limited:
            env.update(
                {
                    "COMPAT_LIMITED_SENTRY_DSN": limited["sentry_dsn"],
                    "COMPAT_LIMITED_ROLLBAR_TOKEN": limited["rollbar_token"],
                    "COMPAT_LIMITED_ROLLBAR_ENDPOINT": limited["rollbar_endpoint"],
                    "COMPAT_LIMITED_ROLLBAR_ITEM_URL": limited["rollbar_item_url"],
                }
            )
    return env


def run_case_container(run: Run, case: plan.Case, image: str, env: dict[str, str]) -> tuple[int, str]:
    name = f"rustybar-compat-case-{case.name}"
    sh(["docker", "rm", "-f", name], check=False)
    command = ["docker", "run", "--rm", "--name", name, "--network", NETWORK, "--shm-size=1g"]
    for key, value in env.items():
        command += ["-e", f"{key}={value}"]
    command.append(image)
    log(f"Run the case {case.name}.")
    try:
        result = subprocess.run(command, capture_output=True, text=True, timeout=case.timeout)
        output, code = result.stdout + result.stderr, result.returncode
    except subprocess.TimeoutExpired as error:
        sh(["docker", "rm", "-f", name], check=False)
        partial = error.stdout or ""
        output = partial.decode() if isinstance(partial, bytes) else partial
        output += f"\nCOMPAT-FAIL: the case did not stop in {case.timeout} s."
        code = 124
    (run.out / f"case-{case.name}.log").write_text(output)
    return code, output


def lines_with(prefix: str, output: str, tag: str | None = None) -> list[str]:
    """The text of lines like 'SDK-ERROR: text' or 'SDK-ERROR[tag]: text'."""
    found = []
    for line in output.splitlines():
        match = re.search(rf"{prefix}(?:\[([^\]]+)\])?:\s?(.*)$", line)
        if match and (match.group(1) is None or tag is None or match.group(1) == tag):
            found.append(match.group(2))
    return found


def wait_for_events(store: DbStore, project_id: int, scenarios: list[dict[str, Any]], timeout: float) -> None:
    deadline = time.time() + timeout
    while time.time() < deadline:
        done = True
        for scenario in scenarios:
            issues = store.issues(project_id, scenario.get("title"))
            if sum(int(i.get("times_seen") or 0) for i in issues) < int(scenario.get("count", 1)):
                done = False
                break
        if done:
            return
        time.sleep(1)


def check_target(
    run: Run,
    store: DbStore,
    target: plan.Target,
    info: dict[str, Any],
    output: str,
    records: list[dict[str, Any]],
    secret: dict[str, str],
) -> None:
    tid, sdk = target.id, target.sdk
    main = [r for r in records if r["tag"] == target.tag]
    errors = lines_with("SDK-ERROR", output, target.tag)
    run.add(tid, sdk, "*", "sdk_200", checks.transport(main, errors))
    accepted = any(200 <= (r.get("status") or 0) < 300 and r["method"] != "OPTIONS" for r in main)

    if accepted:
        wait_for_events(store, info["project_id"], target.scenarios, timeout=30)
    release = f"{target.case.name}@1.0.0"
    for scenario in target.scenarios:
        sid = scenario["id"]
        expected = int(scenario.get("count", 1))
        issues = store.issues(info["project_id"], scenario.get("title"))
        if not issues:
            others = store.issues(info["project_id"])
            stored = store.project_event_count(info["project_id"])
            if not accepted:
                reason = "the SDK got no 2xx, so rustybar stored nothing"
            else:
                titles = "; ".join(repr(i["title"]) for i in others[:3])
                reason = f"{stored} events and {len(others)} issues in the project" + (f" ({titles})" if titles else "")
            run.add(tid, sdk, sid, "issue", checks.Result(checks.FAIL, f"No issue with {scenario.get('title')!r}: {reason}."))
            dependent = [n for n in ("stacktrace", "context", "pii") if scenario.get(n, n != "stacktrace")]
            if expected > 1:
                dependent.append("dedupe")
            for name in dependent:
                run.add(tid, sdk, sid, name, checks.Result(checks.FAIL, "no issue (see the issue check)"))
            continue
        issue = issues[0]
        events = store.events(issue["id"], limit=1)
        if not events:
            run.add(tid, sdk, sid, "issue", checks.Result(checks.FAIL, f"The issue {issue['id']} has no events."))
            continue
        event = events[0]
        run.add(tid, sdk, sid, "issue", checks.issue_fields(issue, event, scenario, ENVIRONMENT, release))
        if scenario.get("stacktrace"):
            run.add(tid, sdk, sid, "stacktrace", checks.stacktrace(event, scenario["stacktrace"]))
        run.add(tid, sdk, sid, "context", checks.context(event, scenario))
        if scenario.get("pii", True):
            run.add(tid, sdk, sid, "pii", checks.pii(event, list(secret.values())))
        if expected > 1:
            run.add(tid, sdk, sid, "dedupe", checks.count(issues, expected, store.event_count(issue["id"])))

    if target.rate_limit:
        limited = [r for r in records if r["tag"] == f"{target.tag}.limited"]
        run.add(tid, sdk, "burst", "rate_limit", checks.rate_limit(limited, target.sdk_gap))


def new_project(instance: Instance, store: DbStore, name: str) -> Project:
    project = instance.create_project(name)
    project.rollbar_client_token = store.add_rollbar_client_token(project.id)
    return project


def run_cases(run: Run, store: DbStore, instance: Instance, targets: list[plan.Target], images: dict[str, tuple[str, str | None]]) -> None:
    secret = {
        "password": f"rbc-password-{secrets.token_hex(6)}",
        "cookie": f"rbc-cookie-{secrets.token_hex(6)}",
        "token": f"rbc-token-{secrets.token_hex(6)}",
    }
    by_case: dict[str, list[plan.Target]] = {}
    for target in targets:
        by_case.setdefault(target.case.name, []).append(target)

    infos: dict[str, dict[str, Any]] = {}
    log(f"Create the projects of {len(targets)} targets.")
    for target in targets:
        project = new_project(instance, store, f"compat {target.tag}")
        info = target_endpoints(target, project, target.tag)
        info.update({"id": target.id, "tag": target.tag, "mode": target.mode, "axes": target.axes, "limited": None})
        if target.rate_limit:
            limited = new_project(instance, store, f"compat {target.tag} limited")
            store.set_key_rate_limit(limited.id, KEY_RATE_LIMIT)
            info["limited"] = target_endpoints(target, limited, f"{target.tag}.limited")
        infos[target.id] = info
    log("Wait 7 s, so that the ingest reloads its key cache.")
    time.sleep(7)

    for case_name, case_targets in by_case.items():
        case = case_targets[0].case
        image, build_error = images[case_name]
        if build_error:
            for target in case_targets:
                run.add(target.id, target.sdk, "*", "case_run", checks.Result(checks.FAIL, f"The case image did not build: {build_error[-300:]}"))
            continue
        env = case_environment(case, [infos[t.id] for t in case_targets], secret)
        code, output = run_case_container(run, case, image, env)
        for line in lines_with("COMPAT-VERSION", output):
            package, _, version = line.partition(" ")
            run.versions.setdefault(case_name, {})[package] = version.strip()
        records = read_proxy_log(run)
        for target in case_targets:
            check_target(run, store, target, infos[target.id], output, records, secret)
            failures = lines_with("COMPAT-FAIL", output, target.tag)
            if code != 0 or failures:
                detail = failures[0] if failures else f"exit code {code}, see case-{case_name}.log"
                run.add(target.id, target.sdk, "*", "case_run", checks.Result(checks.FAIL, f"The case container failed: {detail}"))


# Report ----------------------------------------------------------------------


def summarize(rows: list[Row]) -> list[dict[str, Any]]:
    table: dict[str, dict[str, Any]] = {}
    rank = {checks.SKIP: 0, checks.PASS: 1, checks.GAP: 2, checks.FAIL: 3}
    for row in rows:
        entry = table.setdefault(row.target, {"target": row.target, "sdk": row.sdk, "cells": {}, "failures": []})
        current = entry["cells"].get(row.check)
        if current is None or rank[row.status] > rank[current]:
            entry["cells"][row.check] = row.status
        if row.status == checks.FAIL:
            entry["failures"].append(f"{row.check} ({row.scenario}): {row.message}")
    return list(table.values())


def markdown(run: Run) -> str:
    summary = summarize(run.rows)
    columns = [c for c in ["install", "healthz", "healthz_full", "proxy_log", "db_read", *CHECK_NAMES, "case_run"] if any(c in s["cells"] for s in summary)]
    symbol = {checks.PASS: "pass", checks.FAIL: "**FAIL**", checks.SKIP: "skip", checks.GAP: "gap", None: "-"}
    lines = [
        f"Image: `{run.image}`. SDK versions: {'latest' if run.latest else 'pinned (compat/versions.lock)'}. Start: {run.started}.",
        "",
        "| Target | SDK | " + " | ".join(columns) + " |",
        "|---|---|" + "---|" * len(columns),
    ]
    for entry in summary:
        cells = [symbol[entry["cells"].get(c)] for c in columns]
        lines.append(f"| {entry['target']} | {entry['sdk']} | " + " | ".join(cells) + " |")
    passed = sum(1 for e in summary if not e["failures"])
    lines += ["", f"{passed} of {len(summary)} targets pass every check.", ""]
    failed = [e for e in summary if e["failures"]]
    if failed:
        lines += ["<details><summary>Failure messages</summary>", ""]
        for entry in failed:
            lines.append(f"- **{entry['target']}**")
            for failure in list(dict.fromkeys(entry["failures"]))[:8]:
                lines.append(f"  - {failure}")
        lines += ["", "</details>", ""]
    gaps = [r for r in run.rows if r.status == checks.GAP]
    if gaps:
        lines += ["Known SDK gaps (not a failure of rustybar):", ""]
        for row in gaps:
            lines.append(f"- {row.target}, {row.check}: {row.message}")
        lines.append("")
    if run.versions:
        lines += ["SDK versions that the cases reported:", ""]
        for case, versions in sorted(run.versions.items()):
            lines.append(f"- {case}: " + ", ".join(f"`{p} {v}`" for p, v in sorted(versions.items())))
    for note in run.notes:
        lines.append(f"\nNote: {note}")
    return "\n".join(lines) + "\n"


def write_results(run: Run) -> None:
    data = {
        "image": run.image,
        "latest": run.latest,
        "started": run.started,
        "versions": run.versions,
        "rows": [asdict(r) for r in run.rows],
        "summary": summarize(run.rows),
        "notes": run.notes,
    }
    (run.out / "results.json").write_text(json.dumps(data, indent=2))
    (run.out / "results.md").write_text(markdown(run))


# Main ------------------------------------------------------------------------


def parse_args(argv: list[str]) -> argparse.Namespace:
    parser = argparse.ArgumentParser(prog="compat/run.sh", description="Run the SDK compat suite against a rustybar image.")
    parser.add_argument("filters", nargs="*", help="case names or target prefixes, for example php-sentry or browser/sentry-vue")
    parser.add_argument("--image", default=os.environ.get("RUSTYBAR_IMAGE", "rustybar-compat:local"), help="the rustybar image to test")
    parser.add_argument("--build", action="store_true", help="build the rustybar image from this repo first")
    parser.add_argument("--latest", action="store_true", help="install the latest SDK versions, not the pinned versions")
    parser.add_argument("--keep", action="store_true", help="do not stop the stack at the end")
    parser.add_argument("--capture", action="store_true", help="save the first request bodies of each target in <out>/proxy/bodies")
    parser.add_argument("--list", action="store_true", help="list the targets and stop")
    parser.add_argument("--out", default=os.environ.get("COMPAT_OUT"), help="the folder for the logs and the results")
    return parser.parse_args(argv)


def main(argv: list[str]) -> int:
    args = parse_args(argv)
    cases = plan.load_cases(COMPAT / "cases")
    all_targets = [t for case in cases for t in plan.expand(case)]
    targets = plan.select(all_targets, args.filters)
    if args.list:
        for target in all_targets:
            print(f"{target.id:50} {target.sdk}")
        return 0
    if args.filters and not targets:
        log(f"No target matches {' '.join(args.filters)}. Run with --list to see the targets.")
        return 2
    if not shutil.which("docker"):
        log("Docker is not on the PATH. Install Docker to run the compat suite.")
        return 2

    stamp = dt.datetime.now().strftime("%Y%m%d-%H%M%S")
    out = Path(args.out) if args.out else COMPAT / ".results" / stamp
    out.mkdir(parents=True, exist_ok=True)
    run = Run(out=out.resolve(), image=args.image, latest=args.latest, capture=args.capture)
    code = 0
    try:
        if args.build:
            log(f"Build the rustybar image {args.image} from {REPO}.")
            sh(["docker", "build", "-t", args.image, "--target", "app", str(REPO)], timeout=3600)
        run_targets = [t for t in targets if t.case.kind == "container"]
        start_stack(run)
        builds: dict[str, tuple[str, str | None]] = {}
        case_list = list({t.case.name: t.case for t in run_targets}.values())
        if case_list:
            log(f"Build {len(case_list)} case images.")
            with concurrent.futures.ThreadPoolExecutor(max_workers=3) as pool:
                for case, result in zip(case_list, pool.map(lambda c: build_case(c, args.latest), case_list)):
                    builds[case.name] = result
                    if result[1]:
                        log(f"The image of {case.name} did not build.")
        ready = wait_ready()
        log(f"rustybar answers on /up ({ready:.0f} s after the case builds).")
        envelope = install()
        store = DbStore(DockerSqlite(CORE))
        harness_checks(run, envelope, store, ready)
        if run_targets:
            run_cases(run, store, Instance(docker_artisan(CORE)), run_targets, builds)
    except (SuiteError, StoreError) as error:
        log(str(error))
        run.notes.append(f"The suite stopped: {error}")
        code = 2
    finally:
        write_results(run)
        if not args.keep:
            stop_stack(run)
    print(markdown(run))
    log(f"The logs and the results are in {run.out}.")
    if code:
        return code
    return 0 if all(r.status != checks.FAIL for r in run.rows) else 1


if __name__ == "__main__":
    sys.exit(main(sys.argv[1:]))
