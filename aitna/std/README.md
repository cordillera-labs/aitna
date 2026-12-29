# The standard library

Each `*.aitna` file here is a module: `import std "surfaces" as sf` reads `surfaces.aitna`
(op-sem §4.1). DECISIONS, S6, holds the ruling.

- After an edit, run `python3 grammar_freeze/gen_std.py`. It copies the modules into the Rust
  crate, and `aitna.test_import_guard` is red until you do.
- The library is versioned with the language, so a changed look is a reviewed change. Each entry
  needs a sample golden.
- A blind eval round sets the names of an entry and of its parameters before it ships.
- A module cannot read an image file yet. Its directory is virtual, and an image has no place in it.
