#!/usr/bin/env bash
# Leaves in target/ only what other people's crates built, before it is saved
# in the cache. Our own crates and tests change with every commit, so the next
# run builds them again: they were most of the 3 GB of each system.
#
# Cargo keeps what it builds in target/debug/build/PACKAGE/HASH/.
set -euo pipefail

if [[ -z "${CI:-}" ]]; then
  echo "trim-target: only for CI (CI is not set)" >&2
  exit 2
fi
cd "$(dirname "$0")/../../target"

du -sh . | sed 's/^/before: /'
if [[ ! -d debug/build ]]; then
  echo "::error::target/debug/build is not there: Cargo has another layout"
  exit 1
fi
find . -mindepth 1 -maxdepth 1 ! -name debug ! -name CACHEDIR.TAG ! -name .rustc_info.json \
  -exec rm -rf {} +
find debug -mindepth 1 -maxdepth 1 ! -name build ! -name '.*' -exec rm -rf {} +
rm -rf debug/build/coverly-core debug/build/coverly-cli debug/build/coverly-roms
du -sh . | sed 's/^/after: /'
