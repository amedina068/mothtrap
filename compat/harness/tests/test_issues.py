import unittest

from harness import issues


def row(target, sdk, check, status, message="", scenario="*"):
    return {"target": target, "sdk": sdk, "scenario": scenario, "check": check, "status": status, "message": message}


class IssuesTest(unittest.TestCase):
    def test_makes_one_issue_for_each_sdk_and_failed_check(self):
        results = {
            "image": "mothtrap:test",
            "versions": {"node-sentry": {"@sentry/node": "12.0.0"}},
            "rows": [
                row("node-sentry", "@sentry/node", "sdk_200", "fail", "the SDK got 400 from POST /api/4/envelope/"),
                row("node-sentry", "@sentry/node", "issue", "pass"),
                row("browser/sentry-vue/firefox/gzip", "@sentry/vue", "pii", "fail", "secret in extra", "vue"),
                row("browser/sentry-vue/chromium/br", "@sentry/vue", "pii", "fail", "secret in extra", "vue"),
            ],
        }
        made = issues.build(results, run_url="https://github.com/example/runs/1")
        titles = [i["title"] for i in made]
        self.assertEqual(
            titles,
            ["compat-weekly: @sentry/node fails sdk_200", "compat-weekly: @sentry/vue fails pii"],
        )
        node = made[0]["body"]
        self.assertIn("the SDK got 400 from POST /api/4/envelope/", node)
        self.assertIn("@sentry/node 12.0.0", node)
        self.assertIn("https://github.com/example/runs/1", node)
        self.assertIn("browser/sentry-vue/chromium/br", made[1]["body"])

    def test_no_failure_makes_no_issue(self):
        self.assertEqual(issues.build({"rows": [row("a", "b", "issue", "pass")]}, run_url=""), [])


if __name__ == "__main__":
    unittest.main()
