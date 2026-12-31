#!/usr/bin/env bash
# Install the pinned cargo-nextest: a static binary, so it runs in each image of CI.
set -euo pipefail
VERSION=0.9.155
SHA256=1fa5aff4abf87311a070010485aed1d71758181e6d520b9077558b0b2474ea64
dir=$(mktemp -d)
curl -sSfL -o "$dir/nextest.tar.gz" \
  "https://github.com/nextest-rs/nextest/releases/download/cargo-nextest-$VERSION/cargo-nextest-$VERSION-x86_64-unknown-linux-musl.tar.gz"
echo "$SHA256  $dir/nextest.tar.gz" | sha256sum -c -
mkdir -p "${CARGO_HOME:-$HOME/.cargo}/bin"
tar -xzf "$dir/nextest.tar.gz" -C "${CARGO_HOME:-$HOME/.cargo}/bin"
cargo nextest --version | head -1
