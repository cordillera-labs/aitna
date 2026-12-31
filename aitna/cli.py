"""Aitna checker CLI:
    python -m aitna.cli FILE [FILE…] [--library] [--json] [--manifest] [--ir] [--no-improve] [--style=RULES]

- --manifest emits the serializable RIG manifest per shape (the per-copy expanded
  joint tree, DOF domains + cyclic bits, driver fan-out, and animation channels) —
  a consuming engine's view of the rig, not a validity check.
- --ir emits the full canonical asset IR per shape as versioned JSON (parts with
  Geo payloads, joints, instances, edges, finishes, channels — the backend-neutral
  wire format; see spec/aitna_asset_ir.md).

Severity tiers: error > warn > improve > style.
- errors block; a file with zero errors is VALID.
- warnings and improvements are ON by default.
- --no-improve  suppresses I-* improvement suggestions.
- --style=RULES turns ON opt-in S-* style rules (comma-separated). Style is OFF
  unless requested. Individual rules: bevel, namedargs, consts, annotate,
  naming, magic. Profiles: art (=bevel), house (=namedargs,consts,annotate,
  naming,magic), all. e.g. --style=house  or  --style=bevel,consts  or  --style=all.
"""
import sys
import json
import os
from . import vocab
from .checker import check_file


def _manifests(files):
    """`--manifest`: emit the serializable rig manifest (per-copy joint tree, DOF
    domains/cyclic, driver fan-out, channels) for every shape — a consuming
    engine's view of the rig (§4.10)."""
    from .parser_postfreeze import parse
    from . import ast as A
    from . import picks
    from .bpy.evaluator import build_manifest
    out = []
    for f in files:
        with open(f) as fh:
            nodes = parse(fh.read())
        bdir = os.path.dirname(os.path.abspath(f))
        shapes = [n.name for n in nodes if isinstance(n, A.ShapeDef)]
        nodes = picks.program(nodes, bdir)
        for n in nodes:
            if isinstance(n, A.ShapeDef) and n.name in shapes:
                out.append(build_manifest(n, {}, program=nodes, base_dir=bdir))
    return out


def _asset_irs(files):
    """`--ir`: emit the canonical backend-neutral asset IR (versioned JSON wire
    format) for every shape — the compiler's public boundary (aitna/ir.py)."""
    from .parser_postfreeze import parse
    from . import ast as A
    from . import picks
    from . import ir
    out = []
    for f in files:
        with open(f) as fh:
            nodes = parse(fh.read())
        bdir = os.path.dirname(os.path.abspath(f))
        shapes = [n.name for n in nodes if isinstance(n, A.ShapeDef)]
        nodes = picks.program(nodes, bdir)
        for n in nodes:
            if isinstance(n, A.ShapeDef) and n.name in shapes:
                out.append(ir.asset_to_json(
                    ir.compile_ir(n, {}, program=nodes, base_dir=bdir, source=f)))
    return out


_FLAGS = ("--library", "--json", "--manifest", "--ir", "--no-improve", "--style=", "--styles=")


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    for a in argv:
        name = a.split("=", 1)[0] + "=" * ("=" in a)
        if a.startswith("-") and name not in _FLAGS:
            near = vocab.nearest_name(name, _FLAGS)
            print(f"aitna.cli: unknown option {a}; " + (f"did you mean {near}?" if near else
                  f"the options are {', '.join(_FLAGS)}"), file=sys.stderr)
            return 2
    library = "--library" in argv
    as_json = "--json" in argv
    manifest = "--manifest" in argv
    asset_ir = "--ir" in argv
    improve = "--no-improve" not in argv
    styles = set()
    for a in argv:
        if a.startswith("--style=") or a.startswith("--styles="):
            styles |= {s.strip().lower() for s in a.split("=", 1)[1].split(",") if s.strip()}
    files = [a for a in argv if not a.startswith("--")]
    if not files:
        print("usage: python -m aitna.cli FILE [FILE…] [--library] [--json] "
              "[--manifest] [--no-improve] [--style=bevel,…|all]")
        return 2
    if manifest:
        print(json.dumps(_manifests(files), indent=2))
        return 0
    if asset_ir:
        print(json.dumps(_asset_irs(files), indent=2))
        return 0
    results = [check_file(f, library=library, improvements=improve, styles=styles) for f in files]
    if as_json:
        out = [{"file": r.name, "valid": r.valid,
                "errors": [str(d) for d in r.errors],
                "warnings": [str(d) for d in r.lints],
                "improvements": [str(d) for d in r.improvements],
                "styles": [str(d) for d in r.styles],
                "shapes": r.shapes,
                "rigs": r.rigs} for r in results]
        print(json.dumps(out, indent=2))
    else:
        for r in results:
            print(r.report())
    return 0 if all(r.valid for r in results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
