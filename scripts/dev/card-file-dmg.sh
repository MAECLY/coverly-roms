#!/usr/bin/env bash
# Write and delete a card's own file on a real FAT32 and a real exFAT: with
# no room, locked, and pulled halfway (src-tauri/tests/card_file_dmg.rs); and
# move pictures there and back (crates/coverly-core/tests/covers_dmg.rs).
# macOS only.
#
#   scripts/dev/card-file-dmg.sh [TEST_NAME]
#
# The images are made and attached under target/card-file-dmg/, never in
# /Volumes; whatever a failed run leaves attached is detached.
set -euo pipefail

cd "$(dirname "$0")/../.."
if [[ "$(uname)" != Darwin ]]; then
  echo "card-file-dmg: needs hdiutil (macOS)" >&2
  exit 2
fi

cleanup() {
  for at in target/card-file-dmg/*/; do
    [[ -d "$at" ]] || continue
    # Only one that is a disk of its own, not a folder that stayed.
    if [[ "$(stat -f %d "$at")" != "$(stat -f %d target/card-file-dmg)" ]]; then
      hdiutil detach -quiet -force "${at%/}" || true
    fi
  done
  # Never through a disk that would still be attached.
  rm -f target/card-file-dmg/*.dmg
  rmdir target/card-file-dmg/*/ target/card-file-dmg 2>/dev/null || true
}
trap cleanup EXIT

cargo test -p coverly-roms --test card_file_dmg -- --ignored --nocapture --test-threads=1 "$@"
cargo test -p coverly-core --features test-util --test covers_dmg -- --ignored --nocapture --test-threads=1 "$@"
