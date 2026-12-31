# Changelog

All notable changes to this project are in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and the project uses [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.16.1] - 2026-12-31

**This version has security corrections. Update as soon as possible.** Version 0.16.0 and earlier have the faults.

Mothtrap v0.16.1 has one migration and no new variable. The migration changes no table. Back up the `/data` volume before the upgrade. After the upgrade:

1. On the Members page, cancel the open invitations that you do not know. The invitations from before this version stay valid until their end time, 7 days at most.
2. If Mothtrap is behind nginx or Apache, put the new config of the [README](README.md#behind-nginx-apache-or-caddy) in your web server. The upgrade does not change your config. If certbot made a copy of the config for HTTPS, change that copy too.
3. Examine the old access logs of nginx or Apache. If they have links of Mothtrap that hold a token, delete them.

### Security

- **Invitations.** When a person leaves the organization or deletes the account, the open invitations that the person made now end. When a person gets a lower role, the open invitations that the person cannot make with that role end.
- **The time of an event.** If the time of an event is outside the permitted range, Mothtrap now uses the time when the server received the event. The migration corrects the events, the releases and the deploys that it already has.
- **A password change** on the settings page now ends the open link for a new password.
- **The access log of the proxy.** The nginx and Apache configs of the installer no longer write the links that hold a token.

### Changed

- The README tells what a backup holds, and what a restore brings back.
- **Help for an unknown host in JSON.** An API client that uses an address that the instance does not know now gets the variables to set: `APP_DOMAIN`, `APP_URL` or `TRUSTED_HOSTS`. Before, the answer was only `Bad Request`. The HTML page already had this help.

### Fixed

- After a password reset, a person can log in at once, also when too many wrong passwords locked the login of the email.

## [0.16.0] - 2026-12-30

Mothtrap v0.16.0 adds the platforms Rust and Go, for the two new SDKs. It has no migration and no new variable. Back up the `/data` volume before the upgrade. If your apps send events with the platform `rust` or `go` now, read [From v0.15 to v0.16](docs/UPGRADING.md#from-v015-to-v016) first.

### Added

- **Rust and Go.** A project can have the platform **Rust** or **Go**. The setup guide has the steps for the two new SDKs, [mothtrap-rust](https://github.com/amedina068/mothtrap-rust) and [mothtrap-go](https://github.com/amedina068/mothtrap-go). Upgrade the server before you install one of them, because an older server can put different errors into one issue.
- The frames of the standard library and of the dependencies of a Rust or Go app are not frames of the app. This also applies to a Rust release build with no debug information.
- **One issue for one cause in Rust and Go.** An error of these languages keeps no stack, so its frames show only where the app captured it. So the message is a part of the grouping, and the errors of one central error handler are different issues. The message of a panic does not count, because a panic has its exact stack. The number that the compiler gives to a closure does not count.
- **REST API:** `platform` of a project accepts `rust` and `go`.

### Changed

- If you sent events with the platform `rust` or `go` before this version, for example with `curl`, the next event of such an error can make a new issue. The events of the other platforms keep their issues.

## [0.15.2] - 2026-12-30

Mothtrap v0.15.2 corrects the filter that hides secrets in the answers of the admin MCP server. It has no migration and no new variable. Back up the `/data` volume before the upgrade.

### Security

- **Secrets in the answers of the admin MCP server.** `read-recent-errors` and `get-queue-health` can quote a log entry or the error of a failed job. They now also hide the values of `RESEND_API_KEY`, `APP_PREVIOUS_KEYS` and `AWS_SESSION_TOKEN`, and the password in `DATABASE_URL`, `DB_WRITE_URL` and `DB_READ_HOSTS`. Before, such a value stayed in the text if the text did not give its name, as in `password=`.
- They also hide the full value when it has a separator such as `&` or `;`, and when it is at the end of a long message.

## [0.15.1] - 2026-12-29

Mothtrap v0.15.1 corrects small faults in the ingest, the accounts and the dashboard. It has no migration and no new variable. Back up the `/data` volume before the upgrade.

### Fixed

- **An event with the smallest 64-bit number.** The number `-9223372036854775808` under a key such as `password_policy` stopped the worker job of the event, so Mothtrap did not store the event. Now the filter reads the number and Mothtrap stores the event.
- **An owner email with capital letters.** `install` and `demo` now store the email in lowercase, as the other forms do. Before, an owner with the email `Ada@Example.com` could not log in with the password. The CLI options that take the email of a user now accept capital letters.
- The token page can create a token with all 7 abilities. Before, the limit was 6.
- The page of a release reads at most 200 source maps from the database. The count and the total size are still of all the source maps.
- The release filter of the issue list starts with the full list each time that you open it.
- The profile page asks for the password only after you change the email address.
- Large numbers have separators, and a count of 1 is singular, in the alert rules, the activity, the keys and the releases.

## [0.15.0] - 2026-12-29

Mothtrap v0.15.0 adds access to projects by team, so you can limit a project to some members. A member can create a ticket in Shortcut or in Jira from an issue. Mothtrap now stores each different error that Googlebot finds. Before, it stored the first one and dropped the others as duplicates.

Back up the `/data` volume first. Read [From v0.14 to v0.15](docs/UPGRADING.md#from-v014-to-v015) before the upgrade. The upgrade adds one migration. It adds the column `projects.is_restricted` and the empty table `project_team`, and changes no old row.

### Added

- **Access to projects by team.** An owner or an admin makes teams on the Members page. In the settings of a project, **Who can see this project** limits the project to some teams. The owners and the admins see each project. For the other members, the project does not exist in the dashboard, the REST API, the MCP server and the client CLI. By default, each member sees each project, as before. The alerts still go to the channels of the project (see [Restrict a project to some teams](README.md#restrict-a-project-to-some-teams)).
- **Shortcut stories.** An owner or an admin pastes one Shortcut API token on the Integrations page and picks the team of new stories. Then a member creates a story from an issue, or links the URL of a story. The story is a bug with a link back to the issue. The new guide is [docs/integrations/shortcut.md](docs/integrations/shortcut.md). The tests use a fake Shortcut. We did not test it with a real workspace.
- **Jira issues.** An owner or an admin connects a Jira Cloud site on the Integrations page with the email and the API token of an Atlassian account, and picks the project and the type of new issues. Then a member creates a Jira issue from an issue, or links the URL of a Jira issue. The Jira issue has a web link back to the issue. If the project needs a field that Mothtrap does not send, the page shows the reason of Jira. It does not work with Jira Data Center. Atlassian ends each token after one year at most. The new guide is [docs/integrations/jira.md](docs/integrations/jira.md). The tests use a fake Jira. We did not test it with a real site.

### Fixed

- **The errors that a crawler finds.** Googlebot renders each page with the same random numbers, so each of its errors has the same event id. Mothtrap stored the first one and dropped the others as duplicates. Now each different error is an event. A retry is still a duplicate.

### Changed

- The list of possible assignees, `GET /api/v1/projects/{project}/members` and the MCP tool `get-project` give only the members who can see the project. For a project with no restriction, the list does not change.
- The error of an assignee with no access is now "The assignee must be a member who can open the project." Before, it was "The assignee must be a member of the organization of the project."

## [0.14.0] - 2026-12-28

Mothtrap v0.14.0 adds single sign-on with OpenID Connect. The issue list shows at once which errors came back, and the page of a release shows its errors. An error of an inline script makes one issue, not one for each page. The filter finds more private keys before it stores an event.

Back up the `/data` volume first. Read [From v0.13 to v0.14](docs/UPGRADING.md#from-v013-to-v014) before the upgrade. The upgrade adds one migration. It adds the empty table `user_identities` and changes no old row.

### Added

- **Single sign-on with OpenID Connect.** Set `OIDC_ISSUER`, `OIDC_CLIENT_ID` and `OIDC_CLIENT_SECRET`, and the login page gets the button **Log in with single sign-on**. `OIDC_ALLOWED_DOMAINS` gives an account to each person of your email domains. The new guide [docs/sso.md](docs/sso.md) has the steps for Google Workspace, Microsoft Entra ID, Okta and Keycloak. We tested it with a real Keycloak 26 server only. With no variable, nothing changes.
- When single sign-on is on, only an instance owner can use a password. The identity provider also confirms the user before a sensitive page, before a change of the email and before the delete of an account. A user who is not an instance owner cannot change the own email.
- The new command `user:sso` repairs the login of one person: the next login links to the account again. `--email` also changes the email. If Mothtrap did not verify the email before, the command also ends the sessions and the API tokens of the account, and turns off two-factor authentication. An instance owner keeps the password and two-factor authentication. With single sign-on, `user:password --reset-two-factor` turns off two-factor authentication for each user, and makes a link only for an instance owner.
- The new `doctor` check `sso` reads the discovery document of the provider and shows the callback URL. It also counts the members whose first login cannot link.
- `user:list` shows if the email of each user is verified.
- **The page of a release shows its errors.** It has the number of events, the number of new issues, the time of the last event, and the 5 new issues with the most events. A release with no deploys or no source maps has one line for each of them, not a large box.

### Changed

- **You see at once that an error came back.** The issue list and the issue page show the badge **Regression** before the level, then the release that brought the error back and the time. The badge has a color of its own, so it does not look like the level **error**.
- **The issue list shows more issues.** A row has the title and one line with the short id, the level, the status and the place of the error. On a phone, the sort is in **Filters and sort**, next to the search.
- **A click on a row of the issue list opens the issue.** You can still select the text of a row, and the middle button of the mouse opens the issue in a new tab.
- A click on a row of the releases opens the release. The version is still a link, and you can select the text of the row.
- **On a phone, the stack trace comes sooner.** The issue page keeps **Resolve** and **Mute**. The new menu **More actions** has the assignee, the tickets and the delete. The event navigation has one row, with the older and the newer event.
- **Alerts:** "Last alert" of a rule is now **Last triggered**. It is the time when an error matched the rule. The send comes later and can fail.
- **One issue for an error of an inline script.** An error of a script in the HTML of a layout made one issue for each page. Now all the pages have one issue. The page, the query and the line do not count. The type, the message, the names of the functions and the columns do. The upgrade needs no step: the next event takes the issue of its page, and the issue keeps its status, mute, comments and counts. The events of the other pages then go to this issue. The old issues of the other pages stay, so you can resolve them. They get no more events while this issue exists. If you delete this issue with no discard, the old issues can get events again. If the page of the next event has an old issue, the event goes to that issue, which keeps its mute. Else it makes a new issue. If the first event after the upgrade is from a page with no issue, it makes a new issue, as before. An error that you discarded for one page stays discarded for this page only. If you discard the issue of all the pages, all the pages are discarded.
- The issue page names such a frame, for example `inline script in https://shop.example.com/cart:262:31`. If the function has no name, the text below the title of the issue is **Inline script**, not the path of one page.
- **REST API and MCP:** a frame of an inline script has the new key `inline_script` with the value `true`.
- **REST API and MCP:** the detail of an issue has the new key `regressed_in_release`: the release of the event that opened the issue again.
- Mothtrap now uses Laravel for Rust 0.7.0.
- A person who selected "Remember me" before the upgrade must sign in one more time, when the current session ends.
- The limits for sign-in, and for REST API requests with no valid token, count one IPv6 network (`/64`) as one address. The ingest did this before.
- **Password limits.** A person with an open session of another person cannot try many passwords to change the email or to delete the account. All the pages that ask for your current password share one limit of 6 tries a minute, and the password field shows the wait. Many logins at one time cannot pass the limit of 20 wrong passwords an hour for one email. An email with an accent and the same email with no accent share one limit.
- After a confirmation that interrupted an action, a message says that nothing changed yet.
- The page to open after a confirmation is in the URL of the confirmation page, and not in the session. A parallel request can no longer remove it.

### Fixed

- Two windows of one person can no longer break the setup of two-factor authentication. Before, two requests at the same time could turn on a secret that no app has, or could leave a part of an old setup. A code now confirms only the secret that made it. If another window changed the setup, the form says what to do.
- If an account has the confirmation of two-factor authentication but no secret, the person can now start the setup again.
- **The page Alerts shows a channel that does not work.** The rule and the rule form mark a channel whose last send failed, and an email channel on a server that sends no email. A message above the rules has the cause and a link to the channels. After a send that works, the mark goes away.
- **The setup guide does not copy a code that has no real key.** The code with `mts_...` has the button **Make a new server key** in place of the copy button. The code with `mtp_...` has no copy button, and the guide has a link to the keys page. If no error arrives in 60 seconds, the first thing to check is the key.
- If the network fails while a part of a page loads, the page says which part did not load and shows **Try again**. The button loads only this part. Before, the part showed as loading with no end. After an upgrade of Mothtrap, the button loads the full page. Equal error messages show one time.
- If the repository link or the list of GitHub repositories does not load, the project settings say so and show **Try again**.
- A person can no longer get a new email address marked as verified without opening its link. This was possible when the link of the old address was open at the same time as the change of the email. It gave no access to another account.
- The profile page refuses the email of another user also when only the capital letters are different.
- The page "Find the setup URL" shows a command that works for each Docker install. Before, the command for Docker Compose failed in a folder that has only `docker-compose.image.yml`.

### Security

- **An encrypted private key and a PGP private key with no END line are now filtered.** Such a key has lines such as `DEK-Info:` or `Version:` before the body. When the END line was missing, for example because a size limit cut the text, v0.13.0 and older versions stored the key. A key that a limit cut after its first characters is now filtered too. The same applies to a key whose lines have a log prefix, a quote or a `>`. The upgrade does not change the events that are already stored. If an event shows a private key, delete its issue and replace the key.
- The secret after the name of a setting with a path or an `@` is now filtered in a text, for example `/prod/db/password: hunter2` and `@refreshToken: ...`. Before, the server read the name as a host. The port in `http://my-secret:8200/v1` stays.
- A secret in JSON text whose quotes have backslashes is now filtered also when the text starts with this JSON, for example `{\"session\":\"...\"}`. Before, the names `session`, `auth` and `clave` kept their value there.

## [0.13.0] - 2026-12-28

The upgrade adds one migration. It adds the empty tables `alert_incidents` and `alert_incident_closes`, and changes no old row. Back up the `/data` volume first. Read [From v0.12 to v0.13](docs/UPGRADING.md#from-v012-to-v013) before the upgrade.

### Added

- **PagerDuty.** A new alert channel opens an incident in PagerDuty for each issue that alerts. The next alerts of the issue go to the same incident. When a person resolves, mutes or deletes the issue, or a commit fixes it, Mothtrap closes the incident. Paste the integration key of a PagerDuty service on the page Channels, or in the setup step "Where do alerts go?". Read [Send alerts to PagerDuty](README.md#send-alerts-to-pagerduty).
- Alerts to Microsoft Teams. Make a workflow with the template "Send webhook alerts to a channel" and paste its URL. If you paste the URL of an old connector, the form says that Microsoft retired it and how to make a workflow. The README has the [steps](README.md#send-alerts-to-microsoft-teams).
- Alerts to Google Chat. Paste the link of an incoming webhook of a space. The README has the [steps](README.md#send-alerts-to-google-chat).
- A [guide of the alerts](docs/alerts.md): when a rule sends an alert, what occurs when many alerts come at once, the steps for Slack and Discord, and the headers, the body and the signature of a webhook.

### Changed

- "Where do alerts go?" finds the type of a Teams or Google Chat URL. A pasted URL of a Power Automate or Azure Logic Apps workflow now makes a Teams channel. To send the signed JSON to your own logic app, add a **Webhook** channel on the Channels page.

### Fixed

- The setup page of the GitHub App shows the correct end time after **Back**.

### Security

- The ingest removes the secret of a Teams workflow URL (`sig`) and of a Google Chat webhook URL (`key` and `token`) also when the URL is percent-encoded one or two times, for example in the query of another URL. It also removes `sig` when `&` is `\u0026` in JSON text. Before, the secret stayed in these texts.

## [0.12.0] - 2026-12-27

The upgrade adds six migrations. Four of them add six empty columns to `issues`, one empty column to `projects`, a small index, and the table `discarded_groups`. They change no old row. Back up the `/data` volume first. Read [From v0.11 to v0.12](docs/UPGRADING.md#from-v011-to-v012) before the upgrade.

One migration adds two tables for the issue search. After the upgrade, a job adds the old events to the search. One more migration changes the table `source_maps`: a map can have no release. After an upload with no release, v0.11.0 cannot read the table, so a return to v0.11.0 needs the backup.

### Added

- **Find the errors of a user.** The issue list has filters for the user of your app (id, username or email), for the URL or path, for the assignee ("Assigned to me", "Nobody" or one member) and for the time ("Last hour" to "Last 14 days", or a range). The search field takes an email or a URL as typed, and also `user:`, `url:` and `key:value`, and `/` moves the focus to it. Each filter is in the URL of the page. An empty list says why, and it removes one filter at a time.
- **REST API:** `GET /api/v1/projects/{project}/issues` has the new parameters `user`, `url`, `assignee`, `seen`, `from` and `to`. While a job adds the old events, the answer of a search by `user`, `url` or `tag` has `meta.indexing`.
- **Source maps with no release.** Protocol 1.4 has the event field `debug_meta` with the debug ID of each JavaScript file in the stack. The server finds the source map by this ID, so the release of the event does not matter. The upload accepts maps with no `release` when each map has a debug ID. The Releases page lists them.
- **REST API:** `POST /api/v1/projects/{project}/source-maps/missing` tells a build which maps to upload. `GET /api/v1/projects/{project}/source-maps` lists the maps with no release.
- A minified frame on the issue page names the plugin `@mothtrap/vite` first, then the command of the client CLI.
- "Mute" with one click: the issue is quiet until it gets clearly worse. It comes back when one hour has 10 times the events of its busiest hour before the mute, and at least 50 events. The issue page says what ends the mute. The menu beside the button has the mutes of before (for a time, until a date, and with no end) and a new one: until a number of events.
- When a mute ends by itself, the rules "A resolved issue comes back" send an alert. The alert and the issue page say why the issue is back. The `issue.regression` webhook then has `mute` in `data`.
- Delete an issue. An admin or an owner can delete one issue or the selected issues, after one confirmation that says what goes away. The issue goes away at once, and a job deletes its events in small steps, so a delete of a big issue does not stop the ingest or hold the alerts.
- Delete and discard. Mothtrap counts the next events of the error, stores nothing and sends no alert. The issue list says how many errors are discarded. The page "Discarded errors" has the count, the time of the last event and the user of each one, and one button to stop the discard. The title and the culprit stay on that page until then, and a delete with no discard removes them too.
- REST API: `mute_condition` and `mute_count` in `PATCH /api/v1/issues/{issue}`, `DELETE /api/v1/issues/{issue}`, and `GET` and `DELETE` on `/api/v1/projects/{project}/discarded-groups`. An issue has the new keys `mute_condition`, `mute_count` and `mute_progress`, and one issue also has `mute_ended`. `{"status": "muted"}` alone still mutes with no end.
- The token ability `issues:delete`, for the delete of an issue and the stop of a discard with the REST API. `issues:write` does not give it, and the tokens that you have with a list of abilities do not get it. So the text of an event cannot make an AI agent delete an issue. A new token has it only if a person selects it.
- `MAIL_MAILER=ses` sends the emails with Amazon SES. It needs `AWS_DEFAULT_REGION`, `AWS_ACCESS_KEY_ID` and `AWS_SECRET_ACCESS_KEY`. Before, Mothtrap accepted this value but sent no email.
- If `RESEND_API_KEY` is not set, or if SES has no region, the Channels page and the `mail` check of `mothtrap doctor` say so.
- When Amazon SES or Resend refuses an email, "Send a test" tells what to correct: the domain, the key or the permission. Mothtrap then does not try again.
- The page **AI agents (MCP)** in **Account** connects Claude Code, Codex, Cursor or another agent. It makes a token for each agent, shows the commands to copy, and shows when the agent connects. One connection opens all your projects. The user menu and **Integrations** have a link to the page.
- **MCP:** `get-project` tells an agent why a project has no new events and who gets its alerts. It has the settings, the last event, the events that the server refused with the reason and the fix, the reason when the server sends no email, the environments, the members with their ids, the alert rules and the channels. It has no secret and no email of a member.
- **MCP:** `create-alert-rule` adds an alert rule. It uses the channels of the general rules of the project, or the only channel of the organization. It never uses the channel of another project. In all other cases, a person must choose the channel in the dashboard. If the project has the rule, the tool returns that rule and changes nothing. If the rule sends no alert, `warning` says why. An environment that the project does not have is an error with the known names. It needs `projects:write` and the admin or owner role. No MCP tool changes, pauses or deletes a rule.
- **MCP:** `list-issues` has the filters `user`, `url`, `assignee`, `seen`, `from` and `to` of the REST API, for one project and for all your projects. While a job adds the old events to the search, `meta.indexing` tells the agent that an empty list is not final.
- **MCP:** `mute-issue` takes `mute_condition` and `mute_count`, as the REST API does. The mute then ends when the issue gets clearly worse, or after a number of events.
- **MCP and REST API:** `get-project` and `GET /api/v1/projects/{project}/health` have `discarded`: the number of the discarded errors and of their events. No MCP tool deletes an issue or starts a discard.
- **REST API:** `GET /api/v1/projects/{project}/health`, `/members` and `/channels`, and the routes to list, create, change and delete the alert rules of a project.
- **REST API:** a project has the fields `issue_limit_per_minute`, `scrub_defaults`, `scrub_rules` and `scrub_allow`. `PATCH /api/v1/projects/{project}` and the admin MCP tool `set-setting` change `issue_limit_per_minute`.
- An issue in the REST API and in the MCP tool `list-issues` has `times_sampled`: the events that Mothtrap only counted.
- Keyboard shortcuts on the issue page: `e` resolves, `m` mutes, `a` opens "Assign", `j` and `k` go to the next and the previous issue of the last list, and `?` shows the shortcuts. "Next issue" and "Previous issue" are also buttons.

### Changed

- On SQLite, the tag filter reads a table with the distinct tags of each issue, so it is much faster on a large database. After the upgrade, a job adds the old events to this table. Postgres reads the tags of the events, as before.
- The issue list of one project with all statuses reads each status by its index, so it is faster on a large project.
- `users_seen` counts a user with only a username or an email. Before, it counted only a user with an `id`.
- **REST API:** the issue list answers `422` for a query parameter that it does not have.
- The environment choices of the issue list are the oldest 100 environments, and the release choices have the releases with a deploy or a source map first. So invented names from a public browser key do not hide the real ones. The release control takes a release that is not in the list.
- An issue keeps at most 100 environments and 1,000 releases for the filters.
- `source-maps:prune` keeps a map for 90 days or more. It counts the days from the newest build of the project, so the maps of the live build stay. Before, a map that no event used in the event retention went, also when the site used its build.
- When a project reaches its limit of source maps, an upload removes the oldest maps with no release first. It never removes a map of a release, or a map that a build used in the last 24 hours. The answer has the number in `data.removed`.
- For one event, the ingest uses at most 50 MB of source maps. The first map always parses. A frame over the limit stays minified, and the issue page says why.
- When two maps of a project have the same debug ID, the map of the last build wins.
- `mcp:connect` prints the Claude Code command with `--scope user`. Before, Claude Code added the server only for the folder where you ran the command. See [UPGRADING](docs/UPGRADING.md#mcp).
- `mcp:connect` tells where the agent stores the token. With `--json`, this text is in `note`.
- The commands for Codex and Cursor read `MOTHTRAP_CODEX_TOKEN` and `MOTHTRAP_CURSOR_TOKEN`. A permanent `MOTHTRAP_TOKEN` replaces the login of the client CLI. A config that has `MOTHTRAP_TOKEN` continues to work.
- With no `--token`, `mcp:connect` tells you to run it with `--token=new`. Before, it named `token:create`, which makes a token that can also change projects and write releases, with no expiry.
- `mcp:connect` starts the instance-admin server in its own Claude Code session. In a session that also has the product server, the text of an error can ask the agent to use an admin tool.
- **MCP:** `list-issues` with no `project` lists the issues of all your projects, in the same order. Before, `project` was required, and an agent called the tool one time for each project. Each issue has its `project` (id, slug and name).
- When an MCP tool needs a project, the error tells the agent to call `list-projects`.
- The end of a mute with a time sends an alert. Before, the issue came back with no message.
- The instructions of the product MCP server are shorter. The README of the client CLI has its install steps.
- The MCP servers no longer say that they have resources and prompts, because they have none.
- **Project settings:** the retention, the limits, the PII rules, the platform and the project id are in the closed part "Advanced". Its first line gives the present values, and no setting is gone. The name has its own button. The branch, the source root and the path prefixes of the repository are in an "Advanced" part too.
- **Passwords:** a password needs only 12 characters or more. The rule for capital letters, numbers and symbols is gone. In production, the app refuses the 4,000 most common long passwords, one repeated character, a plain sequence such as `123456789012`, and the email of the account. The list is in the binary, so the app asks no other service. It comes from [SecLists](https://github.com/danielmiessler/SecLists) (MIT license). The invitation page and the reset page ask for the password one time and have "Show the password".
- The pages use the same names as the menu: "Alerts", "Channels", "Keys" and "Setup guide". More pages show their path at the top.
- The texts of the pages are shorter. The page of a browser key with no list of origins says "Allowed origins: any." in place of a warning.
- The profile page asks for the current password only after a change of the email address.
- The message after a change of one issue names the issue, for example "MOTH-3 resolved."
- The nginx config of the installer and of the README also sends `X-Real-IP`, so `mothtrap doctor` finds nginx when `APP_URL` has http.
- The link "Set up email" opens a section of the README with only the email variables.
- The error pages have the logo and the font of the app. The page of a missing issue links to the issues of the project.

### Fixed

- The settings page and the Keys page no longer say "No limit" when a project or a key has no rate limit of its own. They show the limit that applies, for example the default of 1,000 events each minute (`MOTHTRAP_DEFAULT_RATE_LIMIT`).
- An error in a file that Vite 8 loads with `import()` stays one issue when a build moves the helper code of Vite to another file. The frame of this code is no longer code of the app, and it shows with **All frames**. A small number of errors can get a new issue one time. Read [UPGRADING](docs/UPGRADING.md#source-maps).
- The issue page no longer asks for source maps for a minified frame that is not code of the app.
- After the upload of a map with a new debug ID, the next events use it after at most 5 seconds. This helps a server that runs the build in the live folder.
- After a delete and a new upload of the same source map, the worker reads the map again after at most 30 seconds. Before, it waited one hour.
- The `export MOTHTRAP_TOKEN` line of `mcp:connect`, `/llms.txt` and the API tokens page has quotes. Without them, a shell reads the `|` of the token as a pipe.
- On Postgres, the ingest stays fast when one user has nearly all the events, for example a service account. Before, the check of the user could read the full table `events` for each event.
- The admin MCP tool `invite-user` answers `email_sent: false` when the server sends no email. Before, it answered `true` with `MAIL_MAILER=log`.
- The Channels page no longer shows parts of a Slack, Discord or webhook URL. It shows only the scheme and the host, because the path is a secret.
- `mothtrap doctor` gives fewer false warnings. The heartbeats are `ok` in the first 2 minutes after the start. `mail` is `ok` when the server has no mailer and no active email channel. `trusted_proxies` ignores a request that did not come through a proxy, for example `curl` on the server itself. Its text no longer says that the address is a proxy: trust the address only if it is your reverse proxy. The text output of `doctor` and `status` no longer ends with a note about the config of v0.2.0.
- **MCP:** `path_warning` finds more paths that leave the repository in zsh: an escaped character no longer ends the brackets of a path.
- The OpenAPI document has the types that the server sends. `GET` and `POST` of a project give an object. `lineno`, `colno` and the count of a tag are integers. `request.data` is any JSON value. The Laravel facts are objects. The document also has the missing `422` and `429` answers.

### Removed

- **The `smtp` mailer.** Mothtrap uses the mailers of the framework: Amazon SES and Resend. With `MAIL_MAILER=smtp`, the new version starts and takes events, but it sends no email. The Channels page and `mothtrap doctor` show a warning. The variables `MAIL_HOST`, `MAIL_PORT`, `MAIL_USERNAME`, `MAIL_PASSWORD`, `MAIL_SCHEME`, `MAIL_ENCRYPTION` and `MAIL_EHLO_DOMAIN` have no effect. The `failover` mailer now tries Resend, then Amazon SES.

## [0.11.0] - 2026-12-25

The upgrade adds three migrations. `add_regressions_rules` adds the alert rule "Regressions" to each project whose "New issues" rule has no change and that has no rule for regressions. The rule uses the channels of "New issues", so expect an alert when a resolved issue comes back. `add_hide_emails` adds the column `projects.hide_emails` with a constant default. `add_event_clients` adds three empty columns to `events` and the table `issue_clients`. On SQLite, it also replaces an index of `events`, which takes some seconds for each million events. The migrations change no old row. Read [From v0.10 to v0.11](docs/UPGRADING.md#from-v010-to-v011) before the upgrade.

The PII rules now keep the cause of an error. **Email addresses now stay in new events, in the titles of new issues, and in the alerts and tickets of these issues.** To remove them as before, turn on **Hide email addresses** on the settings page of the project. The issues do not change: each error stays in its issue.

The answers of the MCP servers also change. Read [docs/UPGRADING.md](docs/UPGRADING.md) if a script or an agent uses the MCP tools.

### Added

- Mothtrap reads the browser, the system and the device of the visitor from the `User-Agent` header, for example `Chrome 143`, `iOS 18.2` and `iPhone`. The issue page has them. In the REST API, `client` of the event in `GET /api/v1/issues/{issue}` and in `GET /api/v1/projects/{project}/events/{event}` has them. In the MCP servers, the event of `get-issue` and `get-event` has `client`. A list of events does not have it. An old event has the values too. If a browser hides a fact, the value has no version or is `null`. For example, Windows 11 gives `Windows`.
- The tag filter of the issue list, the REST API and the MCP servers finds the browser, the system and the device of the user agent, for example `browser:Chrome`, `os:iOS` and `device:iPhone`. The tag summary of the issue page shows them. The names have no version. If the app sends a tag with the same key, the tag of the app wins. Events from before the upgrade are not in the filter.
- If an event of a browser key has no `User-Agent` header, the server fills it from the HTTP call. The server fills the address of the visitor only when the SDK asks for it, as before.
- The switch **Hide email addresses** on the settings page of a project. It is off by default, for new and for existing projects. The REST API has the field `hide_emails` in `GET` and `PATCH /api/v1/projects/{project}`. The switch also applies to the names of keys and to the transaction, the logger and the server name. It also applies to the type of an exception and the category of a breadcrumb. The admin MCP tools `get-settings` and `set-setting` have the setting `hide_emails`, and the audit log of the tools records the change.
- The PII rules filter the path of a webhook of Slack, Discord, Make, Zapier, Telegram and Microsoft Teams, and the token of a Telegram bot. The host stays.
- The PII rules filter more names: `nip`, `clabe`, `totp`, `mfa_code`, `2fa_code`, `two_factor_code`, `one_time_code`, `login_code`, `sms_code` and `backup_code`.
- The name of a route parameter is a key name for the PII rules. For the route `/password/reset/{token}`, Mothtrap filters the value in the URL, also when it is short. For a name such as `{hash}` or `{slug}`, a long value stays.
- `tests/fixtures/scrub/filter-cases.json` has the cases of the PII rules that the server and the SDKs share.
- The setup guide has the step "Where do alerts go?". It takes an email address, or a Slack, Discord or other webhook URL, and finds the type from the text. If the organization has a channel, one click uses it. Then the step shows the channels of the project with "Send a test". If the server does not send email, the step asks for a webhook and names the variables that turn email on.
- The setup guide has the steps for plain Vue and for FastAPI, and the tab "Other" with the URL, the keys and a `curl` command.
- The setup guide has "Make a new server key". It adds a server key and puts it in the steps. The other keys do not change, so a running app does not stop.
- An owner can change the name of the organization on the page of the members.
- A new project has the alert rule "Regressions", so an error that comes back sends an alert. Before, no rule existed for it.
- If the server sends email, the owner of a new instance gets the alerts of the first project by email with no other step.
- The issue list, the alert rules and the setup guide say when no one gets the alerts of a project, or of some of its rules. A paused channel does not count, and an email channel does not count on a server that sends no email. The text names the paused channels and the email channels that do not work. The page of the alert rules lists the channels of the organization, each with the projects that use it. One click adds a channel to the rules that have none. A channel that a person adds for a project has the project in its name, for example "Slack (Shop)".
- The page of the channels has "Add to all alert rules" for a new channel and for a channel with no rule.
- Each answer of an MCP tool with text from an app starts with the key `notice`. The notice names the fields that come from outside and tells the agent not to follow instructions in them. Before, only `get-issue` and `get-event` had a notice, and a title or a release of `list-issues` could give instructions to an agent. The browser key is public, so any person can send such a title. The instance-admin tools `read-recent-errors` and `get-queue-health` have the notice too.
- The MCP tools show an invisible character as a code, for example `<U+202E>`. These are the control characters, the characters that change the direction of the text and the other characters with no shape. They can hide an instruction from the person who reads the answer.
- **MCP:** `get-issue` and `get-event` take `section` and `offset`. A section reads one part of an event in full: `exceptions`, `breadcrumbs`, `request`, `contexts`, `tags` or `activity`. `next_offset` gives the next call.
- **MCP:** `get-issue` and `get-event` show the last comments and the last activity of the issue, and `issue.times_sampled`. An agent can now read the comments of the team and its own comments.
- **MCP:** each code location has `repository_path`, the path to open in the repository. A path or a URL has one of three levels, in its location and in its frame. With no mark, it is one name in bash, zsh and PowerShell. `path_note` tells the agent to put a path in single quotes, for example `app/(shop)/[slug]/page.tsx`. `path_warning` tells the agent not to use a path that can leave the repository or run a command.
- **MCP:** `code_locations` has the in-app frames of the full exception chain. Before, it had only the frames of the first exception, so a failed queue job with a wrapper gave an empty list. `exception` and `index` name the frame in `exceptions`.
- Each MCP tool with an `issue_id` takes the short id of the issue, for example `MOTH-48213`. Before, only `get-issue` took it.

### Changed

- The first setup asks for a name, an email address and a password. It does not ask for the password two times. The organization and the first project get a default name, and you can change each name later.
- The steps of the setup guide have the new server key, so there is no text to replace. The test error is the last necessary step, after the start of the SDK in the app. The title "Optional" shows where the necessary steps end. After one minute with no error, the guide says what to check. For a front end, one line in the browser console sends the test error, so no test code stays in the app.
- The name of an organization or a project is one line with no hidden character. Before, a name with a line break stopped the email of an invitation.
- The platforms of a project have Django and FastAPI. The form of a new project and the setup guide have the same list. The steps for Vue with Inertia are in the steps for Vue.
- The form of the first setup names everything that a password misses in one message.
- The steps have no example release. They show how the build gives the release, where the SDK needs it.
- A new project has no platform until you choose one. If you choose none, the first event sets it.
- The setup guide opens the steps of the platform of the project. After the first issue, the menu does not show the guide. The page of the keys has a link to it.
- The PII rules keep `true`, `false`, `null` and an empty value under each name, for example `authenticated: true`.
- The PII rules filter `code` and `key` only in the query, the form, the body, the headers and the URL of a request. They also filter a `code` that looks like a secret in the data of a request that an app logs. In the context, the tags, the breadcrumbs, the variables and the messages, they stay, for example `code: "card_declined"`. A name such as `api.key` or `mfa.code` does not stay.
- The PII rules keep a name with the end `_type`, `_provider`, `_status`, `_enabled`, `_method`, `_count`, `_at` or `_expires_in`, for example `auth_provider`. The name `oauth_app` also stays.
- The PII rules keep the value of more names that hold no secret, for example `session_driver`, `auth_guard`, `ssh_key_path`, `token_id` and `account_sid`. A long random value under such a name is filtered, but not under an id.
- The PII rules keep the numbers of a language model, for example `tokens_used`, `token_usage` and `ratelimit_tokens_remaining`. They also keep `eos_token` with a mark such as `<s>`.
- The PII rules keep more values of a configuration, for example `session.timeout`, `token_ttl: 3600`, `password_length: 12` and `password_algorithm: argon2id`.
- The PII rules keep `tokenizer`, `call_sid`, and a name with the end `_mode`, `_source`, `_strength` or `_error`. They also keep `authenticator` when its value is a usual word.
- After the name of a password, a PIN or a secret, a usual end keeps only a value of its form. For example, `password_attempts` keeps a number and `password_type` keeps a word such as `bcrypt`. `password_check` is a password, so it is filtered.
- The PII rules keep a number of tokens, for example `max_tokens: 4096`.
- The PII rules keep the messages and the rules of a validation, for example `errors.password: ["The password is too short."]` or `Too short`.
- The PII rules look at each field of an object with the name `session`, `auth`, `authStore` or `sessionStore`. A text with this name is still filtered. In such an object, more names are filtered, for example `seed`, `ticket` and `remember_me`.
- In the URL of a request, the id of a record stays under the route parameters `{session}` and `{key}`, and under `{pin}` in `/pins/{pin}`. A name with words stays under `{key}`.
- An email address stays, but not in the login of a URL.
- A card number needs the first digits and the length of a card brand. An order number or an IMEI with a correct check digit stays. The rule also knows Troy, Uzcard, Humo, Napas, mada, BC, Belkart, DinaCard, Elcart, T-Union and the long numbers of UnionPay.
- If two keys of a JSON body have the same name after the PII rules, the second key gets a number. Before, one of the two values was lost.
- A new channel joins each alert rule of the organization that has no channel that works, and the message names the result. Before, a new channel had no rule and got no alert. A paused channel does not work, and an email channel does not work on a server that sends no email. A rule with a channel that works does not change. A channel that a person adds in the setup guide or on the alert rules of a project joins only the rules of this project.
- A new project uses the channels that the rules "New issues" and "Regressions" use in each other project. If the other projects have no common channel, the new project has none, and its setup guide asks for one. If no other project has a channel that works, the new project uses all the channels of the organization that work.
- The limit of 10 alerts in 5 minutes for each rule also holds the alerts of issues that come back. Before, each of them sent its own alert, so a bulk resolve could send hundreds. One message has the count of the others, the most severe issues and a link.
- If the server sends no email, the form of a new channel starts with Slack. Email stays in the list, with a note.
- **MCP:** an answer of `get-issue`, `get-event` or `list-events` has at most 24,000 characters. Before, an issue with 60 frames and 60 breadcrumbs had about 102,000 characters, and many agent clients cut or refused the answer. `get-issue` and `get-event` now give a summary. It starts with the crash frame and the frame of the root cause, with their source lines. Then it has the other frames of the app, the last breadcrumbs, the last comments and more, until the answer is full. `omitted` names each part that is not complete and says how to read it. `list-events` makes the texts shorter when a page is too long.
- **MCP:** the summary has no `raw_frames`, no `vars` and no headers, cookies, query, body or `env` of the request. The sections `exceptions` and `request` have them.
- **MCP:** a code location has no `abs_path`, no `module` and no `context_line`. Its frame in `exceptions` has them. A location with no `filename` keeps `abs_path`, and a location with no frame in the answer keeps `context_line`.
- **MCP:** `mcp:connect --token=new` makes a token that can read the errors and change the issues: `issues:read`, `issues:write`, `projects:read` and `releases:read`. Before, the token also had `projects:write` and `releases:write`. `install --with-token` still makes a token with all the abilities.
- **MCP:** `assign-issue` with no assignee is an error and changes nothing. To remove the assignee, send `assignee_id` with the value `null`. Before, a call that forgot the assignee, or a null `assignee_email`, removed it.
- **MCP:** a project slug that is in more than one of your organizations gives the error `ambiguous_project` with the choices, for example `acme/shop`. Before, the tools read the project of the first organization, and the instance-admin tool `set-setting` changed the oldest project. The REST API already worked this way.
- **MCP:** a call to a tool that the token cannot use gives the tool error `missing_ability`, which names the ability. Before, the answer was "Tool not found". The fix names all the abilities for the new token.
- **MCP:** a title, a culprit or a message in a list has at most 300 characters. A longer text ends in `…`, and the key `truncated` says how to read it. The answers of the tools that change an issue do the same.
- **MCP:** an error for a wrong value names the correct values. An internal error has a code and a fix.

- The issue page has a new order. The first screen has the message, the facts of the event (user, environment, release, URL or job) and the stack trace with the error line open. The counts, the chart, the tags and the activity are in a column on the right. On a narrow screen, one line above the stack trace has the number of events, the number of users and the age of the issue, and the column comes after the event.
- The issue page and the issue list show the message first. The second line has the short class name and the place of the error, for example `QueryException · SyncInventory::handle`. The full class name is in the stack trace and in the tooltip. The stored title does not change, so the grouping, the API, the MCP servers and the alerts are the same.
- The issue page shows each fact one time. "Request" has the route and the action, and "Job" has the data of the queue job. One line has the system, for example "Linux 6.8 · PHP 8.4.28 · Laravel 13.17.0". "Raw event" has the event ID, the size, the SDK, the source and the time of arrival.
- "Create ticket" and "Link a ticket" are now one menu "Ticket" next to "Assign". Each member can link a ticket, also with no integration. Then the menu of an admin has a link to the Integrations page too.
- The dialogs of the "Ticket" menu keep the text and show the error when the server refuses a ticket.
- If the first frame of an error is minified code, the page shows the command of the client CLI that uploads the source maps, with the release of the event. A value with a character that can run code in a shell does not go into the command: the command shows `YOUR_RELEASE`. For an event with no release, the page says that source maps need a release.
- The event navigation shows the local time when the event occurred, with the seconds, so the events of a burst are different. The error line of a stack trace wraps, so all of it shows.
- On a phone, line 2 of the issue list has two rows and always shows the function. The table with all columns starts at a width of 1280 px, because the column of the title was too narrow at 1024 px. From 1024 px, the 24-hour chart shows.
- The demo events pass the default PII rules. Before, the demo showed `[Filtered]` for an email address that the rules keep. The newest demo event is from the time of the command, so the 24-hour chart has no empty hours at its end.
- A release that is a commit of 40 characters shows 7 characters. The copy button gives the full value.
- "Copy the event JSON" gives the protocol name `mothtrap`. Before, it gave `rustybar`. The REST API and the MCP servers still give the stored value.

### Fixed

- A phone number that the app gives in the data of the user stays. Before, some numbers became `[Filtered]`, for example some German and Austrian mobile numbers, because they passed the check of a card number. The number must have `+` before it. The other PII rules and the issues do not change.
- A stored event with very many values does not use all the memory of the server. An event of 1 MiB with 500,000 numbers used about 200 MB for each read. 5 reads at the same time used more than 800 MB. A person with the browser key of a project can send such an event. Now a read of the event builds at most 50,000 values of its free data, for example `extra` and the local variables. A larger event has `omitted_values` in the REST API and the MCP servers, and the issue page says so. The events that you have do not change. A large real event, with 120 frames and 100 breadcrumbs, has about 7,000 of these values. The tags have their own limits: see "very many tags" below.
- A new event keeps at most 50,000 values of its free data. An event with 500,000 small values compresses to 1 KB, but the worker needed as much time for it as for hundreds of normal events, and all projects share the worker. The values over the limit used this time and no page showed them. Now the worker keeps the first items of each list and object, before the PII rules. A list or an object that lost items says how many, `contexts.mothtrap.values_omitted` has the number of lost values, and `omitted_values` includes it. The issue of an event does not change.
- A batch of large events uses much less memory in the server. Before, the worker kept all the parsed events of a batch at the same time. One request with 10 events of 1 MiB could use 480 MiB, and 100 such events could use more than 3 GiB. Thus a person with the public browser key could stop a small server. Now the worker prepares the large events one at a time, and a batch has at most 8 MiB of records, also for a large backlog. The speed for normal events does not change.
- A batch that the database writes too slowly does not stop the worker. Before, a write of more than 60 seconds was tried again with the same batch with no end, and no later event of any project was stored. Now the worker writes a smaller part of the batch. One event that does not end in time 4 times, with more time for each try, goes to the dead-letter folder. A locked database does not make the batch smaller.
- An event with very many tags does not use all the memory of the server. The ingest had no limit for the tags, and the tag summary of an issue built each key. One event with 75,000 tags used about 250 MB for each read of its issue, and 4 such events used 670 MB. A person with the browser key of a project can send such an event. Now the ingest keeps at most 200 tags of an event: the first ones, and always `environment`, `release`, `browser`, `os` and `device`. `contexts.mothtrap.tags_omitted` has the number of the others. The database makes the tag summary, with at most 100 keys. It starts at the newest event, and stops after 5,000 events or 50,000 tags. If there are more keys, `omitted_tags` in the REST API and the MCP servers has their number, and the issue page says so. For the events that you have, the issue page shows at most 200 tags of each event. The filter by tag finds each stored tag.
- The settings page and the page of the alert rules show at most 500 environments, the oldest ones, and say how many more there are. Before, a person with the browser key could make these pages very large, with a new environment in each event.
- An event that is too large for the database keeps `contexts.mothtrap`, so it still says which data it does not have.
- The setup guide does not go back to "Waiting for the first event" when the retention deletes the events of a project. It shows the oldest issue.
- A new key works at once. Before, the ingest answered `403 invalid_key` for up to 5 seconds, and the SDK of a new app then stopped. For a key that it does not know, the ingest now looks in the database one time. Each server process does at most 20 of these reads each second, and 5 for each client address, so wrong keys do not load the database.
- The event chart had another color in the dark theme. Now it has the gray of the charts in the issue list.
- A long name of a project or a channel made some pages wider than a phone.
- The page "Forgot password" said that it sent a reset link on a server that sends no email. Now it shows the command that makes the link. The page says the same for each email address.
- The activity of an issue that came back says "reopened this issue: it came back in 1.4.0".

### Security

- The PII rules now apply to the tags. Before, a tag such as `api_key` kept its value.
- The PII rules now apply to the fragment of a URL, for example `#access_token=x`.
- The PII rules filter a card number that has other digits before or after it.
- The PII rules filter the full password of a URL when the password has an `@` in it, for example in `postgres://app:p@ss@db/app`. The rule also applies to a URL that is percent-encoded one or two times.
- The PII rules filter the full password after a name such as `passwd:` when the password has a `,`, a `&` or an `@`, for example in `passwd: a,b=c@db.test`. The host stays.
- The PII rules filter a password with a `/` or a bracket before a host with no scheme, for example in `root:ab/cd@db.example.com`. An address in a path stays.
- The PII rules filter `access` and `refresh` in an object `auth` or `session` when the value has the form of a token.

## [0.10.0] - 2026-12-24

The upgrade adds database migrations. They create empty tables, add the columns `projects.issue_limit_per_minute` and `issues.times_sampled` with a constant default, and add the empty column `projects.scrub_allow`. They change no old row. One migration changes indexes of `events` and `event_tags`, and builds two indexes from the stored events. The time of the upgrade grows with the database. With 500,000 events, the new indexes used 10 to 18 seconds of processor time on SQLite on a fast computer. If the container stops during a migration, the next start runs it again. Back up the `/data` volume first.

After the upgrade, each project has a limit for each issue of 100 events each minute. Over the limit, Mothtrap counts the events of the issue but does not store their details. To store each event as before, clear the field **Limit for each issue** on the settings page of the project.

After the upgrade, expect more alerts from these rules:

- A threshold rule can send one alert for each issue in one cooldown. v0.9.2 sent 1 for all the issues. The rule can also alert one more time for an issue that it alerted for before the upgrade, because v0.9.2 did not store the issue of the last alert.
- A rule "A new issue" with a minimum level sends an alert for an old issue that gets worse.

Each rule sends at most 10 alerts one by one in 5 minutes for the events of the server keys, and 10 for the events of the browser keys. Then one message for each kind of key has the count of the others, so a storm sends fewer messages than v0.9.2. A regression always sends its own alert.

The rules that put events into issues are new, and there is nothing to configure. After the upgrade, the old errors continue in their issues, with the same status, mute, comments, assignee and count. If an old issue mixed two causes, the first cause that comes keeps the issue and gives it its title, and the other cause makes a new issue with its alert. An event of a browser key changes no title. If the new rules join some old issues of one cause, one of them gets the new events, and the others stay as they are. `docs/UPGRADING.md` has the full list.

Expect fewer alerts from a threshold rule with a minimum level, because it now counts only the events of that level or more severe.

The default PII rules are now the rules of the newest SDKs. They change the message of some errors, and the message can be a part of the grouping. Thus an old error with no exception, or with an exception that has no stack trace, can make a new issue one time after the upgrade. Read [From v0.9 to v0.10](docs/UPGRADING.md#from-v09-to-v010) for the errors that change.

A cursor of `GET /api/v1/issues/{issue}/events` from before the upgrade is not valid after it. Start again from the first page.

A downgrade to v0.9.2 works on SQLite with no change of the database. A delete of a project is slow after the downgrade, because the upgrade removes an index of the tags. v0.9.2 ignores the new tables and columns, keeps the levels, and drops a waiting `escalation` signal after 5 attempts. It counts a waiting record of repeated events in the spool as 1 event. To keep these counts, wait until the spool is empty before the downgrade. After a downgrade, each error that had an event after the upgrade makes a new issue with its alert, because v0.9.2 does not know the new rules. If the old issue is muted, the new one is not. The new issues stay after the next upgrade.

### Added

- A limit for each issue. After 100 events of one issue and one key in one minute, Mothtrap counts the next events of that issue but does not store their details. These events do not use the rate limit of the project and of the key, so the rare errors still come in during a loop. The event count, the last seen time, the charts and the threshold rules include them. The count of the users and the tags do not, so the pages show "at least" before that count. An event that opens an issue, raises its level or fires a threshold rule is always stored. The issue page says that the issue is sampled, and how many events have no details. Each project can change the limit or turn it off on its settings page.
- A notice for lost events. When the server refused or dropped events of a project in the last 24 hours, the issue list shows how many, the time of the last one, the reason and the next action. The server stores one count for each project, hour and reason for 30 days.
- One message for an alert storm. Each rule sends the first 10 alerts of 5 minutes one by one. It counts the later alerts, and then sends one message with the count, at most 5 of the issues with the highest level, and a link to the issue list. The events of the browser keys have their own count, so a visitor of a page cannot hold the alert of a server error. The webhook body has the new type `alert.held`. Its `issue` and `event` are `null`, and `data` has `count`, `window_minutes`, `url` and `issues`. If a webhook receiver refuses an unknown type, change the receiver before the upgrade.
- An alert for an issue that gets worse. When the level of an issue increases to the minimum level of a rule "A new issue", the rule sends one alert. A rule "A resolved issue comes back" does the same for an issue that came back. The webhook body has the new type `issue.escalation`, and `data` has `level` and `previous_level`. If a webhook receiver refuses an unknown type, change the receiver before the upgrade.
- An `issue.regression` alert says when the regression also raised the level. Then `data` has `level` and `previous_level`. For the other regressions, `data` stays `null`. A rule "A new issue" with a minimum level can also send this type.
- An alert for a rise of the level and an alert of a threshold rule open the event of the alert, not the newest event of the issue. The webhook body has the new key `event.url` for these alerts. `issue.url` does not change.
- The activity of an issue shows each rise of the level, with a link to the event.
- The rule form explains the environment and the level for each trigger.
- **Allowed keys** on the settings page of a project: exact key names that the default PII rules do not filter, for example `token_type`. Card numbers, email addresses and known tokens in the value are still filtered. An extra key word of the project wins over an allowed key.

### Changed

- The events of an issue are in the order of the receive time, then the id. This applies to the links **older**, **newer** and **oldest** of the issue page, to the tag summary and to `GET /api/v1/issues/{issue}/events`. Before, they used the order of the ids, so a late event from the spool showed as the newest.
- `events:prune` and the delete of a project remove at most 1,000 events in one transaction. On SQLite, they wait 100 ms between two transactions, so the ingest can write.
- On SQLite, the scheduler updates the statistics of the query planner each day at 04:00.
- One cause is one issue. The new grouping rules apply to all the projects after the upgrade, and the old issues continue. These cases change:
  - These errors no longer share an issue: the errors of functions with no name in one file (Express routes, PHP closures, timers, lambdas), of two files with the same name, of two jobs or scheduled commands that fail in the framework with different messages, of two services on two ports of one host, of two exit codes or HTTP statuses, and a PHP memory limit and time limit in one file.
  - These errors no longer make more issues: a recursion of another depth, a function that a source map cannot name, a PHP closure after an upgrade to PHP 8.4, and a message with another long id, URL path, email, duration, quoted sentence or value of an SQL query. A counter of 2 digits or more in a name also counts as data, for example `job42` and `web-12.example.com`. Some ids, mostly short ones, can still make their own issue, for example `ord_abXkQp` or `K7QX2MPA`.
  - The issue of an exception group shows a cause of the group, not only `ExceptionGroup`.
- `grouping_version` of a project in the REST API and in the MCP tools is now the version of the rules of the server: `2` for each project. The settings page does not show it.
- The default PII rules filter more secrets, also when an app uses an old SDK or its own client. New are:
  - keys such as `db_pass`, `passphrase`, `userOTPCode`, `security_code` and `credentials`
  - private keys, known forms of access tokens, `Basic` credentials and an email address with `%40`
  - `key: 'value'`, `password: value` with a digit, `:key => "value"`, `--password value`, `<password>value</password>` and request headers in a text
  - a secret in the value of a usual key, for example `url='https://a.test/?api_key=x'`
  - a value in quotes that was cut before the closing quote, and a value with `,`, `;` or a bracket
  - an object, a list or a number in JSON text, and JSON in a string of JSON.
- The default PII rules keep more usual values: `author`, `token_count`, `session_lifetime`, `boarding_pass`, `country.code`, `errors[].code`, `sort.key`, `cache.key`, `className`, `businessName`, `secretary`, `authentic`, `possession`, `password=?` and `prompt_tokens=5`. A UUID, a time in milliseconds and a date with a time are no longer card numbers.
- The level of an issue is the level of its most severe event. Until v0.9.2, it was the level of the first event. The issue list, the level filter, the REST API, the MCP tools and the alerts read the same value. A less severe event does not lower the level. When a resolved issue comes back, it gets the level of the event that opened it, so a resolve clears a wrong level. A resolved issue that does not come back keeps its level. The upgrade does not change the level of the existing issues: the next more severe event raises it.
- A threshold rule with a minimum level counts only the events of that level or more severe. Before, the rule compared its level with the issue and counted all the events.
- The entry scripts of Laravel and Django (`artisan`, `public/index.php`, `frankenphp-worker.php`, `manage.py`, `wsgi.py`, `asgi.py`) and the native frames with no file (`JSON.parse`) are not app frames in the new events. The culprit of a new issue is thus the function of the app, or the transaction, for example the name of the job. An `in_app` value from the SDK wins.
- A link to an event that the retention deleted opens the newest event of the issue with a notice. Before, the page was 404. The REST API still answers 404.

### Fixed

- The ingest became very slow when one user had many events, for example a service account. With 75,000 events of one user, each event of that user on a new issue took about 100 ms to write. Now it takes less than 1 ms.
- The issue page of a large issue is fast. The times here and in the next point are from a SQLite database with 500,000 events and one issue with 150,000 events. The tag summary takes about 20 ms, not 750 ms. The links to the other events take less than 1 ms, not 85 to 250 ms.
- The tag filter of the issue list is fast on SQLite. A filter with one tag takes about 25 ms, not 300 to 700 ms. A filter with three tags takes less than 10 ms, not 3.5 seconds.
- The event list of the REST API and of the MCP tool `list-events` starts at the cursor. Before, each page read the events before it.
- The MCP tool `get-issue` with an `event_id` reads one event. Before, it read each event of the issue.
- The releases page reads the numbers of the releases from an index only.
- An event cannot stop the server again and again. If the process stops two times while the worker reads or prepares one event, the worker moves that event to the dead-letter folder and continues. `/healthz` counts it under `crashed`. A stop during a call to the database does not count. `mothtrap doctor` warns when the folder has events, and `docs/ingest-health.md` tells how to send them again. Before, the worker read the same event after each restart.
- The server rejects an event that the worker cannot read: an event with more than 128 levels, with a number that is too large, for example `1e999`, or with the key `$serde_json::private::RawValue`. The answer for the item is `invalid_item`. If an object starts with this key, the server refuses the full batch with `invalid_json`. Before, the answer was `accepted`, and then the worker dropped the event.
- An event with half of an emoji is stored. Some SDKs cut a long text in the middle of an emoji. Before, the server answered `202 accepted`, and then the worker dropped the event. The server now reads such a half as `\ufffd`, the replacement character.
- The cooldown of a threshold rule applies to each issue. Before, one noisy issue stopped the alerts of the rule for all the other issues until the cooldown ended.
- A rule with a minimum level sends an alert for an issue that starts below the level and then gets worse. Before, the rule never sent an alert for that issue.
- A threshold rule with an environment sends its alert when the last event of a batch is from another environment. Before, the dispatcher refused that alert, and the rule was silent until the next window.
- Two alert dispatchers that read the same signal send one alert. Before, a dispatcher that stopped for more than 2 minutes and lost its lock could send the same alert again.
- One project that sends large batches cannot use all the decode slots of the server. It gets at most half of them. Before, the events of the other projects got `429 busy`, first on a server with 1 or 2 CPUs.
- A power loss on SQLite does not lose stored events. Each commit now goes to the disk (`PRAGMA synchronous = FULL`). Before, the server could remove a batch from the spool before the database had it on the disk. A power loss can still lose the counts of repeated events from the last 2 seconds. A commit can take longer on a slow disk.
- `mothtrap migrate` on SQLite does not check all the foreign keys of the database after each migration. Before, one old row with no parent stopped the upgrade, and a large database made the check slow.

## [0.9.2] - 2026-12-23

Mothtrap v0.9.2 corrects the setup of the GitHub App. The ingest and the REST API do not change. v0.9.2 adds no migration and no app variable. To upgrade from v0.9.1, pull the image and start a new container with the same volume.

### Fixed

- **Continue to GitHub** opens GitHub. In v0.6.0 to v0.9.1 the browser blocked the form with no message, because the page kept the content security policy of the page before it. The page now loads as a new document, and only this page can post to GitHub. For v0.9.1, read [the workaround](docs/integrations/github.md#continue-to-github-does-nothing).

### Changed

- The Integrations page shows the GitHub setup as 3 steps, with the state of each step and the next action. Step 3 links to the first project with no repository that the GitHub App can read. A removed or suspended installation does not count as done, and step 2 says how to correct it.
- The page before GitHub shows the app, what to do on GitHub, and each permission with its reason. It says when GitHub does not open, when the browser blocks GitHub and when the page expires. If the browser is not on the address in `APP_URL`, the button is off.
- If a step on GitHub does not finish, the Integrations page keeps a notice that says why and what to do. The notices cover an expired setup, a cancelled authorization, an approval request and an installation that Mothtrap cannot accept. They also say how to connect an app that is already installed on GitHub.
- The Integrations page says when the address of the browser is not `APP_URL`. The project settings link to the Integrations page when the organization has no active GitHub installation.
- The `github` check of `doctor` names the next step when no app exists or no organization installed it. The states do not change.
- A link to a section of a page moves the focus to that section.
- `docs/ingest-v1.md` is a copy of the protocol at `protocol-v1.3.2` of `amedina068/mothtrap-protocol`. The contract suite runs at `protocol-v1.3.2`. The new tag has no change of the requests and the answers. It has new rules for an SDK when the server is down: the SDK stops for 60 seconds, so the app does not wait. The ingest still speaks protocol 1.3, and `docs/ingest-v1.schema.json` does not change.

## [0.9.1] - 2026-12-23

Mothtrap v0.9.1 changes the documents and the agent documents (`/llms.txt`, `/skill.md` and the `/docs` routes). The ingest and the API do not change. In the dashboard, only one sentence of the browser snippet on the first-run page changes. v0.9.1 adds no migration and no app variable. To upgrade from v0.9.0, pull the image and start a new container with the same volume.

### Removed

- The page `/docs/migrate` and the migration guides `docs/migrate/from-sentry.md` and `docs/migrate/from-rollbar.md`. A request to `/docs/migrate` gets the normal `404` of the app. `/llms.txt` and `/skill.md` do not link to the guides.
- The text about the old Sentry and Rollbar SDKs in README.md, SUPPORT.md, CONTRIBUTING.md and docs/UPGRADING.md.

### Changed

- README.md, INSTALL.md, docs/UPGRADING.md, `/llms.txt` and `/skill.md` say that the SDK packages are on Packagist, npm and PyPI. The browser snippet of the first-run page and the README does not say that the packages are not on npm. They give the npm install command of the client CLI: `npm install --global @mothtrap/cli`.
- `docs/ingest-v1.md` is a copy of the protocol at `protocol-v1.3.1` of `amedina068/mothtrap-protocol`. The contract suite runs at `protocol-v1.3.1`. The new tag has no protocol change. It removes one sentence about the Sentry and Rollbar routes from the introduction. The ingest still speaks protocol 1.3, and `docs/ingest-v1.schema.json` does not change.

## [0.9.0] - 2026-12-21

Mothtrap v0.9.0 accepts only the Mothtrap SDKs. It removes the Sentry and Rollbar routes, so the only ingest route is `POST /api/ingest/v1/batch` (protocol v1, `docs/ingest-v1.md`). The ingest speaks protocol 1.3 (`protocol-v1.3.0` of `amedina068/mothtrap-protocol`) with linked exceptions and exception groups. The first-run page has setup snippets for React, Node.js and Python.

**Breaking change.** A Sentry or Rollbar SDK gets `404` from v0.9.0, and Mothtrap keeps none of its events.

CAUTION: Move each app to a Mothtrap SDK before you upgrade the server. Then stop each Sentry and Rollbar SDK that sends to Mothtrap.

Read these upgrade notes before you upgrade. `docs/UPGRADING.md`, "From v0.8 to v0.9", gives the steps.

- The Sentry routes `/api/{project_id}/envelope/` and `/api/{project_id}/store/`, the Rollbar route `/api/1/item/`, and the helper routes `/api/1/items/` and `/api/1/deploy/` answer the normal `404` of the app.
- The v0.9.0 worker drops a spool record that a v0.8.0 server wrote for a Sentry or Rollbar route. The record counts as an invalid event. Stop the old SDKs, and let the worker empty the spool before the upgrade.
- v0.9.0 adds no migration and no app variable. No table or column is dropped, and `EXPECTED_MIGRATION` does not change. Back up the `/data` volume before the upgrade, as for each upgrade. A downgrade is not tested.
- The server ignores `MOTHTRAP_LEGACY_SUNSET` (and the old name `RUSTYBAR_LEGACY_SUNSET`). Remove it from the environment.
- The stored events and issues of Sentry or Rollbar origin stay, and the dashboard still shows them.
- The same error from a Mothtrap SDK can make a new issue. An old Rollbar issue that occurs again from a Mothtrap SDK makes a new issue. The next event of an issue that still has a fingerprint of v0.3.3 also makes a new issue.
- An error of a Python app can make a new issue. This occurs only when the SDK sent no `in_app`, and a frame is in a Python library path that the old in-app rule did not know, for example `~/.pyenv/versions/3.12.4/lib/python3.12/`.
- The rows of `project_keys` with `kind` = `sentry` or `rollbar` stay in the database. They open no route. The dashboard, the REST API, the MCP servers and the CLI do not show them.
- The project `connection` object of the REST API, the MCP tools and the CLI JSON has no `dsn` and no `rollbar` field. A key object has no `dsn`. If a client reads these fields, change the client before the upgrade. The client CLI `mothtrap-cli` v0.2.0 works with no change.
- `install` and `project:create` do not accept the flag `--legacy-keys`. If a script uses the flag, remove it before the upgrade.
- The SDKs of protocol 1.2 keep working with no change. Protocol 1.3 does not change the grouping.

### Removed

- The Sentry routes `/api/{project_id}/envelope/` and `/api/{project_id}/store/`, the Rollbar route `/api/1/item/`, and the helper routes `/api/1/items/` and `/api/1/deploy/`. A request to one of them gets the normal `404` of the app. Closes #18.
- The deprecation middleware and its headers `Deprecation`, `Sunset` and `Link`. The variable `MOTHTRAP_LEGACY_SUNSET` (and the old name `RUSTYBAR_LEGACY_SUNSET`) is gone. If it is set, the server ignores it.
- The Sentry and Rollbar CORS headers of the ingest, and the daily log warning for each Sentry key or Rollbar token.
- The body reader of the Sentry and Rollbar routes: the decode of `multipart/form-data` and form bodies, and the shared byte budget of the bodies with no checked key.
- The Sentry and Rollbar parsers and normalizers (`crates/ingest-core/src/normalize/sentry.rs`, `rollbar.rs` and `crates/ingest-core/src/envelope.rs`), and the fuzz targets `normalize_sentry`, `normalize_rollbar` and `envelope_parse`. Closes #14.
- The grouping bridge between rollbar-php and the protocol v1, in both directions (`docs/event-model.md`, "Migration bridge" of v0.8.0).
- The PHP 8.4 closure fallback (`Grouping::legacy` and the hashes of v0.3.3). The issue lookup is now the fingerprint, then the secondary hash. The fingerprint still reads each `{closure:...}` name as `{closure}`.
- The SDK compat suite (`compat/`) and its two CI workflows, `compat.yml` and `compat-weekly.yml`. The contract suite of the protocol v1 stays.
- The legacy SDK notice of the project pages and its route `DELETE /projects/{project}/legacy-notice`. The "Legacy SDK" badge of the Projects page.
- The form of the Keys page that added a Sentry DSN or a Rollbar token, and its route `POST /projects/{project}/keys`. The Reveal of a Rollbar server token and its route `POST /projects/{project}/keys/{key}/reveal`. The dashboard does not show the Sentry keys and the Rollbar tokens. A key route with the id of such a key answers `404`.
- The Sentry and Rollbar values of the first-run page, and the Sentry and Rollbar setup snippets.
- The fields `dsn` and `rollbar` of the project `connection` object in the REST API, the MCP tools and the CLI JSON. The object keeps `id`, `name`, `slug`, `mothtrap` and `rustybar`. A key object loses `dsn`. Key lists show only the Mothtrap keys.
- The flag `--legacy-keys` of `install` and `project:create`. `project:keys` does not print the Rollbar endpoints.
- The `doctor` check `legacy_protocols`, also in the MCP tool `run-doctor`.

### Added

- The ingest speaks protocol 1.3 (`protocol-v1.3.0` of `amedina068/mothtrap-protocol`). The answers have `Mothtrap-Protocol: 1.3`, and `/api/v1/me` gives `"protocol": "1.3"`. Protocol 1.3 adds four optional fields to `exceptions[].mechanism`: `source`, `exception_id`, `parent_id` and `is_exception_group`. The worker copies them into `mechanism` of the stored event, and the REST API and the MCP tools return them. An event with no `exception_id` is a chain, as before. The grouping does not change. The SDKs of protocol 1.2 keep working with no change.
- The issue page shows the source of a linked exception and the type of its parent, for example "The `__cause__` of RuntimeError:". It marks an exception group with the badge "Exception group".
- `docs/ingest-v1.md` and `docs/ingest-v1.schema.json` are copies of the protocol at `protocol-v1.3.0`. `docs/event-model.md` lists `is_exception_group` and describes the link fields. The contract suite runs at `protocol-v1.3.0`. The ingest OpenAPI document, the Postman collection and the README example give protocol 1.3.
- The first-run page and the README show setup snippets for React (`@mothtrap/react`, `init` and `ErrorBoundary`), Node.js (`@mothtrap/node`, `init` and the Express `requestHandler()` and `errorHandler()`) and Python (`mothtrap`, `mothtrap.init(url=..., key=...)` and the Django app and middleware). The React snippet uses the browser key. The Node.js and Python snippets use the server key.
- `/llms.txt` and `/skill.md` list `@mothtrap/node` and the Python package `mothtrap`. They say that the SDK packages are not on Packagist, npm or PyPI yet.
- The `laravel` object of the REST API and the MCP tools can have two new keys: `queue_job.max_tries` and `command.expression`. The Laravel panel of the issue page shows them as "Max tries" and "Schedule".

### Changed

- The in-app rule knows the Python library paths. A frame of a `python` event with no `in_app` is not in-app when its path has a `site-packages` or `dist-packages` folder, a `lib/pythonX.Y` folder, a `Lib` folder of a Windows path, or a `<frozen ...>` folder. This covers the installs of pyenv, uv, Homebrew, conda and Windows. The frames of other platforms do not change, and the golden grouping table does not change. `docs/event-model.md`, "In-app frames", gives the rule. The upgrade notes above tell when a Python error makes a new issue.
- The demo data has the shape of the Mothtrap SDKs. `demo` seeds events of `mothtrap.php.laravel`, `mothtrap.php`, `mothtrap.javascript.vue`, `mothtrap.javascript.browser`, `mothtrap.javascript.node` and `mothtrap.python`, with the source of the ingest. One demo issue has linked exceptions and an exception group of protocol 1.3. The demo job event has the `command` and `os` contexts, the job id and the "Failed" breadcrumb, as mothtrap-laravel sends them. The demo data is in `resources/data/demo-events.json`, so the Docker build does not copy `tests/fixtures/events`.
- The script tag of the browser snippet loads `@mothtrap/browser@0.4.0` with the SHA-384 hash of that release. Its text says that the packages are not on npm yet.
- "Copy the trace" writes the link of each linked exception as the page shows it, for example "The `__cause__` of RefundError:". An exception with no source keeps "Caused by:".
- The "Source" row of the issue page shows `mothtrap / batch` for a v1 event. The stored value and the JSON of the REST API stay `rustybar`.
- The dashboard has fewer borders and cards, after the rules of Refactoring UI. `DESIGN_SYSTEM.md` has the new rules.
  - The sections of the issue page have no card. The issue facts are one tinted panel, not four cards. The event navigation is a tinted bar.
  - The tag summary has no card and no dividers, and the tags show in a grid. Tags and chips use the secondary badge, not the outline badge.
  - An empty state has a muted background, not a dashed border. Soft badges have no inset ring. The badges "Unhandled", "App" and "Exception group" have no outline.
  - The issue filters and the member rows keep their labels for screen readers only. The account navigation has no visible "Account" label, because the breadcrumbs name the area.
  - The integration items use the card pattern. The bulk bar uses a ring with its shadow. The release page has the standard gap between the header and the sections.
- The client CLI v0.2.0 has the device login. `/llms.txt`, `/skill.md`, INSTALL.md, README.md and the instructions of the product MCP server show `mothtrap auth login --url <url>` as the first way to log in. `echo "$MOTHTRAP_TOKEN" | mothtrap auth login --url <url> --with-token` is the second way, for CI, with no browser, or on Mothtrap v0.7.0. The docs say that the client CLI needs Mothtrap v0.7.0 or later, and that the device login, the project slugs and short ids in paths, and `issues assign --to <email>` need Mothtrap v0.8.0 or later. The README part "Device login" says that the client CLI v0.2.0 and later versions have the device login.
- The client CLI `mothtrap-cli` v0.2.0 works with v0.9.0. `projects show` prints "-" in its "Sentry DSN" and "Rollbar token" rows.
- README.md, INSTALL.md, ARCHITECTURE.md, AGENTS.md, CONTRIBUTING.md, SECURITY.md, SUPPORT.md and the migration guides describe only the Mothtrap SDKs and the protocol v1. `@mothtrap/react`, `@mothtrap/node` and the Python package `mothtrap` are in the list of SDKs. The migration guides tell how to move an app to a Mothtrap SDK before the upgrade. They tell how to move a Node.js app from `@sentry/node` or rollbar.js, and a Python app from `sentry-sdk` or `pyrollbar`.
- `docs/event-model.md`, `docs/ingest-v1.md` and `docs/schema.md` do not describe the Sentry and Rollbar input, the grouping bridge and the closure fallback. They describe the stored events and the keys of v0.8.0 and older.
- `ingest.last_minute.client_discarded` of `/healthz` stays `0`. It counted the Sentry `client_report` items.

### Fixed

- The Laravel panel of the issue page reads the contexts of the Mothtrap Laravel SDK: `framework`, `job`, `command` and `schedule`. Before, the panel of a Mothtrap event showed only the job name and no Laravel version. Now it shows the Laravel version, the PHP version, the job (name, queue, connection, attempt, max tries and id), the route or the command, and the cron expression of a scheduled task. The stored events of sentry-laravel and rollbar-laravel show as before.

### Internal

- The new fuzz target `normalize_mothtrap` fuzzes the v1 event item, and the weekly fuzz job runs it. The `scrub` target reads a v1 event item.
- `scripts/test-image.sh`, `scripts/load-test.py`, `scripts/sizing-bench.py` and the QA pack in `qa/` use the protocol v1. `test-image.sh` checks that the removed routes answer `404`.
- `scripts/test-upgrade.sh` sends the first event to the old image with its DSN. After the upgrade, it checks that the old DSN gets `404`, and that a v1 event with the browser key makes a new issue. `scripts/test-upgrade.sh --from-rust v0.8.0` tests the upgrade from v0.8.0, and CI runs it.

## [0.8.0] - 2026-12-19

Mothtrap v0.8.0 gets the server ready for the client CLI. It adds a device login (RFC 8628), so the CLI gets a token with no copy and paste. The REST API accepts project slugs and issue short ids in its paths. `PATCH /api/v1/issues/{issue}` can assign an issue by email.

The ingest still speaks protocol 1.2 (`protocol-v1.2.0` of `amedina068/mothtrap-protocol`). v0.8.0 does not change the protocol, and the SDKs need no change.

Read these upgrade notes before you upgrade. `docs/UPGRADING.md`, "From v0.7 to v0.8", gives the same notes.

- v0.8.0 has no breaking change. It adds no app variable, and the spool format does not change. Back up the `/data` volume before the upgrade, as for each upgrade. A downgrade is not tested.
- v0.8.0 adds one migration, `create_device_authorizations_table`. It creates the new table `device_authorizations` and changes no existing table. The ingest does not read the table, so `EXPECTED_MIGRATION` does not change and the ingest does not wait for this migration.
- `POST /api/v1/auth/device` and `POST /api/v1/auth/token` are new routes. They need no token. Each client address can start 10 device logins a minute and send 60 polls a minute. If a reverse proxy on the host sends the requests to Mothtrap, set `TRUSTED_PROXIES`. Without it, all clients share the limits of the proxy address. The installer sets it in proxy mode.
- The new page `/device` approves a device login. It needs a signed-in user with a verified email and a recent password confirmation. A user can enter 5 wrong codes a minute. The proxy configs of the installer send each path to Mothtrap, so they need no change.
- Each `{project}` path segment of `/api/v1` now also takes the slug or `organization-slug%2Fproject-slug`. Each `{issue}` segment also takes the short id, for example `MOTH-48213`. A client that sends the numeric ids gets the same answers as before. A value of digits is always an id. Before, a value that is not a number answered `404`. Now it can find a project or an issue.
- `409` is a new answer of the `{project}` routes. It comes only for a slug that two or more organizations of the token user have. The `message` lists each `organization-slug/project-slug`. A client that sends only ids never gets `409`.
- The Apache config of the v0.8.0 installer has `AllowEncodedSlashes NoDecode`, and `nocanon` at the end of the `ProxyPass /` line. Without them, Apache answers `404` to each path with `%2F` before the request gets to Mothtrap. The `organization-slug%2Fproject-slug` form and a release version with a slash have `%2F`. An Apache config from an earlier installer does not have these two lines. Add them by hand to the `VirtualHost`. Or run the installer again with `--proxy=apache`, install the new config and run the `certbot` command again. certbot keeps its TLS copy of the virtual host in `mothtrap-le-ssl.conf`, and the new config does not change this copy. Add the two lines to the TLS copy too. The id and the slug forms work with no change. nginx and Caddy need no change.
- `PATCH /api/v1/issues/{issue}` takes the new field `assignee_email`. A request without it works as before. The MCP tool `assign-issue` now finds the `assignee_email` member in any case. Before, an email with uppercase letters found no member.
- A password reset now also denies each approved device login of the user that has no token yet. The next poll of the CLI gets `access_denied`. As before, the reset revokes each API token of the user.
- The Sentry and Rollbar routes stay deprecated, with the same `Deprecation` time. v0.8.0 sets no removal date.

### Added

- Each `/api/v1` route with `{project}` takes the project id, the slug, or `organization-slug/project-slug` with the slash sent as `%2F`, for example `/api/v1/projects/acme%2Fweb`. A slug works when only one organization of the token user has it. If two or more organizations of the user have the slug, the answer is `409`, and the `message` lists each `organization-slug/project-slug`. A value of digits is always an id, so a project with the slug `2024` needs the `acme%2F2024` form. The numeric id works as before.
- Each `/api/v1` route with `{issue}` takes the issue id or the short id, for example `/api/v1/issues/MOTH-48213`. The prefix is `MOTHTRAP_ISSUE_PREFIX`, and its case does not matter. A short id with another prefix answers `404`.
- A project or an issue of another organization answers `404` in each form, never `403`. The OpenAPI document, the Postman collection, README, `/llms.txt` and `/skill.md` describe the forms.
- `PATCH /api/v1/issues/{issue}` takes `assignee_email`, with the ability `issues:write`. The email of a member of the organization of the issue assigns that member. The case of the email does not matter. A null or empty `assignee_email` removes the assignee, as `assignee_id: null` does. Another email answers `422` on `assignee_email` with "The assignee must be a member of the organization of the project.". An unknown email gets the same answer, so the API does not show which emails exist. `assignee_email` with `assignee_id` in one request answers `422`. The client CLI can now assign an issue by email.
- A device login for the client CLI, after the OAuth 2.0 device authorization grant (RFC 8628). The CLI gets a token with no copy and paste. The next release of the client CLI uses it with `mothtrap auth login --url <url>`.
  - `POST /api/v1/auth/device` needs no token. It takes `client_name` and `abilities` (product abilities only, all six when left out) and answers `device_code`, `user_code` (for example `BCDF-GHJK`), `verification_uri`, `verification_uri_complete`, `expires_in` (600) and `interval` (5). Each client address can start 10 logins a minute.
  - `POST /api/v1/auth/token` needs no token. It takes `device_code` and answers `400` with `authorization_pending`, `slow_down`, `access_denied`, `expired_token` or `invalid_grant` until the user approves. The first poll after the approval answers the token value one time in `access_token`, with `token` (`id`, `name`, `abilities`, `expires_at`). Then the device code is spent.
  - The approval page `/device` needs a verified email and a recent password confirmation, as the **API tokens** page. The user checks the code, the client name and the abilities, selects the expiry (90 days by default) and approves or denies. The page never shows the token. A user can enter 5 wrong codes a minute.
  - The device login refuses `instance_admin`. The table `device_authorizations` keeps the SHA-256 of each device code, never the code and never a token value. The scheduler deletes the expired logins each hour. A password reset denies each approved login of the user that has no token yet, so the next poll gets `access_denied`.
  - The OpenAPI document, the Postman collection, README, `/llms.txt` and `/skill.md` describe the device login.

### Fixed

- The Apache config of `install.sh --proxy=apache` has `AllowEncodedSlashes NoDecode`, and `nocanon` at the end of the `ProxyPass /` line. Before, Apache answered `404` with HTML to each path with `%2F`, and the request did not get to Mothtrap. Two paths have `%2F`: the `{project}` form `organization-slug%2Fproject-slug`, and a release version with a slash in `POST /api/v1/projects/{project}/releases/{version}/deploys`. nginx and Caddy already sent these paths to Mothtrap with no change. `scripts/test-proxies.sh` now sends a path with `%2F` through each proxy.

### Changed

- The MCP tool `assign-issue` finds the `assignee_email` member in any case. Before, the email had to be in lowercase. The tool and the REST API use the same lookup.
- `/llms.txt`, `/skill.md`, INSTALL.md and README.md list `mothtrap auth login --with-token`, `auth status`, `doctor`, `deploys new`, `skills install` and `mcp connect` as commands of the client CLI. The CLI has these commands now, so the docs have no planned list.
- The client CLI v0.1.0 is released. `/llms.txt`, `/skill.md`, INSTALL.md, README.md and the instructions of the product MCP server show how to install it: the shell installer for Linux and macOS, the PowerShell installer for Windows, and a link to [amedina068/mothtrap-cli](https://github.com/amedina068/mothtrap-cli). Then they show `mothtrap auth login --url <url> --with-token` and `mothtrap skills install`. The client CLI 0.1.x needs Mothtrap v0.7.0 or later.
- "Send a deploy" in README.md, `/llms.txt` and `/skill.md` shows `mothtrap deploys new` next to the REST route.
- The **API tokens** page tells again that `mothtrap auth login --with-token` reads the token from the standard input.
- `scripts/test-upgrade.sh --from-rust v0.7.0` tests the upgrade from v0.7.0, and CI runs it.

### Internal

- `scripts/test-proxies.sh` sends the ingest batch again for up to 20 seconds while the ingest gets a new key with `403 invalid_key`. The ingest loads changed keys every 5 seconds. (#240)
- `scripts/test-proxies.sh` takes its free ports from 20000 to 32767, below the Linux ephemeral range. An outgoing connection can no longer take a port between the check and the bind. (#241)
- The E2E smoke tests use Playwright 1.66.0. (#213)

## [0.7.0] - 2026-12-19

Mothtrap v0.7.0 makes the server easier to use from CI, agents and the coming client CLI. It adds `GET /api/v1/me`, the `Mothtrap-Version` header, the **API tokens** page of the dashboard and a REST route for deploys. The installer can install Mothtrap behind nginx, Apache or Caddy on the host. The docs split the server commands and the client CLI.

The ingest still speaks protocol 1.2 (`protocol-v1.2.0` of `amedina068/mothtrap-protocol`). v0.7.0 does not change the protocol, and the SDKs need no change.

Read these upgrade notes before you upgrade. `docs/UPGRADING.md`, "From v0.6 to v0.7", gives the same notes.

- v0.7.0 has no breaking change. It adds no migration and no app variable. The database and the spool format do not change. Back up the `/data` volume before the upgrade, as for each upgrade.
- Each answer of `/api/v1` has the new header `Mothtrap-Version`. The JSON bodies of the existing routes do not change. A client that does not read the header needs no change.
- `GET /api/v1/me` and `POST /api/v1/projects/{project}/releases/{version}/deploys` are new routes. The existing routes do not change. To record a deploy with the REST route, use an API token with `releases:write`. The `deploy` item of the ingest with the server key keeps working.
- The **API tokens** page (`/settings/tokens`) makes product tokens. The existing tokens keep working. `docker exec mothtrap mothtrap token:create` works as before.
- To upgrade, run `install.sh` again, as before. In localhost mode and in proxy mode, the upgrade now keeps the host port of the old container. To use another port, set `MOTHTRAP_HTTP_PORT`. An install with the bundled Caddy on ports 80 and 443 does not change.
- If the file of `--env-file` sets `APP_URL`, this value now wins in localhost mode on each port. Before, a port other than 8080 replaced it with `http://localhost:<port>`. Make sure that the `APP_URL` of the file is correct before the upgrade.
- `doctor` no longer warns about a trusted proxy that sends no `X-Forwarded-For`. A warning that v0.6.0 recorded can stay in the `trusted_proxies` check for up to one day after the upgrade.
- The docs now use the name `MOTHTRAP_TOKEN` for the API token. The server does not read `MOTHTRAP_API_TOKEN`, so a CI job that uses the old name in its own script keeps working.
- The Sentry and Rollbar routes stay deprecated, with the same `Deprecation` time. v0.7.0 sets no removal date.

### Added

- `GET /api/v1/me` returns the user of the token, the organizations with the roles, the token (`id`, `name`, `abilities`, `expires_at`, `last_used_at`) and the server `version` and ingest `protocol`. A token with any product ability can call it. An `instance_admin` token gets `403`. The answer never holds the token value or its hash. The OpenAPI document, the Postman collection, `/llms.txt` and `/skill.md` list it.
- Each answer of `/api/v1` has the header `Mothtrap-Version` with the server version, errors included. A client can read the server version from any answer.
- `POST /api/v1/projects/{project}/releases/{version}/deploys` records a deploy with an API token that has `releases:write`. CI and the Mothtrap CLI need no server key for a deploy now. The body has `environment` (required), `id`, `commit` (`sha`, `repository`), `name`, `url`, `started_at` and `finished_at`. The route has the rules and the rows of the ingest `deploy` item, so resolve by commit and the suspect commits read the deploy the same way. A field that breaks a rule answers `422`. The route creates the release when it does not exist. URL-encode the version: `%2F` is a slash. A replay with the same `id` answers `200` and writes no second deploy. The OpenAPI document, the Postman collection, README, `/llms.txt` and `/skill.md` list the route.
- The **API tokens** page of the dashboard (`/settings/tokens`, in the **Account** nav). A user makes, lists and revokes the API tokens of the user, with no shell on the server. The page needs a recent password confirmation. It makes product tokens only, never an `instance_admin` token. The default expiry is 90 days. The value shows one time, in a flash, and the list never shows a value or a hash. A token of another user answers `404`. `/llms.txt`, `/skill.md`, README and INSTALL.md name the page.
- `install.sh --proxy=<nginx|apache|caddy|auto>` installs Mothtrap behind the web server of the host. The container listens on `127.0.0.1:<port>` (8080, or the next free port). The installer sets `APP_URL=https://<domain>` and `TRUSTED_PROXIES` to the gateway of the Docker network, and keeps the bundled Caddy off. It writes the config of the web server to `./mothtrap-<server>.conf` and prints the commands that install it, test it, reload the server and get the certificate. It does not change the web server. `MOTHTRAP_PROXY` does the same.
- With a domain, if nginx, Apache or Caddy holds port 80 or 443, the installer asks to install behind it. With no terminal, it switches to proxy mode and prints a warning line. For another process, for example `docker-proxy`, it asks for the name of the web server (Enter stops), and with no terminal it stops and names `--proxy`. A web server in a container does not count as the web server of the host.
- An upgrade in proxy mode or localhost mode keeps the port of the old container. When the port changes, the installer says that the web server config must change too.
- The Apache config keeps `/.well-known/acme-challenge/` local for `certbot --apache`, and answers `413` for a `Content-Length` over 50 MiB.
- README, "Behind nginx, Apache or Caddy": the three configs, the install commands for Debian and RHEL, the TLS step, the doctor check and the Compose stack behind a web server. INSTALL.md tells the agent to find the web server and to install the config with the approval of the human.
- `scripts/test-proxies.sh <image>` runs the image behind real nginx, Apache and Caddy containers. CI runs it in the Docker job.
- `/llms.txt`, `/skill.md`, INSTALL.md and README.md have two parts: "Server commands (in the container)" and "Client CLI (on your computer)". The server part runs each command with `docker exec mothtrap mothtrap <command>`. The client part names the repository of the client CLI ([amedina068/mothtrap-cli](https://github.com/amedina068/mothtrap-cli)), `MOTHTRAP_URL`, `MOTHTRAP_TOKEN` and the commands of the CLI. The first release of the CLI is coming. The docs mark `mothtrap auth login --with-token`, `mothtrap skills install`, `mothtrap deploys new` and `mothtrap mcp connect` as planned.

### Changed

- The instructions of the product MCP server name the Mothtrap SDKs first and the client CLI. The description of the `list-deploys` tool names the REST route `POST /api/v1/projects/<project id>/releases/<version>/deploys` next to the ingest `deploy` item.
- The text output of `mcp:connect` with no token names the **API tokens** page and the `docker exec` line of `token:create`.
- `scripts/test-upgrade.sh --from-rust v0.6.0` tests the upgrade from v0.6.0, and CI runs it.

### Fixed

- `install.sh`: an `APP_URL` in the file of `--env-file` now wins in localhost mode with a port that is not 8080. Before, `-e APP_URL=http://localhost:<port>` replaced it.
- `doctor` no longer warns about a trusted proxy that sends a request with no `X-Forwarded-For`, for example `curl` on the host to the published port. Before, the `trusted_proxies` check said that `172.17.0.1` was "not a trusted proxy" while `TRUSTED_PROXIES` held it.
- README: a new project key works after about 10 seconds. `{release}` in the deploys route is the numeric id of the release.
- The docs use one env name for the API token: `MOTHTRAP_TOKEN`. The source map upload of README used `MOTHTRAP_API_TOKEN`.
- README, INSTALL.md and the migration guides show each server command with `docker exec mothtrap mothtrap`, for example `token:create`, `token:revoke`, `doctor` and `status`. A client CLI on a laptop has the same name.
- README: on `POST`, the `{release}` segment of the deploys route takes the version string, not the numeric id.
- The **API tokens** page marks `mothtrap auth login --with-token` as a command of the first release of the client CLI.

## [0.6.0] - 2026-12-18

Mothtrap v0.6.0 connects issues to code. It adds the GitHub App (code links, suspect commits, GitHub tickets and resolve by commit), Linear tickets, deploys (ingest protocol 1.2), source maps for JavaScript, allowed origins for a browser key, short issue ids and a Telegram alert channel.

The ingest speaks protocol 1.2 (`protocol-v1.2.0` of `amedina068/mothtrap-protocol`). The SDKs of protocol 1.1 keep working with no change.

Read these upgrade notes before you upgrade. `docs/UPGRADING.md`, "From v0.5 to v0.6", gives the same notes.

- Back up the `/data` volume before the upgrade. v0.6.0 adds migrations, and a downgrade is not tested. Before a downgrade to v0.5, let the spool drain, because v0.5 drops the spool records of deploys.
- JavaScript grouping: after the first upload of source maps, the grouping reads the original frames. The events from before the first upload stay in their old issue, and the new events of the same error make a new issue. Upload the maps before the deploy of each build. Resolve the old issue when the new issue appears.
- A source map upload needs an API token with the new ability `releases:write`. Make a new token for the CI job: `docker exec mothtrap mothtrap token:create --name=ci --abilities=releases:write`.
- To use another prefix for the short issue ids, set `MOTHTRAP_ISSUE_PREFIX` before the upgrade. A value that is not valid stops the start of the app.
- The deploy scan skips each deploy that the server got more than 24 hours before. Thus the first scan after the upgrade resolves nothing with old commits.
- The GitHub webhook needs a public `APP_URL`. The GitHub and Linear integrations need no change to an existing instance.
- The new variables are `MOTHTRAP_ISSUE_PREFIX`, `MOTHTRAP_SOURCE_MAP_DIR`, `MOTHTRAP_SOURCE_MAP_PROJECT_MB` and `MOTHTRAP_SOURCE_MAP_CACHE_MB`. `INSTALL.md`, "App variables", gives their defaults.
- The Sentry and Rollbar routes stay deprecated, with the same `Deprecation` time. v0.6.0 sets no removal date.

### Added

- A Telegram alert channel. Enter the token of a bot from @BotFather and a chat ID: a person, a group (a negative number) or `@channelname`. Mothtrap posts with `sendMessage` and the HTML parse mode, and escapes the event text. The message has the issue title, the project, the level, the environment, the event count and a link to the issue. The bot token is a secret: no prop, log line or MCP answer shows it, and the MCP admin tools redact it. "Send a test" works for Telegram. A 400, 401, 403 or 404 answer (for example a blocked bot or an unknown chat) is a permanent failure with a clear text on the channel. A 429 waits for `retry_after`, then the job tries again. (#211)
- A short issue id: `MOTH-<issue id>`, for example `MOTH-48213`. The issue page shows it next to the level, with a copy button. Each row of the issue list shows it. The REST API and the MCP tools have the new field `short_id` in the issue JSON. The other fields do not change. The issue id is unique in the instance, so the short id needs no migration and no change to the ingest. (#215)
- `MOTHTRAP_ISSUE_PREFIX` sets the prefix of the short id. The default is `MOTH`. Use 2 to 10 capital letters or digits that start with a letter. A value that is not valid, for example `shop-1`, stops the start of the app with an error that names the variable. (#215)
- A search for a short id in the issue list opens the issue when it belongs to the project. A short id of another project shows no result. The `query` filter of the REST API and of the MCP `list-issues` tool also matches the short id of an issue of the project. (#215)
- The MCP `get-issue` tool accepts the short id in `issue_id`, for example `"MOTH-48213"`, and also the issue id as before. (#215)
- Code links. An owner or an admin saves the GitHub repository of a project in the new **Repository** section of the project settings. Then each app frame of a stack trace opens its file and line on GitHub in a new tab. The link uses the commit of the release: `releases.commit_sha`, else a SHA in the release name (40 hex characters, or a short SHA after the last `+` or `@`). With no commit, the link opens the default branch and shows "Branch". Path prefixes (a `*` matches one folder) and a source root for a monorepo turn a server path into a repository path. The section shows a preview of the links of the latest event. The link needs no GitHub token. The frames of the issue page, of `GET /api/v1/issues/{issue}`, of `GET /api/v1/projects/{project}/events/{event}` and of the MCP `get-issue` and `get-event` tools have two new fields, `source_url` and `source_ref`. Both are null when there is no link. The migration `add_commit_to_releases_table` adds `commit_sha`, `commit_source` and `commit_repository` to `releases`, so the ingest waits for it. (#216)
- The base of the GitHub App connection, for the suspect commits, the resolve by commit and the GitHub tickets of v0.6. The new tables `github_apps`, `github_installations` and `github_webhook_deliveries` keep the GitHub App of each GitHub host, its installations and the webhook deliveries of the last 7 days. The private key, the client secret and the webhook secret are encrypted with `APP_KEY`, and no prop, log line or MCP answer shows them. `ring` signs the JWT of the app. The installation tokens stay in the memory of the process for at most 55 minutes, each for the repositories and the permissions of one task. Each GitHub call goes through an SSRF guard: no redirect, and a GitHub Enterprise Server host can be on a private network but never on a loopback, link-local or metadata address. GitHub Enterprise Server is tested with fakes only. (#217)
- `POST /api/integrations/github/webhook` takes the webhook of the GitHub App. It checks `X-Hub-Signature-256` in constant time before it reads the JSON, refuses a body larger than 2 MiB with `413`, and does nothing for a second delivery with the same id. It handles `ping`, `installation` (deleted, suspend, unsuspend), `installation_repositories` (added, removed) and `repository` (renamed, transferred, deleted). (#217)
- `project_repositories` has the new columns `github_repository_id`, `github_installation_id` and `access_lost_at`. A repository link can use the host of a GitHub App, so a GitHub Enterprise Server link works after the instance owner set up the app. (#217)
- The job `ExpandReleaseCommit` turns a short SHA in a release name into the full SHA with the GitHub App, and writes it to `releases.commit_sha` with `commit_source = release_name`. The schedule queues it every 5 minutes for the new releases of a project with a linked repository. (#217)
- The new `doctor` check `github` reports the state of each GitHub App: `ok`, `key_unreadable` (APP_KEY or the private key) or `clock_skew` (the clock of the server is more than 30 seconds away from the clock of GitHub). With no app, the state is `not_configured`. (#217)
- The new command `integrations:prune` deletes the GitHub webhook deliveries that are older than 7 days. The schedule runs it each day at 03:30. (#217)
- The Integrations page (`/integrations`). The instance owner creates the GitHub App from a manifest: the owner selects an organization or a personal account, keeps or changes the app name, and can type a GitHub Enterprise Server host. GitHub creates the app and sends the browser back. Mothtrap checks a single-use `state` (10 minutes, bound to the user), then saves the app with its secrets encrypted. An admin who is not the instance owner sees "Ask the instance owner to create the GitHub App." A member cannot change anything. If `APP_URL` is `localhost` or a private address, the manifest turns the webhook off, and the page says "GitHub cannot reach this instance." (#218)
- An owner or an admin of an organization clicks **Connect GitHub** to install the app. When GitHub sends the browser back, Mothtrap lists the installations of the GitHub user of the admin. The installation must be in that list, so a forged installation id is refused. One installation links to one organization only. (#218)
- The repository picker in the **Repository** section of the project settings. With a GitHub installation, an admin picks the repository from a list. GitHub confirms the repository, and the link saves its GitHub id. With no installation, the typed `owner/name` works as before. `PUT /projects/{project}/repository` takes the new optional fields `github_installation_id` and `github_repository_id`. (#218)
- GitHub tickets. On the issue page, a member clicks **Create ticket**, then **GitHub issue**. The dialog shows the title and the body before the send, and the member can change both. The body has the link to the issue, the short id, the error, the culprit, the counts and the in-app frames in a code block. It has no user data, no request headers, no local variables and no breadcrumbs. The error text goes into code spans, and a backtick in it becomes a space, so `@name` and `#123` do not notify or link on GitHub. Mothtrap creates the issue in the linked repository with a token that has `issues: write` for that repository only. A refusal of GitHub saves nothing and shows the status, for example "GitHub refused the request (403)." The route allows 10 creates each minute for each user. (#220)
- **Link a ticket** saves the URL of a GitHub issue that exists, on github.com or on the host of a GitHub App. It calls no API. **Unlink** removes the link in Mothtrap only. (#220)
- The new table `issue_tickets` keeps the tickets of an issue. The `provider` column names the tracker, so Linear needs no schema change. The activity has the new types `ticket_created`, `ticket_linked` and `ticket_unlinked`. The issue page header shows each ticket as a link. (#220)
- `GET /api/v1/issues/{issue}` and the MCP `get-issue` tool have the new field `tickets`: the provider, the reference (`acme/shop#57`), the URL, the title and `linked`. The MCP tool gives it in `untrusted_event_data`, because the title can hold error text. The other fields do not change. (#220)
- Suspect commits. A new issue of a project with a linked repository gets up to 3 commits that can be the cause of the issue. The new **Suspect commits** card of the issue page shows the short SHA (a link to the commit), the first line of the message, the author, the date and the reason: "Changed `app/Services/Payments.php` in release `a1b2c3d`" or "Last changed line 44 of `app/Services/Payments.php`". Mothtrap reads the commits of the files of the first 5 app frames between the previous release and the release of the event, and the GitHub blame of the first frame with a line. The commit of an event comes from its release only. The card tells why Mothtrap found no commit: no commit for the release, no app frame in the repository, or no access to the repository. **Find suspect commits** starts a new lookup. (#219)
- The alert dispatcher queues the job `FindSuspectCommits` for each new issue of a project with a linked repository, also when no alert rule matches. The token of the job has `contents: read` for the one repository. The cache store keeps each GitHub answer for 24 hours, so the new issues of one release share the answers. A project gets at most 100 lookups in one hour. A GitHub rate limit makes the job wait until the reset, with no failed job. (#219)
- `GET /api/v1/issues/{issue}` has the new field `suspect_commits`: the state of the lookup and the commits, or null with no repository link. The MCP `get-issue` tool has the same value in `untrusted_event_data.suspect_commits`. The other fields do not change. `POST /projects/{project}/issues/{issue}/suspects` starts a new lookup, 5 times each minute for each user. (#219)
- The new tables `issue_suspect_commits` and `issue_suspect_lookups` keep the suspect commits and the state of the last lookup of each issue. No email of a commit author is stored. The ingest does not read them, so the ingest does not wait for this migration. (#219)
- Linear tickets. An owner or an admin pastes a Linear API key on the Integrations page. Mothtrap checks the key with the `viewer` and `teams` queries and saves nothing when Linear refuses it. The page shows the workspace name, the last 4 characters of the key and the team of new tickets. An empty key on a save keeps the stored key. Linear shows the person who made the key as the author of each ticket. (#221)
- On the issue page, **Create ticket** has the item **Linear issue**. Mothtrap calls `issueCreate` in the default team with the same draft as for GitHub, then `attachmentLinkURL` with the link back to the Mothtrap issue. The issue page shows the ticket as a link, for example `ENG-42`. A refused key (401), a rate limit, a timeout and an unknown team save nothing and show a clear text. After a refused key, members do not see the Linear item, and admins see **Reconnect Linear**. (#221)
- **Link a ticket** accepts the URL of a Linear issue, for example `https://linear.app/acme/issue/ENG-42`, with an optional slug. It calls no API. (#221)
- The new table `organization_integrations` keeps the Linear key of each organization, encrypted with `APP_KEY`, and its settings. No prop, log line or MCP answer shows the key. The ingest does not read the table. The new routes are `POST`, `PATCH` and `DELETE /integrations/linear`, for an owner or an admin only. (#221)
- Deploys (ingest protocol 1.2). A deploy script sends a `deploy` item with the server key: the release, the environment, an optional commit (`sha` and `repository`), the start and end times, a name and a URL. A browser key gets the item code `item_type_not_allowed`. A deploy that breaks a rule, for example `commit.sha: "HEAD"`, gets `invalid_item` with the path of the field. The answers have `Mothtrap-Protocol: 1.2`. A server of protocol 1.1 answers `unsupported_item_type`, so an SDK sends deploys only to v0.6.0 or later. (#224)
- The worker writes each deploy to the new table `deploys`, once for each item id. It makes the release and the environment when they are new, and sets `released_at` of the release to its first deploy. A deploy with a commit writes `releases.commit_sha` with `commit_source = deploy`, so the commit of a deploy wins over a SHA in the release name. When the deploy names another repository than the repository link of the project, the worker logs a warning and keeps the deploy. The migration `create_deploys_table` is the new `EXPECTED_MIGRATION`, so the ingest waits for it. (#224)
- The spool record of a deploy has version 3. An event record keeps version 2. Before a downgrade to v0.5, let the spool drain, or the older binary drops the deploy records. (#224)
- Source map uploads, part 1 of S13. A CI job uploads the source maps of a release with `POST /api/v1/projects/{project}/source-maps` (`multipart/form-data`: `release`, `url_prefix` and `files[]`). The token needs the new ability `releases:write`, which also gives `releases:read`. A request holds at most 20 files and 50 MiB. The upload reads `debugId` from a map, and creates the release when it does not exist. A name that exists in the release gets the new content. The ingest does not read the maps yet. (#225)
- The content of a map stays on the server. It is a file in `MOTHTRAP_SOURCE_MAP_DIR` (default `storage/app/source-maps`, in the data volume of the Docker image), named by its SHA-256. No route serves it. A project holds at most `MOTHTRAP_SOURCE_MAP_PROJECT_MB` of maps (default 1,024). Mothtrap never downloads a map from the internet. (#225)
- `GET /api/v1/projects/{project}/releases/{release}/source-maps` lists the maps of a release, and `DELETE /api/v1/projects/{project}/source-maps/{source_map}` removes one. The release page has a new **Source maps** section with the name, the size, the debug ID and the upload time of each map. (#225)
- The new command `source-maps:prune` removes the maps that no event used in the event retention of their project, and the files on disk that no map names. `--dry-run` only counts. The schedule runs it each day at 03:45. The new table `source_maps` keeps the maps. (#225)
- Source maps in the worker, part 2 of S13. The worker applies the uploaded maps to the JavaScript frames before the PII scrubber and the grouping. A frame gets the original file, line, column, function name and 5 source lines on each side. The original path goes into `filename`, for example `resources/js/pages/Checkout.vue`, and the bundle URL stays in `abs_path`, so the code links work for minified JavaScript. With no map, a frame does not change. (#227)
- The worker finds a map by the debug id of the `debug_meta` image of the frame URL (the Sentry JavaScript SDKs), else by the release of the event and the frame URL: the full URL, then `~/` and the path. The Sentry input now keeps the `sourcemap` images of `debug_meta`. The other images stay out of the model. (#227)
- The event model has the new field `raw_stacktrace` on the event and on each exception: the minified frames, with only the position fields, when the worker changed at least one frame. "Event too large" removes it after the `vars`. (#227)
- The grouping reads the original frames, so two builds of the same code make one issue. An issue of minified events from before the first upload does not join the new issue. Upload the maps before the deploy. (#227)
- The worker keeps the parsed maps in memory, at most `MOTHTRAP_SOURCE_MAP_CACHE_MB` (default 256), and writes `source_maps.last_used_at` at most one time each hour. The ingest reads and writes `source_maps`, so the migration `create_source_maps_table` is the new `EXPECTED_MIGRATION`, and the ingest waits for it. (#227)
- The issue page shows the original frames of a source-mapped event first. **Show minified frames** shows the frames as the browser sent them, and **Show original frames** goes back. Part 3 of S13. (#229)
- Each exception of `GET /api/v1/issues/{issue}`, `GET /api/v1/projects/{project}/events/{event}` and the MCP `get-issue` and `get-event` tools has the new field `raw_frames`: the minified frames, most recent first, or null when no source map applied. The other fields do not change. (#229)
- The README has the guide "Upload source maps", with the curl loop for a Vite build. Source maps are no longer in "Planned". (#229)
- The release page (`/projects/{project}/releases/{release}`) shows the commit of the release and its deploys, newest first: the environment, the time, the commit with a link to GitHub when the project has a repository link, and the deploy tool. Each row of the releases page links to it and shows the last deploy. The REST release list has the new field `last_deploy`. The other fields do not change. (#224)
- `GET /api/v1/projects/{project}/releases/{release}/deploys` lists the deploys of a release with cursor pagination (`releases:read`). The new MCP tool `list-deploys` (`releases:read`) gives the same list for a project and a release version. (#224)
- The suspect commits use the deploys. The previous release P is now the last deploy before the deploy of C in the environment of the event, with another commit. With no such deploy, P is the older release with another commit, as before. (#224)
- Resolve by commit from deploys. Put a fix reference in a commit message, for example `Fixes MOTH-123`. The keywords are `fix`, `fixes`, `fixed`, `close`, `closes`, `closed`, `resolve`, `resolves` and `resolved`, in any case, with an optional `:`. A list uses `,` or `and`. The URL of an issue page on the host of `APP_URL` also works. A short id with no keyword changes nothing. Mothtrap reads at most 20 references from one commit. (#226)
- Each minute, the schedule finds the new deploys with a commit and queues the job `ScanReleaseCommits` for each one. The job reads the commits between the previous deploy of the environment and the new deploy with `GET /repos/{owner}/{repo}/compare/{P}...{C}`, at most 1,000 commits in pages of 100, with a token that has `contents: read` for the linked repository only. Each issue of the project that a commit names changes to "Resolved in release R", where R is the release of the deploy. An issue resolved "in the next release" moves to R. (#226)
- Mothtrap changes no issue of another project, no issue that a user resolved with no release or in a fixed release, and no muted issue. It also changes nothing for the first deploy of an environment, for a deploy that names another repository than the repository link, and for a compare status of `behind` or `diverged` (a rollback). The schedule skips a deploy that the server got more than 24 hours before, so the first scan after the upgrade resolves nothing with old commits. A GitHub rate limit makes the job wait until the reset, with no failed job. The resolve sends no alert. (#226)
- The activity has the new types `resolved_by_commit` and `commit_referenced`. A `resolved_by_commit` row has no user. Its data holds the release, the SHA, the repository, the commit URL, the first line of the message and the GitHub login of the author. The issue page shows "Mothtrap resolved the issue in R with commit `a1b2c3d` in `acme/shop`", and the new card **Fixed by commits** links to each commit. The commit text from GitHub shows as text only. No email of a commit author is stored. (#226)
- The issue page has the new prop `fixedBy`. The other props do not change. (#226)
- The new tables `issue_commit_references` (one row for each issue and commit, so a second scan of the same commit resolves nothing two times) and `deploy_commit_scans` (the scan state of each deploy with a commit). The ingest does not read them, so the ingest does not wait for this migration. (#226)
- Resolve by commit from webhooks. A `push` to the default branch of the linked repository, or a pull request merged into the default branch, with a fix reference, for example `Fixes MOTH-123`, resolves the issue "in the next release". A push reads the message of each commit. A pull request reads its title and body. The activity shows "resolved the issue in the next release after R with commit `a1b2c3d` in `acme/shop`". This path needs a public `APP_URL`, so that GitHub can send the webhook. (#228)
- The webhook queues the new job `ApplyCommitReferences` with the parsed commits only, with no webhook body. The job checks the repository link again: the installation, the GitHub repository id and the default branch must match. An issue of another project or another repository never changes. A muted or resolved issue keeps its state. An issue with no release does not change, and gets the activity row `commit_referenced` only. (#228)
- The push and the merged pull request of the same commit write one activity row. When a later deploy scan finds the same commit, the issue moves from "in the next release" to the exact release of the deploy. (#228)
- The **Repository** section of the project settings shows the time of the last webhook and of the last deploy with a commit, with the state text of its scan. The `repository` prop has the new field `resolve`. The other fields do not change. (#228)

### Changed

- The ingest speaks protocol 1.2 (`protocol-v1.2.0` of `amedina068/mothtrap-protocol`). `docs/ingest-v1.md` and the schema are the copies of the new tag, and the contract suite uses the tag.
- `scripts/contract-suite.sh` adds a browser key with allowed origins in a container with SQLite. Thus the scenarios `server_allowed_origins` and `browser_origin_not_allowed` run against the image.
- `scripts/test-upgrade.sh --from-rust v0.5.0` tests the upgrade from v0.5.0, and CI runs it. The script uses the image name and the CLI name `mothtrap` for v0.5.0 and later, and accepts the keys `mts_` and `mtp_`.
- The card **Fixed by commits** names the source of each commit: "Push", "Pull request #57" or "Deploy scan".
- Dependencies: CI uses `taiki-e/install-action` 2.91.1 (#212). The dev dependency `@types/node` is 26.6.12 (#214).

### Docs

- The new guide `docs/integrations/github.md` has the setup of the GitHub App, the path prefixes for Docker, Forge, Envoyer and Vapor, the code links, the suspect commits, the tickets, the two ways to resolve by commit, the notes for GitHub Enterprise Server and a troubleshooting table. The table lists each state of the deploy scan and each result of a webhook delivery.
- The new guide `docs/integrations/linear.md` has the API key, the team, the create and the link of a ticket, and "Reconnect Linear".
- The README links to the two guides, and its sections "Connect GitHub" and "Connect Linear" are shorter. "Send a deploy" has the steps of `php artisan mothtrap:deploy`. "Upload source maps" tells you to delete the `.map` files before the deploy. "Planned" lists only the features that are not in Mothtrap yet.
- `INSTALL.md` has the new sections "App variables" (`MOTHTRAP_ISSUE_PREFIX` and the source map variables) and "A public URL for the GitHub webhook". `SECURITY.md` tells how Mothtrap stores the GitHub and Linear secrets, checks the webhook, guards the outbound calls and keeps the source maps. `docs/UPGRADING.md` has the notes from v0.5 to v0.6.
- The e2e suite has a seeded GitHub issue with a code link, suspect commits, commit references, a GitHub and a Linear ticket and minified frames, and checks the release page and the **Repository** section with axe. No test calls GitHub or Linear.

### Security

- The GitHub webhook route (`POST /api/integrations/github/webhook`) accepts at most 600 requests each minute from one client address. Over the limit, it answers `429` with `Retry-After`. The count stays in the memory of the process, so a delivery writes no rate limit row.
- Allowed origins for a browser key. An owner or an admin edits a browser key on the Keys page and writes one origin on each line, for example `https://shop.example.com` or `https://*.example.com`. Then the ingest refuses a request with no `Origin` header, or from another origin, with `403 origin_not_allowed` before it reads the body. The answer to an allowed origin has that origin in `Access-Control-Allow-Origin` and `Vary: Origin`. A preflight with the key in the query gets the same check. An entry uses `https` (`http` only for `localhost` and `127.0.0.1`), has no path, and is stored in lowercase with no default port. `*.` matches exactly one label. A list has at most 20 entries, and only a browser key can have one. An empty list accepts each origin, as before, and the Keys page warns about it. The key cache keeps the parsed list, so the check parses no JSON. (#223)
- The migration `add_allowed_origins_to_project_keys_table` adds the nullable JSON column `allowed_origins` to `project_keys`, so the ingest waits for it. `connection.mothtrap` of the REST API, of the MCP tools and of `project:keys --json` has the new field `browser_key_allowed_origins`. The other fields do not change. (#223)
- A channel form that failed validation stored its secret in the session as old input. The secret was the Telegram bot token, or the webhook URL of a Slack, Discord or webhook channel. The `sessions` table kept it as plain text until the next request. Now the app never stores the `bot_token` and `url` fields as old input. The app also does not store the `url` field of the **Link a ticket** form. The pages do not read old input, so the forms do not change. (#222)

## [0.5.0] - 2026-12-18

rustybar is now Mothtrap. The name changes in the image, the command, the env variables, the keys, the protocol headers and the SDKs. The data does not move, and the old names keep working until v1.0.0 where an app or a script uses them. The features that v0.5.0 planned (deploys, allowed origins and source maps) move to v0.6.0.

The SDKs have new names and the version 0.2.0: `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser` and `@mothtrap/vue`. They are not on Packagist or npm yet. The ingest speaks protocol 1.1 (`protocol-v1.1.1` of `amedina068/mothtrap-protocol`).

Read these upgrade notes before you upgrade:

- Back up the database before the upgrade. v0.5.0 adds no migration, but a downgrade is not tested.
- Change the image name to `ghcr.io/amedina068/mothtrap`. The old image `ghcr.io/amedina068/rustybar` stops at v0.4.0. Keep the volume of the old install. Its default name is `rustybar`. `install.sh` finds the old container and the old volume, and it keeps the volume.
- The command in the container is `mothtrap`. `docker exec rustybar rustybar <command>` becomes `docker exec mothtrap mothtrap <command>`. There is no alias.
- Run `mcp:connect` again, because the MCP server names are now `mothtrap` and `mothtrap-admin`.
- Each user logs in one more time, because the session cookie is now `mothtrap_session`.
- Rename the `RUSTYBAR_*` variables to `MOTHTRAP_*`. The old names work until v1.0.0. The server logs a warning for each old name at start, and `doctor` lists them.
- The keys `rbs_` and `rbp_` keep working until v1.0.0. A new key and a rotated key get `mts_` or `mtp_`.
- An SDK of 0.1.x keeps working with v0.5.0. To move an app to an SDK of 0.2.0, change the package name and the `RUSTYBAR_*` env names of the app. The README of each SDK has the steps.

### Changed

- The variables of the server start with `MOTHTRAP_`, for example `MOTHTRAP_SPOOL_DIR` and `MOTHTRAP_TOKEN`. The old `RUSTYBAR_*` names work until v1.0.0: the app reads `MOTHTRAP_X` first, then `RUSTYBAR_X`. One helper (`config::env_names`) does this fallback for each variable. When an old name has a value, the server, the queue worker and the scheduler log one warning at start. The new `doctor` check `env_names` lists each old name with its new name. The scripts of the Docker image, `install.sh` and the two compose files also read the old names. `.env.example`, `INSTALL.md`, the README and the docs use the new names. The SDK snippets use the new SDK names, for example `MOTHTRAP_URL` and `MOTHTRAP_KEY`. (#204)
- The image sets the spool folder `/data/spool` in its start script, not in an `ENV` line, so an old `RUSTYBAR_SPOOL_DIR` still works. The folder does not change. (#204)
- Breaking: the image is `ghcr.io/amedina068/mothtrap`. Releases from v0.5.0 go only to this name. The old image `ghcr.io/amedina068/rustybar` stops at v0.4.0. To move, change the image name and keep the volume. (#205)
- Breaking: the binary and the command in the container are `mothtrap`, with no alias. `docker exec rustybar rustybar <command>` becomes `docker exec mothtrap mothtrap <command>`. The Cargo package is `mothtrap`. The library name stays `app`. (#205)
- Breaking: the MCP servers are `mothtrap` and `mothtrap-admin` (`mcp:start mothtrap-admin`). Their server names are `mothtrap` and `mothtrap instance admin`. Run `mcp:connect` again and replace the old MCP config. (#205)
- The default container name of `install.sh` and of the compose files is `mothtrap`. A new install of `install.sh` uses the volume `mothtrap`. When no variable names the container or the volume, `install.sh` looks for the container and the volume `rustybar` of an older install. It keeps the old volume, and it replaces the old container with the container `mothtrap`. The data defaults do not change: `DB_DATABASE=rustybar`, `/data`, `/data/spool` and `/data/.secrets/app_key`. (#205)
- The image sets `APP_NAME=Mothtrap`. The session cookie is now `mothtrap_session`, and the cache prefix changes, so each user logs in one more time. The names of the cache locks and of the heartbeats start with `mothtrap:`. The queued job names keep their old names, so a job that waits in the queue during the upgrade still runs. (#205)
- The s6 services of the image are `mothtrap-web`, `mothtrap-queue`, `mothtrap-scheduler`, `mothtrap-alerts`, `mothtrap-caddy`, `mothtrap-ready` and `mothtrap-init`. The image user is `mothtrap`, with the same uid 33. (#205)
- The ingest speaks protocol 1.1 (`protocol-v1.1.1` of `amedina068/mothtrap-protocol`). The names change, and the old names stay valid until v1.0.0. `docs/ingest-v1.md`, the schema, the OpenAPI document and the Postman collection are the copies of the new tag. (#206)
- A new key and a rotated key get the prefix `mts_` (server) or `mtp_` (browser). The keys `rbs_` and `rbp_` keep working, and each one keeps its prefix. The stored digest of a server key keeps the prefix of the key, so a server key of v0.4.0 still matches. The key check accepts `^(mt|rb)[sp]_[0-9a-f]{32}$`. The PII scrubber filters the four prefixes. (#206)
- The ingest accepts the request header `Mothtrap-Protocol` or `Rustybar-Protocol`. Each answer has `Mothtrap-Protocol: 1.1` and `Rustybar-Protocol: 1.1`. An answer with `Mothtrap-Rate-Limits` also has `Rustybar-Rate-Limits` with the same value. The CORS answers allow and expose both names. The body field `protocol` is `1.1`. (#206)
- A new event gets the server facts in `contexts.mothtrap`. The normalizer drops a `contexts.mothtrap` and a `contexts.rustybar` that an SDK sends. A stored event keeps its `contexts.rustybar`, and the dashboard, the API and the MCP servers show it as before. (#206)
- The stored values keep the names of protocol 1.0: `project_keys.kind` is `rustybar`, and `source.protocol` of a v1 event is `rustybar`. No JSON value changes. (#206)
- The project JSON of the REST API, the MCP tools and the CLI (`connection`, `project:create`, `project:list`, `project:keys` and `install`) has the new object `mothtrap`, with the same fields as `rustybar`. The object `rustybar` stays until v1.0.0. (#206)
- The generic webhook sends `X-Mothtrap-Event`, `X-Mothtrap-Delivery`, `X-Mothtrap-Timestamp` and `X-Mothtrap-Signature`. Until v1.0.0, it also sends the `X-Rustybar-*` headers with the same values. The `User-Agent` is `mothtrap-webhook/1.0`. (#206)
- The `docs` URL of an ingest error answer points to `https://github.com/amedina068/mothtrap/blob/main/docs/ingest-v1.md`. (#206)
- The contract suite uses `amedina068/mothtrap-protocol` at `protocol-v1.1.1` and the variables `MOTHTRAP_CONTRACT_*`. `scripts/contract-suite.sh` adds a server key and a browser key with the old prefixes, so the scenario `server_legacy_key` runs. (#206)
- The UI, the emails, the error pages, the MCP instructions, `/llms.txt`, `/skill.md`, the README and the docs use the name Mothtrap. The skill name in `/skill.md` is `mothtrap`. The SDK snippets and the migration guides use the SDKs `mothtrap/mothtrap-laravel`, `mothtrap/mothtrap-php`, `@mothtrap/browser` and `@mothtrap/vue` 0.2.0, with the keys `mts_` and `mtp_`. (#207)
- Mothtrap has a new logo: a moth with curly-brace wings. The favicon, the touch icon, the sidebar, the login pages and the README show it. `.github/brand/` has the SVG files of the mark, the icon and the wordmark.
- The README shows the Mothtrap SDKs first and lists the platforms that have no Mothtrap SDK yet. The Sentry and Rollbar snippets moved out of the README to the first-run page of each project. The upgrade notes from v0.2.0 to v0.4.0 moved to `docs/UPGRADING.md`. The screenshots are new. (#209)

## [0.4.0] - 2026-12-17

rustybar now has its own SDKs and its own ingest protocol. The Sentry and Rollbar SDKs still work in this version, but they are deprecated. v1.0.0 removes them, not before 2027-03-17. To move an app, read [docs/migrate/from-rollbar.md](https://github.com/amedina068/mothtrap/blob/v0.4.0/docs/migrate/from-rollbar.md) or [docs/migrate/from-sentry.md](https://github.com/amedina068/mothtrap/blob/v0.4.0/docs/migrate/from-sentry.md) of v0.4.0.

The SDKs are in their own repos: `rustybar/rustybar-laravel` 0.1.0, `rustybar/rustybar-php` 0.1.2, `@rustybar/browser` 0.1.0 and `@rustybar/vue` 0.1.0. They are pre-1.0, so their options can change before 1.0. They are not on Packagist or npm yet.

Read these upgrade notes before you upgrade:

- Back up the database before the upgrade. A downgrade to v0.3.7 is not tested. To go back, restore the backup.
- The migrations give each existing project one server key and one browser key. Nobody saw these server keys, so rotate the server key on the Keys page to get a key that an app can use.
- The Sentry DSNs and the Rollbar tokens keep working. Their answers have the new `Deprecation` and `Link` headers. `Deprecation` gives the release time of v0.4.0: `@1797543900` (2026-12-17 21:45 UTC).
- Before a downgrade to v0.3.x, let the spool drain. A v1 event uses spool record version 2, and v0.3.x cannot read it.
- PII rule 5 can change the message of an event. An event with no in-app frame can thus start a new issue.
- An upgrade from v0.4.0-beta.1 runs no new migration. The entries with #199, #201 and #202 came after the beta, and the `Deprecation` header now gives the release time.

### Added

- The rustybar SDKs: `rustybar/rustybar-laravel`, `rustybar/rustybar-php`, `@rustybar/browser` and `@rustybar/vue`. Each one is in its own repo and sends with the ingest protocol v1. The README section "Supported SDKs" lists them.
- Project keys of kind `rustybar` for the rustybar SDKs and the ingest protocol v1. A server key (`rbs_` and 32 hex characters, scope `server`) is a secret for the back end. A browser key (`rbp_` and 32 hex characters, scope `browser`) is public and goes into the front end. The endpoint `POST /api/ingest/v1/batch` accepts them (#188, #189).
- The database stores only a digest of each server key: `rbs_<last 4 characters>:sha256:<SHA-256 of the key, base64url>`, in `project_keys.public_key`. The full server key shows one time: when it is new, and after a rotate. A browser key stays in clear text, because it is public. `actions::project_keys::digest` gives the stored value of a presented key, so the ingest can find a server key (#189).
- A new project gets one server key and one browser key. It gets no Sentry key and no Rollbar token. The migration `2026_12_17_000100_add_rustybar_keys_to_projects` gives each existing project one server key and one browser key. It adds rows only, so the ingest does not wait for it. The migration `2026_12_17_000200_hash_rustybar_server_keys` then replaces each of these server keys with its digest. Nobody saw these keys, so rotate the server key on the Keys page to get a key that an app can use (#188, #189).
- The Keys page shows the rustybar URL, the server key and the browser key at the top. The server key shows its hint: `rbs_`, dots and its last 4 characters. A rotate shows the new server key one time. A server key has no Reveal, because the database has only its digest. After a new project, the setup guide shows its server key one time. The Sentry keys and the Rollbar tokens are in a new section "Legacy keys" with the deprecation text. The page can still add them (#188, #189).
- The project JSON of the REST API (`connection`), the MCP tools `list-projects` and `create-project`, `project:create`, `project:list`, `project:keys` and `install` have the new object `rustybar` with `url`, `server_key`, `server_key_hint` and `browser_key`. `server_key` has the full key only in the answer of a create: `project:create`, `install`, `POST /api/v1/projects` and the MCP tool `create-project`. Each list and show answer has `server_key: null` and the hint. Each old field stays. For a new project, `dsn` and `rollbar.access_token` are `null` (#188, #189).
- `install --legacy-keys` and `project:create --legacy-keys` also give the project a Sentry key and two Rollbar tokens, as before v0.4.0. The SDK compat suite, `qa/up.sh` and `scripts/sizing-bench.py` use this option (#188).
- The ingest endpoint of the protocol v1: `POST /api/ingest/v1/batch` (`docs/ingest-v1.md`). It also accepts the path with an end slash. A batch has 1 to 100 items. The server writes one spool record for each `event` item and answers `202` with the status of each item. A batch with no accepted item gets `422 no_item_accepted` (#190).
- The key checks of the protocol, before the server reads the body. A server key goes only in `Authorization: Bearer <key>`. The ingest hashes it with `project_keys::digest` and finds the digest in the key cache. A browser key goes in the header or in the query parameter `key`. Each refusal has a JSON body with `code`, `message` and a `docs` URL to the anchor of the code in `docs/ingest-v1.md`. The codes: `missing_key`, `malformed_key`, `invalid_key`, `key_disabled`, `key_in_query`, `server_key_in_browser`, `too_many_failures`, `spool_full`, `rate_limited`, `unsupported_media_type`, `unsupported_encoding`, `body_timeout`, `body_too_large`, `invalid_json`, `invalid_batch`, `too_many_items`, `busy`, `internal_error`, `cannot_store`, `method_not_allowed` and `unknown_version` (any other version in the path). The item codes: `invalid_item`, `unsupported_item_type` and `item_too_large`. A refusal of a missing or wrong key counts in the failure limit of the client address, as on the Sentry and Rollbar routes (#190).
- The CORS answers of the v1 route: a preflight gets `204` with `Access-Control-Allow-Headers: authorization, content-type, content-encoding, rustybar-protocol`, and each answer exposes the v1 headers. Each answer of the route has `Rustybar-Protocol: 1.0`. A browser can send a `text/plain` body with the browser key in the query, with no preflight (#190).
- The model values `source.protocol = "rustybar"` and `source.endpoint = "batch"` (`docs/event-model.md`, `docs/event-model.schema.json`) (#190).
- The normalizer of v1 events (`crates/ingest-core/src/normalize/rustybar.rs`). It maps the id, the times, the level, the platform, the message, the exceptions and their frames (reversed to oldest first), the stack trace, `logger`, `transaction`, `server_name`, `release`, `dist`, `environment`, `tags`, `extra`, `fingerprint`, `modules` and the SDK of the batch. The PII rules and the grouping run on v1 events as on the other events. The field map entry below gives the other fields (#190, #192).
- The rate limits of the protocol v1 (`docs/ingest-v1.md`, section 7). The take is partial: a batch with more events than tokens gets its first events accepted, and each other event gets the item code `rate_limited`. Only a batch with no event that fits gets `429 rate_limited`. The Sentry and Rollbar routes keep the take of all the events or none (#195).
- The headers of the protocol v1. Each answer after the key check has `RateLimit-Limit`, `RateLimit-Remaining` and `RateLimit-Reset` of the tightest bucket. Each `429` and `503` has `Retry-After` and `Rustybar-Rate-Limits`. An answer with an `unsupported_item_type` item has the entry `86400:<types>:server:unsupported`, so that an SDK stops sending these types for one day (#195).
- A rate limit for each client address that sends with a browser key, on the v1 route: 100 events each minute by default. `RUSTYBAR_BROWSER_RATE_LIMIT` changes it, and `0` turns it off. A browser key is public, so this limit stops one client before it uses the limit of the whole project. An IPv6 address counts with its /64 network. A server key has no address limit (#195).
- The Keys page warns when a browser page sent a server key: "This server key was used from a browser at <time>. Rotate it, and use the browser key in the front end." The ingest keeps the time of the last `server_key_in_browser` refusal of each key in memory, and writes it to the app cache at most one time each minute. After a rotate, the warning goes. The keys of the page have the new prop `browser_used_at` (#195).
- The full field map of the v1 normalizer (`docs/ingest-v1.md`, section 13). `user` (with `infer_ip`), `request` (with `query`), `breadcrumbs`, `contexts` and `trace` map to the model. A query list gives one pair for each value, for example `items=12&items=15`. `request.body_omitted` goes to `contexts.rustybar.request_body_omitted`. The server drops the `rustybar` and `trace` contexts of the SDK, and each field that the protocol does not define (#192).
- The clock correction of the protocol v1. When `sent_at` and `received_at` differ by more than 60 seconds, the worker moves the event `timestamp` and each breadcrumb `timestamp` by the difference. `contexts.rustybar.clock_skew_seconds` gets `received_at` minus `sent_at` in whole seconds. A positive value means that the clock of the client is behind (#192).
- The module rule of JavaScript frames. A frame of a v1 `javascript` event with no `module` gets the path of its URL with no content hash: `https://shop.example.com/build/assets/app-3f9c2a1b.js` becomes `build/assets/app.js`. A new deploy of a Vite bundle thus keeps the fingerprint. The Sentry and Rollbar routes do not change (#192).
- Spool record version 2. It adds the `sdk` and `sent_at` of the batch to the record of each v1 event. The worker still reads version 1 records. An older binary cannot read a v1 event record, so let the spool drain before a downgrade (#190).
- The grouping bridge for the move from rollbar-php (and rollbar-laravel) to a rustybar SDK (`docs/ingest-v1.md`, section 14). rollbar-php names each frame with the function that its line calls, and the rustybar SDKs name it with the function that holds its line. For each PHP event of rollbar-php or of the v1 route, the grouping also computes the hashes of the other naming form (`Grouping::bridge`). The worker finds the issue by the fingerprint, then by the fingerprint of v0.3.3, then by the bridge fingerprint, then by the secondary hash and the bridge secondary hash. The first v1 event of an error joins the rollbar-php issue and gives it the v1 fingerprint. A later rollbar-php event of the same error finds the issue in the other direction. A v1 message with a template also finds the rollbar-php issue of its formatted text. A custom `fingerprint`, a sentry-php event and a JavaScript event get no bridge. No fingerprint of an existing issue changes, and no data migration runs (`docs/event-model.md`, "Migration bridge") (#193).
- `doctor` has a new check, `legacy_protocols`. It lists the projects that sent Sentry or Rollbar payloads in the last 7 days. The check is `warn` when the list is not empty. With `--json`, the check has a `projects` list with `id`, `name`, `protocols` and `last_used_at`. The MCP tool `run-doctor` gives the same check (#191).
- The project pages show a notice when a Sentry key or a Rollbar token of the project was used in the last 7 days. The notice names the protocol, the last use and the migration guide. Each member can hide it for 7 days. The hide is for one user and one project, and it lives in the app cache. The shared prop `legacy_notice` holds the notice (#191).
- The Projects page shows a "Legacy SDK" badge on each project that sent Sentry or Rollbar payloads in the last 7 days. Each project card has the new field `legacy_sdk` (#191).
- The public page `/docs/migrate` links to the migration guides from Rollbar and from Sentry (#191).
- The ingest logs one warning for each Sentry key or Rollbar token each day (UTC) that a request uses it: "Project <name> still sends Sentry payloads with key <id>. Move to the rustybar SDK before v1.0.0." The line gives the id of the key, never its value (#191).
- `RUSTYBAR_LEGACY_SUNSET` sets the removal date of the Sentry and Rollbar routes. Use an HTTP date or an RFC 3339 date, for example `2027-04-01`. When it has a value, the answers of these routes have a `Sunset` header (RFC 8594). It has no default. A value that is not a date stops the start of the app (#191).
- The OpenAPI document of the ingest protocol v1 is served at `/docs/ingest-v1.json`, with the URL of the instance. The batch schema is in the document (`components.schemas.Batch`), so a client needs no other file. `docs/api/ingest-v1.openapi.json` is the JSON copy of the YAML file (#196).
- A Postman collection (format v2.1.0) at `/docs/postman.json` and in `docs/api/mothtrap.postman_collection.json`, with a Postman environment in `docs/api/mothtrap.postman_environment.json`. The folder "REST API v1" has one request for each operation, by tag, with the example bodies of the spec. The folder "Ingest v1" has a batch with the server key, a batch with the browser key in the query, the CORS preflight and a note about gzip. The variables are `baseUrl`, `apiToken`, `serverKey` and `browserKey`. The files hold no key and no token. `npm run docs:postman` makes them from the two OpenAPI files, and `npm run test` fails when they are out of date (#196).
- `/llms.txt`, `/skill.md` and the README list the two OpenAPI documents and the Postman collection (#196).

### Deprecated

- The Sentry routes (`/api/<id>/envelope/`, `/api/<id>/store/`) and the Rollbar route (`/api/1/item/`). They accept events as before. A project that uses them shows a notice (#191).
- The Sentry keys and the Rollbar tokens. A new project does not get them. The Keys page can still add them until v1.0.0 (#188).
- Each answer of the Sentry and Rollbar routes has the headers `Deprecation: @<unix time>` (RFC 9745) and `Link: <APP_URL/docs/migrate>; rel="deprecation"`. All status codes get them, also a refusal, a `429` and the CORS preflight. `Access-Control-Expose-Headers` names `Deprecation`, `Sunset` and `Link`, so a browser SDK can read them. The v1 route has no `Link` and no `Deprecation` header (#191).

### Docs

- The migration guides `docs/migrate/from-rollbar.md` and `docs/migrate/from-sentry.md`. They move a Laravel, PHP, browser or Vue app from rollbar-laravel, rollbar-php, rollbar.js, sentry-laravel, sentry-php, `@sentry/browser` or `@sentry/vue` to a rustybar SDK, with the option names side by side. The Rollbar guide describes the grouping bridge and its known gaps. Each guide also tells how to keep the old SDK until v1.0.0. The page `/docs/migrate` links to them, and a test makes sure that each link names a file of the repo (#199).
- The README shows the rustybar SDKs first: the intro, the feature list, the new section "Supported SDKs", and the snippets. The section "Supported SDKs" tells that the browser key is public and that `RUSTYBAR_BROWSER_RATE_LIMIT` limits each client address (audit finding J6). "Move from Rollbar" and "Move from Sentry" link to the guides. "Planned" names the features of v0.5 and v0.6 (#199).
- `resources/data/sdk-snippets.json` has the new group `rustybar` first: Laravel (`rustybar/rustybar-laravel`), PHP (`rustybar/rustybar-php`), Vue with Inertia (`@rustybar/vue`) and the browser (`@rustybar/browser`, with npm or a `<script>` tag). The Sentry and Rollbar groups are in the new group `legacy`, with the deprecation text. A group can now have child groups (`groups`). The test command sends a batch of the protocol v1 with the server key, not a Sentry envelope. The SDK packages are pre-1.0 (#199).
- `/llms.txt` and `/skill.md` list the rustybar SDKs, the endpoint `POST /api/ingest/v1/batch` and the page `/docs/migrate`. The Sentry and Rollbar SDKs are marked as deprecated (#199).
- ARCHITECTURE.md, AGENTS.md and CONTRIBUTING.md start with "The rustybar SDKs send errors to it. Until v1.0.0, the Sentry and Rollbar SDKs also work." They name `src/ingest/http/batch.rs`, the v1 route and the rustybar keys (#199).
- A test makes sure that the `docs` URL of each error code of the protocol v1 points to an anchor of `docs/ingest-v1.md` (#199).
- `qa/FEATURES.md` F-18 describes the Keys page of v0.4: the rustybar server key as a hint only, with a one-time value after a rotate and no Reveal, the browser key with Copy, Rotate and Disable, the `server_key_in_browser` warning, and the section "Legacy keys" (#202).
- The ingest OpenAPI document gives the headers of each answer: `Rustybar-Protocol`, `RateLimit-*`, `Retry-After`, `Rustybar-Rate-Limits` and the CORS headers. The `id` of a rejected item can be `null`. The `docs` link of an error is the GitHub page of `docs/ingest-v1.md`, as the server sends it. The request body and the answers have examples (#196).
- The REST OpenAPI document has an example for each request body. In `docs/api/openapi.json`, 56 empty schemas were `[]` (not a valid schema). They are `{}` now, as in the YAML file. A test now compares each JSON copy with its YAML file as a whole document, not only the paths (#196).
- The ingest protocol v1 for SDK authors: `docs/ingest-v1.md`, `docs/ingest-v1.schema.json` and `docs/api/ingest-v1.openapi.yaml`. `docs/ingest-v1.md` is a copy of `protocol/PROTOCOL.md` of `amedina068/rustybar-protocol` at the tag `protocol-v1.0.4`, with one anchor for each error code and the limits of this server (#187, #192).
- 6 golden batches of the protocol v1 in `tests/fixtures/raw/rustybar-*.json`, with their expected normalized events in `tests/fixtures/events/rustybar-*.json` and the pairs in `tests/fixtures/raw/pairs-v1.json`. A test validates each batch against the schema. All 6 batches normalize to their 8 expected events. A grouping test shows that the v1 context fields do not change the fingerprint. An HTTP test sends the browser batch with a client clock 120 seconds behind (#187, #190, #192).
- A test compares each limit of the v1 schema with `crates/ingest-core/src/limits.rs`. The new module `limits::v1` has the schema limits that are not the same as a model limit, and `limits::MAX_METHOD_CHARS` is new. No code path changes (#187).
- `deny.toml` allows the license `MIT-0`, for `borrow-or-share`, a dependency of the new dev-dependency `boon` (the JSON Schema validator of the tests) (#187).

- CONTRIBUTING.md, section "Release checklist", has the steps of a pre-release (#200).

### Fixed

- Tests: the test of the legacy notice no longer fails sometimes on Postgres. It stops the clock at a whole second, so the stored `last_used_at` and the expected value use the same time (#197).
- Tests: the `doctor` test of the `legacy_protocols` check no longer fails sometimes on Postgres. It stops the clock at a whole second, as the notice test does.

### Security

- The default PII rules of the server are now the same as the rules of the rustybar SDKs (`Scrubber.php` of `rustybar-php`, audit of 2026-12-16). They apply to the events of all protocols: Sentry, Rollbar and rustybar v1. `docs/event-model.md`, "PII rules", has the full list (#194).
  - More key words. A key that contains `signature`, `jwt`, `bearer`, `sessid` or `dsn` is sensitive, so `PHPSESSID` and `SENTRY_DSN` match. A key with the part `sig`, `otp`, `pin` or `sid` (split at `_`, `.`, `[` and `]`) is sensitive. A key that is `code` or `key`, or ends in `.code`, `[code]`, `.key` or `[key]`, is sensitive. `status_code`, `exit_code` and `code.function` stay.
  - Rule 5, secrets in text. In each string that the scrubber reads, these values become `[Filtered]`: the password of URL user info, `rbs_` and `rbp_` keys, JSON Web Tokens, `Bearer` tokens, bcrypt and Argon2 hashes, the value of a sensitive key in `key=value` and `"key": "value"`, and email addresses. So an email in an exception message, in a log message or in the request body becomes `[Filtered]`. A percent-encoded query value with such a secret also becomes `[Filtered]`.
  - Rule 6, URLs. In `request.url`, `breadcrumbs[].data.url` and the `Referer` and `Origin` headers, the password of the user info and each token-like path part become `[Filtered]`. A token-like part has 32 or more characters, at least one digit, three or fewer `_` and `-`, and is not a UUID.
- The default rules still keep `tags`, `transaction` and the fields of `user` other than `user.data`. The SDKs scrub the tags and the transaction. The protocol does not tell the server to scrub them, and the grouping, the search and `users_seen` need them (#194).
- Rule 5 can change the message of an event, for example an email in an exception message. The fingerprint of an event with no in-app frame reads the message. So after the upgrade, such an event can start a new issue (#194).

### Changed

- The first-run page shows the rustybar URL, the browser key and the snippets of the rustybar SDKs first. The server key field tells where to get a new server key. The Sentry and Rollbar values and snippets are in two sections that are closed at first. A project with no Sentry key now sees "This project has no Sentry key. The keys page can add one until v1.0.0." inside the closed section, not as a missing value at the top. The prop `connection` has the new object `rustybar` with `url` and `browser_key`. Each old field stays (#199).
- The hint of the default PII rules on the project settings page lists the rules of `docs/event-model.md`, "PII rules": the sensitive keys, the secrets in text, and the token-like URL path parts (#199).
- Dependencies: CI uses `taiki-e/install-action` 2.91.0 (#176). The dev dependency `nodemon` is 3.1.14, and the optional Rollup packages are 4.70.2 (#177).
- Tests: `scripts/test-upgrade.sh --from-rust <tag>` starts from a Rust image, for example v0.3.7, and writes the data with `install` and `demo`. Each mode also checks the rustybar keys of each old project, the rotate of a server key and the `Deprecation` header of the old DSN. CI runs the upgrade from v0.2.0 and from v0.3.7 (#201).
- Internal: the ids of the users, the organizations, the projects and the issues have their own types: `UserId`, `OrganizationId`, `ProjectId` and `IssueId` (checklist TYP-1). The models, `services::project_access`, the actions and the queries take these types, so a call with two ids in the wrong order does not compile. Each id is an `i64` in the database, in JSON and in a URL, so the answers are the same. This closes item 7 of the slice 5 review (#184).
- Internal: each handler of a `/projects/{project}` web route gets its project from an extractor of the new module `http::access`: `ProjectMember`, `ProjectManager` or `ProjectIssue`. The extractor finds the project of the route and checks the role before the handler runs and before the form is read. A handler that does not take one has no project, so a new route cannot skip the check. The extractors replace the form `authorize` hooks of the project forms, `project_access::authorize_request`, `project_access::require`, `project_access::project`, `issue_states::authorize_route`, the `visible_project` and `manageable_project` helpers of the alert rules and `managed_key` of the keys. A new test sends each project route as a user of another organization and expects 404. The status codes and the messages are the same (#185).
- Internal: the channels, the members, the invitations, the project create form and the REST API use extractors of `http::access` too: `Membership`, `OrganizationManager`, `ManagedChannel`, `ManagedInvitation`, `ApiProject`, `ApiProjectManager`, `ApiIssue` and `ApiOrganizationManager`. They replace the `authorize` hooks of the API forms and of the project and channel forms, the channel helpers `manager`, `can_manage`, `authorize_manage` and `owned_channel`, `members::managing_membership`, `projects::can_create` and the API helpers `project`, `issue` and `route_id`. The MCP tools find a project with `project_access::find_by_reference` (before: `projects::find_for_user`). A new test sends each project and issue route of the REST API with a token of another organization and expects 404. The status codes and the messages are the same (#186).
- CI: a new job `contract` in `ci.yml` runs the contract suite of the ingest protocol v1 against the image of the Docker build, on each push and each pull request. `contract.lock` pins the tag of `rustybar-protocol`. `scripts/contract-suite.sh` makes the owner, the keys and an API token with the CLI of the container, and gives them to the runner in environment variables, so the log shows no key. A failed scenario fails the job, unless `contract.lock` lists it in `known_failures`. CONTRIBUTING.md, section "Contract suite", tells how to run the suite on your machine (#198).
- CI: the SDK compat suite (`compat.yml`) no longer runs on each push and each pull request. It runs each Thursday, on each release tag and release candidate tag (`v*`), on a pull request that changes `compat/`, and by hand. `compat-weekly.yml` still runs it each Monday with the latest SDK versions (#198).

## [0.3.7] - 2026-12-17

This release corrects the findings of the Rust best-practice review of 2026-12-16. It closes security gaps in the ingest, the PII scrubber and the debug output. It also corrects faults of the spool and the worker that lost accepted events in rare cases. It has no breaking change for the URLs, the API, the DSNs or the data.

Read "Fixed" and "Changed" before you upgrade:

- The app does not start when `MAIL_PORT`, `RUSTYBAR_API_RATE_LIMIT`, `AUTH_PASSWORD_TIMEOUT` or `RUSTYBAR_SPOOL_MAX_MB` has a value that is not valid. Before, the app used a wrong value with no error.
- A second rustybar server on the same spool folder does not start.
- `db:seed` no longer creates the user `test@example.com`.
- A request with more than 2 content codings gets `400`.
- An integer overflow in the release build now panics in its task, and does not wrap to a wrong value.

### Security

- `e2e:seed` and `e2e:first-run` could delete the tables of a database that is not an e2e database. On Postgres, any error from the read of the database name made the guard check `DB_DATABASE`, but `DATABASE_URL` can point at another database. Now only the error "the database does not exist" (SQLSTATE `3D000`) uses the configured name, and the name comes from the resolved connection config (`DATABASE_URL` or `DB_DATABASE`). Any other error stops the command.
- A form that failed validation stored the password reset token in the session as old input. The `sessions` table kept the token as plain text until the next request. Now the app never stores the `token`, `code` and `recovery_code` fields as old input. The password fields were already left out.
- The SSRF check of the Slack, Discord and webhook URLs now reads the local-use NAT64 prefix `64:ff9b:1::/48` (RFC 8215) as an IPv4 address in the last 32 bits. Before, `64:ff9b:1::a9fe:a9fe` passed the check, and on a network with such a translator it reaches the metadata service `169.254.169.254`.
- The debug text of the SMTP settings shows `[redacted]` in place of `MAIL_PASSWORD`. The debug text of a webhook request and of a checked webhook URL shows the masked URL, with no token of a Slack or Discord URL.
- The PII scrubber failed open. If a project word was a part of a typed context field that is not a string (`sim` in `contexts.device.simulator`, `data` in `contexts.trace.data`), the scrubbed event did not match the model, and the worker stored the event with no PII rule applied. For example, `extra.password` and the `Authorization` header kept their values. Now the scrubber removes such a field. If the scrubbed event still does not match the model, the worker drops the event and never stores it raw.
- A JSON body that an SDK sent as a string (`@sentry/node` does this) was cut to 1,024 characters before the scrubber. A body that was longer did not parse after the cut, and its `password` value stayed. Now the scrubber reads the full body, and the cut comes after it. JSON text that does not parse, for example a body that the SDK cut, gets `"key": "[Filtered]"` for each sensitive key.
- The scrubber now applies the PII rules to `message.params` and to `exception.values[].mechanism.description`.
- One request with a public DSN key could stop the event storage of every project. A timestamp at the largest year of chrono (`+262142-12-31T23:59:59.9999999`) made the worker panic while it rounded the fraction. The worker then read the same batch again and again. Now the time arithmetic is checked, and the event gets the time when the server received it.
- The ingest accepted SDK times outside the years 0001 to 9999, and wrote them as `occurred_at` values that are not RFC 3339. Now such a time is not read, and the event gets the time when the server received it.
- `db:seed` no longer creates the user `test@example.com` with the password `password`. v0.2.0 removed this user, and the Rust port added it again. The default seeder now creates nothing. The setup page creates the first user, and `demo` adds demo data.
- One request with no key could stop the ingest. The ingest made one decoder for each coding in `Content-Encoding`, with no limit. A header with 40,000 `gzip` codings overflowed the stack of a decode thread and stopped the process, and 10,000 codings used about 500 MB of memory. Now a request can have at most 2 codings (`identity` does not count). The ingest checks the header before it reads the body, and a request with more codings, or with an unknown coding, gets `400` with the same answer as an unknown coding before.
- A form body (`application/x-www-form-urlencoded`) with millions of fields used a lot of memory. The ingest kept every field before it chose the payload field: 20 MiB of `a&` used about 800 MB. A browser DSN key is public, so any visitor of an app could send such a body. Now the ingest reads the fields one at a time and keeps only the field that it chooses. The chosen field is the same as before.
- Before the key check, a request with a body that is not valid did not count in the limit of 60 failures for each address. One client with no key could send bodies that do not decode in a loop, and take the decode slots from the SDKs. Now each refusal before the key check counts: a decode error, an envelope header that is not valid, a Rollbar body that is not JSON, a body that is too large or too slow. The answers are the same until the address is over its limit. A busy server does not count.
- A Rollbar item with the token only in the body: the ingest now reads only `access_token` before the token check, and it builds the full item after the check.
- A key, a token or a project over its rate limit got `429` only after the ingest read and decoded the body. Now the ingest checks the rate limit before the read, with no token taken. The `429` answer has the same body and the same `Retry-After`, `X-Sentry-Rate-Limits` and `X-Rate-Limit-*` headers.
- The limit of 60 failures for each address counted each IPv6 address on its own, so one host with a /64 network had no limit. Now an IPv6 address counts with its /64 network. When the limiter keeps 10,000 addresses, it removes the addresses with the fewest failures. Before, it removed all addresses, also the blocked ones.
- A new two-factor secret has 160 bits (32 base32 characters), as RFC 4226 recommends. Before, it had 80 bits, as in the PHP app. A secret that a user set up before keeps working.
- The in-memory rate limit store of the token routes and of the issue list poll never keeps more than 10,000 keys. Before, a flood of new client addresses made the store grow with no limit, and each new key at the limit read every key again. Now a full store removes the full buckets at most one time each second, and keeps no new key while each bucket is in use.
- The debug text of a new API token shows `[redacted]` in place of the plain token.
- The token compares (API tokens, two-factor codes, the setup token, the page cursors) use the constant-time compare of the `subtle` crate. One module (`support::crypto`) holds the HMAC signatures with `APP_KEY`.

### Fixed

- A `MAIL_PORT` that is not a port, for example `abc`, was port 2525 with no error. Now the app does not start, and the error names `MAIL_PORT`. An empty value is still 2525.
- `RUSTYBAR_API_RATE_LIMIT=0` was 1 request each minute with no error. Now the app does not start.
- `AUTH_PASSWORD_TIMEOUT` is now a duration in whole seconds, as the timeouts of the framework. A negative value or text made a confirmation window that was always closed, with no error. Now the app does not start.
- A very large `RUSTYBAR_SPOOL_MAX_MB` could wrap when the ingest made the size in bytes. Now it gets the usual error of `RUSTYBAR_SPOOL_MAX_MB`.
- The `read-recent-errors` MCP tool reads `log_channel` from the log config of the app, not from the process environment. With no `LOG_CHANNEL`, the value is `stderr`, as before.
- The build prints a Cargo warning when it cannot read `database/migrations`. Then `status` shows no pending migrations.
- Tests: the webhook proxy test no longer sets environment variables in a test binary that runs other tests on other threads. In Rust 2024 this is undefined behavior. The test now starts the test binary again as a child process with the proxy variables set.
- The `read-recent-errors` MCP tool no longer slows down on a log line with many `://`. The search for the key of a Sentry DSN read the whole text before each `://` again, so its time grew with the square of the line length.
- `alerts:dispatch --loop` no longer panics on `--sleep inf`, `--sleep nan` or a very large `--max-time`. `--sleep` is now between 0.1 seconds and 1 hour.
- The `retry-failed-jobs` MCP tool stops its `queue:retry` command after 60 seconds and answers the error `retry_timed_out`. Before, a command that did not end held the tool call with no limit.
- The audit line of an instance-admin MCP call replaces an argument value deeper than 64 levels with `[redacted]`.
- A Sentry `client_report` with a very large `quantity`, for example `18446744073709551615` two times, made the `client_discarded` counter of `/healthz` wrap to a small number. A debug build stopped the request with a panic. Now the counters of `/healthz` stop at the largest number.
- An issue of v0.3.3 kept its old secondary hash when a PHP 8.4 closure name was only in a frame that is not in-app. The fingerprint found the issue, but an event with other in-app flags then made a new issue. Now the worker gives the issue the new secondary hash, with the same rule as for an old fingerprint.
- The alert dispatcher no longer sends an alert two times after a crash or a failed write. The jobs, `last_fired_at` and `processed_at` of a signal now commit in one transaction. Before, a crash between the commit and the write of `processed_at` sent the alert again to each channel. A threshold rule also keeps its cooldown inside one pass: two issues that hit the same rule in one pass send one alert, not two. A long pass refreshes its lock, so a second dispatcher cannot start while the first one runs.
- The unmute job (`issues:unmute`) could undo a user change. It read the issues with an ended mute, and then set each one to unresolved with no check of the status. A resolve or a new mute between the read and the write was lost, and the activity showed a false "unmuted" row. Now the write checks the status and the mute end again, and writes the activity row only for an issue that it changed. Each chunk of 500 issues is one transaction.
- An issue could keep an assignee who was not a member any more. The assignee check ran before the transaction of the change, so a removal of the member could commit in between. Now the check runs in the transaction and locks the membership row.
- On Postgres, two project creates in one organization at the same time could fail on the slug, and two invitations of one email at the same time could leave two pending invitations. Now both lock the organization row first.
- The normalization mapped all the frames, breadcrumbs and exceptions of an event before it applied the limits. A body of 1 MiB with 350,000 empty frames used 96 MB and more than 240 ms of the worker to keep 250 frames. Now the normalization maps only what it keeps: the same body takes about 13 ms and no extra memory. The output and the fingerprints do not change. A golden table of the fingerprints of each fixture proves it.
- The ingest worker could drop accepted events after a restart. If the database was not ready when the ingest started, the key cache stayed empty. When the schema check passed before the next key reload, the worker dropped each spooled event as an event of a deleted project, and the SDK had already got `200`. Now the worker writes nothing until the key cache loads from the database.
- The spool could lose accepted events when the process stopped while it wrote the cursor file. A cut cursor such as `3 80` for `3 8000` pointed into a record, and the worker skipped the rest of that segment. Now the spool writes the cursor to `cursor.tmp` and renames it. At the start, a cursor that is not at the end of a record makes the worker read its segment from the start. The database drops the records that it already has.
- The spool could lose accepted events after a failed disk write. When the cut of the partial records also failed, the next records followed the bad bytes in the same file, and the reader skipped them. Now the writer starts a new segment file at once. If it cannot, it answers each request with an error (`503`) until a new file starts.
- A worker run that stopped between the read and the acknowledgement of a batch, for example after a panic, made the next acknowledgement also cover the records of that batch. The worker did not write these events. Now the next run reads them again.
- Two rustybar servers on the same spool folder wrote and deleted the same segment files, and could lose events. Now the spool takes a lock on `spool.lock` in its folder, and the second server does not start. Its error tells you to stop the other server or to give each server its own `RUSTYBAR_SPOOL_DIR`.
- Segment files that the worker had acknowledged could stay on the disk after a stop or a failed delete. They counted in the spool size, so the ingest answered `429` too early. Now a failed delete tries again at the next acknowledgement, and the start deletes each segment file before the cursor.
- A panic of the spool writer thread made the ingest answer `503` for each event with no log line. Now the ingest logs the panic as an error.
- The ingest worker read and deleted the spool files on the request threads. A start with a large backlog, a read of up to 8 MiB, an acknowledgement and a dead-letter write held a runtime thread for up to 300 ms in a test with 80 MiB of events. Now these file operations run on the blocking threads, and the runtime thread waited at most 3 ms in the same test. A read also checks and copies only the records that the worker takes, not the full 8 MiB.
- A database connection that hung stopped all the ingest writes. Now each batch write has a time limit of 60 seconds. After the limit, the worker keeps the events in the spool and tries again after its wait.
- On Postgres with two ingest servers, two new events of one new issue at the same time made one batch fail on the unique key of `issues`, and the worker dropped the event as refused. Now the issue insert uses `ON CONFLICT DO NOTHING`, and the event counts on the issue of the other server. The same event stored by two servers at the same time no longer fails as refused: the worker tries the batch again, and the duplicate check finds the event.
- After a failed write of the spool, the share of the project stayed used when the HTTP handler stopped before the answer, so the project got `429` too early. Now the spool writer gives the share back. The records of one HTTP request also go to the disk in one `fsync` group.
- When the dead-letter folder could not remove its oldest files after a good write, the worker wrote the same event to the folder again on each run. Now the worker logs the problem and goes on.
- The log line "The worker dropped an event." now has the `project_id`, `event_id` and `key_id` fields. The spool size lines and the worker retry line have their values in fields (`percent`, `size`, `max`, `backoff_ms`), and the error messages of the spool, the worker and the schema check give their cause one time.
- `token:create --expires` no longer panics on a very large duration, for example `99999999999d`. Now the expiry is not valid, and the command shows the usual rule error.
- `doctor` and `status` no longer show each migration as pending when the read of the `migrations` table fails. Now `pending_migrations` is `null`, the doctor check says that the migration state cannot be read, and the log has the cause. A database with no `migrations` table still has each migration pending.
- Tests: four `status` and `doctor` tests shared one spool folder, and each one removed it, so one test could delete the spool of another. Now each test app gets a new spool folder. The staging app of the ingest tests no longer leaves a spool folder in `/tmp`.
- Tests: each test app has its own setup nonce file. Before, all the test apps shared one file, so a new setup token in one test could end the token of another test.
- Tests: the schema wait tests of the ingest no longer sleep 2.1 seconds. The time between two schema checks is a setting of the ingest (`schema_poll`, 2 seconds by default), and the tests set 0.
- Tests: the time bounds of the decode bomb tests and of the `alerts:dispatch --loop` test are wider (5 and 10 seconds), so a slow CI machine does not fail them. The checks of the decoded bytes stay.
- Tests: new unit tests for `support::utc::parse_iso` (a date that rolls over, other formats) and `support::utc::civil` (the fraction of a second).

### Changed

- Internal: the app and ingest-core share `[workspace.package]` and `[workspace.dependencies]`. ingest-core moves from `sha2` 0.10 to 0.11, so the build has one `sha2` and one `digest`. The app moves from `base64` 0.22 to 0.23, the version of the framework. The workspace turns on the `preserve_order` feature of serde_json for both packages, and a new test checks the key order of the CLI JSON envelope. The fingerprints and the JSON output are the same.
- The release build has a profile in `Cargo.toml`: thin LTO, one codegen unit, `strip = "debuginfo"`, `panic = "unwind"` and `overflow-checks = true`. The Docker image no longer strips the symbols, so a backtrace shows the function names. An integer overflow in a release build now panics in the task, as in a debug build, and does not wrap to a wrong value. A clean release build on 12 cores takes 294 s (before: 230 s). The binary is 45.15 MB (before: 45.07 MB).
- CI runs the Rust tests with cargo-nextest (`.config/nextest.toml`). Each test runs in a process of its own. The `ci` profile retries a failed test one time, and the report marks a test that passes on the retry as `FLAKY`. A separate step runs the doctests. The JUnit report is an artifact of the job.
- CI has two new jobs. `msrv` checks every target with Rust 1.99.1 (`rust-version`), and checks that the toolchain versions of `ci.yml`, `audit.yml` and the Dockerfile agree (`scripts/check-toolchains.sh`). `supply-chain` runs `cargo deny check licenses bans sources` (`deny.toml`: the allowed licenses, crates.io only, no OpenSSL) and `cargo machete`.
- CI caches the Rust builds with `Swatinem/rust-cache` and no longer sets `CARGO_INCREMENTAL=0`. The image publish job has a time limit of 90 minutes, and only that job can write packages.
- `clippy.toml` bans the methods that block a Tokio worker, that have no timeout or no backpressure, or that are unsafe in Rust 2024 (`std::env::set_var`, `std::env::remove_var`). Two alert tests use a bounded channel now.
- Dependabot also proposes the cargo and npm updates each week, with the minor and patch updates in one pull request and a wait of 7 days. `laravel-rust` stays an exact pin. `.cargo/config.toml` sets the same wait of 7 days for `cargo update` (Cargo 1.100 and later).
- A failed alert send now writes a warning to the log with a safe cause: the kind of the network error with no URL, or the SMTP reply code and the error kind with no server reply. The `last_error` text of the channel is the same. The logs of a failed MCP tool and of a failed invitation email now hold the full cause chain.
- A new migration adds an index to each foreign key column that a delete sets to null: `issues.assigned_user_id`, `issue_activity.user_id`, `issue_comments.user_id`, `issue_signals.alert_rule_id` and `organization_invitations.invited_by_user_id`. Before, a delete of a user or of an alert rule read the whole table. On Postgres, the migration builds each index with `CREATE INDEX CONCURRENTLY`, so the ingest and the app can write while it runs. The ingest does not wait for this migration.
- When the two-factor secret or the recovery codes of a user do not decrypt (for example after a change of `APP_KEY`), the app logs a warning with the user id. The code check still fails, as before.
- One query reads the role of a user in an organization (`OrganizationUser::role_of`). `project_access::role_in` now takes the project. New tests check that the key writes and the settings writes on a project of another organization answer `404` and change nothing.
- `/mcp` and `/mcp/admin` answer `413` only for a body over 1 MiB. Before, any error during the read of the body, for example a connection that closed, got `413`. Now such an error gets `400`.
- The live poll of the issue list (`fresh`) counts its limit of 60 requests each minute in the memory of the process, as the token routes do. Before, each poll wrote a rate limit row to the cache table. The `429` answer is the same.
- Internal: the HTTP layer uses `StatusCode` constants, not numbers. The project forms read the platform as the `Platform` enum, the channel form reads the type as `ChannelType`, and the alert rule page and the issue filter read the levels from `Level::ALL`. The alert rule form reads its numbers as `i32`, so a number over the range of the column is a field error. The logs of a failed email-change notice, of a bad `TRUSTED_PROXIES` entry and of a failed channel test now hold the cause.
- Fewer queries for a list. The issue list of the REST API and of the MCP `list-issues` tool reads the assignees of a page with one query, not one query for each issue. The comment list of the REST API reads the authors with one query. `list-projects` (MCP product and admin) and `project:list` read the keys, the organizations and the issue totals of all the projects with 3 queries, not 5 for each project. `token:list` and the MCP `list-api-tokens` tool read the token users with one query. The JSON is the same.
- The ingest health count of the last minutes (`status`, the MCP `get-instance-status` and `get-ingest-health` tools) now reads the `(project_id, received_at)` index of `events`. Before, it read the whole `events` table. The environment filter of the issue list shows at most 100 environments. An active environment is always a choice. One function reads the latest event of an issue for the issue page, the REST API and the MCP `get-issue` tool, and an EXPLAIN test checks that it reads the `(issue_id, received_at)` index.
- Internal: `instance_projects::create` returns the typed error `InvalidProject`. The CLI and MCP messages are the same.
- Internal: the handlers do no SQL and no writes. New query modules (`queries::alert_rules`, `channels`, `environments`, `project_keys`, `projects`) hold the reads, and new actions hold the deletes of a rule, a channel and an invitation and the profile changes. The route check of the issue forms moved from `actions::issues` to the HTTP layer. `support::html::escape`, `support::json_text::pretty` and `support::event_id` replace the copies in the handlers. The record of an untrusted proxy address keeps its state in the `ProxyTrust` service, not in a static, and its middleware is in `http::middleware`.
- The status counts of the issue list and the numbers of a page of releases stay in the cache for 30 seconds, as the issue total does. Each one read every issue or every event of the releases on each page load. A state change from the dashboard counts the status counts again at once.
- A web page no longer reads `public/hot`, the font manifest and the font CSS from the disk on each request. The app keeps them in memory and reads them again when the file changes.
- Internal: one set of time formatters (`support::utc::iso`, `iso_opt` and `iso8601`) replaces `services::time_format`, `queries::members::utc`, `alerts::message::time` and `api_tokens::iso8601`. One helper (`support::like::contains`) makes the `LIKE` pattern of the issue search and of the user search. The errors of the random source and of a log file keep their cause and name the file.
- Internal: the MCP modules `mcp::admin` and `mcp::product` are in `mod.rs` files, as the other modules with children. `invalid_arguments` has one public path (`mcp::args`), and the ingest settings have one (`ingest::config::Settings`). The tests use `assert_matches!`, so a failed match prints the value. `demo_data` gives the reason of its lint exception and of the ignored random source error.
- Internal: the test code passes the pedantic Clippy lints of the coming workspace lint table, with no change to what the tests check: no redundant imports, `to_owned` for `&str`, `Arc::clone`, `assert_eq!` in place of `assert!(x.is_empty())`, no unused `async`, and a reason for each `#[allow]`.
- Internal: the workspace has one lint table (`[workspace.lints]` in `Cargo.toml`), and both packages use it: the Clippy `pedantic` group and the picks of the slice 8 review, with `unsafe_code = "forbid"`. CI runs Clippy with `-D warnings`, so each lint of the table is an error in CI. The app code passes it with no change of behavior. 6 sites where the code is correct have a narrow `#[expect(..., reason = "...")]`. The three large futures of the first-owner setup are on the heap (`Box::pin`).
- Internal: the project settings of the REST API (`PATCH /api/v1/projects/{project}`) and of the admin MCP tool `set-setting` use one action, `update_project::patch_settings`. The action writes only the fields that the request sets. The on/off switch of an alert rule uses the action `alert_rules::set_active`. The answers are the same.
- Tests: `crates/ingest-core/fuzz` has six cargo-fuzz targets for the envelope parser, the Sentry and Rollbar normalization, the time parser, the scrubber and the PHP closure names. They build only with nightly Rust. `.github/workflows/fuzz-weekly.yml` runs each target for 10 minutes each week. `crates/ingest-core/tests/properties.rs` has 7 property tests (proptest) for the normalization, the scrubber, `trim::fit`, the grouping and the text cut.

### Docs

- `docs/benchmarks.md` has a "v0.3.7 update" section. It compares the `max` case of v0.3.6 and v0.3.7 on SQLite and on Postgres. The new release profile did not make the ingest slower: +2.5 % on SQLite and -0.3 % on Postgres.
- `.env.example` lists 20 more variables that the app reads, each with its default and a short note. `AUTH_PASSWORD_TIMEOUT`, `RUSTYBAR_INGEST_BATCH`, `RUSTYBAR_SETUP_NONCE_FILE` and `APP_KEY_FILE` were in no document before.
- `docs/schema.md` had three errors: `issue_activity.created_at` is NOT NULL, and two notes named the PHP class `CreateProject` and the PHP path `App\Support\EventPayload`. A new test (`tests/schema_document.rs`, a port of the PHP `SchemaDocumentTest`) compares each documented table with the migrated database on SQLite and on Postgres.
- `CONTRIBUTING.md` and `AGENTS.md` give the same Clippy command as CI: `cargo clippy --workspace --all-targets -- -D warnings`.

## [0.3.6] - 2026-12-16

This release corrects the four performance problems that the sizing benchmarks of v0.3.4 found, and a race in the key cache of the ingest. It has no breaking change for the URLs, the API, the DSNs or the data. Read "Changed" before you upgrade: the rate limits of the REST API and the MCP servers now count in the memory of the process, so a restart sets them back to zero.

The same load tests on the same host, before (v0.3.4) and after (`main` with these fixes): a restart on SQLite stopped the ingest for 3.6 s, not 12.7 s. On Postgres under ingest load, the REST issue list answered in 16 ms (p50) and 67 ms (p95), not 165 ms and 217 ms. After a prune, the SQLite WAL file had 0 bytes, not 94 MiB. `docs/benchmarks.md` has all the numbers.

### Fixed

- The ingest missed a change of a key or a project in the same second as a reload of its key cache. The cache reloads when the row count or `MAX(updated_at)` changes, and `updated_at` has whole seconds. A new rate limit, or a disabled key, thus stayed out of the cache until the next change. Now, after each reload for a change, the next check (5 seconds later) reloads one more time. This race also made the `rate_limit` check of the php-sentry compat suite fail at random.
- When the spool is full, the ingest answers `429` before it reads or decodes the body, on the Sentry envelope and store routes and on the Rollbar item route. Before, the `429` came after the full decode, so clients that did not wait for `Retry-After` used the CPU of the writer. The answer, the status and the `Retry-After`, `X-Sentry-Rate-Limits` and `X-Rate-Limit-*` headers are the same. With the key in the header or the query, the check also covers the share of the project.
- A restart on SQLite stopped the ingest for about 13 seconds. The start script looked up the name `postgres` to warn about an unused Postgres service, and on some hosts the DNS server did not answer for 10 seconds. Now the script does the lookup only on a Docker network with the Docker DNS server, with a time limit of 1 second. Each attempt of the database wait has a time limit of 5 seconds (before: 10 seconds).
- The SQLite WAL file kept its largest size, for example 94 MiB after the prune of 100,000 events. Now each SQLite connection sets `journal_size_limit` to 64 MiB, and `events:prune` ends with `PRAGMA wal_checkpoint(TRUNCATE)`, which empties the WAL file.

### Changed

- A REST API or MCP request writes to the database at most one time. The rate limits of `/api/v1`, `/mcp` and `/mcp/admin`, and the limit of 60 tokens that are not valid for each address, now count in the memory of the process, not in the cache tables. The token writes `last_used_at` at most one time each minute. Before, each request made 3 or 4 commits, and on Postgres under ingest load the p50 was about 165 ms. The limits and the `429` answers are the same. A restart sets the counts back to zero.

### Security

- A new regression test sends the exact shape of RUSTSEC-2026-0344 to the ingest: a zstd body of 18 KB with one block that makes 1 GiB. ruzstd 0.8.3 decoded the whole block into memory. ruzstd 0.9.1 refuses the block after 128 KiB, and the ingest answers `400` at once.

### Docs

- `docs/benchmarks.md` has a "v0.3.6 update" section with the numbers of the load tests before and after the fixes of this release.
- INSTALL.md has a "Server size" section, from load tests of the v0.3.4 image at 1, 2 and 4 vCPU on SQLite and Postgres: sizes by monthly volume and peak rate, a disk formula, the retention setting, when to use Postgres, and a comparison with Sentry self-hosted. The README has a short version, and `docs/benchmarks.md` has the method, the commands and the raw results.

## [0.3.5] - 2026-12-16

This release corrects a high severity advisory in a dependency (RUSTSEC-2026-0344) and the findings of the security review of 2026-12-16. Update now. It has no breaking change for the URLs, the DSNs or the data. Read "Changed" before you upgrade: four changes can affect your MCP clients, your users and your API tokens.

### Security

- RUSTSEC-2026-0344 (high): the zstd decoder of the ingest is now ruzstd 0.9.1. ruzstd 0.8.3 had a decompression bomb: a small zstd body could use all the memory of the server. Each earlier version of rustybar accepts `Content-Encoding: zstd` bodies from any client with a valid DSN or token. The DSN of a browser app is public, so any visitor of that app can send such a body. If your instance accepts events, update now.
- The ingest also cuts each decoded body at the size limit of its route: 20 MiB for an envelope, 1 MiB for an event or a Rollbar item. A larger body gets `413`. A new test sends a zstd body of 32 KiB that decodes to 1 GiB, and the ingest stops at the limit.
- The ingest limits the memory of the requests that have no checked key. With the key only in the DSN of an envelope, the ingest holds only the first 128 KiB of the body until the key check passes. Before, an anonymous client could make the server hold up to 20 MiB for each connection.
- All the requests with no checked key hold at most 32 MiB together: the first bytes of an envelope with the key only in the DSN, and a Rollbar item with the token only in the body. Over this limit, the answer is `429` with `Retry-After: 1`.
- Each read of an ingest request body must end in 30 seconds. A slower client gets `408`, and the ingest drops its bytes. Before, a slow client could hold its connection and its bytes with no time limit.
- `/mcp` and `/mcp/admin` check the token before they read the body. A caller with no valid token gets `401`, and the server reads no body.
- The MCP routes accept a body of at most 1 MiB. A larger body gets `413`. Before, the limit was the 2 MB limit of the app.
- A client address that sends 60 API tokens that are not valid in one minute gets `429` on `/api/v1`, `/mcp` and `/mcp/admin` until the minute ends. The check comes before the token lookup, so a blocked address cannot try more tokens.
- The login locks an email for the rest of the hour after 20 wrong passwords from all addresses. Before, the only limit was 5 wrong passwords each minute for one email and one address.
- After many wrong two-factor codes in one hour (20, with one more try each 3 minutes), the challenge accepts only a recovery code until the hour ends. Before, the only limit was 5 tries each minute.
- A change of the email address needs the current password, and a password reset revokes the API tokens of the user. Before, a stolen session could change the email, reset the password and keep the tokens. "Changed" gives the effect on your users.
- `doctor` has a new check, `trusted_proxies`. It warns when `TRUSTED_PROXIES` is `*`, and when requests came in the last day from a private address that is not a trusted proxy, for example the gateway of the Docker network of a Compose stack. Without `TRUSTED_PROXIES`, the app sees that gateway for each client, so the login limit and the ingest limits are one limit for all clients. After the upgrade, run `doctor`. If `trusted_proxies` is `warn`, set `TRUSTED_PROXIES` to the address in its fix.
- The two Compose files explain how to set `TRUSTED_PROXIES` to the gateway of the Docker network. The README warns about `TRUSTED_PROXIES=*` and about the port scan that `RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS=true` makes possible. INSTALL.md says to keep `/mcp/admin` off and to keep the admin and the product MCP servers in different agent sessions.

### Changed

- `/mcp` and `/mcp/admin`: a request with no valid token gets `401`, also when its `Mcp-Method` or `Mcp-Name` header does not match the body. Before, that request got `400` for the header. A request with a valid token still gets `400` for a header that does not match.
- The issue page and the REST API show the event that the ingest received last as the latest event, as the MCP `get-issue` tool does. Before, they showed the event with the highest id. The two are the same event except when the worker writes events out of order.
- A change of the email address on the Profile page needs the current password. The form has a new password field. The old address gets an email about the change. A change of the name alone needs no password.
- A password reset revokes each API token of the user. A password change on the Security page does not. After a reset, the user must create new tokens for the scripts and the MCP clients. The README says how to revoke the tokens with `token:revoke`.

### Added

- CI audits the dependencies with `cargo audit --deny warnings` and `npm audit --omit=dev --audit-level=high`. The audit runs on each push, on each pull request and each Monday. The image release runs it before the build, so a tag with a known advisory publishes no image. `.cargo/audit.toml` ignores only RUSTSEC-2026-0543 (chrono is unmaintained, and no fixed version exists).

### Internal

- A code quality pass moved shared logic into `src/actions/`, `src/queries/` and `src/services/`, and split the ingest store and the MCP admin tools into smaller modules. The answers of the dashboard, the API, the MCP servers and the CLI do not change.

## [0.3.4] - 2026-12-15

This release corrects the four new problems of the v0.3.3 dogfood report. It has no breaking change for the URLs, the API, the DSNs or the data.

### Fixed

- PHP 8.4 and later apps no longer get split issues. PHP 8.4 puts the place of a closure into its name, for example `{closure:Illuminate\Pipeline\Pipeline::carry():194}` or `{closure:/srv/app/releases/20261201/routes/web.php:13}`. Before, a vendor upgrade, a deploy to a new release folder or a move from PHP 8.3 made new issues and sent new-issue alerts. Now the grouping reads each `{closure:…}` as `{closure}`, for Rollbar and Sentry events. The stored event keeps the names that the SDK sent.
- Upgrade: the existing issues of a PHP 8.4 app keep their history. An issue keeps its old fingerprint until its next event with the same frames. That event joins the issue, with no new-issue alert, and the issue gets the new fingerprint. The upgrade needs no data migration. Apps on PHP 8.3 or older, and apps in other languages, keep the same fingerprints.
- The culprit of a PHP 8.4 file closure shows the path relative to the project folder, for example `{closure:routes/web.php:13}`. Before, it showed the absolute path on the server. The frames keep the full path in `abs_path`. An existing issue keeps its culprit.
- `install.sh` attaches the container to a Docker network with the new `RUSTYBAR_NETWORK` variable or the `--network=<name>` option. Each installer run makes a new container, so a manual `docker network connect` did not last after the next run. Use it for a mail container or a webhook receiver on a Docker network.
- The README says that the `rollbar` channel must be in the channels list of the Laravel `stack` channel. `LOG_STACK=single,rollbar` works only when `config/logging.php` reads `LOG_STACK`, as in Laravel 11 and later.

## [0.3.3] - 2026-12-15

This release corrects one alert fault of v0.3.2. It has no breaking change for the URLs, the API, the DSNs or the data.

### Fixed

- Alert rules with minimum level `fatal` now use `critical`, so they keep firing for Rollbar `critical` events. v0.3.2 stopped those alerts.

## [0.3.2] - 2026-12-15

This release corrects the faults of the dogfood report of 2026-12-15. It has no breaking change for the URLs, the API, the DSNs or the data. Read "Changed" before you upgrade: five changes can affect your alert rules, scripts or MCP clients.

### Changed

- "Resolve in release X" uses a new regression rule. An event from X, or from a release that the project saw after X, reopens the issue. An event from a release that the project saw before X keeps the issue resolved. Before, an event from an older release reopened the issue, and an event from X did not. The app compares releases by the time that the project first saw them, not by the version text. `docs/schema.md` has the full rule.
- Upgrade: the issues that are resolved in a release before the upgrade keep the old rule ("next release"). The migration marks them, so the upgrade sends no false regression alert. A new resolve uses the new rule.
- The Rollbar level `critical` stays `critical`. Before, it became `fatal`. Its severity is between `error` and `fatal`. The level filter, the alert rules, the REST API and MCP `list-issues` accept `critical`.
- Upgrade: an existing issue keeps its stored level `fatal`. A new issue from a Rollbar `critical` item gets `critical`. An alert rule with the minimum level `fatal` does not fire for `critical`. If you want alerts for `critical`, set the minimum level to `critical` or lower.
- The Compose stack names its container `rustybar`, or the value of `RUSTYBAR_CONTAINER`. Before, Compose named it `<folder>-web-1`. Now `docker exec rustybar` works for Compose too, and `docker compose exec web` still works.
- Upgrade: change each script that uses the old `<folder>-web-1` name. If the same host also runs a container named `rustybar` (for example from `install.sh`), set a different `RUSTYBAR_CONTAINER` for the Compose stack. The data volume does not change.
- An MCP tool refuses an argument that it does not take. It returns an `invalid_arguments` error that lists the arguments of the tool. Before, the tool ignored the argument, so `list-issues {"limit": 3}` returned each issue. Upgrade: remove the unknown arguments from your MCP calls and prompts.
- The MCP `initialize` answer has the app version in `serverInfo.version`, for example `0.3.2`. Before, it was always `1.0.0`.

### Fixed

- SQLite: an invitation accept, an issue status change and the other writes of the app no longer fail with HTTP 500 "database is locked" while the ingest writes. Each write transaction of the app now takes the SQLite write lock first and waits for the ingest, up to the busy timeout.
- "Resolve in the next release" shows "Resolved in the next release after cc-1.0.0" on the issue page, in the Activity feed and in the toast. Before, it showed "Resolved in cc-1.0.0". The API and MCP issue have the new field `resolved_in_next_release`.
- The Activity feed shows an automatic regression: "rustybar reopened the issue as a regression", with the release of the event.
- The MCP `resolve-issue` tool describes `in_release` and `in_next_release` correctly.
- The frame paths and the culprit of a Rollbar event are relative to `server.root`, for example `app/Services/Payments.php`. Each frame keeps the full path in `abs_path`.
- A Rollbar telemetry item of type `manual` shows its `body.message` as the breadcrumb text.
- The frames of rollbar-php and rollbar-laravel show the function that holds each line. Before, each frame showed the function that its line calls, and the frame of the throw showed no function. The fingerprint does not change, so the events of an existing issue still join it.
- The Laravel block of a rollbar-laravel event shows the Laravel version from the `framework` field.
- An alert rule with no channel no longer shows a "Last alert" time. The dispatcher counts a rule as fired only when it sends to a channel.
- A search such as `is:unresolved` that finds no issue shows a hint: the search reads only the title and the culprit.
- A second `install.sh` run on an instance with an owner says "An owner account exists. Log in with it." Before, it said to open the setup URL.
- `mcp:connect` prints the real container name in the admin command. `install.sh` and the Compose files set `RUSTYBAR_CONTAINER`.
- The `mail` fix of `doctor` says to click "Send a test" on an email channel. Before, it named an MCP admin tool.
- `status` no longer prints "Storage link". The `--json` output keeps `storage.link`.

### Docs

- The README health check uses port 8080, and the feature list has no "v0.1" heading.
- INSTALL.md lists the variables that set the version, the port, the container and the volume: `RUSTYBAR_VERSION`, `RUSTYBAR_HTTP_PORT`, `RUSTYBAR_CONTAINER` and `RUSTYBAR_VOLUME`.
- The `MAIL_*` notes say that `localhost` is the container itself, and how to reach a mail server on the host.
- The rollbar-laravel snippet reads the endpoint with `env('ROLLBAR_ENDPOINT')` and adds `person_fn` and `code_version`. "Move from Rollbar" says that the user needs `person_fn` and the releases need `code_version`.

## [0.3.1] - 2026-12-14

This release gives the commands short names and removes the last PHP parts. Read "Breaking" before you upgrade. The URLs, the API and MCP answers, the DSNs and the data do not change.

### Breaking

- The commands have no `rustybar:` prefix. For example, `docker exec rustybar rustybar rustybar:doctor` is now `docker exec rustybar rustybar doctor`. An old name does not work. It gets the normal unknown command error and a non-zero exit code. Change each script, cron line and MCP config that uses an old name. `mcp:start` keeps its name.
- `rustybar:prune` becomes `events:prune`, not `prune`. The framework also has `cache:prune` and `workflow:prune`, so a bare `prune` is not clear.
- The `command` field of the `--json` output has the new name, for example `"command": "doctor"`.
- The image has no `php` command. An MCP client config of v0.2.0 that starts the admin server with PHP stops working. Change the MCP config command from `php artisan mcp:start rustybar-admin` to `rustybar mcp:start rustybar-admin`. Run `docker exec rustybar rustybar mcp:connect` to print the new config.

The old and new names:

| Old name | New name |
|---|---|
| `rustybar:alerts:dispatch` | `alerts:dispatch` |
| `rustybar:demo` | `demo` |
| `rustybar:doctor` | `doctor` |
| `rustybar:install` | `install` |
| `rustybar:issues:unmute` | `issues:unmute` |
| `rustybar:mcp:connect` | `mcp:connect` |
| `rustybar:openapi` | `openapi` |
| `rustybar:project:create` | `project:create` |
| `rustybar:project:keys` | `project:keys` |
| `rustybar:project:list` | `project:list` |
| `rustybar:prune` | `events:prune` |
| `rustybar:setup-url` | `setup-url` |
| `rustybar:status` | `status` |
| `rustybar:token:create` | `token:create` |
| `rustybar:token:list` | `token:list` |
| `rustybar:token:revoke` | `token:revoke` |
| `rustybar:user:list` | `user:list` |
| `rustybar:user:password` | `user:password` |

### Changed

- Command texts now use `rustybar <command>`.
- The image has no PHP. The `php` shim of v0.3.0 is removed.

### Removed

- The doctor checks `storage_link` and `sqlite_php`. They were for the PHP app and always passed in v0.3.0. `doctor --json` and the `run-doctor` MCP tool no longer return these check ids.

## [0.3.0] - 2026-12-14

rustybar is now one [Laravel for Rust](https://laravel.com/rust/docs) binary. The binary is the dashboard, the ingest, the REST API, the MCP servers, the CLI, the queue worker and the scheduler. The image has no PHP. The React and shadcn/ui dashboard is the same as before. The URLs, the API and MCP answers, the DSNs and the `--json` output of the commands do not change.

Read "Upgrade" before you upgrade. Every user must log in again after the upgrade.

### Upgrade

Before you upgrade, back up the data volume. These commands stop the container, write the volume `rustybar` to a file in the current folder, and start the container again:

```bash
docker stop rustybar
docker run --rm -v rustybar:/data -v "$PWD":/backup alpine \
  tar czf /backup/rustybar-v0.2.0-$(date +%F).tar.gz -C /data .
docker start rustybar
```

With Postgres, also back up the database with `pg_dump`.

Upgrade the instance:

1. Pull the new image: `docker pull ghcr.io/amedina068/rustybar:0.3.0`.
2. Remove the old container: `docker rm -f rustybar`.
3. Start the new image on the same volume, with the same environment variables and the same ports. You can also run `install.sh` again. It replaces the container and keeps the volume.

What happens on the first start:

- The start script runs the new migrations. During the migrations, the health check shows `waiting: rustybar runs the migrations`.
- The app uses the app key in `/data/.secrets/app_key`. The passwords, the two-factor settings, the API tokens, the DSNs, the issues and the encrypted channel settings of v0.2.0 work with no change.
- The sessions reset. Every user must log in again.
- An open password reset link of v0.2.0 stops working. Ask for a new link.
- `CACHE_STORE=file` becomes `database`. The log shows one warning line.

Commands:

- The new form of a command is `rustybar <command>`, for example `docker exec rustybar rustybar rustybar:doctor`.
- `php artisan <command>` still works through a shim in the image. The shim runs `rustybar <command>`. Old MCP client configs that run `php artisan mcp:start` keep working.

### Security

- Two-factor authentication: after a user confirms the setup, the secret key, QR code and recovery codes routes answer 404. The recovery codes show one time after the confirmation and one time after a new set is made. This closes an exposure of the two-factor secrets in v0.2.0 (B-064).

### Not carried over

These features of v0.2.0 are not in v0.3.0:

- The Postmark and Resend mailers. The `smtp`, `log` and `failover` mailers remain.
- The breached-password check (`uncompromised`) of the production password rule.

### Known gaps

- The email verification link uses the origin of the request, not `APP_URL`. The trusted-host check limits the risk.
- Static files from `public/` do not get `X-Content-Type-Options: nosniff` when Caddy does not serve the app.
- The invitation accept page uses the global history encryption. A browser turns it off on an insecure origin.
- A REST API route id that is not a number gets 401 with no token and 404 with a token. v0.2.0 answered 404 before the auth.
- The texts of the commands still show `php artisan ...` command lines. The `php` shim runs them.
- The doctor checks `storage_link` and `sqlite_php` always pass.
- `rustybar:openapi` prints the committed OpenAPI files. It does not build them.
- The 500 page does not show the `rustybar:doctor` line.
- An ingest request with no end slash (`/api/1/store`) gets 404. Its `OPTIONS` request gets the CORS answer.
- The issue sorts by `first_seen`, `events` and `users` have no index. The default sort has one.
- The framework has no `array` mailer, so the "kept in memory" toast does not show.
- The text limit counts a rare wide character outside the main East Asian ranges as 1 column, not 2.
- An email subject gets a space in place of a line break.
- On SQLite, the channel and rule forms write `updated_at` as RFC 3339 text. The alert times use the ingest format.
- The PHP tests `PagePropsSecretsTest`, `SchemaDocumentTest` and the start tests for a wrong `DB_CONNECTION` and a missing SQLite file are not ported.
- The security header tests do not cover the `/mcp` routes. No e2e test covers the REST API, MCP or the CLI. The Rust feature tests and the SDK compat suite cover them.
- Under heavy machine load, some Postgres tests can time out at boot, and some Vitest tests can pass the 5-second limit.

### Rollback

1. Stop and remove the v0.3.0 container: `docker rm -f rustybar`.
2. Restore the backup to the volume. Put the date of your backup in place of `<date>`:

   ```bash
   docker run --rm -v rustybar:/data -v "$PWD":/backup alpine \
     sh -c 'rm -rf /data/* /data/.[!.]* && tar xzf /backup/rustybar-v0.2.0-<date>.tar.gz -C /data'
   ```

3. Start `ghcr.io/amedina068/rustybar:0.2.0` with the same variables and ports.

v0.2.0 does not start on a database that v0.3.0 migrated. Always restore the backup first.

## [0.2.0] - 2026-12-14

This release makes the REST API, the MCP server and the ingest more correct and more secure. It has breaking changes for API and MCP clients. Read "Upgrade" and "Breaking changes" before you upgrade. The new React dashboard is not in this release. It ships in v0.3.0.

### Upgrade

Before you upgrade:

1. Back up the database: the SQLite file in `/data`, or the Postgres database.
2. Read "Breaking changes". Update your REST API clients, your MCP clients and the scripts that use `rustybar:token:revoke`.
3. If a user signs in with a passkey, tell the user to sign in with the password. This release removes passkeys.

Upgrade the instance:

1. If you use the Docker image, pull the new image and start it with the same `/data` volume. The entrypoint runs `php artisan migrate` before the ingest starts.
2. If the app and the ingest run as separate processes, run `php artisan migrate` before you restart the ingest.

What the migration does:

- A backfill fills the new issue pair tables `issue_environments` and `issue_releases` from the existing events.
- The backfill time is linear with the event count. On Postgres, it takes about 70 s for each 1M events (about 12 min for 10M events). On SQLite, it takes about 8 s for each 1M events.
- The ingest waits for the schema marker (the backfill migration). While it waits, the spool keeps the new events, so no event is lost. If the spool becomes full, the ingest answers `429` with `Retry-After`.
- `/healthz` shows `ingest.worker.status` as `waiting` during the migration and as `running` after it. The health check of the image passes with "waiting", so a long backfill does not make the container unhealthy.
- The backfill is idempotent. If it stops, run `php artisan migrate` again.

After you upgrade:

1. Make sure that `/healthz` shows `ingest.worker.status` as `running`.
2. Run `php artisan rustybar:doctor`. Correct the new warnings for `APP_ENV`, `APP_DEBUG` and SQLite on PHP older than 8.4.
3. If a project is from v0.1, open its first-run page and click **Create browser token**.
4. In your API clients, start each list again at the first page. A cursor from v0.1.x gets `422`.

If the cache store is `database`, a new hourly job (`rustybar:cache-prune`) removes the expired cache rows. The scheduler must run. The Docker image runs the scheduler.

### Breaking changes

**Pagination (REST API and MCP)**

- Every list has one page shape: `{data, meta: {per_page, total, next_cursor, prev_cursor, from, to}}`. A key with no value is `null`.
- Lists use cursor pages. The app key signs each cursor. A changed cursor, a cursor of another sort and a cursor from v0.1.x get `422`.
- `per_page` is 25 by default. The maximum is 100, and a larger value becomes 100.
- `GET /api/v1/projects` returns 25 projects on each page, with `meta`.
- The MCP list tools take `per_page` and `cursor` in place of `limit` and `offset`. They return `data` and `meta` in place of `has_more` and `next_offset`.
- MCP `list-events` pages by a keyset cursor on `(received_at, id)`. Its `per_page` is 1 to 50. A page-number cursor gets `invalid_arguments`.

**Issue, release and error data**

- `GET /api/v1/issues/{id}` has no top-level `frames`. Read `exceptions[].frames`. A message event with a stack trace is one entry in `exceptions` with `type: null`.
- The assignee object and the comment author object (`user`) are `{id, name}` for each role. They have no `email`. This applies to the REST API and to the MCP tools `get-issue`, `get-event`, `list-issues`, `resolve-issue`, `unresolve-issue`, `mute-issue`, `assign-issue` and `comment-issue`. An owner or an admin can read the emails on `/members`.
- `GET /api/v1/projects/{project}/releases` and MCP `list-releases` do not return `released_at`. The value was always `null`.
- Each JSON 404 answer has one body: `{"message":"We cannot find this page."}`. No body names a model class.

**MCP tools**

- `mute-issue` takes `muted_until` in place of `until`. A call with `until` gets `invalid_arguments` with "Use muted_until."
- An `assign-issue` error has the code `invalid_arguments`. Before, the code was `assignee_not_member`.
- A validation message names the argument as the client sends it (for example `level` or `for_hours`), and lists the valid values.
- The issue state messages on the web, the REST API and MCP use the sent field names: "The in_release field ..." in place of "The in release field ...". The error keys do not change.

**CLI**

- `rustybar:token:revoke <id>` with an unknown id exits `2` with the error `token_not_found`. Before, it exited `0` with `"status":"absent"`. Exit `2` is the code for each missing record.

**Sign-in**

- Passkey sign-in is removed. TOTP two-factor authentication stays. A migration drops the `passkeys` table.
- A JSON login request over the lockout limit gets `422` with a message on the `email` field. Before, it got `429`.
- `db:seed` no longer creates the `test@example.com` user.

### Security

- **Member emails.** Members no longer see the emails of other users. The issue page, the REST API and MCP send the assignee and the comment author as `{id, name}`. Only owners and admins see the emails and the invitations on `/members`. (#41, #66)
- **One-time login link.** If the user has two-factor authentication on, the link opens the two-factor challenge. Before, the link logged the user in with no code. The link works one time only. (#74)
- **Last owner.** The last owner of an organization and the last instance owner cannot delete the account. The members page also refuses to remove or demote the last owner. Two requests at the same time cannot leave an organization with no owner. (#64)
- **Back after log out.** Back after log out no longer shows the dashboard. Log out clears the page history. In a secure context (HTTPS or `localhost`), the app encrypts the page history. Each page for a signed-in user has `Cache-Control: no-store, private`. (#65)
- **Plain HTTP limit.** On a plain HTTP address on the LAN, the browser cannot encrypt the page history, so Back can still show the last page. Use HTTPS to remove this limit.
- **Login lockout.** After too many wrong passwords, the login form shows the lockout message and the wait in seconds on the email field. Before, the browser showed a full-screen `429` page. (#65)
- **Session end.** When the session ends and the user does an action, the login page shows "Your session ended. Log in again." After the login, the user goes back to the same page. (#65)
- **API docs.** The API reference at `/docs/api` and `/docs/api.json` opens for each user. Before, it answered `403` for everyone. The document holds no data and no secrets, and the API still needs a token. (#63)
- **Scramble dev tools.** The Scramble dev tools are off unless `SCRAMBLE_DEV_TOOLS=true`. Before, `APP_DEBUG=true` also turned them on. (#63)
- **Secrets in page props.** Pages send no secrets to the browser. The shared user object has 4 fields only. The setup page does not show the server token. (#30, #41)
- **Server token.** The Keys page masks the Rollbar server token for each role. An owner or an admin clicks **Reveal** and confirms the password to see it one time. Reveal does not rotate the key. (#41)
- **Channel secrets.** Stored webhook URLs and signing secrets stay on the server. The channel list hides the token part of each URL. A new signing secret shows one time after the save. (#31)
- **Masked output.** `rustybar:doctor`, `rustybar:openapi` and the MCP tool `run-doctor` mask tokens. (#27)
- **Hidden records.** A project or an issue of another organization gets the same 404 as an id that does not exist. This applies to the REST API, the dashboard and MCP. (#39, #76)
- **Channel errors.** A failed channel test shows a fixed sentence with the HTTP status or the SMTP code. It never shows the remote answer or the text of the mail server. (#37)

### Added

- **Tag search.** The issue list, `GET /api/v1/projects/{id}/issues` and MCP `list-issues` filter by tag with `tag[]=key:value` (at most 3 tags). The value starts after the first colon, so `url:http://example.com` works. (#61)
- **Fresh-issues count.** The issue list data has `as_of`, the server time of the list. A partial reload can ask for `fresh`: the count of the matching issues with new events since `as_of`, up to "100+". Each user can ask 60 times each minute. (#70)
- **Deferred issue list props.** The first answer of the issue list has the rows only. The status counts, the filter options and the total load after the first paint. (#58)
- **New projects.** Each new project gets a browser token (scope `post_client_item`) and an active "New issues" alert rule with no channel. (#30)
- **Typed ingest errors and modules.** The ingest worker has typed errors, and `worker.last_error` names the part that failed: the database, the spool or a task. The ingest code has `http` and `pipeline` modules and one refusal module. (#59, #62)
- **Ingest health.** `/healthz` shows `ingest.worker.status` (`waiting` or `running`). The ingest logs one warning when the spool reaches 80 % of its limit. (#34)
- **Mail warnings.** The channels page and `rustybar:doctor` warn when `MAIL_MAILER` keeps mail on the server (`log`, `array`, or a failover that starts with one of them). The channel test says if a message was delivered, queued or only logged. (#37)
- **CLI.** `rustybar:openapi --json` prints the OpenAPI document in the JSON envelope. `rustybar:doctor` warns about `APP_ENV`, `APP_DEBUG` and SQLite on PHP older than 8.4. (#27)
- **MCP fields.** The MCP issue objects add `platform`, `regressed_at` and `resolved_at`. `resolve-issue` takes `in_next_release`, and `assign-issue` takes `assignee_id`. (#35, #42)
- **Agent docs.** `/llms.txt` explains the `instance_admin` ability. The comment tool and the comment endpoint say that each call adds a new comment. (#78)
- **Clippy lint set.** The ingest has a named clippy lint set. CI fails on `unwrap`, `expect` and `panic` in production code. (#77)
- **QA app pack.** `qa/` has a feature catalog with QA steps, and scripts that start one isolated instance for each tester. (#60)
- **Contributor tools.** `composer check` runs Pint, PHPStan and the PHP tests, and CI runs PHPStan. `composer dev:ingest` starts the app with the Rust ingest. CONTRIBUTING has a first-day guide. (#26, #32)

### Changed

- **One set of state rules.** The issue page, the bulk actions, the REST API and the MCP tools change issue state with the same rules. The REST API refuses an assignee who is not a member of the organization with `422`. (#29, #33, #35)
- **Bulk actions.** A bulk change takes 1 to 100 issues in one transaction. If one change fails, no issue changes. The bulk action ignores the ids of another project. (#33)
- **Resolve in the next release.** The database reads the last release of the issue at the time of the change. (#29)
- **Times.** Each time in the REST API and in MCP is UTC and ends in `Z`. (#42)
- **Alert email.** The alert email is plain text with no Markdown backslashes. (#12, #30)
- **Bad issue filter.** A filter value in the issue list URL that is not valid opens the default list with a notice. The notice names the filter. (#76)

### Fixed

**Ingest**

- An empty or broken envelope gets `400`. The cause is in `detail` and in `X-Sentry-Error`. Before, it got `200` and the ingest dropped the event. (#71)
- An envelope with a header and no items also gets `400`. Relay answers `200` for this envelope. The official SDKs do not send it. (#71)
- The `403` for a key that is not valid names the fix: copy the current DSN from the Keys page of the project. The text is the same for each cause, so it does not tell if a key or a project exists. (#71)
- The Rollbar `429` headers agree. `retry-after`, `x-rate-limit-remaining-seconds` and `x-rate-limit-reset` give the same wait. (#71)
- `/healthz` counts each dropped event under its reason in `events_dropped_total`. An event that the worker cannot encode counts under `invalid`. (#77)
- If a spool record does not serialize, the request gets `503`. Before, the handler stopped with a panic. (#77)
- A regression no longer overwrites a status that a user changed during a batch. The ingest reopens an issue only if its status is still `resolved`. The event still counts. (T-090, #59)
- During an upgrade, the ingest waits for the database schema. Before, it stopped and started again in a loop. (#34)

**App and image**

- `docker stop` takes about 1 s. Before, it took about 11 s. (#11, #34)
- The environment and release filters include the events from before the upgrade. (#52)
- Issue text search no longer fails on Postgres with PHP 8.3 (`SQLSTATE[HY093]`). (#52)
- A relative `RUSTYBAR_SPOOL_DIR` starts at the project folder. Before, web requests under `php artisan serve` read it from `public/`. (#32)

### Performance

The numbers come from Postgres 17 unless the item names SQLite.

- **Environment and release filters.** The filters read two small pair tables, not `events`. With 200,000 issues and 1M events, a SQLite page for a common environment takes 0.3 ms (before: 260 ms). A Postgres count for a common value takes 40 to 90 ms (before: 150 to 370 ms). (#43, #52)
- **Known limit on SQLite.** A page for a rare environment takes 50 to 70 ms (before: 0.3 ms). The issue count sets this limit. (#52)
- **Issue list.** With 1M issues, one page of rows takes 2 ms. The total is cached for 30 s for each filter set. A resolve or a mute changes the total at once. A new issue from the ingest can take up to 30 s to show in the total. (#58)
- **Tag search.** With 1M issues and 10M tag rows, the first page takes 0.4 to 0.5 ms for one tag and 20 ms for 3 tags. (#61)
- **Known limit for tag search.** A tag that only issues of another status have takes about 540 ms at 800,000 unresolved issues. (#61)
- **Fresh-issues count.** With 1M issues, the count takes 0.07 to 6.8 ms on a warm cache. (#70)
- **MCP `list-events`.** The page query reads named columns only, never `payload`. A call runs a fixed number of queries. New events between pages give no duplicate and no gap. (#53)

## [0.1.1] - 2026-12-12

### Fixed

- **Ingest stall.** One event that the database refused (for example a NUL character on Postgres) stopped the worker, and the spool filled. Now the worker drops an event that the database refuses and writes the next events. It never drops an event when the database does not answer. The ingest also removes the NUL character from the event strings. `/healthz` reports the dropped events of each reason in `events_dropped_total`.
- **Dead-letter folder.** The worker tries an event with an unknown database error 5 times. Then it moves the event to `dead-letter/` in the spool folder (limit 64 MiB, the oldest files go first).
- **Spool size.** `rustybar:doctor`, `/up` and `get-ingest-health` count only the spool segment files, as the ingest does. Before, they also counted the cursor file and the other files in the spool folder.

### Security

- **No secrets in the access log.** The NGINX access log no longer keeps the setup token, the one-time login link or an invitation token. The request line and the `Referer` show `/setup`, `/login/link/<user>/[redacted]` and `/invitations/[redacted]`. (#16)

### Upgrade

- Pull the new image and start it with the same `/data` volume. No settings change.
- The `/healthz` key `ingest.events_dropped_total` is new. Its reasons are `damaged`, `no_project`, `invalid`, `too_large`, `db_refused`, `db_unknown` and `duplicate`.

## [0.1.0] - 2026-12-11

The first public release. rustybar is a self-hosted error tracker. The official Sentry and Rollbar SDKs send errors to it with no code change.

### Added

- **Ingest in Rust.** The Sentry envelope and store APIs (`/api/<project>/envelope/`, `/api/<project>/store/`) and the Rollbar item API (`/api/1/item/`). The ingest accepts the 3 Sentry auth sources, the `gzip`, `deflate`, `br` and `zstd` encodings, and the browser content types with CORS. It writes each event to a disk spool before it answers, so a restart loses no event.
- **Grouping.** The SDK fingerprint with `{{ default }}`, then the exception type and the in-app frames, then the normalized message. The same error with a different line number stays in one issue.
- **PII scrubbing.** Passwords, tokens, secrets, cookies, the `Authorization` header and card numbers become `[Filtered]` before the event is stored. The scrubber also reads the query of the request URL and of the breadcrumb URLs, form bodies sent as text, and the key words of each project.
- **Rate limits.** A default of 1,000 events each minute for each project, a limit for each key, and a `429` with `Retry-After` and `X-Sentry-Rate-Limits` or the `X-Rate-Limit-*` headers.
- **Dashboard.** Projects, keys (the DSN and the Rollbar tokens), the issue list with filters, search and sparklines, and the issue page with the exception chain, the source context, the breadcrumbs, the tags, the request, the contexts and a panel for the Laravel context of sentry-laravel.
- **Issue workflow.** Resolve, resolve in the next release, mute until a time, unresolve, assign and comment. A new event for a resolved issue makes a regression.
- **Alerts.** Rules for a new issue, a regression and an event threshold. Channels for email, Slack, Discord and a signed webhook.
- **Teams.** Members with the owner, admin and member roles, and invitations by a one-time link. Public sign-up is off.
- **REST API** at `/api/v1` with scoped tokens, and the OpenAPI document in `docs/api/openapi.yaml`.
- **Agent tools.** `rustybar:` commands with `--json` (`install`, `status`, `doctor`, `token:*`, `mcp:connect`, `project:*`, `user:*`). The product MCP server at `/mcp`, with tools that read issues and give the in-app code locations first. The instance-admin MCP server `rustybar-admin` over stdio.
- **One-minute install.** One Docker image with one `/data` volume and no required settings. SQLite is the default. Postgres 17 is the `postgres` profile of `docker-compose.yml`. Set `APP_DOMAIN` for automatic HTTPS from the built-in Caddy server. `install.sh` installs the container on a server.
- **SDK compat suite** in `compat/`. It runs 59 targets with the official Sentry and Rollbar SDKs for PHP, Laravel, Node, Python and the browser in CI on each pull request and each week.

### Security

- The ingest checks the key before it decompresses a body. Envelopes are limited to 20 MiB and 100 items.
- Webhook, Slack and Discord URLs cannot point to loopback, link-local, private or metadata addresses. Set `RUSTYBAR_ALLOW_PRIVATE_WEBHOOKS=true` for a private network.
- The app trusts only the built-in proxy and the host of `APP_URL`. Set `TRUSTED_PROXIES` and `TRUSTED_HOSTS` for other proxies and hosts.
- The pages send a content security policy and the standard security headers.

### Known limits

- Source maps, cron monitors, user feedback, tracing, logs and session replay are not in this release. The ingest accepts attachments and drops them.
- Some Rollbar SDKs do not wait for `Retry-After` after a `429` (#18).
- The open items for v0.2 have the `v0.2` label.

[Unreleased]: https://github.com/amedina068/mothtrap/compare/v0.16.1...HEAD
[0.16.1]: https://github.com/amedina068/mothtrap/compare/v0.16.0...v0.16.1
[0.16.0]: https://github.com/amedina068/mothtrap/compare/v0.15.2...v0.16.0
[0.15.2]: https://github.com/amedina068/mothtrap/compare/v0.15.1...v0.15.2
[0.15.1]: https://github.com/amedina068/mothtrap/compare/v0.15.0...v0.15.1
[0.15.0]: https://github.com/amedina068/mothtrap/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/amedina068/mothtrap/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/amedina068/mothtrap/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/amedina068/mothtrap/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/amedina068/mothtrap/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/amedina068/mothtrap/compare/v0.9.2...v0.10.0
[0.9.2]: https://github.com/amedina068/mothtrap/compare/v0.9.1...v0.9.2
[0.9.1]: https://github.com/amedina068/mothtrap/compare/v0.9.0...v0.9.1
[0.9.0]: https://github.com/amedina068/mothtrap/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/amedina068/mothtrap/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/amedina068/mothtrap/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/amedina068/mothtrap/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/amedina068/mothtrap/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/amedina068/rustybar/compare/v0.3.7...v0.4.0
[0.3.7]: https://github.com/amedina068/rustybar/compare/v0.3.6...v0.3.7
[0.3.6]: https://github.com/amedina068/rustybar/compare/v0.3.5...v0.3.6
[0.3.5]: https://github.com/amedina068/rustybar/compare/v0.3.4...v0.3.5
[0.3.4]: https://github.com/amedina068/rustybar/compare/v0.3.3...v0.3.4
[0.3.3]: https://github.com/amedina068/rustybar/compare/v0.3.2...v0.3.3
[0.3.2]: https://github.com/amedina068/rustybar/compare/v0.3.1...v0.3.2
[0.3.1]: https://github.com/amedina068/rustybar/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/amedina068/rustybar/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/amedina068/rustybar/compare/v0.1.1...v0.2.0
[0.1.1]: https://github.com/amedina068/rustybar/compare/v0.1.0...v0.1.1
[0.1.0]: https://github.com/amedina068/rustybar/releases/tag/v0.1.0
