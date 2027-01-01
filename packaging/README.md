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
    aitna export glb model.aitna --texture-size auto -o model.glb
    aitna export glb model.aitna --allow-partial -o model.glb
    aitna export glb model.aitna --merge all -o model.glb
    aitna export glb model.aitna --texture-size 2048 -o model-detail.glb

The copies inside one named part become one mesh, and materials with equal values
become one (`--merge parts`, the default). `--merge all` also joins the named
parts that move together, and `--merge none` keeps a node for each copy.

A decal is in the picture of its part (`--decals baked`, the default).
`--decals layers` gives each decal a thin mesh and a material of its own, with
the name of its `surface`, so that a game can change it.

Output defaults to the source name with a .glb extension. The export checks the
program first: with an `E-` code it prints each error with its line, writes no
file and returns a nonzero status. An export that would
lose a part writes no file, returns a nonzero status, and names each lost part
with its line and the reason. `--allow-partial` writes the other parts, and
reports each lost one as a warning. A part that denotes `∅`, because a parameter
turns it off, is not lost.

An export also stops when an image that the model uses does not load: the file
is missing or damaged, or it is not a PNG or a JPEG. The command lists each such
image with the reason and the parts and channels that use it. It returns a
non-zero exit code, and it leaves an existing output file as it is. `--force`
exports without these images: the magenta missing-texture marker is in their
place, a `normal:` channel is left out, and the command prints a large warning.
Each option covers its own fault: `--force` does not permit a lost part or an
`E-` code, and `--allow-partial` does not permit a broken image. The `--json` review holds the list as `failed_images`.

The browser WASM entry keeps its existing signature and virtual-workspace
confinement. The native CLI resolves relative image files from the source
file's directory instead of the shell's current working directory.
Full native filesystem `import` resolution remains a separate improvement.

### Texture resolution and material export

`--texture-size` accepts `auto` (default), `256`, `512`, `1024`, `2048`, or
`4096`. This controls **procedural raster baking**, not the geometry or PNG
render output resolution. A number is the LARGEST size: the exporter still chooses the size of each
texture, and a texture that needs less stays smaller.

`auto` chooses a bounded power-of-two size from each
pattern's effective repeat frequency (`scale:` or `pitch:`), 256–1024 pixels.
A solid material that loses visible detail at that size gets a larger raster, up to
4096 × 2048. The export measures the loss before it bakes: the difference between the pattern and its raster in a
view where the model is 1500 pixels long, as the RMS of the 8-bit colours. A material asks for more
above a loss of 5. All these rasters share a budget for the file: 128 MB of graphics memory
and 16 MB in the file. The material that gains the most for its share goes first. These
numbers are defaults, and a later release can change them.

A target of a game engine (`--target unity`, `unreal` or `godot`) has a lower limit: 2048 pixels for one side and
64 MB. An engine makes its lower texture qualities from the mip levels of this file. A
`--texture-size` replaces the limits of the target.

The export prints one line with what it spent, the time of the bake, and each material that a limit holds
back. The command and the browser choose the same sizes, because the rule reads the design and no
clock. `--texel-size` replaces the rule, budget included. A
repeated tile (`uv:chart`) is not in the budget. It follows its repeat
frequency, up to 2048 pixels, or to `--texture-size`.

**Changed after 0.2.0:** in 0.2.0, `--texture-size 2048` gave each procedural texture 2048 pixels, also a plain one. It
is now the largest size. For a fixed amount of detail, use `--texel-size`.

A repeated tile of 1024 pixels or more uses one sample per output pixel, and a
smaller one uses 2×2. A raster on the unwrap of a part uses 2×2 at each size, and 4×2 when it is
larger than the automatic 1024.

`--texel-size LENGTH`, for example `--texel-size 0.2mm`, states the detail as a
length instead. The raster then follows the size of the part, up to 4096 pixels.
Texels are square, so that no pattern blurs at a distance. A material of `wave`
patterns alone varies along X only, and its texels are 8 times longer on the other
axis. A `wave`, `noise` or `checker` leaf that is finer than
half a texel bakes as its mean, because its samples would make a false pattern.
When the limit of the raster makes the texels longer than the length, the export
says so with the length that it holds. Without `--texel-size`, the export gives the
warning `W-TEX-DENSITY` when the raster of a material has fewer than 4 texels for
one repeat of its finest pattern and a viewer sees the loss. Use one of the two options. The time and
the size of the file increase with the detail.

Image-backed `base_colour` textures keep their original PNG/JPEG image bytes.
Image-backed and procedural `roughness`/`metallic` textures are combined into
glTF's linear metallic-roughness packing: roughness in G, metallic in B, R
unused. Image-derived scalar values are the mean of their RGB channels. The
other untextured scalar factor stays intact; image maps preserve their native
resolution in the packed output (up to a 4096px safety cap for mixed maps).
No gamma transform is applied to roughness/metallic data.

Aitna's `normal:` texture is defined as **bump height**, not as a pre-encoded
tangent normal map. The exporter generates a glTF tangent-space
`normalTexture` from that height source. This is a finite-difference
approximation of the Blender bump-node reference, so close material
equivalence still needs visual verification. The GLB uses linear trilinear
texture sampling with mipmaps, while repeating patterns retain repeat wrap
and one-shot gradients retain clamp wrap.

The `--json` export review includes `texture_bake.mode`,
`requested_size`, and `auto_max`. The mode is `auto`, `at_most` or `texel`. With the first two it also has `budget`: the memory, the
estimate of the bytes, the limits, and the materials that the budget holds back (`refused`). Each row
of `atlases` has the `loss` at its size.

## Promoted release branch

The release workflow is .github/workflows/release-cli-deb.yml. Normal
development lands on main, then a PR promotes the tested state to the
releases/latest branch.

A push to releases/latest builds and tests the native CLI on Ubuntu 22.04
(glibc 2.35), packages an amd64 .deb, installs it inside a clean Debian 12
container and exports a GLB. Only after those checks pass, and only when
`conformance-daily.yml` has a green run on the same tree, is a GitHub Release
created from the exact commit. Without such a run the job `conformance` stops and
prints the command that starts one. A separate GitHub-hosted runner downloads the
actual published release asset through the GitHub Releases API, verifies its
SHA256, installs it with APT, and exercises export + GLB structure validation.

The release tag is cli-v<version>+git<commit>, so each published commit is
identifiable. A release needs two things in the tree: a version in
rust/aitna-cli/Cargo.toml that no release has, and the notes in
packaging/release-notes/<version>.md. Without them the publish job stops. A pull request into main runs the tests, the parity gates and
the GLB export only: it does not package, because nothing consumes that
package. A pull request into releases/latest (a promotion) and a manual
workflow run also package and install the .deb, without publishing. A pull
request that changes only Markdown, agent-plans/ or a model of the gallery does not run the workflow.
Only pushes to releases/latest publish a release.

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
