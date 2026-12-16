#!/usr/bin/env python3
"""Makes scripts/load/sentry-python-deep.envelope with the real Sentry Python SDK.

The envelope is one error of a Python web app with a deep stack trace (about
70 frames, with source context and local variables) and a chained exception.
The sizing benchmark (scripts/sizing-bench.py) sends it.

Usage, in a virtual environment with `pip install sentry-sdk==2.19.2`:
  python make-sentry-python-envelope.py <work folder> <output file>

The script writes a small app to the work folder, raises the error and keeps
the envelope that the SDK sends. Then it replaces the local paths with
/srv/shop and the paths of the packages with /usr/local/lib/python3/site-packages.
"""

import json
import os
import sys
import textwrap

WORK = os.path.abspath(sys.argv[1])
OUT = sys.argv[2]
APP = os.path.join(WORK, "shop")

FILES = {
    "shop/__init__.py": "",
    "shop/middleware.py": """
        def make_chain(depth, handler):
            # Each layer is one middleware frame in the stack trace.
            def layer(request, level=0):
                name = "middleware_%d" % level
                request.setdefault("seen", []).append(name)
                if level < depth:
                    return layer(request, level + 1)
                return handler(request)
            return layer
    """,
    "shop/serializers.py": """
        class OrderSerializer:
            fields = ("id", "lines", "total", "currency", "customer")

            def __init__(self, order):
                self.order = order

            def to_dict(self, node=None, depth=0):
                node = self.order if node is None else node
                if depth < 24:
                    child = {"depth": depth, "parent": node.get("id")}
                    return self.to_dict(child, depth + 1)
                return self.price(node)

            def price(self, node):
                lines = self.order["lines"]
                try:
                    return sum(line["amount"] for line in lines) / self.order["discounts"]["rate"]
                except KeyError as error:
                    raise ValueError("Order %s has no discount rate" % self.order["id"]) from error
    """,
    "shop/views.py": """
        from shop.serializers import OrderSerializer

        def checkout(request):
            order = {
                "id": request["order_id"],
                "lines": [{"sku": "SKU-%04d" % n, "amount": n * 3} for n in range(12)],
                "currency": "MXN",
                "customer": {"id": "c_1201", "segment": "retail"},
            }
            return OrderSerializer(order).to_dict()
    """,
}


def write_app():
    for name, body in FILES.items():
        path = os.path.join(WORK, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(textwrap.dedent(body).lstrip())


def main():
    write_app()
    sys.path.insert(0, WORK)
    import sentry_sdk
    from sentry_sdk.transport import Transport

    captured = []

    class Keep(Transport):
        def capture_envelope(self, envelope):
            captured.append(envelope.serialize())

    sentry_sdk.init(
        dsn="https://5f3a2c1b9d8e4f7a6b5c4d3e2f1a0b9c@errors.example.com/1",
        transport=Keep,
        release="shop@2026.12.1",
        environment="production",
        server_name="web-1",
        traces_sample_rate=0,
        default_integrations=False,
        integrations=[],
        in_app_include=["shop"],
    )
    from shop.middleware import make_chain
    from shop.views import checkout

    sentry_sdk.set_user({"id": "u_8812"})
    sentry_sdk.set_tag("region", "mx-central")
    sentry_sdk.add_breadcrumb(category="http", message="POST /checkout", level="info")
    app = make_chain(40, checkout)
    try:
        app({"order_id": "ord_5521", "path": "/checkout", "method": "POST"})
    except ValueError:
        sentry_sdk.capture_exception()
    sentry_sdk.flush()
    site = os.path.dirname(os.path.dirname(sentry_sdk.__file__))
    replace = [
        (WORK.encode(), b"/srv/shop"),
        (site.encode(), b"/usr/local/lib/python3/site-packages"),
        (os.path.dirname(os.path.abspath(__file__)).encode(), b"/srv/shop/bin"),
    ]
    header, item_header, payload = captured[0].rstrip(b"\n").split(b"\n")
    for old, new in replace:
        payload = payload.replace(old, new)
    # The paths are shorter now, so the item gets its new length.
    item = json.loads(item_header)
    item["length"] = len(payload)
    body = b"\n".join([header, json.dumps(item, separators=(",", ":")).encode(), payload]) + b"\n"
    with open(OUT, "wb") as f:
        f.write(body)
    print(f"{OUT}: {len(body)} bytes")


main()
