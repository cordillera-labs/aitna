# Aitna IDE (v0)

Web editor + live renderer for Aitna assets. Edit `.aitna` source with syntax
highlighting and live diagnostics; the model renders in a three.js viewport
with orbit controls; params, animation channels, and every joint DOF are
interactive controls.

**The page is STATIC.** The compile loop — check, IR, animation tables, mesh
build — runs in the browser over the `aitna-wasm` bundle. Designs live in
browser storage. Eight examples and the two reference documents ship inside the
bundle. Export writes `.aitna` and `.glb` straight from the browser, and a
design travels between browsers as a link. Serve `ide/dist` from any file
server and the editor works with no server process at all.

The Python service is OPTIONAL. Direct modelling, checker-gated structured
edits, and face paint run through Rust/WASM, so all authoring works on a static
page with no Blender dependency.

## Build

```bash
cd ide && npm ci && npm run build           # → ide/src/wasm, then ide/dist
```

`npm run build`, `npm run dev` and `npm test` first run `npm run wasm`, which calls
`rust/aitna-wasm/build-wasm.sh`. Cargo finds each change of the Rust source, so the
page never gets an old core. With no change, the step takes a few seconds. It needs
the Rust toolchain, the target `wasm32-unknown-unknown` and the `wasm-bindgen` CLI.
`npx vite build` makes the page from the core that is there, without Rust.
`npm run test:unit`, `test:browser` and the smoke scripts do not build: run
`npm run build` before them.

`ide/src/wasm/` is generated and gitignored. A STALE copy used to fail silently: the JS glue drops any
argument the older `.wasm` does not declare, so a parameter added on the Rust
side simply did nothing in the page. That is how the export target selector went
inert — the local glue took four arguments where the Rust took six, and every
browser-built GLB was `generic` whatever the user picked.

Two checks also report a stale copy:

- `npm run wasm-smoke` asserts `version()` and
  `realize_glb_with_overlays.length === 6` BEFORE any other check.
- The IDE itself reads both at start-up and writes `stale wasm bundle` into the
  build pill, with the rebuild command, on a mismatch.

`wasm-opt` is skipped when the local binaryen is older than 116 (v108 drops the
growable externref table wasm-bindgen emits, and the module then dies at init).
The unoptimized binary is correct and stays inside the brotli budget; a machine
with binaryen ≥ 116 produces a smaller one.

## Serve

```bash
# Static, no service — the deployment target.
python3 -m http.server --directory ide/dist --bind 0.0.0.0 8080

# With the service, which adds Blender-backed face-paint synthesis.
python3 -m aitna.service --port 5177 --ui ide/dist

# UI development with hot reload (Python service optional).
cd ide && npm run dev        # http://127.0.0.1:5199
```

The dev server still proxies real `/api` calls to the optional Python
service on port 5177, but its one startup availability probe
(`GET /api/files`) is handled quietly when that service is absent:
`503` means unavailable, **not** a failed WASM compile. You do **not**
need the Python service to open, edit, render, or export ordinary models.
When running a service on port 5177, the probe relays its real response.
If you want to run both separately:

```bash
# From the repository root, in another terminal:
python3 -m aitna.service --port 5177
```

No COOP/COEP headers are needed: the wasm module is single-threaded and does not
import a shared memory, so every ordinary static host serves it. Serve `.wasm`
as `application/wasm` (Python 3.12's `mimetypes` already does) and turn brotli
on — it takes the binary from about 4.0 MB to about 890 kB.

A page served over plain HTTP from another machine is not a SECURE CONTEXT.
`localStorage` works there; `showSaveFilePicker`/`showDirectoryPicker` do not.
Use `localhost`, or serve the LAN over HTTPS, to exercise those.

### Deploy requirements: cache headers

`npm run build` content-hashes every asset under `dist/assets/` (wasm,
workers, docs, examples), so those are IMMUTABLE — serve them with a
long-lived, `immutable` cache header. Two files are NOT hashed and need
different treatment from the static host:

- **`dist/index.html`** — serve `no-cache` (etag revalidation), never a long
  max-age. It is the one entry point a stale cache can silently pin.
- **`dist/version.json`** — serve `no-cache` too. The running page fetches it
  with `cache: "no-store"` on window focus and compares its build id
  (the git commit of HEAD at build time) against its own baked-in id; a
  mismatch shows a dismissible "a new version is available" banner with a
  reload button. A cached `version.json` defeats that check silently, with
  no error to notice.

There is no service worker and no polling loop — see
`agent-plans/2026-08-08-static-serverless-ide.md` §8 for the full design.

### Legacy material spelling in saved examples

Aitna's canonical material keyword argument is `base_colour:` (not
`base_color:`). The nine bundled examples are compiled into the Vite
bundle from `ide/src/examples/`, which is generated from source files in
`aitna/gallery/` and `aitna/eval/programs/`.

If the IDE displays `E-ARG: \`base_color\` is spelled \`base_colour\``:

1. Check the file dropdown: **examples (read-only)** are shipped with the
   IDE, while **my designs** are browser-local editable copies and are never
   silently replaced by a checkout update.
2. In the checkout, run `node ide/tools/sync-examples.mjs --check`; if it
   reports drift, run the same command without `--check` and restart or
   refresh the dev server. Rebuild `ide/dist` for static deployment.
3. For older saved/imported files, use the checker diagnostic's opt-in
   **Fix all reported base_color arguments** CodeMirror action or edit
   `base_color:` to `base_colour:` in the source. The action uses checker
   locations and does not silently migrate your saved work.

The unit suite guards against accidentally reintroducing the old spelling
in bundled examples and against drift from their corpus originals.

## Tests

