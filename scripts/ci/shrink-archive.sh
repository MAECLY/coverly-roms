#!/usr/bin/env bash
# Makes the archive of cargo-nextest smaller before it is handed over: half a
# gigabyte of it is only for the linker (.lib, .rlib), and the programs look
# like each other, which a window of 128 MB sees. nextest reads the result as
# any other (27 is the largest window that needs no option to read).
#
#   scripts/ci/shrink-archive.sh FROM.tar.zst TO.tar.zst
#
# 2027-01-02: from 1518 MB to 700 MB.
set -euo pipefail

from="${1:?the archive}"
to="${2:?the new one}"

# The one of Windows is bsdtar too, but Git for Windows puts its own before.
tar=bsdtar
if [[ "${RUNNER_OS:-}" == Windows ]]; then tar=/c/Windows/System32/tar.exe; fi

zstd -q -dc "$from" |
  "$tar" -cf - --exclude '*.lib' --exclude '*.rlib' @- |
  zstd -q -T0 -12 --long=27 -o "$to"
ls -l "$from" "$to"
