#!/bin/bash
# Install a kappy wheel into a new virtual environment and test it
# (Phase 14 of docs/rust-rewrite/PLAN.md; docs/rust-rewrite/TESTING.md §9).
#
#   dev/kappy/test-wheel.sh WHEEL VENV [DATA]
#
# WHEEL  a wheel of dev/kappy/build-wheel.sh
# VENV   directory for the new virtual environment (must not exist)
# DATA   a directory with examples/, tests/kappy/ and
#        tests/integration/compiler/file_order/ (tests/kappy finds its models
#        through KASIM_DIR); default: this repository
#
# PYTHON (default python3, or python) creates the environment; pip installs
# the wheel and pytest into it. dev/kappy/check_wheel.py then checks, for a
# platform wheel with KappaSwitchman, that kappy picks its bundled kappy/bin
# first (before KASIM_DIR and PATH), that the bundled binaries are
# executable, that the switchman runs its agents from there (Linux:
# /proc), and that kappa_bin_path and KAPPY_DIR still select another bin
# directory; then tests/kappy (test_std.py and test_snapshots.py) runs with
# pytest. For a wheel without KappaSwitchman (pure, or Windows) only the
# Python part runs (test_snapshots.py) and KappaStd() must raise KappaError.
# Exit status 0 when everything passed.
set -euo pipefail
[ $# -ge 2 ] || { sed -n '2,/^set -euo/p' "$0" | sed '$d; s/^# \{0,1\}//' >&2; exit 2; }
WHEEL=$(cd "$(dirname "$1")" && pwd)/$(basename "$1")
VENV=$2
ROOT=$(cd "$(dirname "$0")/../.." && pwd)
DATA=$(cd "${3:-$ROOT}" && pwd)
if [ -z "${PYTHON:-}" ]; then
  if command -v python3 > /dev/null; then PYTHON=python3; else PYTHON=python; fi
fi
[ ! -e "$VENV" ] || { echo "test-wheel.sh: $VENV exists" >&2; exit 2; }
"$PYTHON" -m venv "$VENV"
VENV=$(cd "$VENV" && pwd)
if [ -x "$VENV/bin/python" ]; then VPY=$VENV/bin/python; else VPY=$VENV/Scripts/python.exe; fi
"$VPY" -m pip install -q --upgrade pip
"$VPY" -m pip install -q "$WHEEL" pytest
"$VPY" -m pip list 2>/dev/null | grep -iE '^(kappy|pytest) '

if command -v cygpath > /dev/null; then DATA=$(cygpath -m "$DATA"); fi
export KASIM_DIR=$DATA
unset KAPPY_DIR
WORK=$(mktemp -d "${TMPDIR:-/tmp}/kappy-test-XXXXXX")
trap 'rm -r "$WORK"' EXIT
cd "$WORK"   # not the repository root: its kappy/ sources must not be imported

"$VPY" -I -B "$ROOT/dev/kappy/check_wheel.py" "$WORK" | tee "$WORK/check.txt"
MODE=$(tail -1 "$WORK/check.txt")
case $MODE in
  full) TESTS="test_std.py test_snapshots.py" ;;
  pure) TESTS="test_snapshots.py" ;;
  *) echo "test-wheel.sh: check_wheel.py failed" >&2; exit 1 ;;
esac
# tests/kappy imports its util.py from its own directory; -p no:cacheprovider
# and -B: nothing written into DATA. _KappaClientTest is the abstract base
# of StdClientTest (no getRuntime): nose skipped it, pytest must be told.
cd "$DATA/tests/kappy"
# shellcheck disable=SC2086
"$VPY" -B -m pytest -p no:cacheprovider -v -k "not _KappaClientTest" $TESTS
echo "test-wheel.sh: $(basename "$WHEEL") $MODE OK"
