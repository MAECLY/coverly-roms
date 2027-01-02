#!/usr/bin/env bash
# Copies to a device on real disks of the formats of Linux: image files on
# loop devices, that can be pulled out and made to give errors
# (crates/coverly-core/tests/devices_images.rs).
#
#   sudo CI=true COVERLY_IMAGES_KINDS=ext4,xfs \
#     scripts/dev/device-copy-loop.sh TEST_PROGRAM [TEST_NAME]
#
# The formats: fat32, exfat, ext4, btrfs, xfs, f2fs, ntfs3 and ntfs-3g (the two
# that write on an NTFS). Without COVERLY_IMAGES_KINDS, fat32 and exfat.
# TEST_PROGRAM is built before, without sudo. Only for the runner of CI: it
# stops if CI is not set. It touches only the devices it made, and frees them
# also when it fails.
set -euo pipefail

if [[ -z "${CI:-}" ]]; then
  echo "device-copy-loop: only for CI (CI is not set)" >&2
  exit 2
fi
if [[ "$(uname)" != Linux || "$(id -u)" != 0 ]]; then
  echo "device-copy-loop: needs Linux and root" >&2
  exit 2
fi

# What the tests ask for, on one of our images. A disk is a loop device under
# one of dmsetup, whose table can change to give errors.
disk() {
  local do="$1" name="${2:?a name}" work="${COVERLY_IMAGES_DIR:?}" loop dev sectors count
  local kind type options tries
  local img="${work:?}/${name:?}.img"
  case "$do" in
    new)
      rm -f "${work:?}/${name:?}.img"
      truncate -s "$4M" "$img"
      case "$3" in
        # As many clusters as FAT32 needs, on a card so small.
        fat32) if (($4 < 1000)); then
          mkfs.vfat -F 32 -s 1 "$img"
        else
          mkfs.vfat -F 32 "$img"
        fi ;;
        exfat) mkfs.exfat "$img" ;;
        # All of its room is for anyone, as in a card.
        ext4) mkfs.ext4 -q -F -m 0 "$img" ;;
        btrfs) mkfs.btrfs -q -f "$img" ;;
        xfs) mkfs.xfs -q -f "$img" ;;
        f2fs) mkfs.f2fs -q -f "$img" ;;
        ntfs3 | ntfs-3g) mkfs.ntfs -q -F -Q "$img" ;;
        *)
          echo "device-copy-loop: what format is $3?" >&2
          return 2
          ;;
      esac >/dev/null
      echo "$3" >"$work/$name.kind"
      ;;
    put)
      count=$(($(cat "$work/count" 2>/dev/null || echo 0) + 1))
      echo "$count" >"$work/count"
      dev="coverly-$COVERLY_IMAGES_RUN-$count"
      loop="$(losetup --find --show "$img")"
      echo "$loop" >"$work/$dev.loop"
      sectors="$(blockdev --getsz "$loop")"
      echo "$dev" >"$work/$name.dev"
      echo "$3" >"$work/$name.at"
      dmsetup create "$dev" --table "0 $sectors linear $loop 0"
      kind="$(cat "$work/$name.kind")"
      type="$kind"
      options="${4:-rw}"
      case "$kind" in
        fat32) type=vfat ;;
        # The one that was pulled may still be there for a moment, with the
        # same number.
        xfs) options+=,nouuid ;;
        btrfs) btrfs device scan --forget || true ;;
        # It was pulled out while it was written, and is marked for that.
        ntfs3) options+=,force ;;
      esac
      # Nothing is repaired here (fsck.vfat -a, ntfsfix): a disk that needs it
      # fails its test, and is not hidden.
      for ((tries = 0; ; tries++)); do
        if mount -t "$type" -o "$options" "/dev/mapper/$dev" "$3" 2>"$work/mount.err"; then break; fi
        if ((tries == 20)); then
          cat "$work/mount.err" >&2
          dmesg | tail -20 >&2 || true
          return 1
        fi
        sleep 0.5
      done
      if [[ "$kind" == xfs ]]; then
        # It waits for ever for a disk with errors, but not for one that left.
        echo 0 >"/sys/fs/xfs/$(basename "$(readlink -f "/dev/mapper/$dev")")/error/metadata/EIO/max_retries"
      fi
      ;;
    break)
      dev="$(cat "$work/$name.dev")"
      sectors="$(dmsetup table "$dev" | cut -d' ' -f2)"
      # What was not flushed is lost, as in a card that dies.
      dmsetup suspend --noflush --nolockfs "$dev"
      dmsetup reload "$dev" --table "0 $sectors error"
      dmsetup resume "$dev"
      ;;
    pull)
      dev="$(cat "$work/$name.dev")"
      if [[ "$(dmsetup table "$dev")" != *error* ]]; then disk break "$name"; fi
      umount -l "$(cat "$work/$name.at")"
      # Coverly may have a folder of it open: they go when it lets go.
      dmsetup remove --deferred "$dev"
      losetup -d "$(cat "$work/$dev.loop")"
      rm "${work:?}/${name:?}.dev" "${work:?}/${name:?}.at" "${work:?}/${dev:?}.loop"
      ;;
    *)
      echo "device-copy-loop: what is $do?" >&2
      return 2
      ;;
  esac
}

