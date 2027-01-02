# Aitna Canonical Asset IR — Contract

Status: v1, shipped with `aitna/ir.py`: the backend-neutral compiled form of
one Aitna shape, and its versioned JSON wire format. The evaluator's
`_AssemblyGraph` is
compiler-internal scratch state; **this IR is the supported boundary** between
the compiler (parse → check → eval) and every backend (Blender realizer, GLB
export, browser/three.js viewer, tooling).

```
Aitna source ── parse/check/eval ──► AssetIR ── lowering ──► Blender / GLB / web
                                      │
                                      └── asset_to_json / asset_from_json (wire)
```

## The pipeline position

`ir.compile_ir(sd, params, program, base_dir) → AssetIR` evaluates one shape at
a build-time param binding and captures the **fully resolved** asset:

| field          | contents                                                            |
|----------------|---------------------------------------------------------------------|
| `shape`        | shape name                                                          |
| `source`       | provenance: source file path (when the caller passes it)            |
| `param_values` | the param binding this asset was compiled at                        |
| `params`       | declared param metas `{kind, domain, default}`; a choice set of numbers adds `choice_labels`. A param that picks a named thing has `{kind, domain: null, default, options}`: `kind` is `Material`, `Vec3`, `Solid` or `Shape`, `options` lists the names of the options in the order of the source, and `default` is one of them. A consumer that reads `domain` or a number in `default` must accept this form. |
| `channels`     | `animate` channels: name, mode, domain, period, ease *label*, clip  |
| `drivers`      | fan-out `{param → [joint ids it actuates]}` across the assembly     |
| `parts`        | `PartNode`: id, Geo payload, owner joint, attach parent, instance, source_ref, optional placement metadata (`placement_target`, `placement_kind`, `placement_source_ref`) |
| `anchors`      | `AnchorNode`: resolved point/axis/frame/region anchors with source_ref |
| `joints`       | `JointNode`: expanded joint tree (direct + harvested instances), source_ref, optional mount metadata (`mount`, `mount_kind`, `mount_source_ref`). Pose payload: `pivot`, `axis`, `rest`, `dof`, `dof_kind`, `domain`, `cyclic`, `drivers`. `rest` and `domain` are in the unit of the motion: metres, radians, or an arc-length fraction for `travel`. A `travel` joint also carries `path_pieces` (wire 3.0), and `rail_turn` when a pose turned its rail — see below. |
| `instances`    | `InstanceNode`: instance boundaries (stamps of rigged sub-shapes), source_ref |
| `edges`        | `EdgeRec`: every typed relationship (see below)                     |
| `finishes`     | `G.Finish` material targets — EVERY finish painting the assembly: the shape's OWN direct/composition-site finishes AND propagated instanced ones, in override order (instanced/base-priority first, composition-site last). A backend renders appearance from THIS array (sort by specificity `all < part < subpart < side < region`, apply in order) and does NOT re-scan source. Direct-provenance (`faces from`) targets currently carry a provenance stub; embedding evaluated selector geo is deferred to the charting layer. Each entry's `MaterialDef` carries `mid`, the material identity token — see "Material identity" below. |
| `breaks`       | One entry for each `break`: `{"parts": [part id], "with": Fracture}`, the `Fracture` with `child: null`. The parts are whole in `parts`. A producer writes the key only when the list is not empty, and a reader may ignore it. (IR 8.1.) |
| `rangesets`    | One entry for each `rangeset` of the shape, in its order: `{"name", "axes": [axis]}`. An axis is `{"name", "range": [lo, hi]}` or, where the set holds it, `{"name", "at"}`. The name is a joint id or a param. A joint has its values in the unit of its `rest`. A producer writes the key only when the list is not empty, and a reader may ignore it: no geometry and no motion depends on it. (IR 9.0.) |
| `loadouts`     | One entry for each `loadout` of the shape, in its order: `{"name", "values": {param: value}}`. `values` is what a caller gives a build from outside (`--params`): the name of an option as a string, or a number in the form of `param_values`. A param that is not there has its default. A producer writes the key only when the list is not empty, and a reader may ignore it: the parts are those of the build, and no loadout changes them. (IR 9.0.) |
| `skips`        | diagnostics: parts skipped during a non-strict compile              |

Edge kinds (same vocabulary as the evaluator's assembly graph): `attach`,
`part-owner`, `joint-parent`, `instance-parent`, `instance-part`,
`instance-root-joint`, `instance-joint-parent`.

## Invariants

1. **Completeness before lowering.** Every reference inside the IR (edge
   endpoints, `PartNode.owner`, `JointNode.part/parent`, instance parents,
   driver fan-out targets) resolves to a node present in the IR. A backend
   never chases anything outside the document. Enforced by
   `aitna/test_ir.py::test_completeness`.

2. **Projection is pure export.** A lowering/export may *rename, serialize,
   adapt* — it may NOT infer ownership, invent parentage, resolve semantic
   structure, or repair relationships. The flat namespaced export used by
   GLB/Blender is exactly `flat_name(id)` (`::` → `__`) applied to the
   canonical IR, nothing more. Enforced by `test_projection_purity`, which
   asserts the evaluator's flat output equals a pure rename of the IR (parts,
   geo payloads, joints, owners, edges, finishes).

3. **Stable, name-derived ids.** A node's id is its *graph-local* name:
   authored name segments joined by the instance-boundary marker `::`
   (e.g. `cleats::3::run`; combinator copy indices live inside segments, e.g.
   `legs__0__hip` harvested through instance `walker` →
   `walker::legs__0__hip`). Ids survive statement reordering and innocent
   refactors (enforced by `test_stable_ids`); they change only when the author
   renames a node or a copy index changes. The flat `__` spelling is a
   projection and can collide with authored `__`; it is **not** identity.

4. **Determinism.** Same source + same `param_values` → byte-identical wire
   output. Serialization invents nothing (no timestamps, no synthesized ids).
   This is what makes the wire form diffable and cacheable (Phase 4 graph
   diffing builds on it).

5. **No behavior smuggling.** Ease functions cross the wire as *labels*
   (`ChannelRec.ease`), never as callables; backends map labels through
   `aitna.easing`. Geometry payloads are value trees over `aitna/bpy/geo.py`
   dataclasses only — the codec raises on any unknown object type rather than
   silently encoding junk.

6. **Source provenance is declaration-level.** `source_ref` points at the
   authored declaration site (`path`, `line`, `col`, `end_line`, `end_col`,
   `kind`, `name`) for
   direct parts/joints/instances. Harvested `::` members inherit the instancing
   site's part declaration for now, which is enough for mesh-click → source
   highlight even before sub-shape-local spans are threaded through the rig.

