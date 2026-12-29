# When do two parts touch? A spike of the contact tolerance (2026-12-29)

**Status: RATIFIED 2026-12-29 (rule c, with the ground rule as it is) and BUILT** in
`review/contact.rs` and `aitna/bpy/contact.py`. DECISIONS, "Contact is touch or overlap, with no
share of a size", has the ruling. The rest of this file is the measurement of the spike, which had all
five rules behind one switch. The switch is gone. At the end, "What the build added" says what is new.

Alex: "Spike a switch. As I recall, we might have done it that way because there was like a
different false positive or false negative or something. But we also weren't building massive giant
scenes."

`W-FLOAT`, `I-LOOSE` and the piece count read one question: do these two parts touch?

## The rules

| rule | tolerance |
|---|---|
| a | 0.003 of the diagonal of the SCENE, at least 1e-4. The rule of today |
| b | 0.003 of the diagonal of the SMALLER part, at least 1e-4 |
| c | what the two meshes lose at the two triangles: chord error plus f32 rounding. No share of a size |
| d | the smaller of b and c |
| e | c, and for a pair with an open sheet (a decal) also 0.003 of the smaller part. Not asked for; added after the first result of c |

`rust/aitna-core/src/review/contact.rs` holds the contract, with the chord error from the shading
normals. The ground rule of `W-FLOAT` takes the same tolerance in each rule.

## The corpus: 357 programs, `animation` tier, Rust

| | a | b | c | d | e |
|---|---|---|---|---|---|
| `I-LOOSE` rows | 812 | 730 | 713 | 713 | 714 |
| `W-FLOAT` rows | 140 | 169 | 171 | 171 | 171 |
| programs whose piece count moves | | 29 | 34 | 36 | 34 |
| programs where the kernels give other rows (of 354) | 1 | 3 | 0 | 0 | 0 |
| programs where the kernels count other pieces (of 354) | 9 | 12 | 1 | 1 | 1 |

**d is c.** It differs in no row, so the cap has no use.

**Lost rows of `I-LOOSE` (c): 99, and each one was false.** Each pair has a gap that is wider than what
the meshes lose. The gaps go from 0.27 mm to 45 mm. The row of `portal_harbor_crane` is one of them:
`boom_head` and `falls_d` are 8.5 mm apart.

**New rows of `W-FLOAT` (c): 31.**

| rows | verdict |
|---|---|
| `kerb_stripes` of `banked_racetrack` | TRUE, a defect: they must lie on the kerb and are 45 mm over it |
| `wheel__rim` of `valve_stand` | TRUE, a defect: the spokes end 1.3 mm before the rim |
| `display_screen` of `console`, `switches` of `gauges` | true: 5 mm and 1 mm |
| two studs of `sweep_tube_probe` | true: 4.4 mm |
| `upper__arm__boom` of `maintenance_gantry` | FALSE: a hinge holds it, with a running fit on its pins |
| 24 rows in six probe sheets | true and of no use: samples side by side, and one of them dips 0.7 to 18 mm under the others |

The 24 rows come from the GROUND rule and not from contact.

## The probes

| probe | a | b | c | e |
|---|---|---|---|---|
| touch: boxes, sphere on plane, pin in a line fit, tree on a hill | touch | touch | touch | touch |
| two round bars that cross and touch, at 1/100 | **apart** | **apart** | touch | touch |
| gap of 1 mm in a 10 cm model | apart | apart | apart | apart |
| the same at 1/100 | **touch** | **touch** | apart | apart |
| gap of 1 mm on a 30 m beam | **touch** | **touch** | apart | apart |
| pin with a play of 0.5 mm in a hole | **touch** | apart | apart | apart |
| tree 0.2 m over a hill (nearest point 0.16 m) | **touch** | apart | apart | apart |
| small box 50 mm over a ground of 100 m | **touch** | apart | apart | apart |
| decal 0.5 mm over its wall | touch | touch | **apart** | touch |

Only c, d and e give one answer at the scales 1, 0.01 and 100. The floor of 1e-4 breaks a and b.

## What c gets wrong

1. **A hair.** `W-ZFIGHT` tells an author to offset a face "by a hair", and c then says that the decal
   floats. On the speedway c gives 13 reports and 14,803 pieces, and 10 of the 13 are thin sheets of that kind. Rule e leaves
   3 reports there (`lamps`, `building_floods`, `building_wood`: solids that are 5 to 12 mm off) and
   3,635 pieces. The share of a size in e is a choice and not a derivation.
2. **A fit under the resolution of the mesh.** The ball of a stewart leg has a play of 0.5 mm in its
   socket. The meshes lose up to about 0.3 mm each, so c says "touch" for four of the six legs. The error has one
   side: c never says "apart" of two parts that touch.
3. **A running fit under a joint** (the gantry). To leave out each part that a joint carries also
   hides the true row of `valve_stand`.

## The ground

With the tolerance of the scene, a part 9.3 m over the lowest point of the speedway counts as
standing. With b, c, d or e the 24 rows of the probe sheets arrive. **Open:** no rule here is good for
both. The least change is a for the ground, and c or e for contact.

## The limit of 600 islands

A tree over the boxes of the islands replaces it. A pair that changes neither the piece count nor
the graph of the parts is not measured. The speedway has 82,760 islands: c takes 13 to 16 s, e 14 s, a
115 to 147 s and b 107 to 117 s, on a shared 4-core machine. The rows of `I-LOOSE` there are 517 (c),
1,137 (e) and 3,234 (a). So `I-LOOSE` without a limit is loud on a landscape with each rule (AF-273).
The Python kernel was not measured there.

## Not measured

The three programs over 500 islands in the Python kernel, the wasm size, and the goldens that move.

## What the build added

- **A joint with play.** The false row of the gantry is gone, and the true row of the valve stays. The
  joint must CARRY the part, a point of its axis must be inside one of the two, and the other must be
  the first thing round it in eight directions. A rim is behind its own hub, so it floats when it misses
  its spokes.
- **One row for each host on a landscape.** Above 100 rows, `I-LOOSE` gives one row for each part that
  many others touch. No program of the corpus has more than 100.
- **A sheet.** `W-FLOAT` of an open sheet names the decal.
- **The two models.** The spokes of `valve_stand` reach the middle of the rim. The stripes of
  `banked_racetrack` lie on the kerb. They also lay lengthwise and over the end of the kerb, so they are
  now one row of red and white along the whole of it.
- **The speedway.** Seven parts had a true gap to their host, of 4 to 44 mm: the marks of the boards, the
  lamps, the flood lights, the tables of the suites, the figures of the pylon and of the screen, and the
  middle of the map. They touch now, and the review has no row of `W-FLOAT` there.
- **Not repaired:** `display_screen` of `console` and `switches` of `gauges` have a new and true `W-FLOAT`.
