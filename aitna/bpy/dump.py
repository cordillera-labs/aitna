"""Evaluate Aitna programs to the Geo IR OUTSIDE Blender — coverage probe.

    python -m aitna.bpy.dump aitna/eval/programs/*.aitna

Reports, per file: parse ok?, #parts, and any evaluator gap (the head/op it
choked on) so we can see what the bpy backend still needs.
"""
import sys
import glob
import os

from ..parser_postfreeze import parse
from . import evaluator as E
from .. import ast as A
from .. import picks as PK


def count_geo(g, c):
    from . import geo as G
    c[type(g).__name__] = c.get(type(g).__name__, 0) + 1
    for f in ("child", "a", "b", "profile"):
        v = getattr(g, f, None)
        if v is not None and hasattr(type(v), "__dataclass_fields__"):
            count_geo(v, c)
    for f in ("items",):
        for it in getattr(g, f, []) or []:
            if hasattr(type(it), "__dataclass_fields__"):
                count_geo(it, c)


def main(argv):
    files = []
    for a in argv:
        files += glob.glob(a)
    ok = 0
    for path in sorted(files):
        src = open(path).read()
        name = path.split("/")[-1]
        try:
            nodes = PK.program(parse(src), os.path.dirname(os.path.abspath(path)))
            sd = next(n for n in nodes if isinstance(n, A.ShapeDef))
            parts = E.eval_shape(sd, {})
            kinds = {}
            for _, g in parts:
                count_geo(g, kinds)
            params = E.shape_params(sd)
            anim = [k for k, v in params.items()
                    if v["kind"] in ("angle",) or (isinstance(v["domain"], tuple))]
            print(f"OK   {name:28s} {len(parts):2d} parts  "
                  f"anim={anim}  {kinds}")
            ok += 1
        except Exception as exc:
            print(f"FAIL {name:28s} {type(exc).__name__}: {exc}")
    print(f"\n{ok}/{len(files)} evaluated")
    return 0 if ok == len(files) else 1


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
