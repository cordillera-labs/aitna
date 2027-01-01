# What the editor and the viewer share

The editor (`ide/src/main.js`) and `<aitna-view>` (`ide/src/view/`) use these files. A file here imports
only `three` and other files of this folder, and a unit test holds that rule (`test/unit/view.test.mjs`).

| File | Does |
|---|---|
| `session-worker.js` | the worker side: one compile serves the model, the motion, the bake and the pieces |
| `worker-client.js` | the page side of a worker: a time limit for each request, and a new worker after a crash |
| `three-target.js` | makes the scene from a snapshot of the compiler, and keeps the parts that did not change |
| `instant.js` | sliders that need no build: the function of the slider gives the places and the materials |
| `pose.mjs`, `clip.js` | the pose of each part from the joints, and the motion of the clocks |
| `params.js` | a parameter as a control: its kind, its limits, its options and its random value |
| `slide.js`, `slider-link.mjs` | the track of a slider, and the sliders that move together |
| `picks.js` | a parameter that picks a named thing |
| `loadouts.js` | the named sets of values of a program, and the row of buttons for them |
| `busy.js` | the sign that the compiler works |
| `changed-parts.js` | the glow of the parts that a change made new |
| `explosion.js` | pulls the pieces of a `break` apart |
| `pace.js` | fewer pixels while the picture moves, on a machine that is too slow for all of them |
| `studio.js`, `cell-stage.js` | the light, and many small views on one canvas |

A file that only the editor needs stays in `ide/src/`. An example is the search for the face under the pointer.
