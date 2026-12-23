#!/bin/bash
# Tests of scripts/dev/analyze-card.sh.
#
#   scripts/dev/analyze-card/tests/run.sh            rules and listing
#   scripts/dev/analyze-card/tests/run.sh --images   and the disk images (macOS)
set -euo pipefail

cd "$(dirname "$0")/.."
pattern='test_[rw]*.py'
[[ "${1:-}" != --images ]] || pattern='test_*.py'
exec /usr/bin/python3 -B -m unittest discover -v -s tests -t . -p "$pattern"
