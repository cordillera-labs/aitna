#!/usr/bin/env python3
"""Write the Rust twin of `vocab.SIGNATURES`, the one table of the arguments of the built-in heads,
and the calls that both languages must refuse or must read.

`signature_table.rs` holds the rows. `signature_cases.json` holds, for each head, its legal calls
and the calls with an unknown name, a surplus operand and an unknown clause, as a call and through
a pipe; and for each argument that a row lists, two calls that differ in that argument alone.
`aitna.test_signatures` and the Rust test `signatures` read it. `--check` writes nothing.

    python3 grammar_freeze/gen_signatures.py [--check]
"""
import json
import os
import re
import sys

REPO = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
sys.path.insert(0, REPO)
from aitna import vocab  # noqa: E402

OUT = os.path.join(REPO, "rust", "aitna-core", "src", "signature_table.rs")
CASES = os.path.join(REPO, "rust", "aitna-core", "tests", "signature_cases.json")

# the statements around one call `{e}`
_PART = "part body = {e}"
_NUM = "part body = cube(10 + ({e}))"
_TEX = "part body = cube(1)\n  finish body with: material(roughness: {e})"
_MAT = "part body = cube(1)\n  finish body with: {e}"
_AT = "part body = cube(0.1) |> align({e})"
_FACE = "part body = cube(0.1) |> align({e} @ (50%, 50%))"
_WALL = "finish ({e}) with: material(roughness: 0.5)"
_COPIES = "part body = place({e}) of { cube(0.1) }"
_AXIS = "part y = cube(1)\n  part body = cube(0.1)\n  joint q = hinge body to: ({e}) -> a: angle in -1..1"
_EASE = "part body = cube(1)\n  part base = cube(1)\n  joint q = hinge body to: axis((0, 0, 1)) -> r = turn\n  param turn: angle in 0..tau\n" \
        "  animate turn loop period: 2 ease: ({e})"

_S = "let s = cube(1)\n  "
_AB = "let a = cube(1)\n  let b = cube(1) |> move((0.7, 0, 0))\n  "
_P = "let p = disc(0.5)\n  "
_T = "let t = pattern(noise, scale: 4)\n  let u = pattern(wave, scale: 8)\n  "
_FRAMES = ("frame(normal: (0, 1, 0))", "frame(normal: (0, 1, 1))")
_RIB = "let s = sweep(segment((0, -0.2, 0), (0, 0.2, 0))) along segment((0, 0, 0), (1, 0, 0))\n  "
_UP = "planar(normal: (0, 0, 1)) on s"
_POS = {"about": ("origin", "(1, 0, 0)")}
_LAYF = {"facing": None, "by": None}          # tested by the suites of the mounts

