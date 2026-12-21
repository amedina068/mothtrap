#!/usr/bin/env python3
"""Makes scripts/load/python-deep.batch.json, a batch of the ingest protocol v1.

The batch has one error of a Python web app with a deep stack trace (70 frames,
with source context and local variables) and a chained exception. The sizing
benchmark (scripts/sizing-bench.py) sends it.

Usage:
  python3 make-python-deep-batch.py [output file]

The default output file is python-deep.batch.json next to this script. The
script needs no package. The output is the same each time.

The event is a ValueError of the app "shop" that comes from a KeyError. The
request goes through 40 middleware layers, then the view "checkout", then 24
calls of OrderSerializer.to_dict, then OrderSerializer.price. The frames are
newest first, and the exceptions are newest first (docs/ingest-v1.md, section 10).
"""

import json
import os
import sys

OUT = sys.argv[1] if len(sys.argv) > 1 else os.path.join(os.path.dirname(os.path.abspath(__file__)),
                                                         "python-deep.batch.json")
ROOT = "/srv/shop"
SITE = "/usr/local/lib/python3/site-packages"
MIDDLEWARE = 40
DEPTH = 24

MIDDLEWARE_SOURCE = [
    "def make_chain(depth, handler):",
    "    # Each layer is one middleware frame in the stack trace.",
    "    def layer(request, level=0):",
    '        name = "middleware_%d" % level',
    '        request.setdefault("seen", []).append(name)',
    "        if level < depth:",
    "            return layer(request, level + 1)",
    "        return handler(request)",
    "    return layer",
]
SERIALIZER_SOURCE = [
    "class OrderSerializer:",
    '    fields = ("id", "lines", "total", "currency", "customer")',
    "",
    "    def __init__(self, order):",
    "        self.order = order",
    "",
    "    def to_dict(self, node=None, depth=0):",
    "        node = self.order if node is None else node",
    "        if depth < 24:",
    '            child = {"depth": depth, "parent": node.get("id")}',
    "            return self.to_dict(child, depth + 1)",
    "        return self.price(node)",
    "",
    "    def price(self, node):",
    '        lines = self.order["lines"]',
    "        try:",
    '            return sum(line["amount"] for line in lines) / self.order["discounts"]["rate"]',
    "        except KeyError as error:",
    '            raise ValueError("Order %s has no discount rate" % self.order["id"]) from error',
]
VIEWS_SOURCE = [
    "from shop.serializers import OrderSerializer",
    "",
    "def checkout(request):",
    "    order = {",
    '        "id": request["order_id"],',
    '        "lines": [{"sku": "SKU-%04d" % n, "amount": n * 3} for n in range(12)],',
    '        "currency": "MXN",',
    '        "customer": {"id": "c_1201", "segment": "retail"},',
    "    }",
    "    return OrderSerializer(order).to_dict()",
]
WSGI_SOURCE = [
    "def application(environ, start_response):",
    "    request = parse(environ)",
    "    try:",
    "        response = app(request)",
    "    except Exception:",
    "        capture_exception()",
    "        raise",
    "    start_response(response.status, response.headers)",
    "    return [response.body]",
]
SERVER_SOURCE = [
    "    def handle_one_request(self):",
    "        environ = self.get_environ()",
    "        result = self.application(environ, self.start_response)",
    "        try:",
    "            for data in result:",
    "                self.write(data)",
    "        finally:",
    "            self.close(result)",
]

ORDER = ("{'id': 'ord_5521', 'lines': [{'sku': 'SKU-0000', 'amount': 0}, {'sku': 'SKU-0001', 'amount': 3}, "
         "{'sku': 'SKU-0002', 'amount': 6}, '...'], 'currency': 'MXN', 'customer': {'id': 'c_1201', "
         "'segment': 'retail'}}")
SERIALIZER = "<shop.serializers.OrderSerializer object at 0x7f3a2c1b9d80>"
LINES = "[{'sku': 'SKU-0000', 'amount': 0}, {'sku': 'SKU-0001', 'amount': 3}, '...']"


def context(source, line):
    """The source lines around a line number (1 is the first line)."""
    index = line - 1
    return {
        "pre": source[max(0, index - 5):index],
        "line": source[index],
        "post": source[index + 1:index + 6],
    }


def frame(function, module, path, source, line, variables=None):
    result = {
        "function": function,
        "module": module,
        "file": path.removeprefix(ROOT + "/"),
        "abs_path": path,
        "line": line,
        "context": context(source, line),
    }
    if variables is not None:
        result["vars"] = variables
    return result


