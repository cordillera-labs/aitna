"""Which assets of the render parity have a GLB that differs from the one of `main`.

    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/parity_exports.py hash OUT.json
    AITNA_RUST_BIN=rust/target/release/aitna python3 tools/ci/parity_exports.py parts BASE.json
    python3 tools/ci/parity_exports.py parts --all

`hash` writes the SHA-256 of the GLB of each asset. A push to `main` keeps that file in the cache.
`parts` prints a JSON list for the matrix of `blender.yml`: each row is the names of one job, with
commas. It takes the assets whose hash differs from `BASE.json`. With no such file it takes them all.

The rule sees OUR side alone. A change of the reference side (`aitna/bpy/`) with the same GLBs
renders nothing here, and the daily run finds it.
"""
import hashlib
import json
import os
import sys
import tempfile
from concurrent.futures import ThreadPoolExecutor

REPO = os.path.dirname(os.path.dirname(os.path.dirname(os.path.abspath(__file__))))
sys.path.insert(0, REPO)

from aitna.bpy.parity_slice import SLICE, export_glb, name_of, parts  # noqa: E402

JOBS = 3


def hashes():
    """The hash of each GLB. An export that fails has the hash `None`, which equals no other."""
    binary = os.environ.get("AITNA_RUST_BIN", os.path.join(REPO, "rust/target/release/aitna"))
    if not os.path.exists(binary):
        raise SystemExit(f"parity_exports: no binary at {binary}")
    with tempfile.TemporaryDirectory() as tmp, ThreadPoolExecutor(os.cpu_count()) as pool:
        def one(path):
            glb = os.path.join(tmp, name_of(path) + ".glb")
            why, _ = export_glb(binary, path, glb)
            if why is not None:
                print(f"{name_of(path)}: the export failed: {why.strip()[:200]}", file=sys.stderr)
                return None
            with open(glb, "rb") as fh:
                return hashlib.sha256(fh.read()).hexdigest()
        return dict(zip(map(name_of, SLICE), pool.map(one, SLICE)))


def moved(now, base):
    """An asset with no hash, here or there, moved: the gate then says what is wrong with it."""
    return [n for n, h in now.items() if h is None or base.get(n) != h]


def main(argv):
    if argv[:1] == ["hash"] and len(argv) == 2:
        with open(argv[1], "w") as fh:
            json.dump(hashes(), fh, indent=1)
    elif argv[:1] == ["parts"] and len(argv) == 2:
        names = [name_of(p) for p in SLICE]
        if argv[1] != "--all":
            base = {}
            if os.path.exists(argv[1]):
                with open(argv[1]) as fh:
                    base = json.load(fh)
            else:
                print("no hashes of `main`: each asset renders", file=sys.stderr)
            names = moved(hashes(), base)
        print(f"{len(names)} of {len(SLICE)} assets render: {' '.join(names)}", file=sys.stderr)
        print(json.dumps([",".join(p) for p in parts(names, JOBS)]))
    else:
        raise SystemExit(__doc__)


if __name__ == "__main__":
    main(sys.argv[1:])