```bash
npm test              # build + unit checks + isolated browser regressions
npm run test:unit     # pose-engine conformance + the share-link round trip
npm run test:regression # build, then run the production browser suite
npm run test:browser  # browser suite only, against the existing dist/
npm run wasm-smoke    # the bundle: staleness gate, compile loop, realize vs CLI
npm run records-smoke  # the AF-14 instance-records export + the path-law match
npm run static-smoke  # the whole loop against a static server with NO service —
                       # export .aitna/.glb, a share link opened in a fresh page,
                       # the docs panel — all with nothing running
npm run visual         # desktop + phone screenshots for manual layout review
npm run smoke         # the service path: direct modelling, cross-file rewrites
npm run check-examples  # the bundled examples match the corpus
npm run check-docs      # the bundled reference docs match spec/
```

`npm run wasm-smoke` needs `cargo build --release -p aitna-cli`; the browser
regressions and the two smokes need chromium (`CHROMIUM_PATH`, default
`/snap/bin/chromium`). The regression suite uses Node's test runner for named,
isolated cases and a shared plain-static-server fixture—no Python Aitna service.
`npm run visual` writes ignored PNG evidence to `test/artifacts/visual/`; run it
after `npm run build` and inspect the phone captures before changing responsive UI.

## Workspace (loading and saving designs)

Designs live in **this browser's storage**, behind the five-function seam in
`src/workspace.js` (`list`, `read`, `write`, `remove`, `lastFile`). Every
function is `async`, so moving the store to IndexedDB later changes that one
file. The file dropdown lists your designs above the read-only examples.

- **Autosave** writes the buffer on the compile debounce, on
  `visibilitychange`, and on `beforeunload`. A failed write (a full store) is
  stated in the check pill — never silent.
- **`Ctrl-S` exports.** Autosave already persisted the design, so the button
  downloads a `.aitna` file. That file is the only DURABLE copy.
- **Examples are copy-on-write.** An example opens read-only; the first edit
  forks it into the workspace under its own name, suffixing on a collision
  (`hexapod-2.aitna`). The pristine example always survives.
- **A shared link is ALSO copy-on-write, with one difference.** It opens as a
  transient buffer (see "Share by URL" below); an example auto-forks on its
  first edit, but a shared design does not — it forks only when you click
  "save a copy", so a stray keystroke on a stranger's link never lands
  silently in your workspace.
- **Reopen** lands on the design you last edited; a first visit opens the first
  example. Opening an example or a shared link never changes what "last
  edited" means.
- **Clearing site data deletes every design.** There is no server copy, by
  direction. The notice beside the file list says so.
- **Two tabs on one design race**, because `localStorage` has no transactions.
  The IDE warns on another tab's write; it never silently reloads over yours.

## Variants: visual controls for declared parameters

The **Variants** activity tab in the left drawer maps the opened shape's
independent `param` declarations to controls. It is an editor view of a
declared parameter space, not a separate model format or a second definition
of the shape:

- `param height: distance in 0.9..1.7 = 1.35` gets a continuous slider plus
  an exact numeric input.
- `param ribs: count in 2..24 = 12` gets a step-1 slider with integer ticks.
- `param teeth: count in <12, 16, 20> = 16` gets a discrete selector; an
  explicit two-value choice set is still a selector, **not** a range.
- Named choice expressions such as `<small, medium, large>` display their
  authored names alongside their evaluated numeric values. Undomained
  parameters use a numeric input without fabricated slider bounds.

Both **Randomize all** and each parameter's dice button sample the same
declared domains: continuous uniform within a finite range, uniform inclusive
integers for count ranges, and uniform selection among explicit choices.
An unbounded or non-varying parameter is deliberately not randomized; its dice
button is disabled. Randomize all batches the chosen overrides into one rebuild.

The Rust and Python compilers carry `choice_labels` in param metadata for
explicit choice domains, so the IDE need not infer syntax from values or parse
source text. Selecting a variant updates the existing `paramVals` overrides
and triggers the normal debounced wasm compile/realize loop. These are preview
overrides until the user explicitly commits them.

The **padlock icon** on each parameter freezes its current preview value against
manual editing, reset, and randomization. The lock is a UI exploration state,
not a permanent declaration or a source edit; it stays in effect through
rebuilds and tab switching within the current IDE session. Randomize all and
Reset all skip locked parameters, while **LOCK IN** still commits preview
changes for locked parameters.

The large reticle-styled **⌖ LOCK IN** button writes all outstanding preview
values into the corresponding source `param … = value` defaults, without
modifying their ranges or choice sets. It is an atomic, parser-span-based Rust
rewrite checker-gated before installation, not a regex/string replacement.
LOCK IN has the normal source-edit and example-copy-on-write behavior.
After commit, overrides are removed because the source itself now selects the
previewed model. A lock need not be unlocked before committing its value.

Both **Export .aitna** and **Export GLB** warn while any preview value differs
from its source default. The warning offers three explicit outcomes:
**LOCK IN + export**, **Export anyway**, and **Cancel**. Exporting .aitna
anyway omits preview-only values; exporting GLB anyway includes those preview
values in the geometry but leaves the source defaults unchanged. This prevents
the two artifacts from silently appearing equivalent when they are not.

The viewport Controls panel links to this tab rather than maintaining another,
incorrectly continuous version of geometry parameter controls. Animated
channels still use their existing posing controls; non-animated parameters
that drive joints are also available in Variants.

The line below the title says how many designs the file holds: "138,240 designs, with 13 sliders
on each one". It multiplies the choices, the switches and the whole-number ranges of the shape. A
continuous parameter is named and not counted. With a `where` in the file or in an import the line
says "Up to", and a parameter that only a joint reads is a pose, so it is left out. The number counts
settings: two of them can look the same.

