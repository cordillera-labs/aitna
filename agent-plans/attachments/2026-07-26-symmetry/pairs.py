"""Count the part pairs of the collision review, and the pairs that a symmetry group removes.

A pair class is an orbit of pairs under the group of the MOTION: an element g with a phase
maps the pose of the machine at time t to its pose at t + phase(g).

The input is a dump, `pairs_<asset>.txt`. To make it, print from `sweep` in
`rust/aitna-core/src/review/clash.rs`, before `jobs.sort_by_key`: `BODY <name> <joint>` for each
body, `JOB <a> <b> <poses> <moved>` for each job, and `POSES <n>`. Then review the asset with
`--tier=mechanism` and run `pairs.py <folder of the dumps>`.
"""
import sys, re, collections
def load(f):
    bodies, jobs, poses = {}, [], 0
    for l in open(f):
        w = l.split()
        if w[:1] == ["BODY"]: bodies[w[1]] = w[2]
        if w[:1] == ["JOB"]: jobs.append((w[1], w[2], int(w[3]), int(w[4])))
        if w[:1] == ["POSES"]: poses = int(w[1])
    return bodies, jobs, poses
def copy(name, fam):
    m = re.match(fam + r"__((?:\d+__)+)(.*)", name); return (tuple(map(int, m[1].split("__")[:-1])), m[2]) if m else None
def main(f, fam, act):
    bodies, jobs, poses = load(f); n = len(bodies)
    kind = collections.Counter(); wk = collections.Counter(); orb = {}
    for a, b, _, w in jobs:
        ca, cb = copy(a, fam), copy(b, fam)
        k = "inside one copy" if ca and cb and ca[0] == cb[0] else "copy against copy" if ca and cb else "copy against the rest" if ca or cb else "no copy"
        kind[k] += 1; wk[k] += w
        images = [tuple(sorted((c[1], g(c[0])) if c else (x, ()) for x, c in ((a, ca), (b, cb)))) for g in act]
        orb.setdefault((k, min(images)), []).append(w)
    tot = sum(wk.values())
    print(f"{f.split('_',1)[1]}: {n} parts, {n*(n-1)//2} pairs, {len(jobs)} pairs that the boxes let through, {poses} poses")
    for k in kind:
        cls = [v for (kk, _), v in orb.items() if kk == k]
        print(f"   {k:22s} pairs {kind[k]:5d}  work {100*wk[k]/tot:5.1f} %   classes {len(cls):5d}  work of one per class {100*sum(max(v) for v in cls)/tot:5.1f} %")
    print(f"   all                    pairs {len(jobs):5d}  classes {len(orb):5d}  work left {100*sum(max(v) for v in orb.values())/tot:.1f} %")
if __name__ == "__main__":
    S = sys.argv[1]
    I = lambda c: c
    # hexapod: legs in ring order RF RM RR LR LM LF. Left-right mirror: k -> 5 - k, with a half turn of phase
    main(S + "/pairs_hexapod.txt", "legs", [I, lambda c: (5 - c[0],) + c[1:]])
    main(S + "/pairs_solar_concentrator.txt", "heliostat_field", [I])
