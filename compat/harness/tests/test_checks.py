import unittest

from harness import checks
from harness.store import EventView


def record(ts, status, method="POST", path="/api/3/envelope/", retry_after=None, body=""):
    return {
        "ts": ts,
        "tag": "case",
        "method": method,
        "path": path,
        "status": status,
        "resp": {"retry_after": retry_after, "body": body},
    }


class TransportTest(unittest.TestCase):
    def test_passes_when_each_request_got_2xx(self):
        result = checks.transport([record(1, 200), record(2, 200, method="OPTIONS")], [])
        self.assertEqual(result.status, "pass")

    def test_names_the_status_and_the_route_of_a_failed_request(self):
        result = checks.transport([record(1, 404, body="Not Found")], [])
        self.assertEqual(result.status, "fail")
        self.assertIn("the SDK got 404 from POST /api/3/envelope/", result.message)
        self.assertIn("Not Found", result.message)

    def test_fails_when_the_sdk_sent_nothing(self):
        result = checks.transport([], [])
        self.assertEqual(result.status, "fail")
        self.assertIn("sent no request", result.message)

    def test_names_a_failed_preflight_when_the_browser_sent_no_post(self):
        result = checks.transport([record(1, 404, method="OPTIONS", path="/api/1/item/")], [])
        self.assertEqual(result.status, "fail")
        self.assertIn("the SDK got 404 from OPTIONS /api/1/item/", result.message)
        self.assertIn("preflight", result.message)

    def test_fails_when_the_sdk_logged_an_error(self):
        result = checks.transport([record(1, 200)], ["Sentry: failed to send"])
        self.assertEqual(result.status, "fail")
        self.assertIn("failed to send", result.message)

    def test_a_proxy_error_is_a_failure(self):
        bad = record(1, 502)
        bad["error"] = "connection refused"
        result = checks.transport([bad], [])
        self.assertIn("connection refused", result.message)


class RateLimitTest(unittest.TestCase):
    def test_passes_when_no_request_comes_in_the_retry_after_window(self):
        records = [record(0, 200), record(1, 429, retry_after="60"), record(70, 429, retry_after="5")]
        self.assertEqual(checks.rate_limit(records).status, "pass")

    def test_fails_when_mothtrap_sends_no_429(self):
        result = checks.rate_limit([record(0, 200), record(1, 200)])
        self.assertEqual(result.status, "fail")
        self.assertIn("no 429", result.message)

    def test_fails_when_the_429_has_no_retry_after(self):
        result = checks.rate_limit([record(1, 429)])
        self.assertIn("Retry-After", result.message)

    def test_fails_when_the_sdk_sends_in_the_window(self):
        records = [record(1, 429, retry_after="60"), record(2, 429, retry_after="59"), record(3, 429, retry_after="58")]
        result = checks.rate_limit(records)
        self.assertEqual(result.status, "fail")
        self.assertIn("2 more requests", result.message)

    def test_an_sdk_that_does_not_wait_is_a_known_gap(self):
        records = [record(1, 429, retry_after="60"), record(2, 429, retry_after="59")]
        result = checks.rate_limit(records, sdk_gap="the SDK has no 429 handling")
        self.assertEqual(result.status, "gap")
        self.assertIn("the SDK has no 429 handling", result.message)

    def test_a_known_gap_still_needs_the_429_of_mothtrap(self):
        result = checks.rate_limit([record(1, 200)], sdk_gap="x")
        self.assertEqual(result.status, "fail")

    def test_ignores_preflight_requests(self):
        records = [record(1, 429, retry_after="60"), record(2, 204, method="OPTIONS")]
        self.assertEqual(checks.rate_limit(records).status, "pass")


def event(payload, row=None, tags=None):
    base = {"environment": "compat", "release": "case@1.0.0", "level": "error", "user_id": None}
    base.update(row or {})
    return EventView(payload, base, tags or [])


PAYLOAD = {
    "exception": {
        "values": [
            {
                "type": "CompatException",
                "stacktrace": {
                    "frames": [
                        {"function": "vendor", "in_app": False},
                        {"function": "App\\compatThrow", "in_app": True, "context_line": "throw new CompatException();"},
                    ]
                },
            }
        ]
    },
    "breadcrumbs": [{"category": "log", "message": "compat breadcrumb"}],
    "tags": {"compat_case": "case"},
    "user": {"id": "compat-user-1"},
    "request": {"url": "http://app/compat/checkout", "method": "POST", "headers": {"Authorization": "[Filtered]"}},
}


class IssueTest(unittest.TestCase):
    def test_compares_title_culprit_level_environment_and_release(self):
        issue = {"title": "CompatException: compat boom", "culprit": "App\\compatThrow", "level": "error"}
        expect = {"title": "compat boom", "culprit": "compatThrow", "level": "error"}
        result = checks.issue_fields(issue, event(PAYLOAD), expect, "compat", "case@1.0.0")
        self.assertEqual(result.status, "pass", result.message)

    def test_the_culprit_can_match_one_of_several_values(self):
        issue = {"title": "x", "culprit": "POST /compat/checkout", "level": "error"}
        expect = {"culprit": ["compatThrow", "/compat/checkout"]}
        result = checks.issue_fields(issue, event(PAYLOAD), expect, "compat", "case@1.0.0")
        self.assertEqual(result.status, "pass", result.message)

    def test_lists_each_wrong_field(self):
        issue = {"title": "Other", "culprit": None, "level": "warning"}
        expect = {"title": "compat boom", "culprit": "compatThrow", "level": "error"}
        result = checks.issue_fields(issue, event(PAYLOAD, {"release": None}), expect, "compat", "case@1.0.0")
        self.assertEqual(result.status, "fail")
        for word in ("culprit", "level", "release"):
            self.assertIn(word, result.message)


