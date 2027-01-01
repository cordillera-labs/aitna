# The shader text of the viewports

The folders follow the stages of the pipeline: `surface` is the material at a point, and `view` is what only the editor
shows. [`rust/aitna-core/src/shader/README.md`](../../../rust/aitna-core/src/shader/README.md) has all stages, what one
hands to the next, and the patterns.

A file holds a text that is a piece of its own. The lines that join it to a material of Three.js stay beside that
material (`three-target.js`, `changed-parts.js`, `src/xray.js`). The files are JavaScript, because Node imports them in
the unit tests with no bundler.
