#!/usr/bin/env bash
# cargo-nextest from its official release, checked against the SHA-256 written
# here. To update it: change the version and the three sums (the release page
# shows them), and `nextest-version` in .config/nextest.toml.
set -euo pipefail

version=0.9.155
case "$RUNNER_OS-$RUNNER_ARCH" in
  Linux-X64)
    target=x86_64-unknown-linux-gnu
    sum=57a03a92e0777006803c182d1008645f63970ee1a6ccba205f06ae9971d3ded3
    ;;
  Windows-X64)
    target=x86_64-pc-windows-msvc
    sum=b587e0589dc53fab9054eda963897cebc7f8a185732213a61c6e3cc0bd694328
    ;;
  macOS-*)
    target=universal-apple-darwin
    sum=af610191a52cf5a939385b49f5bdb2eea2800235a19ec71ea2a0e4e34fe0fec2
    ;;
  *)
    echo "::error::no cargo-nextest for $RUNNER_OS-$RUNNER_ARCH"
    exit 1
    ;;
esac

temp="$RUNNER_TEMP"
if [[ "$RUNNER_OS" == Windows ]]; then temp="$(cygpath -u "$temp")"; fi
file="$temp/cargo-nextest.tar.gz"
curl -fsSL --proto '=https' --retry 5 --retry-all-errors -o "$file" \
  "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$version/cargo-nextest-$version-$target.tar.gz"
if [[ "$RUNNER_OS" == macOS ]]; then
  shasum -a 256 -c - <<<"$sum  $file"
else
  sha256sum -c - <<<"$sum  $file"
fi
mkdir -p "$temp/cargo-nextest"
tar -xzf "$file" -C "$temp/cargo-nextest"
rm "$file"
if [[ "$RUNNER_OS" == Windows ]]; then
  cygpath -w "$temp/cargo-nextest" >>"$GITHUB_PATH"
else
  echo "$temp/cargo-nextest" >>"$GITHUB_PATH"
fi