# head -> (statements before, positional args, named args, clause, wrapper, {name: two values})
# A name with `None` has its own test elsewhere; the reason stands beside it.
HEADS = {
    "cube": ("", "1", "", "", _PART, {"size": ("1", "2")}),
    "box": ("", "(0, 0, 0), (1, 1, 1)", "", "", _PART,
            {"min": ("(0, 0, 0)", "(-1, 0, 0)"), "max": ("(1, 1, 1)", "(2, 1, 1)")}),
    "cyl": ("", "0.5, 1", "", "", _PART, {}), "cone": ("", "0.5, 1", "", "", _PART, {}),
    "prism": ("", "6, 0.5, 1", "", "", _PART, {"sides": ("6", "5")}),
    "sphere": ("", "0.5", "", "", _PART, {}),
    "halfspace": ("", "", "normal: (0, 0, 1), at: (0, 0, 0)", "", "part body = cube(1) ∩ {e}",
                  {"normal": ("(0, 0, 1)", "(1, 0, 0)"), "at": ("(0, 0, 0)", "(0, 0, 0.1)")}),
    "disc": ("", "0.5", "", "", _PART, {}), "quad": ("", "1, 0.6", "", "", _PART, {}),
    "square": ("", "1", "", "", _PART, {"size": ("1", "2")}),
    "plane": ("", "1", "", "", _PART, {"size": ("1", "2"), "normal": None, "at": None}),
    "ngon": ("", "6, 0.5", "", "", _PART, {"sides": ("6", "5")}),
    "polygon": ("", "[(0, 0), (1, 0), (0, 1)]", "", "", _PART, {}),
    "annulus": ("", "0.2, 0.4", "", "", _PART, {"inner": ("0.2", "0.1"), "outer": ("0.4", "0.5")}),
    "sector": ("", "0.5, 0, pi", "", "", _PART, {"a0": ("0", "0.1"), "a1": ("1", "2")}),
    "circle": ("", "0.5", "", "", "part body = sweep(disc(0.1)) along ({e})", {}),
    "rect": ("", "1, 0.6", "", "", "part body = sweep(disc(0.1)) along ({e})", {}),
    "segment": ("", "(0, 0, 0), (0, 0, 1)", "", "", "part body = sweep(disc(0.1)) along ({e})", {}),
    "arc": ("", "(0, 0, 0), 0.5, 0, pi", "", "", "part body = sweep(disc(0.1)) along ({e})",
            {"center": ("(0, 0, 0)", "(1, 0, 0)"), "a0": ("0", "0.1"), "a1": ("2", "3")}),
    "elbow": ("", "", "from: (0, 0, 0), via: (1, 0, 0), to: (1, 1, 0), fillet: 0.1", "",
              "part body = sweep(disc(0.05)) along ({e})",
              {"from": ("(0, 0, 0)", "(-1, 0, 0)"), "via": ("(1, 0, 0)", "(1.2, 0, 0)"),
               "to": ("(1, 1, 0)", "(1, 2, 0)")}),
    "polyline": ("", "[(0, 0, 0), (1, 0, 0)]", "", "", "part body = sweep(disc(0.1)) along ({e})", {}),
    "catmull": ("", "[(0, 0, 0), (1, 0, 0), (1, 1, 0)]", "", "",
                "part body = sweep(disc(0.05)) along ({e})", {}),
    "point": ("", "0, 0, 1", "", "", "part body = cube(1) |> move({e})", {}),
    "frame": ("", "(0, 0, 1)", "normal: (0, 0, 1)", "", _AT,
              {"origin": ("(0, 0, 1)", "(0, 0, 2)"), "normal": ("(0, 0, 1)", "(1, 0, 0)"),
               "up": ("(0, 1, 0)", "(1, 0, 0)")}),
    "pivot": ("", "(0, 0, 1)", "about: (0, 0, 1)", "", _AT,
              {"origin": ("(0, 0, 1)", "(0, 0, 2)"), "about": ("(0, 0, 1)", "(1, 0, 0)"),
               "normal": ("(0, 0, 1)", "(1, 0, 0)")}),
    "axis": ("", "segment((0, 0, 0), (0, 0, 1))", "", "", _AXIS, {}),
    "path": ("let g = axis((0, 0, 1))\n  ", "g", "", "", "part body = sweep(disc(0.1)) along ({e})", {}),
    "planar": (_S, "", "normal: (0, 0, 1)", "on s", _FACE,
               {"normal": ("(0, 0, 1)", "(1, 0, 0)")}),
    "cylindrical": ("part s = cyl(0.5, 1)\n  ", "", "", "on s", _WALL,
                    {"axis": ("(0, 0, 1)", "(1, 0, 0)"), "facing": None}),
    "conical": ("part s = cone(0.5, 1, 0.2)\n  ", "", "", "on s", _WALL,
                {"axis": ("(0, 0, 1)", "(1, 0, 0)"), "facing": None}),
    "spherical": ("part s = sphere(0.5)\n  ", "", "", "on s", _WALL,
                  {"axis": ("(0, 0, 1)", "(1, 0, 0)"), "facing": None}),
    "tubular": ("let s = sweep(quad(0.2, 0.1)) along segment((0, 0, 0), (1, 0, 0))\n  ", "", "", "on s",
                _FACE, {"facing": None, "direction": ("(0, 1, 0)", "(0, 0, 1)")}),
    "cap": ("part s = cyl(0.5, 1)\n  ", "", "at: end", "on s", _FACE, {"at": ("end", "start")}),
    "caps": ("part s = cyl(0.5, 1)\n  ", "", "", "on s",
             _WALL, {}),
    "faces": (_S, "s", "", "", "part body = cube(1) ∖ cube(0.5)\n  finish ({e}) with: material(roughness: 0.5)",
              {"normal": ("(0, 0, 1)", "(1, 0, 0)"), "axis": ("(0, 0, 1)", "(1, 0, 0)"),
               "made": ("bevel", "round")}),
    "edges": (_S, "s", "", "", "part body = s |> bevel({e}, radius: 0.1)",
              {"direction": ("(0, 0, 1)", "(1, 0, 0)"), "normal": ("(0, 0, 1)", "(1, 0, 0)")}),
    "boundary": (_P, "p", "", "", "part body = sweep(disc(0.05)) along ({e})", {}),
    "group": (_AB, "[a, b]", "", "", _PART, {}),
    # `flat:` states the sort, so one of its two values is always refused (`test_hull`)
    "hull": (_AB, "a, b", "", "", _PART, {"flat": None}),
    "weld": (_AB, "a, b", "", "", _PART, {}), "fuse": (_AB, "a, b", "", "", _PART, {}),
    "bridge": (_AB.replace("0.7", "2"), "a, b", "", "", _PART, {}),
    "smoothmin": (_AB, "a, b", "k: 0.1", "", _PART, {"k": ("0.1", "0.2")}),
    "loft": ("let a = rect(1, 1)\n  let b = rect(1, 2) |> move((0, 0, 1))\n"
             "  let c = rect(2, 1) |> move((0, 0, 2))\n  ", "[a, b, c]", "", "", _PART,
             {"ruled": ("true", "false")}),
    "sweep": (_P, "p", "", "along segment((0, 0, 0), (0, 0, 1))", _PART,
              {"profile": ("disc(0.5)", "disc(0.6)"),
               "scale": ("{ s -> 1 - 0.5 * s }", "{ s -> (1, 1 - 0.5 * s) }"),
               "twist": ("{ s -> pi * s }", "{ s -> tau * s }"),
               "up": ("(0, 1, 0)", "(1, 1, 0)"),
               "corner": ("pivot", "fillet(0.1)")}),
    "section": (_S, "s, plane(normal: (0, 0, 1))", "", "", _PART, {}),
    "fill": ("let p = circle(1)\n  ", "p", "", "", _PART, {}),
    "bounds": (_S, "s", "", "", _PART, {}),
    "length": ("", "segment((0, 0, 0), (0, 0, 1))", "", "", "part body = cube({e})", {}),
    "double_sided": (_P, "p", "", "", _PART, {"front": None, "back": None}),
    "extrude": (_P, "p, 0.2", "", "", _PART, {}), "revolve": (
        "let p = polyline([(1, 0, 0), (1, 0, 1)])\n  ", "p, pi", "", "", _PART, {}),
    "thicken": (_P, "p, 0.04", "", "", _PART, {}), "shell": (_S, "s, 0.04", "", "", _PART, {}),
    "bend": (_S, "s", "along: arc((0, 0, 0), 3, 0, 1)", "", _PART,
             {"along": ("arc((0, 0, 0), 3, 0, 1)", "arc((0, 0, 0), 4, 0, 1)"), "up": ("(0, 0, 1)", "(0, 1, 1)")}),
    "offset": (_S, "s, 0.02", "", "", _PART, {}),
    "round": (_S, "s", "radius: 0.02", "", _PART, {}),
    "bevel": (_S, "s", "radius: 0.02", "", _PART,
              {"segments": ("2", "5"), "cuts": ("2", "5")}),
    "move": (_S, "s, (1, 0, 0)", "", "", _PART, {}), "scale": (_S, "s, 2", "", "", _PART, {}),
    "rotx": (_S, "s, 1", "", "", _PART, _POS), "roty": (_S, "s, 1", "", "", _PART, _POS),
    "rotz": (_S, "s, 1", "", "", _PART, _POS),
    "rotate": (_S, "s, 1, (0, 0, 1)", "", "", _PART, _POS),
    "align": (_S + "let f = frame((0, 0, 1), normal: (1, 0, 0))\n  ", "s, f", "", "", _PART, {}),
    "ring": ("", "", "count: 6, radius: 1", "", _COPIES,
             {"count": ("5", "6"), "start": ("0", "0.1"), "at": ("(0, 0, 0)", "(1, 0, 0)"), **_LAYF}),
    "radial": ("", "", "count: 6, radius: 1", "", _COPIES,
               {"count": ("5", "6"), "start": ("0", "0.1"), "at": ("(0, 0, 0)", "(1, 0, 0)"),
                **_LAYF}),
    # `up:` and `roll:` are legal beside `along` only (`run_tests`, `row_on_path.rs`)
    "linear": ("", "", "count: 3, offset: (1, 0, 0)", "", _COPIES,
               {"count": ("3", "4"), "offset": ("(1, 0, 0)", "(2, 0, 0)"),
                "at": ("(0, 0, 0)", "(1, 0, 0)"), "gap": None, "spread": None, "up": None,
                "roll": None, **_LAYF}),
    "grid": ("", "", "rows: 2, cols: 3, gap: 1", "", _COPIES,
             {"rows": ("2", "3"), "cols": ("2", "3"), "gap": ("1", "2"),
              "at": ("(0, 0, 0)", "(1, 0, 0)"), "spread": None, **_LAYF}),
    "map": ("", "", "count: 3", "of { i: index -> cube(0.1) |> move((i, 0, 0)) }", _PART,
            {"count": ("3", "4"), "by": None}),
    "place": ("", "ring(count: 6, radius: 1)", "", "of { cube(0.1) }", _PART, {"by": None}),
    "chain": ("link = shape { part l = box((0, -0.1, -0.1), (1, 0.1, 0.1))\n anchor tip = "
              "pivot((1, 0, 0)) }\n", "", "count: 3", "of { link() }", _PART,
              {"count": None, "gap": None}),
    "scatter": (_S, "", "count: 9", "on (" + _UP + ") of { cube(0.02) }", _PART,
                {"count": ("8", "9"), "density": ("1", "20"), "seed": ("1", "2"),
                 "scale": ("(1, 1)", "(1, 2)"), "yaw": ("quarter", "free"), "dist": None,
                 "by": None}),
    "mirror": ("", "", "axis: x", "of { cube(0.1) |> move((1, 0, 0)) }", _PART,
               {"axis": ("x", "y"), "normal": ("(1, 0, 0)", "(1, 1, 0)"),
                "at": ("(0, 0, 0)", "(1, 0, 0)")}),
    "connect": ("let a = ring(count: 6, radius: 1)\n"
                "  let b = ring(count: 6, radius: 1, at: (0, 0, 1))\n  ", "a, b", "",
                "with strut(box, 0.1)", _PART, {}),
    "strut": ("let a = ring(count: 6, radius: 1)\n"
              "  let b = ring(count: 6, radius: 1, at: (0, 0, 1))\n  ", "box, 0.1", "", "",
              "part body = connect(a, b) with {e}", {"thickness": ("0.1", "0.2")}),
    "panel": (_S, "s", "rows: 2, cols: 3", "on (" + _UP + ")", _PART,
              {"rows": ("2", "3"), "cols": ("2", "3"), "gap": ("0.02", "0.05"),
               "depth": ("0.02", "0.05"), "dist": ("voronoi", "poisson"), "count": ("8", "9"),
               "seed": ("1", "2")}),
    "inset": (_S, "s", "size: (0.5, 0.5)", "on (" + _UP + ")", _PART,
              {"size": ("(0.5, 0.5)", "(0.6, 0.5)"), "border": ("0.02", "0.05"),
               "depth": ("0.02", "0.05")}),
    "fracture": (_S, "s", "count: 8", "", _PART,
                 {"dist": ("grid", "voronoi"), "count": ("8", "9"), "nx": ("2", "3"),
                  "ny": ("2", "3"), "nz": ("2", "3"), "gap": ("0", "0.01"), "seed": ("1", "2")}),
    "material": ("", "", "base_colour: (1, 0, 0)", "", _MAT,
                 {"name": ('"a"', '"b"'), "base_colour": ("(1, 0, 0)", "(0, 1, 0)"),
                  "emission": ("(1, 0, 0)", "(0, 1, 0)"), "ior": ("1.4", "1.5"),
                  "normal": ('texture(image: "a.png")', 'texture(image: "b.png")'),
                  "inside": ("material(density: 510)", "material(density: 7850)")}),
    "texture": ("", "", "pattern: checker", "", _TEX,
                {"image": None, "pattern": ("checker", "noise"),
                 "colours": ("[(1, 0, 0), (0, 0, 1)]", "[(1, 0, 0), (0, 1, 0)]"),
                 "scale": ("4", "8"), "range": ("(0.1, 0.2)", "(0.1, 0.3)"),
                 "frame": _FRAMES, "stretch": ("2", "3"), "phase": None,
                 "decode": None, "filter": None}),
    "pattern": ("", "noise", "", "", _TEX, {"scale": ("4", "8"), "frame": _FRAMES, "stretch": ("2", "3"), "phase": None}),
    "mix": (_T, "t, u", "mask: 0.5", "", _TEX, {"mask": ("0.5", "0.6")}),
    **{h: (_T, "t, 0.2, 0.8", "", "", _TEX, {}) for h in ("smoothstep", "clamp", "remap")},
    "bezier": ("", "0.4, 0, 0.2, 1", "", "", _EASE, {}), "steps": ("", "4", "", "", _EASE, {}),
    "stops": ("", "[0, 0.5, 1]", "", "", _EASE, {}),
    "reverse": ("", "steps(4)", "", "", _EASE, {}),
    "then": ("", "steps(4), steps(2)", "", "", _EASE, {}),
    **{h: ("", "0.5", "", "", _NUM, {}) for h in vocab.MATH1},
    **{h: ("", "0.5, 2", "", "", _NUM, {}) for h in ("atan2", "mod", "min", "max", "hash")},
    "rand": ("", "0, 1, 3", "", "", _NUM, {}),
}
NO_PIPE = {"pattern", "strut"}                                  # a bare word is no value


