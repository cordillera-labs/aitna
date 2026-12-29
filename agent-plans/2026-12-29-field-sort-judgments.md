# The `Field` sort: core terms and typing judgments

**Status: DRAFT / UNRATIFIED (2026-12-29).** This is work item 1 of
[2026-12-29-field-sort.md](2026-12-29-field-sort.md), §6. It stands beside the spec and changes
nothing in it. No word here is a word of the language. Alex ruled the four questions of §7 of that plan
on 2026-12-29 (DECISIONS); the judgments themselves are not ruled.

Each claim about a present program was tested with the two checkers and the two kernels. "LAW" names a
law of `grammar_freeze/generative_field_laws.py`. The Rust kernel runs them in each pull request, and
`aitna/bpy/test_field_laws.py` runs the solid ones on Blender by hand.

## 1. The notation

- `D` is a space of inputs, and `V` is a value type.
- A field is `Field{R; G}(V)`. `R` is the set of inputs that it reads (§3.1 of the plan), and
  `G` is the set of properties that it gives (§3.4 of the plan).
- `d_s(x)` is the signed Euclidean distance from `x` to the boundary of the solid `s`, negative
  inside.
- `reg(X)` is the closure of the interior of `X`. A `Solid` is always equal to its own `reg`.
- `S(u)` is the point of a surface at the chart coordinate `u`, and `n(u)` is the unit normal.

## 2. The judgments

### 2.1 The sort, and its order

```
R ⊆ { Space, Normal, Chart, Path, Pose{j}, Param{p}, Time, Extent }
G ⊆ { Bounded{lo, hi}, Slope{L}, Outside, Inside, Smooth }

R ⊆ R'      G ⊇ G'
──────────────────────────────────
Field{R; G}(V) <: Field{R'; G'}(V)

Γ ⊢ v : V         (a number, a distance, an angle, a colour or a direction)
──────────────────────────────────
Γ ⊢ v : Field{∅; Slope{0}, Smooth}(V)

Γ ⊢ f : Field{R; G}(V)      the slot takes V and supplies R'      R ⊆ R'
──────────────────────────────────────────────────────────────────────────
Γ ⊢ slot: f  ok                               else an error that names R \ R'
```

`Extent` is not in the plan. §4.1 below says why the present textures need it. `Outside` and
`Inside` replace the one capability `Distance` of the plan (§2.3).

### 2.2 The operations point by point

```
Γ ⊢ f : Field{R; _}(V)      Γ ⊢ g : Field{R'; _}(W)      V ∘ W = U
────────────────────────────────────────────────────────────────────  ∘ ∈ { + − * min max mix }
Γ ⊢ f ∘ g : Field{R ∪ R'; _}(U)                 (f ∘ g)(x) = f(x) ∘ g(x)

Γ ⊢ f : Field{R; _}(V)      φ : E → D      φ gives the inputs R from the inputs Q
────────────────────────────────────────────────────────────────────
Γ ⊢ f ∘ φ : Field{Q; _}(V)
```

`V ∘ W` is the table of the value types: number times anything; equal types for `+`, `−` and
`mix`; an ordered type for `min` and `max`; everything else is `E-SORT`.

The slopes, with `|f|` an upper bound of the values:

| Term | Slope |
|---|---|
| `f + g`, `f − g` | `L_f + L_g` |
| `c · f`, `c` a number | `\|c\| · L_f` |
| `f · g` | `\|f\| L_g + \|g\| L_f` |
| `min(f, g)`, `max(f, g)` | `max(L_f, L_g)` |
| `f ∘ φ` | `L_f · σ`, with `σ` the largest stretch of `φ` |
| `smoothstep(f, lo, hi)` | `1.5 · L_f / \|hi − lo\|` |

### 2.3 The two bridges

```
Γ ⊢ s : Solid{Φ}
─────────────────────────────────────────────────────────────  distance
Γ ⊢ distance(s) : Field{Space; Slope{1}, Outside, Inside}(Distance)

Γ ⊢ f : Field{Space; Slope{L}}(Distance)      a box B is known with f > 0 outside B
─────────────────────────────────────────────────────────────  inside
Γ ⊢ inside(f) : Solid{}                       inside(f) = reg { x : f(x) ≤ 0 }
```

