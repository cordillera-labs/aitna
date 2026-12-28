# The severity of each `B-` code

**Status: RATIFIED by Alex, 2026-12-28, with `B-FLOAT` as `W-FLOAT`. BUILT 2026-12-28.**

DECISIONS, "A diagnostic code names a DEFECT CLASS, and its prefix is the
SEVERITY", deletes the `B-` prefix. It asks the implementer to propose the severity
of each code, and it asks for a ruling before the sweep. This file is the proposal.

The test comes from DECISIONS, "Zero errors and warnings is an achievable state":
name a CORRECT model that can receive the finding. If one exists, the finding is a
suggestion (`I-`). If none exists, it is a defect (`W-`). `E-` says that the model
has no result for the part.

| Today | Proposed | A correct model that can receive it |
|---|---|---|
| `B-DROP` | `E-DROP` | None. The part is absent from the result. |
| `B-SKIP` (IDE only) | `E-DROP` | None. It is the same defect at a later stage: the realizer refused the part. |
| `B-EMPTY` | `W-EMPTY` | None. A part with no geometry is an accident. |
| `B-ZFIGHT` | `W-ZFIGHT` | None. The faces flicker. |
| `B-OVERLAP` | `W-OVERLAP` | None. A related pair is exempt. |
| `B-CLASH` | `W-CLASH` | None. The baseline is the depth at rest. |
| `B-DETACH` | `W-DETACH` | None. It merges with the checker's `W-DETACH`. |
| `B-SEAT` | `W-SEAT` | None known. The pivot lies outside the part, and the part has no seat. |
| `B-FINISH-EMPTY` | `W-FINISH-EMPTY` | None. The statement paints nothing. |
| `B-FINISH-AMBIGUOUS` | `W-FINISH-AMBIGUOUS` | None. The statement paints more than one face. |
| `B-DECAL-DIST-CYL` | `W-DECAL-DIST-CYL` | None. The statement paints nothing. |
| `B-CARRY` | `I-CARRY` | A part that rests near a moving target. It merges with the checker's `I-CARRY`. |
| `B-LOOSE` | `I-LOOSE` | Two parts that only stand in contact. 133 of 310 corpus assets have one. |
| `B-SEAM` | `I-SEAM` | Two flanges with a plate between them (AUTHORING_ISSUES, AF-75). |
| `B-HIDDEN` | `I-HIDDEN` | A mechanism in a closed housing. |
| `B-SEAT-APPROX` | `I-SEAT-APPROX` | Each seat on a general curved host. |
| `B-FLOAT` | `W-FLOAT` | A scene of separate objects. The exemption below covers it. |
| `B-LOFT-CROSS` | `W-LOFT-CROSS` | None. The wall of a correct loft does not pass through itself. |

`B-SELECT-EMPTY`, `B-OVERSEAT` and `B-REGION-APPROX` are names in documents only.
They become `W-SELECT-EMPTY`, `I-OVERSEAT` and `I-REGION-APPROX`.

## `B-FLOAT`: ratified as `W-FLOAT`

76 of 310 corpus assets have a `B-FLOAT`. By the letter of the test it is `I-`,
because a scene of separate objects is correct. But it is also the finding that
caught the worst defect of the former `sensor_tower`: a deck and a sensor in the air.

The ruling is **`W-FLOAT`, with a structural exemption**: a part that stands on
the ground plane of the scene does not float. With the lowest point of the scene as
the ground, 46 of 77 assets keep the warning, and 25 of those are probes.

## The sweep, after the ruling

1. Each advisory record gets a `stage` field: `check`, `build` or `review`.
2. One mechanical rename in both kernels, the harness, the tests, the IDE and the
   documents. `ide/src/main.js` splits its rows by the prefix `W-` today, and it
   must read `stage` after the rename.
3. `# aitna-ignore: B-…` in a source names the new code. No alias: the names are not
   public yet.
4. The three `geo_review` golden sets change in the code strings only. The diff is
   checked by a script that applies the table to the old goldens.
