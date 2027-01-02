# Aitna Cheatsheet (agent-facing)

Aitna is a typed geometry DSL: a program **denotes a 3-D form** (a `shape { … }`
of named `part`s). This is the standalone reference for *writing* Aitna. The
checker (`python -m aitna.cli FILE`) certifies a program is valid; aim for zero
errors. A worked example is at the end.

**Scope: the minimal but COMPLETE language surface you need to write Aitna well.**
Complete, so an author never has to guess a spelling — which makes this longer
than one screen, and that is correct. Minimal, so it stops at what an author acts
on: it is not an exhaustive account of the operational semantics, and it does not
describe implementation detail an author does not need. Full detail is in the
cited sections.

**Materials, textures, wood, glass, wear, decals and `fracture`: read the pages of
[docs/language/index.md](../docs/language/index.md) first.** They are short, and each has a program that
works. If you cannot open them, read the section "Materials & textures" near the end of this file. One read may stop before it.

If you cannot find an answer here that an author needs, that is a defect in this
document — fix it here, or file it in `AUTHORING_ISSUES.md`.

### The algebra in one paragraph

A program **denotes a form**; backends interpret the same program as mesh / SDF /
scene graph (§2). Every value is a `Shape` of one **sort** (its dimension)
carrying a **capability row** (what lower-dim structure it exposes). Operators and
combinators are **typed maps** over these; well-typed composition is closed — an
order-sorted algebra (§3). DOF come only from explicit `param`s; nothing has
hidden state (§3.8, §12).

### Delimiters (one bracket, one meaning)

```
(a, b, c)   vector / tuple — fixed-arity coords (Vec3/Vec2):  move((0,0,1)), at:(0,0,0.35)
[a, b, c]   list — variable ordered collection:  group([a,b]), polygon([p0,p1]), emit [x,y]
            one name has ONE declaration in a file, a shape or a block: a second `part body` is E-BIND
            one number is no vector: `move(1)` and `frame(normal: 1)` are E-SORT (`scale(2)` is a uniform size)
            `[…]` vs `(…)`: same role you LOOP → list; distinct roles you NAME → tuple (type may vary in either)
            NO SUBSCRIPT — `x[k]` is refused; see "Why there is no indexing" below
<a, b, c>   choice set — enumerated param domain:  count in <3,4,6>
a .. b      range — continuous interval:  distance in 1.4..2.0,  path @ 0.2..0.6
            first-class VALUE: bind it (`let dom = 0..tau`) and reuse in any domain
            (`param x: angle in dom`, `-> a: angle in dom`, `animate x loop over dom`).
            Endpoint arithmetic: two ranges add/subtract (`dom - trim`, same kind), and a
            range scales/divides by a scalar (`dom * 0.5`, `span / 2`). Inline literals
            parenthesize before an op: `(0..1) - (2..3)`. `..` is loosest, so `0..tau/2`
            stays endpoint arithmetic. A driven `over` range goes AFTER the mode word.
1e-05       a number with an EXPONENT, the same exact value as `0.00001`; also `1.5e3`, `2E+3`. The
            exponent is a whole number from -300 to 300, glued to the digits
N%          RATIO literal — `20%` = 0.2 (a `Ratio`, not a bare scalar). Self-documents a fraction
            inline: `@ (20%, 50%)`, `spread:(20%,20%)`, `ratio in 0..1 = 25%`, ranges `0..100%` /
            `20%..80%`. (`%` must GLUE to the digits; there is NO infix modulo — a spaced `20 % 3`
            errors. For modulo use `mod(x, n)`.) Infix arithmetic is `+ - * /` (e.g. `width / 2`,
            `h * 0.5`), usable in any size/coordinate expression.
{ … }       block / closure — shape bodies, `of` lambdas:  of { f: Frame -> … }
( … )       also grouping (one expr) and calls (name(args)) — disambiguated by content
```

### Sorts — and what produces each (`Shape` = any of these; subtyping = capability-subset)

`Shape` is a real, CHECKED annotation: `let x: Shape = …` accepts any GEOMETRIC
value (`Solid`, `Surface`, `Path`, `Point`, `Frame`, `FrameSet`, `Group`, `∅`)
and refuses a number, a `Material`, a `Texture`, an `Ease`, a `String` or a
`Bool` with `E-SORT`. Use it when a `let` or a `fn` accepts several sorts and
you still want the non-geometric ones refused. It is a family, not a sort — you
never see `Shape` in a diagnostic's "got …" position, only the concrete sort.

