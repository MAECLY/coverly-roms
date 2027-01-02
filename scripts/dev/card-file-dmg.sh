#!/usr/bin/env bash
# Write and delete a card's own file on a real FAT32 and a real exFAT: with
# no room, locked, and pulled halfway (src-tauri/tests/card_file_dmg.rs); move
# pictures there and back (crates/coverly-core/tests/covers_dmg.rs); and copy
# games to them, go on and undo (crates/coverly-core/tests/devices_images.rs).
# macOS only.
#
#   scripts/dev/card-file-dmg.sh [TEST_NAME]
#   COVERLY_IMAGES_KINDS=apfs,hfs+ \
#     scripts/dev/card-file-dmg.sh --images TEST_PROGRAM [TEST_NAME]
#   scripts/dev/card-file-dmg.sh --card CARD_FILE_PROGRAM COVERS_PROGRAM
#
# The second one runs only devices_images.rs, built before. The formats: fat32,
# exfat, hfs+, apfs and apfs-cs (the one that tells capitals apart). macOS has
# nothing to make an NTFS with, and only reads them. The third one runs the
# other two, built before. CI uses these two, and the first one does it all.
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

# Makes an empty image: `make_image IMAGE OPTIONS`. To write its partitions
# hdiutil attaches it for a moment, and at times the system is looking at the
# new disk when it wants to let it go: "Resource busy". Only that, and only
# here, where nobody has used the disk yet, is tried again. (On a Mac in another
# language the message is another one, and it fails at once.)
make_image() {
  local img="$1" wait said code
  shift
  for wait in 1 2 4 8 0; do
    rm -f "${img:?}"
    code=0
    said="$(trap - ERR; hdiutil create -type SPARSE "$@" "$img" 2>&1)" || code=$?
    if ((code == 0)); then return; fi
    if ((wait == 0)) || [[ "$said" != *"Resource busy"* ]]; then break; fi
    # The test keeps what is said here: cleanup shows this file at the end.
    echo "hdiutil create ${img##*/}: Resource busy, again in $wait s" |
      tee -a "${COVERLY_IMAGES_DIR:?}/retries" >&2
    sleep "$wait"
  done
  echo "$said" >&2
  return "$code"
}

# What devices_images.rs asks for, on one of our images.
disk() {
  local do="$1" name="${2:?a name}" work="${COVERLY_IMAGES_DIR:?}" whole part type
  local img="${work:?}/${name:?}.sparseimage"
  case "$do" in
    new)
      case "$3" in
        fat32 | exfat) ;;
        hfs+) type='HFS+J' ;;
        apfs) type=APFS ;;
        apfs-cs) type='Case-sensitive APFS' ;;
        *)
          echo "card-file-dmg: macOS cannot make a disk of the format $3" >&2
          return 2
          ;;
      esac
      if [[ -n "${type:-}" ]]; then
        make_image "$img" -fs "$type" -volname CARDMAC -size "$4m"
        return
      fi
      type=Windows_NTFS
      if [[ "$3" == fat32 ]]; then type=Windows_FAT_32; fi
      make_image "$img" -layout MBRSPUD -partitionType "$type" -size "$4m"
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
  # The test shows what is said here only if the step fails.
  set -E
  trap 'echo "card-file-dmg: $* failed at line $LINENO with $?: $BASH_COMMAND" >&2' ERR
  disk "$@"
  exit
fi

own="$PWD/target/card-file-dmg"
stuck="$PWD/target/card-file-dmg.stuck"
export COVERLY_STUCK_FILE="$stuck"

# Runs it for at most so many seconds: a disk that does not answer may hold
# even `hdiutil` for ever.
within() {
  perl -e 'alarm shift; exec @ARGV or die' "$@"
}

# Where each thread of the test waits, and of who should answer it.
tell_stuck() {
  local pid="$1" each who
  echo "== what has to do with disks"
  # shellcheck disable=SC2009 # The state of each one is wanted too.
  who="$(ps -axo pid=,ppid=,state=,etime=,comm= |
    grep -iE 'card_file|covers_dmg|devices_images|hdiutil|diskimage|diskarb|fskit|exfat|msdos|newfs')" || true
  echo "$who"
  within 10 /sbin/mount | grep -F "$own" || true
  for each in "$pid" $(awk '$5 ~ /hdiutil|diskimage|diskarb|fskit|exfat|msdos/ { print $1 }' <<<"$who"); do
    echo "== sample of $each"
    within 30 sample "$each" 2 -mayDie 2>/dev/null | sed -n '/^Call graph/,/^Total number/p' |
      head -n 120 || true
    if [[ -n "${CI:-}" && "$each" != "$pid" ]]; then
      within 30 sudo -n sample "$each" 2 -mayDie 2>/dev/null |
        sed -n '/^Call graph/,/^Total number/p' | head -n 120 || true
    fi
  done
  # The system's side of each call.
  if [[ -n "${CI:-}" ]]; then
    echo "== spindump"
    within 60 sudo -n spindump "$pid" 2 -stdout 2>/dev/null | head -n 400 || true
  fi
}

