"""The solid laws of `grammar_freeze/generative_field_laws.py`, on the Blender reference.

    blender -b -P aitna/bpy/test_field_laws.py [-- SEED …]

The pull-request job runs these laws on the Rust kernel only, because this half needs Blender.
Run it by hand after a change to a boolean, an `offset`, a blend or a `weld` in `realize.py`.
The known gaps are those of `generative_laws.KNOWN`; exit 1 is any other broken law.
"""
import contextlib
import io
import os
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
sys.path[:0] = [os.path.dirname(os.path.dirname(HERE)), HERE]

from aitna.bpy import render as Rnd                       # noqa: E402
from aitna.checker import check_text                      # noqa: E402
from aitna.parser_postfreeze import parse                 # noqa: E402
from grammar_freeze import generative_field_laws as LAWS  # noqa: E402
from grammar_freeze.generative_laws import KNOWN          # noqa: E402


def export(_stem: str, src: str) -> dict | str:
    """The world triangles of the realized program, as `_export` gives them for a GLB."""
    bad = [d.msg for d in check_text(src, "law").diagnostics if d.severity == "error"]
    if bad:
        return f"the checker refuses it: {bad[0]}"
    with contextlib.redirect_stdout(io.StringIO()):
        Rnd.clear_scene()
        nodes = parse(src)
        Rnd.PROGRAM, Rnd.BASE_DIR = nodes, "."
        objs, _ = Rnd.build(nodes, {})
    out = []
    for ob in objs:
        me = getattr(ob, "data", None)
        if me is None or not hasattr(me, "vertices"):
            continue
        me.calc_loop_triangles()
        at = [tuple(ob.matrix_world @ v.co) for v in me.vertices]
        out.extend(tuple(at[i] for i in t.vertices) for t in me.loop_triangles)
    return {(): out}


if __name__ == "__main__":
    args = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    bad = LAWS.run("", [int(a) for a in args] or [0, 1, 2], export=export)
    new = {k: why for k, why in bad.items() if (k[0], "rust") not in KNOWN and k not in KNOWN}
    for (law, _), why in bad.items():
        print(f"{'RED' if (law, 'python') in new else 'known'} {law}\n    {why[:220]}")
    print(f"field laws, Blender: {len(new)} red, {len(bad) - len(new)} known")
    sys.stdout.flush()
    os._exit(1 if new else 0)
