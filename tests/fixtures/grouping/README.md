# Grouping fixtures

These events are what the published SDKs sent to a local server on 2026-12-24: PHP 0.8.0, Laravel 0.7.0, JavaScript 0.6.0 and Python 0.3.0. The tests of the grouping read them.

- `node.jsonl`, `browser.jsonl`, `laravel.jsonl`, `php.jsonl` and `python.jsonl` have one event on each line.
- `builds.jsonl` has the errors of apps that a compiler or a bundler built, sent by the JavaScript SDK.
- `case` is the name of the test case. `cause` is the name of the cause. In one case, the events with one cause must be one issue, and the events with two causes must be two issues.
- `sdk` and `data` are the values of the batch. The files have no breadcrumbs, no contexts and no source lines of libraries, because the grouping does not read them.
- `maps/` has the source maps of `browser.jsonl` and `builds.jsonl`. The file name is the release, `~`, and the name of the map.
- `pinned.jsonl` has its own events, each with its hashes of version 1 and version 2. `maps` is true when the event runs with the source maps. `main` gave the hashes of version 1 at 620b7c35, before the server had version 2. The last lines are the events of `builds.jsonl` and events that a person wrote for the message rules, for example a ULID, an HTTP status, a port and an SQL query. They are newer than 620b7c35. The same code of version 1 gave their hashes. The last 25 lines are synthetic events with a script or a page at a URL. The tag v0.13.0 gave the hashes of version 1 and version 2 of the first 24. The last line is the first event of an inline script with no column. It has the same hashes of version 1 and version 2, because they do not read the column. Only the events of an inline script have `version_3`. Do not change a line: the issues of the projects have these hashes. A new version of the rules adds a new field.
- `pinned-rust-go.jsonl` has synthetic events of Rust and Go with their hashes. The SDKs of these platforms did not exist when a person wrote them. The first code with rules for these platforms gave the hashes. Do not change a line after the first release of these SDKs.
- `scrubbed.jsonl` has a text for each PII rule that changed after v0.10.0. `rules` is the PII rules of the project. The code of the tag v0.10.0 gave the hashes. Do not change a line.

The apps ran at the neutral paths `/srv/shop`, `/srv/shop/releases/1` and `/srv/shop/releases/2`. The folder of the Python libraries is `/srv/venv` in the file.