if [[ -n "${COVERLY_IMAGES_DIR:-}" ]]; then
  disk "$@"
  exit
fi

program="$(realpath "${1:?the test program}")"
shift

# What the runner lacks, all at once: never skipped in silence.
missing=()
tools=(losetup mount umount dmsetup blockdev)
modules=()
IFS=, read -r -a kinds <<<"${COVERLY_IMAGES_KINDS:-fat32,exfat}"
for kind in "${kinds[@]}"; do
  case "$kind" in
    fat32) tools+=(mkfs.vfat) modules+=(vfat) ;;
    exfat) tools+=(mkfs.exfat) modules+=(exfat) ;;
    ext4 | xfs | f2fs) tools+=("mkfs.$kind") modules+=("$kind") ;;
    btrfs) tools+=(mkfs.btrfs btrfs) modules+=(btrfs) ;;
    ntfs3) tools+=(mkfs.ntfs) modules+=(ntfs3) ;;
    ntfs-3g) tools+=(mkfs.ntfs mount.ntfs-3g) modules+=(fuse) ;;
    *) missing+=("the format $kind") ;;
  esac
done
for tool in "${tools[@]}"; do
  command -v "$tool" >/dev/null || missing+=("$tool")
done
for fs in "${modules[@]}"; do
  grep -qw "$fs" /proc/filesystems || modprobe "$fs" 2>/dev/null || missing+=("the module $fs")
done
[[ -e /dev/mapper/control ]] || modprobe dm-mod 2>/dev/null || missing+=("the module dm-mod")
if ((${#missing[@]})); then
  printf 'device-copy-loop: this runner lacks: %s\n' "${missing[@]}" >&2
  exit 1
fi

work="$(mktemp -d "${RUNNER_TEMP:-/tmp}/coverly-cards.XXXXXX")"
work="$(realpath "${work:?}")"
# A test looks at it as a user who is not root.
chmod 711 "$work"
cleanup() {
  local at dev loop
  # The mounts under our folder, the last one first.
  cut -d' ' -f2 /proc/mounts | { grep -F "${work:?}/" || true; } | tac | while read -r at; do
    umount -l "$at" || true
  done
  for dev in /dev/mapper/"coverly-$$-"*; do
    [[ -e "$dev" ]] || continue
    dmsetup remove --force --retry "$(basename "$dev")" || true
  done
  for loop in "$work"/images/*.loop; do
    [[ -e "$loop" ]] || continue
    losetup -d "$(cat "$loop")" || true
  done
  rm -rf --one-file-system "${work:?}/images" "${work:?}/tmp"
  rmdir "${work:?}" || true
}
trap cleanup EXIT

mkdir "$work/tmp" "$work/images"
chmod 711 "$work/tmp"
export TMPDIR="$work/tmp" COVERLY_IMAGES_DIR="$work/images" COVERLY_IMAGES_RUN="$$"
COVERLY_IMAGES_TOOL="$(realpath "$0")"
export COVERLY_IMAGES_TOOL
if ! RUST_BACKTRACE=1 "$program" --ignored --nocapture --test-threads=1 "$@"; then
  echo "device-copy-loop: what the kernel said of the disks:" >&2
  dmesg | grep -iE "fat|ext4|btrfs|xfs|f2fs|ntfs|dm-|loop|I/O error|buffer" | tail -60 >&2 || true
  exit 1
fi

# Every disk was let go.
if left="$(dmsetup ls | grep -F "coverly-$$-")"; then
  echo "device-copy-loop: a disk is still in use: $left" >&2
  exit 1
fi
