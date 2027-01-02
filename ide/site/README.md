# The showcase site and `<aitna-view>`

`src/view/` holds the embeddable viewer. This folder holds the static site that uses it.

## Build

```bash
rust/aitna-wasm/build-wasm.sh --viewer   # needs wasm-opt 116 or later for the small file
(cd ide && npm ci && cd site && npm ci)
CHROMIUM_PATH=/path/to/chromium node ide/site/build.mjs     # writes ide/dist-site/
node --test ide/site/pages.test.mjs      # moves sliders on the built pages
(cd ide/site && npm run preview)         # http://127.0.0.1:5198/
```

`node ide/site/build.mjs --models ide/site/small/models.json` builds four small models in seconds, and the same tests
run on them. Each pull request does this. The daily run builds and tests the real models, and a deploy does so before it
publishes. `ROLES` in the test says which model shows each thing. Run the real site by hand after a large change of the
viewer.

`models.json` is the only list of the models. Add an entry there, and the index, the page
`/<name>/`, the poster and the link preview follow. The address of a page is stable.

Every link of the output is relative, so the output works on each static host and below each
path. Only the link previews need a full address: `site` in `models.json`, or `--url`.
`--home ADDRESS` and `--editor ADDRESS` add links to a home page and an editor. `--canonical ADDRESS` is for a second copy: it
names the address of the first copy to the search engines.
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
| `poses` | with `manual`: the parameters whose sliders pose the model by hand (below) |
| `labels` | the words beside a control, for a parameter whose name says too little to a visitor |
| `apart` | for a model with a `break`: how far apart the pieces stand at first, 0 to 1 |

The build stops when `choices` names a parameter that the source does not have, or another
number of options. A name in the source itself (`in <crates, mast>`) shows without an entry.

A `ratio` with a name that ends in `hue` shows a strip of the colours, with no entry.

The index shows posters. A model loads and moves while the pointer or the focus is on it. An
animated WebP does the same job worse: at 640 pixels and 15 frames per second it took 1.1 to
1.9 MB, and most of the models take 0.3 to 0.6 MB.

## What happens when a slider moves

`src/view/live.js` does these steps. A newer value stops the older build.

1. **Instant.** The compiler says for each slider whether it changes only places and materials
   (`shared/instant.js`). Then each frame of the drag computes them, and nothing builds. A param that
   picks a named colour or a named number can be instant too.
2. **Live.** Any other slider builds the model at the values of now and at the time of now. The parts
   that stay the same are not built or sent again.
3. **Settle.** After the release the same model comes with its motion and its full textures.

The compiler starts when the reader goes to the viewer. With a mouse it starts 1.2 s after the page.
The other options of a pick are built only for a reader who goes to the controls (`shared/ahead.js`).

The viewer shows what it does. A line runs along the top while a build works, and the text names the
control. The parts that changed then glow through the model, because the change can lie inside, as the
dovetails of a drawer do. The glow comes, flashes two times and goes, always in the same 1.8 s. The text says how many parts changed, and in what time.

A clock and a slider can move the same joints. The entry in `models.json` then names the
parameters that set the clock aside, for example `"manual": { "show": 0 }`, and `poses`
names the sliders that move those joints. A slider of `poses` pauses the clock and takes the joints. Play
and Reset give them back. Any other slider leaves the pose alone, so an open drawer stays open. The parameters
of `manual` get no control.

On a narrow page the picture keeps the top half of the screen, and the controls scroll below it. Only the
picture turns and zooms the model: one finger turns it, and two fingers zoom.

A model with a `break` gets the slider "explode". Its first pieces come from a file, and a change
breaks the model again in the browser. An instant change of a colour paints the pieces that are there.

A parameter that only chooses a variation is a SEED: each read of it is inside an argument `seed:`
(`rust/aitna-core/src/seeds.rs`). No value of a seed is more than another, so its control is a whole number with a
button "Randomize", and not a slider.

The first model of a page is the GLB, with textures. After a change the viewer shows a snapshot
of the compiler (`shared/three-target.js`), as the editor does: each pattern is a shader, so it is
sharp at once. When a pattern has no shader, or the browser refuses one, the viewer shows small
textures first and bakes the full ones after that.

## The shared package and the two compilers

`ide/shared/` holds what the editor and the viewer both use ([its README](../shared/README.md)). The
viewer has a compiler bundle of its own, `src/wasm-viewer/`. It leaves out what only the editor calls:
the live checker, the review, the outline, the edits of the source and the search for a clicked face.
It is 22 % smaller, 1.50 MB against 1.93 MB with brotli.

## The look

`brand/` holds the mark and the fonts, and `site.css` the colours. The page sets the colours of the
element with `--aitna-ink`, `--aitna-quiet`, `--aitna-line`, `--aitna-ground`, `--aitna-accent` and
`--aitna-font`.

## Limits

- The viewer measures the time between two frames while the picture moves. On a slow machine it draws 75 % or 55 % of the
  pixels in each direction, and all of them when the picture stands (`ide/shared/pace.js`). A step that does not help goes back.
- The shadow is drawn again only when a pose or a shape changes, so a model that turns costs one pass over its shapes and not two.
- The motion is the clip of the GLB, or the same motion of a snapshot, so a clock that changes a material stands still: the glow
  of `solar_concentrator`, `blink` of the crane and `beacon` of the sensor tower.
- A parameter that a clock drives has no slider. `sensor_tower` has no other parameters.
- The viewer does not check a `where` rule. No model of the list has one.
