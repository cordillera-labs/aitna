# 24 cars from one Aitna file

Every car on this page is the same file,
[`aitna/gallery/night_runner.aitna`](../aitna/gallery/night_runner.aitna). Only the
values of its 22 parameters differ: the body, the wheelbase, the nose, the tail, the
roof, the wing, the wheels, the lamps, the paint and the light lines. The camera and
the lights are the same for all cars. Click a sheet to see it at full size.

## On light

[![Contact sheet of 24 different hypercars on a light background, four in each row](images/hypercar-sheet-light.webp)](images/hypercar-sheet-light.webp)

## On dark

[![The same 24 hypercars in the same order on a dark background, with their light lines and their reflections](images/hypercar-sheet-dark.webp)](images/hypercar-sheet-dark.webp)

## Make a car again

[`tools/readme/cars.json`](../tools/readme/cars.json) holds the parameters of each car,
in the order of the sheet: from left to right, then from top to bottom. The first four
entries are the cars at the top of the [README](../README.md). A person chose their
values. The other 20 are random samples. A person chose them from 31 samples and
limited their colours to a list of 20 hues.

Build the compiler, then export the car that you want. This is the second car of the
sheet:

```bash
cargo build --release --locked --manifest-path rust/Cargo.toml -p aitna-cli
rust/target/release/aitna export glb aitna/gallery/night_runner.aitna -o longtail.glb \
  --params "$(python3 -c 'import json; print(json.dumps(json.load(open("tools/readme/cars.json"))["longtail"]))')"
```

## Make the pictures again

The renderer is Blender Cycles, from the GLB files of the compiler. One command makes
every picture of the README and of this page:

```bash
bash tools/blender/install.sh        # only when `blender` is absent (Linux, root)
python3 -m pip install pillow
python3 tools/readme/build.py        # or a part: build.py sheet
```
