# Grouping fixtures

These events are what the published SDKs sent to a local server on 2026-12-24: PHP 0.8.0, Laravel 0.7.0, JavaScript 0.6.0 and Python 0.3.0. The tests of the grouping read them.

- `node.jsonl`, `browser.jsonl`, `laravel.jsonl`, `php.jsonl` and `python.jsonl` have one event on each line.
- `case` is the name of the test case. `cause` is the name of the cause. In one case, the events with one cause must be one issue in version 2, and the events with two causes must be two issues.
- `sdk` and `data` are the values of the batch. The files have no breadcrumbs, no contexts and no source lines of libraries, because the grouping does not read them.
- `maps/` has the source maps of the three builds of `browser.jsonl`. The file name is the release, `~`, and the name of the map.
- `version-1.json` has the version 1 hashes that `main` gave at 620b7c35, before the server had version 2. Do not write this file again: the issues of the existing projects have these hashes.

The apps ran at the neutral paths `/srv/shop`, `/srv/shop/releases/1` and `/srv/shop/releases/2`. The folder of the Python libraries is `/srv/venv` in the file.
