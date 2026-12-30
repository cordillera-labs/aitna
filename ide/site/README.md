# The showcase site and `<aitna-view>`

`src/view/` holds the embeddable viewer. This folder holds the static site that uses it.

## Build

```bash
rust/aitna-wasm/build-wasm.sh            # needs wasm-opt 116 or later for the small file
(cd ide && npm ci && cd site && npm ci)
CHROMIUM_PATH=/path/to/chromium node ide/site/build.mjs     # writes ide/dist-site/
(cd ide/site && npm run preview)         # http://127.0.0.1:5198/
```

`models.json` is the only list of the models. Add an entry there, and the index, the page
`/<name>/`, the poster and the link preview follow. The address of a page is stable.

Every link of the output is relative, so the output works on each static host and below each
path. Only the link previews need a full address: `site` in `models.json`, or `--url`.
`.github/workflows/deploy-site.yml` deploys to GitHub Pages, on a manual trigger. First set
Settings, Pages, Source to "GitHub Actions".

## The element

```html
<script type="module" src="https://HOST/aitna/aitna-view.js"></script>
<aitna-view src="gearbox.glbz" view="-2,-7,7"><img src="gearbox.webp" alt="A gearbox"></aitna-view>
```

The header comment of `src/view/aitna-view.js` lists the levels and the attributes. The host of
the files must allow requests from the page that embeds them (CORS).

## An entry of `models.json`

| Key | Meaning |
|---|---|
| `name`, `source` | the address of the page, and the file below the repository root |
| `title`, `text`, `alt` | the words of the page, the link preview and the picture |
| `view`, `start` | the direction of the first camera, and the second of the loop to start at |
| `choices` | a label for each option of a choice parameter, or of one that picks a named thing, in the order of the source |
| `first` | the controls to show at once. "More" shows the others. With no list, all show |
| `manual` | the parameters that set the clock aside (below) |

The build stops when `choices` names a parameter that the source does not have, or another
number of options. A name in the source itself (`in <crates, mast>`) shows without an entry.

A `ratio` with a name that ends in `hue` shows a strip of the colours, with no entry.

The index shows posters. A model loads and moves while the pointer or the focus is on it. An
animated WebP does the same job worse: at 640 pixels and 15 frames per second it took 1.1 to
1.9 MB, and most of the models take 0.3 to 0.6 MB.

## Sliders that move joints

A new mesh takes 1 s or more, but a new pose does not need one. The compiler says which case it
is: when `geo_hash` and the joint frames stay equal, only the joint values differ
(`src/view/pose-table.js`). The viewer compiles five places of a slider when the pointer or
the focus reaches it, and then poses each frame of a drag from them. When the slider rests, one
exact compile gives the final pose.

A clock and a slider can move the same joints. The entry in `models.json` then names the
parameters that set the clock aside, for example `"manual": { "show": 0 }`. The first slider
pauses the clock and takes the joints. Play gives them back. Those parameters get no control.
A model that has a clock and no `manual` compiles a new clip for each change.

## A new model after a change

The first model of a page is the GLB, with textures. After a change the viewer shows a snapshot
of the compiler (`src/three-target.js`), as the editor does: each pattern is a shader, so it is
sharp at once and there is no bake. When a pattern has no shader, or the browser refuses one,
the viewer shows small textures first and bakes the full ones after that.

## Limits

- The motion is the clip of the GLB, or the same motion of a snapshot, so a clock that changes a material stands still: the glow
  of `solar_concentrator`, `blink` of the crane and `beacon` of the sensor tower.
- A parameter that a clock drives has no slider. `sensor_tower` has no other parameters.
- The viewer does not check a `where` rule. No model of the list has one.
