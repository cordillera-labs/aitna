# The standard library

Each `*.aitna` file here is a module: `import std "materials" as mat` reads `materials.aitna`
(op-sem §4.1). DECISIONS, S6, holds the ruling.

- After an edit, run `python3 grammar_freeze/gen_std.py`. It copies the modules into the Rust
  crate, and `aitna.test_import_guard` is red until you do.
- The library is versioned with the language, so a changed look is a reviewed change. Each entry
  needs a sample golden.
- A blind eval round sets the names of an entry and of its parameters before it ships.
- A module cannot read an image file yet. Its directory is virtual, and an image has no place in it.

## Limits

- **The rays of a wood have one direction for the whole part**, from the heart of the trunk to the middle of the model. In
  a tree they turn round the heart. You see the difference only on a part that is wide next to its distance from
  the heart. DEFERRED, "Rays that turn round the heart of a trunk", has the trigger.

## Densities

`density:` is in kg/m³. **All numbers here come from the results of a web search (2026-12-30). The pages of the
sources were not opened**, because the network of that machine did not permit it. Compare them with the pages before
the library ships.

The metals have the typical value of one alloy:

| material | alloy | kg/m³ | source |
|---|---|---|---|
| aluminium | 6061 | 2700 | [ASM data, Quickparts](https://quickparts.com/wp-content/uploads/2024/05/Aluminum-6061.pdf) |
| stainless steel (also below `brushed_steel`) | 304 | 8000 | [AIMS density chart](https://aimsindustrial.com.au/blogs/product-guides/material-density-chart) |
| steel | mild steel 1018 | 7870 | [AZoM](https://www.azom.com/article.aspx?ArticleID=9138) |
| cast iron | grey, class 20 | 7150 | [Engineering Toolbox](https://www.engineeringtoolbox.com/metal-alloys-densities-d_50.html) |
| brass | C26000 | 8530 | [alloy table](https://www.scribd.com/doc/53017404/alloys); one other chart has 8440 |
| bronze | C90700 | 8800 | [Alspi](https://www.alspi.com/alloys.pdf) |
| copper | C11000 | 8890 | [alloy table](https://www.scribd.com/doc/53017404/alloys) |
| titanium | grade 2 | 4510 | [Titanium.com guidebook](https://titanium.com/wp-content/uploads/2018/09/Alloy-Datasheet-Guidebook-09-20181.pdf) |

The density of wood depends on its moisture. The values of AmesWeb are for wood dry in air, at a moisture content of 12 %.
The source of teak says only "average dry weight", with no moisture. A real board differs by 10 % or more.

| wood | kg/m³ at 12 % moisture | source |
|---|---|---|
| black walnut | 609 | [AmesWeb](https://amesweb.info/Materials/Density-of-Wood.aspx) |
| black cherry | 561 | the same |
| red oak, sugar maple | 705 | the same |
| white oak (`oak`) | 753 | the same |
| white ash | 673 | the same |
| eastern white pine | 400 | the same |
| teak | 660 | [Inch Calculator](https://www.inchcalculator.com/lumber-weight-calculator/), moisture not stated |
