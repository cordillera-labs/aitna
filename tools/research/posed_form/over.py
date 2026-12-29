"""How many vertices of one written GLB are farther than ε from the exact form, and where:
`python over.py NAME OUTDIR BONES TIME [TIME ...]`, after `glb.py NAME OUTDIR MORPHS BONES`.

It reads the morph targets and their track back from the file."""
import json, os, struct, sys
os.environ["OPENBLAS_NUM_THREADS"] = "1"
import numpy as np
import shapes
from form import extract
from lower import Glb


def read(path):
    """The rest vertices, the targets, the key times and the morph weights, Z-up."""
    raw = open(path, "rb").read()
    n = struct.unpack("<I", raw[12:16])[0]
    doc, blob = json.loads(raw[20:20 + n]), raw[28 + n:]

    def get(i):
        a = doc["accessors"][i]
        view, c = doc["bufferViews"][a["bufferView"]], {"SCALAR": 1, "VEC3": 3}[a["type"]]
        at = view.get("byteOffset", 0) + a.get("byteOffset", 0)
        return np.frombuffer(blob, "<f4", a["count"] * c, at).reshape(-1, c).astype(float)

    def z_up(a):
        return np.c_[a[:, 0], -a[:, 2], a[:, 1]]
    prim, anim = doc["meshes"][0]["primitives"][0], doc["animations"][0]
    track = anim["samplers"][next(c for c in anim["channels"] if c["target"]["path"] == "weights")["sampler"]]
    targets = np.array([z_up(get(x["POSITION"])) for x in prim["targets"]])
    times = get(track["input"]).ravel()
    return z_up(get(prim["attributes"]["POSITION"])), targets, times / times[-1], get(track["output"]).reshape(-1, len(targets))


if __name__ == "__main__":
    name, out, bones = sys.argv[1], sys.argv[2], int(sys.argv[3])
    form = shapes.ALL[name]()
    v, t = extract(form, np.zeros(len(form.joints)), form.h, *form.bounds)
    rest, targets, key, track = read(os.path.join(out, name + ".glb"))
    assert abs(rest - v).max() < 1e-6, "the file has another rest mesh"
    g = Glb(form, v, t, 0, bones=bones)
    g.targets, g.key, g.track = targets, key, track
    eps = 1e-4 * np.linalg.norm(np.ptp(v, 0))
    for x in map(float, sys.argv[4:]):
        q, p = form.pose(x), g.at(x)
        d = np.linalg.norm(form.project(p, q) - p, axis=1)
        o = d > eps
        where = "at rest in %s .. %s" % (v[o].min(0).round(3), v[o].max(0).round(3)) if o.any() else ""
        print("t %.2f  worst %.3f mm, eps %.3f mm, %d of %d vertices over it %s" % (
            x, 1e3 * d.max(), 1e3 * eps, o.sum(), len(d), where), flush=True)