def _s(text):
    return json.dumps(text, ensure_ascii=False)


def _list(items):
    return "&[" + ", ".join(_s(i) for i in items) + "]"


def render():
    rows = ["// GENERATED by grammar_freeze/gen_signatures.py from aitna/vocab.py. Do not edit.",
            "// (rustfmt leaves this file alone: the generator owns its layout)",
            "use super::signatures::Signature;", "",
            "/// `vocab.SIGNATURES`, sorted by head.",
            "#[rustfmt::skip]",
            "pub(crate) static SIGNATURES: &[(&str, Signature)] = &["]
    for head, s in sorted(vocab.SIGNATURES.items()):
        rows.append(f"    ({_s(head)}, Signature {{ operands: {_list(s.operands)}, "
                    f"options: {_list(s.options)}, clauses: {_list(s.clauses)}, "
                    f"blocks: {_list(s.blocks)}, form: {_s(s.form)}, "
                    f"either: &[{', '.join(_list(g) for g in s.either)}], "
                    f"distances: {_list(s.distances)} }}),")
    rows += ["];", ""]
    for name, table, doc in (("RENAMED_ARGS", vocab.RENAMED_ARGS, "old name -> present name"),
                             ("ARG_HINTS", vocab.ARG_HINTS, "wrong word -> what to write")):
        rows += [f"/// `vocab.{name}`: (head, {doc}).", "#[rustfmt::skip]",
                 f"pub(crate) static {name}: &[(&str, &str, &str)] = &["]
        rows += [f"    ({_s(h)}, {_s(k)}, {_s(v)})," for (h, k), v in sorted(table.items())]
        rows += ["];", ""]
    rows += ["/// `vocab.NEEDS`: (head, a given word, the words of which one must be there, what is missing).",
             "#[rustfmt::skip]", "pub(crate) static NEEDS: &[(&str, &str, &[&str], &str)] = &["]
    rows += [f"    ({_s(h)}, {_s(when)}, {_list(any_)}, {_s(text)}),"
             for h, table in sorted(vocab.NEEDS.items()) for when, any_, text in table]
    rows += ["];", "", "/// `vocab.ANGLE_ARGS`: (head, the index of an operand that is an angle, its name).",
             "#[rustfmt::skip]", "pub(crate) static ANGLE_ARGS: &[(&str, usize, &str)] = &["]
    rows += [f"    ({_s(h)}, {i}, {_s(name)})," for h, table in sorted(vocab.ANGLE_ARGS.items())
             for i, name in table]
    rows += ["];", "", "/// `vocab.SLOT_SORTS`: (head, the slot of an argument, the kind that it reads).",
             "#[rustfmt::skip]", "pub(crate) static SLOT_SORTS: &[(&str, &str, char)] = &["]
    rows += [f"    ({_s(h)}, {_s(slot)}, '{kind}')," for h, table in sorted(vocab.SLOT_SORTS.items())
             for slot, kind in table]
    rows += ["];", "", "/// `vocab.VECTOR_ARGS`: (head, the index of an operand that is a vector, its name).",
             "#[rustfmt::skip]", "pub(crate) static VECTOR_ARGS: &[(&str, usize, &str)] = &["]
    rows += [f"    ({_s(h)}, {i}, {_s(name)})," for h, table in sorted(vocab.VECTOR_ARGS.items())
             for i, name in table]
    rows += ["];", ""]
    rows += ["/// `vocab.WORD_ARGS`: (head, argument, the words that it takes).", "#[rustfmt::skip]",
             "pub(crate) static WORD_ARGS: &[(&str, &str, &[&str])] = &["]
    rows += [f"    ({_s(h)}, {_s(k)}, {_list(v)})," for (h, k), v in sorted(vocab.WORD_ARGS.items())]
    rows += ["];", "", "/// `vocab.NAME_ALIASES`: a called word, and what the language writes for it.",
             "#[rustfmt::skip]", "pub(crate) static NAME_ALIASES: &[(&str, &str)] = &["]
    rows += [f"    ({_s(k)}, {_s(v)})," for k, v in sorted(vocab.NAME_ALIASES.items())]
    rows += ["];", ""]
    rows += ["/// `vocab.SORT_NAMES`: each name that can stand after `:`.", "#[rustfmt::skip]",
             f"pub(crate) static SORT_NAMES: &[&str] = {_list(vocab.SORT_NAMES)};", "",
             "/// `vocab.SORT_ALIASES`: a word that is no sort, and the sort that its author wants.",
             "#[rustfmt::skip]", "pub(crate) static SORT_ALIASES: &[(&str, &str)] = &["]
    rows += [f"    ({_s(k)}, {_s(v)})," for k, v in sorted(vocab.SORT_ALIASES.items())]
    rows += ["];", ""]
    for name, words in (("KEEPS_THE_MESH", vocab.KEEPS_THE_MESH), ("RESIZES", vocab.RESIZES),
                        ("RESIZES_FLAT", vocab.RESIZES_FLAT), ("RESHAPES_FLAT", vocab.RESHAPES_FLAT),
                        ("PLACE_HEADS", vocab.PLACE_HEADS),
                        ("TOPOLOGY_ARGS", vocab.TOPOLOGY_ARGS)):
        rows += [f"/// `vocab.{name}`, sorted.", "#[rustfmt::skip]",
                 f"pub(crate) static {name}: &[&str] = {_list(sorted(words))};", ""]
    codes = sorted({c for cs in vocab.CODES.values() for c in cs})
    rows += ["/// `vocab.CODES`: (code, the places that can emit it), sorted by code.", "#[rustfmt::skip]",
             "pub(crate) static CODES: &[(&str, &[&str])] = &["]
    rows += [f"    ({_s(c)}, {_list(vocab.code_places(c))})," for c in codes]
    rows += ["];", ""]
    rows += ["/// `vocab.COUNT_OPERANDS`: (head, how many of its first operands are counts).",
             "pub(crate) static COUNT_OPERANDS: &[(&str, usize)] = &["]
    rows += [f"    ({_s(h)}, {n})," for h, n in sorted(vocab.COUNT_OPERANDS.items())]
    rows += ["];", ""]
    for name, words in (("SCALAR_FNS", vocab.SCALAR_FNS), ("CONST_NAMES", vocab.CONSTS)):
        rows += [f"/// The names of `vocab.{name.replace('CONST_NAMES', 'CONSTS')}`.",
                 "#[rustfmt::skip]",
                 f"pub(crate) static {name}: &[&str] = {_list(sorted(words))};", ""]
    return "\n".join(rows[:-1]) + "\n"


