#!/usr/bin/env bash
# Runs the SDK compat suite. Read compat/README.md for the options.
#
#   compat/run.sh                      all cases, against mothtrap-compat:local
#   compat/run.sh --build              build the Mothtrap image from this repo first
#   compat/run.sh php-sentry browser/sentry-vue
#   compat/run.sh --list
#
# The script needs Docker and Python 3.11 or later. It installs nothing on the
# host. First it runs the unit tests of the harness. Then it runs the cases.
set -euo pipefail

compat_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
cd "$compat_dir"

if ! command -v python3 >/dev/null 2>&1; then
    echo "The compat suite needs python3 (3.11 or later)." >&2
    exit 2
fi

if [ "${COMPAT_SKIP_UNIT:-0}" != "1" ]; then
    python3 -m unittest discover -s harness/tests -t . -q
fi

exec python3 -m harness.compat "$@"
