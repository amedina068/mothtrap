"""Logs in to Mothtrap and checks that the pages show the data of the old image.

Usage: upgrade-check.py <base URL> <email> <password> [--project ID] [--channel NAME]
                        [--key-projects ID,ID,...]

scripts/test-upgrade.sh runs it. It exits 1 when a check fails.

- The issue list of --project shows the issue "before the upgrade".
- The channel --channel has the encrypted Slack config of the old image.
- Each project of --key-projects has one Mothtrap server key, shown only as a hint, and one
  browser key. A rotate of the server key of the first project shows the new key one time.
  The script never prints a key.
"""

import argparse
import html
import http.cookiejar
import json
import re
import sys
import urllib.parse
import urllib.request

# The keys of the old image keep their prefixes (rbs_ and rbp_). A rotate gives a key with the
# new prefix (mts_).
SERVER_HINT = re.compile(r"^(mt|rb)s_•{28}[0-9a-f]{4}$")
SERVER_KEY = re.compile(r"^mts_[0-9a-f]{32}$")
BROWSER_KEY = re.compile(r"^(mt|rb)p_[0-9a-f]{32}$")


def page(opener: urllib.request.OpenerDirector, request: "str | urllib.request.Request") -> dict:
    response = opener.open(request)
    body = response.read().decode()
    match = re.search(r"<script[^>]*data-page[^>]*>(.*?)</script>", body, re.S)
    if match is None:
        raise SystemExit(f"{response.geturl()} has no Inertia page")
    return json.loads(html.unescape(match.group(1)))


def xsrf(jar: http.cookiejar.CookieJar) -> str:
    return urllib.parse.unquote(next(c.value for c in jar if c.name == "XSRF-TOKEN"))


def mothtrap_keys(keys: list) -> tuple[list, list]:
    # The stored kind of these keys keeps the name of v0.4.0.

    mothtrap = [key for key in keys if key["kind"] == "rustybar"]
    servers = [key for key in mothtrap if key["scope"] == "server"]
    browsers = [key for key in mothtrap if key["scope"] == "browser"]
    return servers, browsers


def check_keys(opener, jar, base: str, projects: list[int]) -> bool:
    good = True
    for project in projects:
        keys = page(opener, f"{base}/projects/{project}/keys")["props"]["keys"]
        servers, browsers = mothtrap_keys(keys)
        if len(servers) != 1 or len(browsers) != 1:
            print(f"Project {project} has {len(servers)} server keys and {len(browsers)} browser keys, not 1 and 1.")
            good = False
            continue
        if not servers[0]["masked"] or not SERVER_HINT.match(servers[0]["public_key"]):
            print(f"The Keys page of project {project} does not show the server key as a hint.")
            good = False
        if not BROWSER_KEY.match(browsers[0]["public_key"]):
            print(f"The browser key of project {project} is not a browser key.")
            good = False

    if not good or not projects:
        return good

    # A rotate shows the new server key one time.
    project = projects[0]
    keys_url = f"{base}/projects/{project}/keys"
    server = mothtrap_keys(page(opener, keys_url)["props"]["keys"])[0][0]
    rotate = urllib.request.Request(
        f"{keys_url}/{server['id']}/rotate",
        data=b"{}",
        headers={"Content-Type": "application/json", "X-XSRF-TOKEN": xsrf(jar), "Referer": keys_url},
        method="POST",
    )
    after = page(opener, rotate)
    shown = (after.get("flash") or {}).get("server_token") or {}
    value = shown.get("value") or ""
    if shown.get("id") != server["id"] or not SERVER_KEY.match(value):
        print(f"The rotate of the server key of project {project} did not show a new mts_ key.")
        return False
    hint = mothtrap_keys(after["props"]["keys"])[0][0]["public_key"]
    if not hint.endswith(value[-4:]):
        print("The hint of the rotated server key does not end with the last 4 characters of the new key.")
        return False
    again = page(opener, keys_url)
    if (again.get("flash") or {}).get("server_token") is not None or value in json.dumps(again):
        print("The Keys page shows the rotated server key a second time.")
        return False

    return True


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("base")
    parser.add_argument("email")
    parser.add_argument("password")
    parser.add_argument("--project", type=int, default=1)
    parser.add_argument("--channel", default="Ops Slack")
    parser.add_argument("--key-projects", default="")
    args = parser.parse_args()
    base = args.base

    jar = http.cookiejar.CookieJar()
    opener = urllib.request.build_opener(urllib.request.HTTPCookieProcessor(jar))
    opener.open(f"{base}/login").read()
    login = urllib.request.Request(
        f"{base}/login",
        data=json.dumps({"email": args.email, "password": args.password}).encode(),
        headers={"Content-Type": "application/json", "X-XSRF-TOKEN": xsrf(jar)},
        method="POST",
    )
    if not opener.open(login).geturl().endswith("/projects"):
        print("The login with the old password failed.")
        return 1

    issues = json.dumps(page(opener, f"{base}/projects/{args.project}/issues")["props"])
    if "before the upgrade" not in issues:
        print("The issue list does not show the issue of the old image.")
        return 1

    channels = page(opener, f"{base}/channels")["props"]["channels"]
    slack = next((c for c in channels if c["name"] == args.channel), None)
    if slack is None or not slack["editable"]["url"]["set"] or "hooks.slack.com" not in slack["target"]:
        print(f"The channel config of the old image does not decrypt: {slack}")
        return 1

    projects = [int(project) for project in args.key_projects.split(",") if project]
    if not check_keys(opener, jar, base, projects):
        return 1

    return 0


if __name__ == "__main__":
    sys.exit(main())
