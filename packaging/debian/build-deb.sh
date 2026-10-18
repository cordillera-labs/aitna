#!/usr/bin/env bash
# Package the native Rust Aitna CLI. Run from any directory after cargo build.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)"
binary="$root/rust/target/release/aitna"
test -x "$binary" || { echo "Build $binary first (cargo build --release -p aitna-cli)" >&2; exit 1; }
version="$(sed -n 's/^version = "\([^"]*\)"/\1/p' "$root/rust/aitna-cli/Cargo.toml" | head -1)"
test -n "$version" || { echo 'Missing CLI version in Cargo.toml' >&2; exit 1; }
short_sha="$(git -C "$root" rev-parse --short=8 HEAD)"
version="${version}+git${short_sha}"
arch="$(dpkg --print-architecture)"
case "$arch" in amd64|arm64) ;; *) echo "Unsupported Debian architecture: $arch" >&2; exit 1 ;; esac
stage="$(mktemp -d)"
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/DEBIAN" "$stage/usr/bin" "$stage/usr/share/doc/aitna" "$root/dist"
install -m 755 "$binary" "$stage/usr/bin/aitna"
install -m 644 "$root/LICENSE-MIT" "$root/LICENSE-APACHE" "$stage/usr/share/doc/aitna/"
cat > "$stage/DEBIAN/control" <<CONTROL
Package: aitna
Version: $version
Section: graphics
Priority: optional
Architecture: $arch
Maintainer: Cordillera Labs <alexf@cordilleralabs.ca>
Depends: libc6 (>= 2.35), libgcc-s1
Description: Typed declarative geometry language CLI
 Native Aitna checker, compiler, geometry realizer and glTF/GLB exporter.
 The command-line tool requires no Blender, Python, Node, or display server.
CONTROL
pkg="aitna_${version}_${arch}.deb"
dpkg-deb --build --root-owner-group "$stage" "$root/dist/$pkg"
(cd "$root/dist" && sha256sum "$pkg" > "$pkg.sha256")
cat > "$root/dist/release.env" <<RELEASE
AITNA_VERSION=$version
AITNA_PACKAGE=$pkg
AITNA_TAG=cli-v$version
RELEASE
printf 'Created %s\n' "$root/dist/$pkg"
