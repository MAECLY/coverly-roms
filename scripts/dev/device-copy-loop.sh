#!/usr/bin/env bash
# Copies to a device on a real FAT32 and a real exFAT, on Linux: image files
# on loop devices, that can be pulled out and made to give errors.
#
#   sudo CI=true scripts/dev/device-copy-loop.sh check
#
# Only for the runner of CI: it stops if CI is not set. It touches only the
# devices it made, and frees them also when it fails.
set -euo pipefail

if [[ -z "${CI:-}" ]]; then
  echo "device-copy-loop: only for CI (CI is not set)" >&2
  exit 2
fi
if [[ "$(uname)" != Linux || "$(id -u)" != 0 ]]; then
  echo "device-copy-loop: needs Linux and root" >&2
  exit 2
fi

# What the runner lacks, all at once: never skipped in silence.
missing=()
for tool in python3 mkfs.vfat mkfs.exfat losetup mount umount dmsetup blockdev; do
  command -v "$tool" >/dev/null || missing+=("$tool")
done
for fs in vfat exfat; do
  grep -qw "$fs" /proc/filesystems || modprobe "$fs" 2>/dev/null || missing+=("the module $fs")
done
[[ -e /dev/mapper/control ]] || modprobe dm-mod 2>/dev/null || missing+=("the module dm-mod")
if ((${#missing[@]})); then
  printf 'device-copy-loop: this runner lacks: %s\n' "${missing[@]}" >&2
  exit 1
fi

work="$(mktemp -d "${RUNNER_TEMP:-/tmp}/coverly-cards.XXXXXX")"
cleanup() {
  local at name loop
  for at in "$work"/*/; do
    if mountpoint -q "$at"; then umount -l "$at" || true; fi
  done
  for name in "$work"/*.dm; do
    [[ -e "$name" ]] || continue
    dmsetup remove --force --retry "$(basename "$name" .dm)" || true
  done
  for loop in "$work"/*.loop; do
    [[ -e "$loop" ]] || continue
    losetup -d "$(cat "$loop")" || true
  done
  rm -rf --one-file-system "$work"
}
trap cleanup EXIT

# A disk with that file system, through a device whose table can change.
probe() {
  local fs="$1" name="coverly-$$-$1" loop sectors
  truncate -s 64M "$work/$fs.img"
  case "$fs" in
    vfat) mkfs.vfat -F 32 "$work/$fs.img" >/dev/null ;;
    exfat) mkfs.exfat "$work/$fs.img" >/dev/null ;;
  esac
  loop="$(losetup --find --show "$work/$fs.img")"
  echo "$loop" >"$work/$fs.loop"
  sectors="$(blockdev --getsz "$loop")"
  touch "$work/$name.dm"
  dmsetup create "$name" --table "0 $sectors linear $loop 0"
  mkdir "$work/$fs"
  mount -t "$fs" "/dev/mapper/$name" "$work/$fs"
  echo hello >"$work/$fs/hello"
  sync -f "$work/$fs"
  dmsetup suspend --noflush --nolockfs "$name"
  dmsetup reload "$name" --table "0 $sectors error"
  dmsetup resume "$name"
  # `sync FILE` does not tell the error with every coreutils.
  if python3 - "$work/$fs/more" 2>/dev/null <<'PY'; then
import os, sys
f = os.open(sys.argv[1], os.O_CREAT | os.O_EXCL | os.O_WRONLY)
os.write(f, b"more" * 100000)
os.fsync(f)
PY
    echo "device-copy-loop: $fs: a write on a dead disk did not fail" >&2
    dmsetup table "$name" >&2
    dmsetup info "$name" >&2
    dmesg | tail -20 >&2
    return 1
  fi
  echo "$fs: mounted, written and made to fail"
}

probe vfat
probe exfat