# Runs tests for at most `$1` seconds. One that is stuck in a call of the
# system may not even end when it is killed, so nobody waits for it.
guarded() {
  local most="$1" began="$SECONDS" run pid
  shift
  rm -f "$stuck"
  "$@" &
  run=$!
  while kill -0 "$run" 2>/dev/null; do
    if [[ -s "$stuck" ]] || ((SECONDS - began > most)); then
      # A program that was started as it is has no child: then it is the one.
      pid="$(cat "$stuck" 2>/dev/null || pgrep -P "$run" | head -n 1 || true)"
      pid="${pid:-$run}"
      echo "card-file-dmg: stuck after $((SECONDS - began)) s (process $pid)" >&2
      tell_stuck "$pid" >&2
      kill -9 "$pid" "$run" 2>/dev/null || true
      sleep 2
      if kill -0 "$pid" 2>/dev/null; then
        echo "card-file-dmg: process $pid does not end when it is killed" >&2
      fi
      rm -f "$stuck"
      return 1
    fi
    sleep 1
  done
  wait "$run"
}

cleanup() {
  local at
  # The images that were not made at the first try. In CI, on the run's page.
  if [[ -s "$own/images/retries" ]]; then
    sed "s/^/${CI:+::notice::}card-file-dmg: /" "$own/images/retries"
  fi
  for at in "$own"/images/*.disk; do
    [[ -e "$at" ]] || continue
    within 30 hdiutil detach -quiet -force "$(cat "$at")" || true
  done
  for at in target/card-file-dmg/*/; do
    [[ -d "$at" ]] || continue
    # Only one that is a disk of its own, not a folder that stayed.
    if [[ "$(within 10 stat -f %d "$at")" != "$(stat -f %d target/card-file-dmg)" ]]; then
      within 30 hdiutil detach -quiet -force "${at%/}" || true
    fi
  done
  # Never through a disk that would still be attached.
  rm -f target/card-file-dmg/*.dmg
  rm -f target/card-file-dmg/images/*.sparseimage target/card-file-dmg/images/*.disk
  rm -f target/card-file-dmg/images/retries
  rmdir target/card-file-dmg/*/ target/card-file-dmg 2>/dev/null || true
}
trap cleanup EXIT

mkdir -p "$own/images" "$own/tmp"
if [[ "${1:-}" == --card ]]; then
  card="$(realpath "${2:?the program of card_file_dmg}")"
  covers="$(realpath "${3:?the program of covers_dmg}")"
  guarded 600 "$card" --ignored --nocapture --test-threads=1
  guarded 600 "$covers" --ignored --nocapture --test-threads=1
  exit
fi
if [[ "${1:-}" == --images ]]; then
  program="$(realpath "${2:?the test program}")"
  shift 2
  export COVERLY_IMAGES_DIR="$own/images" COVERLY_IMAGES_TOOL="$PWD/scripts/dev/card-file-dmg.sh"
  TMPDIR="$own/tmp" guarded 1200 "$program" --ignored --nocapture --test-threads=1 "$@"
  exit
fi

# Building has no limit.
tests=(-p coverly-roms --test card_file_dmg)
cargo test "${tests[@]}" --no-run
guarded 600 cargo test "${tests[@]}" -- --ignored --nocapture --test-threads=1 "$@"
tests=(-p coverly-core --features test-util --test covers_dmg)
cargo test "${tests[@]}" --no-run
guarded 600 cargo test "${tests[@]}" -- --ignored --nocapture --test-threads=1 "$@"

export COVERLY_IMAGES_DIR="$own/images" COVERLY_IMAGES_TOOL="$PWD/scripts/dev/card-file-dmg.sh"
# The one of 4 GB is slow without optimized checksums.
tests=(--config 'profile.test.package."*".opt-level=3'
  -p coverly-core --features test-util --test devices_images)
cargo test "${tests[@]}" --no-run
TMPDIR="$own/tmp" guarded 1200 cargo test "${tests[@]}" -- \
  --ignored --nocapture --test-threads=1 "$@"