HINTS = os.path.join(REPO, "rust", "aitna-core", "tests", "name_hints.json")
_LIB = {"hw": {"clevis_hinge": True, "wall": False}, "kit": {"clevis_hinge": True, "gear": True}}
_HERE = {"width": False, "arm_length": False, "wheel_1": False, "wheel_2": False, "bracket": True,
         "brackets_a": True}


def hints():
    """One row for each decision of `vocab.name_hint`. The Rust twin reads the same rows."""
    calls = (["smothmin", "extrud", "spere", "shpere", "cueb", "weldd", "poligon", "cones",
              "unoin", "differnce"]      # typos
             + sorted(vocab.NAME_ALIASES) + ["cylindr", "trnaslate"]                             # aliases
             + ["cube", "sin"]                                                          # a head as it is
             + ["ab", "cut", "cot", "leg", "well", "clone", "ground", "ridge", "chamber", "planet",
                "traverse", "pipe", "wibble", "e"]                                     # no safe guess
             + ["clevis_hinge", "gear", "wall", "clevis_hing", "gaer", "braket", "widht"])
    values = ["widht", "arm_lenght", "wheel_3", "braket", "cyl", "union", "subtract", "wall", "plastc", "xq", "e"]
    out = []
    for name, call in [(n, True) for n in calls] + [(n, False) for n in values]:
        for modules in ({}, _LIB):
            out.append({"name": name, "call": call, "scope": _HERE, "modules": modules,
                        "elsewhere": False, "text": vocab.name_hint(name, call, _HERE, modules)})
    out.append({"name": "widht", "call": False, "scope": _HERE, "modules": {}, "elsewhere": True,
                "text": vocab.name_hint("widht", False, _HERE, {}, True)})
    for name in ("subtract", "add", "intersection", "fillet"):
        two = ["body", "a_b"]
        out.append({"name": name, "call": True, "scope": _HERE, "modules": {}, "elsewhere": False,
                    "operands": two, "text": vocab.name_hint(name, True, _HERE, {}, False, two)})
    return out


