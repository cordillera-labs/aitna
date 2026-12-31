# The language docs: small pages, search, and "features together"

**Status:** DIRECTION from Alex, 2026-12-30: "A fully properly searchable doc, like nested folder of markdown
documents for all the different features would be very useful for agent authors", and "a docs entry for interesting
interactions specifically". The layout below is a proposal and can change. Not built.

## 1. The gap

- One file, `spec/aitna_cheatsheet.md`, holds the reference: 2,271 lines, about 25,000 words. An author reads all
  of it, or misses the line that it needs.
- Nothing holds what features do TOGETHER. Example: a board with a pocket, an inlay in it, one wood grain
  through both, and a break. The crack shows the layers and the grain in each cross section. No one designed that. It
  follows from: a part is a solid, a grain is a function of position, a crack is a cut. An author who does not
  see it does not try it.

## 2. The folder

    docs/language/
      index.md          one line for each page: the map that an agent reads first
      start/            the first shape, the units, how to read an error
      shapes/           solids, flat shapes, paths, sweep, loft, revolve, hull, text
      combine/          union, difference, weld, smoothmin, bevel, round, shell, fracture
      place/            move, attach, ports, frames, radial, linear, grid, mirror, on a surface
      motion/           joints, animate, linkages, the reviews
      materials/        material, patterns, grain, wear, decals, finish and its targets
      controls/         param, choices, where, fn, import, a parts library
      export/           GLB, detail, clips, pieces, what an engine reads
      together/         features together (§3)
      errors/           one entry for each code: the cause, the repair, a before and an after

A page fits one screen: what it is in one sentence, the smallest program, its picture, the rules, the usual
mistakes with their codes, and links. A header gives `title`, `summary`, `heads`, and `also` — the words
that an author from Blender, OpenSCAD or CadQuery would search ("chamfer", "boolean", "array", "rig").

## 3. Features together

A page here holds: the picture; the complete program, short; the features that meet; WHY it works, from the rule
of each one; what to change next; and where it stops. First pages:

1. An inlay that breaks: pocket + inlay + one trunk of wood + `break`.
2. A cut through a solid grain: bevels and dovetails that show the end of the rings.
3. A linkage that repeats: a leg as a `fn`, a mirror, a phase for each copy.
4. A choice that carries its joints: turrets on one port.
5. A pattern on a path: an ornament that follows the edge of a table and closes with no seam.
6. A slider that moves a whole design: one param into many proportions, with `where` as the limits.
7. Wear that knows the shape: edges, cavities and height as inputs of a material.

Each program here is also a test of the composition. A page that no kernel builds is a defect of the kernel, not a
page to leave out.

## 4. Rules that keep it true

- CI checks each program with both checkers and builds it. A picture is made from its program by a script.
- Each head of `vocab.SIGNATURES` and each diagnostic code has a page or an entry, or CI fails. Signature lines
  are generated from the table.
- One fact has one home. `spec/` stays normative. A page explains and links.
- A page does not describe a feature that is not on main.

## 5. Search

- `aitna docs sweep twist` prints the best pages, and `aitna docs materials/grain` prints one. The pages are in the
  binary, so it works offline and matches the version.
- An error of the CLI, and of the IDE, names its page. `tools/docs/check.py` knows the pairs: each tested mistake
  has a code and a page.
- The agent in the IDE gets two tools, search and read, in place of the whole sheet in its prompt.
- People search on the site, from the same files. An `llms.txt` points agents to the index.

## 6. The cheatsheet

It stays until a blind eval shows that the folder is at least as good. Two groups of cold authors, Haiku and Sonnet,
get the same tasks: one with the sheet, one with the index and the search. Compare correct programs, tokens read and
errors. Then the sheet can become a short core that is generated or cut by hand.

## 7. Order

1. The page format, the CI checks, the index, and the whole path for one section (`materials/`) plus two pages
   of `together/`. Show it to Alex.
2. The other sections, from the cheatsheet, section by section.
3. The CLI and the IDE tools. 4. The eval. 5. The site.

## 8. State

- 2026-12-30: step 1 is in #148. The eval of round r59 (36 cold authors): of 12 points for the pictures, Sonnet
  has 12 with the pages and 8 with the sheet, Haiku 7 and 4, with a third of the text. One author for each cell.
- The two tools of the IDE agent are built on `feat/agent-docs-tools`. The sheet stays whole in the prompt until a
  run of the real agent shows that the index and the tools are at least as good.
- The tab for people in the IDE comes after `shapes/` and `place/`.
