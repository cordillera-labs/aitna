"""Write a lowered form as a GLB, and write the same form for the shader page.

`python glb.py NAME OUTDIR MORPHS [BONES]` gives NAME.glb and NAME.json. The layout of the file
is that of `rust/aitna-wasm/src/realize.rs` on feat/skinned-deformation-phase1: one
node for each joint in a rest tree, inverse binds in Y-up, four slots for each vertex,
morphs before the skin, and one clip that drives the nodes and the morph weights. That
writer itself takes only weights of its ramp algebra, so it cannot hold these.
"""
import json, os, struct, sys
os.environ.setdefault("OPENBLAS_NUM_THREADS", "1")
import numpy as np
import shapes
from form import extract
from lower import Glb

SECONDS, FRAMES = 4.0, 100
UP = np.array([[1, 0, 0], [0, 0, 1], [0, -1, 0]], float)      # Z-up to Y-up


def normals(v, t):
    n = np.zeros_like(v)
    f = np.cross(v[t[:, 1]] - v[t[:, 0]], v[t[:, 2]] - v[t[:, 0]])
    for c in range(3):
        for a in range(3):
            n[:, a] += np.bincount(t[:, c], f[:, a], len(v))
    return n / np.maximum(np.linalg.norm(n, axis=1), 1e-300)[:, None]


def quat(R):
    """(x, y, z, w) of a rotation matrix, by the largest term."""
    d = np.r_[R[0, 0], R[1, 1], R[2, 2], np.trace(R)]
    i = d.argmax()
    if i == 3:
        q = np.r_[R[2, 1] - R[1, 2], R[0, 2] - R[2, 0], R[1, 0] - R[0, 1], 1 + d[3]]
    else:
        j, k = (i + 1) % 3, (i + 2) % 3
        q = np.zeros(4)
        q[i], q[j], q[k] = 1 + 2 * d[i] - d[3], R[j, i] + R[i, j], R[k, i] + R[i, k]
        q[3] = R[k, j] - R[j, k]
    return q / np.linalg.norm(q)


SKINS = {"tail": ((0.20, 0.42, 0.34), (0.95, 0.62, 0.16)),
         "stalk": ((0.17, 0.15, 0.23), (0.55, 1.00, 0.90)),
         "elbow": ((0.78, 0.50, 0.40), (0.62, 0.22, 0.18))}


def colour_factor(form, v):
    """0 for the first colour, 1 for the second: the mask on the tail, else the mix
    factor of the ellipsoid that is not the body (the lure, the muscle)."""
    if form.mask:
        return form.mask(v)
    w = form.evaluate(v, np.zeros(len(form.joints)))[1]
    return w[-1] if form.name == "stalk" else w[1]