def seen(level):
    return "[" + ", ".join(f"'middleware_{n}'" for n in range(level + 1)) + "]"


def request(level):
    return f"{{'order_id': 'ord_5521', 'path': '/checkout', 'method': 'POST', 'seen': {seen(level)}}}"


def value_error_frames():
    """The frames of the ValueError, newest first."""
    serializers = f"{ROOT}/shop/serializers.py"
    frames = [frame("price", "shop.serializers", serializers, SERIALIZER_SOURCE, 19, {
        "self": SERIALIZER,
        "node": f"{{'depth': {DEPTH - 1}, 'parent': None}}",
        "lines": LINES,
        "error": "KeyError('discounts')",
    })]
    frames.append(frame("to_dict", "shop.serializers", serializers, SERIALIZER_SOURCE, 12, {
        "self": SERIALIZER,
        "node": f"{{'depth': {DEPTH - 1}, 'parent': None}}",
        "depth": str(DEPTH),
    }))
    for depth in range(DEPTH - 1, -1, -1):
        node = ORDER if depth == 0 else f"{{'depth': {depth - 1}, 'parent': None}}"
        parent = "'ord_5521'" if depth == 0 else "None"
        frames.append(frame("to_dict", "shop.serializers", serializers, SERIALIZER_SOURCE, 11, {
            "self": SERIALIZER,
            "node": node,
            "depth": str(depth),
            "child": f"{{'depth': {depth}, 'parent': {parent}}}",
        }))
    frames.append(frame("checkout", "shop.views", f"{ROOT}/shop/views.py", VIEWS_SOURCE, 10, {
        "request": request(MIDDLEWARE),
        "order": ORDER,
    }))
    middleware = f"{ROOT}/shop/middleware.py"
    frames.append(frame("layer", "shop.middleware", middleware, MIDDLEWARE_SOURCE, 8, {
        "request": request(MIDDLEWARE),
        "level": str(MIDDLEWARE),
        "name": f"'middleware_{MIDDLEWARE}'",
    }))
    for level in range(MIDDLEWARE - 1, -1, -1):
        frames.append(frame("layer", "shop.middleware", middleware, MIDDLEWARE_SOURCE, 7, {
            "request": request(level),
            "level": str(level),
            "name": f"'middleware_{level}'",
        }))
    frames.append(frame("application", "shop.wsgi", f"{ROOT}/shop/wsgi.py", WSGI_SOURCE, 4))
    frames.append(frame("handle_one_request", "wsgiref.handlers", f"{SITE}/wsgiref/handlers.py",
                        SERVER_SOURCE, 3))
    return frames


def main():
    frames = value_error_frames()
    assert len(frames) == 70, len(frames)
    cause = [frame("price", "shop.serializers", f"{ROOT}/shop/serializers.py", SERIALIZER_SOURCE, 17, {
        "self": SERIALIZER,
        "node": f"{{'depth': {DEPTH - 1}, 'parent': None}}",
        "lines": LINES,
    })]
    event = {
        "timestamp": "2026-12-16T02:48:22.600Z",
        "level": "error",
        "platform": "python",
        "server_name": "web-1",
        "release": "shop@2026.12.1",
        "environment": "production",
        "transaction": "POST /checkout",
        "exceptions": [
            {
                "type": "ValueError",
                "message": "Order ord_5521 has no discount rate",
                "module": "builtins",
                "mechanism": {"type": "python.capture_exception", "handled": True},
                "frames": frames,
            },
            {
                "type": "KeyError",
                "message": "'discounts'",
                "module": "builtins",
                "mechanism": {"type": "chained", "handled": True},
                "frames": cause,
            },
        ],
        "user": {"id": "u_8812"},
        "request": {"method": "POST", "url": "https://shop.example.com/checkout"},
        "breadcrumbs": [
            {"timestamp": "2026-12-16T02:48:22.500Z", "type": "http", "category": "http",
             "message": "POST /checkout", "level": "info"},
        ],
        "contexts": {"runtime": {"name": "CPython", "version": "3.12.8"}},
        "tags": {"region": "mx-central"},
    }
    batch = {
        "sent_at": "2026-12-16T02:48:22.703Z",
        "sdk": {"name": "mothtrap.python", "version": "1.0.0"},
        "items": [{"type": "event", "id": "b2b8b133-087f-4f3b-8c25-df501f2690f1", "data": event}],
    }
    body = json.dumps(batch, indent=1).encode() + b"\n"
    with open(OUT, "wb") as f:
        f.write(body)
    print(f"{OUT}: {len(body)} bytes")


main()
