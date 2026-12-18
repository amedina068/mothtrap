"""A recording HTTP proxy between the SDKs and Mothtrap.

The SDKs send to this proxy, and the proxy sends each request to Mothtrap.
It writes one JSON line for each request: the route, the request headers that
matter, the status, Retry-After and the start of the response body. The checks
read this log to say "the SDK got 404 from POST /api/3/envelope/".

The first two path parts select the log tag and the mode:

    /c/<tag>/<mode>/api/3/envelope/  ->  /api/3/envelope/ on Mothtrap

The modes change the request before the proxy sends it:

    plain      no change
    gzip       compress the body with gzip (Content-Encoding: gzip)
    br         compress the body with brotli (Content-Encoding: br)
    textplain  set Content-Type: text/plain;charset=UTF-8

A browser cannot set Content-Encoding on a request with no CORS preflight,
so the proxy does the compression. The browser still sends the real SDK
request, with its CORS headers, through the proxy.

Run: python3 proxy.py  (UPSTREAM=mothtrap-core:8080 LISTEN=0.0.0.0:8080 LOG=/log/requests.jsonl)
Set CAPTURE_DIR to save the first request bodies of each tag, to debug a case.
"""

from __future__ import annotations

import gzip
import http.client
import json
import os
import sys
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from typing import Callable

try:
    import brotli  # type: ignore
except ImportError:  # The unit tests run on hosts with no brotli module.
    brotli = None

MODES = {"plain", "gzip", "br", "textplain"}
# The proxy keeps the Host header of the SDK (http://mothtrap:8080, the host
# of APP_URL), because Laravel answers 400 to an unknown host.
HOP_HEADERS = {"connection", "keep-alive", "transfer-encoding", "te", "trailer", "upgrade", "proxy-connection"}


def split_prefix(path: str) -> tuple[str, str, str]:
    """Returns (tag, mode, path for Mothtrap)."""
    if not path.startswith("/c/"):
        return "-", "plain", path
    parts = path.split("/", 4)  # ['', 'c', tag, mode, rest]
    if len(parts) < 4:
        return "-", "plain", path
    tag = parts[2]
    rest = parts[4] if len(parts) > 4 else ""
    if parts[3] in MODES:
        return tag, parts[3], "/" + rest
    return tag, "plain", "/" + parts[3] + ("/" + rest if len(parts) > 4 else "")


def transform(mode: str, headers: dict[str, str], body: bytes) -> tuple[dict[str, str], bytes]:
    headers = dict(headers)
    has_encoding = any(k.lower() == "content-encoding" for k in headers)
    if mode == "gzip" and body and not has_encoding:
        headers["Content-Encoding"] = "gzip"
        body = gzip.compress(body)
    elif mode == "br" and body and not has_encoding:
        if brotli is None:
            raise RuntimeError("The br mode needs the brotli module.")
        headers["Content-Encoding"] = "br"
        body = brotli.compress(body)
    elif mode == "textplain":
        headers = {k: v for k, v in headers.items() if k.lower() != "content-type"}
        headers["Content-Type"] = "text/plain;charset=UTF-8"
    return headers, body


def readable(data: bytes, encoding: str | None) -> str:
    """The start of a body as text, for the log. It decodes gzip and br."""
    try:
        if (encoding or "").lower() == "gzip" or data[:2] == b"\x1f\x8b":
            data = gzip.decompress(data)
        elif (encoding or "").lower() == "br" and brotli is not None:
            data = brotli.decompress(data)
    except Exception:  # noqa: BLE001 - the log shows the raw bytes then
        pass
    return data[:400].decode("utf-8", "replace")


def _header(headers: dict[str, str], name: str) -> str | None:
    for key, value in headers.items():
        if key.lower() == name:
            return value
    return None


