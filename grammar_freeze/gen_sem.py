#!/usr/bin/env python3
"""
gen_sem — freeze the reference checker's SEMANTIC verdict as committed fixtures
for the Rust semantic checker's parity suite (`aitna-core/src/sem.rs`).

Where `gen_check.py` pins the four AST-shape CHECKER-layer codes, this pins the
SEMANTIC rows of `grammar_freeze/classify.py` — the ones that need the symbol
table and sort inference: **E-NAME** (name resolution), **E-SORT** (dimension-
by-sort + arg-sort), and **E-DOF** (dof-unit consistency). Three artifacts, all
authoritative from the Python reference (`check_text`):

  1. E-NAME corpus GUARD — every committed `.aitna` asset is E-NAME CLEAN.

  2. A per-corpus-file SEMANTIC EXPECT manifest — the E-SORT/E-DOF verdict the
     reference gives each corpus asset, keyed by the same slug
     `gen_conformance.py` writes the post-freeze twin under. Valid assets are
     almost entirely clean; the few that legitimately carry a semantic
     diagnostic (a `cap` reaching into a sub-shape instance, …) are listed with
     their codes. The Rust twin re-emits the SAME program in post-freeze syntax,
     so `sem::check` over the frozen `tests/corpus` must reproduce this verdict
     file exactly — a genuine cross-parser oracle despite the pre/post-freeze
     split (the reference cannot parse the post-freeze corpus directly).

  2b. The companion W_EXPECT (the FULL per-asset warning verdict — every W- row,
     unfiltered) and I_EXPECT (the FULL per-asset INFO verdict as `CODE:count`
     pairs). `sem_parity.rs` compares BOTH sides unfiltered, so an over-emission
     is as visible as an under-emission. I_EXPECT supersedes the older ad-hoc
     IMOUNT_EXPECT / IUNUSED_EXPECT pair, which gated 2 of the 20 I-codes.

  3. BOUNDARY positives — small programs that parse under BOTH front ends and for
     which the reference emits a specific E-NAME / E-SORT / E-DOF. Written to
     `rust/aitna-core/tests/sem_cases/<slug>` with a `MANIFEST` of `<slug> <code>`
     lines, each verified to actually emit that code via `check_text`.

The Rust test (`tests/sem_parity.rs`) asserts its `sem::check` agrees: E-NAME
clean over the corpus, the E-SORT/E-DOF EXPECT reproduced per file, the full
W-/I-verdicts reproduced per file, and the target code on each boundary case.

VERIFY BY DEFAULT, WRITE ONLY UNDER `--update` — the family-wide contract
(DECISIONS.md, "Every golden generator verifies by default; only an explicit
flag writes"). Every artifact — the E-NAME guard, SEM_EXPECT/W_EXPECT/
I_EXPECT, every BOUNDARY fixture + its MANIFEST, the module-system MANIFEST —
is built and verified AGAINST THE REFERENCE fully in memory first, with no
filesystem write. Only after everything verifies does a DEFAULT run diff each
would-be artifact against what is committed; it reports every mismatch (path +
reason) and exits non-zero, leaving the tree byte-identical. `--update` writes
— and only the artifacts that verified. This replaces the old wipe-then-write
loop over `sem_cases/` that a mid-edit checker could leave part-written
(RESEARCH.md, "`gen_sem.py` WRITES by default").

Run from the repo root:  PYTHONPATH=. python3 grammar_freeze/gen_sem.py
Write:                    PYTHONPATH=. python3 grammar_freeze/gen_sem.py --update
"""
from __future__ import annotations
import glob
import os
import shutil
import subprocess
import sys
import tempfile
from collections import Counter

from aitna.checker import check_text
from grammar_freeze import corpus as programs

OUT_DIR = os.path.join("rust", "aitna-core", "tests", "sem_cases")
CORPUS_DIR = os.path.join("rust", "aitna-core", "tests", "corpus")
# A committed multi-file tree (`prog_*.aitna` entries + a `lib/` of imported
# modules) exercising the MODULE SYSTEM: clean import + member typing, unknown
# member (E-NAME), missing file / cycle / broken module (E-IMPORT). Its fixtures
# use only common-subset syntax (no `#`/`--` comments) so BOTH front ends parse
# them identically — a genuine cross-parser oracle. gen_sem records the
# reference's per-entry verdict; `sem_parity.rs` reproduces it via `check_in`.
MODULES_DIR = os.path.join("rust", "aitna-core", "tests", "sem_modules")
# The rows `sem::check` implements, so the module manifest compares like for like
# (the reference emits nothing else for these entries, but filter to be safe).
MODULE_CODES = ("E-NAME", "E-IMPORT", "E-SORT", "E-DOF", "E-CAP", "E-ARG", "E-DECODE",
                "E-UNBUILT")

# The WARNING rows. Unlike the error rows the corpus is NOT clean of these — real
# idiomatic assets carry nudges (e.g. a `fn hull` captures the `hull` head) —
# so `W_EXPECT` records each asset's FULL reference W-verdict (every W-code), and
# `sem_parity.rs` filters both sides to the W-codes it has actually ported. New
# W-slices grow that Rust-side set without regenerating W_EXPECT.

# two instances of one arm, for the names `left.swing`
_ARMS = (
    "arm = shape {\n"
    "  param reach: distance in 0.1..0.3 = 0.2\n"
    "  param drop: ratio in 0..1 = 0\n"
    "  part post = cyl(0.03, 0.2) |> move((0, 0, 0.1))\n"
    "  part beam = box((-0.02, -0.02, 0.2), (0.02, reach, 0.23))\n"
    "  part tool = box((-0.015, 0.1, 0.12), (0.015, 0.13, 0.2))\n"
    "  joint swing = hinge beam to: (axis(segment((0, 0, 0.23), (0, 0, 0.2)))) -> a: angle in -90°..90° rest: 0\n"
    "  joint dip = slide tool on swing to: (segment((0, 0, 0), (0, 0, -0.05))) -> d = drop\n"
    "}\n"
    "machine = shape {\n"
    "  part left = arm() |> move((-0.4, 0, 0))\n"
    "  part right = arm() |> move((0.4, 0, 0))\n")