def _call(head, pos, named, clause, piped=False):
    """The text of one call. A pipe takes the first positional as its subject."""
    subject, rest = "", list(pos)
    if piped:
        subject, rest = f"{rest[0]} |> ", rest[1:]
    args = ", ".join(rest + list(named))
    return f"{subject}{head}({args})" + (f" {clause}" if clause else "")


def _split(text):
    """The arguments of a call text, split at its top-level commas."""
    out, depth, cur = [], 0, ""
    for ch in text:
        depth += (ch in "([{") - (ch in ")]}")
        if ch == "," and depth == 0:
            out.append(cur.strip())
            cur = ""
        else:
            cur += ch
    return out + ([cur.strip()] if cur.strip() else [])


def _with_g(value):
    """`value` with its last number as the parameter `g`, or None for a word, a shape or a name."""
    if value is None or not re.match(r"[-\d(\[]", value) or not re.search(r"\d", value):
        return None
    return re.sub(r"\d+(\.\d+)?(?=\D*$)", "g", value)


_C = "cube(1) |> move((0, {}, 0))"
# head with `*` -> (the operands before, two values of one more operand): both must be read
MORE = {
    **{h: ("a, b", _C.format("0.6"), _C.format("0.7")) for h in ("hull", "weld", "fuse")},
    "stops": ("0, 1", "0.2", "0.3"),
    "min": ("1, 2", "0.2", "0.3"), "max": ("0.1, 0.2", "0.3", "0.4"),
}
assert set(MORE) == {h for h, s in vocab.SIGNATURES.items() if "*" in s.operands}