## Wire format

`asset_to_json(ir) → dict` / `asset_from_json(dict) → AssetIR`. Envelope:

```json
{ "aitna_ir": 9, "aitna_ir_minor": 0, "shape": "...", "source": "...", "param_values": {...},
  "params": {...}, "channels": [...], "drivers": {...}, "parts": [...],
  "anchors": [...], "joints": [...], "instances": [...], "edges": [...], "finishes": [...],
  "skips": [...] }
```

- **Versioning**: the wire is **`MAJOR.minor`** (glTF-style). `aitna_ir` is the
  MAJOR integer; `aitna_ir_minor` rides alongside.
  - **MAJOR** bumps on a **breaking** change — a field renamed, removed, or
    re-typed, or a change to the *meaning* of an existing field. A decoder
    **rejects a wire whose major differs from its own**.
  - **minor** bumps on an **additive** change — a new *optional* field. A
    decoder of the same major **accepts any minor** and ignores fields it does
    not know, so a newer producer stays readable by an older consumer (the IDE,
    the server, and the wasm build advance on different cadences).

  The golden conformance test (`aitna/test_ir_wire.py`) pins the wire shape:
  any change to the serialized bytes fails the diff, forcing the major-vs-minor
  decision at review time.

  Version history: **2.0** `finishes` carries every finish painting the
  assembly. **2.1** geo `Bevel` nodes carry a `segments` field. A `Bevel` with
  `segments` above 1 and no `sel` on a flat region is `round(r)` of that region: a reader
  takes the exact outline of `aitna_operational_semantics.md` §3.4, and it does not read
  the cut count. **2.2**
  `AnchorNode` gains the region payload (`kind="region"` + the `region_*`
  fields below). **3.0** `JointNode.path` — a sampled polyline — is REMOVED and
  `JointNode.path_pieces` — the travel rail's exact curve — takes its place
  (see the `JointNode` row above). MAJOR because the field is gone: a v2 reader
  given a v3 wire finds no `path` and poses every `travel` joint at the
  identity, which seats the part at the shape origin instead of on its rail.
  That is a mis-render, so the reader must reject on the major. **3.1** a geo
  `MaterialDef` carries `mid`, the material identity token — see
  "Material identity" below. **3.2** a solitary relief's `MeshData` carries
  per-face `spans`, and a relief-sugar finish target's stub carries the relief
  statement's span in the same field — see "Relief identity" below. **4.0**
  the texture-sort release (R16): five incompatible changes in one major — the
  R10 `colour` keys, the `TexOp` node, the image leaf's `decode`/`filter`,
  nullable material channels, and the `Xf.place` mark. MAJOR because a 3.x
  reader would drop a composed channel, ignore a decode, misread a `null`
  channel, and texture a placed copy in the wrong space: each is a mis-render,
  so the reader must reject on the major. See "Texture and material values"
  below, which also gives the explicit 3.x → 4.0 migration. **5.0** the
  texture-sort step 2: `TexOp` gains six operations (`mul`, `add`, `sub`,
  `smoothstep`, `clamp`, `remap`). MAJOR because a 4.0 reader refuses a `TexOp`
  whose `op` it does not know, so it cannot accept any minor that holds one (the
  rule in item 2 below). No field changes: a 4.0 wire is a 5.0 wire under a new
  header. **6.0** the exact value layer (`W-ZFIGHT` Part 2; normative text in
  `aitna_operational_semantics.md` §7.1): an exact value is a tagged
  expression over a closed node set (`rat`, `turns`, `pi`, `sqrt`, `cospi`,
  `sinpi`, `add`, `mul`, `neg`, `inv`). A `Mat4` writes its CHAIN of factors
  (`{"$": "Mat4", "x": [...]}`) in place of `m`; a prim's params, an
  extrude's height and a revolve's angle write their exact values;
  `param_values` writes a rational string; a joint and an `axis` / `frame`
  anchor carry an exact record `x` BESIDE their lowered fields (ruling Q16).
  MAJOR because `Xf` changes meaning: a 5.x reader would read no matrix. A 5.x
  wire is valid 6.0 content, so `migrate_wire` changes only its header. **7.0**
  the geo node `LoftN` (`loft([a, b, c, …])`, see "A loft through three or more
  sections" below). MAJOR because a 6.x reader cannot draw the node. No field
  changes: a 6.0 wire is a 7.0 wire under a new header. 7.0 also has the
  optional key `made` in a provenance target (see "A made face" below), and
  the optional keys `Bevel.faces` and `Edges.span` (see "Flat cuts" below). They
  join 7.0 because no release holds 7.0 yet: incompatible changes gather in
  one major before it ships. The major closed with the CLI release 0.2.0. **8.0** a
  pattern leaf can hold `frame` and `stretch`, `pattern` has the word `rings`, and `TexOp`
  has the operation `phase` ("Texture and material values" below). MAJOR because a 7.x
  reader draws them wrong and reports nothing. A 7.0 wire is an 8.0 wire under a new header.
  The major closed with the CLI release 0.3.0. **8.1** three
  optional keys: `density` of a `MaterialDef`, a weight, `covers` of a finish ("Texture and material
  values" below), and the list `breaks`. An 8.0 reader ignores them and draws the same picture.
  **9.0** has these changes, each MAJOR because an
  8.x reader draws the file wrong and reports nothing. The major
  closed with the CLI release 0.4.0, so a later incompatible change opens 10.0:
  - **The travel rail of a copy** (AF-39). The geometry of a part on the carriage of a posed
    instance no longer holds the pose, and a `travel` joint has the optional keys `rail_turn` and
    `rail_uneven` (see "Travel curves" below). An 8.x reader ignores the keys and rolls the
    carriage of a turned copy wrongly.
  - **The fields of `Sweep`.** A `Sweep` can hold `law`, `up`, `start` and `end` (below), and a `Sweep` with no
    `up` stands in the frame law of op-sem §3.7.1. An 8.x reader draws a straight section with another
    roll. The migration does not turn a profile, so an old sweep on a rail near the vertical can
    stand 90° from the picture that an 8.x reader drew.
  - **The node `Bend`** (below). An 8.x reader cannot draw it.
  - **The faces of each copy** (AF-235). A `normal` region of a finish can hold `copies` and `of`
    (see "The faces of each copy" below). An 8.x reader paints each copy by the direction of the
    first one.
  - **The name of a material** (AF-454). A `MaterialDef` with no `name` has the key `label`, and the
    rule for the name of a GLB material changes (see "Material identity" below). An 8.x reader ignores
    the key and gives the old names, `aitna_finish.004`.
  - **A finish names its part by the id of the part** (AF-431). When the owner of a finish target
    is a part, it is that id: `["part", "arm::stud__dome"]`. An 8.x wire had
    `arm::stud::dome` for a shape inside a shape, which no part has. An owner can also be an
    instance or an array: it stands for each part whose id starts with it and then has `::` or
    `__`. A migration writes the ids.
  - **A joint that a formula drives has its range** (AF-433): see "The `domain` of a joint"
    below. An 8.x wire had `null` there, and a migration leaves it, because the wire has no
    formula.
  - **A mark that wears** (AF-462). `alpha` of the material of a decal can hold a `TextureDef` or a `TexOp`,
    and a leaf of a decal can have a `frame`: it then reads the texture space of the part at the
    point below, and not the footprint. An 8.x reader paints the mark in full.
  - **The turn of a regular polygon** (AF-442). `ngon` and `prism` have an edge along X on the −Y side (op-sem
    §3.1). The node does not change. An 8.x reader puts the first corner at +Y, so its polygons with
    an even number of sides are turned by half a side. An older SOURCE turns too: `|> rotz(pi / n)` on
    a polygon with an even number of sides gives its old look.
  - **A decal of any flat shape.** A mark of a decal can have the kind `region` ("The marks of a
    decal" below), and a mark on a cone, a sphere or the sides of a body has the key `sticker` or `cells`.
    An 8.x reader draws the first as a rectangle, and the others flat.
  - **The order of `(u, v)` on a swept tube and on a ribbon.** `u` goes round or across the profile and `v` along the
    rail (op-sem §3.8). The nodes do not change, and the wire has the placed frames, so a reader has nothing to do. An
    older SOURCE puts its copies and seats in another place, turned by a quarter, with no message: exchange the two numbers of
    `@`, `at:` and `spread:` there, turn the copy back with `|> rotz(90°)`, and write `grid(rows: n, cols: 1, …)` for a `linear` along the rail.
  - **A rail that is an ellipse** (AF-306). An `Arc` in `path_pieces` can have a `u` and a `v`
    that are not unit or not perpendicular, as in the `curves` of a `LoftN`:
    `p(θ) = center + radius·(cos θ·u + sin θ·v)` holds. The speed along such an `Arc` is not
    constant, so a reader must take the length by the arc-length law and not by the angle. An
    8.x reader takes the angle, and the follower is at a wrong place of the right curve.
  - **Named clips.** A row of `channels` has the optional key `clip`: the name of the `clip NAME = { … }` that holds the
    line. Two rows can now have one `name`, each in its own clip. An 8.x reader plays them all together, so one joint
    gets two motions. The key is absent for a line outside each clip, so a program with no clip has the wire that it had.
  - **Sequences.** A `sequence` gives one row of `channels` for each joint or param that it moves. `clip` is its name, `mode` is `once`,
    `period` is its whole length, and `domain` holds the least and the greatest end of a range in it. The row has the key `steps`, a list of
    `{"start", "secs", "clip"?, "mode", "domain", "period", "ease"}` with the times in seconds. The value at `t` is that of the
    last step with `start <= t`, held after its `secs`, and before the first step, the value with which it starts (operational semantics
    §9.3.3). A line of a step with no name has no row of its own, and its step has no `clip`.
  - **`align` is a placement** (AF-492). The `Xf` of `solid |> align(frame)` carries `"place": true`, so the grain goes along with the
    solid. An 8.x wire had no mark there. A migration leaves it, because the wire does not say which `Xf` came from `align`.

  **10.0** is MAJOR because a 9.x reader draws the file wrong and reports nothing:
  - **The corners of a `Sweep`** (AF-523). A `Sweep` can hold `corners` and `pivot` (below). A 9.x reader ignores them. It draws
    each sharp corner with a narrow section, and it draws `corner: pivot` in the same way. A 9.x wire is a 10.0 wire under a new
    header, and a migration adds no `corners`, because the rail on the wire does not say which point is a corner. So a migrated
    sweep keeps its narrow section at a sharp corner, as the 9.x reader drew it: 71 % of the width at 90°. A new compile of the
    source gives the full width.
- **The `domain` of a joint** is `[lo, hi]` or `null`, in the unit of `rest`. It is one of these:
  - the range that the joint or its param declares, for a free joint and for `-> a = open`. A
    declared range that reads a param has its value in this build;
  - for a formula, `-> a = open * 0.5`, the exact range of the formula over the declared ranges
    of the params of the shape that declares the joint. No value is outside, and both ends are
    reached. The range is known where each two parts of the formula that read one param both
    move the result in one direction with it. So it is known where each param occurs one time
    (`sin(scan) * 0.5`), and where the formula is monotone in each param (`a + sin(a)`, `a` in
    `0..1`).

  `null` means "no declared range, or no exact range". A producer never writes a bound that is
  wider than the range. The range is not known for a function that jumps (`floor`, `ceil`, `mod`,
  a comparison), for `atan2`, where a function leaves its domain or a divisor can be 0, for a
  param that has no declared range, takes choices or whole numbers, or has a range that reads a
  param, and for a param that a `where` reads. A pick is such a choice: a formula that reads one
  has no range, also when it reads only a component (`tint.y`). So the range of a formula is the
  same in each build of the shape.
- **Geo payloads** are tagged nodes: `{"$": "Prim", "kind": "box", ...}`.
  Every dataclass in `aitna/bpy/geo.py` participates automatically (the codec
  discovers them by introspection); an INEXACT `Mat4` serializes as
  `{"$": "Mat4", "m": [16 floats]}` and an exact one as its chain
  `{"$": "Mat4", "x": [factor, ...]}` (6.0; a reader multiplies the factors
  exactly and lowers each entry once).
- **A convex hull.** `hull([a, b, …])` is `{"$": "Hull", "items": [<geo>, ...]}`. The items
  keep the order of the text, and a `Group` gives its items. The loose points of the call are
  ONE `Path` at the end of `items`; it has no pieces, because it is no curve. The result is a
  solid, or a flat region when all points lie in one plane (operational semantics §3.6). The
  Python codec of wire 7.0 writes this node already, so it is no wire change. The Rust reader
  refused it before 2026-12-28.

 **The faces of each copy** (wire 9.0). The target of `finish (planar(normal: n) on bank)`, where
  `bank` holds copies, is a `normal` region with two more keys (operational semantics § appearance):

  ```json
  {"kind": "normal", "normal": [nx, ny, nz], "family": false, "copies": [[nx, ny, nz], ...], "of": "bank"}
  ```

  - `copies` holds one direction for each copy, in world space, and `normal` is the first of them. A
    reader uses `copies`.
  - When the copies are the items of ONE part, `copies[i]` is the direction of item `i` of the `Group`
    of that part. When the parts of the copies are parts of the assembly, there is one finish for each
    part, and `copies` holds one direction.
  - `family: false` (`planar`) is the outermost face along the direction, of each item or of the part.
    `family: true` (`faces`) is every face along it.
  - `of` is the target in the source, `bank` or `bank__cap`. The finishes of one statement have the
    same `of`, so a reader can give one verdict for all of them.

  A family whose copies do not turn keeps the form without the two keys.

 **A made face** (wire 7.0). The target of `finish (faces from X(made: bevel))` is
  `{"kind": "provenance", "geo": <X>, "made": "bevel"}`. `made` is `"bevel"` or
  `"round"`: the target is only the faces that this op made on the edges of X
  (op-sem §10). The key is absent when the source has no `made:`. A reader refuses
  another word, because a reader that dropped it would paint all of X.
- **Flat cuts** (wire 7.0). `Bevel.faces: "flat"` says that each of the `segments` cuts
  is a flat face with sharp edges (`bevel(r, segments: n)`, `n` above 1). Without
  it, `segments` above 1 is a `round`: samples of an arc. `Edges.span: [lo, hi]` is
  `edge @ lo..hi`, a part of each selected path by its length, from the end that is
  first in x, then in y, then in z (op-sem §5). `Bevel.sel` is an `Edges` node, or a
  `Group` of them: one cut of all of them. Each key is absent when the source
  does not use it, and a reader refuses another word for `faces`.
- **A loft through three or more sections** (wire 7.0). `loft([a, b, c, …])` is

  ```json
  {"$": "LoftN", "sections": [<geo>, ...], "curves": [[<piece>, ...], ...], "ruled": false}
  ```

  - `curves` holds the exact pieces of each section (`Line`, `Arc`, `QuadBez`,
    `Cubic`) in the frame of this node. Every list has the SAME length, and piece
    `j` of one section goes with piece `j` of the next one, each by its own
    parameter. This is the matched form, after the split at arc-length fractions,
    so a reader needs no arc length. With the formula of
    `aitna_operational_semantics.md` §3.4 it is the whole surface.
  - An `Arc` in `curves` can be an ellipse: `p(θ) = center + radius·(cos θ·u +
    sin θ·v)` holds, but `u` and `v` need not be unit or perpendicular.
  - `sections` holds the authored profiles. A reader needs them for two facts: the
    loft is a capped solid when no section is a `Path` (under its `Xf`s), and the
    end caps are the first and the last one.
  - `ruled` is true for straight walls between two sections.

  Two sections, `loft(a, b)` and `loft([a, b])`, stay the node `Loft` with `a` and `b`.
  A `segment` as a section, or as the `profile` of `Extrude`, `Revolve` or `Sweep`, is the
  `Path` of its two ends. A moved `segment` is the `Path` of the moved ends, with no `Xf`.
- **`Sweep` has six optional fields** (wire 9.0; `corners` and `pivot` wire 10.0). `law` is the table `[[s, k₁, k₂, φ], …]` of the scale and the
  turn of the section along the rail. `up` is the direction that the Y of the profile follows at
  each point of the rail, `[x, y, z]`, in the frame of the rail. `start` and `end` are the exact
  directions in which an open curved rail starts and ends, each `[x, y, z]`; one is absent where the step of the points there
  has the same direction. The two end sections are normal to them. `corners` is the list `[[i, t₀, t₁], …]` of
  the sharp corners of the rail: `i` is the number of the point, and `t₀` and `t₁` are the exact unit directions
  before it and after it. For a closed rail `i = 0` is the seam. `pivot` is true where the profile turns in its
  place at each corner. Without it a corner has a miter (op-sem §3.6, "A corner of the rail"). The rail of a `Sweep`
  has no pieces on the wire, so a reader cannot tell a corner from a step of a curve without this list. A node without these fields holds a constant
  section in the frame of the frame law (op-sem §3.7.1).
- **`Bend`** (wire 9.0) is a solid that goes along a path: `child`, the straight solid; `path`, the exact curve as a
  list of pieces, as in the `curves` of a `LoftN`; `at`, the length on the path at which `x = 0` of the child lies; and
  the optional `up`, as in `Sweep`. Op-sem §3.6, "The bend", gives the map. The pieces and not a polyline are on the wire,
  because the length, the steps of the mesh and the fold all read the exact curve.
- **Canonical shapes on the wire**: tuples encode as JSON arrays; on decode an
  all-numeric array becomes a tuple (Vec and friends), any other array a list.
  Sets (e.g. rig driver sets) encode as *sorted* arrays and stay lists on
  decode. `Finish.target` is re-coerced to a tuple by contract. Round-trip
  fidelity is defined as **re-encode equality**
  (`encode(decode(encode(x))) == encode(x)`), which `test_ir` asserts on real
  assets — not Python object identity.
- **Source refs** encode inline as plain JSON objects:
  `{"path","line","col","end_line","end_col","kind","name"}`.
- **Rewrites are span-exact.** The IDE's direct-modelling endpoints
  (`aitna/rewrite.py`) re-parse the current source, locate the statement a
  `source_ref` names, and walk its AST to the exact literal node carrying the
  requested channel (last `|> move` vector, `rot*` angle, frame basis, pivot
  axis, `@` sample, or a name resolved to its literal `let`). Edits splice new
  numbers over those nodes' parser end-spans; a non-literal target refuses with
  an error instead of pattern-matching for "the last number in the statement".
- **Part placement metadata** is optional and describes the authored upstream
  target for a part's final `|> move …` placement when that target is
  rewriteable from the IDE. `placement_kind ∈ {"anchor","frame","point","vec",
  "path-sample","surface-sample"}` with optional `placement_target`,
  `placement_anchor_kind`, `placement_value`, `placement_basis_u`,
  `placement_basis_v`, and `placement_source_ref`.
- **Anchors** encode as resolved runtime geometry, not AST payloads:
  `{"id","kind","origin","axis?","up?","right?","region_*","source_ref"}` where
  `kind ∈ {"point","axis","frame","region"}` and `axis` is the axis direction /
  frame normal.
- **Region anchors** (wire 2.2). A Surface-valued anchor (`anchor pad =
  planar(normal:(0,0,1)) on plate`, or its restriction `… @ (a..b, c..d)`)
  compiles to `kind="region"` and carries the face on six optional fields:
  - `region_form` — the region's parameterisation. The compiler emits
    `"subsurf"` (a rectangle in chart space). `"disc"` and `"quad"` are
    RESERVED for chart-region forms and are not emitted yet.
  - `region_host` — the part whose chart the region lives on, resolved from
    the selector AST through `let` and `surface` statements. `null` when the
    host is not a named part.
  - `region_u0`,`region_u1`,`region_v0`,`region_v1` — the chart window in the
    ROOT surface's chart coordinates. A full-face port is `0, 1, 0, 1`.
    Nested restrictions compose into root coordinates.

  The type parameter of `Anchor(T)` is INFERRED from the selector, never
  written: `point(…)` / `axis(…)` / a frame projection (`… @ center`) / a
  Surface-valued selector already name the kind.

  **Subsumption rule:** `origin/axis/up/right` hold the region's CENTRE frame
  — the chart sample at the window midpoint (`χ(0.5, 0.5)` of the sub-domain),
  `axis` = the outward normal, `up` = the chart's `t_v`, `right` = `t_u`. A
  frame consumer therefore reads a region anchor unchanged; a decoder older
  than 2.2 ignores the `region_*` fields and sees exactly that frame. On every
  non-region kind the six fields are `null`. An UNCHARTED surface anchor emits
  no node (the pre-2.2 behavior).
- **The marks of a decal.** The target of a flush decal is
  `["region", part, selector]`, where `selector` names the host face and holds the key
  `decal: {"axis", "marks"}`. `axis` is the direction of the axis of a cylinder wall, and `null`
  on a flat face. A layout writes one entry of `marks` for each copy,
  in source order. The fields of a mark:

  | field | meaning |
  |---|---|
  | `kind` | `"disc"`, `"quad"`, or `"region"` for each other flat shape (wire 9.0) |
  | `o`, `n`, `tu`, `tv` | the frame of the footprint: the centre of its box on the face, the outward normal, and its x and y. The frame holds the turn of the shape and of the layout |
  | `hw`, `hh` | half the width and half the height of the box, in metres. A `disc` has its radius in both |
  | `loops` | on a `region` only (wire 9.0): the outline, a list of closed loops of `[x, y]` in the frame of the footprint. A point is in the mark when a ray from it crosses the loops an ODD number of times, so a hole is one more loop and the direction of a loop has no meaning |
  | `radius` | on a cylinder wall only: the signed radius, so that the axis goes through `o − n·radius`. It is negative on the wall of a bore |
  | `sticker` | on a cone and a sphere only (wire 9.0): `{"o", "n", "x", "y", "at"}` and one of `"sphere": R` or `"cone": [r, dr, h]`. `o`, `n`, `x`, `y` are the frame at the ANCHOR, `at` is `[x, y, θ]`, the place and the turn of the footprint in the plane of the sticker, and `r` is the radius at the anchor. The map is in op-sem §3.9 |
  | `cells` | on `tubular on` a swept, lofted or extruded body only (wire 9.0): the part of the mesh below the mark. `s` and `w` are its lines, in metres along the rail and round the section. For each node, `w` first, `at` is its point and `xy` its place in the plane of the sticker. `turn` is `[length of a closed rail or 0, length round]`, `box` the footprint `[s, s, w, w]`, and `place` its `[x, y, θ]` in that plane. A reader interpolates `xy` over a cell. With the key `diagonal`, which a loft has, `xy` is linear on each of two triangles: `1` divides a cell from its first node to the node opposite it, and `−1` the other way |
  | `ztol` | the largest distance of the face from the plane of `o`, for a reader that selects the triangles under a mark |

  The selector of `tubular on` a body is `{"kind": "tubular", "caps", "facing", "rail"}` and can have two more keys.
  `caps` holds the planes of the ends, as `[point, normal]`. `walls` is a list of walls, the selected one first, each `{"cols": n, "at": […]}`:
  the facets, `n + 1` points to a row, a row for each section. `side: [k₀, k₁]` is the range of columns of one side, and
  `k₁` can be more than `n`, past the start of the outline. A reader paints the triangles that lie on the selected facets.
  `rail` is the line of a round pipe, and `null` on another body.

  A reader paints the mark where the signed distance to the outline is above 0, in the plane of
  the development (op-sem §3.9). It must not read a mark at the corners of a triangle: one
  triangle can hold the whole mark.
- **Travel curves** (wire 3.0). A `travel` joint rides a rail. The wire carries
  that rail as its EXACT curve — `path_pieces`, an ordered list of tagged geo
  pieces (`Line`, `Arc`, `QuadBez`, `Cubic`) in WORLD space — never a sampled
  polyline and never a declared sample count (DECISIONS.md, "The wire carries
  pieces only; the canonical sampler is spec text"). The field is `null` on every
  non-travel joint, and on a `travel` joint whose `to:` target has no spine.

  A `travel` joint also has `rail_turn` when the pose of its instance turned the rail:
  the rotation `Q` as nine numbers, row by row. It is a matrix and not a quaternion,
  because a quarter turn is exact in a matrix. A reader poses the
  follower with the orientation `Q · track_z_y(Q⁻¹ · tangent)`
  (`aitna_operational_semantics.md` §5, "The pose of a travel rig"; `rigmath.travel_turn`).
  The key is ABSENT for no rotation. A reader that ignores the key rolls the follower
  about its rail, or yaws it where the tangent is vertical.

  The key `rail_uneven: true` says that a pose scaled a rail that bends by different
  factors. The carriage is then right at the rest pose only. The key is absent otherwise.

  A reader that POSES the joint reads the exact point and tangent of these pieces
  (opsem §5), never a polyline. A reader that needs ONE agreed polyline — to draw
  the rail, to diff two assets — takes the CANONICAL SAMPLING of
  `aitna_operational_semantics.md` §3.7.1. That law is normative and lives in the
  spec, not on the wire: a count beside the pieces would be a resolution number
  in the format's most permanent layer, and a realizer style change would move
  wire bytes again. `pivot` and `axis` stay a derived point and tangent at the
  rest fraction, read from the same exact curve.

  An `Arc` here can be an ellipse, as in `curves` of a `LoftN`: `circle(1) |> scale((1, 2, 1))`
  has `u = (1, 0, 0)` and `v = (0, 2, 0)`. The formula of a point is the same, but the speed is
  not constant, so a reader inverts the arc length by §3.7.1.
- **Material identity** (wire 3.1). A geo `MaterialDef` carries `mid`, a string
  token. It answers ONE question, and a backend needs the answer before it can
  export: **which finishes share one material?**

  A backend gives one material — one GLB material slot, one name — to a SET of
  finishes. Two finishes belong to the same set **if and only if their `mid`s
  are equal**. That is the whole contract:

  - `mid` is OPAQUE. A consumer compares it for equality and never parses it.
    It carries no source position, no ordering and no meaning of its own.
  - `mid` is COMPILE-LOCAL. It identifies a material inside ONE asset IR. Two
    IRs' tokens have no relation, even for the same source file.
  - A producer writes the CANONICAL spelling: `m0`, `m1`, `m2`, … assigned in
    FIRST-APPEARANCE order over `finishes`, visiting each entry's `material`
    before its `cycle` entries. Two producers that partition the finishes the
    same way therefore emit the same bytes. (`ir.py::canonical_material_ids`,
    `compile.rs::canonical_material_ids`.)
  - `mid` is `null` on a `MaterialDef` no evaluator minted — a hand-built
    fixture, or a decoded wire older than 3.1. A backend then falls back to its
    own identity rule.

  **The label** (wire 9.0). A material with no `name:` carries `label`, what the program calls it. All
  entries with one `mid` have one label. The key is absent where the author wrote a `name:`. A label
  says nothing about identity: it does not join two materials, and it does not split one. The producer
  takes the first of these that exists:

  1. The OUTERMOST `let` or `fn` that gives the NEW material. `materials.brushed_steel` is
     `brushed_steel`. `materials.oak(trunk: t)` is `oak`. With `let top_wood = materials.oak`, a `fn`
     makes a new material, so it is `top_wood`.
  2. A `let b = a` of a material that exists is a second name of it, and changes nothing: `a`.
  3. For a texture in a finish, the name of the texture: `finish wall with: tiles` is `tiles`.
  4. For a material that the author writes in the finish, the first part that it paints, `lid_finish`,
     or `lid_inside` where it fills the part under another finish. `::` becomes `__`. `finish all` has
     the first part of the asset. The faces of a relief have no part in their target: `relief_finish`.

  (`evaluator.py::label_materials`, `compile.rs::label_materials`.)

  **How a backend derives the GLB slot NAME.** Each material asks for its `name`, or else its `label`,
  or `aitna_finish` when a wire has neither. The unfinished default is `aitna_clay`, and it asks first.
  Then the materials that have a face ask, in the order of the parts, and in a part in the order of its
  slots. The others come last. When a name is taken, append the lowest free `.NNN` (`.001`, `.002`, …).
  So `oak.001` is in a file only with an `oak`. A consuming engine re-binds a material
  by that slot name, so the derivation is a published contract, not a
  convenience — `aitna/bpy/render.py::_settle_names` and
  `rust/aitna-core/src/finish.rs::Table::settle_names` give the same names. Both key their cache on
  `(mid, uv mode)`.

  **Why the token and not the material's VALUE.** Two `material(…)` calls with
  identical arguments are two materials, and an author who edits one expects one
  slot to change. The value cannot express that, and neither can any function of
  the value. The token can, because the evaluator mints one per `MaterialDef` it
  constructs. The `uv mode` leg of the cache key is separate and stays: one
  material box-projected and chart-projected is two slots, because the texture
  coordinate source differs.
- **Relief identity** (wire 3.2). `aitna_operational_semantics.md` §3.9 states
  the law: a raised mark's faces are the relief solid's boolean provenance, and
  a provenance id is a pure function of the relief statement's SOURCE SPAN. The
  wire carries that span in `MeshData.spans`, so a consumer resolves the faces
  without re-deriving anything.

  Two rules, one field:

  - **Every relief `MeshData` carries per-face `spans`.** `spans[i]` is the
    source span `[line, col, end_line, end_col]` of the relief statement that
    raised face `i`. A region relief of several interacting marks stamps each
    face with its most specific contributing mark; a SOLITARY relief stamps
    every face with its one statement's span. The two paths write the same
    encoding (`evaluator.py::_apply_relief_group`,
    `evaluator.py::_apply_single_relief`).
  - **A relief-sugar finish TARGET is a `MeshData` stub that carries the same
    span.** `finish <mark> with:<m>` and `emboss <mark> … with:<m>` compile to
    `{"kind": "provenance", "geo": <stub>}`, where the stub has empty `verts`
    and empty `faces` and holds the relief statement's span in `spans`. A mark
    that two relief statements raise gives a `Group` of stubs, one span each.

  A consumer resolves the target by span equality: the faces whose stamped id
  matches an id the stub's `spans` name. Because the ids come from the same
  span, a part carrying several reliefs finishes each mark on its own. A
  consumer that resolves the target against the part's whole relief set instead
  paints the LAST finish over every mark (`RESEARCH.md`, "A `finish` on a raised
  mark carries no identity on the IR wire"). The id function is
  `geo.py::prov_id` / `select.rs::prov_id_of_span`.
- **Texture and material values** (wire 4.0). The texture-sort release
  (`agent-plans/2026-10-18-texture-sort-and-mapping-law.md` §8, ruling R16)
  makes five incompatible changes in ONE major. A 3.x reader refuses a 4.0 wire
  at the header, and a 4.0 reader refuses a 3.x wire at the header. Wire 5.0
  (the plan's step 2) adds the operations of item 2 and changes nothing else.

  1. **The `colour` keys (R10).** The `MaterialDef` channel is `base_colour`
     (3.x: `base_color`), and the `TextureDef` field is `colours` (3.x:
     `colors`). The wire word is the source word, so `material(base_colour: …)`
     and `texture(…, colours: […])` write the keys of the same name.
  2. **`TexOp`, the composed texture.** A material channel may hold an
     operation node instead of a leaf:

     ```json
     {"$": "TexOp", "op": "mix", "args": [<a>, <b>, <m>]}
     ```

     `mix(a, b, mask: m)` writes its three operands in that order. Each
     argument is a `TextureDef`, a `TexOp`, a number (a constant scalar) or a
     3-element array (a constant colour). The wire is a TREE: a mask that two
     channels share appears once in each channel. The operations
     (`geo.TEX_OPS`, `geo::TEX_OPS`):

     | `op` | `args` | source | since |
     |---|---|---|---|
     | `mix` | `[a, b, m]` | `mix(a, b, mask: m)` | 4.0 |
     | `mul` | `[a, b]` | `a * b` | 5.0 |
     | `add` | `[a, b]` | `a + b` | 5.0 |
     | `sub` | `[a, b]` | `a - b` | 5.0 |
     | `smoothstep` | `[t, lo, hi]` | `smoothstep(t, lo, hi)` | 5.0 |
     | `clamp` | `[t, lo, hi]` | `clamp(t, lo, hi)` | 5.0 |
     | `remap` | `[t, lo, hi]` | `remap(t, lo, hi)` | 5.0 |

     `lo` and `hi` are numbers. The writer folds no constant: every number of
     the source expression is its own value node, so `0.5 * (0.4 * t)` is two
     `mul` nodes, never one with `0.2`. The per-sample meaning of each `op` is
     operational semantics § appearance ("The ring operations and the point
     functions"); `texbake::sample_node` and `grammar_freeze/texture_equiv.py`
     implement it. A reader REFUSES a `TexOp` whose `op` it does not know, and
     the refusal names the op; it never renders a fallback (`ir.geo_from_json`,
     `AssetIR::from_wire`). A new operation therefore takes a new major.
  3. **`decode` and `filter` on a `TextureDef`.** Both fields are always
     written. `decode` is the ELABORATED decode of an image leaf: `"srgb"` or
     `"linear"`, stated by the author or inferred from the leaf's uses in its
     file (R15); it is `null` on a pattern leaf. `filter` is the reconstruction
     between samples, `"linear"` (the default) or `"nearest"` (R6). A
     consumer reads the image values through `decode` and reconstructs between
     samples through `filter`, whatever slot the leaf feeds. A consumer whose
     slot reads bytes one fixed way (a glTF texture slot) reports a leaf whose
     `decode` differs from that reading (`W-TEX-DECODE`).
     **`frame`** is a field of a pattern leaf only: `[origin, normal, up]`, three vectors
     in the object space of the part, the last two unit and orthogonal (operational
     semantics, "A stated frame"). **`stretch`** is a number above 0 on the same leaf. The
     wire holds each key only when the author states it. **`rings`** is a new word of
     `pattern`, and **`phase`** a new `op` of a `TexOp`, `args: [leaf, field]`, whose leaf is a
     `wave` or a `rings` pattern. A reader that does not know them refuses `phase`, but it
     draws the first three WRONG and says nothing: it ignores the two keys, and it reads an
     unknown pattern as `gradient`. That is why 8.0 is a major.
  4. **Nullable material channels.** A `MaterialDef` channel the author did not
     state is `null` (the value `∅`, plan §6). `material()` and
     `material(metallic: 0)` are two different values on the wire. A consumer
     that needs a number reads the material through `complete`
     (`geo.complete`, `geo::complete_json`), which replaces each `null` channel
     with its entry in the one defaults table (`geo.MATERIAL_DEFAULTS`,
     `geo::MATERIAL_DEFAULTS`). `emission`, `normal` and `flow` have no
     default and stay `null`. A completed material is also a valid 4.0
     material.
     `density` is no channel. A `MaterialDef` has the key only where the author
     wrote it: a number in kg/m³, more than 0. It has no default, and
     `complete` does not add it, because a reader must not guess a weight. A
     reader that does not know the key draws the same picture. (IR 8.1.)
     `inside:` is not on the wire. The producer lowers it to two entries of
     `finishes` with one target and one specificity: the material that fills the
     part, then the look with `"covers": true`. The key is there only where it is
     true. A reader paints the two in order, and reads the weight from the first.
     (IR 8.1.)
  5. **The placement mark `Xf.place`.** An `Xf` that PLACES its child (an
     instance pose, an `attach` seat, a stamper copy, an `align`) carries `"place": true`.
     A modelling transform (a `|> move` pipe inside a part's definition)
     carries no `place` key; the wire never writes `"place": false`. A
     realizer maps a texture through the texture-space position
     `p_tex = M_tex·p`, where `M_tex` composes only the UNMARKED transforms:
     a placement carries the grain with the copy (R13), and a modelling
     transform does not (R18).

  **Migration.** `ir.migrate_wire(data)` (Rust: `AssetIR::migrate`) upgrades
  a 3.x to 9.x wire to the current wire on an explicit call. A 4.x to 9.x
  wire takes the new header and nothing else: 5.0 only added operations, a 5.x
  wire is valid 6.0 content, 7.0 only added the node `LoftN`, 8.0 only added
  to the patterns, 9.0 added the fields of `Sweep` and the node `Bend`, and an 8.x wire has no `rail_turn`, so a 9.0 reader poses it as an 8.x reader does. 10.0 added the corners of a `Sweep`, so an older sweep keeps its narrow section. A copy of a shape with a
  `travel` joint keeps the old error in such a file; a new compile repairs it. A finish on the faces of
  copies also keeps the directions that the 8.x compiler wrote.
  For a 3.x wire it writes the current header,
  renames the two keys, and gives each `TextureDef` `filter: "linear"` and a
  `decode`: the decode its channel implies for an image leaf (`base_colour`
  and `emission` read `srgb`, a scalar channel reads `linear`; an image
  outside a channel takes the R15 default `srgb`), and `null` for a pattern
  leaf. A 3.x wire could carry an image only when its decode was the one its
  slot implies, so this recovers the decode exactly. The materials stay
  completed, because a 3.x wire wrote every channel and does not record which
  ones the author stated. No `Xf` gets a `place` mark, because 3.x did not
  record placement: a migrated file reads every transform as modelling, as a
  3.x reader did. The migration test (`aitna/test_ir_wire.py::_test_migration`,
  `rust/aitna-core/tests/wire_migration.rs`) holds three frozen 3.x fixtures
  in `aitna/golden/ir_wire_3x_fixtures/`. Each migrated fixture must equal the
  fresh compile of the same asset after two removals: every `place` mark,
  and every `null` of an unstated channel (the 4.0 material is completed).
  It also holds two frozen 4.0 fixtures in `aitna/golden/ir_wire_4x_fixtures/`;
  each migrated 4.0 fixture must EQUAL the fresh 5.0 compile. The 6.0 fixtures in
  `aitna/golden/ir_wire_6x_fixtures/` must EQUAL the fresh compile.
- **Seat hosts.** A seat places one part on a host part. `PartNode.attach_parent`
  names the host of the seat that survives relation resolution. The recorder does
  not depend on the statement that produced the seat. Three producers exist:
  - an `attach` statement;
  - a seating `joint … by:`;
  - a distribution site with a host — `grid`/`linear`/`ring`/`radial`/`scatter`
    with an `on` clause, or `place` handed frames laid on a host.

  For a distribution site, the compiler resolves the host part from the site's
  host evidence (the same walk the geometry review uses). When exactly one named
  part results, the compiler records it three ways: the `InstanceNode` carries it
  as `parent_part`, the compiler emits the `instance-parent` edge, and each
  copy's root part (a part with no internal seat) carries it as `attach_parent`.
  When the evidence names zero or several parts, the compiler records nothing.
  A surviving `attach` or seating joint on the same part wins over the site host.
  The layout takes the seat of its host (operational semantics section 5, "A face
  carries a layout"). The site host changes joint parentage and part ownership in
  one case: the evidence is a port that a joint inside an instance moves ("A port
  carries").
- **Floats** are written at full precision (round-trip fidelity beats
  prettiness). Consumers must not compare floats textually.

Emit from the CLI: `python -m aitna.cli FILE.aitna --ir`.

## Instance-context records (OPT-IN authoring overlay)

A distribution stamps one authored body many times. The IR names each result —
`heliostat_field::0__1__reflector` is a real part id — but it does not say WHY
that copy is where it is. `compile_ir(..., instance_records=True)` adds one
`InstanceRecord` per realized copy, with the bound binder values, the generated
placement frame, and the arguments the copy passed into the sub-shape.

The overlay is **explanation, not model semantics**. It has three rules:

1. **It is opt-in at the compile entry point.** The author re-authors nothing;
   a caller that wants the explanation asks for it.
2. **It never reaches the default wire.** `asset_to_json` writes the
   `instance_records` key ONLY when the list is non-empty, so a default compile
   emits the bytes it emitted before the overlay existed. The overlay therefore
   takes NO wire minor.
3. **It never changes geometry, rig behavior, or node identity.** A consumer
   that drops the key loses no model information.

One record carries: `path` and `parent_path` (the copy's address, below);
`host` (the seat host, below); `provider` and `frames_provider` (the combinator
head, and the frame generator inside a `place`); `ordinal` and `count`;
`frame_placed`; `binders[]`
(`{name, sort, role, value}`, `role` being `ordinal` or `frame`); the generated
frame and the applied pose, each as `origin` plus the `right`/`up`/`normal`
basis vectors; `callee` and `call_args[]`
(`{name, sort, kind, value, vector, from_default, source_ref}`); and the
`source_ref` / `frames_source_ref` / `call_source_ref` spans.

**The path is the copy's address.** A `part` statement contributes its name, a
copy contributes its ordinal, and the two join by the IR's own naming law — a
part segment ends in `::`, an ordinal joins with `__`. So the copy
`heliostat_field::1__5` owns the parts `heliostat_field::1__5__pedestal` and the
rest. Nesting composes: a distribution inside an instanced sub-shape extends the
enclosing copy's path (`tiles::1__studs::2`). Where a distribution produces plain
geometry, the copy owns no part and the path is an address only.

**`host` is the seat host of the record's part statement.** The compiler
resolves it by the "Seat hosts" rule above: a surviving `attach`/seating joint's
host first, else the distribution site's host. The value is a graph-local part
id in the path's own scheme, qualified by the enclosing copy path (top level:
`float`; inside copy 1 of instance `tiles`: `tiles::1__float`). It is null when
no single host resolves. The resolution is static — a bare joint whose seat only
the evaluated target sort reveals does not reach the overlay.

`binders[].sort` reports what the author declared, and is null on an
unannotated binder.

**`binders[].role` follows the ordinal law** (`DECISIONS.md`, "The closure binder
names what the PROVIDER supplies"): the record reports what the provider bound,
never what the annotation asked for.

A port reproduces the records under the same three rules. `aitna-core` does:
`compile::compile_static_recorded` is its opt-in entry, and
`rust/aitna-core/tests/instance_records_equiv.rs` grades every corpus shape's
records BYTE-exact against the reference. The design, the survey of where each
datum lives, and the field-by-field table are in
`agent-plans/2026-08-11-closure-context-and-derived-bindings.md` §15.

## What is deliberately NOT in v1

- **Meshes.** Geometry crosses as the Geo value tree, not tessellated
  triangles. A browser backend either lowers the tree itself or asks a
  geometry service (warm Blender, `WARM_BLENDER_DESIGN.md`) for a mesh cache
  keyed by the part's encoded geo. A `mesh-ref` payload alternative is the
  planned extension point when that cache exists.
- **Baked animation.** The IR carries channels + the joint tree + driver
  fan-out (what `build_manifest` pioneered); pose sampling stays a pure
  function of these (the pose-function extraction is the next Phase-1/2
  slice). Baked clips remain an export-time product (GLB `--clip`).
  An export with no `--clip` list has the clip `loop`. When a channel is `once`, all `once`
  channels go into a second clip, `once`, which ends with the longest of them. glTF 2.0 does not
  define loops, so that animation has `extras: {"aitna_playback": "once"}`: the player starts it
  together with `loop`, does not repeat it, and holds its last pose. A `--clip` whose channels are
  all `once` has the same mark. A `--clip` that mixes the two kinds gets a note and no mark.
  For a target that reads material channels, the same rule makes the clips `material` and
  `material_once`. A material property that both kinds drive is in both clips. The two exporters
  (`aitna export glb` and `aitna/bpy/export.py`) write the same mark; `export.py` has no
  material clips.
  A program with `clip NAME = { … }` (operational semantics §9.3.1) has one animation for each clip, by its name and in the
  order of the program: first the clips of the shape, and then those of its instances, `INSTANCE__CLIP`. After them come `loop`
  and `once` for the lines outside. The player starts `loop` together with each other animation. A clip that plays one time has the
  mark `aitna_playback`, and `I-ANIM-ONCE` says if its last pose is its first one. Each animation but `loop` holds at rest each joint and each part that it does not move, except those of `loop`.
  So no pose of one clip is left in the next. For a target that reads material channels, the material lines of a clip are in the
  animation of that clip. A `--clip` list takes the place of the clips of the program.
- **Sub-shape source structure.** Instances are *boundaries with provenance*,
  not nested documents; parts/joints arrive pre-harvested and namespaced. If a
  future editor needs the unexpanded tree it reads the AST, not this IR.
- **Coupled DOF expressions.** `JointNode.rest` is the magnitude at
  `param_values`; re-evaluating a coupled expression at a *different* driver
  value still requires the evaluator (`dof_values`). This keeps arbitrary
  expression semantics out of backends; the pose-function work will define the
  sampled/derived contract a runtime consumes instead.

## Consumers and the transition plan

Today `build_manifest` (rig-only view) and the `--ir` CLI are the readers.
Phase 2 makes the Blender realizer consume `AssetIR` instead of the flat
tuples; Phase 3 adds the web/three.js lowering as the neutrality proof. Both
must treat this document as the definition of what they may assume — anything
a backend needs that is not in the IR is a gap in the IR, not a license to
peek into the evaluator.
