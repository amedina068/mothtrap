"""Logs in to rustybar and checks that the pages show the data of the v0.2.0 image.

Usage: upgrade-check.py <base URL> <email> <password>
scripts/test-upgrade.sh runs it. It exits 1 when a check fails.
"""

import html
import http.cookiejar
import json
import re
import sys
import urllib.parse
import urllib.request


def page_props(opener: urllib.request.OpenerDirector, url: str) -> dict:
    body = opener.open(url).read().decode()
    match = re.search(r"<script[^>]*data-page[^>]*>(.*?)</script>", body, re.S)
    if match is None:
        raise SystemExit(f"{url} has no Inertia page")
    return json.loads(html.unescape(match.group(1)))["props"]


def main() -> int:
    base, email, password = sys.argv[1:4]
    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    opener.open(f"{base}/login").read()
    xsrf = urllib.parse.unquote(next(c.value for c in jar if c.name == "XSRF-TOKEN"))
    login = urllib.request.Request(
        f"{base}/login",
        data=json.dumps({"email": email, "password": password}).encode(),
        headers={"Content-Type": "application/json", "X-XSRF-TOKEN": xsrf},
        method="POST",
    )
    if not opener.open(login).geturl().endswith("/projects"):
        print("The login with the old password failed.")
        return 1

    issues = json.dumps(page_props(opener, f"{base}/projects/1/issues"))
    if "before the upgrade" not in issues:
        print("The issue list does not show the issue of the old image.")
        return 1

    channels = page_props(opener, f"{base}/channels")["channels"]
    slack = next((c for c in channels if c["name"] == "Ops Slack"), None)
    if slack is None or not slack["editable"]["url"]["set"] or "hooks.slack.com" not in slack["target"]:
        print(f"The channel config of the old image does not decrypt: {slack}")
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
