"""Aitna checker CLI:
    python -m aitna.cli FILE [FILE…] [--library] [--json] [--no-improve] [--style=RULES]

Severity tiers: error > warn > improve > style.
- errors block; a file with zero errors is VALID.
- warnings and improvements are ON by default.
- --no-improve  suppresses I-* improvement suggestions.
- --style=RULES turns ON opt-in S-* style rules (comma-separated). Style is OFF
  unless requested. Individual rules: bevel, smooth, namedargs, consts, annotate,
  naming, magic. Profiles: art (=bevel,smooth), house (=namedargs,consts,annotate,
  naming,magic), all. e.g. --style=house  or  --style=bevel,consts  or  --style=all.
"""
import sys
import json
from .checker import check_file


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    library = "--library" in argv
    as_json = "--json" in argv
    improve = "--no-improve" not in argv
    styles = set()
    for a in argv:
        if a.startswith("--style=") or a.startswith("--styles="):
            styles |= {s.strip().lower() for s in a.split("=", 1)[1].split(",") if s.strip()}
    files = [a for a in argv if not a.startswith("--")]
    if not files:
        print("usage: python -m aitna.cli FILE [FILE…] [--library] [--json] "
              "[--no-improve] [--style=bevel,…|all]")
        return 2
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