class StacktraceTest(unittest.TestCase):
    def test_finds_the_in_app_frame_and_its_context(self):
        result = checks.stacktrace(event(PAYLOAD), {"function": "compatThrow", "context": "throw new"})
        self.assertEqual(result.status, "pass", result.message)

    def test_fails_when_the_frame_is_not_in_app(self):
        payload = {"exception": {"values": [{"stacktrace": {"frames": [{"function": "compatThrow", "in_app": False}]}}]}}
        result = checks.stacktrace(event(payload), {"function": "compatThrow"})
        self.assertIn("in_app", result.message)

    def test_fails_when_there_are_no_frames(self):
        result = checks.stacktrace(event({}), {"function": "compatThrow"})
        self.assertIn("no frames", result.message)

    def test_fails_when_the_context_line_is_missing(self):
        payload = {"exception": {"values": [{"stacktrace": {"frames": [{"function": "compatThrow", "in_app": True}]}}]}}
        result = checks.stacktrace(event(payload), {"function": "compatThrow", "context": "throw"})
        self.assertIn("source context", result.message)


class ContextTest(unittest.TestCase):
    def test_passes_with_breadcrumbs_tags_user_and_request(self):
        expect = {
            "breadcrumbs": ["compat breadcrumb"],
            "tags": {"compat_case": "case"},
            "user": "compat-user-1",
            "request": {"url": "/compat/checkout", "method": "POST"},
        }
        result = checks.context(event(PAYLOAD), expect)
        self.assertEqual(result.status, "pass", result.message)

    def test_names_the_missing_parts(self):
        expect = {"breadcrumbs": ["fetch /x"], "tags": {"a": "b"}, "user": "u2", "request": {"method": "GET"}}
        result = checks.context(event(PAYLOAD), expect)
        self.assertEqual(result.status, "fail")
        for word in ("breadcrumb", "tag a", "user", "request method"):
            self.assertIn(word, result.message)

    def test_skips_when_the_scenario_expects_nothing(self):
        self.assertEqual(checks.context(event(PAYLOAD), {}).status, "skip")


class PiiTest(unittest.TestCase):
    def test_passes_when_no_secret_is_in_the_payload(self):
        self.assertEqual(checks.pii(event(PAYLOAD), ["s3cret-pass"]).status, "pass")

    def test_names_the_path_of_a_secret(self):
        payload = {"request": {"headers": {"Authorization": "Bearer s3cret-token"}}}
        result = checks.pii(event(payload), ["s3cret-token"])
        self.assertEqual(result.status, "fail")
        self.assertIn("request.headers.Authorization", result.message)


class CountTest(unittest.TestCase):
    def test_passes_with_one_issue_and_the_expected_count(self):
        self.assertEqual(checks.count([{"id": 1, "times_seen": 10}], 10, 10).status, "pass")

    def test_fails_when_the_events_split_into_issues(self):
        result = checks.count([{"id": 1, "times_seen": 5}, {"id": 2, "times_seen": 5}], 10, 10)
        self.assertIn("2 issues", result.message)

    def test_fails_with_a_wrong_count(self):
        result = checks.count([{"id": 1, "times_seen": 7}], 10, 7)
        self.assertIn("times_seen is 7", result.message)


class PublicHealthTest(unittest.TestCase):
    def test_passes_with_only_the_status(self):
        self.assertEqual(checks.public_health(200, {"status": "ok"}).status, "pass")

    def test_fails_when_the_public_answer_shows_more(self):
        result = checks.public_health(200, {"status": "ok", "version": "0.1.0", "ingest": {}})
        self.assertEqual(result.status, "fail")
        self.assertIn("ingest", result.message)
        self.assertIn("version", result.message)

    def test_fails_with_another_status(self):
        self.assertIn("503", checks.public_health(503, {"status": "fail"}).message)


class HealthTest(unittest.TestCase):
    BODY = {
        "status": "ok",
        "version": "0.1.0",
        "database": {"driver": "sqlite", "status": "ok"},
        "ingest": {"spool": {"full": False, "pending_events": 0}, "last_minute": {"accepted": 0}, "totals": {"accepted": 0}},
    }

    def test_passes_with_the_documented_json(self):
        self.assertEqual(checks.health(200, self.BODY).status, "pass")

    def test_names_each_wrong_field(self):
        body = {"status": "fail", "database": {"status": "fail"}, "ingest": {"spool": {"full": True}}}
        result = checks.health(503, body)
        self.assertEqual(result.status, "fail")
        for word in ("503", "status", "database", "spool", "last_minute"):
            self.assertIn(word, result.message)


if __name__ == "__main__":
    unittest.main()
