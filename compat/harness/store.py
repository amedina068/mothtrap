"""The read layer of the compat suite.

This module is the only code that knows where the results of rustybar are.
Today it reads the database inside the rustybar container with the sqlite3
CLI, and it decodes events.payload. When /api/v1 exists, a second class with
the same methods as DbStore can read the API, and no check must change.

The column names come from docs/schema.md. The payload shape comes from
docs/event-model.md. EventView reads the Sentry-like shape and some
alternative names, so that a small change of the model does not break every
case.
"""

from __future__ import annotations

import gzip
import json
import secrets
import subprocess
import urllib.parse
import zlib
from dataclasses import dataclass
from typing import Any


class PayloadError(Exception):
    pass


class StoreError(Exception):
    pass


def _zstd_decompress(data: bytes) -> bytes:
    try:
        from compression import zstd  # Python 3.14 and later

        return zstd.decompress(data)
    except ImportError:
        pass
    try:
        result = subprocess.run(["zstd", "-dc"], input=data, capture_output=True, check=True)
        return result.stdout
    except (OSError, subprocess.CalledProcessError) as error:
        raise PayloadError("The payload is zstd, but this Python has no zstd module and no zstd CLI.") from error


def decode_payload(blob: bytes | str) -> dict[str, Any]:
    """Decodes one events.payload value: gzip, zlib, zstd or plain JSON.

    The sqlite3 CLI returns a blob as hex text (the query uses hex()).
    """
    if isinstance(blob, str):
        try:
            blob = bytes.fromhex(blob)
        except ValueError:
            blob = blob.encode()
    data = blob
    if data[:2] == b"\x1f\x8b":
        data = gzip.decompress(data)
    elif data[:4] == b"\x28\xb5\x2f\xfd":
        data = _zstd_decompress(data)
    elif data[:1] == b"\x78":
        try:
            data = zlib.decompress(data)
        except zlib.error:
            pass
    try:
        value = json.loads(data)
    except (UnicodeDecodeError, json.JSONDecodeError) as error:
        raise PayloadError(f"events.payload is not gzip JSON. The first bytes are {blob[:8].hex()}.") from error
    if not isinstance(value, dict):
        raise PayloadError("events.payload is JSON, but it is not an object.")
    return value


def _first(mapping: Any, *keys: str) -> Any:
    if not isinstance(mapping, dict):
        return None
    for key in keys:
        if mapping.get(key) not in (None, "", [], {}):
            return mapping[key]
    return None


def _values(value: Any) -> list[Any]:
    """Sentry writes some lists as {"values": [...]}."""
    if isinstance(value, dict) and isinstance(value.get("values"), list):
        return value["values"]
    if isinstance(value, list):
        return value
    return []