### A parameter that picks a named thing

`param handle: Solid in <knob, lever> = knob` is a row of tiles, one for each option. A
`Material` or a `Vec3` shows a coloured square, a `Solid` or a `Shape` a small picture. The
row is a radio group: one tab stop, the arrow keys, Home and End. Its value is the NAME of
the option everywhere: in the build, in a share link, in LOCK IN and in the agent's tools.
`src/picks/` holds the code.

- **The pictures** are made when the editor is idle, in workers of their own, and a new
  build stops them. `pick_preview_source` gives the program that shows one option. The
  cache key is that program and its imports, so another edit makes no picture again. Each
  picture has its own framing: it shows the form and not the size. A material with a
  pattern shows a close view of a ball.
- **An option that does not build** keeps its name. Its tile shows `!`, and its title the reason.
- **A saved value that is no option** (an old share link holds a number, or the source has
  a new name for the option) goes alone, and the other values stay. A banner names the
  parameter, the old value and the names to choose from.
- **The review** builds the model again for each other option (`review_options`), after the
  review of the model on screen. Its rows then join the review pills.

The dice buttons use fresh randomness. The seeded sampler is the variation sheet,
below. A saved-variant gallery and constraint-aware exploration
(`agent-plans/2026-08-18-parameter-space-sampling.md`) are not built.

## The variation sheet

**Explore**, at the top of the Variants tab, builds a grid of variants of the open
design. All the cells share one camera, fitted to all the models together, so a size
difference stays visible. The camera looks from the side that the live viewport
shows. Each cell shows its model in the rest pose.

- **Options** is the first mode of a design whose parameters pick named things. Cell 1 is
  the current model. Each other option of each pick then has one cell, one pick at a time,
  with the other parameters as they are, to 48 cells. No mode builds the product of all the
  picks: the other modes sample the numbers and hold the picks.
- **Random** gives each unlocked parameter a random value from its domain.
  **Extremes** moves one parameter at a time to each end of its domain. With more
  parameters than cells, the sheet states how many it shows, and a new seed picks
  others. A choice set has no order: its ends are its first and last options.
- **The seed** is visible. The same seed and source give the same values in every
  browser. **New sheet** takes a new seed. `src/sheet/sampler.js` holds the one
  generator: a hash of the seed, the cell index and the parameter NAME. A new
  parameter therefore does not change the values of the others. A unit test pins it.
- **A locked parameter** keeps its live value in every cell. So does a parameter
  with no finite domain. An animated channel stays at its source default.
- **The caption** has room for two or three values: first the choice sets, then the
  ranges that are widest in proportion. The tooltip has all of them. **⤢** widens
  the panel and limits the picture height, so that the whole grid fits the window.
- **A click on a cell** puts its values in the live model, as the sliders do. LOCK
  IN then writes them to the source. A click never moves a locked parameter.
- **≈** makes a sheet of small changes around a cell, which stays as cell 1. **✓**
  keeps a cell in the strip below the grid, also after a new sheet. **✕** dims it.
  These marks live until the page closes or another design opens. Nothing is saved.
- **A cell that fails stays in the sheet with its reason**: the `where` rule that
  refuses the values, or the diagnostic. A cell with a missing part shows its image
  and names the part.
- **A source edit marks the sheet as stale.** The sheet does not rebuild by itself.

The build does not enforce a `where` rule: the checker folds each rule at the param
defaults (`W-WHERE-REST`). For each cell the sheet writes the values into a private
copy of the source, checks that copy, and then builds. The slider path does not do
this check, so a click on a refused cell can still show a model.

`src/sheet/engine.js` starts a pool of core workers (half the cores, 1 to 3) and
one render worker, and stops them with the sheet. The live compile and build
workers never wait behind a sheet. The render worker draws every cell on ONE
`OffscreenCanvas` and sends images: a WebGL context for each cell would pass the
browser's limit. It keeps the models until the sheet is complete, because a later
variant can change the shared framing, and then releases them all. A cell has four
times the time limit of a live build, because the cells share the machine.

The agent has the same sheet: `sample_sheet` builds it in the tab and answers one
image and one text row for each cell. `set_params` sets preview values. Neither
tool edits the source or moves a parameter that the user locked.

## The history

The **History** tab shows the versions of the open design as a tree of pictures. A **checkpoint** is a
full card. The small edits between two checkpoints are one slim row, for example "4 · agent, 2 · you".
A click on the row shows them as small cards, and a second click closes it. The current version, the
end of a branch and a small edit where a branch starts always have a card. A click on a card
shows a version in the viewport and changes nothing. **Continue from here** goes to it, and
the next edit makes a new branch there. No version is ever changed or deleted by an edit.
An old version can hold a value that its param does not accept now. It keeps its text and its values, the
status shows the error, and a reset of the value repairs it.
`Ctrl+Z` stays the undo of the text.

A version holds the program, the imported workspace files, the values of the sliders, who
made it, a label and a time. A camera, a selection and a joint pose are not part of it.

**What makes a version.** One action makes one version, and only when its program compiles.
`src/history/recorder.js` holds the rule. `touch(kind, key)` in `main.js` reports each action.

| Action | When the version is made |
|---|---|
| typing, text undo and redo, a quick fix | 1.5 s after the last edit, with the pointer up |
| a drag on a number in the program | when the button goes up |
| a slider, a field or a choice of the Variants tab | 0.6 s after the last change of that slider, with the pointer up |
| randomize, reset, a cell of the sheet, LOCK IN | at once; a slider that waits is a version before it |
| the gizmo, a nudge, a paint, a rewrite | at once; a name and its paint are one version |
| a tool call of an agent that changes the design | at once |
| a new design, a file that a person opens | the first version, or a version when the file replaces a design |
| a first look at an old design or an example | the first version, before any edit |
| a text that another tab wrote | when this browser opens the design again |