def write(path, g):
    form, blob, views, acc = g.form, bytearray(), [], []

    def add(a, kind, bounds=False, comp=5126):
        a = np.asarray(a, {5126: "<f4", 5123: "<u2", 5125: "<u4"}[comp])
        blob.extend(b"\0" * (-len(blob) % 4))
        views.append(dict(buffer=0, byteOffset=len(blob), byteLength=a.nbytes))
        blob.extend(a.tobytes())
        d = dict(bufferView=len(views) - 1, componentType=comp, type=kind,
                 count=a.size // {"SCALAR": 1, "VEC3": 3, "VEC4": 4, "MAT4": 16}[kind])
        if bounds:
            r = a.reshape(d["count"], -1)
            d.update(min=r.min(0).tolist(), max=r.max(0).tolist())
        acc.append(d)
        return len(acc) - 1

    n = normals(g.v, g.t)
    bones = np.unique(np.r_[0, np.flatnonzero(g.w.max(0) > 0)])
    w4 = g.w[:, bones]
    slots = np.argsort(-w4, 1)[:, :4]
    ws = np.take_along_axis(w4, slots, 1)
    if slots.shape[1] < 4:
        pad = ((0, 0), (0, 4 - slots.shape[1]))
        slots, ws = np.pad(slots, pad), np.pad(ws, pad)
    slots = np.where(ws > 0, slots, 0)
    a, b = (np.array(c) for c in SKINS[form.name])
    m = colour_factor(form, g.v)[:, None]
    attrs = dict(POSITION=add(g.v @ UP.T, "VEC3", True), NORMAL=add(n @ UP.T, "VEC3"),
                 COLOR_0=add(np.c_[a * (1 - m) + b * m, np.ones(len(m))], "VEC4"),
                 JOINTS_0=add(slots, "VEC4", comp=5123), WEIGHTS_0=add(ws, "VEC4"))
    prim = dict(attributes=attrs, indices=add(g.t.reshape(-1), "SCALAR", comp=5125), material=0)
    if len(g.targets):
        prim["targets"] = [dict(POSITION=add(x @ UP.T, "VEC3", True),
                                NORMAL=add((normals(g.v + x, g.t) - n) @ UP.T, "VEC3")) for x in g.targets]
    # node 0: the skinned mesh; then a chain of the bones, the fixed body first
    P = [np.asarray(form.joints[b - 1][1], float) if b else np.zeros(3) for b in bones]
    nodes = [dict(name=form.name, mesh=0, skin=0)]
    for i, p in enumerate(P):
        node = dict(name=f"bone_{i}", translation=(UP @ (p - (P[i - 1] if i else 0))).tolist())
        if i + 1 < len(P):
            node["children"] = [i + 2]
        nodes.append(node)
    ibm = np.tile(np.eye(4), (len(P), 1, 1))
    ibm[:, 3, :3] = [-(UP @ p) for p in P]                   # column-major
    key = np.arange(FRAMES + 1) / FRAMES
    time = add(key * SECONDS, "SCALAR", True)
    samplers, channels = [], []

    def channel(node, path, values, kind):
        samplers.append(dict(input=time, output=add(values, kind), interpolation="LINEAR"))
        channels.append(dict(sampler=len(samplers) - 1, target=dict(node=node, path=path)))
    worlds = [form.worlds(form.pose(x)) for x in key]
    for i in range(1, len(bones)):
        turn, shift = [], []
        for W in worlds:
            (Ra, ta), (Rb, tb) = W[bones[i - 1]], W[bones[i]]
            turn.append(quat(UP @ Ra.T @ Rb @ UP.T))
            shift.append(UP @ (Ra.T @ (Rb @ P[i] + tb - Ra @ P[i - 1] - ta)))
        turn = np.array(turn)
        for f in range(1, len(turn)):                        # the short way between two keys
            turn[f] *= 1 if turn[f] @ turn[f - 1] >= 0 else -1
        channel(i + 1, "rotation", turn, "VEC4")
        if np.ptp(shift, axis=0).max() > 1e-9:
            channel(i + 1, "translation", np.array(shift), "VEC3")
    mesh = dict(primitives=[prim])
    if len(g.targets):
        w = np.stack([np.interp(key, g.key, g.track[:, i]) for i in range(len(g.targets))], 1)
        mesh["weights"] = [0.0] * len(g.targets)
        channel(0, "weights", w, "SCALAR")
    doc = dict(asset=dict(version="2.0", generator="posed_form experiment"), scene=0,
               scenes=[dict(nodes=[0, 1])], nodes=nodes, meshes=[mesh],
               skins=[dict(joints=list(range(1, len(P) + 1)), inverseBindMatrices=add(ibm, "MAT4"))],
               materials=[dict(pbrMetallicRoughness=dict(metallicFactor=0, roughnessFactor=0.6))],
               animations=[dict(name="loop", samplers=samplers, channels=channels)],
               accessors=acc, bufferViews=views)
    blob.extend(b"\0" * (-len(blob) % 4))
    doc["buffers"] = [dict(byteLength=len(blob))]
    js = json.dumps(doc).encode()
    js += b" " * (-len(js) % 4)
    with open(path, "wb") as fh:
        fh.write(struct.pack("<4sII", b"glTF", 2, 28 + len(js) + len(blob)))
        fh.write(struct.pack("<I4s", len(js), b"JSON") + js + struct.pack("<I4s", len(blob), b"BIN\0") + blob)
    return os.path.getsize(path)


def shader_data(form):
    """What the shader needs: the constants, and the uniforms of each frame."""
    frames, tubes = [], [p for p in form.pieces if p.kind == "tube"]
    for i in range(FRAMES):
        q = form.pose(i / FRAMES)
        W = form.worlds(q)
        rigid = [None if p.kind == "tube" else np.r_[W[p.joint + 1][0].ravel(), W[p.joint + 1][1]].tolist()
                 for p in form.pieces]
        args = [[] if p.kind == "tube" else np.concatenate([np.ravel(a) for a in p.args(q)]).tolist()
                for p in form.pieces]
        f = dict(args=args, mats=rigid)
        for tube in tubes:
            c, R, t = tube.line(W)
            f.update(line=np.c_[c, tube.r].round(9).tolist(), turns=np.c_[R.reshape(-1, 9), t].round(9).tolist())
        frames.append(f)
    return dict(name=form.name, kinds=[p.kind for p in form.pieces], k=form.k, reach=form.reach,
                address=form.address, height=form.height,
                spots=form.mask.centres.tolist() if form.mask else [],
                spot_radius=form.mask.radius if form.mask else 0,
                stations=len(tubes[0].p) if tubes else 0, colours=SKINS[form.name], frames=frames)


if __name__ == "__main__":
    # NAME OUTDIR MORPHS [BONES], and `each` or `const` for the two other readings
    name, out, morphs = sys.argv[1], sys.argv[2], int(sys.argv[3])
    bones = next((int(a) for a in sys.argv[4:] if a.isdigit()), None)
    kw = {k: v for k, v in (("address", "each"), ("reach", "const")) if v in sys.argv}
    form = shapes.ALL[name](**kw)
    v, t = extract(form, np.zeros(len(form.joints)), form.h, *form.bounds)
    g = Glb(form, v, t, morphs, bones=bones)
    size = write(f"{out}/{name}.glb", g)
    json.dump(shader_data(form), open(f"{out}/{name}.json", "w"))
    # the vertices that a player must give, to test the file in another program
    check = {str(x): g.at(x)[::997].round(9).tolist() for x in (0.0, 0.25, 0.5, 0.62)}
    json.dump(dict(step=997, at=check), open(f"{out}/{name}.check.json", "w"))
    # extractions of the exact form, for the depth test of the shader
    for i in (20, 45, 70):
        p, f = extract(form, form.pose(i / FRAMES), form.h, *form.bounds)
        with open(f"{out}/{name}.pose{i}.bin", "wb") as fh:
            fh.write(np.array([len(p), len(f)], "<u4").tobytes() + p.astype("<f4").tobytes() + f.astype("<u4").tobytes())
    print(name, len(v), "vertices", (g.w.max(0) > 0).sum(), "bones", morphs, "morphs", size, "bytes")
