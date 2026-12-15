import gzip
import json
import threading
import unittest
import urllib.error
import urllib.request
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from harness import proxy


class PrefixTest(unittest.TestCase):
    def test_reads_the_tag_and_the_mode(self):
        self.assertEqual(
            proxy.split_prefix("/c/php-sentry/gzip/api/3/envelope/?sentry_key=x"),
            ("php-sentry", "gzip", "/api/3/envelope/?sentry_key=x"),
        )

    def test_a_path_without_a_prefix_is_plain(self):
        self.assertEqual(proxy.split_prefix("/healthz"), ("-", "plain", "/healthz"))

    def test_an_unknown_mode_is_plain_and_stays_in_the_path(self):
        self.assertEqual(proxy.split_prefix("/c/x/zip/api/1/item/"), ("x", "plain", "/zip/api/1/item/"))


class TransformTest(unittest.TestCase):
    def test_plain_changes_nothing(self):
        headers, body = proxy.transform("plain", {"Content-Type": "application/json"}, b"{}")
        self.assertEqual((headers, body), ({"Content-Type": "application/json"}, b"{}"))

    def test_gzip_compresses_a_body_with_no_encoding(self):
        headers, body = proxy.transform("gzip", {"Content-Type": "application/json"}, b'{"a":1}')
        self.assertEqual(headers["Content-Encoding"], "gzip")
        self.assertEqual(gzip.decompress(body), b'{"a":1}')

    def test_gzip_keeps_a_body_that_the_sdk_compressed(self):
        original = gzip.compress(b"x")
        headers, body = proxy.transform("gzip", {"Content-Encoding": "gzip"}, original)
        self.assertEqual(body, original)

    def test_textplain_sets_the_content_type(self):
        headers, _ = proxy.transform("textplain", {"content-type": "application/json"}, b"{}")
        self.assertEqual(headers, {"Content-Type": "text/plain;charset=UTF-8"})

    @unittest.skipUnless(proxy.brotli, "the brotli module is not installed")
    def test_br_compresses_with_brotli(self):
        headers, body = proxy.transform("br", {}, b"hello")
        self.assertEqual(headers["Content-Encoding"], "br")
        self.assertEqual(proxy.brotli.decompress(body), b"hello")


class ReadableTest(unittest.TestCase):
    def test_decodes_a_gzip_body_for_the_log(self):
        self.assertEqual(proxy.readable(gzip.compress(b'{"error":"not_found"}'), "gzip"), '{"error":"not_found"}')

    def test_keeps_a_plain_body(self):
        self.assertEqual(proxy.readable(b"plain", None), "plain")


class Upstream(BaseHTTPRequestHandler):
    def do_POST(self):
        length = int(self.headers.get("Content-Length", 0))
        body = self.rfile.read(length)
        self.server.seen.append((self.path, dict(self.headers), body))
        self.send_response(429)
        self.send_header("Retry-After", "30")
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(b'{"detail":"limited"}')

    def log_message(self, *args):
        pass


class ProxyServerTest(unittest.TestCase):
    def test_forwards_and_logs_the_request_and_the_response(self):
        upstream = ThreadingHTTPServer(("127.0.0.1", 0), Upstream)
        upstream.seen = []
        threading.Thread(target=upstream.serve_forever, daemon=True).start()
        records = []
        server = proxy.make_server(("127.0.0.1", 0), f"127.0.0.1:{upstream.server_port}", records.append)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            request = urllib.request.Request(
                f"http://127.0.0.1:{server.server_port}/c/case/gzip/api/3/envelope/",
                data=b'{"x":1}',
                headers={"Content-Type": "application/x-sentry-envelope"},
                method="POST",
            )
            with self.assertRaises(urllib.error.HTTPError) as caught:
                urllib.request.urlopen(request, timeout=5)
            self.assertEqual(caught.exception.code, 429)
            self.assertEqual(caught.exception.headers["Retry-After"], "30")
        finally:
            server.shutdown()
            upstream.shutdown()

        path, headers, body = upstream.seen[0]
        self.assertEqual(path, "/api/3/envelope/")
        # The proxy keeps the Host of the SDK, so that Laravel sees the host of APP_URL.
        self.assertEqual(headers["Host"], f"127.0.0.1:{server.server_port}")
        self.assertEqual(headers["Content-Encoding"], "gzip")
        self.assertEqual(gzip.decompress(body), b'{"x":1}')
        logged = records[0]
        self.assertEqual((logged["tag"], logged["mode"], logged["status"]), ("case", "gzip", 429))
        self.assertEqual(logged["resp"]["retry_after"], "30")
        self.assertIn("limited", logged["resp"]["body"])
        json.dumps(logged)


if __name__ == "__main__":
    unittest.main()