**What makes a checkpoint.**

- The first version.
- The end of a request to the agent of the panel, also when it stopped or failed. The last version of
  the agent becomes the checkpoint. Its name is the start of the request, and the panel shows the full
  request below the tree. A request that changed nothing makes no checkpoint.
- An outside agent (WebMCP) never says that its request ends. It can call `save_checkpoint` with a
  name. Without that call, a silence of 8 s makes the checkpoint, and its name says what changed.
- A person names or stars a version, or presses **Save checkpoint** (`K` on a card).

A person can edit during a request. Those edits are versions of the person in the same line. An
edit of the agent waits until the person lets go of a number or a slider.

**A drag is one edit.** The model follows a drag on a number, a slider or the gizmo. The undo list, the
history and the storage get only the value at the release. `Esc` during the drag returns the first
value. A drag that ends where it began changes nothing. The undo list holds the text only: the way
back from a slider is the history.

- **A program with an error** makes no version. The workspace keeps its text. When a person
  continues from another version, the text stays beside the version that it came from, and
  **Bring back the unfinished text** returns it.
- **An example** opens as it was made. Its versions go on in the user's own copy.
- **A shared design** keeps its versions in the tab until "save a copy".
- **Deleting a design** deletes its history too, and the question says so.
- **Two tabs** on one design make two branches. Each version names its own parent.
- **Full storage**: the panel says so. The new versions stay in the tab, and the next write
  stores them. The editor drops its pictures first.
- **Export → with history** writes one file, and **open** reads it as a new design. The
  contract of that file is [HISTORY_FORMAT.md](HISTORY_FORMAT.md).

From the keyboard: the arrow keys move, `Enter` looks, `Esc` goes back, `S` stars, `N`
names, `K` saves a checkpoint, `A` archives, and `C` compares.

**Side by side** shows the ends of the branches beside each other, at most four, as live models. **Compare**
opens the same dialog with two versions, and adds the values and the program lines that differ. One camera
holds all the models: a drag on one turns all of them. Each model has its name, its state and **Continue from
here**. A click on a model looks at that version. A model whose agent works follows it to its newest version.

Each model has the controls of the Variants tab. First come the values that differ between the versions, and
**All values** shows the rest. A change moves its own model only, and the camera stays (**Reset the view** fits it
again). A model that became larger than its cell gets a **Fit** button, which moves the camera back for all of them. When
no value differs, one line says so and the models have the room. When the hand rests, the change is a small edit of the person on the line of THAT version. The design on
screen changes only when the model is the current version. A change in the model of a working agent starts a
line of the person there, and the agent goes on from its own version. A parameter that is locked in the
Variants tab is locked here too.

**Play** moves all the models with one clock, so two versions of one design are always at the same phase. A channel
that changes a shape, a material or a light does not play here. The ⚡ sliders of the Variants tab, which need no
build, are not instant here: each change of a model side by side is a build.

The pictures come from the engine of the variation sheet, with one build worker. The editor
draws them only for cards near the screen, when no edit and no build runs, and it stops
at the first edit. They are a cache of at most 40 MB.

## The chat agent

The chat tab drives the editor with a model that the visitor connects. The loop
runs in the page, and no server of ours takes part. `src/agent/` holds it. The
editor works without a model.

**AI connections.** The button **connect** (later **settings**) opens the list of the connections. Each row has a
name, the provider, the model and the last four characters of the key, with **use**, **edit** and **remove**.
**Add connection** opens a wizard with four steps: the provider, the key, the model, the name. The page tests the
key: it loads the list of models of the provider. The model at the top of the chat is a button. It opens the
models of all connections, and one click changes the model, or the connection and the model. Each list stays in
memory. No request for a list goes out before somebody opens the wizard or that button.

**What a model takes.** Each row of a list says `images`, `text only` or `images: not stated`, and the other inputs (audio,
video, files). The button **sees images** keeps the models that take images, because the agent looks at pictures of its
work. Anthropic, OpenRouter, Mistral, DeepSeek and Hugging Face say it in their lists. The editor asks Ollama, LM Studio
and xAI at a second address. The other providers say nothing, so `src/agent/sight.js` holds a short table from their
documentation. The word of a provider wins over the table. A model in use that takes no images has the mark `text only`
at the top of the chat.

| provider | where the requests go |
|---|---|
| Anthropic | `api.anthropic.com` |
| OpenAI | `api.openai.com` |
| OpenRouter | `openrouter.ai` |
| Google Gemini | `generativelanguage.googleapis.com` |
| Groq | `api.groq.com` |
| Mistral | `api.mistral.ai` |
| DeepSeek | `api.deepseek.com` |
| xAI | `api.x.ai` |
| Together AI | `api.together.ai` |
| Hugging Face | `router.huggingface.co` |
| Cerebras | `api.cerebras.ai` |
| NVIDIA | the host of the editor, when it offers a pass-through (below) |
| Ollama, LM Studio, another server | `localhost` or `127.0.0.1` |

`src/agent/broker.js` is the one module that holds the keys and sends a request with a key. The rest of the editor
asks it for the connections, for the models of one, and for a chat request, and gets no key. `src/agent/catalog.js` is the one table of the providers, with the source of each fact. To add a provider, add a
row there and its origin to `connect-src` in `public/_headers`. A unit test compares the two.

