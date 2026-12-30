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

`density:` is in kg/m³. **Two web searches gave these numbers (2026-12-30), and the second one did not use the first.
Nobody opened the pages**, because the network of the machines did not permit it: a number here is what the search
showed of the page. The numbers of one row agree within 1 %.

The metals have the typical value of one alloy:

| material | alloy | kg/m³ | sources |
|---|---|---|---|
| aluminium | 6061 | 2700 | [ASM data, Quickparts](https://quickparts.com/wp-content/uploads/2024/05/Aluminum-6061.pdf) |
| stainless steel (also below `brushed_steel`) | 304 | 8000 | [AIMS density chart](https://aimsindustrial.com.au/blogs/product-guides/material-density-chart); other charts have 7930 |
| steel | mild steel 1018 | 7870 | [AZoM](https://www.azom.com/article.aspx?ArticleID=9138); a chart for carbon steel has 7850 |
| cast iron | grey, class 20 | 7150 | [Engineering Toolbox](https://www.engineeringtoolbox.com/metal-alloys-densities-d_50.html); another table has 7190 |
| brass | C26000 | 8530 | [AZoM](https://www.azom.com/article.aspx?ArticleID=6341), [Concast](https://www.concast.com/c26000.php) |
| bronze | C90700 | 8770 | [Concast](https://www.concast.com/c90700.php), [Aviva Metals](https://avivametals.com/products/c90700-tin-bronze-sae-65) |
| copper | C11000 | 8890 | [AZoM](https://www.azom.com/article.aspx?ArticleID=6312), [Copper Development Association](https://archive.copper.org/publications/newsletters/innovations/2001/08/intro_fac.php) |
| titanium | grade 2 | 4510 | [Titanium.com guidebook](https://titanium.com/wp-content/uploads/2018/09/Alloy-Datasheet-Guidebook-09-20181.pdf); AZoM has the same |

The density of wood depends on its moisture. The values are for wood dry in air, at a moisture content of 12 %. The first
source of teak says only "average dry weight", with no moisture. A real board differs by 10 % or more.

| wood | kg/m³ | first source | the Wood Database, 12 % moisture |
|---|---|---|---|
| black walnut | 609 | [AmesWeb](https://amesweb.info/Materials/Density-of-Wood.aspx) | [610](https://www.wood-database.com/black-walnut/) |
| black cherry | 561 | the same | [560](https://www.wood-database.com/black-cherry/) |
| red oak | 705 | the same | [700](https://www.wood-database.com/red-oak/) |
| sugar maple | 705 | the same | [705](https://www.wood-database.com/hard-maple/) |
| white oak (`oak`) | 753 | the same | [755](https://www.wood-database.com/white-oak/) |
| white ash | 673 | the same | [675](https://www.wood-database.com/white-ash/) |
| eastern white pine | 400 | the same | [400](https://www.wood-database.com/eastern-white-pine/) |
| teak | 660 | [Inch Calculator](https://www.inchcalculator.com/lumber-weight-calculator/) | [655](https://www.wood-database.com/teak/) |