`distance` asks for no capability, because each solid has a distance. `distance(∅) = +∞`, so `∅`
stays the unit of `min`. The result of `inside` has no `Faces` and no `Edges`.

**The laws of the order:**

```
f ≤ g  ⇒  inside(f) ⊇ inside(g)                                 LAW ORDER
inside(min(f, g)) = inside(f) ∪ inside(g)                        LAW ORDER, ∪
inside(max(f, g)) = reg( inside(f) ∩ inside(g) )                 LAW ORDER, ∩
inside(max(f, −g)) = reg( inside(f) ∖ inside(g) )                LAW ORDER, ∖
```

**The `reg` is a correction of the plan.** Two unit cubes that touch have a face in common, and
`max` of the distances is 0 on it. The set is a square, and no solid. Both kernels already give the
regular set: `cube(1) ∩ (cube(1) |> move((1, 0, 0)))` is empty.

**A distance has two halves.** `Outside` means that `f = d` where `d ≥ 0`, and `Inside` means that
`f = d` where `d ≤ 0`.

| Term | `Outside` | `Inside` |
|---|---|---|
| `distance(s)` | yes | yes |
| `min(f, g)` | if both have it | no: at the seam, the true boundary is farther away |
| `max(f, g)` | no: at an edge, the true boundary is farther away | if both have it |
| `−f` | if `f` has `Inside` | if `f` has `Outside` |
| `f ∘ φ`, `φ` rigid | kept | kept |
| a blend, `f + g`, `c · f` | no | no |

```
Γ ⊢ f : Field{…; Outside}(Distance)      r ≥ 0
───────────────────────────────────────────────  inside(f − r) is the exact growth of inside(f) by r
Γ ⊢ f : Field{…; Inside}(Distance)       r ≤ 0
───────────────────────────────────────────────  inside(f − r) is the exact shrinkage by |r|
```

So a shader can grow a union with no solver, and cannot shrink it (LAW GROWTH, two cases). The one
capability `Distance` of the plan would refuse the first program or accept the second.

### 2.4 Blends

`B` is a blend of width `k` of two fields if it has these five laws for all numbers `a`, `b`:

```
B(a, b) = B(b, a)                                  LAW SYMMETRY
min(a, b) − k/4 ≤ B(a, b) ≤ min(a, b)              LAW BLEND ≤ min
a ≤ a'  ⇒  B(a, b) ≤ B(a', b)                      or the order of solids is lost
B = min for k = 0                                  LAW LIMIT
B(a + c, b + c) = B(a, b) + c
```

The blend of the kernels has all five. The plan has the second law only, without the lower bound. The lower bound gives the box that
`inside` needs. The third law keeps `f ≤ g ⇒ inside(f) ⊇ inside(g)` through a blend. The third and
the fifth law together give the slope `max(L_a, L_b)`.

```
Γ ⊢ f : Field{R; Slope{L}}(Distance)      Γ ⊢ g : Field{R'; Slope{M}}(Distance)
──────────────────────────────────────────────────────────────────────
Γ ⊢ B(f, g) : Field{R ∪ R'; Slope{max(L, M)}}(Distance)

smoothmin(s, t, k: k)  ≡  inside( B( distance(s), distance(t) ) )
```

### 2.5 Which maps commute with `distance`

```
distance(φ(s)) = distance(s) ∘ φ⁻¹            for a rigid φ and a mirror     LAW PULLBACK, a motion
distance(c · s)(x) = c · distance(s)(x / c)     for a scale c > 0             LAW PULLBACK, a scale
```

For a stretch, `φ(s)` still has a distance, and it is not `distance(s) ∘ φ⁻¹`. The present rule
"a scale that is not uniform drops `Field`" is a true sentence about that formula. It is a false
sentence about the solid.

## 3. The core term of each present form

`p` is a pattern kernel with values 0 to 1. `L` is the luminance. "NONE" marks a form with no term.

### 3.1 Textures