# (head, argument) whose unknown name the checker does not see yet (AUTHORING_ISSUES AF-211). None
# of them takes a word from a fixed set. Do not add a row: refuse the name.
UNSEEN = {("double_sided", "front"), ("double_sided", "back"),
          ("texture", "colours"),
          *((h, "by") for h in ("grid", "linear", "map", "place", "radial", "ring", "scatter"))}


def cases():
    """[{head, kind, src}], and {head, kind: "reads", name, src, other} for a listed name."""
    out = []
    for head, sig in sorted(vocab.SIGNATURES.items()):
        pre, pos, named, clause, wrap, values = HEADS[head]
        pos, named = _split(pos), _split(named)

        def prog(call, pre=pre, wrap=wrap):
            top, body = pre.rsplit("}\n", 1) if "}\n" in pre else ("", pre)
            top += "}\n" if top else ""
            return f"{top}d = shape {{\n  {body}{wrap.replace('{e}', call)}\n}}\n"

        def add(kind, piped, *call):
            out.append({"head": head, "kind": kind, "form": "pipe" if piped else "call",
                        "src": prog(_call(head, *call, piped=piped))})

        names = [o.rstrip("?") for o in sig.operands]
        for piped in (False, True) if pos and head not in NO_PIPE else (False,):
            add("legal", piped, pos, named, clause)
            add("name", piped, pos, named + ["zzz: 1"], clause)
            if "*" not in sig.operands:
                add("surplus", piped, pos + ["1"] * (len(sig.operands) + 1 - len(pos)), named,
                    clause)
            if not clause:
                word = next(w for w in ("along", "from") if w not in sig.clauses)
                add("clause", piped, pos, named, f"{word} segment((0, 0, 0), (0, 0, 1))")
        for when, one_of, _text in vocab.NEEDS.get(head, ()):      # the call without that thing
            cut = [int(w[1:]) for w in one_of if w[0] == "#"]
            kept = clause
            for word in one_of:
                kept = re.sub(rf"\b{word} (\{{.*\}}|\(.*?\)\) on s\)|\(.*?\) on s\)|\S+)\s*", "", kept).strip()
            out.append({"head": head, "kind": "needs", "name": when or one_of[0], "src": prog(_call(
                head, pos[:min(cut)] if cut else pos,
                [n for n in named if n.split(":")[0] not in one_of] + ([f"{when}: 0.5"] if when else []),
                kept))})

        # an animated value in each place that takes a number: does it change the triangles?
        def animated(name, builds, *call, piped=False):
            top, body = prog(_call(head, *call, piped=piped)).rsplit("d = shape {\n", 1)
            out.append({"head": head, "kind": "animated", "name": name, "builds": builds,
                        "src": f"{top}d = shape {{\n  param g: scale in 0.1..0.9 = 0.2\n"
                               f"  animate g loop\n{body}"})
            # a count in the same place: E-SORT if the place is a distance
            slot = name.removeprefix("operand ")
            on_face = clause.split(" ")[:1]
            out.append({"head": head, "kind": "count", "name": name,
                        "distance": slot in vocab.distance_slots(head, on_face),
                        "src": f"{top}d = shape {{\n  param g: count in 1..9 = 2\n{body}"})

        for piped in (False, True) if pos and head not in NO_PIPE else (False,):
            for i, p in enumerate(pos):
                if _with_g(p) and not (piped and i == 0):
                    animated(f"operand {i}", (vocab.builds_mesh(head, i) or head in vocab.GEOM_PRIM_HEADS)
                             and not vocab.resizes(head, i),
                             pos[:i] + [_with_g(p)] + pos[i + 1:], named, clause, piped=piped)
        if head in MORE:               # one more operand is read, or refused beside a list
            before, one, other = MORE[head]
            srcs = [prog(_call(head, _split(before) + [v], [], "")) for v in (one, other)]
            if head != "stops":        # the IR holds only its name; `test_eval` reads the curve
                out.append({"head": head, "kind": "reads", "name": "*", "src": srcs[0],
                            "other": srcs[1]})
            if head in vocab.LONE_LIST:
                for piped in (False, True):
                    add("list", piped, [f"[{before}]", one], [], "")
        for name in [n for n in names if n not in ("", "*")] + list(sig.options):
            pair = values.get(name, ("0.2", "0.3"))
            if pair is None:
                continue
            rivals = {name} | {n for g in sig.either if name in g for n in g}
            if head in vocab.GRID_CELLS and name not in ("gap", "depth"):      # the cells of one `dist:`
                rivals |= {*vocab.GRID_CELLS[head], *vocab.ORGANIC_CELLS}
            keep = [n for n in named if n.split(":")[0] not in rivals]
            at = names.index(name) if name in names else None
            srcs = []
            g = _with_g(pair[0])
            for v in pair + ((g,) if g else ()):
                if at is None or at > len(pos):
                    args = (pos, keep + [f"{name}: {v}"])
                else:          # the operands from this one on go by name
                    tail = [f"{names[i]}: {p}" for i, p in enumerate(pos) if i > at]
                    args = (pos[:at], [f"{name}: {v}"] + tail + keep)
                if v is g:
                    animated(name, vocab.builds_mesh(head, name) and not vocab.resizes(head, name), *args,
                             clause)
                else:
                    srcs.append(prog(_call(head, *args, clause)))
            out.append({"head": head, "kind": "reads", "name": name, "src": srcs[0],
                        "other": srcs[1]})
        for name in sig.options:       # a word that nothing defines is refused, never ignored
            if (head, name) in UNSEEN:
                continue
            keep = [n for n in named if n.split(":")[0] != name]
            out.append({"head": head, "kind": "word", "name": name,
                        "src": prog(_call(head, pos, keep + [f"{name}: zzword"], clause))})
    return out


def _files():
    rows = ",\n".join(json.dumps(c, ensure_ascii=False) for c in cases())
    named = ",\n".join(json.dumps(c, ensure_ascii=False) for c in hints())
    return {OUT: render(), CASES: f"[\n{rows}\n]\n", HINTS: f"[\n{named}\n]\n"}


def stale():
    """The generated files that differ from the table."""
    out = []
    for path, text in _files().items():
        with open(path, encoding="utf-8") as fh:
            if fh.read() != text:
                out.append(os.path.relpath(path, REPO))
    return out


if __name__ == "__main__":
    if "--check" in sys.argv[1:]:
        if stale():
            sys.exit(f"stale: {stale()}. Run python3 grammar_freeze/gen_signatures.py")
    else:
        for path, text in _files().items():
            with open(path, "w", encoding="utf-8") as fh:
                fh.write(text)