**Keys.** The browser stores a key until the visitor removes the connection. "Remember the key in this browser" is on
for a new connection. With it off, the key is in memory only, until a reload. The storage is plain text. A key goes only to the provider and the
address that it was entered for, straight from the browser. Another address clears it. NVIDIA through a pass-through
is the one exception: there the key and the chat go through the host of the editor, and the wizard says so. No
chat, share link, export or error text holds a key.

**A pass-through.** NVIDIA sends no CORS headers, so a web page cannot call its API. A host of the editor CAN offer
a way on its own origin. The editor asks for it only when a visitor chooses NVIDIA. The contract:

- `GET /via` answers JSON with a base path for each provider id: `{"nvidia": "/via/nvidia/v1"}`. A path starts with
  one `/` and stays on the same origin. Every other answer means "no pass-through".
- Under the base path are `GET /models` and `POST /chat/completions`, as `https://integrate.api.nvidia.com/v1` has
  them, with the stream and with the header `Authorization: Bearer …` of the visitor.
- An error of the pass-through itself is `{"error": {"message": "…"}}` with status 401, 403, 404, 405, 413 or 502.
  The errors of NVIDIA pass through without a change.
- The wizard promises that the host stores nothing. It also says that NVIDIA calls this API a trial service. A host that offers a pass-through must keep that promise.

This repository has no such server. With no pass-through, the wizard shows two ways that work: NVIDIA models with a
key of OpenRouter, or a server on the visitor's computer.

**The line over the text box says what the agent does now**, with the time of the request and the stop button: it
waits for the model, it thinks, it writes, or a tool works (`src/agent/status.js`). The answer comes as a stream
(`src/agent/stream.js`), and that is how the page knows the difference. The button of the chat shows the same state
when the chat is closed, and it counts the answers that nobody read. A message that comes while one reads further
up does not move the chat. When a provider is busy, the page tries again two times. Then it says what happened in
plain words, with a button for a new try (`src/agent/trouble.js`).

**An answer can be too long.** The limit of one answer is 16,000 tokens, and it includes the thinking. When a model
reaches it, the turn goes on by itself with less thinking, two times. Then the chat says whose limit it was.

**The chats stay in the browser** (`src/agent/chats.js`). A chat belongs to one design, because the
agent can read and change only the open one. When a design opens, its last chat opens too, and an agent at work on
another design stops. "new" starts one more chat for the design, and "chats" has the list. A chat opens again with its
design and with the whole history of the model. A change of the
model does not end a chat. Another model of the same provider reads the same history. A model of another provider
gets the chat as text, because the two kinds of history differ. The menu (on a desktop: the settings) writes one
chat or all of them as a Markdown file. No key is in a chat or in the file.

**A person and an agent can edit at the same time.** `get_source` gives a `revision` with the text, and
each tool that writes the text (`set_source`, `edit_source`, `apply_rewrite`) names the revision that its
change starts from. When the text changed since then, the editor writes nothing. The answer holds the
present text and what changed, and the agent applies its change again. The rule is the same for an
agent of the browser (WebMCP), and between two agents. `src/agent/revisions.js` holds it. `set_params`
changes only the values that it names, and its result states the value that it replaced (`was`).

