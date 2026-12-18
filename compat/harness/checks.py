"""The checks of section 10 of the plan.

Each function returns one Result. A failed check has a message that names
the SDK request, the expected value and the actual value, so that a reader
of the table knows what to fix.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Iterable

from harness.store import EventView

PASS, FAIL, SKIP = "pass", "fail", "skip"
# A known limit of the SDK, not of Mothtrap. The case file names it. It does not fail the run.
GAP = "gap"


@dataclass
class Result:
    status: str
    message: str = ""


def _ok(status: int | None) -> bool:
    return status is not None and 200 <= status < 300


def _sends(records: Iterable[dict[str, Any]]) -> list[dict[str, Any]]:
    """The requests that carry events. A CORS preflight carries no event."""
    return [r for r in records if r.get("method") != "OPTIONS"]


def _short(text: Any, limit: int = 160) -> str:
    text = " ".join(str(text or "").split())
    return text if len(text) <= limit else text[: limit - 3] + "..."


def transport(records: list[dict[str, Any]], sdk_errors: list[str]) -> Result:
    """The SDK got 2xx for each request, and it logged no error."""
    if not records:
        return Result(FAIL, "The SDK sent no request to Mothtrap.")
    problems = []
    if not _sends(records):
        problems.append("the browser sent only the CORS preflight, and it blocked the POST")
    for r in records:
        if r.get("error"):
            problems.append(f"the proxy could not reach Mothtrap for {r['method']} {r['path']}: {r['error']}")
        elif not _ok(r.get("status")):
            body = (r.get("resp") or {}).get("body")
            line = f"the SDK got {r.get('status')} from {r['method']} {r['path']}"
            problems.append(line + (f" ({_short(body)})" if body else ""))
    if problems:
        # The preflight line explains the others, so it comes last.
        problems.sort(key=lambda p: p.startswith("the browser sent only"))
        unique = list(dict.fromkeys(problems))
        more = f" (and {len(unique) - 3} more)" if len(unique) > 3 else ""
        return Result(FAIL, "; ".join(unique[:3]) + more)
    if sdk_errors:
        return Result(FAIL, f"The SDK logged an error: {_short(sdk_errors[0])}")
    return Result(PASS, f"{len(_sends(records))} requests, all 2xx")


def rate_limit(records: list[dict[str, Any]], sdk_gap: str = "") -> Result:
    """After a 429, the SDK sends nothing until Retry-After is over.

    sdk_gap names a known SDK that does not read Retry-After. Then the check
    needs only the 429 with Retry-After from Mothtrap.
    """
    sends = sorted(_sends(records), key=lambda r: r["ts"])
    first = next((r for r in sends if r.get("status") == 429), None)
    if first is None:
        statuses = sorted({str(r.get("status")) for r in sends}) or ["none"]
        return Result(FAIL, f"Mothtrap sent no 429 to the rate-limited key (statuses: {', '.join(statuses)}).")
    retry_after = (first.get("resp") or {}).get("retry_after")
    try:
        seconds = float(retry_after)
    except (TypeError, ValueError):
        return Result(FAIL, f"The 429 from {first['path']} has no valid Retry-After header ({retry_after!r}).")
    window_end = first["ts"] + seconds
    early = [r for r in sends if first["ts"] < r["ts"] < window_end]
    if early and sdk_gap:
        return Result(
            GAP,
            f"Mothtrap sent 429 with Retry-After {seconds:g} s. The SDK sent {len(early)} more requests in the "
            f"window: {sdk_gap}",
        )
    if early:
        return Result(
            FAIL,
            f"The SDK sent {len(early)} more requests in the Retry-After window of {seconds:g} s "
            f"(the first after {early[0]['ts'] - first['ts']:.1f} s).",
        )
    return Result(PASS, f"429 with Retry-After {seconds:g} s, then no request in the window")


def issue_fields(issue: dict[str, Any], event: EventView, expect: dict[str, Any], environment: str, release: str) -> Result:
    problems = []
    title = issue.get("title") or ""
    if expect.get("title") and expect["title"] not in title:
        problems.append(f"title is {title!r}, expected it to contain {expect['title']!r}")
    culprit = issue.get("culprit") or ""
    wanted = expect.get("culprit")
    options = [wanted] if isinstance(wanted, str) else list(wanted or [])
    if options and not any(option in culprit for option in options):
        shown = " or ".join(repr(o) for o in options)
        problems.append(f"culprit is {culprit!r}, expected it to contain {shown}")
    level = issue.get("level")
    if expect.get("level") and level != expect["level"]:
        problems.append(f"level is {level!r}, expected {expect['level']!r}")
    if environment and event.row.get("environment") != environment:
        problems.append(f"environment is {event.row.get('environment')!r}, expected {environment!r}")
    if release and expect.get("release", True) and event.row.get("release") != release:
        problems.append(f"release is {event.row.get('release')!r}, expected {release!r}")
    if problems:
        return Result(FAIL, "; ".join(problems))
    return Result(PASS)


def stacktrace(event: EventView, expect: dict[str, Any]) -> Result:
    frames = event.frames()
    if not frames:
        return Result(FAIL, "The event has no frames.")
    function = expect.get("function", "")
    matches = [f for f in frames if function in f["function"]]
    if not matches:
        names = ", ".join(f["function"] for f in frames[-5:])
        return Result(FAIL, f"No frame has the function {function!r}. The last frames are: {names}.")
    frame = matches[-1]
    if frame["in_app"] is not True:
        return Result(FAIL, f"The frame {frame['function']!r} has in_app {frame['in_app']!r}, expected true.")
    if expect.get("vendor_frames") and not any(f["in_app"] is False for f in frames):
        return Result(FAIL, "No frame has in_app false. Expected the framework frames to be not in-app.")
    context = expect.get("context")
    if context and context not in (frame["context_line"] or ""):
        return Result(
            FAIL,
            f"The frame {frame['function']!r} has no source context with {context!r} "
            f"(context_line is {frame['context_line']!r}).",
        )
    return Result(PASS, f"{len(frames)} frames")


def context(event: EventView, expect: dict[str, Any]) -> Result:
    wanted = {k: expect.get(k) for k in ("breadcrumbs", "tags", "user", "request") if expect.get(k)}
    if not wanted:
        return Result(SKIP, "The scenario expects no context.")
    problems = []
    crumbs = event.breadcrumb_messages()
    for text in wanted.get("breadcrumbs") or []:
        if not any(text in line for line in crumbs):
            problems.append(f"no breadcrumb with {text!r} (got {len(crumbs)}: {_short('; '.join(crumbs[-4:]), 120)})")
    tags = event.tags()
    for key, value in (wanted.get("tags") or {}).items():
        if tags.get(key) != value:
            problems.append(f"tag {key} is {tags.get(key)!r}, expected {value!r}")
    if wanted.get("user") and event.user_id() != wanted["user"]:
        problems.append(f"user id is {event.user_id()!r}, expected {wanted['user']!r}")
    request = event.request()
    for key, value in (wanted.get("request") or {}).items():
        actual = request.get(key)
        if key == "url":
            if value not in str(actual or ""):
                problems.append(f"request url is {actual!r}, expected it to contain {value!r}")
        elif str(actual or "").upper() != str(value).upper():
            problems.append(f"request {key} is {actual!r}, expected {value!r}")
    if problems:
        return Result(FAIL, "; ".join(problems))
    return Result(PASS)


def _find_paths(value: Any, needle: str, path: str = "") -> list[str]:
    if isinstance(value, dict):
        found = []
        for key, item in value.items():
            found += _find_paths(item, needle, f"{path}.{key}" if path else str(key))
        return found
    if isinstance(value, list):
        found = []
        for index, item in enumerate(value):
            found += _find_paths(item, needle, f"{path}[{index}]")
        return found
    return [path or "(root)"] if isinstance(value, str) and needle in value else []


def pii(event: EventView, secrets: list[str]) -> Result:
    """The scrubber removed each secret value that the case sent."""
    leaks = []
    for secret in secrets:
        if secret and secret in event.text():
            paths = _find_paths(event.payload, secret) or ["(a key)"]
            leaks.append(f"{secret[:10]}... is in {', '.join(paths[:3])}")
    if leaks:
        return Result(FAIL, "The stored event has a secret: " + "; ".join(leaks))
    return Result(PASS)


def count(issues: list[dict[str, Any]], expected: int, events_stored: int) -> Result:
    """N equal errors make 1 issue with times_seen N."""
    if len(issues) != 1:
        counts = ", ".join(str(i.get("times_seen")) for i in issues)
        return Result(FAIL, f"{expected} equal errors made {len(issues)} issues (times_seen: {counts}), expected 1.")
    seen = int(issues[0].get("times_seen") or 0)
    if seen != expected or events_stored != expected:
        return Result(FAIL, f"times_seen is {seen} and {events_stored} events are stored, expected {expected}.")
    return Result(PASS, f"1 issue, times_seen {seen}")


def public_health(status: int | None, body: Any) -> Result:
    """GET /healthz from outside the container answers only {"status":"ok"} (docs/ingest-health.md)."""
    problems = []
    if status != 200:
        problems.append(f"the status code is {status}, expected 200")
    if body != {"status": "ok"}:
        extra = sorted(set(body) - {"status"}) if isinstance(body, dict) else []
        problems.append(f"the body is {str(body)[:120]}, expected only {{\"status\":\"ok\"}}")
        if extra:
            problems.append(f"the public answer shows {', '.join(extra)}")
    if problems:
        return Result(FAIL, "GET /healthz through the proxy: " + "; ".join(problems))
    return Result(PASS, 'public answer {"status":"ok"}')


def health(status: int | None, body: Any) -> Result:
    """GET /healthz on 127.0.0.1:8080 answers the full JSON of docs/ingest-health.md."""
    body = body if isinstance(body, dict) else {}
    ingest = body.get("ingest") if isinstance(body.get("ingest"), dict) else {}
    spool = ingest.get("spool") if isinstance(ingest.get("spool"), dict) else {}
    problems = []
    if status != 200:
        problems.append(f"the status code is {status}, expected 200")
    if body.get("status") != "ok":
        problems.append(f"status is {body.get('status')!r}, expected 'ok'")
    if (body.get("database") or {}).get("status") != "ok":
        problems.append(f"database.status is {(body.get('database') or {}).get('status')!r}, expected 'ok'")
    if spool.get("full") is not False:
        problems.append(f"ingest.spool.full is {spool.get('full')!r}, expected false")
    for key in ("last_minute", "totals"):
        if not isinstance(ingest.get(key), dict):
            problems.append(f"ingest.{key} is missing")
    if problems:
        return Result(FAIL, "GET /healthz: " + "; ".join(problems))
    return Result(PASS, f"ok, version {body.get('version')}, {spool.get('pending_events', 0)} pending events")