class EventView:
    """One stored event: the row of the events table, its tags and its payload."""

    def __init__(self, payload: dict[str, Any], row: dict[str, Any], tags: list[dict[str, Any]]):
        self.payload = payload
        self.row = row
        self._tags = tags

    def text(self) -> str:
        """The full payload as JSON text, for the PII search."""
        return json.dumps(self.payload, ensure_ascii=False)

    def exceptions(self) -> list[dict[str, Any]]:
        value = _first(self.payload, "exception", "exceptions")
        if value is None and isinstance(self.payload.get("body"), dict):
            # A Rollbar body that the ingest did not normalize.
            body = self.payload["body"]
            if isinstance(body.get("trace"), dict):
                return [body["trace"]]
            return _values(body.get("trace_chain"))
        return [e for e in _values(value) if isinstance(e, dict)]

    def frames(self) -> list[dict[str, Any]]:
        """The frames of the last exception (the one that the code threw), oldest first."""
        for exception in reversed(self.exceptions()):
            stacktrace = _first(exception, "stacktrace", "stack_trace")
            frames = _first(stacktrace, "frames") if isinstance(stacktrace, dict) else None
            frames = frames or _first(exception, "frames")
            if frames:
                return [self._frame(f) for f in frames if isinstance(f, dict)]
        stacktrace = _first(self.payload, "stacktrace")
        if isinstance(stacktrace, dict) and stacktrace.get("frames"):
            return [self._frame(f) for f in stacktrace["frames"] if isinstance(f, dict)]
        return []

    @staticmethod
    def _frame(frame: dict[str, Any]) -> dict[str, Any]:
        context = frame.get("context_line")
        if context is None and isinstance(frame.get("code"), str):
            context = frame["code"]  # Rollbar
        return {
            "function": _first(frame, "function", "method") or "",
            "filename": _first(frame, "filename", "abs_path", "module") or "",
            "lineno": _first(frame, "lineno", "line"),
            "in_app": frame.get("in_app"),
            "context_line": context,
            "pre_context": frame.get("pre_context") or [],
            "post_context": frame.get("post_context") or [],
        }

    def breadcrumbs(self) -> list[dict[str, Any]]:
        crumbs = _first(self.payload, "breadcrumbs", "telemetry")
        return [c for c in _values(crumbs) if isinstance(c, dict)]

    def breadcrumb_messages(self) -> list[str]:
        """One text line for each breadcrumb: the category, the message and the URL."""
        lines = []
        for crumb in self.breadcrumbs():
            parts = [crumb.get("category") or crumb.get("type") or ""]
            body = crumb.get("body") if isinstance(crumb.get("body"), dict) else {}
            data = crumb.get("data") if isinstance(crumb.get("data"), dict) else {}
            # A Rollbar telemetry event of another type keeps its text in data.message.
            message = crumb.get("message") or body.get("message") or data.get("message")
            if message:
                parts.append(str(message))
            url = data.get("url") or body.get("url")
            if url:
                parts.append(str(url))
            lines.append(" ".join(p for p in parts if p))
        return lines

    def tags(self) -> dict[str, str]:
        if self._tags:
            return {str(t["key"]): str(t["value"]) for t in self._tags}
        raw = self.payload.get("tags")
        if isinstance(raw, dict):
            return {str(k): str(v) for k, v in raw.items()}
        result = {}
        for item in raw or []:
            if isinstance(item, (list, tuple)) and len(item) == 2:
                result[str(item[0])] = str(item[1])
            elif isinstance(item, dict) and "key" in item:
                result[str(item["key"])] = str(item.get("value"))
        return result

    def user(self) -> dict[str, Any]:
        return _first(self.payload, "user", "person") or {}

    def user_id(self) -> str | None:
        value = self.row.get("user_id") or self.user().get("id")
        return None if value is None else str(value)

    def request(self) -> dict[str, Any]:
        return _first(self.payload, "request") or {}


@dataclass
class Project:
    """A project with the values that an SDK needs, from connectionDetails() of the app."""

    id: int
    slug: str
    dsn: str
    rollbar_endpoint: str
    rollbar_item_url: str
    rollbar_token: str
    rollbar_client_token: str = ""


def route_through_proxy(url: str, tag: str, mode: str) -> str:
    """Puts /c/<tag>/<mode> after the host of a URL, so that the SDK sends through the proxy.

    http://key@rustybar:8080/7       -> http://key@rustybar:8080/c/<tag>/<mode>/7
    http://rustybar:8080/api/1/item/ -> http://rustybar:8080/c/<tag>/<mode>/api/1/item/
    """
    parts = urllib.parse.urlsplit(url)
    return urllib.parse.urlunsplit(parts._replace(path=f"/c/{tag}/{mode}{parts.path}"))


class Instance:
    """Runs the agent CLI of the app (rustybar <command> --json) in the rustybar container."""

    def __init__(self, artisan):
        self.artisan = artisan

    def create_project(self, name: str, platform: str | None = None) -> Project:
        # The compat suite tests the Sentry and Rollbar SDKs, so each project needs the legacy keys.
        args = ["project:create", f"--name={name}", "--legacy-keys"]
        if platform:
            args.append(f"--platform={platform}")
        envelope = self.artisan(args + ["--json"])
        if not envelope.get("ok"):
            errors = "; ".join(f"{e.get('code')}: {e.get('message')}" for e in envelope.get("errors") or [])
            raise StoreError(f"project:create failed: {errors or envelope}")
        project = envelope["data"]["project"]
        rollbar = project.get("rollbar") or {}
        return Project(
            id=int(project["id"]),
            slug=str(project.get("slug", "")),
            dsn=str(project.get("dsn") or ""),
            rollbar_endpoint=str(rollbar.get("endpoint") or ""),
            rollbar_item_url=str(rollbar.get("item_url") or ""),
            rollbar_token=str(rollbar.get("access_token") or ""),
        )