```
Solid(3)      cube(s) | cube((x, y, z)) · box((xmin,ymin,zmin), (xmax,ymax,zmax)) · cyl(radius, height)
              ⚠ `box` takes two CORNER POINTS, not W/D/H — `box(0.6, 0.4, 1.2)` is WRONG (a scalar in a
                corner slot is E-SORT). For a sized W×D×H box use `cube((0.6,0.4,1.2))`. (Primitive args
                are sort-checked: a number for radius/height/size, a point for a box corner — E-SORT otherwise.)
              cone(radius_base, height, [radius_top]) (radius_top optional & trailing → frustum) · prism(sides, radius, height)
              sphere(radius) · halfspace(normal:(0,0,1), at:(0,0,h))
                (halfspace fills the side the normal points INTO — keeps points p with (p−at)·normal ≥ 0;
                `∩` it to cap/crop, e.g. sphere → dome, tilt the normal for a slanted shear.
                Also accepts a plane arg: `halfspace(plane(normal:…, at:…))`, a
                `let` name of one, a Frame or an axis; any other arg is refused)
Surface(2)    disc(radius) · quad(width, height) (square: quad(s)) · ngon(sides, radius: center to CORNER) · polygon([a,b,c])   (filled 2-D; disc/quad/ngon are CENTRED on the origin, polygon takes its points verbatim)
              A regular polygon stands on a FLAT EDGE: `ngon(n, r)` and `prism(n, r, h)` have an edge along X on the −Y side.
                So 3 and 5 have a corner at the top (+Y), 4 stands as a `quad`, 6 has corners on ±X, 8 has flats on ±X and ±Y.
                The flat sides are at `r * cos(pi / n)` from the centre. For another turn write `|> rotz(pi / n)`.
              annulus(inner, outer)   (flat ring; sugar for `disc(outer) ∖ disc(inner)`)
              sector(radius, a0, a1)   (filled pie slice; `sector(r, a0, a1) ∖ disc(i)` = annular-sector ray)
Path(1)       circle(radius) · rect(width, height) · polyline([(x,y,z),…]) · catmull([p,q,r]) · elbow(from:a, via:c, to:b)
              arc((cx,cy,cz), radius, a0, a1)   (open circular arc — the 1-D counterpart of sector)
              an open HOOK / J-curl is a swept partial arc stood upright — the gap is the mouth:
              `(sweep(disc(0.017)) along (arc((0,0,0), 0.09, 0, tau*0.65))) |> rotx(0.25◌)`
              polyline = FACETED (straight segments between points); catmull = SMOOTH spline THROUGH them.
              The render follows: cyl/sphere/catmull/revolve/round SHADE smooth, prism/ngon/polygon/polyline/bevel
              keep their facets. A row of separate `loft`s keeps an edge at each section; `loft([a, b, c])` has none.
              Path prims lie in the local XY plane (like the Surface prims) — `circle`/`rect`/`arc`
              are flat in XY, so `sweep(disc(r)) along (circle(R))` gives a torus already lying flat.
              A Path is an OUTLINE, not a renderable surface — a `part` that is a bare Path
              warns W-PATH-PART (a genuine path renders to nothing; `circle`/`rect` want the
              filled sibling `disc`/`quad`). A `part` that is a number, a vector, a material, a place
              or a list `[…]` is E-SORT: write `let`, `anchor` or `group([…])`. Give a Path a body: `disc`/`quad` for a fill, or
              `sweep <profile> along` it for a tube. Conversely a filled Surface as a sweep
              RAIL (`along (disc …)`) notices N-RAIL-SURFACE (only its rim is used → `circle`).
              Points may be COMPUTED, not just literals: `catmull([(r*cos(0),r*sin(0),0), (r*cos(t),r*sin(t),h), …])`
              builds a parametric helix from a `param r` — wire your params into the point list, don't hardcode.
              ALL path constructors are Framed (have a tangent), so any of them is a valid `sweep … along` rail.
              CLOSED vs open: a path is CLOSED when its last point ≈ its first (return the loop to its
              start) — `travel` then WRAPS around it; an open path CLAMPS at the ends. (`circle`/`rect` are
              already closed loops; a `polyline`/`catmull` is closed only if you repeat the start point. A closed
              `catmull` is smooth there too, so it does not matter which point you start with.)
              length(path)   the ARC LENGTH of a path, a number: the distance along it, not between its ends. For each
              path, also a wiggly `catmull` and a scaled one, and exact (no mesh). A board that fits an arc:
              `cube((length(bow), 0.02, 0.05))`. ONE path: a group, a list or a solid is E-SORT. For one edge of a box
              write `length((∂ top) ∩ (∂ front))`; the rim of a `cyl`/`cone` works too, another edge is E-CAP.
              segment(a, b)   (a straight 2-point edge — the 1-D handle `axis(segment(a, b))` wants)
              `axis(…)` reads a segment, inline or by name (`let ln: Path = segment(a, b)` … `axis(ln)`), or a
              direction `(x, y, z)` through the origin. A solid, a curve or a number is E-SORT.
Point/Frame   point(0,0,0) · frame(origin:(0,0,1), normal:(0,0,1), up:(0,1,0))
FrameSet      ring(count:6, radius:2)          Group   group([a,b])      ∅   empty Solid
```
Argument order is fixed (`cyl(radius, height)`, `cone(radius_base, height)`, `box(min, max)`), and
every size has a full-word name that also works: `quad(width: 1, height: 0.6)`, `|> extrude(height: 0.3)`,
`|> thicken(thickness: 0.02)`, `|> shell(thickness: 0.04)`, `|> offset(distance: 0.02)`, `|> revolve(angle: tau)`.
Give a size by position or by name, never both. **An argument that a call does not know is E-ARG, never
ignored**, and the message gives the legal names. **`cube(s)` / `cube((w,d,h))` is CENTRED on the origin** (spans
±w/2,±d/2,±h/2) — like `cyl`/`cone`/`prism`/`sphere`, and UNLIKE `box` (two explicit
corners). So a part's local origin is its geometric centre; to seat a face flush on a
mount, model it with `box((…,0), (…,t))` so its back sits at the origin instead. The round
analogue of a centred `cyl` is `disc(r) |> extrude(h)` — a cylinder grown up from a base at
the origin (see the flush-seat note under Seating for using it as a mount host).
**The world is Z-up: XY is the GROUND plane.** Everything flat — `disc`, `annulus`,
`circle`, `rect`, an `arc`, an `extrude` base — is born LYING on the ground with its
face/normal up `+Z`. **The front of a model looks along `+Y`**: previews show that side. An upright feature (a wheel, a dial face, a hanging hook's C, a
chain link's ring) lives in a VERTICAL plane: author it flat in XY, then stand it up
with `|> rotx(0.25◌)` (face → `-Y`; a wheel on a Y axle; `-0.25◌` → `+Y`) or `|> roty(0.25◌)` (face →
`+X`). `travel` maps a part's `+Z` onto the path tangent, so a ring whose plane should
CONTAIN the chain/rail gets the same `rotx(0.25◌)` first.
`cyl`/`cone`/`prism` are CENTRED on the origin with their axis up
`+Z`; to lay one along `+X` use `|> roty(0.25◌)` (NOT `rotz`, which spins it about
its own axis and leaves it vertical), along `+Y` use `|> rotx(0.25◌)`. (A joint
anchored on `part @ axis` then tracks whichever way the part actually points.)
`cube`/`prism`/`cone`/`cyl`/`box` are full
`Solid{Faces,Edges}`; `sphere` is a bare `Solid` (no
faces/edges to select). The core solids (`cube box cyl cone prism sphere`) also
take **colon-named** args for clarity, in any order — `cyl(radius:0.3, height:1)`,
`cone(radius_base:0.5, height:1.2, radius_top:0.2)` (taper optional), `box(min:(…), max:(…))` —
equivalent to the positional form (E-ARG on an unknown name, a doubly-filled slot,
or wrong count).
ONE uniform rule across the whole language: **a named argument always uses a colon
(`name:value`); a bare word is a positional value.** This holds for primitives AND
combinators — `cyl(r, 1)` passes the variable `r` positionally; `ring(count:6, radius:2)`
and `ring(6, 2)` are equivalent. (There is no space-form `name value` named-arg
syntax.) `of`/`with` introduce element blocks.

### Transforms — positional (radians; `45°` = `deg(45)` = 45° AS radians); rotations also take `about:`

```
move((x,y,z))                cube(1) |> move((0,0,1))          translate (a shape, path, surface or
                             frame; a POINT moves with `v + d`, and `v |> move(d)` is E-SORT)
rotx(a) · roty(a) · rotz(a)  cyl(0.3, 1) |> rotz(0.125◌)       rotate about ONE axis (a in radians)
rotate(a, (x,y,z))           part |> rotate(pi/2, (0,0,1))      rotate angle a about axis VECTOR (x,y,z)
   … , about: <point>        part |> move(p) |> rotz(a, about: center)   PIVOT for any rot*: `origin` (the
                            default, stated — silences I-PIVOT) · `center` (the part's own centroid — rotate
                            IN PLACE) · any point expression. Refused on move/scale/align.
rotate(a, <frame>)           lid |> rotate(deg(30), hinge_seat)  rotate about the frame's AXIS LINE
                            (pivot = F.origin, axis = F.normal — the same (pivot, axis) a joint reads;
                            "seat here, tilted a off the face normal" is one call, no trig)
scale((x,y,z))                part |> scale((1,1,2))            one factor, or one for each axis
                            scales the LENGTHS too: extrude(1) |> scale(0.5) is 0.5 high, and a bevel shrinks.
                            To keep a length, write it after: scale(0.5) |> bevel(0.01)
                            transforms act on ANY geometry value — a Path too:
                            circle(0.021) |> scale((1, 1.9, 1)) is an ellipse rail (an oval link's sweep path)
align(<frame>)            arm |> align(dock @ center) pose AT a frame (orient +Z→n̂ AND translate), NO parenting
```

There is **no** `rotate axis:… angle:…` form — rotation is `rotx/roty/rotz(angle)`
(one axis) or `rotate(angle, (x,y,z))` (arbitrary axis: angle + an axis VECTOR, grouped
like `move`/`scale` — NOT bare scalars, and not the word `x`, which only `mirror` takes), or `rotate(angle, <frame>)` (axis line from the
frame). The ONE named arg a rotation takes is `about:`; any other `name:` argument on a
transform is an error. The angle arg's SORT is checked: a `Distance`/`Length`/`Ratio`-
sorted value (a declared `param d: distance`, etc.) is E-SORT ("rotation takes an
angle") — a bare Scalar or an `Angle`-kind value both build fine; a fraction needs
an explicit turn (`rotz(frac * tau)`).

⚠ **`rot*` pivots about the WORLD ORIGIN** — a rotation after a `move` swings the
moved part on an arc (advisory `I-PIVOT`). To rotate an already-placed part in
place, write `about: center` — it pivots on the part's own centroid at that point
in the pipeline. `about: p` is exactly the pre-centering idiom
`move((-px,-py,-pz)) |> rot(a) |> move((px,py,pz))` (that manual spelling stays valid —
`about:` says the same thing in one call, and the checker can see the intent).
Do not reach for `spin` here: `spin` is a JOINT (a rig DOF), not a transform.

**Aligning to a FRAME** (a `surf @ (u,v)`, a `pivot`, a `part @ center`) — three ops, by intent:
- `part |> move(<frame>)` — translate to the frame's POSITION only; **discards orientation**
  (`move` is a translation; `rotate(angle, <frame>)` ROTATES about the frame's axis line —
  it does not seat the part at the frame). Use for a symmetric / already-oriented part.
- `part |> align(<frame>)` — the GEOMETRIC seat: orient the part's `+Z` → the frame's normal
  AND translate onto it, as a pure transform — **but the part stays INDEPENDENT** (no parent/child
  edge). This is a resting POSE (`arm |> align(dock @ center)`: the arm sits on the dock but
  isn't carried by it; it keeps its own joints/animation).
- `attach <part> to:(<frame>)` — the same geometric seat AND makes the part a CHILD of the target
  (tree membership: it rides the target when the target moves/animates; a STATEMENT, not a pipe).
Rule of thumb: `move` = position; `align` = position + orientation, standalone; `attach` =
position + orientation + parenting. There is no `move |> rotate` composition to reach for.

⚠ **Rotating a rigged instance rotates its JOINT AXES too** (anchors ride the transform —
that's what keeps a posed limb's hinge on the limb). The trap: hand-placing radial copies
with DIFFERENT flip rotations (`rotx(0.5◌)` for north, `roty(0.5◌)` for east) gives each copy a
differently-oriented hinge plane — the copies visibly swing in different planes. The idiom:
apply ONE canonical tilt/flip, then place copies with `rotz` (which spins the whole assembly —
axes and geometry together — about the up axis):
`tendril(…) |> rotx(pi - tilt) |> rotz(-0.25◌) |> move((x, 0, z))` — every copy keeps the same
local swing plane, rotated to its compass position.

### Capabilities — what gates each (the op that needs/adds/drops it)

(How each op transforms the whole row — the preserve/drop/add table — is §3.3.)

| facet | example — needs / adds / drops |
|---|---|
| `Faces` | `surface`/`loft`/`faces(s)` need it · `smoothmin` has none |
| `Edges` | `edges(s)` → `[Path]` · selective `bevel` needs it |
| `Planar` | `extrude`/`fuse`/`inset` need it (a flat region) |
| `Closed` | `extrude` profiles & `fill` need it; for `loft`/`sweep`/`revolve` it picks seamless-tube vs open-sheet (SORT picks Surface vs Solid, §sweeps) · `∂ closed = ∅` |
| `OneSided`/`TwoSided` | `disc` is OneSided · `quad … \|> double_sided(front:a, back:b)` (names 2 sides; survive `thicken`/`extrude` as the slab's 2 faces — bind materials by name); of a Solid it is E-SORT |
| `Framed` | `sweep … along p` needs it (E-CAP) · `path @ t` → Frame when Framed, a bare point when not |
| `Uniform` | `place`/`radial` output → `InstancedMesh` |

### Operators (each with a minimal example)

```
∪ ∩ ∖   slab ∖ cyl(0.2, 1)               booleans — two Solids→Solid, or two coplanar Surfaces→Surface
        the same as functions: `union(a, b, …)` `intersect(a, b)` `difference(body, hole1, hole2)` ≡ `body ∖ hole1 ∖ hole2`;
        two or more values, no list and no named argument; also `body |> difference(hole)`. There is no infix word:
        `a union b` is an error. ∩ binds tighter than ∪ and ∖. A blend is `smoothmin(a, b, k:)`
▷       disc(0.5) ▷ extrude(0.2)         pure value→value pipe. Spellings: `▷` (canonical) ≡ `|>` (ASCII twin) ≡ `⧐`
        the pipe is the LOOSEST operator: `bed ∪ kerb ∪ rail |> bevel(0.004)` bevels the WHOLE union
        ("build everything, then transform"); pipe ONE operand with parens: `plate ∪ (boss |> move((0.05,0,0)))`
∅       empty Solid                      bottom / identity for ∪
∂       ∂ box → Surface{Closed} (shell)  ·  ∂ surf → Path · ∂ path → endpoints · ∂∂x = ∅ · the same as a function: `boundary(box)`
@       circle(1) @ 0.25 → Frame   ·  path/tube @ t → Frame at arc-fraction t (+tangent; @.5=midpoint)  ·  path @ 0.2..0.6 → sub-Path
        the part of a path is a path: a rail, a profile, a `travel` track. For a part of a tube cut its rail: `sweep(p) along (rail @ 0.2..0.6)`
```

A line that starts with `|>` continues the statement above it; a line that
starts with an infix operator (`∪`, `∖`, `∩`) does NOT — the parser closes the
statement at the newline and reports an error on the operator. Parenthesize
the whole expression to break a boolean chain across lines instead:

```
let a: Solid = sphere(1)
  |> move((0,0,1))                 # continues — `|>` may open a line

let b: Solid = (sphere(1)
  ∩ half())                        # `∩`/`∪`/`∖` need the wrapping parens
```

### Build ↑ (raise dim) / extract ↓ (lower dim)

```
# DIMENSION-RAISING SWEEPS (extrude/sweep/revolve/loft) all key on SORT, NOT closedness:
#   a Path PROFILE (an outline: circle/rect/polyline) → a Surface (wall/shell)
#   a Surface PROFILE (a filled region: disc/quad/…) → a Solid
# Want a SOLID cylinder/rod/torus? sweep the FILLED disc; `circle` gives the hollow shell.
extrude   disc(0.5) |> extrude(0.3)            LINEAR sweep (+Z): disc(Surface)→Solid; circle(Path)→tube SHELL; open path→fin wall
thicken   panel |> thicken(0.02)               Surface→Solid (give a sheet solid thickness — a slab). Surface ONLY.
revolve   prof |> revolve(tau)                 lathes the profile about world +Z. PROFILE PLANE = XZ (x = radius
            from the axis, z = height); disc(Surface)→Solid of revolution; an OPEN Path silhouette→an open
            lathed sheet (vase wall — `thicken` for a rim); a CLOSED Path loop→a WATERTIGHT lathed shell
            (circle→torus). Its sort is Surface, so no boolean takes it. For a Solid, `fill` the loop first.
            ⚠ NEVER use `polygon`/`disc`/`quad`/`ngon` as a revolve profile (→ W-REVOLVE-FLAT): they are built
            FLAT in the XY plane and `polygon` FORCES the z of every point to 0 — a non-zero (or non-literal)
            z is REFUSED outright (E-POLYGON-FLAT), not silently dropped. A literal `(x,y,0)` states the
            planarity and stays legal, as does a bare 2-tuple.
            Author the
            profile as a `polyline`/`catmull` of `(radius, 0, height)` points in the XZ plane — these KEEP z. A
            CLOSED loop of points lathes a wall with an inside and an outside: trace the outer wall up, across the
            rim, the inner wall down, and along the floor. For a floor with no hole, start and end on the axis. An
            OPEN silhouette lathes a bare sheet (add `|> thicken(t)` for a wall). E.g. a cup that is a Solid:
            `polyline([(0,0,0),(0.06,0,0),(0.06,0,0.09),(0.053,0,0.09),(0.053,0,0.012),(0,0,0.012),(0,0,0)]) |> fill |> revolve(tau)`.
loft      loft(profA, profB)                   two profiles, joined by a STRAIGHT wall. BOTH filled
            Surfaces → capped Solid; two closed loops with at least one Path outline → uncapped tube; two OPEN Paths → an open SHEET
            (`thicken` for a panel). TOPOLOGY must agree (both open, or both closed loops) else E-CAP.
            Filled sections in ONE plane have no volume (E-ARG): `quad(w, h)` lies flat, so `|> rotx(90°)` makes it a wall.
            `loft(disc(0.4), disc(0.2) |> move((0,0,1)))` = solid frustum; `loft(circle(…), circle(…))` = a shell band;
            `loft(railA, railB) |> thicken(0.02)` = a panel between two curves.
          loft([a, b, c, …])                   ONE SMOOTH surface THROUGH all sections, in list order (a `catmull` across them):
            a hood, a hull, a vase. Same sorts: all filled → capped Solid; all closed with a Path → tube; all open Paths → sheet.
            `loft([rib(0), rib(0.4), rib(0.9)]) |> thicken(0.012)` = a panel that curves both ways.
            `loft([disc(0.4), disc(0.6) |> move((0,0,0.5)), disc(0.3) |> move((0,0,1))])` = a vase body.
            `loft([a, b, c], ruled: true)` = STRAIGHT walls with an edge at each section, still ONE body.
            Do NOT chain `loft(a, b)`, `loft(b, c)` for a curved body: that is a row of flat bands, with caps inside a solid.
            Space the sections EVENLY: very unequal distances overshoot. Write the list out IN the call — a name for a list, `map(…)`, a third
            profile by position, and `smooth:` are E-ARG.
            A section is a Path, `disc`, `quad`, `ngon`, `polygon` (concave too) or `sector`, with or without `|> round(r)`.
            No hole and no boolean of regions (E-CAP). Mix them freely; CLOSED sections LINE UP by themselves:
            `loft([quad(0.6), disc(0.3) |> move((0,0,0.5)), quad(0.4) |> move((0,0,1))])` = a square-round-square duct, no `rotz`.
            `loft([quad(1, 0.6) |> round(0.1), quad(1.2, 0.7) |> round(0.25) |> move((0,0,0.5)), …])` = a body with rounded corners.
            Corner joins corner when all sections have the SAME corners. For a sharp section between rounded ones, write `quad(…) |> round(0)`.
            A small `rotz` of a section with corners (less than half a corner step) stays a twist; a larger one lines up again.
            A `rotz` of a `disc`/`circle` changes nothing.
            WHICH POINTS JOIN (open Paths): give both the same number of pieces and corner k joins corner k. With unequal
            counts, the corners of each path land on the other one at the same fraction of the length.
bridge    bridge(solidA, solidB)               ZERO-DOF connector: seals a wall between two BUILT SOLIDS' nearest usable
            flat faces → ONE WATERTIGHT solid spanning both. NO profile/face args (that's the point — the link derives from the two
            solids' poses, adds no tunable DOF). Pipe elbows / linking subassemblies:
            `bridge(cyl(radius:0.1, height:0.5), cyl(radius:0.1, height:0.5) |> move((1,0,0)))`. Args must be SOLIDS
            (E-SORT on a Path/profile — use `loft` to skin between PROFILES). A curved-only solid (a bare sphere,
            no flat face) can't be a bridge endpoint. (loft joins two PROFILES you supply; bridge auto-picks faces on two SOLIDS.)
sweep     sweep(disc(0.05)) along railPath     disc/quad/…(Surface)→Solid tube (annulus → HOLLOW pipe); circle(Path)→tube
            SHELL; open Path profile (segment/polyline)→ruled ribbon. Rail is always a Path. An OPEN profile
            → an open ruled SURFACE (ribbon): a `segment(a, b)` or an open `polyline`/`catmull` swept along a bent rail
            (e.g. `sweep(segment((-0.5,0,0), (0.5,0,0))) along (catmull([…]))`) → a curved fin/shroud you can then `offset`.
            THE TUBE MUST FIT THE BEND: a closed profile wider than the rail's turn radius folds the tube through
            itself, and the realizer REFUSES it (the message prints the rail's tightest turn radius). Widen the bend
            or narrow the profile — a `catmull` through tight control points turns much harder than it looks.
            A TUBE MAY RUN INTO ITSELF: turns of a coil that overlap, or a knot, give ONE solid. You write no `∪` for it, and
            `I-SWEEP-MERGE` tells you that it happened. That is information: leave it if you want the overlap.
            A SHARP CORNER of a `polyline` rail is a miter, as in a picture frame: the bar keeps its full width. Two other forms:
              sweep(quad(0.1, 0.02), corner: pivot) along rail        the profile stops and turns about the rail: a round outside. Needs a filled profile
              sweep(quad(0.1, 0.02), corner: fillet(0.2)) along rail  the rail gets an arc of radius 0.2 at each corner, as a bent pipe has
            A leg that is too short for its miter is an error, and `corner: pivot` or a `fillet` is the repair. A curved rail has no corner.
            An arc uses `radius * tan(turn / 2)` of each leg (`radius` itself at 90°); a leg with less than that is an error too.
            A SECTION THAT CHANGES along the rail: `scale:` and `twist:` take a function of the position `s`, written as a closure.
              sweep(disc(0.05), scale: { s -> 1 - 0.7 * s }) along rail              one factor: it gets thinner
              sweep(quad(0.1, 0.02), scale: { s -> (1 - 0.5 * s, 1) }) along rail    a pair: X and Y each have a factor
              sweep(quad(0.1, 0.1), twist: { s -> pi * s }) along rail               the angle, in radians: half a turn in all
            `s` is the position on the rail, 0 at its start and 1 at its end, a fraction of the length (as in `rail @ s`). The scale acts first, in
            the plane where you draw the profile (X and Y, the rail goes through its origin), and the twist then turns the result about
            the rail. A scale of 0 at an end closes the solid in a point; inside the rail it is an error.
            WHERE THE PROFILE STANDS: a rail that starts within 25.8° of vertical keeps the profile as you drew it from above and tilts it
            with the rail, and a flatter rail has the Y of the profile up. So a sweep straight up is `extrude`. After the start the section
            turns only as the rail bends. On a flat rail, and with `up:`, the X of the profile points to the LEFT of the travel (X = Y × travel):
            `quad(w, h) |> move((w / 2, 0, 0))` puts the whole bar on the left of the rail. `rail @ s` and `frame(normal: n)` follow the same rule.
            SAY IT YOURSELF: `sweep(p, up: (0, 1, 0)) along rail` keeps the Y of the profile toward that direction along the WHOLE rail. Write it when one
            line makes steep AND flat rails (a slider, copies, a `fn` for struts): without it the profile jumps (W-FRAME-JUMP). A rail
            that runs along `up:` somewhere (a loop, a climb to vertical) is an error; a `frame` takes `up:` too.
            `twist: 30°` with no closure turns the whole profile by 30°. On a closed rail the last section must be the first.
            THE SWEEP OF A POINT is a path, so a helix is `sweep(point(0.2, 0, 0), twist: { s -> 5 * tau * s }) along rail`, and a spring is
            `sweep(disc(0.02))` along that. A disc that stands off the axis and turns is NOT a spring: its sections stay normal to the rail.
bend      cube((0.98, 0.024, 0.05)) |> bend(along: bow)     a STRAIGHT solid bent along a path: a chair bow, a glulam beam, a bent rod.
            Make it along X: its X goes along the path, x = 0 lies at the MIDDLE of the path, and the line y = z = 0 lies on it. Its Z has
            the place that the Y of a `sweep` profile has: up, on a flat path. `up: (0, 0, 1)` states it, as in `sweep`.
            It does not stretch: `cube((length(bow), 0.024, 0.05))` ends with the path. A longer solid goes on straight, with a note.
            THE GRAIN FOLLOWS: a wood or another solid pattern bends with the solid. On a `sweep` it goes straight through, as in a
            piece that is sawn from a plank. Cut holes, tapers and bevels BEFORE the bend, on the straight solid.
            An error: a path that turns tighter than the solid is thick, a path with a corner, `planar on` the result.
fill      fill(outline) |> extrude(0.02)     the flat region in a CLOSED path that lies in one plane: `circle`, `rect`, or a
            `polyline`/`catmull` that repeats its first point at the end. So ONE curve gives the plate and its rim:
              let outline: Path = catmull([a, b, c, d, a])
              part plate = fill(outline) |> extrude(0.02)      part rim = sweep(disc(0.005)) along (outline)
offset    gear2d |> offset(-0.02)              Solid→Solid (Minkowski) / Surface→Surface (NOT field-gated):
            flat region grows its outline in-plane; a curved sheet (ribbon) shifts along its FRONT normal (parallel surface):
            a positive `d` moves to the front, a negative `d` to the back
round     cube(1) |> round(0.05)               fillet-all (global counterpart of selective bevel)
          quad(1, 0.6) |> round(0.1)           a FLAT region: every corner becomes an exact arc of radius r. Then use it anywhere:
            `quad(1, 0.6) |> round(0.1) |> extrude(0.05)` = a plate with smooth vertical corners. `quad`/`ngon`/`polygon` (concave too).
            Holes are fine: `(quad(1) ∖ quad(0.3)) |> round(0.05)` rounds the outline and the hole. Round BEFORE a `∪`/`∩`,
            and before a `∖` that cuts the edge: `(quad(1) |> round(0.1)) ∪ disc(0.6)`; the other order is E-CAP.
            `bevel` of a flat region does NOTHING (W-BEVEL-FLAT): use `round(r)` for its corners, or `bevel` after `extrude`.
            E-CAP too: a `sector`, and an r larger than the edges can hold (a `quad(width, height)` takes at most half its smaller side).
shell     cube(1) |> shell(0.04)               hollow a Solid to an even-thickness wall. Solid ONLY (a Surface has no
            interior — `shell <Surface>` is E-SORT → use `thicken` for thickness, `offset` for a parallel wall)
faces     faces(plate) → [Surface]    edges(plate) → [Path]
            There is no index: name a face by its normal, `faces(s, normal:(0,0,1))` = the +Z face(s) of any solid.
            A raised sheet on a face = MAP over the faces: `map(faces(s, normal:(1,0,0))) of { f: Surface -> f |> thicken(0.02) }`.
            The faces of a solid look outward, so `thicken` adds outside it. The bare `faces(…) |> thicken(…)` is E-SORT.
section   section(solid, plane(normal:(0,0,1), at:(px,py,pz)))   the flat cross-section where the plane cuts the
            solid → a planar Surface (then extrude/thicken it). `at:` is OPTIONAL — omit it and the cut goes through
            the solid's CENTRE; `plane` carries the cut normal (and optional point).
hull      hull(a, b, c)  ·  hull([a, b, c])  ·  hull(…, flat: true)     the tightest CONVEX shape around everything in it (cf. weld, which
            keeps concavities). Items: solids, flat shapes, paths and points, in any mix; a group or a list is fine too.
            A cylinder from two discs, a cone-like duct when they differ, a rock from points:
              hull([disc(0.5), disc(0.5) |> move((0, 0, 1))])      →  Solid, the same as cyl(0.5, 1), standing on z = 0
              hull([(0,0,0), (1,0,0), (0,1,0), (0.3,0.3,1)])       →  Solid
            A SLOT: all items in one plane give a flat Surface, so extrude it:
              hull([disc(0.2), disc(0.2) |> move((length, 0, 0))]) |> extrude(0.1)
            Flat = each z is a NUMBER in the text, and all are the same (a param in x or y is fine). With a param or a tilt in z it is a
            Solid, and points that end up in one plane are then a build error. Say `flat: true` there, for a flat Surface in any plane:
              hull(disc(0.2) |> move((0, 0, height)), disc(0.2) |> move((1, 0, height)), flat: true) |> extrude(0.1)
            Also in a `fn` whose item is a `Surface` argument, and for a tilted triangle: `hull(p1, p2, p3, flat: true) |> thicken(t)`.
            Its front looks UP (+z; +y when it is vertical), so `extrude` and `thicken` grow that way.
            Without it: draw the slot in z = 0, then move or turn the hull.
            Points inside the hull have no effect.
            No `halfspace` (cut a solid with it first), no Frame.
```

`offset`/`round` are **sort-polymorphic, not field-gated** — offsetting one shape
(B-rep Minkowski / 2-D contour / SDF `f(x)−d`) is native to every backend, so it
works on a plain `cube` or a 2-D profile, not just field solids. `round(r)`
fillets every edge (global `bevel`); `offset(-d)` insets; `shell(t)` hollows a Solid.
**`offset` of a Surface keeps it a SHEET** (never slabs it — that's `thicken`): a flat
region grows/shrinks its outline in its own plane, and a curved sheet (a swept
ribbon) shifts one-sided along its normals (a parallel surface). `round` of a Surface
still needs it Planar (a curved sheet has no in-plane edges to fillet).

**Thickness ops — one job each (don't confuse them):**

| want | op | sorts |
|---|---|---|
| give a thin sheet solid thickness | `thicken(t)` | Surface → Solid (slab, grows along the sheet's FRONT) |
| hollow a solid to an even-thickness wall | `shell(t)` | Solid → Solid |
| shift a sheet to a parallel copy / grow a solid | `offset(d)` | Surface or Solid |

**A sheet op grows along the sheet's FRONT normal; a negative value grows to the back.** The front of
a sheet is `∂p₁ × ∂p₂` (right-handed). For a `revolve` of an open meridian it is `θ̂ × ∂meridian`: an
UPWARD meridian (z rising) faces OUTWARD, a DOWNWARD meridian (a bowl traced rim to floor) faces
inward and up. So `vase_profile |> revolve(tau) |> thicken(0.02)` grows outward from the profile, and
`thicken(-0.02)` grows inward. The front is the same for `+tau` and `-tau`. A CLOSED revolve faces
outward. Decide the side by the meridian direction, not by the look of the result.

`thicken`/`shell` both FILL the thickness solid; only `offset` leaves a parallel GAP
(a second wall). For a hollow, reach for `shell` — don't hand-roll `outer ∖ inner` of
the same shape (that's an uneven wall on angled faces and triggers **I-HOLLOW**, which
points you back to `shell`).

### Selecting faces & edges (by meaning — never an index or a literal coordinate)

```
planar(normal:(0,0,1)) on s       a flat face, named in the host's OWN frame ((0,0,1) = its
                                  top); the chart carries the tilt, so the SAME selector MOUNTS
                                  and FINISHES the identical face however the host is turned —
                                  never hand-compute a world normal (a real face's local normal;
                                  an off-axis (1,1,0) on a box names no face → paints nothing)
faces from notch                  a CURVED face a boolean made (provenance) → Group(Surface).
                                  X must NAME the operand (a `let`/part) — provenance keys on its
                                  identity, so bind it first (an inline `faces from (halfspace(…))`
                                  selects nothing → E-BIND). `finish (faces from cutter)` on a
                                  region that matches no face warns `W-FINISH-EMPTY` at build.
                                  Provenance survives `weld`/∪ folds: after `part chain_run =
                                  weld(links) ∪ end_ring`, `finish (faces from end_ring)` still
                                  paints just the ring.
                                  A bevel or a round belongs to the operand whose edge it cuts, so
                                  `faces from end_ring` includes them. Between two operands the
                                  FIRST one written owns it (`a` of `a ∪ b`, the first in a weld).
faces(p, made: bevel)             only the faces that a `bevel` made (`made: round` for a `round`):
                                  `finish (faces(p, made: bevel)) with: steel` is a worn edge.
                                  `faces from raw(made: bevel)` keeps those of one operand, and
                                  `normal:` combines with it, and keeps the faces within 33° of
                                  it: the chamfer on the +X side of a top is `normal: (1, 0, 1)`.
                                  The corner patches are in the set. It still works after a `move`,
                                  a `∪` or a `∖` of the beveled solid. For a finish, not for a mount.
faces from <halfspace>            the PLANAR face a `halfspace` cut — one selector for BOTH
                                  `finish` AND mount: `surface slant = faces from cutter` then
                                  `finish slant …` OR `grid(…) on slant of {…}` (the slanted cut
                                  face charts analytically, so a layout lands flush on the slope).
                                  A non-halfspace cutter can be finished but NOT mounted (no single
                                  planar face — cut with a `halfspace` to mount on the cut face).
cylindrical on s                  a native curved face (also conical / spherical). The axis is that of `s`,
                                  also when `s` is turned. `axis:` names another one: the bore of a box
cap(at:end) on s                  the flat END cap of a profile-along-an-axis solid, by CONSTRUCTION
                                  (loft / open-rail sweep / sector `revolve` / extrude / cyl / cone /
                                  prism). at:start = the first profile / rail t=0 / θ=0 / base; at:end
                                  = the second / t=1 / θ=angle / top (at:0 / at:1 also work). `caps(s)`
                                  = BOTH ends; a pointed cone has only at:start (its base).
                                  Handles tapered, rail-posed, and rotated ends; the same selector
                                  MOUNTS and FINISHES the identical face.
`cap` vs `planar` on a round solid: `cap` reads a Faces-LESS profile chain (loft /
sweep / sector `revolve` have no `planar` option — they carry no Faces facet, so
`planar` E-CAPs there); `cyl`/`cone`/`prism`/`extrude` carry Faces, so either
selector reaches the same end — prefer `cap`, since it stays correct if the end
later becomes tapered/rail-posed/rotated, where `planar`'s axis-aligned bbox face
does not apply. A cube/sphere/boolean has NO construction cap — `planar` (or
`faces from`) is the only route there.
tubular on s                      the SIDES of a body that one closed outline makes along a way, with no end cap: a `sweep`, a
                                  `loft`, an `extrude`, a `cyl`, a `cone`, a `prism`; round or with corners (square tubing)
tubular(direction: (0, -1, 0)) on s   ONE side of it: the one that the direction points to, from the middle of the start
(∂ top) ∩ (∂ front)               the one edge two faces share  (Path ∩ Path → Path)
∂ top                             a whole face's rim loop
edge @ 0.3..0.7                   a part of ONE open edge of a solid, as a selector: `post |> bevel(((∂ top)
                                  ∩ (∂ front)) @ 0.3..0.7, radius: 0.02)`. 0 is the end first in x, then y,
                                  then z. The cut is complete over the range, and past each end a flat
                                  facet as long as the cut is wide goes up to the edge (a plain stop).
                                  "Wide" is the `radius:`, the distance along each face.
group([e1, e2 @ 0.1..0.9])        several edges, whole or in part, as ONE selector of `bevel` or `round`.
                                  Different sizes need two cuts in a chain: `s |> bevel(…) |> round(…)`,
                                  each with a selector on `s`. Their edges must not meet at a corner: the
                                  first cut makes the other edge shorter, and the review gives `W-CUT-MISS`.
edges(s)                          the edges of the SHAPE: a cylinder has two, its rims. The lines between the
                                  facets of a round wall are no edges, so a wire frame of it has no upright
                                  lines. A solid that is smooth all round has no edge (E-ARG). A real edge can
                                  be flat: `s |> round(edges(s), radius: 0.01)` also cuts a seam that is under
                                  40° over its whole length, and `s |> round(0.01)` does not
edges(s, direction:(0,0,1))       an edge FAMILY by predicate (also normal:) → Group(Path). A smooth edge is
                                  taken whole or not at all, so `direction:` never takes a round rim. The
                                  rim of a rounded slot is one smooth edge too: `normal:` takes it whole
                                  with its face, and nothing selects its straight sides alone.
faces(s, normal:(0,0,1))          a face family (faces(normal:(0,0,1)) from X / axis:(…) NARROWS a provenance
                                  set to X's faces that also face that normal — e.g. an additive `panel`'s
                                  base-plate TOP, the seam floor, without the base's sides). A round wall is
                                  ONE face: it is taken WHOLE when it looks that way anywhere (the bore of a
                                  block too). A flat face is taken within 15° as geometry (`map`, `∂`), where
                                  no match is `E-ARG`, and within 33° in a `finish`. For one flat face
                                  and no wall: `planar(normal:(0,0,1)) on s`.
ribbon.left_rail                  a named boundary edge of a swept/lofted/revolved Surface
s @ center                        a parameter-robust anchor point of a Solid (also @ axis)
s |> bevel(SEL, radius:r)         chamfer just SEL (Path|Group); bevel(r) alone = each edge that turns
                                  by more than 40°. The seam of two curved bodies that gets flatter on
                                  its way is cut over its whole length when a part of it is over 40°
s |> round(SEL, radius:r)         round just SEL; round(r) alone = the same edges as bevel(r). An exact ARC,
                                  so it takes no count of faces (`segments:` on it is E-ARG).
                                  A turn after the cut carries it: `post |> bevel(e, radius:0.02) |>
                                  rotx(0.25◌)`, with `e = (∂ (planar(normal:(0,0,1)) on post)) ∩
                                  (∂ (planar(normal:(0,-1,0)) on post))`, cuts the top front edge of
                                  `post`, and then turns the post. Each `normal:` is in the own frame of
                                  the solid, never in the frame after the turn. A cut that is wider than
                                  the wall beside a hole, or too wide for a thin face, is built with the
                                  largest width that fits: `cube((1, 1, 0.06)) |> bevel(0.05)`
                                  gives 0.03, and the review gives `W-CUT-NARROW` with that width.
s |> bevel(r, segments:n)         n FLAT faces with sharp edges across the edge (alias `cuts:`), as on
                                  a gem: 1 = the 45° chamfer (the default). Never shaded smooth, and no
                                  quality setting changes the count. Also `bevel(SEL, radius:r, segments:n)`.
                                  There is one corner form: the faces of a `bevel` meet in a mitre, and
                                  those of a `round` in a ball. No `corner:`, no `taper:`.
```
Selectors must survive parameterization: prefer `faces from <operand>` for
boolean-made faces (it alone tells two equal cuts apart), the shape selectors for
primitive-native curved faces, and named boundary edges to tell two parallel edges
apart. No positional `[k]` edge picks, no literal points. (Filter is named-arg, not
`where` — `where` is the constraint keyword.)

**Why there is no indexing.** Every language you know has `faces(s)[3]`, and Aitna
refuses it (`E-ARG`). An ordinal names whatever happens to be third: bevel an edge,
add a hole, change a `count`, and `[3]` names something else with NO diagnostic —
the failure is silent, which is the one thing a selector must never be. A selector
names a feature by MEANING and either finds it or SAYS SO (`W-FINISH-EMPTY`,
`W-FINISH-AMBIGUOUS`). What you reach for instead:

| you want | write |
|---|---|
| one specific edge | `(∂ top) ∩ (∂ front)` — the edge two faces share |
| part of an edge | `edge @ 0.3..0.7` |
| one face | `faces(s, normal:(0,0,1))`, or `faces from <operand>` for a boolean-made face |
| the chamfers or the rounds of a part | `faces(p, made: bevel)`, `faces(p, made: round)` |
| a named boundary | `ribbon.left_rail` |
| ONE copy of an array to differ | `of [a, a, hero, a]` — vary the copy by POSITION |
| one copy painted differently | `finish bank with:[m0, m1, …]` — the cycle names each copy |
| a per-copy value | the ordinal binder: `of { i: index -> f(i) }`. Index ARITHMETIC needs no subscript |
| to explain one generated copy | the IDE inspector (AUTHORING_ISSUES AF-14), not an address |

The IDE's paint tool clicks a face and gets a MEANING-based selector: it generates
candidates and forward-tests each against the same mesh selector the realizer uses
(`rust/aitna-core/src/synthesize.rs`). No face indices travel anywhere.

A `bevel`/`round` edge selector must be a **solid edge** (a `Path` that lies on the
solid — from `edges`/`∂`/`∩` of a solid or its faces; facet `Incident`). A bare
`catmull` path or a standalone surface's rim (`∂ (disc …)`) isn't on the solid →
`E-CAP`. Selective bevel handles CORNERS where several selected edges meet (full corner
patch) and PARTIAL corners (only some edges selected — the bevel terminates at the vertex).

**`edges`/`∂`/`∩` are first-class PATH geometry** — usable anywhere a Path is, not just as
a bevel selector:
```
sweep(disc(0.02)) along (edges(cube, direction:(0,0,1)))   a tube up EACH of the 4 verticals (4 tubes)
sweep(disc(0.02)) along (∂ top)                             a tube around the top rim (one loop)
map(edges(frame)) of { e -> … }                             one result per assembled edge-path
```
Multiplicity — an edge value is many edges, so:
- **Assembly (M1):** connected edges join into maximal polylines/loops. `∂ face` → the
  face's boundary: a simple face → one closed loop; a face with a HOLE punched through it
  (a boolean cut) → the outer rim AND each hole loop (∂ tracks the true region boundary,
  so `sweep … along (∂ top)` beads the outer edge and every hole edge and never crosses
  the flat face — reach for `∂`, don't hand-place a `rect` per rim). `edges(cube,
  direction:(0,0,1))` → 4 DISJOINT paths (they don't touch).
- **Group→map (M2):** a multi-path value used where one Path is expected MAPS — `sweep …
  along (edges …)` sweeps each path → a Group of tubes (the ordinary group-map rule).
- **Bevel union (M3):** a group selector bevels ALL its edges in one pass.
A swept edge-tube carries an **arc-length U** (0..1 along the rail), continuous across an
assembled loop — the coordinate a travelling emissive trace scrolls along (§ animation).

`∂` of a **curved** face is the rim of the whole face: `∂ faces(cyl(0.1, 0.2), normal:(1,0,0))` is the
two rims of the cylinder. Do not write `∂ (planar(normal:(1,0,0)) on cyl)`: `planar` names a flat face,
and a round wall has none.
On a **closed rail** (a rim loop, `circle`, `rect`) the sweep makes a miter at the seam corner like
every other corner and emits an endless tube (no end caps) — a clean 2-manifold torus.

### Combinators

One array makes at most 10000 copies, the arrays inside it included. More is `E-ARG`. `count: 0` makes none.
A count is a whole number, and nothing rounds it: `count: length / pitch` and `count: n / 2` are E-ARG. Write
`floor(length / pitch)` or `ceil(…)`. `+ - *`, `min`, `max`, `mod` and `abs` of counts are whole, and so is `v.x` of `(2, 0.5, 0)`. A helper `fn` whose result is
used as a count declares it: `fn when(a: index, k: index): count = max(0, 1 - abs(a - k))`, and not `: Scalar`.
A `fn` may call itself only under a count that comes to 0:
`map(count: min(n, 1)) of { i: index -> tree(n - 1) }`. Definitions nest at most 256 deep.

```
radial    radial(count:6, radius:2) of { bolt }   (WORLD XY only — no axis param; for a ring in
            any other plane use `place(ring(count:6, radius:2, at:(0,0,1)))`, whose `at:` IS the axis)
grid      grid(rows:4, cols:3, gap:(2,2), at:(0,0,1)) of { tile }   (columns along X, rows along Y; 2-D pitch only — a bare grid has no
            third axis to PRICE (gap:/spread:); a literal 3-tuple `gap:` is refused, E-ARG. `at:` IS
            a 3-axis world-space recentre translate of the lattice — a POINT, same as ring/radial's
            `at:` below. Bare `spread:` is refused (E-ARG — no bounded [0,1] domain in free space to
            normalize against; use `gap:`/`offset:` or mount `on <surface>` for the charted ratio-fill).
            `gap:` is a METRIC pitch (bare or charted) — a Ratio-sorted value there is E-SORT too,
            belongs in `spread:` instead
linear    linear(count:8, offset:(1,0,0), at:(0,0,1)) of { rung }   (in free space it needs `offset:`; `gap:` is
            for `on <face>`. Bare `at:` is the place of COPY 0, a
            3-axis point; the row is not centred on it; bare `spread:` refused — same reason as grid)
          linear(count:12) along path of { rivet }      a row that FOLLOWS a path: +X of a copy along the path,
            +Y to the left, +Z up (on a path within 25.8° of vertical, +Y stays near world +X). The copies fill the path, both ends included; a closed path has no double copy.
            `offset:0.04` = the distance between two copies ALONG the path, about its middle. `up:(0,0,1)` = each
            copy stands upright on a slope (posts, trees); `roll:90°` = a turn about the path. Not `at:`/`gap:`.
            Left and right feet: `linear(count:14) along route of [boot, boot |> scale((1,-1,1))]`
ring      ring(count:6, radius:2, at:(0,0,1), start:(pi/4)) → FrameSet  (or positional: ring(6, 2); start:θ rotates the ring; no radius is E-ARG)
place     place(fs) of { pod }  ·  place(fs) of { f: Frame -> stud(f) }  ·  fs = ANY bare combinator (place(linear(…)/grid(…)/radial(…)))
            `place` poses `fs`'s own frames — it takes no `on S` clause (the chart that made those
            frames is already gone); an `on` clause is refused (E-ARG). Lay out directly on a
            surface with `ring`/`grid`/`radial`/`linear(…) on S of { … }` instead.
            `by:<port>` (also on grid/linear/ring/radial/scatter/map) seats each copy by ITS OWN
            named port instead of its origin — `place(seats, by: foot) of { stud() }` stands every
            stud on its foot, the same mate law as `attach … by:`. A bare port name only: the port
            resolves per copy in the stamped shape, so an inline selector cannot name it (E-ARG).
            Without `by:` the copy's own origin lands on the frame, unchanged.
scatter   scatter on (planar(normal:n)) of { e }   ·   scatter(count:14, density:0.6, seed:3) on S of [ kit ]
            A STRUCTURED random arrangement of a real element (or a KIT — hashed pick per slot) on a face:
            `dist:` distribution — `jittered` (default: √count grid, jittered, density-culled — even & cheap),
            `poisson` (dart-throwing min-spacing — the most even organic blue-noise), or `voronoi` (Lloyd-relaxed
            — very even, faintly hexagonal). flush to the face normal, yaw snapped (`yaw:quarter`, or `yaw:free`),
            `scale:(lo,hi)` size band. Deterministic per `seed` (a
            discrete build knob). Standalone → a Group (compose it: `weld([hull, scatter(…)])`). This is
            the operator for "greebling" — greeble the verb is an INTENT; `scatter` is the geometry op.
            Order-free: the `on <face>` and `of {…}`/`of […]` clauses and all count:/density:/seed:/yaw:/scale:
            args may appear in ANY order (like every combinator). `of { e }` = one element; `of [a,b,…]` = a kit
            (per-slot hashed pick). A single element and a kit are both fine; the element may be a `let`, an
            inline prim, or a `fn` call. Multiple passes (different `seed`) mix detail families believably.
            SEATING: an element's local ORIGIN lands on the face point — model it so its base is at z=0 to sit ON
            the surface, or centred to half-embed (e.g. cobbles). COUNT: `count` is a TARGET, not a guarantee —
            jittered/voronoi honour density×count; `poisson` may place FEWER if the min-spacing can't fit them all.
map       THREE modes: `map(count:n) of { i: index -> … }` = n copies parameterized by the INDEX (placement
            computed from i); `place(fs) of { f: Frame -> … }` = one per layout FRAME; `map(coll) of { x -> f(x) }`
            = element-wise over a COLLECTION (closure gets each VALUE). `map(faces(s)) of { f: Surface -> f |>
            thicken(t) }` panels every face (add `normal:(0,0,1)` to map one face family); `map(group([…])) of { s
            -> … }` transforms each member. (A FrameSet → use `place`, not `map`.)
            `map` binds a VALUE per index — it has no chart layout to define, so an `on S`
            clause is refused (E-ARG). Lay out directly on a surface with
            `ring`/`grid`/`radial`/`linear(…) on S of { … }` instead.
connect   connect(ringTop, ringBot) with strut(box, 0.16)  (one strut per pair; a frustum truss). The
            profile is `box` or `cyl`, then the thickness: `strut(cyl, thickness: 0.05)`. Both operands are
            FrameSets; one bar between two points is `sweep(disc(r)) along segment(p, q)`
mirror    mirror(axis:x) of { wing }                    (reflected copies; plane through the origin)
          mirror(normal:(1,1,0)) of { wing }            ANY plane orientation — a true reflection about the plane ⊥ the normal
          mirror(axis:x, at:(0.4, 0, 0)) of { wing }    `at:` = a POINT on the mirror plane (works with axis:/normal:); default origin
          mirror(axis:x) of [plain_wing, radar_wing]    the two sides are DIFFERENT parts (copy i takes `elems[i % len]`)
          wing |> scale((-1, 1, 1))                     makes ONE mirrored copy: the other hand of `wing`, and not the pair
          ALTERNATE a turn or a hand from copy to copy with a list, not with `mod(i, 2)`:
          `linear(count:6, offset:(0,0,-p)) of [link, link |> rotz(0.25◌)]` · `… of [boot, boot |> scale((1,-1,1))]`
panel     solid |> panel(rows:3, cols:3, gap:0.08) on (planar(normal:n))              raised panels tiling the face; gaps = seams
          solid |> panel(dist:voronoi, count:24, gap:0.02, seed:3) on (planar(normal:n))   ORGANIC irregular cell panels
            `dist:` — `grid` (default: rows×cols rectangles) · `voronoi` (irregular cells, evenly-sized) · `poisson`
            (irregular cells, more varied). `depth:` sets the raise on EVERY dist (default 0.04 — bump it for a big
            panel so the seams read); `gap:` the seam width. ADDITIVE (base ∪ panels, no boolean), any cardinal face.
inset     solid |> inset(size:(.7,.4)) on (planar(normal:n))               a framed panel ON the face: raised border bars, and a lower plate. `size` is METRES (u, v)
            (`panelize` RETIRED → `panel`; `greeble` RETIRED → `scatter`. All name the OUTPUT, not the algorithm.)
fracture  solid |> fracture(dist:grid, nx:4, ny:1, nz:2, gap:0.02)                DESTRUCTIVE dice into nx×ny×nz block fragments
          solid |> fracture(dist:voronoi, count:20, gap:0.01, seed:3)            ORGANIC shards (solid ∩ Voronoi-cell per seed)
            The 3-D sibling of `panel` — WHOLE-solid, NO `on <face>` host → a group of fragment solids. `dist:` — `grid`
            (block dice: nx/ny/nz) · `voronoi` (even shards) · `poisson` (varied shards); `count:` seeds (voronoi/poisson),
            (`count:` or `seed:` with no `dist:` means `voronoi`, for `panel` too; `count:` with `dist: grid`, or `nx:` with
            `voronoi`, is `E-ARG`: a setting that nothing reads),
            `gap:` the crack kerf (interior cuts recede gap/2, outer surface untouched). Use for debris, cracked/shattered
            rock, diced masonry/blocks. (Reach for `panel` for RAISED plating on a face; `fracture` genuinely SPLITS a solid.)
            All its pieces stay one part. For pieces that a game can move, write `break`:
break     break crate with: fracture(count:20, seed:3)            a STATEMENT. The part stays whole; a consumer that can use them gets the pieces.
          break [board, line, inlay] with: fracture(count:14)     ONE set of cracks through several parts: a piece holds all that lies in one cell
          break all with: fracture(nx:3, ny:2)                    each part of the shape
            An old face keeps its finish, and a NEW face shows the material that fills the part (`inside:`). `gap:` is 0, so
            the pieces fit together and their weights add up. `count: 25` gives 25 cells, and 25 pieces for a full block: a
            cell that lies in a hole or outside a round part gives none. A hollow part breaks into pieces of its wall. A
            part that is an instance breaks as a whole, and each copy by itself if the sub-shape has the `break`.
            Parts that a joint moves against each other cannot be in one `break` (E-ARG): write one for each.
            `aitna review --json` lists the pieces under `breaks`, with the weight and the centre of mass of each.
            `aitna export glb crate.aitna` writes `crate.glb` and `crate.pieces.glb`: a physics body for each piece.
            ⚠ `panel`/`inset`/`fracture` take EVERY setting BY NAME — `panel(depth:0.2)`, never a bare positional
            (a bare positional is dropped, depth silently stays 0.04 → E-ARG flags it now). Only the piped subject is positional.
coerce    hull(a, b, …)          (`mesh(…)` and `field(…)` are errors: use the solid itself)
```

A per-element shape op (`bevel`/`round`/`offset`/`extrude`/`thicken`/`shell`/
`revolve`/`double_sided`) **maps over a `Group{Uniform}`**: `radial(count:6, …) of {cube(1)}
|> bevel(0.02)` bevels each → a uniform group. Transforms (`move`/`rot`/`scale`) act
on the whole array (container), and a heterogeneous `group([a,b])` won't auto-map
(do it explicitly or before grouping).

### Mounting on a surface (lay a layout on a face/wall/ribbon)

A `Surface` is a 2-D placement domain with a chart `χ:[0,1]²→Frame` (origin +
outward normal + tangent basis). Two ways to use it — the SAME `@`/combinator
syntax as paths and frames, just one dimension up:

```
surf @ (u,v)                       a single Frame on the face (the keystone)
surf @ (a..b, c..d)                a sub-patch: a restricted+rescaled Surface (region-mount)
attach e to:(surf @ (u,v))         SEAT one part on the face: orient e's +Z → n̂ AND translate
attach cover to:(planar(normal:(0,0,1)) on plate) at:(0.5,0.5)   the WHOLE idiom: seat cover CENTERED & square on
                                   plate's TOP face (select host face by normal → attach on it; center = (0.5,0.5))
e |> move((surf @ (u,v)))          only TRANSLATE e's origin to the chart point (NO reorient)
grid(rows:R, cols:C, …) on S of {e}  a bank of e on S — frames laid in the chart, +Z = n̂
linear(count:N, …)      on S of {e}  a row of e along the chart u-axis
radial(count:N, radius:r) on S of {e}  a ring of e on the face (ring = FrameSet for `place`)
```

**Chart (u,v) directions (planar face).** `u` = the first of local +X, +Y, +Z NOT
along the face normal; `v` = n̂ × u. So a TOP/bottom face (n̂=±Z) charts u=+X, v=+Y,
but a VERTICAL face's `v` is **not "up the wall"**: a +Y (front) or −X (left) face
runs v DOWNWARD, a −Y (back) or +X (right) face runs v UP. Don't assume (u,v)=(0,0)
is the bottom-left corner. To put elements in ONE PART of a face (a corner block, an
edge strip, a low band), confine the layout to a **sub-patch** `S @ (a..b, c..d)` —
it fills that chart fraction edge-to-edge regardless of element count/size, so the
block lands in the right region even if you guessed the axis sense (worst case it is
the mirror-image corner, still confined). Prefer that over hand-placing with `at:` +
a metric pitch, which floats or lands in the wrong band if the direction is off.
`planar(normal:n) on <solid>` charts an axis-aligned BBOX face, so `n` must be a
CARDINAL ±X/±Y/±Z of the host's own frame (a rotated host is fine — its LOCAL top
is still `(0,0,1)`). An OBLIQUE face has no bbox face and is
refused (loud E-CAP, not a silent float). To mount on a slanted face: if it is a
`halfspace` CUT (a wedge = `solid ∩/∖ halfspace`), name the cut face with `faces from
<cutter>` and mount on that (it charts analytically); otherwise model the slant as its
OWN flat prim (a `quad`/`box` rotated to it) and mount its cardinal face, or take a
profile-along-axis end with `cap(at:end) on <solid>`.

**`of` vs `with` — one law.** `of` is the CONTENT; `with` is an APPLIED RESOURCE.
- **`of { … }`** = the body closure — uniform `of { e }`, per-index `of { i: index -> … }`,
  or per-frame `of { f: Frame -> … }`. **`of [ a, b, … ]`** = a cycle of bodies. Every
  replicator (`place`/`grid`/`linear`/`ring`/`radial`/`scatter`/`chain`/`map`/`mirror`) takes
  its body under `of`, never positionally and never under `with` — the positional slot is
  the DOMAIN (a count, a FrameSet, a collection), and `of` is the BODY. A body in the
  positional slot is `E-ARG`; the retired `with { … }` body is `E-PARSE`
  (DECISIONS.md 2026-08-12).
- **`with`** never introduces a body. It names a resource applied to the target:
  `finish <r> with:<m>` / `emboss <m> depth:d with:<mat>` (a Material/Texture, or a
  `with:[m0,m1,…]` cycle), and `connect(a, b) with <strut>` (the connector). Colon form
  `with:` for a keyword arg; bare `with <expr>` for connect.

**ONE skeleton, dispatch on the ELEMENT type.** `<layout> on S of { <thing> }` is the
same statement whether `<thing>` is a part or a profile — the element's SORT picks the meaning:
- a **Solid** (a part) → a **seat bank** (each copy rigidly placed; add `-> dof` on a single
  `<hinge/slide> <part> to:…` to articulate — a joint is the same skeleton with a DOF).
- a 2-D **profile** (`disc`/`quad`) → a distributed **charted MARK** — it embeds in the face
  chart (conforms to a cylinder wall), consumed by `emboss`/`engrave`/`finish` (see Marks). The
  SAME `of {…}` (uniform) / `of { i: index -> … }` (per-copy) applies; a `ring`/`radial`
  orients each mark. (A single mark stays profile-first: `disc(r) on face @ (u,v)`.)

**`of` takes a block or a written list:** `linear(count: 4, offset: 1) of { bolt }`. A bare `of bolt` or
`of cube(1)` is E-ARG, and so is the name of a list. Only `scatter` takes a bare element. `map` and `chain` take a
block only.

**`of [a, b, …]` CYCLES the mounted thing per copy** — the same law as material cycles
(`finish with:[…]`) and scatter kits: entry `i` = `list[i mod len]`, so a short list repeats
(`of [x, y]` over 6 frames → x,y,x,y,x,y) and a list as long as the count names each copy. Works
for BOTH element sorts: profile kinds alternate a mark (`grid(…) on top of [disc(0.1), quad(0.14,
0.14)]` → disc/quad footprints), and sub-shape seats cycle (`grid(…) on top of [bolt, nut]`,
rigged sub-shapes carry their rig per copy). Use `of {…}` for one uniform kind, `of [ … ]` to
vary the kind, `of { i -> … }` only for a computed per-index body. The cycle works on the
parallel stampers — `grid`/`linear`/`ring`/`radial`/`place` (and `scatter … of [kit]`, which
picks RANDOMLY, not cycled). `chain` is a sequential fold (no per-copy kind) — `of { seg }` only.

**Seating one part: `attach … to:` orients, `move` does not.** `attach e to:(surf @ (u,v))`
lays `e` on the face the way a `grid(…) on S` bank lays each element — `e`'s local `+Z` turns
to the outward normal `n̂` and `e` translates onto the chart point. `e |> move((surf @ (u,v)))`
only moves `e`'s ORIGIN there (a `move` is a translation) — `e` keeps its world orientation, so
on a tilted or side face it pokes the wrong way. Use `move` only for an already-oriented or
rotationally-symmetric part (a knob, a light); reach for `attach … to:` to seat something that
must face out of the surface.

**Seating on a HOST'S face — the canonical idiom.** To put part B on solid A's face, select
the face by normal and attach on it: `attach B to:(planar(normal:N) on A) at:(u,v)`. A face
seat needs a chart coord — there's NO bare-`Surface` default (`attach B to:(planar(normal:N)
on A)` alone → `E-DOF`, "add `at:(u,v)`"); **center = `at:(0.5,0.5)`, or the sugar
`@ center`** (`attach cover to:((planar(normal:(0,0,1)) on plate) @ center)` ≡ `… @ (0.5,0.5)`
— `@ center` is the face-chart centre, matching `solid @ center`). The seat lands
SQUARE: with `roll:0`, `at:(u,v)` aligns B's +X/+Y to the face's OWN in-plane axes (top face
N=+Z → +X/+Y; +X side → +Y/+Z) — no hidden yaw, so a rectangular B keeps its orientation
relative to A. Prefer this to hand-computed `box`/`move` coordinates whenever B sits ON a
face: the seat then tracks A's size and pose (resize or `|> rotx` A and B rides along).

**Seat by a FACE, and it sinks until the face's rim rests on the host.** `by:` may name a
face rather than a frame — `attach plate to:(cylindrical on barrel) at:(0.5,0.5)
by:(planar(normal:(0,0,-1)) on plate)`, or the declared form `anchor sole = planar(normal:
(0,0,-1)) on body` then `by:sole`. On a CURVED host a flat face touches at one point, so the
seat pushes in by the sagitta and the rim sits flush: no hairline gap on a cylinder, cone or
sphere, and no author arithmetic. The inset is 0 everywhere it is not exact — a flat host, a
bore (the rim buries, and `W-OVERLAP` reports the depth), a host outside the four analytic
primitives, a face that overhangs the host, and `place` over a `FrameSet` (a frame carries no
host). `by:` with a FRAME port keeps today's behaviour exactly: a frame names no face, so
there is nothing to rest. See `spec/aitna_operational_semantics.md` §5, "Seat inset".

The same law gates on the `to:` side too (opsem §5, "Seat inset", condition 2):
`to:<Surface> at:(u,v)` (a bare selector, e.g. `to:(cylindrical(axis:…) on barrel)
at:(0.5,0.5)`) names the HOST, so the sagitta inset above applies; **Where `u`
points on a curved chart** (measured; the convention is not a guessable one):
`u = 0` is the host's local **−X** direction, and `u` sweeps counter-clockwise
about the chart axis — `u = 25%` → local −Y, `u = 50%` → local +X, `u = 75%` →
local +Y. The chart reads the host's LOCAL frame, so a pipe laid along world X
by `roty(0.25◌)` has its TOP at `u = 0` (local −X → world +Z), not `u = 50%`.
Check a placement on a curved wall with a render — a wrong phase builds clean
and simply hangs the fitting on the wrong side. `to:(surf @
(u,v))` is a `Frame` — sampling `@ (u,v)` PROJECTS away the host, so it carries no
face and seats tangent (inset 0). On a curved host the rim then stands off, and
`I-SEAT-TANGENT` gives the repair for `to:` and for `by:`. A `joint` takes only a
frame, so it never sinks: `attach` a fixed foot, and put the joint on the foot.

**Seat a CENTRED solid flush — give it a base at the origin.** `attach` lands the part's
LOCAL ORIGIN on the face, so a centred solid (`cyl`/`cone`/`prism`/`cube`, origin at the
centroid) rests on its base only when its base is at the origin. Build that base-at-origin
form: `disc(r) |> extrude(h)` grows a cylinder up from `z=0` — the round analogue of
`box((…,0), (…,t))` for a cube — then `attach (disc(r) |> extrude(h)) to:(cap @ center)` rests
its BASE flush and centred on the named cap, and it rides the host. This keeps the
named-surface mount-host binding that a hand-computed `move((0,0, base_z + h/2))` gives up.

`grid(…) on panel` seats a bank; a `Group{rig}` element rides for free — a button's
slide-depress runs along `n̂` (into the deck). A mount is a `Group{Uniform}` (like any
combinator): use it directly as a `part`, or `weld(…)` / boolean it to fold to a
`Solid`. The chart tracks the host's FULL transform — move AND rotate — so `planar(normal:(0,0,1))
on <tilted panel>` charts the panel's actual tilted face (`normal:` names a
face in the host's OWN frame — `(0,0,1)` = its top — and the chart carries it wherever
the host is turned). Mounting on a `|> rotx`'d / `|> move`d face just works — and so
does mounting on an `attach`-SEATED part: a selector charts the part where its seat
put it, so you can attach a deck onto a mast and then chart the deck's top.

On a surface the spacing args are the chart's `(u, v)`, NOT 3-D — `linear` walks **u**,
`grid`'s `cols` walk **u** and `rows` walk **v**; `at:(u,v)` re-centers the block (default
`(½,½)`), and a 3rd component on ANY of these — `at:`, `linear`'s `offset:`/`gap:`/
`spread:`, or `grid`'s `gap:`/`spread:` — is refused (`E-ARG`): a chart is intrinsically
2-D, there's no third axis to price. `linear`'s `offset:` is a scalar arc-length pitch
along u, OR a range `lo..hi` to fill that span absolutely — `linear` has ONE axis, so
`grid`'s dual-axis `(u_spec, v_spec)` spelling (each item itself a range) is also refused;
use `at:(u, v)` to pin the row's v off-centre instead. `grid`'s `gap:(du,dv)` is a 2-tuple
of arc-lengths (`gap` is metric — needs a flat/cylindrical face; `spread:` is the
normalized 0..1 pitch for any charted surface):
```
surface deck_top = planar(normal:(0,0,1)) on deck
part buttons = linear(count:5, offset:0.18) on deck_top of { button }      # a row along u
surface front = planar(normal:(0,1,0)) on cab
part ports = grid(rows:4, cols:1, gap:(0, 0.28)) on front of { port }      # a column: rows→v
```

**Seat + press a button on a (tilted) panel — one composition, no trig.** A `joint … to:<frame>`
BOTH seats the part on that frame (+Z→n̂) AND gives it the DOF — one statement, no separate
`attach`. The frame's `n̂` is the slide axis, so it depresses straight into the deck however
the panel is angled:
```
part key = cube((0.1,0.1,0.04))
joint depress = slide key to:(panel_face @ (0.25,0.82)) -> press: ratio in -0.3..0 rest: 0
```
(`panel_face = planar(normal:(0,0,1)) on cabinet`, tilted with the cabinet — the frame
carries the tilt, so you never hand-compute a normal or a slide direction.) Use a bare
`attach` only to seat a part that has NO joint; adding an `attach` AND a joint to the same
frame makes the attach dead code (`W-REL-OVERRIDE` — the joint already seats it).

**Fittings on a curved WALL — mount on the wall, don't hand-place a world ring.** For
bolts/vents/lights wrapping a cylinder (or a cone/sphere/tube), mount on that wall's
selector: a ring of bolts around a cylinder at height `h` is
`linear(count:N) on (cylindrical on cyl @ (0..1, h..h)) of { bolt }` — the angle axis `u`
is periodic so the row wraps evenly around the seam, and each frame's `+Z = n̂` (the
outward wall normal) with the axial height set by `v`, all for free. With NO spacing
keyword (`gap:`/`spread:`) `linear` fills the WHOLE periodic `u` span, evenly, at step
`1/N` — matching `ring`'s `k/count`, not the bounded-axis `1/(N-1)`: `u=0` and `u=1` are
the SAME point on a periodic axis, so an endpoint-inclusive step would double the last
copy onto the first. A bare
`radial(count:N, radius:r) of { … }` / `ring(count:N, radius:r) of { … }` lays frames in the WORLD XY plane instead, so you
must hand-match the element's local axes to the frame (which axis points out, which is
axial) — easy to get wrong (fittings end up at the wrong height / facing sideways). Reach
for `… on (cylindrical on cyl)` whenever the fittings must sit ON a round wall.

**Inner vs outer wall of a HOLLOW host — `facing:inward | outward`** (default `outward`). On a
hollow band (`annulus(…) |> extrude(…)`) or a hollow pipe (`sweep(annulus(…)) along rail`), the
selector defaults to the OUTER wall; add `facing:inward` to mount on the INNER bore wall instead
(radius = the annulus inner, normal facing the axis): `cylindrical(facing:inward) on (annulus(0.4, 0.6)
|> extrude(1))`. The SAME `facing:` also targets the bore for MATERIAL: `finish (cylindrical(facing:inward)
on bore) with:glow` paints only the inner wall (works on ANY hollow — boolean-cut or
annulus-extrude — no `faces from` handle needed). `finish (tubular(facing:inward) on <hollow pipe>)`
likewise paints only the swept pipe's BORE wall (facing:outward, the default, only its outer wall).
`facing:inward` on a SOLID host (a plain `cyl`, a disc-swept tube) or a `cone`/`sphere` (whose
hollow form is an un-charted boolean) → E-CAP for a mount; a finish just selects nothing.
More hollow hosts: a **`|> shell`ed** solid has a real inner wall at `radius − thickness` —
`cylindrical(facing:inward) on (cyl(0.5, 1) |> shell(0.06))` mounts on the shelled bore. A **`revolve`
shell** (a vase/lathe/bowl/dish/dome) is a DIRECT surface, so its `facing:` rides the mount
combinator instead of a selector: `grid(facing:inward) on (revolve(…, tau)) of { … }` seats on the
concave (interior) side (default `outward` = the convex outside). To make a bowl/dish you can mount INSIDE, revolve
the wall's **outline** — a `polyline`/`catmull` is a Path, so `revolve(Path, tau)` → a SHELL
Surface (mountable, both concave/convex sides), by SORT not closedness. Then `grid(facing:inward) on
(revolve(polyline([…bowl wall…]), tau)) of {…}`. (A revolve of a FILLED region —
`disc`/`quad`/… — → a Solid; and don't `round` a curved shell, that's `E-CAP` — the shell needs
no rounding to mount on.)

Spacing is the combinator's OWN parameter, reinterpreted in the chart (two keywords,
unit fixed by the keyword, pinned-gap vs filled-extent by scalar-vs-range):

```
gap:(δu,δv)     metric pitch — arc-length BETWEEN adjacent frames   (flat face / cylinder / ribbon only)
spread:(σu,σv)  normalized pitch — the gap BETWEEN adjacent frames as a fraction of the extent (ANY surface)
spread:(a..b,…) RATIO range → FILL that normalized band edge-to-edge (a range per axis; ANY surface)
gap:(a..b,…)    LENGTH range → FILL the band from a to b, measured from the edge u = 0 (v = 0)
at:(u,v)        re-anchor the block centre (default (½,½))   ·  bare grid = fill 0..1
```
**A SCALAR `spread`/`gap` is the per-element PITCH, not a fill fraction.** `spread:(0.8,0.8)`
puts adjacent frames 0.8 of the extent apart — a 5-wide grid then runs 4×0.8 = 3.2 extents
across and most frames fall off the face (`W-LAYOUT`). To lay N items evenly ACROSS a face
(or a sub-patch), give a RATIO RANGE — `spread:(0.1..0.9, 0.1..0.9)` fills that band — or drop
the keyword entirely (a bare `grid(rows:R, cols:C, …) on S` fills the whole `0..1` chart).
A `linear` walks one axis, so it takes ONE step or ONE range: `gap: 0.2`, `gap: 0.1..0.9` (`offset:` is the
same word on a face). `gap: (0.2, 0)` is a vector and is `E-ARG`; `at: (u, v)` moves the row off the middle.
A call has one spacing: `gap:` beside `spread:` is `E-ARG`. `radial`/`ring` already fix spacing by
`radius`+`count`, so `gap`/`spread` on them is `E-ARG`. Frames that run past the chart —
off a flat face's edge, outside a round face's rim, or into a hole — raise `W-LAYOUT`
(non-fatal, the part still builds); frames that merely wrap a PERIODIC axis do NOT — the
θ around a cylinder/cone/sphere/full-revolve (u), a closed sweep rail (v), or a torus
meridian (u) re-enters at the seam. Tighten the spacing/anchor or use a hole-free sub-range.

Which surfaces mount, and how (the chart is construction-derived, never a world bbox):

```
flat prim (disc/quad/ngon/convex polygon)   metric gap   ·  u = first winding edge (disc: local +X)
planar on solid  (cube/box/cyl-cap faces)    metric gap   ·  u = first cardinal ∦ n̂, v = n̂×u (top: u,v=+X,+Y; a side face's v runs down/up by normal — see "Chart (u,v) directions")
cylindrical on solid  (a cylinder wall)      metric gap   ·  u = angle, v = axis
sweep RIBBON (open profile along rail)       metric gap   ·  u = along the profile (its arc-len), v = along the rail (periodic if closed)
    · `gap:` is measured on the line where the copies stand. A `grid` of more columns on a ribbon that bends in its
      own plane is E-CAP: its lines have different lengths. Write a `grid(rows: n, cols: 1, …)` for each line, or `spread:`
    · the front is rail × profile: a horizontal rail and a profile along +X face up; draw it backwards and it faces down
    · draw the profile in x and y: the sweep drops its z, and a profile along z alone has no width and no seat (E-CAP)
tubular on <sweep / loft / extrude / prism>  spread ONLY  ·  u = ROUND the outline (periodic), v = ALONG the body (periodic if the rail closes → torus)
tubular on <cyl / cone>                      spread ONLY  ·  the chart of `cylindrical` / `conical`: u = round, v = along
tubular(direction: d) on <body with corners> spread ONLY  ·  one side: u = from corner to corner, v = along; `@ center` is its middle
    · `u` is a fraction of the LENGTH of the outline, from its start, so a long side has a larger part
    · a hollow pipe (`sweep(annulus(…)) along rail`) mounts on its OUTER wall (real material,
      = the annulus outer radius swept — the swept sibling of `annulus(…) |> extrude(…)`)
    · u-seam on a TORUS: u=0 is the INNER equator (faces the ring axis), u=0.5 the OUTER, winding
      inner→top(0.25)→outer(0.5)→bottom(0.75). Band the inward side with `@ (0.9..1.0, 0..1)`
    · a row ALONG a pipe or a ribbon is a `grid` with ONE column, because `linear` walks `u`:
      `grid(rows: 5, cols: 1, spread: (0, 10%..90%), at: (25%, 0)) on (tubular on pipe) of { … }`
conical on solid                             spread ONLY  ·  gap ⇒ E-CAP (circumference varies)
spherical on solid  (a sphere face)          spread ONLY  ·  u = angle, v = polar angle 0 (north pole) → 1 (south pole)
revolve shell · loft ribbon                  spread ONLY  ·  doubly/variably curved (gap ⇒ E-CAP)
S.front / S.back                             inherits S's chart (.back mirrors, n̂ stays outward)
S @ (a..b,c..d)                              inherits S, rescaled — the canonical region-mount
```
Every charted mount, curved or flat, samples `at:(u,v)` in the SAME **chart-fraction**
space — both components in `[0,1]` (`0.5,0.5` = the chart's middle) — never a metric
distance or a world angle; `χ:[0,1]²→Frame` (line 442) is the whole surface, whatever
its shape. On `cylindrical`/`conical`/`spherical` the fraction still maps to an angle
internally (`u=0.25` is a quarter-turn), but the AUTHORED coordinate stays `[0,1]`.

⚠ **A BOOLEAN host is not chartable, for ANY curved selector** — `cylindrical`,
`conical`, `spherical`, `tubular` alike. `cylindrical on (cyl ∖ cyl)` and `spherical on
(sphere ∖ cutters)` both fail the SAME way: a subtraction can remove the very wall
you'd mount on (it can reach past the outer radius from the inside), so the chart
can't prove the surface survives without realizing the mesh. The CHECKER cannot see
this — `surface dome = spherical on (sphere ∖ cutters)` passes with no diagnostic — the
chart is only measured at build, where it E-CAPs (`chart.py`'s `_uncharted`). Build a
real solid wall instead: `annulus(…) |> extrude(…)` for a cylinder collar, `cyl(...) |>
shell(t)` for a shelled bore (the ONE boolean-shaped op the chart DOES see through —
`chart.py` peels a `shell` back to its solid and charts that). There is no
shell-based escape hatch for `spherical` — a hollow sphere has no chartable inner wall
at all (mount on the outer face, the default).

A sub-patch (`S @ (…)`) or side (`.front/.back`) inherits its parent's METRIC character:
a sub-range of a cone/sphere/tube is still spread-only, so a metric `gap`/`offset` on it
E-CAPs (at check) exactly as on the whole face — the sub-range escapes a HOLE, not the
curvature. (`linear`'s pitch `offset:` is metric like `gap:`; on a curved face use `spread`.)
Not mountable (`E-CAP`/`E-SORT`, with a hint): a holed/annular face (`annulus`,
`quad ∖ disc` — use a standalone `radial(count:N, radius:r) of {…}` with no `on`, or a
hole-free **sub-range**), a closed
shell (`∂ solid` — pick one face), a group of surfaces (map over `faces`), a
field/smoothed face. A span that runs off the face (or wraps a cylinder) is a
`W-LAYOUT` warning, not an error.

To mount along a SWEPT strip (a kerb, a track edge, a lip), the swept thing must be a
**Surface**: sweep an OPEN profile (`segment`/open `polyline`) → a ribbon you mount on
(`u`=across the profile, `v`=along the rail; a row along it is `grid(rows: n, cols: 1, …)`). A `circle`-outline sweep (`sweep(circle(r)) along rail`) is a tube
**SHELL** (a Surface) — mount on it directly (it *is* the wall). A `disc`-region sweep
(`sweep(disc(r)) along rail`) is a **Solid tube** — `on` it directly is `E-SORT`; to wrap
just its WALL (studs around a solid pipe/torus, excluding the end caps) use `tubular on
<that solid sweep>`, which charts the tube skin (u around the section, v along the rail —
periodic if the rail closes → a torus). Or mount on a flat FACE with `planar(normal:(0,0,1))
on <swept>`.

Booleans over groups (a Group is a functor → map, never silently fold):
```
bolts ∖ cutter           map: group(left) ⊕ object → Group{Uniform}, each cut
plate ∖ weld(holes)      fold: weld the pattern into one solid, then subtract
                         (x ∖ G with the group on the RIGHT errors → use weld)
weld(parts)              ∪-fold a Group(Solid) → one Solid (non-convex; cf hull)
weld(blobs, fillet:0.2)  ∪-fold with a rolling-ball FILLET on the seams (fillet:=radius). It takes
                         each solid. The ball also fills a slot that is narrower than twice the radius
smoothmin(a, b, k:0.2)   organic smooth-min BLEND of two solids — the join bulges
                         (k = smoothness, NOT a radius; ≠ weld's fillet). A stretched sphere is a
                         good piece: `sphere(0.5) |> scale((1, 2, 1))`. Each solid is a legal operand,
                         also a `loft`, a cut or a bevelled box.
                         With no `k:` it is 0.05, and `k: 0` is the plain union.
                         `k` is a length: two flat faces join across a gap of up to `k/2`. For
                         fingers that must not web, keep `k` below twice the gap. For more pieces,
                         nest the calls: with one `k` they are ONE blend, and the order has no effect.
                         Calls can have different `k`, and the form changes smoothly with each `k`.
                         For a merge of separate masses. A handle, a grip or a limb is ONE form along a
                         path: use `loft([a, b, c, …])` through its sections, or it gets lumps.
bounds(s)                the exact box of a shape or a group, as a box Solid. Take its faces and edges:
                         `let top = planar(normal: (0, 0, 1)) on bounds(rod)`. Use it to FIT another part. It is
                         the shape as made, before an `attach` or a joint moves it. Where it has no exact answer (a cut, `∩` or `bevel` at the outermost place,
                         a smooth `loft`, a `sweep` with `scale:` or `twist:`, a `bend` of more than a board or a
                         rod along a path in one plane), it is an error that names the repair. To look at a size: `aitna measure`.
g @ center               group centroid → Frame (animation pivot; also solid @ center/axis)
```

Placement semantics (so positions are predictable):
- `ring(count:n, radius:r, at:(cx,cy,cz))` puts the n frame **origins** on a circle
  of radius `r` centred at `(cx,cy,cz)`. `place(fs) of { e }` stamps `e` so **e's
  own local origin lands on each frame origin** — so model the element around its
  own `(0,0,0)` and let `at:`/`radius` do the placing (don't also `move` it).
  A `Frame` is a full **pose**: `place` also applies each frame's **orientation**,
  so a ring frame *turns the element to face outward* — don't pre-rotate it. (This
  is also how you make a pure rotational fan: `place(ring(count:n, radius:0)) of { e }`
  stamps n copies at the origin, each rotated by `k·tau/n` — slots, blades, spokes.)
  A bare `ring`/`radial` frame's basis (no `on` host — the world-XY law above): local
  `+X` points RADIALLY OUTWARD (away from the ring centre), local `+Y` is TANGENTIAL
  (around the ring), local `+Z` stays the constant world `+Z` for every copy (the
  ring's axis — unrotated, since spinning about `+Z` never moves `+Z`).
- `connect(ringA, ringB) with strut …` joins them **index-matched** (frame `i` of A
  to frame `i` of B) — give both rings the same `count` and `start`.
- A bare `linear` puts copy 0 AT `at:` (default the origin) and extends by `offset`. It is
  **not** centred: for a centred row of `n`, write `at:(-(n-1)*pitch/2, 0, 0)`. A bare
  `grid` IS centred on its `at:`, and so is a `ring`/`radial`.

### Flat rings, holed plates, gears — planar surface CSG

`∪ ∩ ∖` are overloaded: two **Solids** → Solid, OR two **coplanar Planar
Surfaces** → a (possibly holed, multi-contour) Planar Surface. Subtract `disc`s /
`quad`s / `ngon`s to get a **profile**, then raise it with `extrude`/`revolve`/
`loft`/`sweep` — this is the right way to build perforated panels, washers, gears,
hollow tubes:

```
ring   = disc(0.5) ∖ disc(0.3)                 # annulus (flat ring) — or: annulus(0.3, 0.5)
plate  = quad(1.0, 1.0) ∖ disc(0.2)            # square flat with a round hole
gear2d = ngon(24, 0.5) ∖ disc(0.15)            # holed gear blank
washer = extrude(annulus(0.3, 0.5), 0.04)      # profile → solid (re-profilable, unlike a thin solid)
```

Don't model a flat ring as a thin solid (`cyl(o, h) ∖ cyl(i, h)`) — it can't be
re-profiled (lofted/swept to another section), and the checker suggests the
profile form (`I-PLANAR-CSG`). Both operands must be **coplanar** (a build-time
check) and **Planar** (a curved patch can't do 2-D CSG → `E-CAP`); mixing a
Surface and a Solid is an `E-SORT`.
group([a,b]) : Group (bundle, kept separate)   vs   a ∪ b : Solid (welded into one)
```

### Marks on a face — emboss / engrave a charted profile (§3.9)

A **mark** is any flat shape laid **in a host face's chart**: name it
with `surface`, then paint, raise or recess it. The profile *conforms* to the face (a
badge bends around a cylinder wall) and the relief fuses into the host part —
one piece, and the relief's own faces are a `finish` target:

```
surface top   = planar(normal:(0,0,1)) on post    # any face selector hosts a mark
surface medal = disc(0.1) on top @ (50%,50%)      # @ (u%,v%) anchors in the chart; @ center = the middle
emboss  medal depth:0.03 with:hazard_red          # raise + paint in one line (∪ into the part)
engrave medal depth:0.01 with:hazard_red          # recess + paint in one line (∖ out of the part)
```

- The mark lives **on** its host: place it with the `@` anchor (fractions of the
  face chart), size it by the profile's own dimensions. It is consumed by
  `emboss`/`engrave` — for a free-standing shape, use a plain `part`.
- **DISTRIBUTE a mark: write the LAYOUT first**, uniform with mounting parts —
  `<linear/grid/ring/radial …> on <face> of { <profile> }` (the same
  combinators that mount parts, laid in the face chart) → the mark instantiates
  at every position, and `emboss` / `engrave` / `finish` all apply to the whole
  set (one name, N copies). `of { … }` is uniform; `of { i: index -> … }`
  varies the profile per copy (size); a `ring`/`radial` orients each mark:
  ```
  surface studs = grid(rows:2, cols:5, gap:0.3) on top of { disc(0.1) }
  emboss studs depth:0.03                       # a 2×5 field of raised pips
  surface icons = linear(count:4, gap:0.5) on front of { quad(0.2, 0.2) }
  finish icons with:(texture image:badge)       # the SAME badge painted 4× in a row
  surface ramp  = linear(count:5, gap:0.3) on top of { i: index -> disc(0.04 + 0.01*i) }
  surface tabs  = ring(count:8, radius:0.7) on top of { quad(0.34, 0.1) }   # each faces outward
  ```
  On a `ring`/`radial` a mark's `width` (the first size of `quad`) runs RADIALLY (points out
  toward the rim); `height` is tangential — so `quad(0.34, 0.1)` is a long radial spoke,
  `quad(0.1, 0.34)` a tangential bar. (The closure can add its own rotation on top.)
  Spacing keywords are IDENTICAL to mounting parts (above): `gap:`/`offset:` = metric
  pitch, `spread:` = normalized ratio (`(a..b, c..d)` fills the chart); a `grid`'s
  `cols` walk chart-u and `rows` walk chart-v (so `spread:(su, sv)` is `(u=cols, v=rows)`),
  a `linear` row walks chart-u. Charted `at:`/`spread:` coords are RATIO-space, not
  worldspace — a `Distance`-sorted value (a `param x: distance`) is refused there
  (E-SORT; it belongs in `gap:` or a bare worldspace `at:`), and a plain-scalar
  literal is nudged (I-RATIO, an improvement, not a refusal) toward the ratio
  spelling — `at:(0.5, 0.3)` and `at:(50%, 30%)` build identically, but only the
  ratio spelling self-documents as a chart fraction at the call site. Bare mode is
  the mirror image: `at:` there is a worldspace POINT (3-axis recentre, §3.8
  combinators table above), so a `%` component there is the reverse confusion and
  is refused too (E-SORT); bare `spread:` has no domain to normalize against at all
  and is refused outright (E-ARG — mount `on <surface>` for the ratio-fill, or use
  `gap:`/`offset:` for a metric pitch in free space). The DUAL confusion is refused
  too: `gap:` is `grid`'s METRIC pitch (a length), so a `Ratio`-sorted value there —
  a `%` literal or a declared ratio — is E-SORT, both bare and charted (it belongs
  in `spread:` instead).
  A layout of marks works on a flat face and on a cylinder wall, for `finish`, `emboss` and
  `engrave`.
- Hosts: any flat face/cap, and the wall of a cylinder (`cylindrical on …`), a cone
  (`conical on …`), a sphere (`spherical on …`) or the sides of a swept, lofted or extruded body
  (`tubular on …`). On the last three a mark lies like a **sticker**: it keeps its shape and size. A row there takes
  `spread:`, not `gap:`. A mark so large that it meets itself is `E-CAP`, and so is a relief past the
  edge of the face. A mark, one side or a place on the sides of a sweep with `scale:` or `twist:` is not implemented yet (`E-CAP`). The host part must be a **Solid**.
- A mark on ONE side of a body with corners: pick the side, then the place on it. `surface front =
  tubular(direction: (0, -1, 0)) on tower`, then `quad(0.05, 0.02) on front @ center`. On `tubular on tower` with no
  direction a mark can lie over a corner: it folds round it, and a relief goes round it too. On the wall of a cylinder that stands, a
  `quad(width, height)` runs `width` **around** the wall (chart-u, the angle) and `height` **along**
  the axis (chart-v) — same u=around / v=along convention as mounting.
- **A mark stands upright.** On each wall and slope its `y` points up and its `x` to the right, seen
  from outside. So a picture or a label reads correctly on the front, on the back and on the side of a
  tank that lies. Three cases:
  ```
  surface front = planar(normal:(0,1,0)) on crate
  surface sign  = quad(0.2, 0.1) on front @ center                        # wall: the top of the sign is up
  surface lid   = quad(0.2, 0.1) on (planar(normal:(0,0,1)) on crate) @ center   # flat top: its top is toward +Y (a bottom: −Y)
  surface ticks = ring(count:12, radius:0.1) on front of { quad(0.03, 0.005) }   # a ring turns each copy: they point outward
  ```
- `with:m` is optional on both `emboss` and `engrave` — raise/recess and paint
  in one statement; or drop it and paint later with a separate `finish <mark>
  with:m` (the mark name is a `finish` target either way). A relief this way
  beats a separate thin-part medallion — it fuses (1 contiguous piece), rides
  the face, and stays selectable.
- **A `finish` on a mark you never raised is a flush painted DECAL** — the
  mark's footprint alpha-masked onto the host face, *no geometry* (a painted
  logo, a warning disc, a coloured patch). Same mark grammar, so `finish` and
  `emboss` are orthogonal consumers of one element:
  ```
  surface tag = disc(0.12) on top @ center      # `@ center` = the face-chart middle
  finish tag with:hazard_yellow                 # flat painted spot, zero geometry
  finish tag with:texture(pattern:checker, scale:10, colours:[c1,c2])  # a patterned decal
  finish tag with:texture(image:"logos/reactor.png")   # an imported picture / logo
  ```
  `alpha: 0.5` in the material of a decal lets half of the host show through.
  **A decal wears with the paint below it.** `alpha:` of a decal takes a Texture. A pattern with a `frame:`
  reads the PART, on the paint and on the decal, so one `let` wears both at the same places:
  ```
  let grain: Frame = frame(origin: (0, 0, 0), normal: (0, 0, 1))
  let wear: Texture = smoothstep(pattern(noise, pitch: 0.09, frame: grain), 0.5, 0.56)
  finish hull with: material(base_colour: mix(blue, metal, mask: wear))
  finish tag with: material(base_colour: yellow, alpha: 1 - wear)
  ```
  A pattern with NO `frame:` on a decal reads the decal itself. On a part `alpha:` takes a number (`E-SORT`).
  The decal composites OVER whatever the face already carries (its finish, or
  bare clay), and stacked decals layer in source order. The hosts are the
  same as for a relief. If the SAME mark is also
  `emboss`/`engrave`d, `finish` paints the RELIEF faces instead (raised wins) —
  a decal is the un-raised path.
  A decal also goes on a part of an instance or of each copy: `disc(0.1) on (planar(normal:(0,0,1)) on
  wings.panel) @ (75%, 30%)` paints each wing at the same place of the wing, and a `mirror` mirrors it. Only
  `finish` takes such a mark; for `emboss`, write the mark in the shape of the wing.
  An **`image:` decal auto-fits the picture to the mark** (fills it once, no
  tiling) and honours the image's OWN transparency — a PNG with an alpha channel
  keys to its shape (a logo on a transparent background shows the surface
  through). The image fills the BOX of the shape and the outline cuts it: a `disc` fits
  it square (corners clipped to the circle), a `quad(width, height)` fits it to the rectangle.
  The picture reads the right way round from outside the part, and it turns with the shape. (Only RASTER images — there is no vector
  / SVG import; a procedural `pattern:` decal tiles by `scale:` as usual.)
- **Overlapping marks COMPOSE — heights add, in any statement order.** Marks
  on a face are an additive height field: the surface height at a point is the
  sum of every mark covering it. Nested marks stack (tiered reliefs, a groove
  in a pedestal's top), partially overlapping marks build every intersection
  as its own stepped region (two tread pads that cross at a corner → that
  corner stands higher than either pad alone), and an emboss over an engrave of
  equal depth leaves the overlap flat. A real `part` you `attach` on the face
  seats on the final composed surface — it rides the relief, not the bare face:
  ```
  surface pedestal = disc(0.16) on top @ center
  emboss pedestal depth:0.03
  part  lamp = disc(0.03) |> extrude(0.3)
  attach lamp to:(top @ center)   # lamp stands ON the +0.03 pedestal, carried by the host
  ```
  Overlap freely — crossing and nesting both build. The only refusal is two
  outlines running *exactly along* each other (a coincident edge → a degenerate
  zero-width wall): inset one. Marks that overlap across DIFFERENT faces'
  selectors compose only on a shared `surface` handle or a flat face.

### Assembly (attach) — every residual DOF is pinned or a declared param (never implicit)

```
attach B to:a [by:<port>]              seat B onto anchor a (a Frame `by:` MATES, below); residual DOF = dim(a)
  `to: arm.tip` reads the port `tip` of the part `arm`: its shape has `anchor tip = …`. A port that it does not
  have is E-PORT-MISSING. A `cube` has no ports: select a place, `(planar(normal: (0, 0, 1)) on box) @ center`.
  `attach`/`joint`/`anchor`/`surface` are STATEMENTS (own line in the shape body), NOT
  expressions — never `part p = attach …` / `let f = joint …`. To seat a free Solid onto
  a derived frame, attach it: `attach valve to:(spine @ 0.5)` (a part by that name appears).
  Think in terms of the VALUE consumed — the ladder is dispatched by SORT:
    Frame → SEATS (`attach` OR a joint — both mount identically; a joint then
                    frees its DOF about the frame's origin and normal)
    Axis  → rotating   (`hinge`/`spin` rotate ABOUT it — a straight directed line;
                    pivot geometry, never a seat: a line has no face to press)
    Path  → translating (`slide`/`travel` move ALONG it — any shape)
    `attach` consumes a Frame or a Surface; `path @ t` gives a Frame you may STATICALLY
    attach to. `surf @ (u,v)` is the surface analogue: raw Surface = 2-D seating domain,
    sampled Frame = direct `attach` / `joint` target. Crossing Axis→Path is explicit:
    `path(<axis>)` (you rarely translate along a rotation line).
  Frame   attach panel to:wall.mount                              0 DOF — rigid
          hinge barrel to:mount -> a: angle in -.4..8 rest: .2 a joint takes a Frame too:
                                                                  pivot=frame.origin, axis=frame.normal
  Axis    hinge door to:hinge_axis -> angle: angle in 0..tau rest: 0   1 DOF — rotate ABOUT
          (`anchor hinge_axis = axis(segment(…))`, a measured `@ axis`, or `frame.normal`)
  Path    slide car  to:rail       -> s:     ratio in 0..1   rest: 0    move ALONG
          (`anchor rail = segment(…)` — a ratio DOF scales by the rail length)
          travel cart to:track     -> t:     ratio in 0..1   rest: .25   raw Path stays articulated
          slide claw_r to:rail_r   -> s = grip            COUPLED DOF — derived off a driver param
Surface attach tile to:deck.top at:(u, v) [roll:θ]             3 DOF — fully pinned `at:(u,v)` may omit `roll:` (=0); otherwise pin or make params
```

⚠ **A coupled driver (`-> s = grip`) reads a `param` or a `let` — NEVER another
joint's DOF name.** A joint keeps its DOF in a namespace of its own, so a DOF name
is not a value binding and nothing binds it at build time (`E-DOF-DRIVER`). The size of
a part cannot read it either: `param bend` … `-> q = bend` … `cyl(r, 1 + bend)`. To make
several joints move together, declare ONE `param` and couple each joint to it:
`param slew: angle in 0..tau = 0` … `-> mast_angle = slew` … `-> jib_angle = slew`.
Animate the PARAM (`animate slew …`), which drives every joint coupled to it.

**THE KEYWORD LADDER: `attach` and a joint SEAT the same way; the keyword only adds
the DOF.** `attach part to:F` and `joint j = spin part to:F -> …` place `part`
IDENTICALLY — origin at `F`, oriented out of `F`'s normal. The spin then frees a
turn about `pivot=F.origin, axis=F.normal`. So converting a static mount into an
animated one is a one-keyword edit:

```
lamp_head = shape {
  part shade = cone(radius_base: 0.12, height: 0.14, radius_top: 0.06)
  anchor foot = frame(origin: (0, 0, 0), normal: (0, 0, -1))
}
bench = shape {
  param swivel: angle in 0..tau = 0
  part top = box((-0.4, -0.3, 0), (0.4, 0.3, 0.04))
  surface top_face = planar(normal: (0, 0, 1)) on top
  part head = lamp_head()
  attach head to:(top_face @ center)                              # static  — head at z 0.04
  joint swing = spin head to:(top_face @ center) -> az = swivel   # animated — SAME z 0.04
}
```

(Write ONE of the last two lines: two seating relations on one part is `E-RESEAT` /
`W-REL-OVERRIDE` — a part carries exactly one seat.) Add `by:<port>` on either
keyword to MATE a named face of the subject against the target instead of dropping
its origin there (`attach head to:F by:foot` / `spin head to:F by:foot`) — the two
outward faces press together, which is what you want when the subject's mounting
face is not its local origin.

⚠ **Four joint targets are PIVOT GEOMETRY and do NOT seat** — the part stays exactly
where it was built, and the target only supplies the pivot: a STACKED joint
(`on <joint>`); an **Axis** target (`F.normal`, `axis(segment …)`, `@ axis`) — a line
has no face to press; a **Path** target and every `travel`; and a target derived from
the SUBJECT ITSELF (`hinge rotor to:(rotor @ axis)`). Use `F.normal` — not the bare
`F` — when you mean "turn about this line, leave the part where I built it", and pick
the basis member for the axis you want (`.normal` / `.up` / `.right`). **Rotation
sense on a bare axis target**: positive DOF follows the right-hand rule about the
segment's `a → b` direction (`axis(segment(a, b))`) — swap the endpoints, or add
`reversed`, for the other sense. Pick the endpoint order so the motion you name
(`lift`, `open`) is the positive direction.

⚠ **A Path rail's ENDPOINT POSITIONS are ignored** — a bare-Path `slide` ADDS
`s·(b−a)` to the part's BUILT pose; only the segment's vector matters. WHERE you
draw the segment never places the part. **Build the part at its `s = 0` pose**,
then size the segment = the stroke. A rail drawn "from the start position to the
end position" does NOT carry the part to those positions.

**Worked: a horizontal spin axis held above a measured face.** A winch drum needs
an axis that is NOT on the post's own face — it floats `drum_h` above the post's
TOP, offset ±half the drum length along Y. Measure the face to a Frame, read its
`.origin` (a `Vec`), and build the two `segment` endpoints by Vec arithmetic.
The vector-arithmetic table is exactly four forms: `Vec ± Vec` component-wise,
`Scalar × Vec` / `Vec × Scalar` and `Vec ÷ Scalar` scaling. `Vec × Vec`,
`Vec ÷ Vec`, `Vec ± Scalar` and `Scalar ÷ Vec` are E-SORT — there is no
component-wise product spelled `*` (DECISIONS, "Vector arithmetic"). A prefix `-` is `* -1`,
for a vector too: `-v`. It touches its operand: `- v` is E-PARSE. The
members `.normal`, `.up` and `.right` of a Frame are unit vectors here
(`f.origin + f.normal * 0.1`):

```
winch = shape {
  part post   = cyl(radius: 0.05, height: 0.5)
  anchor top  = (planar(normal:(0,0,1)) on post) @ center
  let drum_h  = 0.12
  let drum_l  = 0.2
  anchor spin_axis = axis(segment(top.origin + (0, -drum_l/2, drum_h),
                                   top.origin + (0,  drum_l/2, drum_h)))
  part reel   = drum()
  joint spin  = hinge reel to:spin_axis -> turn: angle in 0..tau rest: 0
}
```

`spin_axis` is PIVOT GEOMETRY (the ⚠ above) — `reel` stays wherever you built
it; only its rotation reads the axis. To also SEAT the drum there, wrap the same
two points in a `frame(origin:…, normal:…)` instead and `attach`/`hinge to:` that.

⚠ **To seat a part ON another part, PREFER `attach` over a hand-typed `move`.** A literal
`move((x,y,z))` to a host's surface coordinate is FRAGILE: it bakes numbers that don't track
the host. Resize the host (or change a build param) and the moved part
silently drifts off the surface — it floats or sinks in. `attach part to:(planar(normal:…) on host
@ (u,v))` re-samples the host's ACTUAL geometry every build, so the seat co-varies
for free (`@ (u,v)` is a fraction of the face, `@ center` its middle). Reach for a raw `move`
only to place a part in the shape's OWN frame (a symmetric ± spread, a stack height), never
to land it on another part's face.
`aitna review --tier animation` finds such a `move` and gives the lines that replace it (`I-HAND-PLACED`). For a
centred part they are `part post = cyl(0.1, 0.4)` and
`attach post to:((planar(normal: (0, 0, 1)) on block) @ center) by:(planar(normal: (0, 0, -1)) on post)`.

**Where did it land? Ask, do not calculate.** `aitna measure FILE` prints the box of each part in the
world (min, max, size, in metres), the joint that moves it, the part that it sits on, and the point and
the normal of each seat. `--from flag --to arm.tip` adds the distance between two parts and their nearest points, or how deep
they are in each other. `--part arm.tip` selects, `--params '{"lift": 0.2}'` measures at a pose, and
`--json` is for a program. A param and the free value of a joint (`t`, or `arm.t` in an instance) both
work in `--params`. The boxes come from the mesh.

**`by:` a Frame port = a MATE (bolt two parts face-to-face).** Author BOTH ports
outward — a foot's normal points down out of the sole, the deck's up out of the deck —
and the mate presses them together: the part sits ON the target, right-side-up, no
computed z. Ports track geometry, so resizing either part keeps the joint flush:
```
attach cap to:(planar(normal:(0,0,1)) on tank @ center)
           by:(planar(normal:(0,0,-1)) on cap)            # cap seats flat on the tank top
attach b   to:(planar(normal:(0,0,1)) on deck @ center) by:foot
                                                          # bare = b's OWN `anchor foot = frame …` port
```
**Keep the FACE in the `by:` port — do not project it.** `by:(… on cap)` carries
the face, so on a curved host the seat sinks by the sagitta (the depth law reads
the face's extent). `by:(… on cap @ center)` is a FRAME: it seats tangent, inset
0, and `I-SEAT-TANGENT` flags it, as it flags a projected `to:` on a curved host. Project with `@ center` only when you want a
pure frame (a joint pivot, a measured point) — never in a seating `by:`.
**Ports are a sub-shape instance's ONLY surface** — selectors (`planar`/`cap`/
`cylindrical on …`) chart raw solids and cannot reach inside an instance: declare the
mount as an `anchor` in the shape and read it off the instance (`to:py.top`).
A port is any Frame: an inline selector (shown), a hand-built `anchor foot =
frame(origin:…, normal:…, up:…)`, or a named instance's anchor read off THAT instance
(`part b = beacon(stalk:0.9)` … `by:b.foot` — the port is positioned by b's args and
rides b's pipeline transforms). `up`/`right` set the rest roll; `roll:θ`/`flip` twist
about the target normal after the seat. ⚠ A mate turns a hand-built foot over: a foot with
`normal:(0,0,-1), up:(0,1,0)` on a seat with `normal:(0,0,1), up:(0,1,0)` turns the part by
half a turn. Write `up:(0,-1,0)` on the FOOT to keep the part as it was built. Without `by:` the part's own +Z simply orients
out of the target face (a knob pointing out of a panel). An `axis`/point `by:` is a
plain mount handle (pivot alignment), not a mate.

**One-liner bolting — the subject can be an instance call:**
```
attach beacon(dome_r:0.2) to:dorsal by:foot     # seats a fresh beacon by ITS OWN foot
attach beacon(dome_r:0.14) to:stbd_hp by:foot   # a second one, its own args
```
Each anonymous attach mints an implicit part (auto-named `beacon`, `beacon_2`, … in
output/IR). Bind the instance (`part b = beacon(…)`) when something else must address
it later — a `finish`, a selector host, a joint `on` it, or the next unit in a stack
mating onto ITS port (`part mid = drum(…)` … `attach mid to:base.top by:bottom` …
`attach roof to:mid.top by:underside` — a bound instance is a legal attach subject,
and the chain rides the parenting graph tier by tier).

**What you attach to a port rides it.** `attach tool to:arm.pad` fixes `tool` to the
part of `arm` that the port sits on. If a joint of `arm` moves that part, the tool
moves with it, and so does everything mounted on the tool. Write no joint and no
`on` for this. Measure the port off the part that moves (`anchor pad =
(planar(normal:(0,1,0)) on tongue) @ center`): a port hand-built from literals
(`frame(origin:(0,0,1), …)`) names no part, so its payload stays with the instance
as a whole. Worked example: `assets/lib/mechanism_chain.aitna`.

**The kit pattern (compose self-contained units) — measurement lives INSIDE the unit
that owns the geometry, composition outside.** Each unit declares its mount as an
`anchor` MEASURED off its own built solid (a `cap`/`planar` selector on its raw part);
the kit reads ports off instances and mates them. Because each port re-samples its
unit's actual geometry every build, a resize on either side carries the other along —
no hand-tuned heights anywhere:

```aitna
pedestal = shape {
  param mast_h: distance in 0.3..0.9 = 0.45
  part body = cone(radius_base:0.36, height:mast_h, radius_top:0.16) |> move((0, 0, mast_h/2))
  anchor top = (cap(at:end) on body) @ center      # measured off the BUILT top face
}

antenna_head = shape {
  part collar = cyl(0.1, 0.03)
  part rod    = cyl(0.02, 0.3) |> move((0, 0, 0.165))
  anchor foot = planar(normal:(0,0,-1)) on collar   # its own underside FACE, outward
                                                    # (no `@ center` — a seating port
                                                    # keeps the face; see "Seat by a FACE")
}

relay_mast = shape {
  param mast_h: distance in 0.3..0.9 = 0.45
  part base = pedestal(mast_h: mast_h)
  attach antenna_head to:base.top by:foot   # ports mate: raise mast_h, the head rides along
}
```

The division of labour: `pedestal` measures its own top (only IT can — selectors chart
raw solids), `antenna_head` names its own underside, and the kit is pure composition —
one `attach`, two ports, zero coordinates.

A unit may also expose a whole REGION as its port — an anchor holding an unsampled
Surface — when the composition site should choose the spot: `anchor side_wall =
planar(normal:(1,0,0)) on body` in the unit, then `attach lamp() to:(cab.side_wall
@ (0.5, v)) by:foot` in the kit. The chart re-samples the unit's built face every
build, so the `(u,v)` seat tracks a resize the same way a sampled port does.

**A joint MOUNTS the same way — the identical seat, plus its DOF:**
```
joint scan = spin turret(barrel_l:0.6) to:hardpoint by:foot -> az: angle in 0..tau rest: 0
joint sway = spin rotor to:(planar(normal:(1,0,0)) on mast @ center) by:foot reversed -> a: angle in 0..tau rest: 0
```
`by:` on a hinge/spin/slide seats the subject exactly like `attach … by:` (the same
mate — a spinning turret is placed like a static beacon), then frees the DOF about the
TARGET port: pivot = its origin (the mated ports' origins coincide, so this is also
where the subject's port sits), axis = the target's outward normal. Positive DOF turns by the
right-hand rule about that normal; the bare `reversed` flag picks the other sense (the
sign is an authoring choice — once chosen it survives mirrors and re-mates with no
driver negation). A bare-`axis` port pair CO-aligns the line instead (origins
coincident — nothing to press). Instance-call subjects work here too.

**A SLIDING mount is an Axis×Axis mate** — the unit names its own glide LINE (a
piston rod's spine, a drawer's runner, a trolley's clamp bore), the host names the
track line (BOTH ports `axis(segment(…))` — the Axis pair is the mate), and the
mate seats line-on-line: each line's MIDPOINT is its seat point (midpoints
coincide — author the two segments so their midpoints are where the unit should
rest), and axes authored in the SAME direction seat by pure translation (a drawer
authored upright slides upright). The DOF translates along the mated line; a
`ratio` DOF is a fraction of the track's length:
```
rod_unit = shape {
  part rod = cyl(0.03, 0.4) |> move((0, 0, 0.2))
  anchor spine = axis(segment((0, 0, 0.05), (0, 0, 0.35)))    # its glide line
}
piston = shape {
  param stroke: ratio in 0..1 = 0.3
  part body = cyl_body()                                  # exposes `anchor bore = axis(…)`
  joint push = slide rod_unit() to:body.bore by:spine -> s = stroke
}
joint pull = slide tray to:cabinet.track by:runner -> s: ratio in 0..1 rest: 0   # a drawer
```
For a unit that exposes no line port (a sealed library part with only a face
`foot`), slide a CARRIAGE along the track and attach the unit to the carriage by
its port — the carriage is the trolley, and the whole seated subtree rides its
DOF (`joint feed = slide shoe to:gantry.track by:clamp` … `attach pod
to:(planar(normal:…) on shoe) by:foot`).

**Multi-DOF mounts = stacked joints on one mounted unit** (the octopod law, on the
mount surface): the `by:` joint seats the unit and frees DOF one; each further DOF is
a joint `on` the previous, its axis spelled off the SUBJECT's own ports (or a
host-declared anchor written at the unit's authoring pose — it rides the seat):
```
joint pan  = spin  head to:mast.top     by:foot -> az = sweep         # seats + DOF 1
joint tilt = hinge head on pan to:head.tilt_ax  -> el = nod           # DOF 2 rides pan
joint ride = slide pod to:gantry.track by:clamp -> s = glide          # or a slide base…
joint look = spin  pod on ride to:pod.pan_ax    -> az = 0.8*sin(phase) # …with a spin on it
```
The stacked axis may also read the TARGET's port frame (`to:base.top.up` — pitch
about the mount port's in-plane axis: a true interface gimbal with zero extra
anchors); a sibling part's port is host truth and never re-seated. Mirrored
multi-DOF units follow the pseudovector law per axis: axes ⊥ the mirror plane keep
their sense (mirrored knees kneel the same way), axes ∥ the plane sweep
mirror-symmetrically (twin scan dishes converge/diverge together).

**Attach DISTRIBUTES over a stamp.** `attach` on a `mirror`/`ring`/`radial`/`linear`/
`grid`/`chain` of a rigged sub-shape seats EACH copy through its own stamp map (not the
whole group onto one anchor). One line → the whole family:
```
part arms = mirror(axis:x) of { arm }
attach arms by:shoulder to:(planar(normal:(1,0,0)) on body @ (0.5,0.6))  # +X side face; the mirror seats the twin on the −X side
part bolts = ring(count:6, radius:.4) of { bolt }
attach bolts to:(planar(normal:(0,0,1)) on plate @ (0.5,0.5))            # each bolt lifted onto the face at its ring angle
```
Bare `by:shoulder` seats each copy by its OWN carried `anchor NAME` handle (its shoulder,
not its origin). Copies keep their joints; a mirror's reflected copy keeps correct hinge sense.
⚠ Each copy lands where its STAMP maps the seat, so aim the seat at a spot the stamp actually
SEPARATES: a ring radius, a side face, an off-centre `(u,v)`. A seat ON the symmetry axis (a
`mirror`-plane centre like a face's `@ (0.5,0.5)` the mirror bisects) maps to ITSELF — the
copies stack. For a symmetric spread that isn't a face seat (legs at body corners), a params-
derived `move` in the shape's own frame is simpler and tracks too (`move((len/2-inset, …))`).

Relation resolution on ONE part:
`attach` = static relation
`joint`  = articulated relation
`attach p … ; attach p …` → later wins, warn
`attach p … ; joint … of p …` → later wins, warn
isolated `joint … of p … ; attach p …` → later wins, warn
`joint j2 of p on j1 …` / clear shared-frame 2-DOF stack → VALID composition, not override
replacing a joint that has live `on`-dependents → hard error

### Bindings, roles & scope (with examples)

```
let     let r: Distance = 0.3                     local value/template (private; `: T` optional)
        (sort names are CASE-INSENSITIVE: `Distance` = `distance`, `Solid` = `solid`, …; a word that
        is no sort is E-SORT. A colour is a `Vec3`)
fn      fn cap(r: Distance): Surface = disc(r)    reusable typed function (returns a VALUE)
        An argument must have a meaning for its param: a `Solid` for `r: Distance` is E-SORT.
        The body must fit the sort after `)`: `fn f(): Solid = 3` is E-SORT.
        ONE NUMBER IS NO VECTOR: with `v: Vec`, `f(1)` and the default `v: Vec = 1` are E-SORT. Write `f((1, 1, 1))`.
        A COUNT IS NO DISTANCE: with `n: count`, `cap(n)`, `cube(n + 1)` and `move((n, 0, 0))` are E-SORT.
        Multiply it by the size of one: `cap(0.2 * n)`, `cube(6 * n)`. A count times or divided by a number
        is a plain number, and it fits a size and a `count:`. A literal is a legal distance: `cap(1)`.
        fn arm(p: Frame): Solid = { let a = …  let b = …  result a ∪ b }   block body: `let`/`fn`
        Legal at FILE scope and INSIDE a shape body alike (two r26 authors both hedged on this);
        a shape-body fn sees the shape's params/lets — passing them explicitly is fine but not required.
        locals then `result <expr>`. A fn/closure denotes a value, never a part — no `part`/
        `emit`/etc. inside (so emit stays shape-scoped). Closures take blocks too:
        `of { f: Frame -> let s = stud(f)  result s |> bevel(0.01) }`. Single-expr form needs no
        braces. (`result` is the block-result keyword only inside `{}` — a free name elsewhere.)
        A param can have a DEFAULT VALUE: `fn walnut(trunk: Frame = along_x): Material = …`. Then
        `walnut`, `walnut()` and `walnut(trunk: along_z)` are all legal, also as `mat.walnut` from an
        import. The bare name is the call with no arguments, if EACH param has a default; else E-ARG.
        A default reads the names around the `fn` and its other params (`h: distance = 2 * w`), and no
        name of the caller. `x |> f` stays `f(x)`.
        A `fn` may take ZERO params — `fn boss(): Solid = cyl(0.05, 0.06)`, called `boss()` or `boss` —
        legal wherever any other fn is (a block body, a pipe, an instance seat).
        REACH FOR IT ON REPEATED STAGES. N near-identical bodies differing in a handful of
        constants (telescope segments, a stack of struts, tiers of a mast) is the textbook `fn`:
        hand-copied bodies are exactly where per-stage drift bugs live, and I-LET can't see them
        (it matches sub-expressions TEXTUALLY, so no two stages collide) — I-FN is the rule that
        can. Worked example: `eval/programs/telescoping_mast_v2.aitna`, whose five segments are
        one `fn tube(…)` called five times while the joint chain stays explicit.
part    part body = cube(1)                        output node (identity; emitted by default)
param   param n: count in <3,4,6> = 4             interface param, set at build (BUILD DOF)
        kinds are DISTINCT types (count·index·angle·distance·length·scale·ratio·bool·choice);
        omit `in …` ⇒ full math domain. Hard: count/index = int≥0, length ≥0, default ∈ domain.
        A caller must stay inside too: `leg(n: 5)` and `--params '{"n": 5}'` are E-CONSTR for the
        `n` above, and so are values that make a `where` of the shape false. A computed value and
        each sample of a clip are checked at build.
        ⚠ A WINDING NUMBER needs no `in`. If a caller drives the param past one turn or one lap
        (`leg(phase: drive + i * tau / 4)`), leave `in` out: `param phase: angle = 0`. Do not wrap
        the argument with `mod(…, tau)`: the joint then runs back from the end to the start in a clip.
        Lint only (W-RANGE, still valid): angle beyond ±tau (also a plain `rotz(30)`), ratio outside [0,1], scale ≤0, zero size.
        A bare `param` is a BUILD DOF (set when the asset is built/imported; baked at build) — NOT animated.
animate animate spin loop · animate aperture over 0..1 pingpong · animate tilt 0..1 once
        marks a param OR a joint as a RUNTIME animation channel (the renderer/exporter drive it
        over time). `over <range>` optional (defaults to the channel's domain / a full turn for an
        angle); mode loop|pingpong|once. ONE line per joint or param, or one in each `clip`: a second one is E-ANIM. Joints are channels by default; `animate` overrides drive.
        A param channel may feed a transform (rot*/move/scale), a `material` channel, or a SIZE of a
        primitive, a flat region, an `extrude` or a `loft`. Hard E-ANIM: a piece that moves or changes
        its size under a boolean, a `weld`, a `bevel` of a solid or another operation that makes new
        triangles, and a count.
        A baked clip (GLB export, tracks) uses the slider values of the build for every OTHER
        param, so `-> az = swivel * k` with `k` at 2 bakes twice the turn.
        MATERIAL (appearance) channels ARE animatable in a Blender render and the live view, but NOT in a
        GLB: the export keeps the value at rest and says `W-ANIM-MATERIAL` — a `param` fed into a `finish` material's
        base_colour / emission / emission_strength / alpha / metallic / roughness pulses over the
        frame range (the renderer keyframes the shading node input per frame; no mesh rebuild, so it
        composes natively with the rig — a pulsing light on a spinning part). Spelling is the SAME
        param→channel model: `param blink: ratio in 0..1`; `let lamp = material(emission:(1,.1,.05),
        emission_strength:(0.5 + 8*blink))`; `finish dome with:lamp`; `animate blink loop period:1.2`.
        Emission needs an EEVEE/shaded preview to VISUALLY glow (base_colour/alpha show in Workbench
        too). A GEOMETRIC blink (slide a lit lens out of a housing with a `slide` joint) is still
        valid and reads well when you want the light to physically move; the material channel is the
        direct route when only the appearance changes. Drive several lights as a travelling WAVE by
        giving each finish an `emission_strength` off one param with a per-index phase offset.
        TRAVELLING TRACE (a glowing pulse that scrolls ALONG a shape): `material(emission:(c),
        emission_strength:k, flow:<param>, flow_width:0.15)` — `flow` (0..1, animate it) is a bright
        band's position along the geometry's arc-length U (the U a `sweep` bakes into its tube),
        `flow_width` its length. Ideal on an edge-swept wireframe: `part w = sweep(disc(0.02)) along
        (edges(frame))`; `let trace = material(emission:(0,1,1), emission_strength:9, flow:phase)`;
        `finish w with:trace`; `animate phase loop`. With `flow` set, `emission_strength` is the
        band's PEAK brightness; the rest of the tube keeps a faint always-on glow (so the wire reads
        as a lit circuit with a charge running through it, not a band over a black tube).
        The band flows continuously across an assembled
        loop (M1). For a coarser edge-by-edge CHASE instead, `map(edges(s)) of { e -> sweep(p) along
        e }` then a material CYCLE `finish w with:[m0,m1,m2,…]` staggers a pulse copy-to-copy.
        A param that picks a DESIGN (a tooth count, a number of planets) takes a choice set:
        `param teeth: count in <13, 17, 21> = 17`. A range `lo..hi` is a value that a hand can sweep, so the
        `mechanism` review moves it through the range as if it were a motion. It does not move a choice.
clip    clip wave = {                          # one animation of the GLB, with this name
          animate shoulder once period: 2      # one `animate` on each line, and nothing else
          animate wrist pingpong period: 0.5
        }
        Stands in the body of a shape. One joint can move in many clips, each time in another way:
        `clip open = { animate lid once period: 1 }`, `clip shut = { animate lid over 1..0 once period: 1 }`
        (with no `over`: the full range; a range can go down). A joint that a clip does not name is at
        rest in it. With one `once` line the clip plays one time, and its `loop`/`pingpong` lines run until
        the longest `once` ends. An `animate` OUTSIDE the clips runs under each of them (`loop`): use it for a
        fan or a light, never for a joint of a clip (E-ANIM). `part tool = gripper()` brings the clips of
        `gripper` as `tool__grab`. The review plays one clip at a time, so two arms that only
        meet in two different clips are no clash. `clip` is no reserved word.
sequence  sequence extend = [                  # clips one AFTER the other: one animation with this name
            { animate door once period: 1 },                    # a step: a block, or the name of a `clip`
            { animate leg over 90°..0 once period: 2 },
          ]
          sequence retract = [{ animate leg once period: 2 }, { animate door over 80°..0 once period: 1 }]
          A joint stands at the first value of its first step from the start (the leg is folded while the door opens),
          and after its step it holds the end. Ranges are absolute: start each step where the one before ended, or it
          is W-ANIM-JUMP (a jump on purpose: `# aitna-ignore: W-ANIM-JUMP` on the line of that step). Each step needs a `once` line (E-ANIM). No sequence in a sequence. Lines that run together stand
          in ONE step. It plays one time.
sets    rangeset cut = [blade_out, lift over 45°..90°]     # these joints work together
        rangeset park = [lift, blade_out = 0]              # `= v` holds a joint (a number or an expression)
        For `aitna review --tier=mechanism` alone. With NO `rangeset` it tests all joints in all combinations, which is right
        for a crane. A robot with two arms that never work together needs one set for each way of use. An entry is a joint,
        its DOF or a param; for a joint that follows a param (`-> s = blade_out`) write the param. A clash in a set is
        W-CLASH. A clash in no set is I-REACH, which is no fault. A joint in no set is tested alone. A smaller range hides
        a clash and does not repair it: write `over` only where something real stops the joint.
inside  animate left.swing over 0..90° once period: 1       # a joint of the shape in `part left = arm()`
        `PART.JOINT`, in `animate`, in a step and in a `rangeset`; deeper with each part, `cranes.unit.swing`. For an array it is that
        joint of each copy. Write the JOINT, not its DOF. A joint that follows a param of its shape cannot move from here: give
        the param in the call, `arm(bend: q)`, and animate `q`.
pick    param inlay: Material in <fresh, aged, brass.old> = aged        a param that picks a NAMED THING
        param tint: Vec3 in <navy, sand> = navy                         (a colour)
        param handle: Solid in <knob, lever> = knob
        param dorsal: Shape in <twin_cannon, radar.dish(), radar.pole(height: 2)> = twin_cannon
        The kind is `Material`, `Vec3`, `Solid` or `Shape`. `Shape` is any geometry, also an assembly with
        ports and joints; `Solid` refuses an assembly. Use the param as the thing itself:
          finish body with: inlay  ·  part gun = dorsal  ·  attach gun to: … by: foot  ·  map(count: 3) of { i -> handle |> … }
        A build with the option `v` IS the program with `v` in the place of the param. So do NOT number the
        styles and test the number (`when_is(style, 1)`): write one shape, `let` or `fn` call for each style.
        An option is a name, a member of an import or a call. It can read the other params
        (`<spokes(n: spoke_count), turbine>`). A literal has no name: bind it with `let` first.
        EACH option must be legal, not only the default: its sort, and each port that the shape reads
        (`gun.tip` needs `anchor tip = …` in every option, else E-PORT-MISSING names the option and the port).
        An operator works on a pick as on the option: `tint * 0.5` for a `Vec3`, `handle ∪ plate` for a `Solid`.
        `animate` of a pick is E-ANIM: it has no value between two options.
        Pass one on by name: `cab.drawer(handle: cab.lever)`, or `drawer(handle: lever)` in the same file.
        A pick can go on to a part: `mount(gun: dorsal)`, when each option of `dorsal` is an option of `gun`.
        From outside: `--params '{"handle": "lever"}'`. `param x: choice in <a, b>` stays a choice of NUMBERS,
        and from outside it takes the name of an option too: `--params '{"size": "large"}'` for `param size: index in <small, large>`.
preset  loadout scout = [leg_length = 1.4, armour = 0.1, livery = glacier]   # a model with a name
        A `loadout` in the body of a shape gives its params values that look good together. A param that it does not name takes its
        DEFAULT. A value is a constant inside the domain, or the name of an option; it reads no param. Only params of this shape, no
        joint (a `rangeset` has those), and no param of an instance. Write two or three for a model with many knobs.
        `--loadout scout` builds, measures or reviews one, and `aitna review` looks at each of them (`options` in its answer).
constraints — route by kind:  a = expr  → `let a = expr` (derived, acyclic; NOT a param)
                              a < b / relation must hold → `where a < b`  (pure check, compile-time;
                              the checker also FOLDS each predicate at the param DEFAULTS —
                              a constraint false at rest is W-WHERE-REST, an authoring bug)
                              mate / alignment → `attach`/anchors (§10), not a constraint
                              (no solver: `where` is checked not solved; narrowing is a search-layer job.
                              The rule travels with the model — later automatic tuning re-checks it per
                              candidate, so an out-of-rule tuning is rejected, not silently built)
anchor  anchor grip = frame(origin:(0,0,1), normal:(0,0,1), up:(0,1,0))   (Frame|Path|Surface handle)
surface surface top = planar(normal:(0,0,1)) on plate   region-selector of a SOLID (not needed for a Surface part)
joint   joint e = hinge fore to:elbow -> angle: angle in 0..2.4 rest: 0.6   (independent DOF param)
        joint r = slide fb to:rail_r  -> s = grip                       (COUPLED: derive off a driver param.
          UNITS BY SORT: a `ratio`-typed DOF/driver slides a FRACTION of its anchor rail (0→1 = the whole
          segment — resize the rail and the motion follows); a `distance`/`length` one slides ABSOLUTE
          units. Same law for `travel` along a path, and for a `hinge`: `angle` = absolute radians,
          `ratio` = a fraction of a FULL turn (0→1 = one revolution, ×τ) — a `distance`/`length` on a
          hinge is a translation-on-rotation error (E-DOF; use `slide` for a linear stroke). A length over a
          radius is an angle: `-> a = rope / 0.03`.
          `animate j over 0.25..0.75` is in the unit of the DOF too: here, the middle half of the rail.
          DOF 0 IS THE PLACE OF THE PART, not the start of the rail. With `by:` a slide seats the part at the
          MIDDLE of the rail, so `ratio in -0.5..0.5 rest: 0` covers the rail (`W-RANGE` notes the -0.5; keep it), and
          `0..1` goes half a rail beyond the end. With no `by:` the part stays where you draw it: draw it at the start of the rail for `0..1`.
          Kind flows through arithmetic (`drive + 0.02` stays
          ratio; `extend * stroke_len` with a typed length is an absolute stroke), and a call has the result
          kind of its `fn`: `fn reach(a: ratio): length = …`, `-> s = reach(drive)`. If neither can be read
          off the expression the checker warns W-DOF-UNITS and the historic default applies — type the
          driver instead of guessing.)
        joint hub = spin rotor to:axle                                  (a wheel/rotor/turntable: a hinge whose
          DOF defaults to a full-turn 0..tau (cyclic) angle AND auto-`loop`s — that one line is a COMPLETE
          spinning wheel: no `->` DOF clause, no `animate` statement needed (only hinge/slide require the `->`).
          Add `-> r = driver` / your own `animate` to control it, or an explicit independent clause
          (`spin wheel to:axle -> turn: angle in 0..tau rest: 0`) — a `spin` takes a `->` DOF clause
          exactly like a hinge, and the clause replaces the cyclic default. Use this, NOT a `rotz spin` transform channel.
          A sub-shape's own channels ride its INSTANCES: a helper shape's bare `spin` (or its own `animate`
          on a joint or a param) keeps running in every copy — an instanced clock hand sweeps, an idling
          beacon head scans — while a copy whose DOF you couple (`-> r = driver`) follows your driver
          instead, and so does a copy whose param you give: `gun(flex: q)`; `gun(flex: 0.5)` stands still.)
        joint run = travel cart to:track -> t = drive                   (move a part ALONG a curve: `to:` is a
          PATH (polyline/catmull/arc/.rail), the DOF an arc-length `ratio in 0..1` (0=start, 1=end), the part
          orienting +Z to the path tangent as it goes. CLOSED path ⇒ the fraction WRAPS (a conveyor/chain loop
          circulates). For a STRAIGHT axis use `slide`; `travel` is for curves (a slide on a curve won't trace it
          → I-TRAVEL). Followers on one curve = `map(count:n) of { i -> cart(t: drive + i/n) }` (see instancing).
          `drive + i/n` goes above 1, so the cart declares `param t: ratio = 0`, with no `in 0..1`: a closed path wraps it.
          A travel part is RIGID — it gets ONE frame (point + tangent), so keep it SHORT along the path: geometry
          that extends far along the travel direction cuts curves as a chord and visibly disconnects from the
          surface it rides (→ I-TRAVEL-SEG). For a long shape (a belt cleat, a chain of plates), split it into
          short segments, one travel joint each, at staggered t offsets: the path then draws the shape and the
          pieces articulate. Sharp corners (end rollers) are fine — a rigid piece pivots there legitimately.)
a `slide` DOF MULTIPLIES the rail vector: `slide … to:(segment(a, b)) -> s` moves the part `s·(b−a)`,
        so size the segment = the full stroke and `s` is a 0..1 fraction, OR use a unit-length segment and `s` is a
        raw length (the DOF's declared kind — `ratio`/`distance` — sets the domain/manifest, not the motion scale).
        The displacement ADDS to the part's BUILT pose; the segment's absolute position is IGNORED —
        build the part at its `s = 0` pose (the ⚠ "endpoint positions are ignored" above).
anchor `to:` a joint by SORT — hinge: an Axis (`axis(segment(a, b))`, pivot=midpoint); slide: a Path rail
        (`segment(a, b)`); either also takes a Frame:
        pivot((0,0,.2), about:(0,1,0))       sugar for `frame(origin:(..), normal:(..))` — pivot=origin, axis=normal
          ⚠ a Frame SEATS the part: its +X, +Y, +Z go to the frame's right, up, normal. With the
          normal +Z and no `up:` the part keeps the axes that you built it with.
        joint pitch = hinge barrel to:(pivot((0,0,.2), about:(0,1,0))) -> a: angle in -.4..8 rest: .2
        rotor @ axis  ·  housing @ center   DERIVED frame MEASURED from geometry (cyl/cone/prism/revolve
          axis, bbox centroid): the pivot/axis TRACK build params instead of drifting off a literal —
          prefer these for parametric/animated assets (`hinge rotor to:(rotor @ axis) -> a: angle in 0..tau rest: 0`)
        tube @ 0.5  ·  rail @ 0.5            point ALONG a spine (a sweep, or a Framed Path) at arc-fraction
          t, with the rail tangent — `@ 0.5` = halfway. (`hinge tube to:(tube @ 0.5) -> a: angle …`)
        2-DOF on ONE part = two hinges sharing ONE frame (origin auto-shared, axes via `.normal`/`.up`/`.right`):
          let hip: Frame = pivot((0,0,0), about:(1,0,0))
          joint swing = hinge thigh           to:hip.normal -> a: angle in -.6..6 rest: 0
          joint lift  = hinge thigh on swing  to:hip.up     -> b: angle in 0..8   rest: .2
chains  `on <joint>` nests one joint INSIDE another's motion (the child rides the parent), so a
        kinematic chain composes — sliding/spinning the parent carries the whole subtree:
          joint rail     = slide carriage to:track                -> shift: length in 0..1.4 rest: 0
          joint shoulder = hinge upper on rail     to:sax         -> swing: angle in -.8..0.8 rest: 0
          joint elbow    = hinge fore  on shoulder to:eax         -> bend:  angle in 0..2 rest: .4
        Now rail·shoulder·elbow accumulate: the rail carries the arm, the shoulder carries the
        elbow+forearm, the elbow bends the forearm on top. Without `on`, nesting is INFERRED when
        a part is positioned relative to another (forearm `|> move((upper @ center))` → forearm
        rides upper's joint); but a chain threaded only through shared scalar lets (`elbow_z =
        lift + upper_len`) is NOT connected — joints stay independent and I-MOUNT flags it. Make
        the linkage explicit with `on` (robust to a build param changing a `move`).
reuse   a helper `shape` can be used as an ordinary part VALUE, not only inside a stamp body:
          pod = shape { part shell = cube(0.2) }
          tower = shape {
            part lower = pod |> move((0.3,0,0.2))
            part upper = pod(scan: phase) |> move((0.3,0,0.7))
          }
        Rule:
          bare `pod` = instantiate that helper shape with DEFAULT params
          `pod(args…)` = instantiate it with EXPLICIT param binding
          both evaluate to a reusable sub-assembly value (`Group{rig}` if it has joints)
          rigid pipes preserve it (`pod |> move(…) |> rotz(a)`)
        An OPTIONAL unit stays an instance and empties itself: `param present: index in <0, 1> = 1`
        in the unit, and `part case = group([map(count: present) of { k: index -> … }])` for its
        parts. Its joints may stay. Do not stamp a rigged unit with `count: 0`: an `attach` of the
        empty array is an `E-DROP`.
        Use this for local reusable modules. It is VALUE-level reuse, not by itself a static
        membership edge — if separate authored parts must stay mounted to a moving host, say so
        with `attach` / `joint`.
instancing a JOINTED sub-shape (`leg` is a `shape {…}` with joints — NOT a `fn`;
  a fn can't declare joints. Its rig replicates per copy, frame-posed, animated natively):
  1 uniform   place(ring(count:8, radius:r)) of { leg }              all copies, leg's rig stamped 8×
  2 per-inst  place(ring(count:8, radius:r)) of { i: index -> leg(phase: drive + i*…) }  wave/gait
  3 sequential chain(count:n) of { i: index -> seg(bend: gait(phase - i*lag)) }  tentacle/spine (below)
  4 explicit  separate parts/joints, each its own param            fully independent (n DOF)
  · the closure body resolves to the sub-shape: a bare `leg`/`leg(args)`, optionally posed by
    rig-preserving pipes (`leg(…) |> move`) or a `result` block — the rig survives. Prefer the
    combinator frames (ring `at:`/`radius:`, linear `offset:`) for placement; `|>` is for an extra
    per-copy offset. (A FOLD like `weld` drops the rig — then it's plain geometry, not a rig.)
  · **`mirror` replicates a rig like the stamp combinators**, and the copy is the TRUE
    mirror image — motion included, no caveats: a mirrored knee bends the same way, a
    mirrored wheel rolls forward, outboard details land outboard on both sides. Model ONE
    side as if the other didn't exist; mirror does the rest. THREE tiers, like every stamper,
    one instance ordinal (i = 0 original, 1 reflected): `of { leg(…) }` evaluates ONCE and
    mirrors it (the sides move as mirror twins); `of { i: index -> leg(phase: stride + i*pi) }`
    re-evaluates per side — per-side ARGS, so a trot's antiphase pair is one line;
    `of [plain_wing, radar_wing]` cycles the LIST, so the two sides are different PARTS —
    the tool when one side carries an antenna and the other does not (copy i takes
    `elems[i % len]`, the same cycling law as `finish … with:[m0, m1]`, which varies only
    the material). EVERYTHING in the
    block reflects, transforms included: `leg(…) |> move((0.2, 0, 0))` spreads the pair to
    ±0.2 — write the one positive offset, never derive a signed offset from `i`. `axis:` is `x`|`y`|`z`;
    `normal:(v)` mirrors about ANY plane orientation (a true reflection — a mirrored rig
    still keeps the correct hinge sense); `at:(p)` names a POINT on the mirror plane for a
    plane not through the origin (works with axis: and normal:). Mirrors COMPOSE —
    nest them for higher symmetry: `mirror(axis:y) of { mirror(axis:x) of
    { leg(…) |> move((0.2, 0.3, 0)) } }` seats all four quadrant copies from one leg. The
    per-copy `move` is fine for the pair's SPREAD (a distance in the shape's own frame); to
    land the copies ON a host face, `attach` the stamped part instead (it distributes — the
    ⚠ note in the attach section — so the seat tracks the host, a raw move to its surface
    does not).
  · `map(count:N)` lays frames at the ORIGIN (copies stack) — for a fan use `place(ring(…))`.
    `map(ring(…))` is an error: map takes a count, not a FrameSet (E-INSTANCE).
  · the sub-shape must COUPLE a joint to the driven param (`joint h = … -> dof = …phase…`); an
    independent DOF (`-> dof: angle in …`) can't be driven and the rig stays inert → I-INERT.
  · a 2-DOF joint = two hinges on the SAME part, the 2nd `on` the 1st (`hip_swing … on hip_lift`).
  · `place`/`ring`/`radial`/`grid`/`linear` copies are mutually INDEPENDENT (each rides the world or
    its own internal chain) — a fan/ring of limbs. For a tentacle/spine where segment i rides i-1, use
    `chain` (below), the cross-copy sequential fold — no hand `on`-nesting.
chain (sequential fold — tentacle / articulated spine; the cross-copy sibling of `place`):
  part arm = chain(count:5) of { i: index -> segment(bend: gait(phase - i*lag)) }
  · copies stack TIP-TO-TAIL along +Z (each copy's base seated on the previous copy's measured top —
    an accumulating fold, not a fixed offset), giving a straight BIND POSE; the curl emerges from the
    rig, not the static stack.
  · copy i's root joint is AUTO-WIRED to ride copy i−1's leaf (the cross-copy `on`-link `place` omits),
    so one driver curls the whole chain and the deflection COMPOUNDS toward the tip.
  · the segment's mating DOF MUST couple to the index/driver (`of { i -> seg(bend: …i…) }`) — a bare
    `chain(count:n) of { seg }` leaves the per-copy DOFs uncoupled → inert (I-INERT). The segment is a
    `shape` with ONE root joint (its own DOF is the link); `chain` reuses that, it adds no mate joint.
  · segments lay along the segment's +Z (cyl/cone axis); the tip-to-tail pitch is each copy's measured
    Z-extent (+ optional `gap:`). v1 is linear/+Z; curved bind poses + imported segments are later.
emit    emit [back, seat]            OPTIONAL — reorder/exclude/collapse; else all parts emit
scope   at:(0,0,1) is local · at world:(0,0,1) global · mirror(axis:x) of {…} local
import  import "lib/parts" as p      →     p.bolt(0.06, 0.12) · place(fs) of { p.tank }
        import std "materials" as mat   →     finish body with: mat.brass   (the standard library, no file needed)
naming  Capital = sort (Surface, Frame) · lowercase = keyword (surface, frame)
```

### Modules — `import` (sharing parts/presets across files)

A file is a module. Its **top-level** bindings (`let` / `fn` / `shape`) are its
exports; whatever you declare at file scope is what an importer can reach. A
"preset library" is nothing special — it's a file of named closures you import
instead of pasting inline.

```
# lib/fasteners.aitna  (a library: just top-level fns/lets, no shape needed)
let wall: distance = 0.02
fn bolt(head_r: distance, grip: distance): Solid = { … }

# asset.aitna
import "lib/fasteners" as hw          # path is RELATIVE to this file; .aitna implied
widget = shape {
  let a: Solid = hw.bolt(0.06, 0.12)  # qualified member, paren call
  let t: distance = hw.wall           # members can be values too
  part body = a ∪ (cyl(hw.wall, 0.3))
}
```

- **Resolution** is relative to the importing file (`"lib/x"` → `lib/x.aitna`).
- **`alias.member`** must be one of the imported file's exports — an unknown
  member is a hard `E-NAME` that lists what IS exported. A call of a member gets each
  check of a local call: `materials.brushed_steel(0.3)` is `E-CALL`, because it is a value.
- A `let` of a module can hold a ready-made instance: after `let guard = cannon(yaw: 45°)`,
  `part gun = kit.guard` is that instance, with its joints and its motion.
- **No re-export**: a module's surface is exactly its own top-level bindings;
  imports don't leak through. Missing files and **import cycles** are `E-IMPORT`.

### Ready-made materials — `import std "materials" as mat`

Real metals and woods ship with the language, each with its look and its real density. Use them before you write your own. A coated
one is complete too: a part with `mat.anodized_blue` weighs what aluminium weighs, so it needs no `inside:`.

```
import std "materials" as mat            # `std` = the standard library: no file and no path

shelf = shape {
  part board = cube((0.5, 0.18, 0.024)) |> bevel(0.002)
  part bracket = cube((0.03, 0.14, 0.006)) |> move((0, 0, -0.015))
  finish board with: mat.walnut
  finish bracket with: mat.anodized_blue
}
```

- **Metals:** `steel` `stainless_steel` `aluminium` `brass` `bronze` `copper` `titanium` `cast_iron` `chrome` `black_oxide`, and with
  brush lines `brushed_steel` `brushed_aluminium` `brushed_brass` `brushed_bronze` `brushed_copper` `brushed_titanium`.
- **Anodized aluminium:** `anodized_clear` `anodized_black` `anodized_red` `anodized_orange` `anodized_gold` `anodized_blue`
  `anodized_purple`, or any colour: `mat.anodized_aluminium(colour: (0.1, 0.4, 0.2))`. Painted steel: `mat.powder_coated_steel(colour: …)`.
- **Woods:** `walnut` `oak` `red_oak` `maple` `cherry` `ash` `white_pine` `teak`. The grain goes along X and through the part, so the ends
  on X show rings. For another direction, give the trunk: `mat.walnut(mat.along_y)`, `mat.oak(trunk: mat.along_z)`.
  X, Y and Z are those of the finished part, also after `|> rotz(90°)`: a standing leg is `mat.oak(mat.along_z)`. A copy or an instance carries
  its grain. The review says `W-GRAIN-ACROSS` for a long piece with its lines across.
- Lengths are metres: a ring of a wood is 6 to 10 mm. More: [the page](../docs/language/materials/library.md).
- **Brush lines** are slices of constant X of the part: along Y on a top face, along Z on a front face, rings around a bar
  along X. A face that faces X shows no lines. To turn them, turn the PART with `attach` or a joint: a `rotz` in the `part` line
  changes the shape and the lines stay. `mat.brushed(colour, roughness)` is any metal with the lines, on steel; give the metal
  below as `metal: mat.brass`.

### Materials & textures — appearance is a SEPARATE layer (never inline on geometry)

Geometry carries no appearance. A **Material** (and a **Texture**) is a VALUE — its
own sort, like `Ease` — that you `let`-bind or import, then **`finish`** onto a part
or region BY NAME. So `part` defs stay pure geometry even in a file full of materials,
and a `finish` block reads as the paint list.

```
# Materials are PBR (metallic-roughness), backend-agnostic. All channels colon-named
# and optional: base_colour (rgb 0..1) metallic roughness emission emission_strength
# transmission ior alpha normal. A colour tuple `(r,g,b)` is SCENE-LINEAR, not a display
# (sRGB) value: all colour arithmetic is linear. A value picked on a display renders
# lighter and less saturated; convert it first (display 0.5 is linear 0.21, display
# 0.25 is linear 0.05). A colour channel may take a Texture instead of rgb;
# roughness/metallic may ALSO take a grayscale Texture (channel-valued — a worn/patchy
# PBR surface); `normal:<tex>` is a bump. Use `range:(lo,hi)` to remap a scalar-driving
# texture's [0,1] output (a worn roughness that stays in 0.35..0.6, not the full swing);
# on `normal:` that range IS the bump amplitude: a height of 1.0 is 2 mm of relief, in
# metres of the surface, so the SAME texture bumps a small part and a large part alike.
# `density:` is the WEIGHT of the material in kg/m³ (steel 7850, pine 510, water 1000, not g/cm³).
# `aitna review --json` then has a `mass` block: the weight, the centre of mass and the inertia of
# each part. The material on the SOLID gives the weight. A finish on faces is a coat: it has no
# weight. A part with no density has no weight, and nothing is guessed.
#   finish crate with: pine                    the crate weighs what pine weighs
#   finish (faces(crate)) with: paint          and it looks painted
# `inside:` says the same in one line: what fills the part, under the look of `with:`.
#   finish crate with: paint inside: pine
#   finish [box, lid, tray] with: paint inside: [pine, oak]     # pine, oak, pine
#   let anodized = material(metallic: 0.9, inside: aluminium)   # or in the material itself
# A hole that you cut has the look of `with:`, as each other face of the part has. The material of
# an `inside:` has no `inside:` of its own, and a finish of faces takes no `inside:` (`E-ARG`).
# The keys are spelled `colour`:
# `base_color:` and `colors:` are `E-ARG`, and the message names the new key.
let steel: Material = material(base_colour:(0.55,0.58,0.62), metallic:1.0, roughness:0.3)
# In a GLB a material has the name that it has here: `steel`, and `mat.brushed_steel` is `brushed_steel`. One that you
# write in the finish has the name of its part, `lid_finish`. `name: "Steel A"` gives another name.
let scuffed: Material = material(base_colour:(0.6,0.62,0.65), metallic:0.9,
  roughness:(texture(pattern:noise, scale:16, range:(0.35,0.6))),  # grayscale drives roughness
  normal:(texture(pattern:noise, scale:16, range:(0,0.25))))       # and a bump on the normal
# surface texture on metal (validated recipes): wave = brushed/banded, voronoi = cast/
# hammered, dots = shot-peened. Material GRAIN uses `pitch:` (METRIC repeat: one band/
# cell/dot every N meters, world-space) so every part sharing the material gets the
# SAME physical grain whatever its size — `scale:` is per-region (right for bands/
# decals, wrong for grain). Smooth patterns (wave/voronoi/noise) need a LARGER
# normal-range swing than stepped ones (dots/grid/checker) to read at equal depth.
# CUTS: a solid pattern (uv:box, the default) fills the part, so a cut or a bevel shows
# the inside of the pattern. Use `pitch:` for a part that you cut: a cut never moves
# the pattern. `scale:` fits the pattern to the part's bounding box, so a cut that
# makes the part smaller also squashes the pattern.
# `pitch:` needs a METRIC mapping: under `uv:chart` on a `conical`/`spherical` surface
# (chart units are angles) it is `E-TEX-METRIC` — use `scale:` there.
let brushed: Material = material(base_colour:(0.62,0.64,0.68), metallic:1.0,
  roughness:(texture(pattern:wave, pitch:0.006, range:(0.22,0.4))),
  normal:(texture(pattern:wave, pitch:0.006, range:(0,1.0))))    # a brush line every 6mm
let cast: Material = material(base_colour:(0.42,0.43,0.46), metallic:0.85, roughness:0.55,
  normal:(texture(pattern:voronoi, pitch:0.01, range:(0,2.2))))  # hammer cells every 1cm
let glass: Material = material(base_colour:(0.3,0.5,0.7), roughness:0.03, transmission:1.0, ior:1.5)   # no `alpha:`: it makes glass milky
let glow:  Material = material(base_colour:(0.9,0.4,0.1), emission:(1,0.4,0.1), emission_strength:6)
# A material is baked at build from the param REST values, BUT a channel fed by an `animate`d
# param pulses over the frame range (blinking beacon, colour shift — see `animate`). Every
# call's args live inside its own parens, so an arithmetic channel expression is unambiguous
# there — `emission_strength:k * 2` and `emission_strength:(k * 2)` both name the same
# value; parenthesize when it helps a human reader, not because the parser needs it.
# A TEXTURE leaf does not animate: an `animate`d param inside `texture(...)` freezes at
# its default in every export, and the checker says so (W-ANIM-MATERIAL).
# Textures: an image file OR a procedural pattern; `scale` = repeats across the region.
# Patterns: checker · grid (tiles + thin lines) · dots (round dots on a field) · noise ·
# gradient · voronoi (cellular — cast/hammered) · wave (parallel bands — brushed/banded) ·
# rings (growth rings about the NORMAL of `frame:`: 0 to 1 in each ring, then a sharp drop).
# DIRECTION: a `wave` changes along ONE axis, the X of its texture space, so its bands
# are slices of constant X (about `scale` bands across the region). Under uv:box (the
# default) a pattern is SOLID: a field of the part's own position, the same in the
# Blender render and in the GLB. A wave's X is the part's X: the bands run along Y on a
# top face and along Z on a front face, and a face that faces ±X shows ONE value (a
# slice of constant X). A solid pattern has no seam on a curved wall and no mirrored
# patch on the far side. Under uv:chart on a cylinder wall, X is the angle
# around the axis: the bands run PARALLEL to the axis, `scale` of them around the wall.
# On a flat face under uv:chart, X is the face's own u (world X projected into the
# face; world Y on a face that faces ±X). A `uv:chart` pattern repeats with no seam:
# noise, voronoi and dots round `scale:` to a whole number of cells per chart unit
# (a wave to whole cycles). A fine `pitch:` wave on a large part stays sharp in the GLB.
# So does a sum of waves whose pitches divide one length: `0.2 / 953`, `0.2 / 370` and
# `0.2 / 77` give a brushed grain that repeats each 0.2 m. Add no `noise` to that sum.
# `frame:` turns a SOLID pattern: the pattern changes along the NORMAL of the frame, and
# the frame is in the part's own coordinates, like the pattern. It goes in `texture(…)`
# and `pattern(…)`. Bands that lie flat, one every 2 cm:
#   texture(pattern:wave, pitch:0.02, frame:frame(normal:(0,0,1)))
# With `pitch:` the frame's origin moves the pattern too. With `scale:` only its directions
# count. An image and a finish with `uv:chart` take no `frame:` or `stretch:` (`E-ARG`): they
# are flat. On a flat decal a pattern with a `frame:` reads the part below, and `stretch:` needs one.
# `stretch:25` makes a solid pattern 25 times LONGER along that normal: a fibre, a brush mark.
# `phase:` moves the bands of a `wave` or of `rings` by a scalar field or a number, 1 for one
# whole band (another pattern is `E-ARG`). A noise there makes the bands wander: wood, marble.
# WOOD: the normal of ONE frame is the trunk. Each part cut from it shows its own grain, rings
# on the end and long lines on a side. `remap(noise, -1, 1)` puts the noise about 0:
let trunk: Frame = frame(origin:(0,0.3,-0.1), normal:(1,0,0))
let wander: Texture = 1.6 * remap(pattern(noise, pitch:0.09, stretch:5, frame:trunk), -1, 1)
let year: Texture = smoothstep(pattern(rings, pitch:0.008, frame:trunk, phase:wander), 0.35, 0.92)
let fibre: Texture = smoothstep(pattern(noise, pitch:0.0016, stretch:30, frame:trunk), 0.42, 0.66)
let oak: Material = material(roughness:0.5,
  base_colour:mix((0.5,0.26,0.1), (0.2,0.08,0.03), mask:0.75 * year) * (1 - 0.5 * fibre))
# LONG OR CURVED SURFACE (a road, a pipe, a hull): a solid pattern is one picture for the
# whole part, so a grain of 10 cm on a road of 1 km is lost. `finish lane with:asphalt uv:chart`
# on a loft, a sweep or a revolve repeats a small tile in metres. Use `pitch:`. The tile holds
# 8 cells of noise, voronoi or dots, so a clear pattern shows its repeat each 8 * pitch.
# A composed texture (`mix`, `*`, …) with a `pitch:` leaf has no tile yet and stays solid.
# PHASE: a pattern is a function of the texture coordinate alone, so two leaves with
# the same pattern and the same `scale:` (or `pitch:`) on one region line up exactly
# (a gloss checker over a colour checker). One mask with two ends says it in one place:
# `mix(a, b, mask: pattern(checker, scale:8))`.
# Channels: image: | pattern: (one of); scale: OR pitch: (one of — scale = repeats
# across the region, pitch = metric repeat in meters for material grain);
# colours:[base, accent] two-tones ANY pattern (base tone first; accent = the
# line/dot/cell-edge/crest); range:(lo,hi) remaps the pattern's [0,1] output (ANY
# channel — a grey-banded speckle on base_colour, a narrowed roughness swing, the
# bump amplitude on normal:). `text` is not a texture. Textures also combine by
# arithmetic and three functions (`*`, `+`, `-`, `smoothstep`, `clamp`, `remap` —
# below); a Material takes no operator (E-SORT).
# `pattern(kind, scale:8)` / `pattern(kind, pitch:0.01)` = the RAW [0,1] value of a
# pattern, for a MASK. One positional kind word (same set as `pattern:` above); only
# `scale:` OR `pitch:`, `frame:`, `stretch:` and `phase:` after it (no `colours:`, no `range:` — `E-ARG`). It is
# `texture(pattern:kind, …, range:(0,1))`. Use it when you want the field itself.
# `texture(pattern:wave, scale:8)` with no range is NOT the raw field: a colourless
# checker/grid/dots/voronoi/wave defaults to the grey range (0.75, 0.18).
let mask: Texture = pattern(wave, scale:8)
# `mix(a, b, mask: m)` blends two textures by a scalar field: `a` where the mask is 0,
# `b` where it is 1. `a` and `b` are textures, numbers (a constant scalar) or colours
# `(r,g,b)`; they must agree (a `colours:` texture with a number or a scalar texture is
# E-SORT — write the scalar as a grey colour `(g,g,g)`). The mask is a number, a colourless
# pattern, `pattern(…)` or an image — a `colours:` texture as the mask is `E-SORT`.
# Exactly two positional values and `mask:` (else `E-ARG`). The result is a Texture: it
# goes to `base_colour:`, `roughness:`, `metallic:` and `normal:` (a colour at a scalar
# slot is reduced to its luminance), and a bare `finish p with: mix(…)` paints
# `base_colour:`. On `normal:` the value is the bump height, and 1.0 is 2 mm of relief:
# `normal: 0.12 * streaks`. On `emission:` a composed texture (any `mix` or operation
# below) is `E-TEX-CHANNEL` (not realized yet). The tree is at most 16 deep and 256 nodes.
# Under uv:box a `pitch:` leaf inside a composed texture is metric like any other
# leaf: both realizers bake the whole tree at each surface point.
let worn: Texture = mix((0.55, 0.57, 0.6), (0.45, 0.2, 0.1), mask: pattern(wave, scale:8))
# Texture ARITHMETIC, point by point. `*`, `+`, `-` take textures, numbers and colours.
#   a * b   needs one SCALAR factor: a number, a colourless pattern, `pattern(…)` or a
#           scalar result — `0.5 * t`, `pattern(noise, scale:4) * tint`. A colour
#           times a colour (a tint) is E-SORT, and so is an image or a tuple times a
#           colour texture; `mix((0, 0, 0), colour, mask: image)` scales by an image.
#   a + b, a - b   one payload: two colours or two scalars (a number with a `colours:`
#           texture is E-SORT — write (g, g, g)). Nothing is clamped.
#   `-t` is `t * -1`. `t / 2` is E-SORT: write `0.5 * t`.
# smoothstep(t, lo, hi)  the S-curve from 0 (where t ≤ lo) to 1 (where t ≥ hi). A
#                        NARROW edge makes a hard-edged mask. lo ≠ hi (E-ARG); lo > hi
#                        inverts it.
# clamp(t, lo, hi)       t held inside [lo, hi].
# remap(t, lo, hi)       lo + (hi − lo)·t — `range:` as an operation (remap of
#                        `pattern(…)` IS the leaf with that `range:`); remap(t, 1, 0)
#                        inverts a [0,1] mask.
# The same three words take an Ease first and shape it over time (§ ease):
# `clamp(back.out, 0, 1)` is back.out without its overshoot.
# The FIELD comes first and `lo`, `hi` are numbers: `smoothstep(0.4, 0.6, t)` (the GLSL
# order) is E-SORT. The pipe form reads left to right: `t |> smoothstep(0.45, 0.55)`.
# The field is a texture: a plain number or colour first is E-SORT. For a number, write
# `min(max(x, lo), hi)` or `lo + (hi - lo) * x`; an animated value takes an Ease.
# smoothstep and clamp read a scalar: an image reads as its luminance, a `colours:`
# texture is E-SORT. remap keeps a colour a colour. Each result is a Texture for
# base_colour:, roughness:, metallic: or a bare `with:` (parenthesize an infix
# expression there: `finish p with: (0.5 * t)`).
# A HARD MASK. A noise field stays near its middle value over most of a surface, so
# `mix(a, b, mask: pattern(noise, …))` reads as ONE AVERAGE of a and b, not as patches.
# Threshold the noise with a narrow smoothstep to get patches with hard edges:
let patches: Texture = smoothstep(pattern(noise, scale:6), 0.48, 0.52)
let worn_red: Material = material(
  base_colour: mix((0.75, 0.05, 0.04), (0.5, 0.52, 0.55), mask: patches),  # paint, bare steel
  roughness: 0.15 + 0.5 * patches,                                          # one mask drives
  metallic: patches)                                                        # all three channels
# COVERAGE: a noise field is a bell curve around 0.5 (spread about 0.07), so the edge
# sets how much of the surface the mask covers. Edge at 0.45 → about 75 % · 0.50 →
# 50 % · 0.55 → 20-25 % · 0.58 → about 10 % · 0.60 → 6-8 % · 0.62 → 3-4 %.
# Widen the edge for a soft rim.
let rust: Texture = texture(image:"textures/rust.png")
# From outside, a picture reads the right way round on every side: its top is up on a wall, toward
# +Y on the top, and toward −Y on the bottom. `pitch: p` repeats it each `p` metres.
# `image:` is EITHER an external path (above — best for a shared texture reused across
# assets) OR an INLINE base64 data URI (below), which embeds the picture IN the .aitna so
# the whole asset is ONE self-contained, shareable file. Same field, same everywhere an
# image goes (a box texture, a flush decal). RASTER only (no SVG/vector). Keep the base64
# UNWRAPPED (one line — a string can't span newlines). A failed import (missing file /
# unreadable bytes) renders a loud MAGENTA-and-black checker, so a broken path is obvious:
let badge: Texture = texture(image:"data:image/png;base64,iVBORw0KGgoAAA…ErkJggg==")
# HOIST a path or a long data URI into a named `String` and reuse it — one place to keep
# big encoded blobs, referenced by name (order-independent: define it at the top OR the
# bottom of the file). `String` is a first-class value sort (annotation optional):
let logo: String = "data:image/png;base64,iVBORw0KGgoAAA…ErkJggg=="
# … then `image:logo` anywhere: finish a with:texture(image:logo)  (reuse freely)
# An IMAGE leaf owns two more keys, both bare words (like `pattern:`'s value):
#   decode: srgb | linear    how the file's bytes are read: srgb = a colour picture,
#                            linear = data (a roughness, metallic, height or normal map)
#   filter: linear | nearest the reconstruction between texels; default linear. Use
#                            nearest for pixel art, an ID map or a label map.
# Any other word is E-ARG. A pattern leaf and `pattern(…)` take neither (E-ARG).
# You can omit `decode:`. The checker then reads the uses of the leaf IN ITS OWN FILE:
# all colour uses (base_colour:, emission:, a finish `with:`) give srgb; all scalar uses
# (metallic:, roughness:, normal:) give linear; an image used at BOTH is E-DECODE at the
# image — add `decode: srgb` or `decode: linear`. An image with no use in its file reads
# srgb. A SCALAR use of such an imported image (`roughness:lib.rough`) is E-DECODE in the
# importer — state `decode: linear` on the image in the library. A stated decode always wins.
# A GLB reads baseColor/emissive as sRGB and metallicRoughness/normal as linear: a leaf
# whose decode differs gets the advisory W-TEX-DECODE, and the bytes stay as they are.
let rough_map: Texture = texture(image:"textures/rough.png", decode:linear)
let sprite: Texture = texture(image:"textures/sprite.png", filter:nearest)
let grid: Texture = texture(pattern:checker, scale:8, colours:[(0.9,0.2,0.1),(0.1,0.1,0.12)])
let painted: Material = material(base_colour:rust, roughness:0.6, normal:grid)

asset = shape {
  part hull   = cube(1) |> bevel(0.03)    # geometry: compact, unchanged
  part canopy = sphere(0.4)
  let peg: Solid = cyl(0.12, 1.4)         # a NAMED operand (provenance needs a name)
  part tank  = (cyl(0.4, 1.2)) ∪ peg

  finish hull   with:steel                 # whole part
  finish canopy with:glass uv:box          # uv: box | triplanar | generated | chart
                                           #   For an IMAGE: box = each face projects along its
                                           #   main axis; triplanar = box with the seams blended
                                           #   (glTF/GLB cannot blend: W-UV-TRIPLANAR); generated =
                                           #   one flat (x, y) projection on every face. A
                                           #   procedural pattern is SOLID in all three: a
                                           #   field of the part's position, with no seam.
  finish (cylindrical(axis:(0,0,1)) on tank) with:grid uv:chart  # chart = the region's OWN surface UVs:
                                           #   geometry-following, seam-correct wrap around a wall,
                                           #   square tiles (metric tier = any flat face/cap + cylinder
                                           #   wall). On a whole part, a tube or boolean faces it
                                           #   projects each face along its main axis, and a
                                           #   `pitch:` pattern repeats in metres there. Prefer
                                           #   uv:chart for a checker/grid/image that should ride the
                                           #   surface; box for a material look (wood, noise, rust).
                                           #   Under uv:chart a pattern tiles its [0,1] cell: a whole
                                           #   `scale:` of checker/grid has no seam; noise/voronoi/
                                           #   dots show one at each whole chart coordinate.
  finish hull.front with:painted           # a named double_sided side
  finish (planar(normal:(0,0,1)) on hull) with:steel       # a flat face, by normal
  # TWO selectors on ONE primitive paint DISJOINT face sets (they don't compete):
  finish (cylindrical(axis:(0,0,1)) on tank) with:brass    # the curved WALL only …
  finish (planar(normal:(0,0,1)) on tank)    with:steel    # … and its flat top cap (caps are
  finish (planar(normal:(0,0,-1)) on tank)   with:steel    #     reached one normal each)
  finish (tubular on pipe) with:brass      # the SIDES of a swept, lofted or extruded body; the end caps stay clay
  finish (tubular(direction:(0,-1,0)) on tower) with:steel   # one side of a body with corners
  finish (faces from peg) with:neon        # the faces the boolean shares with operand `peg`
  finish pods with:[steel, brass]          # a LIST cycles per element over an array part
}
```

- **Surface selectors are dual-purpose.** `planar` / `cylindrical` / `conical` /
  `spherical` / `tubular` name the same face family whether you MOUNT on it
  (`… on (cylindrical on s …)`) or FINISH it (`finish (cylindrical on s …) with:m`) —
  one registry, so anything mountable is paintable and vice versa.
- **`finish <array> with:[m0, m1, …]`** colours an array part's COPIES per element,
  CYCLING the list to cover them all: `finish buttons with:[lit, dim]` alternates,
  `with:[a,b,c]` over a ring of 8 repeats a,b,c,a,b,c,a,b. A list **as long as the
  array** names every element exactly (the "one hero element" case); a **shorter** list
  is a repeating pattern; a list **longer** than the array leaves trailing materials
  unused → **N-MATERIAL-COUNT** (a *notice* — verify intent, not a defect). A list on a FACE
  of the array follows the same rule: `finish (planar(normal:(0,0,1)) on tiles) with:[a, b]`
  paints the top of each copy with its entry. Entries may
  be Materials or Textures; works on `linear`/`ring`/`radial`/`grid`/`place`/`mirror`.
  A cycle entry may reference an `animate`d param — then that entry PULSES (each copy it
  paints animates on the entry's phase). A full-length list with a per-index phase is a
  travelling-wave instrument panel: `finish bank with:[material(emission_strength:(f(wave,0))),
  material(emission_strength:(f(wave,1))), …]` + `animate wave loop`.

- **`finish [a, b, c] with:m`** finishes each part of a list, and with a list of materials entry
  `i` takes `list[i mod len]`: 6 parts `with:[r, g, b]` give r,g,b,r,g,b. The list counts its
  ENTRIES, so an array in it is one entry (all its copies take one material). An entry may be a
  face: `finish [lid, (planar(normal:(0,0,1)) on base), bank.cap] with:steel`.

- **Sub-shape finishes PROPAGATE, and the composition site OVERRIDES them.** A library
  part defines its own look (`finish base with:steel  finish cap with:red` inside the
  `button` shape); when you instance it (`part bank = place(ring(…)) of { i: index ->
  button(…) }`), those finishes ride each copy as its DEFAULT. At the composition site,
  target a copy's named sub-part to override: **`finish bank.cap with:[red, lit, amber]`**
  (a selector takes the same name: `finish (planar(normal:(0,0,1)) on bank.cap) with:red`
  paints that face of each `cap`, and of no other part)
  (per-copy CYCLE over the caps) or `finish bank.base with:brass` (uniform). Composition
  always wins over the inherited default (it's strictly more specific). `finish bank
  with:[…]` (no sub-part) cycles whole buttons. A single instance takes the same
  target: `part knob = button(…)`, then `finish knob.cap with:red`, and `finish desk.lamp.lid with:red` for a part of a part. A part that is not there is E-NAME. Materials ride the
  objects, so animation (a slide-depress on the cap) composes for free.
  - A face of every copy, in one line: `finish (planar(normal:(0,0,1)) on bank) with:glass`
    paints that face of EACH part of each copy, in the copy's own frame. So on a ring,
    `normal:(1,0,0)` is the SAME side of each copy (the outward side with `radial`), and on a stair
    each step gets its top. `… on bank.cap` paints the `cap` of each copy only. `planar` is ONE face
    of each part; for all the faces that look that way, `finish (faces(bank, normal:(0,0,1)))`.
  - **Scope:** the materials a sub-shape's `finish` names must be in ITS scope — define
    them **inside the sub-shape**, or as **file-level `let`s** (top-level, outside any
    `shape {}` — those are visible to every shape). A *composing* shape's internal `let`s
    are NOT visible to the sub-shape (a `shape {}` is its own scope) → `E-NAME`. So a
    reusable library part carries its own material `let`s (or shares file-level ones).

- **`finish <region> with:<material> [uv:…]`** is a STATEMENT (own line, like
  `attach`/`joint`), never an attribute on the `part`. The region is a part name,
  a `.front`/`.back` side, a `surface` binding (`surface deck = planar on body …`
  then `finish deck with:…`), or a parenthesised selector (`planar on …`, `faces …`).
- **Precedence is by SPECIFICITY, not statement order**: `all` (base coat) <
  whole-part < side/region. A more-specific finish wins on its area — so
  `finish all with:base` then `finish hull with:steel` then `finish hull.front
  with:decal` layer cleanly regardless of order.
- **`finish all with:<m>`** sets a shape-wide base coat — the natural way to get a
  coherent palette without finishing every part. Unfinished parts otherwise get a
  neutral default material (a `finish` is never required).
- **A bare Texture is allowed** as `with:` — `finish panel with:grid` is sugar for a
  plain material carrying that texture as `base_colour`.
- **`uv:`** (image/texture projection) is `box` (the default), `triplanar`, or
  `generated`; omitting it = `box`. `emission` IS a colour channel, so it can take a
  Texture (an emissive screen map). 
- **Ready-made metals and woods come with the language**: `import std "materials" as mat`, see "Ready-made
  materials" above. A file of your own presets works in the same way: `import "lib/paints" as p` → `p.signal_red`.
- Mistakes the checker catches: `finish` a Path/Point (`E-SORT` — only Solid/Surface
  regions take a material), `with:` something that's neither Material nor Texture
  (`E-SORT`), an unknown channel like `shininess` (`E-ARG`), a colour given a scalar
  (`E-SORT`), a `texture` with no `image:`/`pattern:` source (`E-ARG`), a bad `uv:`
  mode (`E-DELIM`); a unit channel (metallic/roughness/…) or rgb outside 0..1 is
  `W-RANGE`.
- **Region selectors resolve to real faces** at render: `planar … normal:N` (a flat
  face/cap by normal), `cylindrical|conical|spherical … axis:A` (a primitive's curved
  wall, leaving its flat caps untouched), `faces from <operand>` (the faces a
  boolean union/diff shares with that named operand — paints exactly the cut), and
  `.front`/`.back` of a thickened `double_sided` slab. Each paints ONLY its faces; the
  rest keep the next-less-specific finish. (A bare un-thickened `double_sided` is one
  face shown both ways — `.back` needs a `thicken`/`extrude` to have its own geometry.)
  These selectors resolve against the *realized mesh*, so they work on `sphere`/`cone`/
  `cyl` even though a `sphere` doesn't expose the `Faces` facet to the
  type system. `axis:` is OPTIONAL for `spherical` (a sphere has no axis; the whole
  surface is selected either way) and defaults to `(0,0,1)` for `cylindrical`/`conical`.
  A region finish that resolves to ZERO faces paints nothing and warns **`W-FINISH-EMPTY`**
  (build-tier) — the usual causes are an OFF-AXIS `normal:` (e.g. `(1,1,0)` on a box —
  give a real face's outward normal) or a `faces from <operand>` whose operand contributes
  no face on that solid (fully carved away, or not part of it). Don't ignore it silently.
  A flat MARK that lies beside its face gives the same warning, and `aitna export` prints it.
- **`faces from <operand>` needs a NAMED operand** — a `let`/`part` binding (`let peg:
  Solid = …` then `faces from peg`), NOT an inline sub-expression. Provenance is
  tracked per-operand across the WHOLE boolean tree, so `faces from pipe` still
  resolves when `pipe` was unioned several ops before a later cut.
- **Bright worn edges on a coated top:** `finish body with:bare_steel`, then
  `finish (faces(body, normal:(0,0,1))) with:black_oxide`. A face selector leaves a 45° bevel out, so the
  edge stays bare. `cylindrical` takes that bevel in, so do not coat the wall the same way.
- **…and two operands that SHARE a base solid are not distinguishable.** Provenance is
  keyed on the source position of the node that INTRODUCED a face, so
  `let a = base |> move((-0.2,0,0))` and `let b = base |> move((0.2,0,0))` both resolve
  through `base` and each select the union: `finish (faces from a) with:red` then
  `finish (faces from b) with:blue` paints EVERYTHING blue, with no diagnostic. Give
  each bank its own base binding (a duplicated primitive, not a shared one) when you
  intend to finish them separately.
- **`double_sided(front:X, back:Y)`**: `X`/`Y` are required side-HANDLE labels (NOT
  materials, and not the selectors). You select the faces with the fixed side words
  `finish part.front` / `finish part.back`. Needs a `thicken`/`extrude` first so the
  two faces physically exist. The sides turn with the part: `front` of a flat shape is the
  side that looked along `+Z` when you drew it. For a `loft([a, b, c])` the front follows the
  ORDER of the sections, so the outer skin can be `.back`. Reverse the list, `loft([c, b, a])`,
  to turn the front round (`thicken` then grows to the other side too).

### Animation, end to end (two ways — they don't mix in one channel)

Two distinct mechanisms. Pick by what moves:

**DECIDE FIRST — transform channel vs JOINT.** A `param`+transform channel (a)
moves, turns or scales whole parts. A GLB export and the live view carry it as a
motion of the part. A Blender render rebuilds the mesh per frame instead, so
there **only one such channel renders at a time** (W-ANIM-MULTI). Reach for a **`joint`** (b) for anything
articulated: **multi-axis** motion (a head that pans AND tilts), an **instanced**
limb (`place … of { leg }`), or a **mountable/importable** module — the rig drives
any number of joints at once and replicates/mounts. A reusable articulated module
MUST be a `shape` with joints, **not a `fn`** (a `fn` can't declare joints, and
only a `shape` instances/mounts as a rig). For a lone SPINNING part (wheel/rotor/
turntable) use a **`spin` joint** (cyclic, auto-loops — see `joint` above), not a
`rotz` transform channel. Use (a) only for a one-off non-cyclic shift.

**(a) Whole-part / sub-assembly spin or shift — a `param` + transform channel.**
The param feeds a transform (rot*/move/scale) or a size, then `animate` drives it.

```
spinner = shape {
  param spin: angle in 0..tau = 0          # a channel, not a build knob
  part rotor = ngon(6, 0.5) |> extrude(0.1) |> rotz(spin)   # spin feeds a rotation
  animate spin loop                        # 0→tau, wraps (a full turn)
}
```

A scale works in the same way, about the point and along the axes that the source
gives: `ball |> scale((1, 1, 1 + 0.4 * beat))`. One param can drive a joint and a size.

A size can move too, and the clip then changes the shape of the part (morph targets):

```
muscle = shape {
  param flex: ratio in 0..1 = 0
  let g: Scalar = 1 + 0.3 * flex
  part belly = loft([disc(0.012), disc(0.03 * g) |> move((0, 0, 0.08 / g)), disc(0.009) |> move((0, 0, 0.2 / g))])
  animate flex pingpong period: 2
}
```

- It works for a size of a primitive, a flat region (also with `round` or `bevel` on it), an
  `extrude` and a `loft`. `E-ANIM` for a piece that moves or changes its size under a `∪ − ∩`, a
  `weld`, a `sweep` or a `round` of a solid, and for a count. Move the whole part instead,
  `(a ∪ b) |> move(…)`, or make the piece a part of its own.
- To move a size with a joint, let one param drive both: `-> q = flex`.
- A large bend is work for a joint. Morph targets move each point on straight lines.

`aitna export glb` measures the clip against the exact form. `E-ANIM-TARGET` stops the export when
the GLB cannot show a motion, and it says why. `--force` writes the file with the difference:
- the surface is too far from its exact place (`--target three` permits more morph targets);
- a scale after a rotation that also moves, because the result is a shear;
- a size of 0 at rest, and a channel that moves the axis of a joint.
A pattern with a `pitch:` stretches with a part that scales in a clip. A build at that scale repeats it more often.

`animate spin loop` is the override; `over 0..tau` is implied for an angle.

**(b) Articulated joint(s) — `hinge`/`slide` with a freed DOF, driven by name.**
The renderer pivots the part natively; chains compose via `on` (see `joint` above).

```
arm = shape {
  part upper = box((-.05,-.05,0), (.05,.05,.6)) |> move((0,0,.1))
  part fore  = box((-.04,-.04,0), (.04,.04,.5)) |> move((0,0,.7))
  anchor sax = axis(segment((0,-.1,.1), (0,.1,.1)))
  anchor eax = axis(segment((0,-.06,.7), (0,.06,.7)))
  joint shoulder = hinge upper to:sax              -> swing: angle in -.8..0.8 rest: 0
  joint elbow    = hinge fore on shoulder to:eax   -> bend:  angle in 0..2 rest: .4
  animate shoulder over -.7..0.7 pingpong    # drive the JOINT by name
  animate elbow    over .3..1.6 pingpong   # both run at once, elbow rides shoulder
}
```

`animate NAME` drives the joint NAME, else the param NAME, else the joint whose DOF has
that name. Write the JOINT name: two joints can have one DOF name, and that is `E-NAME`.
The name of a coupled DOF (`-> s = grip`) is `E-NAME` too — animate its param.
Declare an `animate` per channel; all of them play simultaneously, except in two different `clip` blocks. **`over <range>`
is OPTIONAL everywhere** — omit it and the channel uses its own declared domain (a
param's `in lo..hi`, or a joint's DOF range). Use `over` *only* to drive a
SUB-range; repeating the declared domain earns `I-ANIM-OVER` (drop it).

**(c) Coupled DOF — `animate` the DRIVER, many joints move in lockstep.** When
several joints derive one DOF from a shared param (`-> s = grip`), animate the
driver param: each joint's expr is evaluated per frame and keyframed. This is the
synchronized-motion idiom (a gripper's two claws, a four-bar linkage).

```
gripper = shape {
  param grip: length in 0..0.12 = 0.03            # one knob for the whole jaw
  part claw_l = … |> move((-0.12,0,0.08))
  part claw_r = … |> move((0.12,0,0.08))
  joint slide_l = slide claw_l to:rail_l -> s = grip   # both derive the SAME
  joint slide_r = slide claw_r to:rail_r -> s = grip   # driver (rails point in)
  animate grip over 0..0.1 pingpong               # moves both claws together
}
```

A coupled joint moves natively (it keyframes, like (b)). A param of kind (a) goes
into the same clip of a GLB; a Blender render plays it only when no joint moves.

**(d) Material channel — `animate` a param fed into a `finish` material.** Pulse an
appearance (a blinking beacon, a colour shift, a fading alpha) directly — no moving
part. The param flows into a material channel; the renderer re-evaluates the
manifest per frame and keyframes that shading input. It keyframes like (b)/(c), so
it composes natively with the rig (a pulsing light on a spinning rotor).

```
beacon = shape {
  param blink: ratio in 0..1 = 0
  part dome = sphere(0.4)
  let lamp: Material = material(emission:(1,0.14,0.05), emission_strength:(0.5 + 8*blink))
  finish dome with:lamp                            # blink feeds the material
  animate blink loop period:1.2                    # the emission pulses 0.5→8.5
}
```

⚠ The `finish` must read the animated param ITSELF. A param that you pass to a sub-shape
(`top(glow: beacon)`) is a geometry channel there, and a Blender render rebuilds for it. Paint the part of the
unit where you compose it: `finish top.lamps with:pulse`, with `beacon` in `pulse`.

Animatable channels: base_colour / emission / emission_strength / alpha / metallic /
roughness. Emission needs an EEVEE/shaded preview to glow; base_colour/alpha also
show in the flat Workbench preview. A finish CYCLE keyframes too — `finish bank
with:[m0, m1, …]` where the entries reference the param animates per element, so a
button/instrument panel waves (each list entry pulses on its own phase; use a
full-length list with a per-index phase offset for a travelling wave).

**(e) Timing & easing — shape the MOTION, on any channel above.** Two optional
colon args on `animate`, in any order after the mode:

```
animate spin loop          period: 2.4   ease: sine.inOut   # 2.4 s per cycle, soft
animate lift over 0..0.2 pingpong rate: 0.5 ease: back.out   # 0.5 cycles/sec, overshoot
```

- **`period:` (seconds/cycle)** or **`rate:` (cycles/sec)** sets the timebase —
  give ONE, not both. Omit and a `loop`/`pingpong` channel gets 1.6 s/cycle
  (`rigmath.DEFAULT_PERIOD`) at export — a number your program never chose;
  `W-ANIM-PERIOD` says so and how to silence it (declare `period:`). A `once`
  channel never gets this notice — it plays its domain once regardless. In a GLB the `once`
  channels are a clip of their own, `once`, that the player must not repeat (its `extras` say so). With
  SEVERAL animated
  channels the loop spans the lcm of their periods, so channels at different
  periods run at their real relative rates and PRECESS against each other (a slow
  azimuth + a faster nod that lands at a different spot each turn) while still
  seaming — pick non-integer-ratio periods for a non-repeating idle.
  ⚠ **The lcm is the trap**: near-miss periods explode it — 1.1/3.4/5.1 s only
  seam every 112.2 s, so a fixed-frame GIF or a baked GLB export clip gives each
  cycle a handful of frames (wheels alias, gaits strobe). For a SHORT seamless
  loop (any game-engine export) make every period a clean divisor of the longest
  (a divisor chain: L, L/2, L/4 → loop = L; e.g. 1.2/2.4/4.8). `I-ANIM-LCM`
  nudges when the loop exceeds 4× the longest period — a suggestion, not a
  warning: a deliberate slow precession is a legitimate idle with no
  declaration to name it, so this is INFO-tier (`--no-improve` to silence).
- **`ease:` an Ease curve** shapes the normalized progress (default `linear`).
  Timebase and shape are orthogonal: `period` sets *how fast*, `ease` *how it
  accelerates*. An `Ease` is a value, so bind/import it like any other.

```
Ease families (bare name = .inOut; .in / .out select):
  linear  sine  quad  cubic  quart  quint  expo  circ  back  elastic  bounce  spring
  sine.inOut   quad.out   back.in            # all three variants exist for every family
Constructors:
  bezier(x1,y1,x2,y2)   # CSS cubic-bezier; control TIME x1,x2 ∈ [0,1] (else W-EASE)
  steps(n)              # n discrete stages (servo snap)
  stops([v0, v1, …])    # piecewise-linear through these output values, EVENLY spaced
                        #   ONE list, or the values one by one: `stops(v0, v1, …)`
                        #   over [0,1] (e.g. [0,0,1,1] = dwell, sweep, dwell)
Curve algebra (Ease → Ease):
  reverse(e)             # e(1−t) (mirror in time)
  remap(e, lo, hi)        # rescale the OUTPUT range to [lo,hi]
  clamp(e, lo, hi)        # hold the OUTPUT inside [lo,hi]: clamp(back.out, 0, 1)
                        #   removes the overshoot, keeps back.out where it is inside
  smoothstep(e, lo, hi)   # S-curve of the OUTPUT from 0 (e ≤ lo) to 1 (e ≥ hi); lo ≠ hi
                        # The Ease comes FIRST, as for a texture. The pipe form:
                        #   let tame: Ease = back.out |> clamp(0, 1)
                        #   An `ease:` value is ONE term: write the pipe in
                        #   parentheses, `ease: (back.out |> clamp(0, 1))`, or
                        #   the call, `ease: clamp(back.out, 0, 1)`.
                        #   A bare `ease: back.out |> clamp(0, 1)` is E-PARSE.
  then(e1, e2)           # CONTINUOUS accel-then-decel: e1 shapes output 0→0.5,
                        #   e2 shapes 0.5→1 (meets smoothly; a MONOTONE 0→1 rise,
                        #   NOT an out-and-back). then(sine.in, sine.out) = smooth S.
                        #   (named `then`, not `chain` — `chain` is geometry.)
Bind it like any value:  let punch: Ease = bezier(0.9, 0, 1, 0.3)
Presets:  import "lib/idles" as fx  →  ease: fx.breathe   # a preset IS an imported Ease let
Easing words in `ease:` ALWAYS name the curve:
  let quad = 0.3 … ease: quad.out          # the quad family, not the let (W-EASE-WORD)
  ease: tame                               # a non-easing name reads its binding
  # Do not name a binding after an easing family (`quad`, `back`, `sine`, …) if
  # `ease:` must read it: there the word is the curve. Name it what it is.
```
(Ease shapes a channel's PROGRESS; with `pingpong` the eased forward stroke is
mirrored for the return. For an animated *scale factor* use the `scale` kind, not
`ratio` — a squash/stretch legitimately exceeds 1.)

**(e) Follow-through / traveling wave — ONE gait fn, each joint phase-shifted.**
A whip, a walking gait, a tentacle curl: the same motion runs down a chain of
joints, each lagging the one above. Write the motion ONCE as an `fn` of phase,
then drive each successively-deeper joint with the same phase minus a per-depth
lag (`phase − depth·lag`). One driver param, a coherent wave — no per-joint
animation, no new feature (this works today; it is just an authoring idiom).

```
limb = shape {
  param phase: angle in 0..tau = 0
  fn gait(p: angle): angle = sin(p) * 0.5          # the motion, written once

  # three segments, each riding the one above (`on`), each lagging by `lag`:
  joint j0 = hinge seg0          to:a0 -> bend = gait(phase)
  joint j1 = hinge seg1 on j0    to:a1 -> bend = gait(phase - 0.6)
  joint j2 = hinge seg2 on j1    to:a2 -> bend = gait(phase - 1.2)
  animate phase loop period: 1.8                    # one clock; the wave emerges
}
```

Same idiom INSIDE an instanced leg gives a coherent stride: the body passes
`phase` per copy (`leg(phase: drive + i*step)`), and within each leg the deeper
joints lag — gait across the ring AND follow-through down each limb, all from one
`fn gait`. (Depth lag is a derivation of one driver, not extra DOFs — §10 tier 2.)

Defaults that read well: `sine.inOut` for organic/breathing, `back.out`/light
`elastic` only on secondary/settle accents (too much bounce reads comedic),
`steps`/`bezier` for mechanical servo motion. A symmetric there-and-back is one
ease under `pingpong` (the forward stroke is mirrored) — `then` is for a
two-phase forward progression, not an out-and-back. Mistakes the checker catches:
`ease:` given a number (E-SORT), `period:`+`rate:` together (E-ANIM), a bezier
whose x control is outside [0,1] (W-EASE), animating a param that never
reaches a part/joint (W-ANIM-DEAD — a silent no-op), and a `loop`/`pingpong`
channel with no `period:`/`rate:` (W-ANIM-PERIOD — export assumes
`rigmath.DEFAULT_PERIOD`).

### Conventions — agent-generated code follows all of these

The parser is permissive (infers types, accepts positional args); agent-generated
Aitna is not — these keep every line readable in isolation (§1, local reasoning):

1. **Annotate where the kind isn't obvious.** Required on every `fn` signature and
   closure parameter, and on any `let` whose sort isn't clear from the RHS head:
   `let drill: Path = catmull([…])`, `{ f: Frame -> … }`. `sphere(2.5)` needs none;
   `a @ t`, `hull(g)`, `∂ x` do.
2. **Name arguments past the obvious two.** Positional only for 1–2 unambiguous
   args (`sphere(2)`, `move((x, y, z))`); named for the rest —
   `elbow(from:a, via:c, to:b, fillet:0.1)`, never `elbow(a, c, b, 0.1)`. Argument-order
   slips are the most common generation bug; named args delete the category.
3. **`let` / `fn` / `part`, never a bare assignment** (§4) — the binding form must
   state whether a thing is a local value, reusable logic, or an output node.
4. **One coordinate frame per shape** (§4): local unless `world`.
5. **Lean on purity** (§12): no statement order, no hidden state.
6. **Self-evident names.** Identifiers must read in isolation — no single-letter
   or insider abbreviations (`manifold_z` not `mz`, `feet_radius` not `feet_r`,
   `f.origin` not `f.co`). Worked examples are reference material agents pattern-
   match against, so their names are house style, not throwaway. Don't name a
   binding after a conventional argument label (`radius`, `count`, `height`,
   `fillet`, …) — it reads as that label next to colon-named calls (`cyl(radius:…)`);
   qualify it (`barrel_radius`, `tank_count`). Lint: `I-LABEL-NAME`.

The test for any line: *can its kind, frame, and effect be read without looking
elsewhere?* If not, annotate or restructure.


---

### Worked examples (both validate)

A **static** asset — params, `let` templates, a radial array, surface detail,
named anchor/surface, all parts emit by default:

```aitna
coolant_stack = shape {
  param tanks: count    in <3,4,6>  = 4
  param tank_r: distance in 0.3..0.6 = 0.42

  let tank: Solid    = cyl(tank_r, 1.1) |> bevel(0.03)
  let ring_t: FrameSet = ring(count:tanks, radius:0.9, at:(0, 0, 0.55))

  part base = cube((2.2, 2.2, 0.2)) |> bevel(0.04)
  part bank = place(ring_t) of { tank }
  part cap  = cone(1.0, 0.4) |> move((0, 0, 1.3))

  anchor top   = point(0, 0, 1.7)
  surface shell = planar(normal:(0, 0, 1)) on base
}
```

A **dynamic / riggable** asset — 1-D axis anchors + `hinge` joints, each naming
its one freed DOF as a `param` (this is what makes the model animatable):

```aitna
service_arm = shape {
  part base  = cyl(0.3, 0.2)
  part upper = box((-0.05, -0.05, 0), (0.05, 0.05, 0.8)) |> move((0, 0, 0.2))
  part fore  = box((-0.04, -0.04, 0), (0.04, 0.04, 0.6))

  anchor shoulder = axis(segment((0, 0, 0.2), (0.2, 0, 0.2)))   # Axis: a rotation line
  anchor elbow    = axis(segment((0, 0, 1.0), (0.2, 0, 1.0)))

  joint s = hinge upper to:shoulder -> angle: angle in -1.2..1.2 rest: 0
  joint e = hinge fore  to:elbow    -> angle: angle in  0.0..2.4 rest: 0.6
}
```

### Common mistakes the checker rejects

- bare `name = …` inside a shape → use `let` / `part` / `fn` (every binding states its role).
- `let x: Solid = group([a, b])` → a `group` is a `Group`, not a `Solid`; use `: Group`, or `a ∪ b` to weld.
- `surface f = planar on blob …` where `blob = smoothmin(…)` → a smoothed/field solid has **no Faces**; you can't select a face of it.
- `extrude` on a non-`Planar` surface, `fill` on a non-`Closed` profile, `loft` of a closed loop *to* an open arc (profiles must agree) → capability errors.
- `joint j = hinge a to:anchor` with no DOF clause → a joint MUST account for its freed DOF: an independent `-> name: kind in domain rest: default`, OR a coupled `-> name = expr` derived off a driver param (e.g. two gripper fingers `-> s = grip`). Coupling = one rig knob drives many joints, and fewer search DOF.
- `hinge` over a Path / `slide` over an `axis(…)` → the ladder is by sort: hinge rotates ABOUT an Axis (`axis(segment(…))`), slide moves ALONG a Path rail (`segment(…)`); a Frame serves either (pivot=origin, axis=normal).
- unresolved names → every name must be a `param`/`let`/`part`/`fn`/anchor/surface in scope.
- `fn cube(…)`, `ring = shape {…}`, `let hull = my_fn` → `E-SHADOW-HEAD`: a CALLABLE binding (a `fn`, a file-scope `shape`, a `let` that holds a fn, a parameter that receives one) may not take the name of a built-in head. A call `cube(…)` always means the built-in; rename the fn to what it is (`fn stud(…)`). A NON-callable binding keeps the name with no diagnostic: `part cap`, `anchor clamp`, `let inset = 0.2` — and `cap(at: end) on X` beside a `part cap` is still the selector.
- `animate … ease: back.out |> clamp(0, 1)` → `E-PARSE`: an `ease:` value is one term. Write `ease: (back.out |> clamp(0, 1))` or `ease: clamp(back.out, 0, 1)`.

Diagnostics have **five tiers**: **error** (blocks; fix it — `E-SORT`, `E-CAP`,
`E-DOF`, `E-CONSTR`, `E-ANIM` animate-a-geometry-param, …) › **warn** `W-*`
(legal but usually a mistake — e.g. `W-RANGE`, `W-CONST` single-value param,
`W-NAME-CONST`/`W-RESULT-NAME` a binding whose name is a built-in constant / the
`result` block keyword — the declaration shadows that builtin in scope, so rename
it to what it is, `W-EASE-WORD` an easing word in `ease:` (`quad`, `back.out`)
with a binding of that name in scope — in `ease:` the word is always the curve,
so the binding is not read there; rename the binding,
`W-DETACH` an animated param that `move`s a replicated limb — it slides the whole
limb, mount and all, off the body; pivot it with a `joint`/`anchor` instead,
`W-PHASE-SEAM` a looped phase whose steps do not add to whole turns round a `ring`/`radial`,
or are not 0 or a half turn on a `mirror` — the motion jumps at the seam,
`W-ALTERNATE` a list on a closed ring or path whose count is no multiple of its length) ›
`E-INSTANCE` a jointed sub-shape instanced in a form that can't replicate its rig
(block/piped body, transform on the part, or `map` fed a FrameSet) — would silently
drop the part at render) › **improve** `I-*` (a *suggestion* of an op you might want
— `I-ARRAY` repeated parts→combinator, `I-MIRROR` reflected pair→`mirror`, `I-LET` duplicate→`let`,
`I-FN` an indexed part series sharing one body→bind it once as a `fn`,
`I-CYCLE` a layout that reads its index only through `mod(i, k)`→a list, `of [a, b]`,
`I-INERT` an animated driver passed to a rig instance whose joints are all independent
(uncoupled) — the copies can't move; couple a DOF to the param,
`I-COUPLE` parallel joints→one driver, `I-UNIFORM`, `I-DOUBLE-SIDED`,
`I-CARRY` a part attached onto a joint's moving target but left outside its
subtree — it won't move with the joint; `I-MOUNT` two joints whose targets share
a positional anchor dependency but sit in separate subtrees — authored as
connected, won't move together; `I-RIG` an animated param hand-drives transforms
on a replicated limb instead of a joint DOF — works, but the attachment is
implicit; express it as a `joint` about an `anchor`;
`I-PIVOT` a rotation with no `about:` after a `move` in the same pipeline —
it pivots about the WORLD ORIGIN and swings the moved part; state the pivot:
`about: origin` keeps it, `about: center` rotates in place) › **notice** `N-*` (VALID, but
your declared parts don't line up the way you probably intended — *reconcile against
intent*; no defect asserted, no fix prescribed: `N-MATERIAL-COUNT` a `finish` material
list longer than its array, `N-FINISH-OVERRIDE` two finishes on the same target (later
wins), `N-SINGLETON-ARRAY` a combinator `count:1`) › **style**
`S-*` (taste — `S-BEVEL` chamfer, `S-NAMEDARGS` name ≥3 positional
args, `S-CONSTS` use `pi`/`tau`/`euler`/`phi`, `S-ANNOTATE`, `S-NAMING`, `S-MAGIC`).
warn+improve+notice are on by default and never block; improvements off with
`--no-improve`; style is **opt-in** per rule or by profile (`--style=house`
=conventions, `--style=art` =DESIGN.md, `--style=all`). Each suggestion carries
the exact rewrite.
**Comments & suppression:** `# …` runs to end of line (the only comment form).
To silence a *false-positive* lint on an intentional design, add an ignore
directive in a comment: `# aitna-ignore: I-MOUNT, S-MAGIC` (this line),
`# aitna-ignore-next: I-CARRY` (the line below), or `# aitna-ignore-file: I-LET`
(whole file). Put it on the line the diagnostic reports. Name each code: a directive
with no code is `E-IGNORE`, and a code that matches no row is `W-IGNORE`.
Hard errors (`E-*`) are **never** suppressible — you can't ignore your way to
VALID; fix the program. The same directive silences the geometry review of
a build (e.g. `I-CARRY`): put it on the `part … =` line of a part that the row names. Named math constants: `pi`/`π`, `tau`/`τ`, `euler`/`ℯ`, `phi`/`φ`, `plastic`
(3-D φ), `supergolden`, `varpi`/`ϖ` (lemniscate, provisional). Bare `e` is NOT a
constant — it is a free author name (edge, elevation, …). Don't reuse the constant
names as param/let/DOF names — your declaration would win (shadowing the constant,
W-NAME-CONST); pick another name.
`√` is sugar for `sqrt`, glued to its operand: `√2` · `√leg_span` · `√(a+b)`.
Scalar functions (all return a number, usable in any coordinate/size expression):
`sin cos tan asin acos atan atan2 sqrt abs min max deg turns mod floor ceil clamp remap smoothstep`.
`clamp(x, lo, hi)`, `remap(x, lo, hi)` = lo + (hi − lo)·x and `smoothstep(x, lo, hi)` take the value FIRST; a
shader puts the edges first, and `smoothstep(0, 0.1, x)` is `E-ARG`. They also take a texture or an Ease.
`min` and `max` take two or more numbers and read them all: `max(a, b, c)`. `atan2` and
`mod` take two, and the others take one. Another count is `E-ARG`. (`mod(x, n)`
= x wrapped into `[0, n)` — the prefix modulo for tiling/texture coords; there is no
infix `%`.) `floor`/`ceil` round toward −∞/+∞ and are the explicit way to do
integer-ish work: `Index` is a KIND, not an integer type, so an ordinal is an exact
whole number in the ordinary numeric tower (DECISIONS.md). There is no `trunc` — it
equals `floor` on a non-negative ordinal and DISAGREES on the negatives you actually
write (`floor(-1.5)` is −2, toward-zero would be −1), and `mod` already committed to
the floored convention. `round` is the geometry fillet op, not numeric rounding.
Use them to derive
points/sizes parametrically instead of hand-baking literals — e.g. a point on a
ring of radius `r` at angle `θ` is `(r*cos(θ), r*sin(θ), 0)`, and `atan2(dy, dx)`
recovers an angle (so a `param` radius stays robust).

**Angles.** A bare number is radians: `rotz(pi/2)`. For degrees write the sign: `rotz(30°)`, and not
`rotz(30)`, which is 4.77 turns (`W-RANGE`). Two unit suffixes: `45°` is
degrees, and `◌` is turns, where `1◌` is one full rotation: `0.25◌` is a quarter
turn. A suffix glues to a number or to a parenthesized expression, so a fraction
with no exact decimal is written `(1/7)◌` (a seventh of a turn). `turns(q)` is the
ASCII spelling of `q◌`, and `deg(x)` is the ASCII spelling of `x°`. A name takes the
function or parentheses: `turns(frac)` or `(frac)◌`, not `frac◌`. A unit suffix
inside a divisor, as in `1/7◌`, is an error (E-UNIT-DIV). Both suffixes convert INTO
radians (`45°` ≈ 0.785) and have no inverse — every angle a transform or joint reads
is radians.

For a radial array of N copies, prefer `place(ring(count:n, radius:0)) of { e }`
(each copy auto-rotated `k·tau/n`) over emitting per-copy trig.

DETERMINISTIC pseudo-random: `hash(i) → [0,1)`, `hash(i, k)` (k = a decorrelated stream —
x vs y vs size), `rand(lo, hi, i)` / `rand(lo, hi, i, k)`. PURE (same args → same value),
so it's reproducible — no stateful RNG. Pair with `map(count:n) of { i: index -> … }` for
per-copy variation: `cube(rand(0.1, 0.25, i, 2)) |> move((rand(-0.5, 0.5, i, 0), …))`.
The `seed` you feed is a DISCRETE build knob (it picks an arrangement at build),
NOT an animatable channel. A `seed:` is a whole number of 0 or more, as a count is: `param k: index in 0..9 = 0`
and `seed: 2 * k + 1`. A `ratio` or `0.5` is E-ARG.

**The detail is a flag of the output, not source.** `aitna export glb FILE --geometry-detail
low|standard|high` says how near the triangles of the file are to the exact curves: `low` allows
0.02 % of the size of the model, `high` 0.005 %, and `standard`, the default, has fixed counts.
`--texture-detail low|standard|high` says how much of a solid pattern the baked textures may lose.
Each one changes nothing of the other. Blender takes the same names for the mesh, `blender -P render.py -- FILE OUT --quality low|standard|high
[--tess-scale F]` (and `transpile.py`), as a factor of the fixed counts: 0.5, 1 and 2. It cannot
change geometry: a Path value means its exact pieces (line/arc/cubic), and the flag only says how
many points of them the mesh gets. Placement, extents, `@ t`, and the wire read the pieces
directly and never see this flag. There is no source-level spelling for this — it is not a shape
param, and no `.aitna` construct reads it.
