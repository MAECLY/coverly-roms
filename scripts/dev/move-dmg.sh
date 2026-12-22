#!/usr/bin/env bash
# Move games between two disk images: a full disk, a copy that does not
# verify and a drive pulled halfway (src-tauri/tests/move_dmg.rs). macOS only.
#
#   scripts/dev/move-dmg.sh [TEST_NAME]
#
# The images are made under target/move-dmg/ and attached at
# /Volumes/CMv*; whatever a failed run leaves attached is detached.
set -euo pipefail

cd "$(dirname "$0")/../.."
if [[ "$(uname)" != Darwin ]]; then
  echo "move-dmg: needs hdiutil (macOS)" >&2
  exit 2
fi

cleanup() {
  for at in /Volumes/CMv*; do
    [[ -d "$at" ]] && hdiutil detach -quiet -force "$at" || true
  done
  rm -rf target/move-dmg
}
trap cleanup EXIT

cargo test -p coverly-roms --test move_dmg -- --ignored --nocapture --test-threads=1 "$@"
