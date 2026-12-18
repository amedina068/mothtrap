"""A Flask app with pyrollbar. POST /compat/checkout raises an error that the
Flask handler of pyrollbar sends, with the request and the person.

The case turns off the scrub fields of the SDK (scrub_fields=[]), so that the
PII check tests the scrubber of Mothtrap, not the scrubber of the SDK.
"""

import os

import rollbar
import rollbar.contrib.flask
from compat_logging import watch_logger
from flask import Flask, got_request_exception, request

watch_logger("rollbar")
rollbar.init(
    os.environ["COMPAT_ROLLBAR_TOKEN"],
    environment=os.environ.get("COMPAT_ENVIRONMENT", "compat"),
    endpoint=os.environ["COMPAT_ROLLBAR_ENDPOINT"],
    code_version=os.environ.get("COMPAT_RELEASE", "python-rollbar@1.0.0"),
    root=os.path.dirname(os.path.abspath(__file__)),
    handler="blocking",
    allow_logging_basic_config=False,
    scrub_fields=[],
)

app = Flask(__name__)
got_request_exception.connect(rollbar.contrib.flask.report_exception, app)


class CompatCheckoutError(RuntimeError):
    pass


def compat_checkout():
    raise CompatCheckoutError("compat pyrollbar checkout failed")


@app.get("/")
def index():
    return "ok"


@app.post("/compat/checkout")
def checkout():
    request.rollbar_person = {"id": "compat-user-1", "email": "buyer@example.com"}
    compat_checkout()


if __name__ == "__main__":
    app.run(host="127.0.0.1", port=8000, threaded=True)
