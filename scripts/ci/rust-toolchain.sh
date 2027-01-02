#!/usr/bin/env bash
# The stable Rust of a runner, which already has rustup. Its version is an
# output: what another version built is no use in a cache.
#
#   scripts/ci/rust-toolchain.sh [COMPONENT,...]
set -euo pipefail

rustup toolchain install stable --profile minimal --no-self-update ${1:+--component "$1"}
rustup default stable
rustc --version
echo "version=$(rustc -vV | sed -n 's/^release: //p')" >>"$GITHUB_OUTPUT"