def make_server(
    listen: tuple[str, int], upstream: str, write: Callable[[dict], None], capture_dir: str | None = None
) -> ThreadingHTTPServer:
    """capture_dir: when set, the proxy saves the first 5 request bodies of each tag there, decoded."""
    host, _, port = upstream.partition(":")
    captured: dict[str, int] = {}
    capture_lock = threading.Lock()

    def capture(tag: str, body: bytes, encoding: str | None) -> None:
        if not capture_dir or not body:
            return
        with capture_lock:
            number = captured.get(tag, 0) + 1
            captured[tag] = number
        if number > 5:
            return
        try:
            if (encoding or "").lower() == "gzip":
                body = gzip.decompress(body)
            elif (encoding or "").lower() == "br" and brotli is not None:
                body = brotli.decompress(body)
        except Exception:  # noqa: BLE001 - save the raw body then
            pass
        with open(os.path.join(capture_dir, f"{tag}-{number}.body"), "wb") as handle:
            handle.write(body)

    class Handler(BaseHTTPRequestHandler):
        protocol_version = "HTTP/1.1"

        def _read_body(self) -> bytes:
            if (self.headers.get("Transfer-Encoding") or "").lower() == "chunked":
                chunks = []
                while True:
                    size = int(self.rfile.readline().split(b";")[0].strip() or b"0", 16)
                    if size == 0:
                        self.rfile.readline()
                        break
                    chunks.append(self.rfile.read(size))
                    self.rfile.readline()
                return b"".join(chunks)
            length = int(self.headers.get("Content-Length") or 0)
            return self.rfile.read(length) if length else b""

        def _forward(self) -> None:
            started = time.time()
            tag, mode, path = split_prefix(self.path)
            body = self._read_body()
            incoming = {k: v for k, v in self.headers.items() if k.lower() not in HOP_HEADERS}
            record = {
                "ts": started,
                "tag": tag,
                "mode": mode,
                "method": self.command,
                "path": path.split("?")[0],
                "query": "sentry_key" if "sentry_key=" in path else "",
                "req": {
                    "content_type": _header(incoming, "content-type"),
                    "content_encoding": _header(incoming, "content-encoding"),
                    "bytes": len(body),
                    "origin": _header(incoming, "origin"),
                    "user_agent": (_header(incoming, "user-agent") or "")[:120],
                    "sentry_auth": _header(incoming, "x-sentry-auth") is not None,
                    "rollbar_token": _header(incoming, "x-rollbar-access-token") is not None,
                },
                "status": None,
                "resp": {},
                "error": None,
            }
            if self.command != "OPTIONS":
                capture(tag, body, _header(incoming, "content-encoding"))
            try:
                headers, body = transform(mode, incoming, body)
                if body or self.command in ("POST", "PUT"):
                    headers = {k: v for k, v in headers.items() if k.lower() != "content-length"}
                    headers["Content-Length"] = str(len(body))
                record["req"]["sent_content_type"] = _header(headers, "content-type")
                record["req"]["sent_content_encoding"] = _header(headers, "content-encoding")
                connection = http.client.HTTPConnection(host, int(port or 80), timeout=30)
                connection.request(self.command, path, body=body or None, headers=headers)
                response = connection.getresponse()
                data = response.read()
                connection.close()
                status = response.status
                out_headers = [(k, v) for k, v in response.getheaders() if k.lower() not in HOP_HEADERS | {"content-length", "host"}]
                record["status"] = status
                record["resp"] = {
                    "retry_after": response.getheader("Retry-After"),
                    "rate_limits": response.getheader("X-Sentry-Rate-Limits"),
                    "allow_origin": response.getheader("Access-Control-Allow-Origin"),
                    "content_type": response.getheader("Content-Type"),
                    "body": readable(data, response.getheader("Content-Encoding")),
                }
            except Exception as error:  # noqa: BLE001 - every error goes to the log
                status = 502
                data = json.dumps({"compat_proxy_error": str(error)}).encode()
                out_headers = [("Content-Type", "application/json"), ("Access-Control-Allow-Origin", "*")]
                record["status"] = status
                record["error"] = f"{type(error).__name__}: {error}"
            record["ms"] = round((time.time() - started) * 1000)
            write(record)
            self.send_response(status)
            for key, value in out_headers:
                self.send_header(key, value)
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            if self.command != "HEAD":
                self.wfile.write(data)

        do_GET = do_POST = do_PUT = do_OPTIONS = do_HEAD = _forward

        def log_message(self, *args) -> None:
            pass

    class Server(ThreadingHTTPServer):
        daemon_threads = True

        def handle_error(self, request, client_address) -> None:
            # A client that closes a keep-alive connection is not an error.
            if isinstance(sys.exc_info()[1], (ConnectionResetError, BrokenPipeError)):
                return
            super().handle_error(request, client_address)

    return Server(listen, Handler)


def main() -> None:
    upstream = os.environ.get("UPSTREAM", "mothtrap-core:8080")
    host, _, port = os.environ.get("LISTEN", "0.0.0.0:8080").partition(":")
    log_path = os.environ.get("LOG", "/log/requests.jsonl")
    lock = threading.Lock()

    def write(record: dict) -> None:
        line = json.dumps(record, ensure_ascii=False)
        with lock, open(log_path, "a", encoding="utf-8") as handle:
            handle.write(line + "\n")

    capture_dir = os.environ.get("CAPTURE_DIR") or None
    if capture_dir:
        os.makedirs(capture_dir, exist_ok=True)
    server = make_server((host, int(port)), upstream, write, capture_dir)
    print(f"The compat proxy listens on {host}:{port} and sends to {upstream}.", file=sys.stderr, flush=True)
    server.serve_forever()


if __name__ == "__main__":
    main()
