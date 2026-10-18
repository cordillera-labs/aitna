# Aitna Linux CLI packaging

The Rust workspace has three crates: aitna-core (shared language and geometry),
aitna-cli (native executable), and aitna-wasm (browser/WASM surface plus the
host-buildable GLB exporter). The CLI links the latter's host rlib to reuse
the same GLB writer. It does **not** execute WASM, Blender or Node.

## Native CLI

    aitna check model.aitna
    aitna compile --json model.aitna
    aitna realize --json model.aitna
    aitna export glb model.aitna -o model.glb
    aitna export glb model.aitna --target generic --json -o model.glb
    aitna export glb moving.aitna --clip loop=drive,turn -o moving.glb
    aitna export glb model.aitna --params '{"width":1.2}' -o model.glb

Output defaults to the source name with a .glb extension. Exports fail
closed when geometry has failed parts, rather than publishing partial GLBs.
The first release path targets self-contained source files: the wasm export
entry does not resolve native filesystem imports. Moving the shared GLB
writer to a lower-level crate and adding a filesystem-aware resolver are
follow-on improvements.

## Promoted release branch

The release workflow is .github/workflows/release-cli-deb.yml. Normal
development lands on main, then a PR promotes the tested state to the
releases/latest branch.

A push to releases/latest builds and tests the native CLI on Ubuntu 22.04
(glibc 2.35), packages an amd64 .deb, installs it inside a clean Debian 12
container and exports a GLB. Only after those checks pass is a GitHub Release
created from the exact commit. A separate GitHub-hosted runner downloads the
actual published release asset through the GitHub Releases API, verifies its
SHA256, installs it with APT, and exercises export + GLB structure validation.

The release tag is cli-v0.1.0+git<commit>, so each published commit is
identifiable. Pull requests and manual workflow runs build/test without
publishing. Only pushes to releases/latest publish a release.

The downstream render-glb probe uses xvfb-run and is deliberately separate:
a third-party WebGL renderer failure does not mean Aitna exported a bad GLB.
The workflow uploads the GLB, reviews, renderer logs, and any generated PNG.

## Local recipe

    cd rust
    cargo test --locked -p aitna-cli -p aitna-wasm
    cargo build --release --locked -p aitna-cli
    cd ..
    bash packaging/debian/build-deb.sh
    sudo apt-get install ./dist/aitna_*_amd64.deb
    aitna export glb aitna/eval/programs/beacon_plinth.aitna -o /tmp/beacon.glb
    python3 packaging/validate-glb.py /tmp/beacon.glb

Optional visualization uses an independently installed renderer:

    npm install --global render-glb
    xvfb-run -a render-glb /tmp/beacon.glb /tmp/beacon.png --width 640 --height 640

The Debian package itself requires no graphics stack, browser, Python or
Blender. The first CI release target is Linux amd64 only.