def docker_artisan(container: str):
    """A CLI runner for Instance: rustybar <args> in the container, JSON on stdout."""

    def run(args: list[str]) -> dict[str, Any]:
        result = subprocess.run(
            ["docker", "exec", container, "rustybar", *args], capture_output=True, text=True, timeout=120
        )
        try:
            return json.loads(result.stdout)
        except json.JSONDecodeError as error:
            raise StoreError(
                f"rustybar {args[0]} did not write JSON (exit {result.returncode}): {(result.stdout + result.stderr)[:300]}"
            ) from error

    return run


def quote(value: Any) -> str:
    if value is None:
        return "NULL"
    if isinstance(value, bool):
        return "1" if value else "0"
    if isinstance(value, int):
        return str(value)
    return "'" + str(value).replace("'", "''") + "'"


class LocalSqlite:
    """Runs SQL on a sqlite3 connection. The unit tests use it."""

    def __init__(self, connection):
        self.connection = connection

    def query(self, sql: str) -> list[dict[str, Any]]:
        cursor = self.connection.execute(sql)
        names = [c[0] for c in cursor.description or []]
        return [dict(zip(names, row)) for row in cursor.fetchall()]

    def execute(self, sql: str) -> None:
        self.connection.executescript(sql)


class DockerSqlite:
    """Runs SQL with the sqlite3 CLI inside the rustybar container."""

    def __init__(self, container: str, database: str = "/data/database.sqlite"):
        self.container = container
        self.database = database

    def _run(self, args: list[str], sql: str) -> str:
        command = ["docker", "exec", "-i", self.container, "sqlite3", *args, "-cmd", ".timeout 5000", self.database]
        result = subprocess.run(command, input=sql, capture_output=True, text=True, timeout=60)
        if result.returncode != 0:
            raise StoreError(f"sqlite3 in {self.container} failed: {result.stderr.strip()}")
        return result.stdout

    def query(self, sql: str) -> list[dict[str, Any]]:
        output = self._run(["-json"], sql).strip()
        return json.loads(output) if output else []

    def execute(self, sql: str) -> None:
        self._run([], sql)


class DbStore:
    """Adds keys, sets key rate limits, and reads the issues and events of rustybar."""

    def __init__(self, sql):
        self.sql = sql

    # Setup -------------------------------------------------------------

    def add_rollbar_client_token(self, project_id: int) -> str:
        """Adds a post_client_item token for rollbar.js, as the keys page of the dashboard does."""
        token = secrets.token_hex(16)
        self.sql.execute(
            "insert into project_keys (project_id, name, kind, public_key, scope, is_active, created_at, updated_at) "
            f"values ({int(project_id)}, 'Compat browser token', 'rollbar', {quote(token)}, 'post_client_item', 1, "
            "datetime('now'), datetime('now'));"
        )
        return token

    def set_key_rate_limit(self, project_id: int, per_minute: int) -> None:
        self.sql.execute(
            f"update project_keys set rate_limit_per_minute = {int(per_minute)}, updated_at = datetime('now') "
            f"where project_id = {int(project_id)};"
        )

    # Reads -------------------------------------------------------------

    def issues(self, project_id: int, title_contains: str | None = None) -> list[dict[str, Any]]:
        where = f"project_id = {int(project_id)}"
        if title_contains:
            where += f" and instr(title, {quote(title_contains)}) > 0"
        return self.sql.query(f"select * from issues where {where} order by id")

    def event_count(self, issue_id: int) -> int:
        rows = self.sql.query(f"select count(*) as n from events where issue_id = {int(issue_id)}")
        return int(rows[0]["n"]) if rows else 0

    def project_event_count(self, project_id: int) -> int:
        rows = self.sql.query(f"select count(*) as n from events where project_id = {int(project_id)}")
        return int(rows[0]["n"]) if rows else 0

    def events(self, issue_id: int, limit: int = 3) -> list[EventView]:
        rows = self.sql.query(
            "select id, project_id, issue_id, event_id, environment, release, level, platform, user_id, "
            f"hex(payload) as payload from events where issue_id = {int(issue_id)} order by id limit {int(limit)}"
        )
        views = []
        for row in rows:
            tags = self.sql.query(f"select key, value from event_tags where event_id = {int(row['id'])} order by id")
            payload = decode_payload(row.pop("payload") or "")
            views.append(EventView(payload, row, tags))
        return views