**One idea or several.** One request edits the design on screen. A request for several ideas ("show me three ways
to …") starts one agent for each idea, each on a branch of its own. The agent of the chat decides that with one tool
(`start_ideas`), and it gives each idea a name and a short text. The numbers **1 2 3 4** beside the send button start
the ideas with no question to the model. At most four agents work at one time, and the spend limit holds for the
chat and all of them together.

The chat shows ONE card for the group, with a place for each idea from the first moment: its name, its state in
words, a stop button, and its picture when it is ready. Each idea shows as soon as it is ready, in its own place. An
agent that failed or was stopped keeps its place and says why. **Compare** opens all the ideas side by side, also
while some of them work. **Continue from here** goes to an idea. When the chat is closed, a count over the
viewport says how many agents work, and a short notice tells of each one that ends. After a reload the card
shows the ideas that were ready, and an agent that worked is "stopped: the page was loaded again".
`src/agent/ideas.js` holds the rules, and `src/agent/ideas-card.js` the card.

**Agents on branches** (`../agent-plans/2026-12-30-parallel-agents.md`). Such an agent works on a
branch of its own: `src/agent/session.js` holds its text, its values, its versions and its cancel, and
`src/agent/sessions.js` runs several at one time. The design on screen does not change. The tree shows each one
as a translucent card with its last picture, what it does now, and a stop button. At the end its last good version is a
checkpoint. `src/agent/pool.js` gives the workers: at most half of the cores, and never more than 3, for the
agents, the variation sheet and the pictures of the history together.

**The OpenRouter sign-in is not offered now.** The code of the sign-in (OAuth with PKCE,
`src/agent/openrouter.js` and `sign-in.js`) stays, with its tests, and a key that came from it works.

**Spend.** The tool shows an estimate, and stops at the limit that the visitor sets. The estimate uses the cost that
OpenRouter states, and our price table for the Claude models (`src/agent/prices.js`). For all other models the page
knows no price, so the limit cannot stop them. The list of the connections says so under the limit.

**Hosts that the page can call.** The page policy (below) lets the hosted editor call the hosts of the table above,
and a server on `localhost` or `127.0.0.1` at any port. For another address the wizard says so and sends nothing. A
model server on your computer must also accept requests from the address of the editor (for Ollama, set
`OLLAMA_ORIGINS`), and some browsers ask for your permission first. A browser does not let the policy name an IPv6
address such as `[::1]`: use `localhost`.

## The page policy

An API key is worth stealing, so the page is closed on purpose. `public/_headers` has all the headers, and its
comments give the reason for each directive:

- **Only the bundle runs.** `script-src` allows no inline script and no `eval`.
- **Trusted Types.** The browser refuses a plain string as markup or as the address of a worker. `src/trusted.js`
  has the one policy of the page: templates of our own source (the tag `html`), and the workers of the bundle. In the
  editor, write text with `textContent`, and markup with ``setHtml(node, html`…`)``. A unit test looks for `innerHTML`.
  A browser without Trusted Types runs the same checks of that module, but does not stop a string elsewhere.
- **Exact hosts.** `connect-src` names each provider and no wildcard for `https`.
- **The workers reach no host.** A worker takes the policy of its own file, and the rules of `/assets/core-worker-*`
  and `/assets/render-worker-*` allow no request to a host. So the compiler, which reads each strange design, cannot
  send anything away. The page gives it the wasm module.
- No other site can frame the editor, open it with a handle of its window, or load its files. The browser uses `https`
  only. No script can ask for the camera, the microphone, the place, a payment or a USB device.

`vite preview` serves the same headers (`tools/headers.mjs` reads the file), and
`test/browser/page-policy.test.mjs` runs the editor under them. The dev server and the Python service do not send them.

**What the policy cannot do.** It cannot stop code that already runs in the page from sending data to a host of the
list: an allowed provider also accepts the account of an attacker. So the defense is that no strange code gets in: names,
comments, messages and answers of a model reach the page as text. The policy also comes from the host of the
editor, so it does not protect from a host that an attacker controls.

**To add a host** to a copy that you run, add its origin to `connect-src` in `public/_headers`, for example
`https://llm.example.org`, and build again. A host that does not read `_headers` must send the headers itself, and the
stricter policy with the two worker files.

## Export

`export glb` builds the current design through the SAME browser realizer the
viewport uses, at the profile `#target-select` holds, and downloads the bytes.
`#texture-size-select` is the `--texture-size` of the command: the largest size. "automatic" has a lower limit
for a game-engine target. The choice reaches the exported file and not the live view.
It refuses — never a stale or partial file — while a build is running, while
the checker has an error, or before the first compile finishes; the refusal
states which. The file name always comes from the design's own name, for both
`.aitna` (`Ctrl-S` / the export button) and `.glb`.

"Animation keys" sets how densely the exported clip samples the motion: keys per
second of the clip (24 by default, and 24 keys at least) or an exact count per
clip. The line under it states the count for the open design, from the core that
writes the file. The browser remembers the choice. The live view does not read it.
The export runs on a worker of its own, so the view stays usable during a long one.

The button does not merge: its file has a node for each copy, as `aitna export glb --merge none`. The merge
is in the command only (`rust/aitna-wasm/src/realize/draws.rs`). `--decals layers` is in the command only also: the button bakes
the decals into the pictures of their parts.

A design with a `break` gives a second file, `NAME.pieces.glb`, as `aitna export glb` does. A browser may ask
once if the page can save more than one file.

## The pieces of a `break`

A design with a `break` shows the slider `pieces` in the viewport. At 0 the model is whole. As the value goes up, each piece
moves from the middle of its break, along the line to its own centre. The slider belongs to the view: it changes no
program and no export, and the history does not record it.

`shared/explosion.js` holds all of it. The pieces come from the file that the export writes (`pieces_glb_with_overlays`), on a worker
of their own. The work starts when a build is complete and the author does nothing, so the first pull finds them.
An edit stops it. While the pieces are apart, the old ones stay on screen until the new ones are ready. A fast
slider of a param shows the pieces of some of its values on the way, and then those of the last one.

The pieces ride on the first part of the break, so a joint and the clock move them. A click on a piece selects the
part that it comes from.

## The x-ray view

The button with the hand opens a cut through the model. The bar has the shape (a plane or a corner), the direction, the
position, the ghost of the removed side, and `whole`: with it on, a click on a part keeps that part whole. The cut face
shows the material that fills the part. The cut belongs to the view: it changes no program and no export.

`src/xray.js` holds all of it, and it loads when the tool opens for the first time. The kernel says which parts are
closed. An open part shows no cut face. The method and its limits are in
[the plan](../agent-plans/2026-12-30-xray-view.md).

## Pictures and films

The export menu saves what the viewport shows, with the cut of the x-ray if it is on.

| Button | File |
|---|---|
| `screenshot .png` | one picture. `no background` gives the model alone, and glass and a ghost stay translucent |
| `capture .gif` | one cycle of the animation, 24 frames, at most 480 px |
| `motion .webm` | one cycle of the animation, 30 frames for each second, at most 30 s |
| `x-ray .webm` | the cut moves from the outside to its place and back, in 4 s; a channel that plays goes on |

`src/film.js` encodes a film frame by frame, so a slow machine gives the same film as a fast one. It needs
WebCodecs, and a browser without it says so.

## Share by URL

`share` computes a link that carries the whole design: source, camera pose,
geometry params, the target consumer profile, and each animation channel's
play state and phase. The payload lives entirely after the `#` — a fragment is
never sent to any server, so a static host and every access log in front of it
never see a shared design's source. It is deflate-compressed and base64url-
encoded, versioned (`#a1.…`), and capped at 8,000 characters; over the cap the
IDE refuses and points at file export instead of ever emitting a truncated
link. A posed rig's joint DOFs travel only when you check "share this pose" in
the share dialog — an ordinary share carries the rest position.

Opening a link never touches your own work: it loads as a transient, read-only
buffer (see "Workspace" above) and the FIRST build of a just-opened link gets a
tighter timeout than your own designs do, because it is source from someone
you may not know — see `src/main.js`'s `SHARE_BUILD_TIMEOUT_MS` comment for the
reasoning. `src/share.js` holds the encode/decode logic and runs unchanged
under plain node, which is what `test/share-roundtrip.mjs` exercises directly.

## Bundled examples

Eight assets ship inside the bundle, inlined at build time
(`import.meta.glob(..., { query: "?raw", eager: true })`), so an example cannot
404, cannot race the first paint, and works from a `file://` URL.

**The set lives in ONE place: the `EXAMPLES` table in
`ide/tools/sync-examples.mjs`.** That script copies the sources into
`ide/src/examples/` and generates the caption manifest beside them, the way
`grammar_freeze/gen_conformance.py` keeps the Rust corpus. Change the table and
re-run `npm run sync-examples`; nothing else needs an edit. `npm run
check-examples` fails when a copy has drifted from the corpus.

The set is PROVISIONAL — plan Q4 in
`agent-plans/2026-08-08-static-serverless-ide.md` is unruled.

## The controls over the viewport

One grid (`#view-over` in `src/style.css`) places the texts and the card of the channels, so no two of them
overlap at any width. In a narrow viewport the card goes below the selection. The card shows only what the model has:
its channels, its variants, its joints. A model with none of them has no card. The **?** beside "channels" tells how they move.

The first view of a design holds the whole model in the part of the viewport that no control covers
(`src/view/free-area.js`). When a panel opens or closes, the view does the same again, until the person moves the
camera. After that it stays where the person put it, also when another design opens.

## The layout on a phone

Below 700 px the editor is the model with a drawer (`src/phone/phone.css`). The drawer is `#editor-pane`:
`src/phone/drawer.js` gives it the height closed, half or full, and its tabs are Agent, Parts, Sliders,
Motion and History. `placeControls` in `main.js` moves `#controls` into the tab Motion and the chat into the
tab Agent. A dot on the tab Agent says that the agent works.

A tap on a part marks it in the model and opens its properties (`showPart` in `main.js`,
`src/phone/part-view.js`): the size, the material, the joint that moves it, the part that carries it, and the
sliders that its declaration names. The tools for move, rotate, scale and paint are there, and not over the
model. The code opens from the menu or from "Show the code".

Each target for a finger is at least 40 px, and `test/browser/phone-and-export.test.mjs` holds this.

## The direct viewport

The viewport and the cells of the variation sheet are DIRECT by default. **settings → Viewport
renderer → As exported (GLB)** shows the model from the bytes of the file, and the browser keeps
the choice. On a phone the setting is in the menu.

The direct viewport shows the same model without a GLB between:

- `BuildSession.realize_three` sends typed arrays and a manifest. The function that packs the
  vertices is the one of the GLB writer, so the positions, normals, tangents and UVs are the same.
- A procedural pattern is a fragment shader, not a raster. `aitna_core::shader` writes it from
  the texture tree. An image, a decal, a flow trace, and a tree with no shader form take the
  bake of the GLB writer. If the driver refuses a shader, each pattern bakes.
- Each geometry, image and material has a key. The core sends only what the viewport does not
  have, so an edit of one part uploads one part.

The GLB viewport shows a build that the direct one cannot, and the status then says "as exported".
There are two cases: a scene that needs more than four UV sets, and a bundle with no build session.
With no WebGL 2 neither viewport works, because Three.js needs it.

It is a VIEW. An export, the staged preview and the CLI use real GLB bytes, with baked rasters.
A bake has a limited resolution, so a fine pattern is sharper in the direct viewport than in the
file. Use the staged preview to see the file. The notes on an exported clip (`W-ANIM-*`) come
with a GLB, so the direct viewport does not give them.

`node ide/tools/viewport-compare.mjs OUT FILE.aitna` takes the pictures of both viewports and
their times. It fails when the model covers fewer than 1000 pixels of a view. `test/browser/direct-viewport.test.mjs` holds the picture and the reuse, and
`test/browser/shader-kernels.test.mjs` holds the shader kernels to those of the bake.

## How the loop works

- **Edit** → debounced wasm `check_module` → lint markers (full checker
  diagnostics, the same envelope `/api/check` returns).
- Valid → wasm `ir_wire` → canonical asset IR (the `aitna/ir.py` wire format)
  rebuilds the controls and pose data, plus a **geometry hash**.
- Hash changed → wasm `realize_glb_with_overlays` rebuilds the meshes in the
  browser. Hash unchanged (param defaults, `animate` lines, joint exprs,
  comments) → **nothing rebuilds**: joints and moving parts pose in the
  client. A channel that changes the shape of a part (`tracks.rebuild`) builds
  the model again at 8 Hz.
- With a service present, a build the wasm realizer refuses falls back to
  `/api/glb` (the warm Blender worker). With no service it does not: the
  refusal is stated in the build pill instead.

- Final frame → wasm `review_module` runs the geometry review at the
  selected lint tier. `pill-review` shows "review running…", and then the number
  of checks that the core did not complete, with the reason of each. No pill means
  a complete review.

Three Web Workers run the same `src/core-worker.js`: a COMPILE worker for
check/IR/tracks, a BUILD worker for realize, and a REVIEW worker for the geometry
review. They are separate because a wasm module is single-threaded — a
seconds-long build sharing the compile worker would stall diagnostics for its
whole run. A newer build stops a review that still runs.
- **Direct modelling**: the right-edge tool rail switches interaction modes —
  select (Q), move (W), rotate (E), scale (R); H toggles the anchor/mount
  handles, Esc deselects. Clicking geometry selects it (amber bbox + props
  panel + source-span highlight in the editor); dragging the gizmo commits a
  span-exact rewrite of the authored literal (`aitna/rewrite.py`) and the
  model rebuilds. Rotate/scale grey out when the selection can't take them.
  The Rust/WASM rewriter is span-exact and works with no service.
- **Learnable-Programming affordances** (worrydream.com/LearnableProgramming):
  hovering a numeric literal in the code probes its role (`/api/probe`: call
  head, arg slot, vector component, owning statement) and draws an in-scene
  dimension line / offset arrow on the affected part — instanced parts light
  up ALL their stamps. Press-and-drag horizontally on any number to scrub it
  (step = the literal's own decimal precision, Shift = 10x finer); the source
  updates live and the model follows through the normal compile loop.
  The Rust probe is parse-only, so it works with no service. The drag is one
  text edit, made when the button goes up; `Esc` returns the first number.
- **Structure tree**: the left pane's bottom bar toggles source and tree views
  independently (either or both, VS-Code style). The tree is the AUTHORED
  structure (the `outline` wasm export, parse-only, so it needs no service):
  one node per source construct — a
  mirrored assembly is one `mirror ×2` node nesting its sub-shape once, never
  per-stamp copies. Clicking a node selects the first stamp in the scene and
  jumps/highlights the authored statement; scene selection highlights back.
- **Posing** runs in `shared/pose.mjs` — the JS port of `aitna/rigmath.py`,
  conformance-tested against `aitna/golden/rigmath_golden.json`
  (`npm test`). Coupled drivers (a param feeding joint DOF expressions)
  interpolate the DOF tables the wasm `channel_tracks` export bakes — the port
  of `service.py::channel_tracks`, graded against it by
  `rust/aitna-core/tests/ide_envelope_equiv.rs`.
- Geometry is loaded ONCE per hash as a rest GLB; the client re-roots each
  part mesh (vertex data is dof-0 world-baked, rotated back from the
  exporter's Y-up) and drives per-part world matrices every frame.

## Layout

- `shared/` — what the editor and the embeddable viewer both use ([shared/README.md](shared/README.md)).
- `site/` and `src/view/` — the demo pages and the viewer `<aitna-view>` ([site/README.md](site/README.md)).
- `src/main.js` — app: editor (CodeMirror 6), viewport (three), controls.
- `src/core-worker.js` — the wasm boundary, in a Web Worker. Two instances: the
  compile worker and the build worker. A variation sheet starts more, for itself.
- `src/sheet/` — the variation sheet: `sampler.js` (pure: a seed to values),
  `engine.js` (the workers), `render-worker.js` (the images), `panel.js` (the view)
  and `agent.js` (the agent's tools).
- `src/history/` — the history. Pure, with no DOM and no storage: `changes.js` (labels and
  differences), `tree.js` (walks and places), `recorder.js` (what makes a version) and
  `file.js` (the file). `history.js` is the API that each view reads, over the one-function
  storage interface of `store.js`. `panel.js`, `compare.js` and `pictures.js` are the views.
  `line-edit.js` (pure) makes the small edits of a model that stands beside others.
  The cases of the pure modules are JSON files in `test/fixtures/history/`.
- `src/view/live-views.js` — several live models on ONE canvas, under one camera. The page has one more
  WebGL context for all of them, and equal parts are shared. It draws only the cells that changed. When a turn is slow
  it draws fewer pixels, and it draws sharp again at the end of the turn. The viewport stands still
  behind the dialog. `shared/clip.js` (pure) gives the place of each part at a time of the one clock, and
  `shared/cell-stage.js` holds the light, the ground and the framing, which the pictures use too.
- `src/workspace.js` — the browser-storage seam for designs.
- `src/share.js` — share-by-URL encode/decode (deflate-raw + base64url); plain
  JS over Web Streams, so it runs unchanged under node
  (`test/share-roundtrip.mjs`) as well as in the browser.
- `src/examples/` — the bundled showcase, copied by `tools/sync-examples.mjs`.
- `src/docs/` — the two bundled reference documents, copied by
  `tools/sync-docs.mjs`, lazy-loaded per tab (`import.meta.glob`, not eager).
- `shared/pose.mjs` — pose engine (rigmath port; keep in lockstep, run `npm test`).
- `src/lang.js` — Aitna CodeMirror language (keep word sets in sync with
  `aitna/vocab.py` / the cheatsheet).
- `test/pose-conformance.mjs` — golden-vector conformance (node, no browser).
- `test/share-roundtrip.mjs` — share-link round trip + measured character
  counts (node, no browser).
- `test/browser/` — focused production-browser regressions with isolated
  storage/pages and shared server/browser fixtures. Add a case here whenever a
  user-visible bug is fixed; assertions should express the broken invariant,
  not screenshot pixels.
- `test/static-smoke.mjs` — the no-service milestone, driven headlessly:
  compile/build/pose/save, export `.aitna`/`.glb`, a share link opened in a
  fresh page, the docs panel.
- `test/visual-smoke.mjs` — desktop and phone screenshot harness; its ignored
  PNGs make responsive-layout iteration inspectable without brittle pixel goldens.
- Service endpoints (the optional half): see the `aitna/service.py` docstring.

## Not yet

Outstanding IDE work (imported sub-shapes in the tree,
motion-path ghosts, param-hover values, the rotate-commit pivot caveat) is
tracked privately, not in this repo. Deliberate v0 cuts still standing:

- Material-channel animation preview (`flow`/emission pulses) — the game
  drives those procedurally; the IDE shows static materials.
- Incremental compile: every edit recompiles the whole shape today (fast
  enough for current assets); a future backend IR could support compiling
  just the changed sub-tree.
- `showSaveFilePicker` (Chromium's native save dialog, overwriting the file a
  design came from) is not wired for either export format — both download as
  a plain anchor click, which works everywhere. It is a pure upgrade, not a
  gap in what export can do.