# Boundary positives: (slug, source, code). Each must parse under the reference
# and emit exactly the named SEMANTIC code. The code `CLEAN` is a NEGATIVE: the
# reference must emit no E-/W- row at all (`sem_parity.rs` asserts the same), so
# a rule that must NOT fire is pinned as firmly as one that must. Kept minimal + syntactically
# frozen-clean so both front ends accept them.
BOUNDARY = [
    # E-NAME (name resolution)
    ("unresolved_name", "d = wibble\n", "E-NAME"),
    # `rust/aitna-core/tests/ignore_cases.json` has the rest of the `# aitna-ignore` cases
    ("ignore_with_no_code", "d = 1  # aitna-ignore\n", "E-IGNORE"),
    ("ignore_of_nothing", "d = 1  # aitna-ignore: I-LET\n", "W-IGNORE"),
    ("bare_builtin_head_as_value", "d = cyl\n", "E-NAME"),
    ("unknown_head", "d = frobnicate(1)\n", "E-NAME"),
    ("stmt_keyword_as_expr", "d = attach(x)\n", "E-NAME"),
    # E-SORT (dimension-by-sort + arg-sort)
    ("extrude_solid", "d = extrude(cube(1), 0.2)\n", "E-SORT"),
    # a transform without its argument (AF-59)
    ("scale_missing_factor", "d = cube(1) |> scale()\n", "E-ARG"),
    ("scale_three_scalars", "d = cube(1) |> scale(1, 2, 3)\n", "E-ARG"),
    ("extrude_missing_height", "d = disc(1) |> extrude()\n", "E-ARG"),
    ("extrude_call_missing_height", "d = extrude(disc(1))\n", "E-ARG"),
    ("prim_arg_vec_radius", "d = cyl((1,2,3), 2)\n", "E-SORT"),
    ("arith_solid_plus", "d = cube(1) + cube(2)\n", "E-SORT"),
    ("angle_unit_solid", "d = (cube(1))°\n", "E-SORT"),
    ("turns_solid", "d = turns(cube(1))\n", "E-SORT"),
    # step 0 refused every operator on a Texture; step 2 (ruling R5) defines
    # `*`, `+`, `-`, and `/` stays E-SORT. `-t` is `t * -1`.
    ("arith_texture_divide", "d = texture(pattern: noise, scale: 8) / 2\n", "E-SORT"),
    ("arith_texture_neg", "d = -texture(pattern: noise, scale: 8)\n", "CLEAN"),
    ("arith_material_neg", "d = -material(roughness: 0.3)\n", "E-SORT"),
    ("arith_solid_neg", "d = -cube(1)\n", "E-SORT"),
    ("arith_material_plus",
     "d = material(roughness: 0.3) + material(roughness: 0.5)\n", "E-SORT"),
    ("let_ann_texture_solid",
     "d = shape {\n  let w: Texture = cube(1)\n  part p = cube(1)\n}\n", "E-SORT"),
    ("let_ann_material_texture",
     "d = shape {\n  let m: Material = texture(pattern: noise, scale: 8)\n"
     "  part p = cube(1)\n}\n", "E-SORT"),
    # the image leaf's `decode:` / `filter:` keys and the R15 decode elaboration
    # (the texture-sort plan, §2.6)
    ("tex_decode_bad_word",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: texture(image: \"a.png\", decode: bogus)\n}\n", "E-ARG"),
    ("tex_filter_bad_word",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: texture(image: \"a.png\", filter: cubic)\n}\n", "E-ARG"),
    ("tex_decode_on_pattern_leaf",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: texture(pattern: noise, decode: srgb)\n}\n", "E-ARG"),
    ("tex_filter_on_pattern_head",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: pattern(noise, scale: 4, filter: nearest))\n}\n",
     "E-ARG"),
    ("tex_decode_mixed_uses",
     "d = shape {\n  let t = texture(image: \"a.png\")\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: t, roughness: t)\n}\n", "E-DECODE"),
    ("tex_decode_mixed_uses_by_alias",
     "d = shape {\n  let t = texture(image: \"a.png\")\n  let u = t\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: t, normal: u)\n}\n", "E-DECODE"),
    ("tex_decode_mask_and_base_colour",
     "d = shape {\n  let t = texture(image: \"a.png\")\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: t), roughness: 0.4)\n"
     "  part q = cube(1)\n  finish q with: material(base_colour: t)\n}\n",
     "E-DECODE"),
    ("mix_payload_differs",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: mix(texture(pattern: checker, colours: [(1, 0, 0), (0, 0, 1)]), 0.5, mask: pattern(wave, scale: 8)))\n}\n",
     "E-SORT"),
    ("mix_coloured_mask",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: texture(pattern: checker, colours: [(1, 0, 0), (0, 0, 1)])))\n}\n",
     "E-SORT"),
    ("mix_takes_a_solid",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: mix(cube(1), 0.5, mask: 0.5))\n}\n",
     "E-SORT"),
    ("mix_divided",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: mix(0.2, 0.9, mask: pattern(noise, scale: 4)) / 2)\n}\n",
     "E-SORT"),
    # step 2 of the texture-sort plan: the payload rules of the lifted ring
    # operations and of smoothstep / clamp / remap, and the remaining E-SORT
    ("tex_mul_colour_by_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]) * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))\n}\n",
     "E-SORT"),
    ("tex_mul_tuple_by_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: (0.9, 0.5, 0.5) * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))\n}\n",
     "E-SORT"),
    ("tex_mul_image_by_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: texture(image: \"m.png\") * texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))\n}\n",
     "E-SORT"),
    ("tex_add_scalar_and_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: 0.1 + texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]))\n}\n",
     "E-SORT"),
    ("tex_mul_solid",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: pattern(noise, scale: 4) * cube(1))\n}\n",
     "E-SORT"),
    ("tex_smoothstep_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: smoothstep(texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]), 0.4, 0.6))\n}\n",
     "E-SORT"),
    ("tex_clamp_colour",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: clamp(texture(pattern: checker, scale: 4, colours: [(1, 0, 0), (0, 0, 1)]), 0, 1))\n}\n",
     "E-SORT"),
    # FIELD FIRST (DECISIONS 2026-10-21): a number or a colour is one value
    ("tex_remap_number_field",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: remap(0.5, 0.2, 0.8))\n}\n",
     "E-SORT"),
    ("tex_clamp_colour_field",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: clamp((0.2, 0.4, 0.6), 0, 0.5))\n}\n",
     "E-SORT"),
    ("tex_smoothstep_number_field",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: smoothstep(0.5, 0.4, 0.6))\n}\n",
     "E-SORT"),
    ("tex_smoothstep_glsl_order",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: smoothstep(0.4, 0.6, pattern(noise, scale: 4)))\n}\n",
     "E-SORT"),
    ("tex_remap_bound_solid",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: remap(pattern(noise, scale: 4), 0, cube(1)))\n}\n",
     "E-SORT"),
    ("tex_smoothstep_zero_width",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: smoothstep(pattern(noise, scale: 4), 0.5, 0.5))\n}\n",
     "E-ARG"),
    ("tex_clamp_arity",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: clamp(pattern(noise, scale: 4), 0.5))\n}\n",
     "E-ARG"),
    # the same maps on an Ease (the lift over time, DECISIONS 2026-10-21)
    ("ease_smoothstep_zero_width",
     "d = shape {\n  param k: ratio in 0..1 = 0\n  animate k period: 2 ease: smoothstep(sine, 0.5, 0.5)\n"
     "  part p = cube(1) |> move((k, 0, 0))\n}\n",
     "E-ARG"),
    ("ease_clamp_arity",
     "d = shape {\n  param k: ratio in 0..1 = 0\n  animate k period: 2 ease: clamp(back.out, 0)\n"
     "  part p = cube(1) |> move((k, 0, 0))\n}\n",
     "E-ARG"),
    ("ease_clamp_bound_ease",
     "d = shape {\n  param k: ratio in 0..1 = 0\n  animate k period: 2 ease: clamp(back.out, 0, sine)\n"
     "  part p = cube(1) |> move((k, 0, 0))\n}\n",
     "E-SORT"),
    ("tex_remap_named",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: remap(pattern(noise, scale: 4), 0, 1, lo: 0))\n}\n",
     "E-ARG"),
    ("tex_add_on_emission",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(emission: pattern(noise, scale: 4) + pattern(wave, scale: 3))\n}\n",
     "E-TEX-CHANNEL"),
    ("tex_smoothstep_on_emission",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(emission: smoothstep(pattern(noise, scale: 4), 0.4, 0.6))\n}\n",
     "E-TEX-CHANNEL"),
    ("tex_anim_factor",
     "d = shape {\n  param k: ratio in 0..1 = 0.5\n  animate k period: 2\n  let n = pattern(noise, scale: 4)\n  part p = cube(1)\n"
     "  finish p with: material(roughness: k * n)\n}\n",
     "W-ANIM-MATERIAL"),
    ("tex_anim_smoothstep_edge",
     "d = shape {\n  param k: ratio in 0..1 = 0.5\n  animate k period: 2\n  part p = cube(1)\n"
     "  finish p with: material(roughness: smoothstep(pattern(noise, scale: 4), k, 0.9))\n}\n",
     "W-ANIM-MATERIAL"),
    ("tex_decode_through_a_product",
     "d = shape {\n  let t = texture(image: \"a.png\")\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: 0.8 * t, roughness: t + 0.1)\n}\n",
     "E-DECODE"),
    ("tex_decode_smoothstep_and_base_colour",
     "d = shape {\n  let t = texture(image: \"a.png\")\n  part p = cube(1)\n"
     "  finish p with: material(base_colour: mix((1, 0, 0), t, mask: smoothstep(t, 0.4, 0.6)))\n}\n",
     "E-DECODE"),
    ("mix_missing_mask",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: mix(0.2, 0.9))\n}\n",
     "E-ARG"),
    ("mix_third_positional",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(roughness: mix(0.2, 0.9, 0.5, mask: 0.5))\n}\n",
     "E-ARG"),
    ("mix_on_emission",
     "d = shape {\n  part p = cube(1)\n"
     "  finish p with: material(emission: mix(pattern(noise, scale: 4), pattern(wave, scale: 4), mask: 0.5))\n}\n",
     "E-TEX-CHANNEL"),
    ("mix_on_emission_by_let",
     "d = shape {\n  let m = mix((1, 0, 0), (0, 0, 1), mask: 0.5)\n  part p = cube(1)\n"
     "  finish p with: material(emission: m)\n}\n",
     "E-TEX-CHANNEL"),
    ("mix_anim_mask",
     "d = shape {\n  param k: ratio in 0..1 = 0.5\n  animate k period: 2\n  part p = cube(1)\n"
     "  finish p with: material(roughness: mix(0.2, 0.9, mask: k))\n}\n",
     "W-ANIM-MATERIAL"),
    ("pitch_on_spherical_chart",
     "let m = material(roughness: texture(pattern: noise, pitch: 0.01))\n"
     "d = shape {\n  part b = sphere(1)\n  finish (spherical() on b) with: m uv:chart\n}\n",
     "E-TEX-METRIC"),
    *((f"finish_list_{name}",
       "d = shape {\n  let r = material(roughness: 0.3)\n  let g = material(roughness: 0.6)\n"
       "  let peg = cyl(0.1, 2)\n  part a = cube(0.2)\n  part b = cube(0.2) |> move((0.5, 0, 0))\n"
       f"  {line}\n}}\n", want) for name, line, want in (
           ("of_parts", "finish [a, b] with: r", "CLEAN"),
           ("by_name", "let both = [a, b]\n  finish both with: [r, g]", "CLEAN"),
           ("of_faces", "finish [(planar(normal: (0, 0, 1)) on a), b] with: [r, g]", "CLEAN"),
           ("empty", "finish [] with: r", "E-ARG"),
           ("nested", "finish [a, [b]] with: r", "E-SORT"),
           ("let_solid", "finish [a, peg] with: r", "E-SORT"),
           ("faces_of_list", "finish (faces([a, b])) with: r", "E-SORT"),
           ("no_name", "finish [a, lid] with: r", "E-NAME"))),
    ("finish_on_a_let", "d = shape {\n  let peg = cyl(0.1, 2)\n  part a = cube(0.2)\n"
     "  finish peg with: material(roughness: 0.3)\n}\n", "E-SORT"),
    ("joint_on_a_list", "d = shape {\n  part a = cube(0.2)\n  part b = cube(0.2) |> move((0.5, 0, 0))\n"
     "  joint j = hinge [a, b] to: axis(segment((0, 0, 0), (0, 1, 0))) -> t: angle in 0..1\n}\n",
     "E-REL-SUBJECT"),
    # a selector with no arguments needs no parentheses (AF-385)
    ("pitch_on_bare_spherical_chart",
     "d = shape {\n  part b = sphere(1)\n"
     "  finish (spherical on b) with: texture(pattern: checker, pitch: 0.03) uv:chart\n}\n",
     "E-TEX-METRIC"),
    ("pitch_on_bare_conical_chart",
     "d = shape {\n  part c = cone(1, 0.5, 2)\n  let s = conical on c\n"
     "  finish s with: texture(pattern: checker, pitch: 0.03) uv:chart\n}\n",
     "E-TEX-METRIC"),
    ("lathe_with_both_ends_on_the_axis",
     "d = shape {\n  let w = polyline([(0,0,0), (0.06,0,0), (0.06,0,0.09), (0,0,0.09)])\n"
     "  part p = revolve(w, tau)\n}\n", "CLEAN"),
    ("pitch_in_mix_on_conical_chart",
     "d = shape {\n  part c = cone(1, 0.5, 2)\n  let s = conical() on c\n"
     "  finish s with: material(base_colour: mix((1, 0, 0), (0, 0, 1), mask: pattern(wave, pitch: 0.02))) uv:chart\n}\n",
     "E-TEX-METRIC"),
    ("frame_of_a_texture", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(pattern: wave, pitch: 0.1, frame: b @ center)\n}\n", "CLEAN"),
    ("frame_is_a_tuple", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(pattern: wave, frame: (0, 0, 1))\n}\n", "E-SORT"),
    ("rings_with_a_phase_field", "d = shape {\n  part b = cube(1)\n  finish b with: material(roughness: pattern(rings, "
     "pitch: 0.1, stretch: 2, phase: 0.5 * pattern(noise, scale: 4)))\n}\n", "CLEAN"),
    ("phase_of_a_noise", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(pattern: noise, phase: 0.5)\n}\n", "E-ARG"),
    ("phase_is_a_colour", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(pattern: wave, phase: (1, 0, 0))\n}\n", "E-SORT"),
    ("stretch_is_zero", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(pattern: noise, stretch: 0)\n}\n", "E-ARG"),
    ("stretch_under_a_chart", "let t = pattern(noise, pitch: 0.1, stretch: 4)\n"
     "d = shape {\n  part b = cyl(1, 1)\n  finish (cylindrical() on b) with: t uv:chart\n}\n", "E-ARG"),
    ("frame_on_a_decal", "d = shape {\n  part b = cube(1)\n"
     "  surface tag = disc(0.2) on (planar(normal: (0, 0, 1)) on b)\n"
     "  finish tag with: texture(pattern: wave, scale: 4, frame: frame(normal: (0, 1, 0)))\n}\n", "CLEAN"),
    ("stretch_on_a_decal", "d = shape {\n  part b = cube(1)\n"
     "  surface tag = disc(0.2) on (planar(normal: (0, 0, 1)) on b)\n"
     "  finish tag with: texture(pattern: wave, scale: 4, stretch: 4)\n}\n", "E-ARG"),
    ("alpha_texture_on_a_decal", "d = shape {\n  part b = cube(1)\n"
     "  surface tag = disc(0.2) on (planar(normal: (0, 0, 1)) on b)\n"
     "  finish tag with: material(alpha: 1 - pattern(noise, scale: 4))\n}\n", "CLEAN"),
    ("alpha_texture_on_a_raised_mark", "d = shape {\n  part b = cube(1)\n"
     "  surface tag = disc(0.2) on (planar(normal: (0, 0, 1)) on b)\n"
     "  emboss tag depth: 0.02\n  finish tag with: material(alpha: pattern(noise, scale: 4))\n}\n", "E-SORT"),
    ("alpha_texture_on_a_part", "let worn = material(alpha: pattern(noise, scale: 4))\n"
     "d = shape {\n  part b = cube(1)\n  finish b with: worn\n}\n", "E-SORT"),
    ("frame_on_a_raised_mark", "d = shape {\n  part b = cube(1)\n"
     "  surface tag = disc(0.2) on (planar(normal: (0, 0, 1)) on b)\n  emboss tag depth: 0.02\n"
     "  finish tag with: texture(pattern: wave, scale: 4, frame: frame(normal: (0, 1, 0)))\n}\n", "CLEAN"),
    ("frame_under_a_chart", "let t = pattern(wave, pitch: 0.1, frame: frame(normal: (0, 0, 1)))\n"
     "d = shape {\n  part b = cyl(1, 1)\n  finish (cylindrical() on b) with: t uv:chart\n}\n", "E-ARG"),
    ("frame_of_an_image", "d = shape {\n  part b = cube(1)\n"
     "  finish b with: texture(image: \"x.png\", frame: b @ center)\n}\n", "E-ARG"),
    ("mix_shadow_head",
     "d = shape {\n  fn mix(a: Distance, b: Distance) = a + b\n  part p = cube(1)\n}\n",
     "E-SHADOW-HEAD"),
    ("smoothstep_shadow_head",
     "d = shape {\n  fn smoothstep(a: Distance, b: Distance) = a + b\n  part p = cube(1)\n}\n",
     "E-SHADOW-HEAD"),
    ("clamp_shadow_head",
     "d = shape {\n  fn clamp(a: Distance, b: Distance) = a + b\n  part p = cube(1)\n}\n",
     "E-SHADOW-HEAD"),
    # A `part cap` does not capture the `cap` selector: with its host, `cap … on
    # X` IS the selector (the evaluator's `_finish_target` rule). The program is
    # CLEAN: the old binding guard added an E-SORT ("got Solid"), and the old
    # name-match lint added a W-SHADOW-HEAD that described no capture.
    ("cap_selector_beside_part_named_cap",
     "d = shape {\n  part cap = cyl(0.1, 0.05)\n  part post = cyl(0.05, 0.3)\n"
     "  surface top = cap(at: end) on post\n"
     "  finish top with: material(base_colour: (0.8, 0.1, 0.1))\n}\n",
     "CLEAN"),
    ("cap_selector_on_part_named_cap",
     "d = shape {\n  part cap = cyl(0.1, 0.05)\n  surface top = cap(at: end) on cap\n"
     "  finish top with: material(base_colour: (0.8, 0.1, 0.1))\n}\n",
     "CLEAN"),
    # the operand of `faces from cap(normal: …)` is the NAME `cap` with a face
    # filter, so a bound `cap` is that binding there
    ("cap_binding_without_host",
     "d = shape {\n  let cap: Solid = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))\n"
     "  part a = cube((1, 1, 1)) ∪ cap\n"
     "  finish (faces from cap(normal: (0, 0, 1))) with: material(base_colour: (0, 1, 0))\n}\n",
     "CLEAN"),
    # ... for EVERY head word, not `cap` alone: both evaluators peel the operand
    # call to the name. The checker used to type the builtin (`cube` → E-ARG on
    # `normal:`, `scale` → E-SORT) and refuse a program the evaluators build.
    ("faces_from_let_named_cube",
     "d = shape {\n  let cube: Solid = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))\n"
     "  part a = sphere(1) ∪ cube\n"
     "  finish (faces from cube(normal: (0, 0, 1))) with: material(base_colour: (0, 1, 0))\n}\n",
     "CLEAN"),
    ("faces_from_part_named_scale",
     "d = shape {\n  part scale = box(min: (-0.5, -0.5, 0.5), max: (0.5, 0.5, 1))\n"
     "  part a = sphere(1) ∪ scale\n"
     "  finish (faces from scale(normal: (0, 0, 1))) with: material(base_colour: (0, 1, 0))\n}\n",
     "CLEAN"),
    # Outside that operand a `cap(…)` call is the selector even beside a `let
    # cap`; with no host it is refused, as both evaluators refuse it.
    ("cap_call_without_host_beside_let_cap",
     "d = shape {\n  let cap = sphere(1)\n  part a = cap(normal: (0, 0, 1))\n}\n",
     "E-ARG"),
    # A local `shape` named after a head is E-SHADOW-HEAD (RATIFIED by Alex,
    # 2026-10-21). The refusal is the ONLY code: the checker still types the call
    # as the instance, so `k:` adds no E-ARG.
    ("shape_named_cube_is_refused_alone",
     "cube = shape {\n  param k: ratio in 0..1 = 0.5\n  part s = sphere(0.1 + k)\n}\n"
     "d = shape {\n  part a = cube(k: 0.25)\n}\n",
     "E-SHADOW-HEAD"),
    # `x`, `y` and `z` are axis words, and a declaration of the name wins (AF-322).
    # The `axis` of a `mirror` is the word in each program.
    ("a_solid_named_z",
     "let z: Solid = cube(1)\nd = shape {\n  part p = z |> move((1, 0, 0))\n}\n", "CLEAN"),
    ("mirror_word_beside_a_solid_named_y",
     "let y: Solid = cube(1)\nd = shape {\n  part p = mirror(y) of { y |> move((0, 2, 0)) }\n"
     "  part q = mirror(axis: y) of { y |> move((3, 2, 0)) }\n}\n", "CLEAN"),
    ("mirror_word_beside_a_dof_named_x",
     "d = shape {\n  part a = cube(0.1)\n  part p = mirror(axis: x) of { cube(0.1) |> move((1, 0, 0)) }\n"
     "  joint j = hinge a to:axis(segment((0, 0, 0), (0, 0, 1))) -> x: angle in 0..1 rest: 0\n}\n", "CLEAN"),
    # What the build refuses late, both checkers refuse (AF-399).
    ("rotate_about_an_axis_word", "d = shape {\n  part a = cube(1) |> rotate(0.25◌, x)\n}\n", "E-SORT"),
    ("rotate_about_a_number", "d = shape {\n  part a = cube(1) |> rotate(0.25◌, 1)\n}\n", "E-SORT"),
    ("rotate_about_a_let_named_x",
     "d = shape {\n  let x = (0, 0, 1)\n  part a = cube(1) |> rotate(0.25◌, x)\n}\n", "CLEAN"),
    ("minus_of_a_vector", "d = shape {\n  part a = cube(1) |> move(-(1, 0, 0))\n}\n", "CLEAN"),
    ("move_by_a_number", "d = shape {\n  part a = cube(1) |> move(1)\n}\n", "E-SORT"),
    ("segment_from_a_number",
     "d = shape {\n  part a = sweep(disc(0.05)) along segment(1, (0, 0, 2))\n}\n", "E-SORT"),
    ("mirror_axis_is_a_number", "d = shape {\n  part a = mirror(1) of { cube(0.1) }\n}\n", "E-ARG"),
    ("one_number_scales", "d = shape {\n  part a = cube(1) |> scale(2)\n}\n", "CLEAN"),
    ("double_sided_solid", "d = shape {\n  part a = cube(1) |> double_sided\n}\n", "E-SORT"),
    ("connect_of_two_points",
     "d = shape {\n  part a = connect(point(0, 0, 0), point(0, 0, 1)) with strut(box, 0.1)\n}\n", "E-SORT"),
    ("tex_pitch_in_product_on_spherical_chart",
     "d = shape {\n  part b = sphere(1)\n"
     "  finish (spherical() on b) with: material(roughness: 0.5 * pattern(noise, pitch: 0.01)) uv:chart\n}\n",
     "E-TEX-METRIC"),
    ("boolean_surface_solid", "d = disc(1) ∪ cube(1)\n", "E-SORT"),
    ("thicken_solid", "d = thicken(cube(1))\n", "E-SORT"),
    ("shell_surface", "d = shell(disc(1))\n", "E-SORT"),
    ("range_bound_nonnum", "d = cube(1)..2\n", "E-SORT"),
    # `<layout> on S` mounts on a chartable Surface (`_check_mount`, checker.py
    # 442); a Solid host is not a face → E-SORT. Guards the mount-HOST sort gate,
    # a distinct E-SORT emission SITE from the arg/annotation cases above (it was
    # unported to sem.rs until 2026-07-24 — no boundary fixture exercised it).
    ("mount_grid_on_solid",
     "s = shape {\n  part b = grid(rows:2, cols:2) on cube((1,1,1)) of { cube(1) }\n}\n",
     "E-SORT"),
    # A fn REFERENCED AS A VALUE (not called) types as its annotated return sort
    # (`ann_type(ret)`), so a mismatched annotation on the receiving `let` is
    # E-SORT — at top level (`run` pre-bind) and inside a shape (`prebind_member`
    # / `check_member`) alike. Guards the fn-as-value sort-binding gap.
    ("fn_value_ret_sort_toplevel",
     "fn mk(): Solid = box((0,0,0),(1,1,1))\nlet s: Path = mk\n", "E-SORT"),
    ("fn_value_ret_sort_inshape",
     "s = shape {\n  fn mk(): Solid = box((0,0,0),(1,1,1))\n"
     "  let edge: Path = mk\n  part b = cube(1)\n}\n", "E-SORT"),
    # TODO "`let` annotations are sort-transparent" (BINDING half, closed
    # 2026-07-29): a `let x: <numeric-kind>` annotation now MINTS the declared
    # sort onto the bound name, exactly as `param x: <kind>` does
    # (`_mint_let_sort` / `mint_let_sort`) — so a `let`-declared Distance
    # reaches the SAME charted `at:`/`spread:` coordinate-space SORT gate
    # (DECISIONS.md 2026-07-29 decision 3) a `param d: distance` fires
    # (`charted_at_3tuple` above tests the sibling arg-SHAPE gate, not this
    # arg-SORT one). `fuzz_sem`'s k==10 combinator lever rotates BOTH
    # declaration forms per draw; this pins the let-form as a committed
    # boundary case (the param-form has no dedicated boundary fixture either —
    # both were previously covered only by the fuzz differential and corpus).
    ("charted_at_let_distance",
     "s = shape {\n  let d: Distance = 0.3\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  part g = grid(rows:2, cols:2, at:(d, 0.3)) on top of { cube(0.05) }\n}\n",
     "E-SORT"),
    # agent-plans/2026-07-29-numeric-sorts.md Phase C1 (numeric-sort enforcement slice, ratified
    # DECISIONS.md 2026-07-29): `gap:` is grid's METRIC pitch (length) — the
    # DUAL of `charted_at_let_distance` above (that gate refuses a Distance in
    # ratio-space `at:`/`spread:`; this one refuses a Ratio in metric-space
    # `gap:`). Fires on bare grid (no `on` host) — the metric reading is the
    # same whether charted or not.
    ("bare_grid_gap_ratio",
     "s = shape {\n  part p = grid(rows:2, cols:2, gap:(50%, 0.3)) of { cube(0.05) }\n}\n",
     "E-SORT"),
    # agent-plans/2026-07-29-numeric-sorts.md Phase C2: rotx/roty/rotz/rotate's first positional
    # arg is the rotation ANGLE — the spec fixes its kind (opsem §3.8). A
    # Distance-sorted leaf has no rotational meaning; steer to an explicit
    # `* tau` turn.
    ("rotz_distance_angle_arg",
     "s = shape {\n  param d: distance in 0..1 = 0.3\n"
     "  part p = cube(1) |> rotz(d)\n}\n",
     "E-SORT"),
    # E-DOF (dof-unit consistency + relational)
    ("hinge_distance_dof",
     "s = shape {\n  param len: distance in 0..1 = 0.2\n  part b = cyl(1, 2)\n"
     "  anchor pin = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint sw = hinge b to:pin -> t = len\n}\n", "E-DOF"),
    ("attach_1d_anchor",
     "s = shape {\n  part b = cyl(1, 2)\n"
     "  anchor rail = segment((0,0,0), (0,0,1))\n  attach b to:rail\n}\n", "E-DOF"),
    # E-CAP (capability-facet: right sort, wrong facet)
    ("extrude_nonplanar_surface", "d = extrude(cylindrical on cyl(1,2), 0.2)\n", "E-CAP"),
    ("fill_open_path", "d = fill(arc((0, 0, 0), 1, 0, 1))\n", "E-CAP"),
    ("bevel_smoothed_solid", "d = bevel(sphere(1), 0.1)\n", "E-CAP"),
    ("faces_smoothed_solid", "d = faces(sphere(1))\n", "E-CAP"),
    ("round_curved_surface", "d = round(cylindrical on cyl(1,2))\n", "E-CAP"),
    # `loft` profiles must agree TOPOLOGICALLY — both open Paths or both closed
    # loops (a Surface or a closed Path); mixing an open curve with a closed loop
    # is ill-posed → E-CAP (`_inf_Call` loft, checker.py 5279). A distinct
    # capability site from the surface-op E-CAPs above; surfaced by the fuzz_sem
    # CSG lever (was unported to sem.rs — loft had no topological gate).
    ("loft_topology_mismatch", "d = loft(arc((0, 0, 0), 1, 0, 1), disc(1))\n", "E-CAP"),
    # `loft` takes two profiles by position, or ONE list of them, and `ruled:`. A third profile used
    # to be dropped with no message, a list passed the check and failed in the
    # realizer, and an unknown named argument did nothing → E-ARG.
    ("loft_three_profiles", "d = loft(disc(1), disc(2), disc(3))\n", "E-ARG"),
    ("loft_short_list", "d = loft([disc(1)])\n", "E-ARG"),
    ("loft_computed_list", "d = loft(map(count:3) of { i -> disc(1) })\n", "E-ARG"),
    ("loft_list_topology", "d = loft([disc(1), circle(1), arc((0, 0, 0), 1, 0, 1)])\n", "E-CAP"),
    ("loft_list_solid", "d = loft([disc(1), disc(1), cube(1)])\n", "E-SORT"),
    ("loft_unknown_named", "d = loft(disc(1), disc(2), smooth:true)\n", "E-ARG"),
    ("loft_ruled_word", "d = loft([disc(1), disc(2), disc(1)], ruled:3)\n", "E-ARG"),
    ("loft_solid_profile", "d = loft(cube(1), disc(1))\n", "E-SORT"),
    # E-BIND (`faces from X` provenance must NAME the operand)
    # `faces from <INLINE constructor>` — an inline `cube(1)` is a distinct object
    # from the one a boolean consumed, so it can't be tracked to its cut → E-BIND
    # (`faces from` provenance, checker.py 5371). Surfaced by the fuzz_sem CSG
    # lever; the Rust port omitted the named-ref check entirely.
    ("faces_from_inline_operand", "d = faces from cube(1)\n", "E-BIND"),
    # `<layout> on (∂ solid)` mounts on a CLOSED shell — a Surface, but with no
    # single chart → E-CAP (`_check_mount`, checker.py 447). A distinct capability
    # site from the surface-op E-CAPs above; surfaced by the fuzz_sem mount lever.
    ("mount_grid_on_closed_shell",
     "s = shape {\n  part b = grid(rows:2, cols:2) on (∂ cube((1,1,1))) of { cube(1) }\n}\n",
     "E-CAP"),
    # `<layout> on <annulus|sector>` — a flat but HOLED / non-convex Surface, chart
    # centre in the void → E-CAP (`_check_mount`, checker.py 460).
    ("mount_grid_on_holed_flat",
     "s = shape {\n  part b = grid(rows:2, cols:2) on annulus(0.5, 1) of { cube(1) }\n}\n",
     "E-CAP"),
    # a metric `gap:` on a normalized-only curved selector (conical/spherical/
    # tubular) → E-CAP (`_check_mount`, checker.py 465).
    ("mount_grid_metric_on_conical",
     "s = shape {\n  part b = grid(gap:0.1) on (conical on cyl(1, 2)) of { cube(1) }\n}\n",
     "E-CAP"),
    # `_distributed_mark_type`'s two E-CAPs (checker.py 521), ported to sem.rs
    # with the seating plan's build step 2 (Rust-parity debt). A
    # `<layout> on S of { <profile> }` distribution classifies by its FIRST
    # `of`-entry: a legible flat profile is a distributed charted mark, and
    # every entry is then checked. A solid in the cycle is E-CAP.
    ("distributed_mark_non_disc_quad",
     "s = shape {\n  surface m = grid(rows:2, cols:2) on "
     "(planar(normal:(0,0,1)) on cube((1,1,1))) of [ngon(6, 0.1), cube(0.1)]\n}\n",
     "E-CAP"),
    # A mark inside a `<layout> on S of {…}` distribution must not carry its own
    # `on <face>` — the layout already hosts it in S's chart → E-CAP.
    ("distributed_mark_nested_on",
     "s = shape {\n  part b = cube((1,1,1))\n"
     "  surface top  = planar(normal:(0,0,1)) on b\n"
     "  surface side = planar(normal:(0,1,0)) on b\n"
     "  surface m = grid(rows:2, cols:2) on top of { disc(0.1) on side }\n}\n",
     "E-CAP"),
    # The stamping family's `by:` seat selector (§C, seating plan step 3+4)
    # takes a BARE port name — the port resolves per copy in the STAMPED shape,
    # so an inline selector (evaluated once, in the outer scope) cannot name it.
    ("stamp_by_takes_bare_port_name",
     "stud = shape {\n  part body = cyl(0.02, 0.05)\n"
     "  anchor foot = (planar(normal: (0, 0, -1)) on body) @ center\n}\n"
     "plate = shape {\n  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))\n"
     "  surface top = planar(normal: (0, 0, 1)) on slab\n"
     "  let seats = ring(count:4, radius:0.1) on top\n"
     "  part studs = place(seats, by: (0,0,1)) of { stud() }\n}\n",
     "E-ARG"),
    # step 6 (§F.5): `map(<FrameSet>)` and `attach … to:<FrameSet>` both checked
    # clean and died at eval — the eval steers, moved to check time.
    ("map_over_frameset",
     "plate = shape {\n  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))\n"
     "  surface top = planar(normal: (0, 0, 1)) on slab\n"
     "  let seats = ring(count:4, radius:0.1) on top\n"
     "  part g = map(seats) of { i -> cyl(0.01, 0.02) |> move((0, 0, i * 0.01)) }\n}\n",
     "E-SORT"),
    ("attach_to_frameset",
     "plate = shape {\n  part slab = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))\n"
     "  surface top = planar(normal: (0, 0, 1)) on slab\n"
     "  let seats = ring(count:4, radius:0.1) on top\n"
     "  part stud = cyl(0.01, 0.02)\n  attach stud to:seats\n}\n",
     "E-SORT"),
    # A region port offered as a joint `to:` target (ratified 2026-08-01,
    # DECISIONS.md): a region determines a centre FRAME but no motion axis — no
    # default pivot/axis is sound. Project it explicitly: `to:(<port> @ center)`.
    # `spin` auto-loops its DOF with no period (`_desugar_spins`) — state one
    # explicitly so this fixture stays a clean single-code E-SORT boundary and
    # does not also trip W-ANIM-PERIOD.
    ("joint_to_region_port",
     "plate = shape {\n  part wall = box((-0.2,-0.2,-0.025), (0.2,0.2,0.025))\n"
     "  surface top = planar(normal: (0, 0, 1)) on wall\n"
     "  anchor pad = top @ (0.2..0.4, 0.3..0.7)\n"
     "  joint swing = spin wall to:pad -> a: angle in 0..6.28 rest: 0\n"
     "  animate a loop period: 2\n}\n",
     "E-SORT"),
    # W1 (seating §D.1): a port names a BOUNDED patch — a closed shell has
    # ∂F = ∅, so a seat has no rim to press. Refused at the anchor declaration.
    ("anchor_port_closed_shell",
     "w = shape {\n  part ball = sphere(0.5)\n  anchor whole = ∂ ball\n}\n",
     "E-CAP"),
    # ---- finish / relief STATEMENT-validation family + charted-mark host gates ----
    # (`check_finish` / `check_relief` / `_inf_charted_embed`; surfaced by the
    # fuzz_sem finish/relief lever. Each was unported to sem.rs until 2026-07-24.)
    # `finish … uv:<mode>` outside box/triplanar/generated/chart → E-DELIM
    # (`check_finish`, checker.py 4738). A distinct delimiter site from `animate`'s.
    ("finish_uv_bad_mode",
     's = shape {\n  part b = cube((1, 1, 1))\n'
     '  finish b with:material(name: "m") uv:wobble\n}\n',
     "E-DELIM"),
    # a non-positive relief depth LITERAL → E-CONSTR (`check_relief`, checker.py
    # 4680); relief raises/recesses BY depth, so 0 / negative is ill-posed.
    ("relief_depth_nonpositive",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  surface m = (disc(0.2) on top) @ (0.5, 0.5)\n"
     "  emboss m depth:-0.1\n}\n",
     "E-CONSTR"),
    # a relief depth that reads an ANIMATED param → E-ANIM (`check_relief`,
    # checker.py 4689); relief is a topology change, not an animation channel. The
    # param drives a rigid `move` too, so the animate reaches an output (no
    # W-ANIM-DEAD) — the E-ANIM is the relief-depth site specifically.
    ("relief_depth_animated",
     "s = shape {\n  param r: distance in 0.01..1 = 0.2\n"
     "  part b = cube((1, 1, 1)) |> move((r, 0, 0))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  surface m = (disc(0.2) on top) @ (0.5, 0.5)\n"
     "  emboss m depth:r\n  animate r loop period: 1\n}\n",
     "E-ANIM"),
    ("animate_twice",
     "s = shape {\n  param turn: angle in 0..tau = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint spin_tip = hinge tip to:(axis(segment((3, 0, 0), (3, 0, 1)))) -> b = turn\n"
     "  joint swing = hinge arm to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in 0..3 rest: 0\n"
     "  animate swing once period: 2\n  animate swing over 2.4..0 once period: 1\n  animate a over 0..1 once period: 1\n"
     "  animate turn loop period: 2\n  animate turn over 0..1 once period: 1\n}\n",
     "E-ANIM"),
    ("animate_twice_in_a_clip",
     "s = shape {\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  joint swing = hinge arm to:(axis(segment((0, 0, 0), (0, 0, 1)))) -> a: angle in 0..3 rest: 0\n"
     "  clip out = { animate swing once period: 2 }\n"
     "  clip back = {\n    animate swing over 2.4..0 once period: 1\n    animate a over 0..1 once period: 1\n  }\n}\n",
     "E-ANIM"),
    ("loadout_outside_the_range",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q = 2]\n}\n",
     "E-ARG"),
    ("loadout_of_no_option",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [n = 3]\n}\n",
     "E-ARG"),
    ("loadout_with_no_value",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q]\n}\n",
     "E-ARG"),
    ("loadout_over_a_range",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q over 0..1]\n}\n",
     "E-ARG"),
    ("loadout_that_reads_a_param",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q = 0.1 * n]\n}\n",
     "E-ARG"),
    ("loadout_of_no_param",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [base = 1]\n}\n",
     "E-NAME"),
    ("loadout_param_twice",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q = 0, q = 1]\n}\n",
     "E-ARG"),
    ("loadout_of_a_vector",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q = (0, 1)]\n}\n",
     "E-SORT"),
    ("loadout_with_one_name",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [q = 0]\n  loadout p = [q = 1]\n}\n",
     "E-NAME"),
    ("loadout_with_the_name_default",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout default = [q = 0]\n}\n",
     "E-NAME"),
    ("loadout_into_an_instance",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  param n: count in <2, 4> = 2\n  part base = map(count: n) of { i: index -> cube(1 + q) |> move((3 * i, 0, 0)) }\n"
     "  loadout p = [base.q = 0]\n}\n",
     "E-NAME"),
    ("rangeset_of_a_coupled_joint",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [push]\n}\n",
     "E-NAME"),
    ("rangeset_of_no_joint",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [nothing]\n}\n",
     "E-NAME"),
    ("rangeset_axis_twice",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [swing, a]\n}\n",
     "E-ARG"),
    ("rangeset_outside_the_range",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [q over 0..2]\n}\n",
     "E-ARG"),
    ("rangeset_of_a_vector",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [q = (0, 1)]\n}\n",
     "E-SORT"),
    ("rangeset_with_one_name",
     "s = shape {\n  param q: ratio in 0..1 = 0\n  part base = cube(1)\n  part arm = cube(0.2) |> move((2, 0, 0))\n"
     "  part tip = cube(0.1) |> move((3, 0, 0))\n  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b = q\n  rangeset p = [q]\n  rangeset p = [a]\n}\n",
     "E-NAME"),
    ("sequence_step_with_no_end",
     "s = shape {\n  part arm = cube(0.2)\n  part tip = cube(0.1) |> move((3, 0, 0))\n"
     "  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0\n"
     "  clip out = { animate swing once period: 1 }\n  clip idle = { animate push loop period: 1 }\n  sequence q = [out, idle]\n}\n",
     "E-ANIM"),
    ("sequence_in_a_sequence",
     "s = shape {\n  part arm = cube(0.2)\n  part tip = cube(0.1) |> move((3, 0, 0))\n"
     "  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0\n"
     "  clip out = { animate swing once period: 1 }\n  clip idle = { animate push loop period: 1 }\n  sequence q = [out]\n  sequence r = [q]\n}\n",
     "E-ANIM"),
    ("sequence_of_no_clip",
     "s = shape {\n  part arm = cube(0.2)\n  part tip = cube(0.1) |> move((3, 0, 0))\n"
     "  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0\n"
     "  clip out = { animate swing once period: 1 }\n  clip idle = { animate push loop period: 1 }\n  sequence q = [out, back]\n}\n",
     "E-NAME"),
    ("sequence_with_the_name_of_a_clip",
     "s = shape {\n  part arm = cube(0.2)\n  part tip = cube(0.1) |> move((3, 0, 0))\n"
     "  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0\n"
     "  clip out = { animate swing once period: 1 }\n  clip idle = { animate push loop period: 1 }\n  sequence q = [out]\n  sequence idle = [out]\n}\n",
     "E-NAME"),
    ("sequence_that_jumps",
     "s = shape {\n  part arm = cube(0.2)\n  part tip = cube(0.1) |> move((3, 0, 0))\n"
     "  joint swing = hinge arm to:(axis((0, 0, 1))) -> a: angle in 0..2 rest: 0\n"
     "  joint push = slide tip to:(segment((0, 0, 0), (1, 0, 0))) -> b: ratio in 0..1 rest: 0\n"
     "  clip out = { animate swing once period: 1 }\n  clip idle = { animate push loop period: 1 }\n  sequence q = [out, { animate push once period: 1 }, { animate a once period: 1 }]\n}\n",
     "W-ANIM-JUMP"),
    # `left.swing`: a joint of the shape in a part
    ("member_of_no_part",
     _ARMS + "  rangeset q = [lft.swing]\n}\n",
     "E-NAME"),
    ("member_of_no_joint",
     _ARMS + "  rangeset q = [left.swng]\n}\n",
     "E-NAME"),
    ("member_that_is_a_param",
     _ARMS + "  animate left.reach once period: 1\n}\n",
     "E-NAME"),
    ("member_that_follows",
     _ARMS + "  animate left.dip once period: 1\n}\n",
     "E-NAME"),
    ("member_outside_the_range",
     _ARMS + "  rangeset q = [left.swing over 0..120°]\n}\n",
     "E-ARG"),
    ("member_two_times",
     _ARMS + "  rangeset q = [left.swing, left.swing = 0]\n}\n",
     "E-ARG"),
    # a relief whose ultimate host is a Surface-shell PART → E-CAP (`check_relief`
    # `_relief_host_part`, checker.py 4665); a boolean against an open shell is
    # degenerate. (`I-DOUBLE-SIDED` on the flat part is advisory, not an E-/W-.)
    ("relief_host_surface_shell",
     "s = shape {\n  part sh = quad(2, 2)\n"
     "  surface top = planar(normal: (0, 0, 1)) on sh\n"
     "  surface m = (disc(0.2) on top) @ (0.5, 0.5)\n"
     "  emboss m depth:0.1\n}\n",
     "E-CAP"),
    # a charted mark whose `on` host is a WHOLE Solid (not a face) → E-SORT
    # (`_inf_charted_embed`, checker.py 496). A distinct E-SORT site from the
    # mount-host / arg-sort cases.
    ("mark_on_whole_solid",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface m = (disc(0.2) on b) @ (0.5, 0.5)\n}\n",
     "E-SORT"),
    # a charted mark whose `on` host is a non-Surface (a Path) → E-SORT
    # (`_inf_charted_embed`, checker.py 500).
    ("mark_on_nonsurface_host",
     "s = shape {\n  surface m = (disc(0.2) on arc((0, 0, 0), 1, 0, 1)) @ (0.5, 0.5)\n}\n",
     "E-SORT"),
    # a mark takes a flat shape, and an outline (a Path) has no inside → E-SORT
    # (`_inf_mark`)
    ("mark_shape_is_a_path",
     "s = shape {\n  part p = cyl(1, 1)\n"
     "  surface t = planar(normal: (0, 0, 1)) on p\n"
     "  surface m = (circle(0.1) |> rotz(1)) on t @ (0.5, 0.5)\n}\n",
     "E-SORT"),
    # a charted mark whose `on` host is a CLOSED shell (`∂ solid`) → E-CAP
    # (`_inf_charted_embed`, checker.py 503); no single chart. Distinct site from
    # the mount closed-shell E-CAP.
    ("mark_on_a_curved_selector",
     "s = shape {\n  part b = cone(0.4, 0.8)\n"
     "  surface m = disc(0.1) on (conical(axis: (0,0,1)) on b) @ center\n}\n",
     "E-CAP"),
    ("layout_of_marks_on_a_curved_selector",
     "s = shape {\n  part b = sphere(0.4)\n  surface f = spherical on b\n"
     "  surface m = grid(rows: 1, cols: 2, spread: (0.3..0.7, 0.5..0.5)) on f of { disc(0.05) }\n}\n",
     "E-CAP"),
    ("mark_on_closed_shell",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface sh = ∂ b\n"
     "  surface m = (disc(0.2) on sh) @ (0.5, 0.5)\n}\n",
     "E-CAP"),
    # E-ARG (arity / unknown channel / positional-where-named / enum-word slot)
    # material/texture channels use the GLUED-call form here so the fixture parses
    # under BOTH front ends (the post-freeze parser attaches named args only via a
    # glued paren; the bare `material key:val` form is pre-freeze-only).
    ("material_bare", "d = material\n", "E-ARG"),
    ("texture_bare", "d = texture\n", "E-ARG"),
    ("material_positional", "d = material((1,1,1))\n", "E-ARG"),
    ("material_unknown_chan", "d = material(shininess:0.5)\n", "E-ARG"),
    ("texture_unknown_chan", "d = texture(image:\"x.png\", bogus:1)\n", "E-ARG"),
    ("texture_no_source", "d = texture(scale:2)\n", "E-ARG"),
    ("texture_both_source", "d = texture(image:\"x.png\", pattern:checker)\n", "E-ARG"),
    ("texture_unknown_pattern", "d = texture(pattern:zigzag)\n", "E-ARG"),
    ("texture_pitch_nonpositive", "d = texture(pattern:checker, pitch:0)\n", "E-ARG"),
    ("texture_scale_and_pitch", "d = texture(pattern:checker, scale:2, pitch:0.5)\n", "E-ARG"),
    ("texture_range_not_pair", "d = texture(pattern:noise, range:(0.1,0.2,0.3))\n", "E-ARG"),
    # R10: the old `colour` keys are refused, naming the new spelling
    ("material_old_key_base_color", "d = material(base_color:(1,0,0))\n", "E-ARG"),
    ("texture_old_key_colors", "d = texture(pattern:checker, colors:[(1,0,0),(0,0,1)])\n", "E-ARG"),
    # `pattern(kind, scale:|pitch:)` — the raw [0,1] field constructor
    ("pattern_colours", "d = pattern(wave, scale:8, colours:[(1,0,0),(0,0,1)])\n", "E-ARG"),
    ("pattern_range", "d = pattern(wave, scale:8, range:(0.2,0.4))\n", "E-ARG"),
    ("pattern_no_kind", "d = pattern(scale:8)\n", "E-ARG"),
    ("pattern_two_kinds", "d = pattern(wave, noise, scale:8)\n", "E-ARG"),
    ("pattern_unknown_kind", "d = pattern(swirl, scale:8)\n", "E-ARG"),
    ("pattern_kind_not_a_name", "d = pattern(8, scale:8)\n", "E-SORT"),
    ("pattern_scale_and_pitch", "d = pattern(noise, scale:2, pitch:0.5)\n", "E-ARG"),
    ("pattern_pitch_nonpositive", "d = pattern(noise, pitch:0)\n", "E-ARG"),
    ("prim_arity_short", "d = cyl(1)\n", "E-ARG"),
    ("strut_profile", "d = shape {\n  let a = ring(count: 3, radius: 1)\n"
     "  part p = connect(a, a) with strut(sphere(0.05))\n}\n", "E-ARG"),
    ("strut_of_a_call", "d = shape {\n  let a = ring(count: 3, radius: 1)\n"
     "  part p = connect(a, a) with strut(cyl(0.02, 0.06))\n}\n", "E-ARG"),
    ("strut_of_a_named_call", "d = shape {\n  let a = ring(count: 3, radius: 1)\n"
     "  let v = cyl(0.02, 0.06)\n  part p = connect(a, a) with strut(v)\n}\n", "E-ARG"),
    ("connect_with_no_strut", "d = shape {\n  let a = ring(count: 3, radius: 1)\n"
     "  part p = connect(a, a) with cyl(0.05, 1)\n}\n", "E-ARG"),
    ("prim_unknown_named", "d = cyl(radius:1, height:2, bogus:3)\n", "E-ARG"),
    ("combinator_bad_key", "d = ring(count:6, wibble:2)\n", "E-ARG"),
    ("radial_gap_hint", "d = radial(count:6, gap:2)\n", "E-ARG"),
    # A bare `grid` (no `on` host) is a 2-D rows×cols lattice — a literal
    # 3+-tuple `gap:` has no third axis to price (TODO "bare grid SILENTLY
    # DROPS the z of gap:"). ARITY, not value: refused even though z is 0.9
    # here. Guards the distinct arg-SHAPE gate from `combinator_bad_key`
    # (arg NAME) above.
    ("bare_grid_3tuple_gap",
     "s = shape {\n  part b = grid(rows:2, cols:2, gap:(0.3, 0.3, 0.9)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    # TODO decision 2 — the CHARTED sibling of the bare-grid gap arity fix
    # (RESEARCH.md "an arg-arity silent-truncation bug hides in TWO places,
    # not one"). A charted `grid`'s chart is a 2-D domain (χ:[0,1]²→Frame,
    # §3.8) — a 3+-tuple `gap:` has no third axis to price, UNCONDITIONALLY
    # (unlike the bare-grid z slot, a chart never gains a third axis).
    ("charted_grid_3tuple_gap",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  part g = grid(rows:2, cols:2, gap:(0.3, 0.3, 0.9)) on top of { cube(0.05) }\n}\n",
     "E-ARG"),
    # `at:` anchors a charted combinator's (u,v) — same 2-D-domain reasoning,
    # for EVERY charted head (grid/linear/ring/radial).
    ("charted_at_3tuple",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  part g = grid(rows:2, cols:2, gap:(0.1, 0.1), at:(0.5, 0.5, 0.9)) on top of { cube(0.05) }\n}\n",
     "E-ARG"),
    # A charted `linear` walks ONE axis (u) — a 3+-tuple `offset:`/`gap:`/
    # `spread:` has no axis for the extra component(s).
    ("charted_linear_3tuple_offset",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  part g = linear(count:3, offset:(0.3, 0.9, 0.9)) on top of { cube(0.05) }\n}\n",
     "E-ARG"),
    # AF-499: a vector is no range, and a call has one spacing.
    ("charted_linear_vector_step",
     "s = shape {\n  let g = (1, 0)\n  part a = linear(count: 3, gap: g) on (quad(4, 1)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    ("charted_two_spacings",
     "s = shape {\n  part a = linear(3, 1, spread: 0.2) on (quad(4, 1)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    ("charted_linear_ratio_step",
     "s = shape {\n  part a = linear(count: 3, gap: 10%) on (quad(4, 1)) of { cube(0.05) }\n}\n",
     "E-SORT"),
    ("charted_grid_one_band",
     "s = shape {\n  part a = grid(rows: 2, cols: 3, spread: 0.1..0.9) on (quad(4, 1)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    ("charted_grid_vector_band",
     "s = shape {\n  part a = grid(rows: 2, cols: 3, spread: ((0.1, 0.9), 0.2)) on (quad(4, 1)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    ("bare_grid_band",
     "s = shape {\n  part a = grid(rows: 2, cols: 3, gap: 1..5) of { cube(0.05) }\n}\n",
     "E-ARG"),
    # `inset` frames a 2-D rect (w, h) on the mounted face — same family,
    # `size:` has no third axis either.
    ("inset_size_3tuple",
     "s = shape {\n  part b = cube((0.6, 0.6, 0.1))\n"
     "  part h = b |> inset(size:(0.4, 0.3, 0.9)) on (planar(normal: (0, 0, 1)))\n}\n",
     "E-ARG"),
    # STRICT-VECTOR-ARITY decision 3 (DECISIONS.md 2026-07-29): a 2-tuple bare
    # `at:` (grid/linear/ring/radial, no `on` host) is now REFUSED — AMENDS
    # the prior bare-at:/spread: slice's choice to honour it as (x,y,0), which
    # was justified ONLY by the general `_v3`/`.v3()` fill law this slice
    # removes. Distinct site from `charted_at_3tuple` above (that's the
    # CHARTED at:'s 3+-tuple gate; this is bare at:'s 2-tuple gate).
    ("bare_at_2tuple",
     "s = shape {\n  part b = grid(rows:2, cols:2, gap:(1, 1), at:(3, 4)) of { cube(0.05) }\n}\n",
     "E-ARG"),
    # STRICT-VECTOR-ARITY decision 4 (DECISIONS.md 2026-07-29): a literal
    # tuple at a slot `_PRIM_ARG_SORT`/`prim_arg_spec` types as a 3-vector
    # (box min:/max:, cube size:) must be EXACTLY 3 components — `_v3`/
    # `.v3()` no longer pads/truncates a short/long tuple.
    # AF-118: a `fn` or a shape that needs its own value each time has no end.
    ("endless_fn", "fn f(n: Scalar): Scalar = g(n) + 1\nfn g(n: Scalar): Scalar = f(n: n - 1)\n",
     "E-CONSTR"),
    ("endless_shape", "leg = shape {\n  part a = cube(1)\n  part b = leg() |> move((1, 0, 0))\n}\n",
     "E-CONSTR"),
    # AF-54: a name of a member has the type of the member
    ("attach_named_axis_port", "leg = shape {\n  part p = cube(0.1)\n  anchor pin = axis(segment((0, 0, 0), "
     "(0, 0, 1)))\n}\nx = shape {\n  part a = leg()\n  part q = cube(0.1)\n  let v = a.pin\n  attach q to:v\n}\n",
     "E-DOF"),
    # AF-60: the names in `at:` and `roll:` of an `attach` resolve, and `at:` is a pair
    ("attach_at_center", "x = shape {\n  part b = cube(1)\n  surface top = planar(normal: (0, 0, 1)) on b\n  part q = cube(0.2)\n  attach q to:top at:center\n}\n", "E-ARG"),
    ("attach_at_number", "x = shape {\n  part b = cube(1)\n  surface top = planar(normal: (0, 0, 1)) on b\n  part q = cube(0.2)\n  attach q to:top at:0.5\n}\n", "E-ARG"),
    ("attach_at_unknown", "x = shape {\n  part b = cube(1)\n  surface top = planar(normal: (0, 0, 1)) on b\n  part q = cube(0.2)\n  attach q to:top at:(0.5, half)\n}\n", "E-NAME"),
    ("attach_roll_unknown", "x = shape {\n  part b = cube(1)\n  surface top = planar(normal: (0, 0, 1)) on b\n  part q = cube(0.2)\n  attach q to:top at:(0.5, 0.5) roll:half\n}\n", "E-NAME"),
    ("vec_slot_arity_box_min", "d = box(min:(0,0), max:(1,1,1))\n", "E-ARG"),
    # STRICT-VECTOR-ARITY decision 5 (DECISIONS.md 2026-07-29): `scatter`'s
    # `scale:` is documented as a (lo, hi) PAIR — a 3rd+ component used to be
    # silently dropped (the same truncation family as the bare-grid gap bug).
    ("scatter_scale_3tuple",
     "s = shape {\n  part b = cube((1, 1, 1))\n"
     "  surface top = planar(normal: (0, 0, 1)) on b\n"
     "  part g = scatter(count:4, scale:(0.5, 1.5, 2.0)) on top of { cube(0.05) }\n}\n",
     "E-ARG"),
    ("pipe_op_positional", "d = panel(cube(1), 0.2)\n", "E-ARG"),
    ("transform_arity", "d = cube(1) |> rotate(0.5)\n", "E-ARG"),
    ("math1_arity", "d = cos(1, 2)\n", "E-ARG"),
    ("math2_arity", "d = min(1)\n", "E-ARG"),
    ("bezier_arity", "e = bezier(0, 0, 1)\n", "E-ARG"),
    # NB: the `facing:` / `at:` enum-word E-ARG is verified by a sem.rs unit test,
    # not a boundary fixture — the only spelling that parses under BOTH front ends
    # (`SEL(facing:…) on X`) detaches the `on` host in the PRE-freeze parser, adding
    # a spurious E-SORT that breaks the single-code boundary contract. The `cap`
    # glued form (`cap(host, at:…)`) stays clean, so it remains a boundary.
    ("cap_at_enum", "d = cap(cyl(1,2), at:middle)\n", "E-ARG"),
    ("polyline_one_point", "d = polyline[(0,0,0)]\n", "E-ARG"),
    ("polyline_not_list", "d = polyline((0,0,0), (1,1,1))\n", "E-ARG"),
    # Seating plan (agent-plans/2026-07-31-seating-and-frame-consumers.md) §G
    # step 1: `place` poses its FrameSet argument (`pos[0]`) — the chart that
    # made those frames is already gone, so an `on` clause is accepted by the
    # grammar and read by nothing → E-ARG (checker.py ~6040).
    ("place_on_s",
     "s = shape {\n  let frames: FrameSet = ring(count:4, radius:0.05)\n"
     "  part studs = place(frames) on (planar(normal:(0,0,1)) on cube((1,1,1))) "
     "of { cube(0.1) }\n}\n",
     "E-ARG"),
    # Seating plan §G step 2 (RATIFIED 2026-08-01): `map` binds a value per
    # index, not a chart coordinate — it has no chart layout to define, so an
    # `on` clause is refused BEFORE the mark/mount checks run → E-ARG
    # (checker.py ~5991).
    ("map_on_s",
     "s = shape {\n  part cyls = map(4) on "
     "(planar(normal:(0,0,1)) on cube((1,1,1))) of { cube(0.1) }\n}\n",
     "E-ARG"),
    # E-CALL (a non-callable binding applied to positional arguments). The GLUED
    # `a(2)` form parses under BOTH front ends; the corpus's own E-CALL
    # (`parts_drawer`'s `height-wall`) is a PRE-freeze unspaced-minus reparse the
    # frozen grammar eliminates, so it can't be a corpus-reproduced verdict — the
    # rule is pinned here (common-subset) and by sem.rs unit tests instead.
    ("noncallable_applied", "a = cube(1)\nd = a(2)\n", "E-CALL"),
    # E-SHADOW-HEAD / W-NAME-CONST / W-RESULT-NAME (binding-name rules). A
    # CALLABLE binding may not take a head's name (E-SHADOW-HEAD, RATIFIED by
    # Alex 2026-10-21): a `fn`, a `shape`, a `let` that holds a fn, a parameter
    # that receives one. Another form named after a head is not callable and
    # stays CLEAN. A member named a constant / the block-result keyword wins in
    # scope, so the built-in stops meaning what a reader expects (W-).
    ("let_holding_a_fn_named_after_head",
     "fn big(r: Distance): Solid = sphere(r)\nlet cube = big\n"
     "s = shape {\n  part p = cube(1)\n}\n",
     "E-SHADOW-HEAD"),
    ("body_let_holding_a_fn_named_after_head",
     "s = shape {\n  fn big(r: Distance): Solid = sphere(r)\n  let hull = big\n"
     "  part p = hull(1)\n}\n",
     "E-SHADOW-HEAD"),
    ("fn_arg_receiving_a_fn_named_after_head",
     "fn big(r: Distance): Solid = sphere(r)\nfn apply(cube: Solid): Solid = cube(1)\n"
     "s = shape {\n  part a = apply(big)\n}\n",
     "E-SHADOW-HEAD"),
    ("closure_arg_receiving_a_fn_named_after_head",
     "fn big(r: Distance): Solid = sphere(r)\nfn small(r: Distance): Solid = cyl(r, r)\n"
     "s = shape {\n  part a = map([big, small]) of { cube -> cube(1) }\n}\n",
     "E-SHADOW-HEAD"),
    ("fn_named_after_transform_head",
     "fn move(a: Solid, v: Vec3): Solid = a\ns = shape {\n  part b = cube(1) |> move((0, 0, 1))\n}\n",
     "E-SHADOW-HEAD"),
    ("fn_arg_named_after_head_receiving_a_number",
     "fn post(scale: Distance): Solid = cyl(0.1, 0.4) |> scale(scale)\n"
     "s = shape {\n  part b = post(2)\n}\n",
     "CLEAN"),
    # An easing word at an Ease position is its curve, whatever binding has that
    # name (RATIFIED by Alex 2026-10-21); W-EASE-WORD names the binding the word
    # does not read. A non-easing name in `ease:` reads its binding, CLEAN.
    ("ease_word_beside_let_of_its_name",
     "let quad = 0.3\ns = shape {\n  param k: angle in 0..1 = 0.5\n"
     "  part p = cube(0.1) |> rotz(k)\n  animate k loop period: 2 ease: quad.out\n}\n",
     "W-EASE-WORD"),
    ("ease_word_piped_beside_anchor_of_its_name",
     "s = shape {\n  param k: angle in 0..1 = 0.5\n  part p = cube(0.1) |> rotz(k)\n"
     "  anchor back = planar(normal: (0, 0, -1)) on p\n"
     "  animate k loop period: 2 ease: (back.out |> clamp(0, 1))\n}\n",
     "W-EASE-WORD"),
    ("ease_word_in_then_beside_ease_let",
     "let sine: Ease = bezier(0.1, 0, 0.2, 1)\ns = shape {\n  param k: angle in 0..1 = 0.5\n"
     "  part p = cube(0.1) |> rotz(k)\n  animate k loop period: 2 ease: then(sine, linear)\n}\n",
     "W-EASE-WORD"),
    ("ease_binding_with_a_non_easing_name",
     "let tame: Ease = back.out |> clamp(0, 1)\ns = shape {\n  param k: angle in 0..1 = 0.5\n"
     "  part p = cube(0.1) |> rotz(k)\n  animate k loop period: 2 ease: tame\n}\n",
     "CLEAN"),
    ("shadow_operator_head",
     "s = shape {\n  fn hull(a: Solid): Solid = a\n  part b = hull(cube(1))\n}\n",
     "E-SHADOW-HEAD"),
    ("shadow_head_by_shape",
     "hull = shape {\n  part s = sphere(0.2)\n}\nd = shape {\n  part a = hull()\n}\n",
     "E-SHADOW-HEAD"),
    ("shadow_head_by_block_fn",
     "fn mk(): Solid = {\n  fn cube(s: Distance): Solid = sphere(s)\n  result cube(1)\n}\n"
     "d = shape {\n  part a = mk()\n}\n",
     "E-SHADOW-HEAD"),
    ("part_named_head_captures_nothing",
     "s = shape {\n  part hull = cube(1)\n  part b = hull([cube(0.5)])\n}\n", "CLEAN"),
    ("anchor_named_head_captures_nothing",
     "s = shape {\n  part b = cube(1)\n"
     "  anchor clamp = frame(origin: (0, 0, 0.5), normal: (0, 0, 1), up: (0, 1, 0))\n}\n",
     "CLEAN"),
    ("let_named_head_captures_nothing",
     "let cube = 0.2\ns = shape {\n  part p = sphere(cube)\n}\n", "CLEAN"),
    ("arg_named_head_captures_nothing",
     "fn f(hull: Distance): Solid = cyl(hull, 0.2)\ns = shape {\n  part b = f(0.3)\n}\n",
     "CLEAN"),
    ("block_let_named_head_captures_nothing",
     "fn f(h: Distance): Solid = {\n  let ring = cyl(0.1, h)\n  result ring\n}\n"
     "s = shape {\n  part b = f(0.5)\n}\n",
     "CLEAN"),
    ("shadow_const_name",
     "s = shape {\n  param phi: angle = 0\n  part b = cube(1)\n}\n", "W-NAME-CONST"),
    ("shadow_result_keyword", "s = shape {\n  part result = cube(1)\n}\n", "W-RESULT-NAME"),
    # W-RANGE (a param/DOF domain endpoint outside its kind's natural band, or a
    # material unit-ratio channel outside [0,1]). Param fixtures also emit the
    # advisory I-UNUSED-PARAM, which the isolation filter allows (info row).
    ("range_ratio_out_of_band",
     "s = shape {\n  param r: ratio in -1..0 = 0\n  part b = cube(1)\n}\n", "W-RANGE"),
    ("range_length_degenerate",
     "s = shape {\n  param w: length in 0..0.5 = 0.1\n  part b = cube(1)\n}\n", "W-RANGE"),
    ("range_material_unit_chan", "d = material(roughness:2.0)\n", "W-RANGE"),
    ("range_material_color", "d = material(base_colour:(2, 0, 0))\n", "W-RANGE"),
    # W-DOF-UNITS (a slide/travel DOF whose units can't be read off the driver).
    # Two variants: an UNDECIDABLE driver (an opaque coupled expression → build
    # with the historic default) and a TYPED-BUT-RAILLESS kind (a kind that isn't
    # `ratio`/`distance`/`length`, so it carries no rail units). The rail is a bare
    # `segment` (a translation Path) so no spurious E-SORT clouds the single code.
    ("dof_units_undecidable",
     "s = shape {\n  param phase: angle in 0..1 = 0.5\n  part b = cyl(1, 2)\n"
     "  anchor pin = segment((0,0,0), (1,0,0))\n"
     "  joint sw = slide b to:pin -> t = sin(phase)\n}\n", "W-DOF-UNITS"),
    ("dof_units_railless_kind",
     "s = shape {\n  part b = cyl(1, 2)\n"
     "  anchor pin = segment((0,0,0), (1,0,0))\n"
     "  joint sw = slide b to:pin -> t: angle in 0..1\n}\n", "W-DOF-UNITS"),
    # E-DOF-DRIVER (a follower joint whose coupled driver reads another joint's
    # DOF NAME). A joint keeps its DOF in a namespace of its own, so the value
    # environment never binds that name: the follower used to freeze at rest and
    # only the evaluator said so (DECISIONS.md, "The checker refuses an unbound
    # DOF-name driver"). This case replaces the retired `dof_frozen_probe` corpus
    # asset, which pinned the freeze the checker now refuses.
    ("dof_driver_names_sibling_dof",
     "s = shape {\n  part hub = cyl(1, 2)\n  part vane = box((0,0,0), (1, 0.1, 0.1))\n"
     "  anchor ax = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint turn = hinge hub to:ax -> drive: angle in 0..tau\n"
     "  joint follow = hinge vane on turn to:ax -> a = drive\n}\n", "E-DOF-DRIVER"),
    # a joint and its DOF can have one name; `on scan` names the joint
    ("dof_name_is_the_joint_name",
     "s = shape {\n  part hub = cyl(1, 2)\n  part arm = cube(1)\n"
     "  anchor ax = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint scan = hinge hub to:ax -> scan: angle in 0..1 rest: 0\n"
     "  joint tilt = hinge arm on scan to:ax -> pitch: angle in 0..1 rest: 0\n}\n", "CLEAN"),
    ("dof_name_of_the_joint_in_a_size",
     "s = shape {\n  part hub = cyl(1, 2)\n"
     "  anchor ax = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint scan = hinge hub to:ax -> scan: ratio in 0..1 rest: 0\n"
     "  part post = cyl(1, 2 + scan)\n}\n", "E-DOF-DRIVER"),
    # the other half (AF-302): the size of a part reads a DOF name.
    ("dof_name_in_a_size",
     "s = shape {\n  part hub = cyl(1, 2)\n"
     "  anchor ax = axis(segment((0,0,0), (0,0,1)))\n"
     "  joint turn = hinge hub to:ax -> q: ratio in 0..1 rest: 0\n"
     "  part post = cyl(1, 2 + q)\n}\n", "E-DOF-DRIVER"),
    # W-REVOLVE-FLAT (a `revolve` whose profile is FLAT in the spin plane —
    # revolving it directly lathes a flat washer). The centred case (a bare
    # `disc`/`sector` on the axis) earns the warning; the off-axis KNOWN-offset
    # band is the improvement advisory I-REVOLVE-BAND, and a z-bearing `polygon`
    # is instead left to the HARD E-POLYGON-FLAT — the program is already
    # refused for that profile, so no advisory piles on (both pinned by sem.rs
    # unit tests instead).
    ("revolve_flat_disc", "d = disc(1) |> revolve(tau)\n", "W-REVOLVE-FLAT"),
    ("revolve_flat_sector", "d = sector(1, 0, pi / 2) |> revolve(tau)\n", "W-REVOLVE-FLAT"),
    # `bevel` of a flat region has no effect (AF-95)
    ("bevel_flat_region", "d = quad(1) |> bevel(0.1) |> extrude(0.1)\n", "W-BEVEL-FLAT"),
    # `hull(a, b)` is `hull([a, b])` (AF-94)
    ("fill_closed_catmull",
     "s = shape {\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n"
     "  part p = fill(catmull([a, (0, 1, 0), (-1, 0, 0), a])) |> extrude(0.1)\n}\n", "CLEAN"),
    ("fill_rim_of_a_disc",
     "s = shape {\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n"
     "  part p = fill(∂ (disc(1))) |> extrude(0.1)\n}\n", "CLEAN"),
    ("fill_ends_from_a_param",
     "s = shape {\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n"
     "  part p = fill(polyline([a, (0, 1, 0), (1, w, 0)])) |> extrude(0.1)\n}\n", "CLEAN"),
    ("fill_open_polyline",
     "s = shape {\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n"
     "  part p = fill(polyline([a, (0, 1, 0), (-1, 0, 0)])) |> extrude(0.1)\n}\n", "E-CAP"),
    ("fill_segment_in_a_pipe",
     "s = shape {\n  param w: distance in 0..2 = 0\n  let a = (1, 0, 0)\n"
     "  part p = segment(a, (0, 0, 0)) |> fill |> extrude(0.1)\n}\n", "E-CAP"),
    ("hull_two_args", "d = hull(cube(1), sphere(1))\n", "CLEAN"),
    ("hull_no_args", "d = hull()\n", "E-ARG"),
    # `hull` (op-sem §3.6): the text decides between a flat region and a solid, and a
    # value without points is refused. `extrude` reads the sort.
    ("hull_flat_moved_in_the_plane",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), disc(1) |> move((w, 0, 0))]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_one_level_above_zero",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1) |> move((0, 0, 0.5)), disc(1) |> move((w, 0, 1 - 0.5))]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_level_below_zero",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1) |> move((0, 0, -0.5)), (1, w, -0.5)]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_turned_and_scaled",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(w), quad(1) |> rotz(0.3) |> scale(w)]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_2d_points",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([(0, 0), (1, 0), (0, w)]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_closed_path",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(circle(1)) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_weld",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(weld([disc(1), disc(1) |> move((1, 0, 0))])) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_radial",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(radial(6, w) of { disc(0.1) }) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_map",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(map(4) of { i: index -> disc(0.1) |> move((i, 0, 0)) }) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_linear",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(linear(4, (w, 0, 0)) of { disc(0.1) }) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_an_arc",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), arc((0, 0, 0), 2, 0, 1)]) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_hull",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(hull([disc(1), disc(1) |> move((1, 0, 0))])) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_flat_a_name",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(ends) |> extrude(0.1)\n}\n", "CLEAN"),
    ("hull_stated_flat",
     "fn slot(a: Surface): Surface = hull(a, a |> move((1, 0, 0)), flat: true)\n"
     "s = shape {\n  param w: distance in 0..2 = 1\n"
     "  part a = slot(disc(0.2) |> rotx(1)) |> extrude(0.1)\n"
     "  part b = disc(1) |> move((0, 0, w)) |> hull((3, 0, w), flat: true) |> extrude(0.1)\n}\n",
     "CLEAN"),
    ("hull_stated_solid", "d = hull(disc(1), flat: false) |> extrude(0.1)\n", "E-SORT"),
    ("hull_flat_is_a_word", "d = hull(disc(1), flat: 1)\n", "E-ARG"),
    ("hull_no_other_argument", "d = hull(disc(1), ruled: true)\n", "E-ARG"),
    ("hull_solid_a_param_is_the_height",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), disc(1) |> move((0, 0, w))]) |> extrude(0.1)\n}\n", "E-SORT"),
    ("hull_solid_two_levels",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), disc(1) |> move((0, 0, 1))]) |> extrude(0.1)\n}\n", "E-SORT"),
    ("hull_solid_a_tilt",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), disc(1) |> rotx(0.4)]) |> extrude(0.1)\n}\n", "E-SORT"),
    ("hull_solid_a_solid_in_the_list",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([disc(1), cube(1)]) |> extrude(0.1)\n}\n", "E-SORT"),
    ("hull_solid_a_point_off_the_plane",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([(0, 0, 0), (1, 0, 0), (0, 1, w)]) |> extrude(0.1)\n}\n", "E-SORT"),
    ("hull_solid_a_column",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(linear(4, (0, 0, w)) of { disc(0.1) }) |> extrude(0.1)\n}\n", "E-SORT"),
    # a reserved head with no realizer says so
    ("superfrustum_is_not_built", "s = shape {\n  part a = superfrustum(1)\n}\n", "E-UNBUILT"),
    ("field_is_retired", "s = shape {\n  part a = field(sphere(1))\n}\n", "E-NAME"),
    ("mesh_is_not_built", "s = shape {\n  part a = mesh(sphere(1))\n}\n", "E-UNBUILT"),
    # a weight is in kg/m³ and more than nothing
    ("a_density_in_kg_per_m3", "s = shape {\n  part a = cube(1)\n  finish a with: material(density: 510)\n}\n", "CLEAN"),
    ("a_density_in_g_per_cm3", "s = shape {\n  part a = cube(1)\n  finish a with: material(density: 7.85)\n}\n", "W-RANGE"),
    ("a_density_of_nothing", "s = shape {\n  part a = cube(1)\n  finish a with: material(density: 0)\n}\n", "E-ARG"),
    # a setting that the cells of `dist:` do not read
    *((f"cells_{n}", f"s = shape {{\n  part a = cube(1)\n  part b = a |> ({op})\n}}\n", code) for n, op, code in (
        ("by_count", "fracture(count: 8)", "CLEAN"),
        ("by_axis", "fracture(nx: 3, gap: 0.01)", "CLEAN"),
        ("poisson", "fracture(dist: poisson, count: 8, seed: 2)", "CLEAN"),
        ("count_of_a_grid", "fracture(dist: grid, count: 8)", "E-ARG"),
        ("seed_of_a_grid", "fracture(dist: grid, nx: 2, seed: 8)", "E-ARG"),
        ("axis_of_voronoi", "fracture(dist: voronoi, nx: 3)", "E-ARG"),
        ("axis_of_poisson", "fracture(dist: poisson, nz: 3)", "E-ARG"),
        ("count_and_axis", "fracture(count: 8, ny: 3)", "E-ARG"),
        ("panel_by_count", "panel(count: 8) on (planar(normal: (0, 0, 1)) on a)", "CLEAN"),
        ("panel_count_and_rows", "panel(count: 8, rows: 3) on (planar(normal: (0, 0, 1)) on a)", "E-ARG"),
        ("panel_rows_of_voronoi", "panel(dist: voronoi, rows: 3) on (planar(normal: (0, 0, 1)) on a)", "E-ARG"))),
    # the pieces of a break
    *((f"break_{n}", "s = shape {\n  let c = cube(1)\n  part a = cube(1)\n  part b = c |> move((2, 0, 0))\n"
       f"  part d = disc(1) |> move((0, 0, 3))\n  {line}\n}}\n", code) for n, line, code in (
        ("of_a_part", "break a with: fracture(count: 3)", "CLEAN"),
        ("of_a_list", "break [a, b] with: fracture(nx: 2, gap: 0.01)", "CLEAN"),
        ("with_no_setting", "break a with: fracture()", "CLEAN"),
        ("of_a_let", "break c with: fracture(count: 3)", "E-ARG"),
        ("with_a_solid", "break a with: fracture(b, count: 3)", "E-ARG"),
        ("with_a_bevel", "break a with: bevel(0.1)", "E-ARG"),
        ("with_a_wrong_setting", "break a with: fracture(pieces: 3)", "E-ARG"),
        ("with_a_setting_not_read", "break a with: fracture(count: 3, nx: 2)", "E-ARG"),
        ("two_times", "break [a, a] with: fracture(count: 3)", "E-ARG"),
        ("of_a_sheet", "break d with: fracture(count: 3)", "E-SORT"),
        ("map_over_pieces", "part m = map(c |> fracture(count: 3)) of { p: Solid -> p }", "E-ARG"))),
    # what fills a part, under the look
    *((f"inside_{n}", "s = shape {\n  let pine = material(density: 510)\n  let skin = material(metallic: 1, inside: pine)\n"
       f"  part a = cube(1)\n  {line}\n}}\n", code) for n, line, code in (
        ("by_the_clause", "finish a with: skin inside: pine", "CLEAN"),
        ("on_a_face_gives_the_look", "finish (faces(a)) with: skin", "CLEAN"),
        ("of_a_face", "finish (faces(a)) with: skin inside: pine", "E-ARG"),
        ("of_a_list_of_parts", "part b = cube(1) |> move((3, 0, 0))\n  finish [a, b] with: skin inside: [pine, pine]", "CLEAN"),
        ("of_a_face_in_a_list", "finish [a, (faces(a))] with: skin inside: pine", "E-ARG"),
        ("under_an_inside", "finish a with: pine inside: skin", "E-ARG"),
        ("under_an_inside_key", "finish a with: material(inside: skin)", "E-ARG"),
        ("with_a_density", "finish a with: material(density: 510, inside: pine)", "E-ARG"),
        ("of_a_number", "finish a with: skin inside: 3", "E-SORT"))),
    # a bare vector is a position or a direction, so a transform of it has no one meaning
    ("a_transform_of_a_point",
     "s = shape {\n  let v: Point = (0.3, 0, 0) |> move((0, 0, 1))\n"
     "  part a = cube(0.1) |> move(v)\n}\n", "E-SORT"),
    ("a_scale_of_a_number", "s = shape {\n  let v = 3 |> scale(2)\n  part a = cube(v)\n}\n", "E-SORT"),
    # a plain copy has no part name beside the parts of a shape (AF-231)
    ("a_cycle_of_a_shape_and_a_solid",
     "u = shape {\n  part b = cube(0.1)\n}\ns = shape {\n  let k = u() |> move((0, 0, 1))\n"
     "  part a = ring(count: 4, radius: 1) of [k, cube(0.1)]\n}\n", "E-SORT"),
    ("a_cycle_of_two_shapes",
     "u = shape {\n  part b = cube(0.1)\n}\nv = shape {\n  part c = sphere(0.1)\n}\n"
     "s = shape {\n  part a = ring(count: 4, radius: 1) of [u, v() |> rotz(1)]\n}\n", "CLEAN"),
    ("square_and_plane_name_their_size",
     "s = shape {\n  part a = square(size: 2) |> extrude(0.1)\n"
     "  part b = plane(size: 2) |> move((0, 0, 1)) |> extrude(0.1)\n}\n", "CLEAN"),
    # a retired head names its replacement
    ("skin_is_retired",
     "s = shape {\n  part a = skin([circle(1), circle(0.5) |> move((0, 0, 1))])\n}\n", "E-NAME"),
    ("hull_of_a_number",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull([cube(1), 3])\n}\n", "E-SORT"),
    ("hull_of_a_frame",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(frame(origin: (0, 0, 1), normal: (0, 0, 1)))\n}\n", "E-SORT"),
    ("hull_of_a_frame_set",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(ring(5, 1))\n}\n", "E-SORT"),
    ("hull_of_a_halfspace",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(halfspace(normal: (0, 0, 1)))\n}\n", "E-CAP"),
    ("hull_of_two_halfspaces",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(halfspace(normal: (0, 0, 1)) ∩ halfspace(normal: (1, 0, 0)))\n}\n", "E-CAP"),
    ("hull_of_a_face_of_a_solid",
     "s = shape {\n  param w: distance in 0..2 = 1\n  let ends = [disc(1), disc(1) |> move((1, 0, 0))]\n"
     "  part a = hull(planar(normal: (0, 0, 1)) on cube(1))\n}\n", "E-CAP"),
    # the default `up` of a pivot turns the part (AF-138)
    ("seat_turn", "d = shape {\n  part a = cube(1)\n  joint j = hinge a to:pivot((0, 0, 0.2)) "
     "-> q: angle in 0..1 rest: 0\n}\n", "W-SEAT-TURN"),
    # a surplus or a missing operand (AF-96)
    ("disc_two_args", "d = disc(1, 2)\n", "E-ARG"),
    ("segment_three_points", "d = segment((0,0,0), (0,0,1), (1,1,1))\n", "E-ARG"),
    ("group_two_args", "d = group(cube(1), cube(2))\n", "E-ARG"),
    ("extrude_two_heights", "d = quad(1) |> extrude(1, 2)\n", "E-ARG"),
    ("bridge_one_arg", "d = bridge(cube(1))\n", "E-ARG"),
    ("boundary_two_args", "d = ∂ (quad(1), quad(2))\n", "E-ARG"),
    # W-CONST (a param pinned to a single value isn't a search variable — steer
    # to `let`). Both domain shapes: a one-element choice set, and a continuous
    # range whose bounds resolve equal. Param-statement only (a joint DOF domain
    # does not get this one — `check_joint` calls `check_param_domain` directly,
    # bypassing `check_param`'s W-CONST branch). Also emits the advisory
    # I-UNUSED-PARAM, allowed by the isolation filter (info row).
    ("const_single_value_range",
     "s = shape {\n  param a: angle in 1..1 = 1\n  part b = cube(1)\n}\n", "W-CONST"),
    ("const_one_element_choice",
     "s = shape {\n  param a: angle in <0.5> = 0.5\n  part b = cube(1)\n}\n", "W-CONST"),
    # W-EASE (a literal bezier control-point TIME, x1/x2, outside [0,1] — should
    # stay monotonic).
    ("ease_control_point_out_of_band", "e = bezier(1.5, 0, 1, 1)\n", "W-EASE"),
    # E-POLYGON-FLAT (a `polygon` point with a non-zero/non-literal z — REFUSED,
    # since `polygon` lays points in the XY plane and forces z to 0, so such a
    # point cannot have meant what it says. Promoted from W-POLYGON-FLAT
    # 2026-07-31 — a literal `(x,y,0)` or a bare 2-tuple stays legal). The
    # parenthesized list form parses under both front ends (the bare
    # `polygon [...]` glued-space form is PRE-freeze-only for the frozen
    # grammar's call syntax).
    ("polygon_dropped_z", "d = polygon([(0,0,1),(1,0,0),(0,1,0)])\n", "E-POLYGON-FLAT"),
    # W-FRAMESET-PART (a part whose sort is a FrameSet — a bare `ring`/`grid`/
    # `radial`/`linear` makes POSES, no geometry, so it renders nothing).
    ("frameset_part_ring",
     "s = shape {\n  part b = ring(count:6, radius: 1)\n}\n", "W-FRAMESET-PART"),
    # W-PATH-PART (a part whose sort is a Path — an outline renders to zero
    # geometry). Two message variants pinned as separate boundary fixtures: the
    # outline→Surface sibling steer (`circle`→`disc`, `rect`→`quad`) and the
    # generic no-sibling nudge (`polyline`).
    ("path_part_circle_sibling",
     "s = shape {\n  part b = circle(1)\n}\n", "W-PATH-PART"),
    ("path_part_rect_sibling",
     "s = shape {\n  part b = rect(1, 2)\n}\n", "W-PATH-PART"),
    # named clips: `clip NAME = { animate … }`
    ("clip_one_joint_two_clips", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip open = { animate go once period: 1 }\n  clip shut = { animate go over 1..0 once period: 1 }\n}\n", "CLEAN"),
    ("clip_word_is_free", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  param clip: angle in 0..1 = 0\n  part d = cube(1) |> rotz(clip) |> move((0, 0, 3))\n  clip clip = { animate clip once period: 1 }\n}\n", "CLEAN"),
    ("clip_name_loop", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip loop = { animate go once period: 1 }\n}\n", "E-NAME"),
    ("clip_name_twice", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate go once period: 1 }\n  clip a = { animate t once period: 1 }\n}\n", "E-NAME"),
    ("clip_and_outside_joint", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate go once period: 1 }\n  animate q loop period: 1\n}\n", "E-ANIM"),
    ("clip_and_outside_param", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate t once period: 1 }\n  animate t loop period: 1\n}\n", "E-ANIM"),
    ("clip_and_another_outside", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate go once period: 1 }\n  animate t loop period: 1\n}\n", "CLEAN"),
    ("clip_bad_name_inside", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate nope once period: 1 }\n}\n", "E-NAME"),
    ("clip_lcm_inside", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = {\n    animate go loop period: 1.1\n    animate t loop period: 3.4\n  }\n}\n", "I-ANIM-LCM"),
    ("clip_lcm_across", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = { animate go loop period: 1.1 }\n  clip b = { animate t loop period: 3.4 }\n}\n", "CLEAN"),
    ("clip_lcm_once", "s = shape {\n  part b = cube(1)\n  part c = cube(1) |> move((3, 0, 0))\n"
     "  param t: angle in 0..1 = 0\n"
     "  joint go = hinge b to:(axis((0, 0, 1))) -> q: angle in 0..1 rest: 0\n"
     "  joint by_t = hinge c to:(axis((0, 0, 1))) -> r = 0.5 * t\n"
     "  clip a = {\n    animate go once period: 1.1\n    animate t loop period: 3.4\n  }\n}\n", "CLEAN"),
    # the case of a kind has no meaning (AF-457)
    ("param_kind_any_case", "s = shape {\n  param x: RATIO in 0..2 = 1\n  part b = cube(1 + x)\n}\n", "W-RANGE"),
    ("dof_kind_any_case", "s = shape {\n  part b = cube(1)\n"
     "  joint go = slide b to:(segment((0, 0, 0), (1, 0, 0))) -> s: Ratio in 0..1\n"
     "  animate go pingpong period: 2\n}\n", "CLEAN"),
    ("dof_kind_unknown", "s = shape {\n  part b = cube(1)\n"
     "  joint go = slide b to:(segment((0, 0, 0), (1, 0, 0))) -> s: wibble in 0..1\n"
     "  animate go pingpong period: 2\n}\n", "E-SORT"),
    ("dof_kind_unknown_hinge", "s = shape {\n  part b = cube(1)\n"
     "  joint go = hinge b to:(axis(segment((0, 0, 0), (1, 0, 0)))) -> s: velocity in 0..1\n"
     "  animate go pingpong period: 2\n}\n", "E-SORT"),
    ("dof_domain_of_choices", "s = shape {\n  part b = cube(1)\n"
     "  joint go = slide b to:(segment((0, 0, 0), (1, 0, 0))) -> s: ratio in <0, 1>\n"
     "  animate go pingpong period: 2\n}\n", "E-SORT"),
    # a part whose value is no geometry (`vocab.part_error`)
    ("part_number", "s = shape {\n  part b = 2\n}\n", "E-SORT"),
    ("part_material", "let steel: Material = material(metallic: 1)\ns = shape {\n  part b = steel\n}\n",
     "E-SORT"),
    ("part_place", "s = shape {\n  part b = point((0, 0, 1))\n}\n", "E-SORT"),
    ("part_list", "s = shape {\n  part b = [cube(1), sphere(1)]\n}\n", "E-SORT"),
    ("part_group_of_numbers", "s = shape {\n  part b = map(count: 3) of { i: index -> i * 0.1 }\n}\n",
     "E-SORT"),
    ("part_scalar_of_a_fn", "fn n(a: Scalar): Scalar = a\ns = shape {\n  part b = n(2)\n}\n", "E-SORT"),
    ("part_no_known_sort", "fn n(a: Scalar) = cube(a)\ns = shape {\n  part b = n(2)\n}\n", "CLEAN"),
    ("path_part_polyline_generic",
     "s = shape {\n  part b = polyline([(0,0,0),(1,0,0)])\n}\n", "W-PATH-PART"),
    # I-ANIM-LCM (declared animate periods whose common seamless loop blows up:
    # T = lcm(periods) exceeds 4× the longest channel). Two animated JOINT-DOF
    # channels with incommensurate literal periods {1.6, 3} → lcm 24 s > 4×3 =
    # 12 s. Joint-DOF channels are exempt from W-ANIM-MULTI / W-ANIM-DEAD, so no
    # unrelated E-/W- code co-fires (the I-MOUNT advisory is info-only, allowed).
    # INFO-tier, not WARN: a deliberate slow precession is a legitimate idle with
    # no declaration to name it (retiered per DECISIONS.md "Zero-lint is an
    # achievable goal" — its only prior escape was a blanket `# aitna-ignore`).
    ("anim_lcm_incommensurate_periods",
     "s = shape {\n  part drum = cyl(0.5, 0.5)\n"
     "  part lid = cyl(0.5, 0.1) |> move((0, 0, 0.3))\n"
     "  anchor ax = axis(segment((0, 0, 0), (0, 0, 1)))\n"
     "  joint spin = hinge drum to:ax -> a: angle in 0..tau\n"
     "  joint tilt = hinge lid to:ax -> b: angle in 0..tau\n"
     "  animate spin loop period: 1.6\n"
     "  animate tilt loop period: 3\n}\n", "I-ANIM-LCM"),
    # W-ANIM-MULTI (two+ animated params that each hand-drive a rigid TRANSFORM,
    # not a joint — the renderer composes only ONE transform channel per pass).
    # Both params drive a rotation on one part; the two periods are COMMENSURATE
    # (both 1 → loop 1) so no I-ANIM-LCM co-fires — only W-ANIM-MULTI among the
    # implemented codes. (Joint-DOF channels are exempt, which is why the LCM
    # fixture above stays clean of this one.)
    ("anim_multi_two_transforms",
     "s = shape {\n  param a: angle in 0..tau = 0\n  param b: angle in 0..tau = 0\n"
     "  part body = cube(1) |> rotz(a) |> rotx(b)\n"
     "  animate a loop period: 1\n  animate b loop period: 1\n}\n", "W-ANIM-MULTI"),
    # W-ANIM-DEAD (a param channel that reaches NO output — never referenced by any
    # part/anchor/joint/transform, so the animation is a silent no-op). The param
    # `spin` is declared and animated but the sole part ignores it. (The sibling
    # DEAD-JOINT W-ANIM-DEAD — animating an attach-overridden joint — inherently
    # co-fires W-REL-OVERRIDE, so it can't be a single-code boundary; it's pinned by
    # a sem.rs unit test instead.)
    ("anim_dead_param_unref",
     "s = shape {\n  param spin: angle in 0..tau = 0\n  part b = cube(1)\n"
     "  animate spin loop period: 1\n}\n", "W-ANIM-DEAD"),
    # AF-304: `animate` with the name of a DOF moves the one free joint that has it. Two
    # joints, or a coupled DOF, are refused; a param or a joint of that name comes first,
    # and I-ANIM-NAME names the joint that does not move.
    ("anim_dof_name",
     "s = shape {\n  part hub = cyl(1, 2)\n"
     "  joint turn = hinge hub to:axis(segment((0,0,0), (0,0,1))) -> q: angle in 0..1 rest: 0\n"
     "  animate q loop period: 1\n}\n", "CLEAN"),
    ("anim_dof_name_of_two_joints",
     "s = shape {\n  part hub = cyl(1, 2)\n  part vane = cube(1) |> move((3, 0, 0))\n"
     "  joint turn = hinge hub to:axis(segment((0,0,0), (0,0,1))) -> q: angle in 0..1 rest: 0\n"
     "  joint flap = hinge vane to:axis(segment((3,0,0), (3,0,1))) -> q: angle in 0..1 rest: 0\n"
     "  animate q loop period: 1\n}\n", "E-NAME"),
    ("anim_dof_name_coupled",
     "s = shape {\n  param grip: angle in 0..1 = 0\n  part hub = cyl(1, 2)\n"
     "  joint turn = hinge hub to:axis(segment((0,0,0), (0,0,1))) -> q = 2 * grip\n"
     "  animate q loop period: 1\n}\n", "E-NAME"),
    ("anim_param_with_the_name_of_a_dof",
     "s = shape {\n  param q: angle in 0..1 = 0\n  part hub = cyl(1, 2)\n"
     "  part vane = cube(1) |> rotz(q)\n"
     "  joint turn = hinge hub to:axis(segment((0,0,0), (0,0,1))) -> q: angle in 0..1 rest: 0\n"
     "  animate q loop period: 1\n}\n", "I-ANIM-NAME"),
    ("anim_param_that_its_dof_follows",
     "s = shape {\n  param q: angle in 0..1 = 0\n  part hub = cyl(1, 2)\n"
     "  joint turn = hinge hub to:axis(segment((0,0,0), (0,0,1))) -> q = q\n"
     "  animate q loop period: 1\n}\n", "CLEAN"),
    # E-NAME via `animate` (a channel naming neither a param nor a joint DOF). Kept
    # distinct from the name-resolution E-NAME fixtures — this one exercises the
    # `check_animate` name gate specifically.
    ("anim_name_undeclared",
     "s = shape {\n  part b = cube(1)\n  animate nope loop period: 1\n}\n", "E-NAME"),
    # E-ANIM (a size that moves under an operation that makes other triangles). A size
    # of a primitive on its own is a motion that a GLB holds, as morph targets.
    ("anim_feeds_geometry",
     "s = shape {\n  param r: length in 0.1..1 = 0.5\n  part p = sphere(r) ∪ cube(0.2)\n"
     "  animate r loop period: 1\n}\n", "E-ANIM"),
    ("anim_moves_a_size",
     "s = shape {\n  param r: length in 0.1..1 = 0.5\n  let c = quad(r, 1) |> round(0.1 * r)\n"
     "  part p = loft([c, disc(r) |> move((0, 0, 1))])\n"
     "  animate r loop period: 1\n}\n", "CLEAN"),
    ("anim_moves_an_operand",
     "s = shape {\n  param r: length in 0.1..1 = 0.5\n  let b = sphere(1) |> move((r, 0, 0))\n"
     "  part p = cube(1) ∪ b\n  animate r loop period: 1\n}\n", "E-ANIM"),
    ("anim_rounds_a_solid",
     "s = shape {\n  param r: length in 0.1..1 = 0.5\n  part p = cube(r) |> round(0.01)\n"
     "  animate r loop period: 1\n}\n", "E-ANIM"),
    ("anim_moves_a_count",
     "s = shape {\n  param n: count in 3..9 = 5\n  part p = prism(n, 1, 1)\n"
     "  animate n loop period: 1\n}\n", "E-ANIM"),
    # W-DETACH (a param `move`-driving a REPLICATED assembly — the whole limb, mount
    # and all, slides off the body). `mirror(<solid>)` yields geometry (not a bare
    # frameset, so no W-FRAMESET-PART co-fires) and is a replication head.
    ("anim_detach_move_replicated",
     "s = shape {\n  param slip: length in 0..1 = 0.2\n"
     "  part legs = mirror(axis:x) of { sphere(1) |> move((slip, 0, 0)) }\n"
     "  animate slip loop period: 1\n}\n", "W-DETACH"),
    # I-RIG (the same replicated-assembly hand-drive, but a ROTATION instead of a
    # translation — it renders, but the rig can't carry it; only the info notice,
    # no E-/W- co-fire).
    ("anim_rig_rot_replicated",
     "s = shape {\n  param swing: angle in 0..tau = 0\n"
     "  part legs = mirror(axis:x) of { sphere(1) |> rotz(swing) }\n"
     "  animate swing loop period: 1\n}\n", "I-RIG"),
    # E-CONSTR (`_check_timebase`: a period:/rate: literal ≤ 0). A negative literal
    # is `Unary(neg, Num)`, NOT a bare `Num`, so `check_anim_timebase`'s literal-Num
    # gate skips it — no W-ANIM-LCM co-fires. The channel is a JOINT DOF (exempt
    # from W-ANIM-MULTI/DEAD), so only E-CONSTR among the E-/W- rows.
    ("anim_period_negative",
     "s = shape {\n  part drum = cyl(0.5, 0.5)\n"
     "  anchor ax = axis(segment((0,0,0),(0,0,1)))\n"
     "  joint spin = hinge drum to:ax -> a: angle in 0..tau\n"
     "  animate spin loop period: -1\n}\n", "E-CONSTR"),
    # E-SORT via `_check_over_domain` (`animate … over <dom>` needs a RANGE — a
    # vector operand is a loud E-SORT). `a` drives a rotz (reaches output, rigid,
    # not replicated) so no other animate row co-fires; `over (1,2,3)` is the sole
    # defect.
    ("anim_over_nonrange_vec",
     "s = shape {\n  param a: angle in 0..tau = 0\n"
     "  part b = cube(1) |> rotz(a)\n"
     "  animate a loop over (1,2,3) period: 1\n}\n", "E-SORT"),
    # E-ANIM via `_check_timebase` (period: and rate: are mutually exclusive —
    # rate = 1/period). Both given on one channel; `check_anim_timebase` prefers
    # period so no LCM co-fires.
    ("anim_period_and_rate",
     "s = shape {\n  param a: angle in 0..tau = 0\n"
     "  part b = cube(1) |> rotz(a)\n"
     "  animate a loop period: 1 rate: 1\n}\n", "E-ANIM"),
    # W-REL-OVERRIDE (same-part attach then joint — the joint replaces the attach
    # seat, so the attach is dead code). The attach seats on a `point` frame
    # (clean, no E-DOF) and the hinge on an `axis` anchor (its rotational port);
    # both relations target part `w`, so the resolution loop marks the earlier
    # attach dead. reactor_lid pins the corpus reproduction of this same code.
    ("rel_override_joint_replaces_attach",
     "s = shape {\n  part w = cyl(0.5, 0.2)\n"
     "  anchor seat = point((0, 0, 1))\n"
     "  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n"
     "  attach w to:seat\n"
     "  joint sw = hinge w to:pin -> a: angle in 0..tau\n}\n", "W-REL-OVERRIDE"),
    # E-RESEAT (attach-replaces-attach is a HARD error — placement is single-
    # valued, a silently-dead second seat is the ordering trap). Two `attach w`
    # on the same clean `point` frame.
    ("rel_reseat_two_attaches",
     "s = shape {\n  part w = cyl(0.5, 0.2)\n"
     "  anchor seat = point((0, 0, 1))\n"
     "  attach w to:seat\n  attach w to:seat\n}\n", "E-RESEAT"),
    # E-REL-OVERRIDE (an attach would replace a live joint `j1` that another joint
    # `j2` rides via `on j1` — replacing it would orphan the dependent chain, so
    # it is blocked). j1 seats part `w`; j2 (part `w2`) rides it; the later
    # `attach w` is the blocked override.
    ("rel_blocked_attach_over_ridden_joint",
     "s = shape {\n  part w = cyl(0.5, 0.2)\n  part w2 = cyl(0.3, 0.1)\n"
     "  anchor seat = point((0, 0, 1))\n"
     "  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n"
     "  joint j1 = hinge w to:pin -> a: angle in 0..tau\n"
     "  joint j2 = hinge w2 on j1 to:pin -> c: angle in 0..tau\n"
     "  attach w to:seat\n}\n", "E-REL-OVERRIDE"),
    # E-REL-AMBIG (a surviving attach whose target frame is derived from TWO host
    # parts — `frame(a @ center, normal: b @ center)` unions hosts {a, b}, so there is no single
    # clear parent). The `I-ARRAY` info row co-fires but is advisory.
    #
    # NOT boundary-able (pinned by sem.rs unit tests instead): E-REL-CSG co-fires
    # E-SORT (the CSG host is a Solid where a surface is wanted); the multi-seat
    # E-RESEAT needs surviving by:-joints; W-REL-STAMP needs an `of {…}` body
    # combinator, whose surface syntax has NO common subset (the reference parses
    # `place seat of {…}` (space-form) but the Rust front end wants the glued
    # `place(seat) of {…}` — and each REJECTS the other's spelling).
    ("rel_ambig_frame_two_hosts",
     "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  part w = cube(1)\n"
     "  attach w to: frame(a @ center, normal: b @ center)\n}\n", "E-REL-AMBIG"),
    # E-REL-CYCLE (two surviving attaches whose single-host parents form a loop:
    # a parents to b, b parents to a). Each `frame(part)` resolves to exactly one
    # host, so `attach_parent` is {a: b, b: a} — an acyclic-membership violation.
    ("rel_cycle_two_attaches",
     "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n"
     "  attach a to: frame(b @ center)\n  attach b to: frame(a @ center)\n}\n", "E-REL-CYCLE"),
    # W-REL-OPAQUE (a surviving attach whose target has NO direct host but exactly
    # one host reachable through an opaque user function — membership won't carry
    # through the wrapper). `wrap(a)` hides host `a` behind a user fn.
    ("rel_opaque_userfn_wrapper",
     "s = shape {\n  fn wrap(x: Solid) = frame(x @ center)\n  part a = cube(1)\n"
     "  part w = cube(1)\n  attach w to: wrap(a)\n}\n", "W-REL-OPAQUE"),
    # W-WHERE-REST (`check_where_rest` 2643 + `_scalar_folder` 2352): a `where`
    # constraint that folds to FALSE at the param defaults — the shape built by
    # default sits outside its own declared design space. `w` defaults to 0.8 so
    # `w < 0.5` folds to False. A `ratio in 0..1` domain is the natural band (no
    # W-RANGE co-fire), and `w` drives geometry (no other row).
    ("where_false_at_default",
     "s = shape {\n  param w: ratio in 0..1 = 0.8\n  where w < 0.5\n"
     "  part b = cube(w)\n}\n", "W-WHERE-REST"),
    # I-TRAVEL-SEG (`check_travel_seg` 2544 + `_static_aabb` 2426 + pathmath): a
    # rigid `part` (a box spanning 0.4 ALONG its local-Z travel direction) rides a
    # `travel` joint on a full-circle arc (r=0.4). The path's tangent turns well
    # past 10° within the part's footprint over the whole loop, so the one-frame
    # travel joint would cut the curve as a rigid chord. Only I-TRAVEL-SEG fires
    # (an INFO row, no E-/W-). Sharp-corner and non-static-part cases don't fire —
    # those NEGATIVES are guarded by the Rust cleanliness test, not a fixture.
    ("travel_seg_rigid_on_arc",
     "bend_rider = shape {\n  param drive: ratio in 0..1 = 0\n"
     "  part cleat = box((-0.05, -0.05, -0.2), (0.05, 0.05, 0.2))\n"
     "  joint run = travel cleat to:arc((0, 0, 0), 0.4, 0, 2 * pi) -> t = drive\n}\n",
     "I-TRAVEL-SEG"),
    # I-MOUNT (`suggest_joint_mounts`, checker.py 2854): two hinge joints on
    # SEPARATE parts (`base`, `arm`) whose `to:` axes both derive from the shared
    # `origin` anchor — authored as a connected assembly, yet the joints sit in
    # disjoint `of` subtrees with no `on` threading, so they won't move together.
    # Only the info row (I-LABEL-NAME advisory co-fires; no E-/W-).
    ("mount_shared_dependency_split_subtrees",
     "s = shape {\n  part base = cyl(0.5, 0.2)\n"
     "  part arm = box((-0.1, -0.1, 0), (0.1, 0.1, 0.6))\n"
     "  anchor origin = point((0, 0, 0))\n"
     "  anchor pin_a = axis(segment(origin, (0, 0, 1)))\n"
     "  anchor pin_b = axis(segment(origin, (0, 1, 0)))\n"
     "  joint ja = hinge base to:pin_a -> a: angle in 0..tau\n"
     "  joint jb = hinge arm to:pin_b -> b: angle in 0..tau\n}\n",
     "I-MOUNT"),
    # I-CARRY (`suggest_carry`, checker.py 2908): a part (`flag`) is a moved copy
    # of the joint-moving target (`hub`) but sits OUTSIDE the resolved membership
    # chain (no `attach`/`joint` seat), so the rig won't ride it — it depends on
    # `hub` only through coordinates. Sole diagnostic.
    ("carry_part_depends_on_moving_target",
     "s = shape {\n  part hub = cyl(0.5, 0.2)\n"
     "  part flag = hub |> move((1, 0, 0))\n"
     "  anchor pin = axis(segment((0, 0, 0), (0, 0, 1)))\n"
     "  joint spin = hinge hub to:pin -> a: angle in 0..tau\n}\n",
     "I-CARRY"),
    # ---- D9 port-spelling law (checker.py 3540-3846) ----
    # Four of the six D9 codes have a COMMON-SUBSET spelling (parses under BOTH the
    # pre-freeze reference and the post-freeze Rust front end) that emits the target
    # code ALONE. The other two — E-PORT-PLACED (needs a `Frame`-sorted closure
    # binder, a sort the frozen grammar discards) and E-PORT-VARIANT (needs an
    # `of [list]` variant cycle, whose surface syntax is parser-disjoint) — are
    # pinned by sem.rs unit tests instead. E-REL-SUBJECT's joint sites (`by:` mount
    # subject, instance-call subject) are also parser/verdict-disjoint (a malformed
    # joint subject reparses a trailing `-> dof` as a phantom `animate`, so the
    # verdict co-fires W-ANIM-DEAD — both front ends agree, but it isn't single-code);
    # its attach site below is the clean common-subset spelling for the CODE.
    #
    # E-REL-SUBJECT: an attach subject that is neither a Name nor a Call (a `.`
    # field read mints nothing wired to the relation graph).
    ("rel_subject_attach_field",
     "s = shape {\n  part a = cube(1)\n  anchor seat = point((0,0,1))\n"
     "  attach a.b to:seat\n}\n", "E-REL-SUBJECT"),
    # E-PORT-DEFAULT: a `to:` shape-dotted read off a FRESH default instance
    # (`pylon` is a shape, `pylon.foot` mints a throwaway `pylon` — stale).
    ("port_default_to_shape_dotted",
     "pylon = shape {\n  part p = cyl(1,2)\n  anchor foot = point((0,0,0))\n}\n"
     "s = shape {\n  part b = cube(1)\n  attach b to:pylon.foot\n}\n", "E-PORT-DEFAULT"),
    # E-PORT-MISSING (plain): a bare `by:` naming a port the subject lacks (a prim
    # part declares none).
    ("port_missing_bare_by",
     "s = shape {\n  part b = cube(1)\n  anchor seat = point((0,0,1))\n"
     "  attach b to:seat by:nope\n}\n", "E-PORT-MISSING"),
    # E-PORT-MISSING (read): `inst.port` in a value, a port that the instance lacks.
    ("port_missing_read",
     "arm = shape {\n  part p = cube(1)\n  anchor tip = frame(origin: (0,0,1), normal: (0,0,1))\n}\n"
     "s = shape {\n  part a = arm()\n  part b = cube(0.2)\n  attach b to:a.nope\n}\n", "E-PORT-MISSING"),
    # E-CONSTR: a literal that no param of the kind can have (AF-398).
    ("param_count_default_fraction", "s = shape {\n  param n: count = 2.5\n  part a = cube(0.5 * n)\n}\n", "E-CONSTR"),
    ("param_bool_default_two", "s = shape {\n  param lit: bool = 2\n  part a = cube(1 + lit)\n}\n", "E-CONSTR"),
    # E-ARG: an `of` that is no block and no list (AF-428).
    ("of_a_name", "w = shape {\n  part b = cube(1)\n}\ns = shape {\n"
     "  part a = linear(count: 2, offset: (2,0,0)) of w\n}\n", "E-ARG"),
    ("map_of_a_list", "s = shape {\n  part a = map(count: 2) of [cube(1), sphere(1)]\n}\n", "E-ARG"),
    # the default of a param: its sort, and a circle.
    ("param_default_solid", "s = shape {\n  param n: distance = sphere(1)\n  part a = cube(n)\n}\n", "E-SORT"),
    ("param_default_circle",
     "s = shape {\n  param n: distance = 2 * k\n  param k: distance = n\n  part a = cube(n)\n}\n", "E-CONSTR"),
    # E-NAME: a `finish` of a part that the instance lacks (AF-398).
    ("finish_member_missing",
     "red = material(base_colour: (1,0,0))\nunit = shape {\n  part body = cube(1)\n}\n"
     "s = shape {\n  part a = unit()\n  finish a.nothing with: red\n}\n", "E-NAME"),
    ("finish_list_member_missing",
     "red = material(base_colour: (1,0,0))\nunit = shape {\n  part body = cube(1)\n}\n"
     "s = shape {\n  part a = unit()\n  finish [a.body, a.nothing] with: red\n}\n", "E-NAME"),
    ("finish_list_of_members",
     "red = material(base_colour: (1,0,0))\nunit = shape {\n  part lid = cube(1)\n  part base = cube(2)\n}\n"
     "s = shape {\n  part a = unit()\n  let lid = a.lid\n  let both = [lid, a.base]\n  finish both with: red\n}\n",
     "CLEAN"),
    # E-SORT: an argument that the param of a `fn` or a shape cannot read.
    ("fn_arg_solid_for_number",
     "fn twice(n: Scalar): Scalar = 2 * n\ns = shape {\n  part a = cube(twice(sphere(1)))\n}\n",
     "E-SORT"),
    ("fn_arg_number_for_solid",
     "fn soft(s: Solid): Solid = s |> bevel(0.01)\ns = shape {\n  part a = soft(3)\n}\n", "E-SORT"),
    ("shape_arg_vec_for_number",
     "arm = shape {\n  param len: distance in 0.5..2 = 1\n  part p = cube(len)\n}\n"
     "s = shape {\n  part a = arm(len: (1,2,3))\n}\n", "E-SORT"),
    # a part of a part: `p.top.lid`, also with an array on the way
    ("finish_part_of_a_part",
     "red = material(base_colour: (1,0,0))\nlamp = shape {\n  part lid = cube(1)\n  part base = cube(2)\n}\nunit = shape {\n  part body = cube(1)\n  part top = lamp()\n  part row = linear(count: 2, offset: (3, 0, 0)) of { lamp() }\n}\n"
     "s = shape {\n  part p = unit()\n  part q = linear(count: 2, offset: (9, 0, 0)) of { unit() }\n"
     "  finish p.top.lid with: red\n  finish [q.top, q.row.base, p.row.lid] with: red\n}\n", "CLEAN"),
    ("finish_part_of_a_part_missing",
     "red = material(base_colour: (1,0,0))\nlamp = shape {\n  part lid = cube(1)\n  part base = cube(2)\n}\nunit = shape {\n  part body = cube(1)\n  part top = lamp()\n  part row = linear(count: 2, offset: (3, 0, 0)) of { lamp() }\n}\n"
     "s = shape {\n  part p = unit()\n  finish p.top.lamp with: red\n}\n", "E-NAME"),
    # a thick sheet is one piece: `cover` is a name of its side, and only `p.front` paints it
    ("finish_part_of_a_thick_sheet",
     "red = material(base_colour: (1,0,0))\ns = shape {\n  part p = quad(0.1) |> double_sided(front: cover, back: inside) |> thicken(0.002)\n"
     "  finish p.cover with: red\n}\n", "E-NAME"),
    ("finish_side_of_a_thick_sheet",
     "red = material(base_colour: (1,0,0))\ns = shape {\n  part p = quad(0.1) |> double_sided |> thicken(0.002)\n"
     "  finish p.front with: red\n}\n", "CLEAN"),
    # E-SORT: the body of a `fn` against its result. A number for a number is a conversion.
    ("fn_result_number_for_solid", "fn f(): Solid = 3\ns = shape {\n  part a = cube(1)\n}\n", "E-SORT"),
    ("fn_result_number_for_vector",
     "fn f(): Vec = 1\ns = shape {\n  part a = cube(1) |> move(f())\n}\n", "E-SORT"),
    ("fn_result_surface_for_solid",
     "fn f(): Solid = revolve(polyline([(1, 0, 0), (1, 0, 1)]))\ns = shape {\n  part a = f()\n}\n", "E-SORT"),
    ("fn_result_solid_for_group", "fn f(): Group = cube(1)\ns = shape {\n  part a = f()\n}\n", "E-SORT"),
    ("inset_size_one_number",
     "s = shape {\n  let b = cube(1)\n  part a = b |> inset(size: 0.4) on (planar(normal: (0, 0, 1)) on b)\n}\n", "E-SORT"),
    ("inset_size_a_pair",
     "s = shape {\n  let b = cube(1)\n  part a = b |> inset(size: (0.4, 0.4)) on (planar(normal: (0, 0, 1)) on b)\n}\n", "CLEAN"),
    ("fn_result_converts",
     "fn row(n: count): distance = n\nfn all(): Group = group([cube(1), cube(2)])\ns = shape {\n  part a = cube(row(2))\n  part b = all()\n}\n",
     "CLEAN"),
    # E-SORT: a word after `:` that is no sort. The case of a sort has no meaning.
    ("sort_name_unknown",
     "let tan: Colour = (1, 0.5, 0)\ns = shape {\n  part a = cube(1)\n  finish a with: material(base_colour: tan)\n}\n", "E-SORT"),
    ("sort_name_unknown_in_a_fn", "fn f(n: Foo): Solid = cube(1)\ns = shape {\n  part a = f(1)\n}\n", "E-SORT"),
    ("sort_name_in_any_case",
     "fn f(n: DISTANCE, s: solid): SOLID = s |> move((n, 0, 0))\ns = shape {\n  let k: scalar = 2\n"
     "  let a: Axis = axis((0, 0, 1))\n  part b = f(k, cube(1))\n  part c = cyl(0.1, 3) |> align(frame(origin: a.origin))\n}\n", "CLEAN"),
    ("sort_in_small_letters_is_checked", "s = shape {\n  let a: solid = 3\n  part b = cube(1)\n}\n", "E-SORT"),
    # E-CONSTR: a constant for which the function has no value.
    ("root_of_a_negative", "s = shape {\n  part a = cube(sqrt(-1))\n}\n", "E-CONSTR"),
    ("acos_beyond_one", "s = shape {\n  part a = cube(1) |> rotz(acos(1 + 1))\n}\n", "E-CONSTR"),
    ("divisor_zero", "s = shape {\n  part a = cube(1 / (2 - 2))\n}\n", "E-CONSTR"),
    ("functions_at_their_limits",
     "s = shape {\n  part a = cube(1 + sqrt(0) + acos(1) + asin(-1) + acos(-1) + mod(3, 2) / 4)\n}\n", "CLEAN"),
    # E-SORT: one number is no vector, at a call and at a default. `cube` and `scale` take both.
    ("fn_arg_number_for_vector",
     "fn f(v: Vec): Solid = cube(1) |> move(v)\ns = shape {\n  part a = f(1)\n}\n", "E-SORT"),
    ("fn_arg_count_for_vec2",
     "fn f(v: Vec2): Solid = cube(1)\ns = shape {\n  param n: count in 1..4 = 2\n  part a = f(v: n)\n}\n", "E-SORT"),
    ("fn_default_number_for_vector",
     "fn f(v: Vec3 = 1): Solid = cube(1) |> move(v)\ns = shape {\n  part a = f()\n}\n", "E-SORT"),
    ("fn_arg_vector",
     "fn f(v: Vec): Solid = cube(v) |> move(2 * v)\ns = shape {\n  part a = f((1, 1, 1))\n  part b = f(3 * (1, 1, 1))\n"
     "  part c = cube(2) |> scale(2) |> move((9, 0, 0))\n}\n", "CLEAN"),
    # E-SORT: a count is no distance. A count times a number is a plain number, and it fits a
    # distance and a count. A name for a number changes nothing.
    # E-ARG: a constant count is a whole number (AF-447). A computed one is rounded.
    ("whole_counts",
     "let half = 2.5\ns = shape {\n  let b = cube(1)\n  part a = ring(count: 5 / 2, radius: 1) of { cube(0.1) }\n"
     "  part c = map(half) of { i -> cube(0.1) }\n  part d = grid(1.5, cols: 2.4, gap: 1) of { cube(0.1) }\n"
     "  part e = prism(6.5, 1, 1)\n  part f = b |> bevel(0.1, segments: 1.5)\n  part g = ngon(sides: 5.5, radius: 1)\n"
     "  part h = b\n  break h with: fracture(count: 7.5)\n  part i = b |> fracture(nx: 1.5, ny: 2)\n"
     "  part j = b |> panel(rows: 1.5, cols: 2) on (planar(normal: (0, 0, 1)) on b)\n"
     "  part k = scatter(count: 3.5) on (planar(normal: (0, 0, 1)) on b) of { cube(0.1) }\n"
     "  part l = linear(count: 3.5) on (planar(normal: (0, 0, 1)) on b) of { cube(0.1) }\n"
     "  part m = chain(count: 2.5) of { cube(0.1) }\n"
     "  joint t = spin c to: axis((0, 0, 1)) -> q: angle in 0..1 rest: 0\n"
     "  animate q loop over 0..1 period: 2 ease: steps(4.5)\n}\n", "E-ARG"),
    ("whole_count_of_a_file_let",
     "let half = 2.5\ns = shape {\n  part a = ring(count: half, radius: 1) of { cube(0.1) }\n}\n", "E-ARG"),
    ("count_below_zero",
     "s = shape {\n  part a = ring(count: -3, radius: 1) of { cube(0.1) }\n  part b = map(2 - 4) of { i: index -> cube(i) }\n}\n",
     "E-ARG"),
    ("fn_arg_count_fraction",
     "fn row(n: count): Group = linear(count: n, offset: (1, 0, 0)) of { cube(0.1) }\n"
     "s = shape {\n  part a = row(2.5)\n  part b = row(n: -1)\n}\n", "E-ARG"),
    ("fn_default_count_fraction",
     "fn row(n: count = 2.5): Group = linear(count: n, offset: (1, 0, 0)) of { cube(0.1) }\n"
     "s = shape {\n  part a = row(3)\n}\n", "E-ARG"),
    ("count_can_have_a_fraction",
     "fn when(a: Scalar): Scalar = max(0, 1 - abs(a))\nfn half(n: count): count = n / 2\n"
     "fn row(n: count, k: index): Group = linear(count: n, offset: (1, 0, 0)) of { cube(0.1) }\n"
     "sub = shape {\n  param m: count in 1..9 = 2\n  part a = cube(m * 0.1)\n}\n"
     "s = shape {\n  param w: distance in 1..3 = 2\n  param n: count in 1..9 = 5\n  let third: count = w / 3\n"
     "  part a = linear(count: w / 0.3, offset: (0.3, 0, 0)) of { cube(0.1) }\n"
     "  part b = ring(count: n / 2, radius: 1) of { cube(0.1) }\n  part c = map(when(n)) of { i: index -> cube(0.1) }\n"
     "  part d = row(n * 0.5, w)\n  part e = sub(m: w)\n  part f = prism(n + 0.5, 1, 1)\n}\n", "E-ARG"),
    ("fn_param_with_no_whole_sort",
     "fn row(n: Scalar): Group = linear(count: 2 * n, offset: (1, 0, 0)) of { cube(0.1) }\n"
     "s = shape {\n  part a = row(3)\n}\n", "E-ARG"),
    ("whole_seeds",
     "fn part_of(x: ratio): Group = cube(1) |> fracture(count: 4, seed: x)\n"
     "s = shape {\n  param r: ratio in 0..1 = 0\n  param n: count in 1..9 = 5\n  param a: angle in 0..1 = 0\n"
     "  let block: Solid = cube(1)\n"
     "  part b = block |> fracture(count: 4, seed: r)\n  part c = block |> fracture(count: 4, seed: 0.5)\n"
     "  part d = block |> fracture(count: 4, seed: n / 2)\n  part e = block |> fracture(count: 4, seed: -1)\n"
     "  part f = block |> panel(dist: voronoi, count: 4, seed: a) on (planar(normal: (0, 0, 1)) on block)\n"
     "  part g = scatter(count: 4, seed: 2 * r) on (planar(normal: (0, 0, 1)) on block) of { cube(0.1) }\n"
     "  break b with: fracture(count: 4, seed: r)\n}\n", "E-ARG"),
    ("whole_seeds_accepted",
     "s = shape {\n  param k: index in 0..9 = 0\n  param n: count in 1..9 = 5\n  param r: ratio in 0..1 = 0\n"
     "  let block: Solid = cube(1)\n"
     "  part b = block |> fracture(count: 4, seed: k)\n  part c = block |> fracture(count: 4, seed: 2 * n + 1)\n"
     "  part d = block |> fracture(count: 4, seed: floor(9 * r))\n  part e = block |> fracture(count: 4, seed: 7)\n"
     "  part g = scatter(count: 4, seed: k + 1) on (planar(normal: (0, 0, 1)) on block) of { cube(0.1) }\n}\n", "CLEAN"),
    ("whole_components",
     "let a: Vec3 = (2, 0, 0)\nlet b: Vec3 = (3, 2.5, 0)\n"
     "fn row(n: count): Group = map(count: n) of { i: index -> cube(0.1 + i) }\n"
     "inner = shape {\n  param kind: index in 0..5 = 0\n  part p = cube(0.1 + 0.01 * kind)\n}\n"
     "s = shape {\n  param pick: Vec3 in <a, b> = a\n  param w: distance in 1..2 = 1\n  let c = (w, 2, 0)\n  let h = 2.5\n"
     "  part p1 = inner(kind: pick.y)\n  part p2 = row(b.y)\n  part p3 = row((2.5, 0, 0).x)\n  part p4 = row(c.x)\n"
     "  part p5 = row((a + 0.5 * a).x + 0.5)\n  part p6 = inner(kind: h)\n}\n", "E-ARG"),
    ("whole_components_accepted",
     "let a: Vec3 = (2, 0, 0)\nlet b: Vec3 = (3, 2.5, 0)\nlet pairs = [(2, 1.5, 0), (3, 1.5, 0)]\n"
     "fn row(n: count): Group = map(count: n) of { i: index -> cube(0.1 + i) }\n"
     "inner = shape {\n  param kind: index in 0..5 = 0\n  part p = cube(0.1 + 0.01 * kind)\n}\n"
     "s = shape {\n  param pick: Vec3 in <a, b> = a\n  param n: count in 1..5 = 2\n  let c = (n, 0.5, n + 1)\n"
     "  part p1 = inner(kind: pick.x)\n  part p2 = inner(kind: a.x)\n  part p3 = row(b.x + 1)\n  part p4 = row(c.z * 2)\n"
     "  part p5 = row((2 * a).x)\n  part p6 = row((a + c).x)\n  part p7 = row((0.5 * a).x)\n  part p8 = row(-(-c).x)\n"
     "  part p9 = map(pairs) of { v -> row(v.x) }\n}\n", "CLEAN"),
    ("whole_counts_accepted",
     "fn when(a: index, k: index): count = max(0, 1 - abs(a - k))\n"
     "fn row(n: count, k: index): Group = linear(count: n, offset: (1, 0, 0)) of { cube(0.1 * k) }\n"
     "fn pair(n: count): count = {\n  let twice = 2 * n\n  result twice - 1\n}\n"
     "s = shape {\n  param w: distance in 1..3 = 2\n  param n: count in 1..9 = 5\n  param style: choice in <0, 1, 2> = 1\n"
     "  let m = 2 * n\n  let cells: count = ceil(w / 0.3)\n"
     "  part a = linear(count: floor(w / 0.3), offset: (0.3, 0, 0)) of { cube(0.1) }\n"
     "  part b = ring(count: m - 1, radius: 1) of { i: index -> map(count: i * 2 + 1) of { j: index -> cube(0.1) |> move((0, 0, j)) } }\n"
     "  part c = ring(count: 0.1 * 30, radius: 1) of { cube(0.1) }\n  part d = prism(6.0, 1, 1)\n"
     "  part e = ring(count: 0, radius: 1) of { cube(0.1) }\n  part f = row(floor(n / 2), n - 1)\n"
     "  part g = map(when(style, 1) * cells) of { i: index -> cube(0.1) |> move((i, 0, 0)) }\n"
     "  part h = map(min(mod(n, 3), 1)) of { i: index -> cube(0.1) |> move((i, 0, 0)) }\n"
     "  part k = map(count: n > 3) of { i: index -> cube(0.1) |> move((i, 0, 0)) }\n"
     "  let shown: Scalar = when(style, 2)\n"
     "  part l = ring(count: pair(n), radius: 2) of { cube(0.1) }\n  part q = map(count: shown * n) of { cube(0.1) }\n}\n", "CLEAN"),
    ("fn_arg_count_for_distance",
     "fn rod(r: distance): Solid = cube(r)\ns = shape {\n  param n: count in 1..4 = 2\n  part a = rod(n + 1)\n}\n",
     "E-SORT"),
    ("count_times_a_number",
     "fn rod(r: distance): Solid = cube(r)\nfn row(m: count): Group = linear(count: m, offset: (1, 0, 0)) of { cube(0.1) }\n"
     "teeth = shape {\n  param m: count in 1..9 = 2\n  part t = ring(count: m, radius: 1) of { cube(0.1) }\n}\n"
     "s = shape {\n  param n: count in 1..4 = 2\n  let k = 2\n  let step: distance = 0.5\n"
     "  part a = rod(6 * n)\n  part b = rod(n * k) |> move((n / 2, 1.0 * n, n * step))\n"
     "  part c = ring(count: 2 * n, radius: 1) of { cube(0.1) }\n  part d = row(2 * n)\n"
     "  part e = grid(rows: n * k, cols: 2 * n, gap: 1) of { cube(0.1) }\n  part f = teeth(m: 2 * n)\n"
     "  part g = rod(floor(n / 2) + 1)\n  part h = map(count: 2 * n + 1) of { i: index -> cube(0.1) |> move((i, 0, 0)) }\n}\n",
     "CLEAN"),
    ("param_default_count",
     "s = shape {\n  param n: count in 1..4 = 2\n  param w: distance = n\n  part a = cube(w)\n}\n", "E-SORT"),
    ("count_in_a_vector",
     "s = shape {\n  param n: count in 1..4 = 2\n  let k = 1\n  let v = (n - k, 0, 0)\n  part a = cube(1) |> move(v)\n}\n",
     "E-SORT"),
    ("count_times_a_count",
     "s = shape {\n  param n: count in 1..4 = 2\n  part a = cube(n * n)\n}\n", "E-SORT"),
    ("count_of_max", "s = shape {\n  param n: count in 1..4 = 2\n  part a = sphere(max(n, 3))\n}\n", "E-SORT"),
    # found by `fuzz_sem` (2026-12-30): one mistake gives one message
    ("weld_operand_with_an_error",
     "s = shape {\n  part a = weld(annulus(0.5, 1), arc(1, 0, 1))\n}\n", "E-ARG"),
    ("dof_read_above_its_joint",
     "s = shape {\n  part arm = cube(1)\n  part c = cube(swing)\n"
     "  joint j = hinge arm to: axis(segment((0, 0, 0), (0, 0, 1))) -> swing: angle in 0..1\n}\n",
     "E-DOF-DRIVER"),
    # `diag_surface_gate` compares the I- rows of this one in both checkers
    ("closed_lathe_of_a_fn",
     "fn wheel(r: distance): Surface = polyline([(0, 0, 0), (r, 0, 0), (r, 0, 0.1), (0, 0, 0.1)]) |> revolve(tau)\n"
     "s = shape {\n  part a = wheel(0.5)\n}\n", "CLEAN"),
    # E-PORT-SUBJECT: a part-dotted `by:` head naming a DIFFERENT part than the
    # subject (`by:` is the subject's own mount; relative positioning is `to:`'s job).
    ("port_subject_other_part",
     "s = shape {\n  part a = cube(1)\n  part b = cube(1)\n  anchor seat = point((0,0,1))\n"
     "  attach b to:seat by:a.foot\n}\n", "E-PORT-SUBJECT"),
    # I-SEAT-TANGENT (r44, `_lint_by_face_projection`, checker.py): `by:` is
    # `<face> @ center` — the subject's own mount face collapsed to a Frame
    # before the seat inset can read its extent, so the part seats TANGENT
    # (inset 0) though `to:` names a host face too. The FIX drops the outer
    # `@ center` from `by:` (passes the face itself); that spelling is a
    # separate NEGATIVE guarded by the Rust cleanliness test, not a fixture.
    # The host is CYLINDRICAL (not planar, r44b Refinement 2): on a flat host
    # the face-vs-frame `by:` is inset-0 either way, so the lint would be
    # noise there and stays silent (the excluded case is corpus-covered by
    # radar_turret.aitna, whose `to:` traces to a statically-planar surface).
    ("attach_by_face_projected_tangent_seat",
     "s = shape {\n  part mast = cyl(0.15, 0.6)\n"
     "  part lid = cyl(0.1, 0.02)\n"
     "  surface wall = cylindrical(axis:(0, 0, 1)) on mast\n"
     "  attach lid to:(wall @ (0, 0.3)) by:(planar(normal:(0, 0, -1)) on lid @ center)\n}\n",
     "I-SEAT-TANGENT"),
    # AF-480: the same rule for `to:`, for `attach` and for a joint
    ("attach_to_curved_face_projected",
     "s = shape {\n  part hub = cyl(0.1, 0.2)\n  part bar = cube((0.05, 0.12, 0.2))\n"
     "  attach bar to: ((cylindrical(axis: (0, 0, 1)) on hub) @ (0.5, 0.5)) by: (planar(normal: (0, 0, -1)) on bar)\n}\n",
     "I-SEAT-TANGENT"),
    ("joint_to_curved_face_projected",
     "s = shape {\n  part hub = cyl(0.1, 0.2)\n  part bar = cube((0.05, 0.12, 0.2))\n"
     "  joint out = slide bar to: ((cylindrical(axis: (0, 0, 1)) on hub) @ (0.5, 0.5)) by: (planar(normal: (0, 0, -1)) on bar)"
     " -> d: distance in 0..0.02 rest: 0\n}\n",
     "I-SEAT-TANGENT"),
    ("attach_to_curved_face_at",
     "s = shape {\n  part hub = cyl(0.1, 0.2)\n  part bar = cube((0.05, 0.12, 0.2))\n"
     "  attach bar to: (cylindrical(axis: (0, 0, 1)) on hub) at: (0.5, 0.5) by: (planar(normal: (0, 0, -1)) on bar)\n}\n",
     "CLEAN"),
]


