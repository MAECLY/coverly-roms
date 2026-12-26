#!/usr/bin/env bash
# Write and delete a card's own file on a real FAT32 and a real exFAT: with
# no room, locked, and pulled halfway (src-tauri/tests/card_file_dmg.rs); move
# pictures there and back (crates/coverly-core/tests/covers_dmg.rs); and copy
# games to them, go on and undo (crates/coverly-core/tests/devices_images.rs).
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

# The system may be busy with a disk for a moment.
until_ok() {
  local n
  for ((n = 0; n < 60; n++)); do
    if "$@" >/dev/null 2>&1; then return; fi
    sleep 0.3
  done
  "$@"
}

is_mounted() { [[ "$(stat -f %d "$1")" != "$(stat -f %d "$(dirname "$1")")" ]]; }

# Says the whole disk that an image is attached as.
attach() {
  hdiutil attach -nobrowse "$@" | awk '/^\/dev\/disk/ && !n++ { print $1 }'
}

# What devices_images.rs asks for, on one of our images.
disk() {
  local do="$1" name="${2:?a name}" work="${COVERLY_IMAGES_DIR:?}" whole part type
  local img="${work:?}/${name:?}.sparseimage"
  case "$do" in
    new)
      rm -f "${work:?}/${name:?}.sparseimage"
      type=Windows_NTFS
      if [[ "$3" == fat32 ]]; then type=Windows_FAT_32; fi
      hdiutil create -quiet -type SPARSE -layout MBRSPUD -partitionType "$type" \
        -size "$4m" "$img"
      whole="$(attach -nomount "$img")"
      part="/dev/r${whole#/dev/}s1"
      if [[ "$3" == exfat ]]; then
        newfs_exfat -v CARDEXFAT "$part" >/dev/null
      elif (($4 < 1000)); then
        newfs_msdos -F 32 -c 1 -v CARDFAT "$part" >/dev/null
      else
        newfs_msdos -F 32 -v CARDFAT "$part" >/dev/null
      fi
      until_ok hdiutil detach "$whole"
      ;;
    put)
      if [[ "${4:-}" == ro ]]; then
        whole="$(attach -readonly -mountpoint "$3" "$img")"
      else
        whole="$(attach -mountpoint "$3" "$img")"
      fi
      echo "$whole" >"$work/$name.disk"
      until_ok is_mounted "$3"
      ;;
    pull)
      # The whole disk goes, as when a card is pulled.
      until_ok hdiutil detach -force "$(cat "$work/$name.disk")"
      rm "${work:?}/${name:?}.disk"
      ;;
    *)
      echo "card-file-dmg: what is $do?" >&2
      return 2
      ;;
  esac
}

if [[ -n "${COVERLY_IMAGES_DIR:-}" ]]; then
  disk "$@"
  exit
fi

own="$PWD/target/card-file-dmg"
cleanup() {
  local at
  for at in "$own"/images/*.disk; do
    [[ -e "$at" ]] || continue
    hdiutil detach -quiet -force "$(cat "$at")" || true
  done
  for at in target/card-file-dmg/*/; do
    [[ -d "$at" ]] || continue
    # Only one that is a disk of its own, not a folder that stayed.
    if [[ "$(stat -f %d "$at")" != "$(stat -f %d target/card-file-dmg)" ]]; then
      hdiutil detach -quiet -force "${at%/}" || true
    fi
  done
  # Never through a disk that would still be attached.
  rm -f target/card-file-dmg/*.dmg
  rm -f target/card-file-dmg/images/*.sparseimage target/card-file-dmg/images/*.disk
  rmdir target/card-file-dmg/*/ target/card-file-dmg 2>/dev/null || true
}
trap cleanup EXIT

cargo test -p coverly-roms --test card_file_dmg -- --ignored --nocapture --test-threads=1 "$@"
cargo test -p coverly-core --features test-util --test covers_dmg -- --ignored --nocapture --test-threads=1 "$@"

mkdir -p "$own/images" "$own/tmp"
export COVERLY_IMAGES_DIR="$own/images" COVERLY_IMAGES_TOOL="$PWD/scripts/dev/card-file-dmg.sh"
# The one of 4 GB is slow without optimized checksums.
TMPDIR="$own/tmp" cargo test --config 'profile.test.package."*".opt-level=3' \
  -p coverly-core --features test-util --test devices_images -- \
  --ignored --nocapture --test-threads=1 "$@"
