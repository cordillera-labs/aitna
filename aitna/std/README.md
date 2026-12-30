# The standard library

Each `*.aitna` file here is a module: `import std "surfaces" as sf` reads `surfaces.aitna`
(op-sem §4.1). DECISIONS, S6, holds the ruling.

- After an edit, run `python3 grammar_freeze/gen_std.py`. It copies the modules into the Rust
  crate, and `aitna.test_import_guard` is red until you do.
- The library is versioned with the language, so a changed look is a reviewed change. Each entry
  needs a sample golden.
- A blind eval round sets the names of an entry and of its parameters before it ships.
- A module cannot read an image file yet. Its directory is virtual, and an image has no place in it.

## Densities

`density:` is in kg/m³. The metals have the typical value of one alloy, from tables of alloy properties (read through a web
search on 2026-12-30; the pages themselves were not open to the machine that wrote this):

| material | alloy | kg/m³ | source |
|---|---|---|---|
| aluminium | 6061 | 2700 | [ASM data, Quickparts](https://quickparts.com/wp-content/uploads/2024/05/Aluminum-6061.pdf) |
| stainless steel | 304 | 8000 | [AIMS density chart](https://aimsindustrial.com.au/blogs/product-guides/material-density-chart) |
| mild steel | 1018 | 7870 | [AZoM](https://www.azom.com/article.aspx?ArticleID=9138) |
| cast iron | grey, class 20 | 7150 | [Engineering Toolbox](https://www.engineeringtoolbox.com/metal-alloys-densities-d_50.html) |
| brass | C26000 | 8530 | [alloy table](https://www.scribd.com/doc/53017404/alloys); one other chart has 8440 |
| bronze | C90700 | 8800 | [Alspi](https://www.alspi.com/alloys.pdf) |
| copper | C11000 | 8890 | [alloy table](https://www.scribd.com/doc/53017404/alloys) |
| titanium | grade 2 | 4510 | [Titanium.com guidebook](https://titanium.com/wp-content/uploads/2018/09/Alloy-Datasheet-Guidebook-09-20181.pdf) |

The woods are dry in air, at a moisture of about 12 %. A real board differs by 10 % or more.

| wood | kg/m³ | source |
|---|---|---|
| black walnut | 609 | [AmesWeb](https://amesweb.info/Materials/Density-of-Wood.aspx) |
| black cherry | 561 | the same |
| red oak, sugar maple | 705 | the same |
| white oak | 753 | the same |
| white ash | 673 | the same |
| eastern white pine | 400 | the same |
| teak | 660 | [Inch Calculator](https://www.inchcalculator.com/lumber-weight-calculator/), average of dry wood |