def slug(path: str) -> str:
    # aitna/eval/programs/foo.aitna -> eval__programs__foo.aitna (mirrors
    # gen_conformance.slug so the EXPECT keys match the corpus fixture names).
    rel = path[len("aitna/"):] if path.startswith("aitna/") else path
    return rel.replace("/", "__")


class VerifyError(RuntimeError):
    """The reference itself failed to verify an artifact (a corpus asset went
    E-NAME-dirty, a BOUNDARY case stopped emitting its target code, a module
    fixture stopped parsing, …). Raised from `build_artifacts()`, always
    BEFORE any artifact is compared against disk or written — a broken case
    can never reach the filesystem, let alone partially wipe a directory."""


def codes(src: str, name: str) -> list[str]:
    res = check_text(src, name=name)
    if not res.parsed:
        raise VerifyError(f"BOUNDARY [{name}] does not parse under the reference")
    # ALL diagnostics (not just `res.errors`) — a W-* boundary carries the
    # "lint" severity, which `res.errors` filters out.
    return [d.code for d in res.diagnostics]


def build_artifacts() -> dict:
    """Build and verify every artifact this generator owns, entirely in
    memory — no filesystem write happens here, and no artifact this function
    returns has skipped verification. Raises `VerifyError` on the first
    artifact the reference itself refuses (corpus E-NAME guard, a BOUNDARY
    case, a module fixture); the caller diffs/writes only what this returns.
    """
    # the same set as `gen_conformance`: `aitna/environments/` is too large for the gates
    files = programs.tested(sorted(f for f in glob.glob("aitna/**/*.aitna", recursive=True)
                                   if not f.startswith("aitna/environments/")), everything=False)

    # 1. GUARD: the corpus must be E-NAME-clean, and 2. record each file's
    #    E-SORT/E-DOF verdict for the per-file EXPECT manifest.
    ename_dirty: list[str] = []
    sem_expect: list[tuple[str, str]] = []
    w_expect: list[tuple[str, str]] = []
    # The FULL I-tier verdict, per slug, as CODE:count pairs. The info rows are
    # richly corpus-present (I-MOUNT alone fires 260× across 10 assets, 175 of
    # them on harbor_crane) and none of them is in `IMPLEMENTED_W`,
    # so the E-/W- multiset guards never see them: without this manifest an
    # over- OR under-emission anywhere in the 20-code I tier is invisible. A
    # COUNT (not a set) is the right granularity — these are per-site nudges, so
    # dropping 174 of harbor_crane's 175 I-MOUNTs must still be a failure. Any
    # slug absent from the file must emit ZERO info rows.
    # (Supersedes the old ad-hoc IMOUNT_EXPECT / IUNUSED_EXPECT pair.)
    i_expect: list[tuple[str, str]] = []
    for path in files:
        res = check_text(open(path).read(), name=path)
        if not res.parsed:
            continue
        if any(e.code == "E-NAME" for e in res.errors):
            ename_dirty.append(path)
        sem = sorted(e.code for e in res.errors if e.code.startswith("E-"))
        if sem:
            sem_expect.append((slug(path), ",".join(sem)))
        # the FULL W-verdict (every warning row) — all diagnostics, not just
        # `res.errors`, since warnings carry the "lint" severity.
        ws = sorted(d.code for d in res.diagnostics if d.code.startswith("W-"))
        if ws:
            w_expect.append((slug(path), ",".join(ws)))
        infos = Counter(d.code for d in res.diagnostics if d.code.startswith("I-"))
        if infos:
            i_expect.append((slug(path),
                             ",".join(f"{c}:{infos[c]}" for c in sorted(infos))))
    if ename_dirty:
        lines = "\n".join(f"   {d}" for d in ename_dirty)
        raise VerifyError(
            f"CORPUS NOT E-NAME-CLEAN — {len(ename_dirty)} file(s):\n{lines}")

    sem_expect.sort()
    sem_expect_text = "".join(f"{name} {cs}\n" for name, cs in sem_expect)

    w_expect.sort()
    w_expect_text = "".join(f"{name} {cs}\n" for name, cs in w_expect)

    i_expect.sort()
    i_expect_text = "".join(f"{name} {cs}\n" for name, cs in i_expect)
    i_tally: Counter[str] = Counter()
    for _, cs in i_expect:
        for pair in cs.split(","):
            code, n = pair.rsplit(":", 1)
            i_tally[code] += int(n)

    # 3. BOUNDARY positives — verified against the reference, held in memory.
    boundary_files: dict[str, str] = {}
    manifest: list[tuple[str, str]] = []
    for slug_name, src, code in BOUNDARY:
        name = f"{slug_name}.aitna"
        got = codes(src, slug_name)
        if code == "CLEAN":
            dirty = [c for c in got if c.startswith(("E-", "W-"))]
            if dirty:
                raise VerifyError(
                    f"BOUNDARY [{slug_name}]: a CLEAN case emits {dirty}")
            boundary_files[name] = src
            manifest.append((name, code))
            continue
        if code not in got:
            raise VerifyError(
                f"BOUNDARY [{slug_name}]: reference did not emit {code} (got {got})")
        # the boundary must emit ONLY the target code (no other error/warning),
        # so the Rust parity assertion is unambiguous. Info/notice rows (I-/N-)
        # are advisory and don't affect the E-/W- parity, so they're allowed.
        others = [c for c in got
                  if c != code and (c.startswith("E-") or c.startswith("W-"))]
        if others:
            raise VerifyError(
                f"BOUNDARY [{slug_name}]: emits extra codes {others} besides {code}")
        boundary_files[name] = src
        manifest.append((name, code))
    manifest.sort()
    boundary_manifest_text = "".join(f"{name} {code}\n" for name, code in manifest)

    # 4. MODULE SYSTEM verdict — the reference's diagnostics for each committed
    #    entry program, checked with the entry's own directory as the import
    #    root (the entry's `name` supplies `base_dir`). The fixtures are
    #    hand-authored (a real directory tree can't be inlined); this only
    #    records + verifies the verdict the Rust `check_in` must reproduce.
    mod_manifest: list[tuple[str, str]] = []
    for path in sorted(glob.glob(os.path.join(MODULES_DIR, "prog_*.aitna"))):
        res = check_text(open(path).read(), name=os.path.abspath(path))
        if not res.parsed:
            raise VerifyError(
                f"MODULE [{os.path.basename(path)}] does not parse under the reference")
        cs = sorted(e.code for e in res.diagnostics if e.code in MODULE_CODES)
        mod_manifest.append((os.path.basename(path), ",".join(cs) or "-"))
    mod_manifest.sort()
    mod_manifest_text = "".join(f"{name} {cs}\n" for name, cs in mod_manifest)

    return {
        "n_files": len(files),
        "sem_expect": sem_expect, "sem_expect_text": sem_expect_text,
        "w_expect": w_expect, "w_expect_text": w_expect_text,
        "i_expect": i_expect, "i_expect_text": i_expect_text, "i_tally": i_tally,
        "boundary_files": boundary_files, "manifest": manifest,
        "boundary_manifest_text": boundary_manifest_text,
        "mod_manifest": mod_manifest, "mod_manifest_text": mod_manifest_text,
    }


