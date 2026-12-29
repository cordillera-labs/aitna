"""Measure where each foot of a walker goes, on the exported GLB.

A foot is the lowest cluster of vertices of one leg. For each phase of the clock the
script writes the source with that default, exports it with the Rust kernel, and reads the
vertices in world space. In the stance half (the foot is low) the velocity of the foot is
minus the push on the body. The sum over the legs is the drive of the machine.
"""
import json, math, os, re, struct, subprocess, sys, tempfile
import numpy as np
R = os.environ.get("AITNA_RUST_BIN", "rust/target/release/aitna")

def glb_parts(path):
    b = open(path, "rb").read(); n = struct.unpack("<I", b[12:16])[0]
    j = json.loads(b[20:20 + n]); bin_ = b[28 + n:]
    def local(nd):
        if "matrix" in nd: return np.array(nd["matrix"], float).reshape(4, 4).T
        t = nd.get("translation", [0, 0, 0]); q = nd.get("rotation", [0, 0, 0, 1]); s = nd.get("scale", [1, 1, 1])
        x, y, z, w = q
        r = np.array([[1-2*(y*y+z*z), 2*(x*y-z*w), 2*(x*z+y*w)], [2*(x*y+z*w), 1-2*(x*x+z*z), 2*(y*z-x*w)], [2*(x*z-y*w), 2*(y*z+x*w), 1-2*(x*x+y*y)]])
        m = np.eye(4); m[:3, :3] = r * np.array(s); m[:3, 3] = t; return m
    out = {}
    def walk(i, m):
        nd = j["nodes"][i]; m = m @ local(nd)
        if "mesh" in nd:
            vs = []
            for p in j["meshes"][nd["mesh"]]["primitives"]:
                a = j["accessors"][p["attributes"]["POSITION"]]; bv = j["bufferViews"][a["bufferView"]]
                o = bv.get("byteOffset", 0) + a.get("byteOffset", 0); st = bv.get("byteStride", 12)
                vs.append(np.array([struct.unpack_from("<3f", bin_, o + k * st) for k in range(a["count"])]))
            v = np.vstack(vs); w = (m @ np.c_[v, np.ones(len(v))].T).T[:, :3]
            # glTF is Y-up; Aitna is Z-up: (x, y, z)_aitna = (x, -z, y)_gltf
            out[nd.get("name", str(i))] = np.c_[w[:, 0], -w[:, 2], w[:, 1]]
        for c in nd.get("children", []): walk(c, m)
    for r in j["scenes"][j.get("scene", 0)]["nodes"]: walk(r, np.eye(4))
    return out

def pose(src, clock, value, base):
    m = list(re.finditer(r"param %s: angle in [^=\n]*= ([-\w.]+)" % clock, src))[-1]   # the entry shape is last
    s = src[:m.start(1)] + repr(value) + src[m.end(1):]
    f = tempfile.NamedTemporaryFile("w", suffix=".aitna", dir=base, delete=False); f.write(s); f.close()
    g = f.name + ".glb"
    p = subprocess.run([R, "export", "glb", f.name, "-o", g], capture_output=True, text=True)
    assert os.path.exists(g), p.stderr
    v = glb_parts(g); os.unlink(f.name); os.unlink(g); return v

def foot_tracks(path, clock, feet, n=16, domain=(0, math.tau)):
    src = open(path).read(); base = os.path.dirname(os.path.abspath(path)); tr = []
    for k in range(n):
        tr.append(feet(pose(src, clock, domain[0] + (domain[1] - domain[0]) * k / n, base)))
    return np.array(tr)          # (time, leg, xyz)

def report(name, tr):
    n = len(tr); vel = (np.roll(tr, -1, 0) - np.roll(tr, 1, 0)) * n / 2       # per cycle
    z = tr[:, :, 2]; mid = (z.max(0) + z.min(0)) / 2; stance = z <= mid
    c = tr.mean((0, 1)); drive = []; turn = 0
    for l in range(tr.shape[1]):
        s = stance[:, l] if z[:, l].max() - z[:, l].min() > 1e-6 else np.ones(n, bool)
        p = -vel[s, l].mean(0); drive.append(p); r = tr[:, l].mean(0) - c; turn += r[0] * p[1] - r[1] * p[0]
    drive = np.array(drive)
    print(f"{name}: {tr.shape[1]} feet; push of each foot (x, y) per cycle:")
    print("   ", " ".join(f"({a:+.2f},{b:+.2f})" for a, b in drive[:, :2]))
    print(f"    total push = ({drive[:,0].sum():+.3f}, {drive[:,1].sum():+.3f})   total turning moment = {turn:+.3f}   sum of |push| = {np.linalg.norm(drive[:,:2],axis=1).sum():.3f}")
