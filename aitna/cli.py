"""Aitna checker CLI:  python -m aitna.cli FILE [FILE…] [--library] [--json]"""
import sys
import json
from .checker import check_file


def main(argv=None):
    argv = argv if argv is not None else sys.argv[1:]
    library = "--library" in argv
    as_json = "--json" in argv
    files = [a for a in argv if not a.startswith("--")]
    if not files:
        print("usage: python -m aitna.cli FILE [FILE…] [--library] [--json]")
        return 2
    results = [check_file(f, library=library) for f in files]
    if as_json:
        out = [{"file": r.name, "valid": r.valid,
                "errors": [str(d) for d in r.errors],
                "lints": [str(d) for d in r.lints],
                "shapes": r.shapes} for r in results]
        print(json.dumps(out, indent=2))
    else:
        for r in results:
            print(r.report())
    return 0 if all(r.valid for r in results) else 1


if __name__ == "__main__":
    raise SystemExit(main())