def _diff_files(targets: list[tuple[str, str | None]]) -> list[str]:
    """Compare each `(path, content)` target against disk. `content=None`
    means the path must NOT exist (a stale artifact). Returns one mismatch
    string per path that differs; empty when the tree already matches."""
    mismatches = []
    for path, content in targets:
        exists = os.path.exists(path)
        if content is None:
            if exists:
                mismatches.append(f"{path}: stale, no longer produced")
            continue
        if not exists:
            mismatches.append(f"{path}: missing")
        elif open(path).read() != content:
            mismatches.append(f"{path}: differs from committed")
    return mismatches


def _diff_directory(out_dir: str, target_files: dict[str, str]) -> list[str]:
    """`out_dir` is FULLY owned by this generator (every `.aitna` fixture
    plus MANIFEST) — so besides drift/missing on each target, any file on
    disk that is not in `target_files` is an orphan (e.g. a BOUNDARY entry
    that was removed from the script)."""
    mismatches = list(_diff_files(
        [(os.path.join(out_dir, name), content)
         for name, content in target_files.items()]))
    existing = set(os.listdir(out_dir)) if os.path.isdir(out_dir) else set()
    for name in sorted(existing - target_files.keys()):
        mismatches.append(f"{os.path.join(out_dir, name)}: orphaned, no longer produced")
    return mismatches