| Form | Core term | Reads |
|---|---|---|
| `pattern(k, pitch: d)` | `p_k(local(x) / d)` | `Space` |
| `pattern(k, scale: s)` | `p_k(s · local((x − lo) / span))` | `Space`, `Extent` |
| either one under `uv:chart`, or in a decal | the 2-D kernel at `u` | `Chart` |
| `texture(…, colours: [a, b])` | `mix(a, b, p)` | as `p` |
| `texture(…, range: (lo, hi))` | `lo + (hi − lo) · p`. LAW SUGAR | as `p` |
| no `colours:` on `checker`, `grid`, `dots`, `voronoi`, `wave` | `range: (0.75, 0.18)` | as `p` |
| `texture(image: …)` | the filtered texels, through `decode:` | `Chart` |
| `uv: box`, `triplanar`, `generated` on an image | `f ∘ π`, `π` from the position and the normal | `Space`, `Normal`, `Extent` |
| `uv: chart` | `f ∘ chart` | `Chart` |
| `*`, `+`, `-`, `mix` | point by point. LAWS RING, MODULE, POINTWISE | the union |
| `clamp`, `remap`, `smoothstep` | point by point, on `L(f)` or on each component | as `f` |
| `noise`, `voronoi`, `dots`, `wave` with `scale:` under `uv:chart` | **NONE** for a scale that is not whole | `Chart` |

### 3.2 Materials

| Form | Core term |
|---|---|
| `finish R with: m` | the restriction of the channels of `m` to the region `R`; the more specific region replaces |
| `base_colour:`, `emission:` | a colour field |
| `roughness:`, `metallic:` | a number field. A colour goes through `L` |
| `alpha:`, `transmission:`, `emission_strength:`, `ior:` | a constant field only |
| `normal: f` | the normal of the surface `S + 2 mm · L(f) · n`. The 2 mm is hidden (`BUMP_RELIEF_M`) |
| a flush decal | `mix(host, f, mask)`, with the mask of the footprint |
| `front:`, `back:` | a restriction to one side |
| `flow:`, `flow_width:` | **NONE.** It is a bump along a path times the emission, with a glow that no text states |

### 3.3 Blends and growth

| Form | Core term |
|---|---|
| `smoothmin(a, b, k: k)` | `inside(B(d_a, d_b))`, `B = min − h²k/4`. LAW FORMULA |
| `smoothmin(a, b, k: 0)` | `a ∪ b`. LAW LIMIT |
| a tree of `smoothmin` | one blend of all the distances, rule C (DECISIONS, "Nested blends share one reach"; [2026-12-29-soft-form-one-field.md](2026-12-29-soft-form-one-field.md)) |
| `weld([…], fillet: r)` | growth of the union by `r`, then shrinkage by `r` |
| `offset(s, r)` | `inside(d_s − r)` |
| `field(s)` | the identity. `mesh(s)` is `E-UNBUILT` |

### 3.4 Heights

`under(h)` is the solid `{ S(u) + z · n(u) : 0 ≤ z ≤ h(u) }`.

| Form | Core term |
|---|---|
| `emboss m depth: h` | `s ∪ under(h · 1_m)`, with `1_m` the footprint: 1 on the mark, 0 off it |
| `engrave m depth: h` | `s ∖ under(h · 1_m)`, with the normal turned inward |
| marks that overlap | the heights add, in any order (op-sem §3.9) |
| the footprint of a mark | a field that reads `Chart`, `Bounded{0, 1}` |
| `extrude(h)` of a flat region | `under` of a constant |
| a depth that varies over the mark | no form exists |

### 3.5 Motion

| Form | Core term |
|---|---|
| `hinge`, `slide`, `travel` | a rigid map for each value of the joint |
| `spin` | `hinge` with a full turn and `loop` |
| a chain, `on`, `carry` | the composition of the maps |
| `-> dof = e` | a field that reads `Param` |
| `animate x over a..b` | `remap(ease(phase(t)), a, b)`, a field that reads `Time` |
| `loop`, `pingpong`, `once`, `period:`, `rate:` | the map `phase` from the time to 0..1 |
| `Ease`: `stops`, `bezier`, `steps`, `reverse`, `then` | a function 0..1 → number |
| `clamp`, `remap`, `smoothstep` of an `Ease` | the same three maps as on a texture |
| a colour or an emission from an animated value | a field that reads `Pose` or `Param` |
| two animated transforms of one shape | two maps. A GLB shows one (`W-ANIM-MULTI`) |

### 3.6 The forms with no core term

1. `flow:` and `flow_width:`.
2. A `scale:` that is not whole on `noise`, `voronoi`, `dots` and `wave` under `uv:chart`. The
   kernel takes the nearest whole count, so the wrap has no seam. The rule is written
   (`TexSpec::for_chart`), and it is a rule about a repeated image.

