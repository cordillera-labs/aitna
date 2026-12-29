#!/usr/bin/env bash
# Install a headless `blender` command from PyPI and the Ubuntu archive.
#
#   bash tools/blender/install.sh        # as root; about 1 minute, about 1 GB
#
# For a container that cannot reach download.blender.org. The `bpy` wheel is
# Blender itself as a Python module. Mesa's software drivers let EEVEE and
# Workbench render with no GPU. The `bpy` version is the one that baked the
# goldens; the wheel needs Python 3.13.
set -euo pipefail
VERSION=5.2.2
PREFIX=/opt/aitna-blender
BIN=/usr/local/bin/blender
HERE="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"

if command -v blender >/dev/null && ! grep -qs aitna-blender "$(command -v blender)"; then
  echo "a blender command exists already: $(command -v blender)"; exit 0
fi
apt-get update -qq
DEBIAN_FRONTEND=noninteractive apt-get install -y -qq --no-install-recommends \
  libegl1 libegl-mesa0 libgl1-mesa-dri >/dev/null
python3.13 -m venv "$PREFIX"
"$PREFIX/bin/pip" install -q --disable-pip-version-check "bpy==$VERSION"
cp "$HERE/blender_shim.py" "$PREFIX/blender_shim.py"
printf '#!/bin/sh\nexec %s/bin/python %s/blender_shim.py "$@"\n' "$PREFIX" "$PREFIX" > "$BIN"
chmod +x "$BIN"
blender --version
