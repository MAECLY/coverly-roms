#!/usr/bin/env bash
# Runs the copies to a device on each format of COVERLY_IMAGES_KINDS, one after
# another: one that fails does not stop the others, and the page of the run
# says how each one ended.
#
#   CI=true COVERLY_IMAGES_KINDS=ext4,xfs scripts/ci/disk-formats.sh FOLDER
#
# FOLDER has the test program `devices_images-*`, built before.
set -euo pipefail

if [[ -z "${CI:-}" ]]; then
  echo "disk-formats: only for CI (CI is not set)" >&2
  exit 2
fi
cd "$(dirname "$0")/../.."
program="$(realpath "${1:?the folder}"/devices_images-*)"
chmod +x "$program"

copies() {
  export COVERLY_IMAGES_KINDS="$1"
  case "$(uname)" in
    # It takes one minute. A disk that hangs must not hold the next formats.
    Linux)
      sudo CI=true RUNNER_TEMP="$RUNNER_TEMP" COVERLY_IMAGES_KINDS="$1" \
        timeout -k 10 600 scripts/dev/device-copy-loop.sh "$program"
      ;;
    # It has a limit of its own.
    Darwin) scripts/dev/card-file-dmg.sh --images "$program" ;;
    *) pwsh -NoProfile -File scripts/dev/device-copy-vhd.ps1 "$(cygpath -w "$program")" ;;
  esac
}

IFS=, read -r -a kinds <<<"${COVERLY_IMAGES_KINDS:?the formats}"
failed=()
for kind in "${kinds[@]}"; do
  echo "::group::$kind"
  began="$SECONDS"
  if copies "$kind"; then end=passed; else end=FAILED failed+=("$kind"); fi
  echo "::endgroup::"
  echo "$kind: $end in $((SECONDS - began)) s"
  echo "- ${RUNNER_OS:-$(uname)}, $kind: $end in $((SECONDS - began)) s" \
    >>"${GITHUB_STEP_SUMMARY:-/dev/null}"
done
for kind in ${failed[@]+"${failed[@]}"}; do
  echo "::error::Device copies failed on ${RUNNER_OS:-$(uname)}, $kind"
done
((${#failed[@]} == 0))
