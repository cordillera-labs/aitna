#!/usr/bin/env bash
# Install the pinned GIWRI release on Ubuntu 24.04 (its glibc is the oldest that the package takes).
set -euo pipefail
VERSION=0.2.1
SHA256=af6efc165854b67af1ff074b9be8f474bab011a5f34a1b50519ed5547a21c173
dir=$(mktemp -d)
curl -sSfL -o "$dir/giwri.deb" \
  "https://github.com/cordillera-labs/giwri/releases/download/v$VERSION/giwri_$VERSION-1_amd64.deb"
echo "$SHA256  $dir/giwri.deb" | sha256sum -c -
sudo apt-get install -y -qq "$dir/giwri.deb"
giwri --version