def _write_files(targets: list[tuple[str, str | None]]) -> None:
    for path, content in targets:
        if content is None:
            if os.path.exists(path):
                os.remove(path)
            continue
        os.makedirs(os.path.dirname(path), exist_ok=True)
        open(path, "w").write(content)


def _write_directory(out_dir: str, target_files: dict[str, str]) -> None:
    os.makedirs(out_dir, exist_ok=True)
    existing = set(os.listdir(out_dir))
    for name in existing - target_files.keys():
        os.remove(os.path.join(out_dir, name))
    for name, content in target_files.items():
        open(os.path.join(out_dir, name), "w").write(content)


def main(argv: list[str] | None = None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    update = "--update" in argv

    try:
        art = build_artifacts()
    except VerifyError as e:
        print(str(e))
        return 1

    print(f"corpus E-NAME-clean: {art['n_files']} assets")
    print(f"SEM_EXPECT: {len(art['sem_expect'])} corpus asset(s) carry E-SORT/E-DOF")
    for name, cs in art["sem_expect"]:
        print(f"  {name} -> {cs}")
    print(f"W_EXPECT: {len(art['w_expect'])} corpus asset(s) carry a warning")
    for name, cs in art["w_expect"]:
        print(f"  {name} -> {cs}")
    i_tally = art["i_tally"]
    print(f"I_EXPECT: {len(art['i_expect'])} corpus asset(s) carry an info row, "
          f"{sum(i_tally.values())} fires total across {len(i_tally)} code(s)")
    for code in sorted(i_tally):
        print(f"  {code} -> {i_tally[code]} fire(s)")
    print(f"BOUNDARY: {len(art['manifest'])} fixture(s)")
    for name, code in art["manifest"]:
        print(f"  {name} -> {code}")
    print(f"MODULE: verdict for {len(art['mod_manifest'])} entry program(s)")
    for name, cs in art["mod_manifest"]:
        print(f"  {name} -> {cs}")

    corpus_targets: list[tuple[str, str | None]] = [
        (os.path.join(CORPUS_DIR, "SEM_EXPECT"), art["sem_expect_text"]),
        (os.path.join(CORPUS_DIR, "W_EXPECT"), art["w_expect_text"]),
        (os.path.join(CORPUS_DIR, "I_EXPECT"), art["i_expect_text"]),
        # the two ad-hoc predecessors are subsumed by I_EXPECT — a stale copy
        # must not keep a deleted gate alive, so their target is "absent".
        (os.path.join(CORPUS_DIR, "IMOUNT_EXPECT"), None),
        (os.path.join(CORPUS_DIR, "IUNUSED_EXPECT"), None),
        (os.path.join(MODULES_DIR, "MANIFEST"), art["mod_manifest_text"]),
    ]
    boundary_targets = dict(art["boundary_files"])
    boundary_targets["MANIFEST"] = art["boundary_manifest_text"]

    mismatches = _diff_files(corpus_targets) + _diff_directory(OUT_DIR, boundary_targets)

    if not mismatches:
        print("all artifacts verified — tree matches the committed generator output")
        return 0

    if update:
        _write_files(corpus_targets)
        _write_directory(OUT_DIR, boundary_targets)
        print(f"--update: wrote {len(mismatches)} changed artifact(s)")
        return 0

    print(f"{len(mismatches)} artifact(s) differ from committed "
          f"— re-run with --update to accept:")
    for m in sorted(mismatches):
        print(f"  {m}")
    return 1


# --------------------------------------------------------------- selftest --
# `--selftest` pins the family-wide contract itself (DECISIONS.md, "Every
# golden generator verifies by default…"), following the sibling
# `grammar_freeze/*_equiv.py` scripts' own `--selftest` convention — there is
# no `gen_conformance.py`/`gen_ast.py` precedent to follow instead (neither
# `aitna/run_tests.py` nor the grammar_freeze suite exercises either script;
# both are graded by hand, "read the report, believe it, `--update`"). A
# generator's OWN regression coverage lives beside it for the same reason the
# `*_equiv` comparators keep theirs there: it needs the reference checker and
# the live BOUNDARY table, which only this module has in scope.

def _owned_untracked_aitna_files() -> list[str]:
    """`.aitna` files under `aitna/` that `git` does not track. The corpus
    scan (`build_artifacts`) globs the whole tree, so an untracked asset from
    unrelated concurrent work silently joins SEM_EXPECT/W_EXPECT/I_EXPECT —
    the exact failure this generator's OWN verify/update contract exists to
    catch, but here it would just be noise in the SELFTEST's "pristine tree"
    check. Quarantining them (moved aside for the duration of the check, then
    restored — never deleted) tests against the TRACKED, committed tree,
    which is the only "pristine" a golden-file generator can promise."""
    try:
        out = subprocess.run(
            ["git", "ls-files", "--others", "--exclude-standard", "--", "aitna"],
            capture_output=True, text=True, check=True, cwd=os.getcwd())
    except (OSError, subprocess.CalledProcessError):
        return []
    return [p for p in out.stdout.splitlines() if p.endswith(".aitna")]


def _fingerprint_owned_files() -> dict[str, tuple[int, int]]:
    """(mtime_ns, size) per file this generator can write. Used to prove
    `build_artifacts()` alone never touches the filesystem — it only reads."""
    paths = [os.path.join(CORPUS_DIR, "SEM_EXPECT"),
             os.path.join(CORPUS_DIR, "W_EXPECT"),
             os.path.join(CORPUS_DIR, "I_EXPECT"),
             os.path.join(CORPUS_DIR, "IMOUNT_EXPECT"),
             os.path.join(CORPUS_DIR, "IUNUSED_EXPECT"),
             os.path.join(MODULES_DIR, "MANIFEST")]
    if os.path.isdir(OUT_DIR):
        paths += [os.path.join(OUT_DIR, n) for n in os.listdir(OUT_DIR)]
    fp = {}
    for p in paths:
        if os.path.exists(p):
            st = os.stat(p)
            fp[p] = (st.st_mtime_ns, st.st_size)
    return fp


def selftest() -> list[str]:
    """Two regressions, both pinning the contract this file's `main()` rework
    exists to hold:

    1. The default (verify) invocation, over the TRACKED tree, exits 0 when
       the tree already matches what `build_artifacts()` computes, and — the
       "leaves git status clean" half — it introduces NO working-tree change
       of its own: `git status` on the generated paths reads identically
       before and after. (Compared before/after rather than against a bare
       "no changes at all", so this holds equally on a tree that starts
       clean and on one mid-review with an already-staged fixture edit — a
       verify run must never be the thing that adds to either.)
    2. A BOUNDARY case that stops emitting its target code raises
       `VerifyError` out of `build_artifacts()` BEFORE any artifact this
       generator owns changes on disk — the old wipe-then-write bug
       (RESEARCH.md, "`gen_sem.py` WRITES by default") can't recur even in a
       future edit, because `build_artifacts()` structurally cannot write.

    Returns a list of failure descriptions; empty means both hold.
    """
    fails: list[str] = []
    quarantined = _owned_untracked_aitna_files()
    tmpdir = tempfile.mkdtemp(prefix="gen_sem_selftest_")
    moved: list[tuple[str, str]] = []
    try:
        for rel in quarantined:
            dst = os.path.join(tmpdir, rel.replace(os.sep, "__").replace("/", "__"))
            shutil.move(rel, dst)
            moved.append((rel, dst))

        def owned_status() -> str:
            return subprocess.run(
                ["git", "status", "--porcelain", "--",
                 CORPUS_DIR, MODULES_DIR, OUT_DIR],
                capture_output=True, text=True, check=True, cwd=os.getcwd()).stdout

        # 1. default invocation over the tracked tree.
        try:
            status_before = owned_status()
        except (OSError, subprocess.CalledProcessError) as e:
            status_before = None
            fails.append(f"could not check git status: {e}")
        rc = main([])
        if rc != 0:
            fails.append(
                f"default invocation over the tracked tree returned {rc}, expected 0 "
                "(the tree does not yet match what this generator would produce)")
        if status_before is not None:
            try:
                status_after = owned_status()
                if status_after != status_before:
                    fails.append(
                        "a verify-only (no --update) run changed `git status` for "
                        f"generated paths:\nbefore:\n{status_before}\nafter:\n{status_after}")
            except (OSError, subprocess.CalledProcessError) as e:
                fails.append(f"could not check git status: {e}")

        # 2. a deliberately-broken in-memory BOUNDARY case aborts before any
        #    write. `unresolved_name`'s own source emits E-NAME, not E-SORT —
        #    a wrong TARGET code is the sabotage, not a parse failure.
        before = _fingerprint_owned_files()
        global BOUNDARY
        saved = BOUNDARY
        BOUNDARY = saved + [("__selftest_sabotage__", "d = wibble\n", "E-SORT")]
        try:
            try:
                build_artifacts()
                fails.append(
                    "a BOUNDARY case with a wrong target code did not raise VerifyError")
            except VerifyError:
                pass
        finally:
            BOUNDARY = saved
        after = _fingerprint_owned_files()
        if before != after:
            fails.append(
                "build_artifacts() touched the filesystem despite raising VerifyError "
                f"(before={before}, after={after})")
    finally:
        for rel, dst in moved:
            os.makedirs(os.path.dirname(rel) or ".", exist_ok=True)
            shutil.move(dst, rel)
        shutil.rmtree(tmpdir, ignore_errors=True)
    return fails


if __name__ == "__main__":
    if "--selftest" in sys.argv[1:]:
        _fails = selftest()
        for _f in _fails:
            print(f"SELFTEST FAIL: {_f}")
        print("selftest: "
              + ("FAILED" if _fails else
                 "verify-by-default holds, and a broken case never reaches disk"))
        raise SystemExit(1 if _fails else 0)
    raise SystemExit(main())