`scale:` on a solid pattern HAS a term, if `Extent` is an input. It breaks a law that an author
expects: a cut of the part changes the pattern on the part that stays (LAW CUT, AF-245).

## 4. Corrections to the plans

### 4.1 To the field-sort plan

- **§0, condition 1.** "The two spellings give the same IR" holds for `rot(θ, about: p)`. It does
  not hold for textures: `texture(…, range: (lo, hi))` is one leaf, and `remap(pattern(…), lo, hi)`
  is a node with a leaf below it. The VALUES agree. The condition must say "the same value", or the
  compiler must put each texture in one normal form first.
- **§2, the law of `max`** needs `reg` (§2.3).
- **§2, the blend law** needs the other four (§2.4).
- **§3.1** needs `Extent`, the bounding box of the final part. It is the one input that a point
  does not have. An image under `uv: box` reads `Space` and `Normal`, and not `Chart`.
- **§3.4, `Distance`** is two capabilities (§2.3).
- **§6, the new name of the capability `Field`.** "For example `Distance`" is not useful. Each
  solid has a distance, so the facet would be on each solid. Remove it (§5).

### 4.2 To the enumeration and the posed-form plan

The laws found six defects, and four are repaired: `smoothmin` tested its first operand only (AF-239), `k: 0`
was 0.05 (AF-244), `mesh` and `field` had no kernel (AF-246), and an animated size passed the checker when its
argument had a name (AF-247). OPEN: a cut moves a `scale:` pattern (AF-245), and `weld(…, k:)` has no effect
(AF-248).

**The gate of the old blend** broke the fifth law of §2.4. It multiplied the bulge by `clamp(1 − m/k, 0, 1)`,
`m = min(a, b)`. Outside, `∂B/∂a + ∂B/∂b` was then `1 + h²/4`, at most 5/4, so a shader that steps by `F` could
pass through the surface. The gate is gone since 2026-12-29.

## 5. Each use of the capability `Field`

| Use | Where in `aitna/checker.py` (`sem.rs` is the twin) | What it does |
|---|---|---|
| NEEDS | `weld(…, fillet:)` | `E-CAP`, on each operand. Alex approved that it takes each solid; the PR follows |
| IDENTIFIES | `_check_hull_operand` | `Field` and `Faces` and no `Edges` means "a `halfspace`" |
| DROPS | `scale` that is not uniform | |
| KEEPS IF BOTH | `∪`, `∩`, `∖`, `weld` | |
| GIVES | each primitive, each operator that makes a solid, `field(s)` | |

No evaluator, no realizer, no review rule and no part of the IDE reads the facet. **So it retires**
(DECISIONS: "The tag `Field` on solids goes first"), after the rounded `weld` takes each solid:

1. `hull` asks "is it bounded?" by a facet of its own, `Unbounded`, on `halfspace`.
2. `Field` leaves the row in op-sem §2, §3 and in the cheatsheet. `sphere` is then `Solid{}`.
3. `field(s)` has no effect left, and it needs a ruling: retire it, or keep it as the identity.

The word is then free for the sort.

## 6. One evaluator for the present textures

Work item 3 of the plan, on `main` since #52, with no change of output.

- The tree is `texbake::TexNode`, and `aitna/texfield.py` has the twin. A lone leaf is a tree.
- `texbake::sample_node_at(tree, sample)` is the one definition of a value. The tile, the atlas, the
  strip, the decal, the normal map and the packed roughness all call it. Before this change, a lone
  leaf had four bakes of its own.
- `TexNode::reads(solid)` gives `{chart, space}`. It replaces two tests of the shape of the tree.
- `Sample` has the texture-space box beside the position. That is `Extent`.

**What does not go through it:** a lone image. The GLB takes the bytes of the file as they are, and
the packed roughness resizes them. To sample them again would change the output. `flow:` has its own
raster.

**A shader form of the same tree** is on `feat/direct-threejs-target` (`aitna-core/src/shader.rs`). That
branch reports that each kernel has a GLSL ES 3.0 form: 46 cases at 24 points differ by at most 2.6e-4
in linear RGB. The limit is the float32 coordinate. Above 32768 cells across a part, the slot bakes.
This is the measurement of that branch, and it was not repeated here.
