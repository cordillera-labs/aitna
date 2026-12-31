"""Aitna IDE service — the local compiler+geometry backend for the web IDE.

    python -m aitna.service [--port 5177] [--root designs]
                            [--blender blender] [--ui ide/dist]

Loads and saves .aitna designs under --root (default: the `designs/` workspace).
Point --root at aitna/assets/lib to browse/fork the shipped library.

Pure-Python HTTP (stdlib only). Fast endpoints run the pure compiler in-process;
mesh builds go to ONE warm Blender child (aitna/bpy/ide_worker.py — the
WARM_BLENDER_DESIGN pattern), guarded by a geometry-hash cache so edits that
only touch params / animation / materials-in-place never pay a Blender round
trip (E-ANIM guarantees animated params can't change meshes — that invariant is
what makes the fast path sound).

API (JSON unless noted; CORS open — the vite dev server runs on another port):

  GET  /api/files                     → {"files": ["robot_rover.aitna", …]}
  GET  /api/file?path=REL             → {"path", "source"}
  GET  /api/docs?name=cheatsheet|opsem → {"name", "markdown"}  (whitelisted)
  PUT  /api/file      {path, source}  → {"ok": true}   (workspace-jailed)
  POST /api/check     {source, path}  → {"valid", "diagnostics":[{code,msg,line,
                                          col,severity}], "shapes", "rigs"}
  POST /api/ir        {source, path, shape?}
                                      → {"asset": <aitna_ir wire JSON>,
                                         "geo_hash": h, "skips": […]}
  POST /api/glb       {source, path, shape?, geo_hash?, lint_tier?}
                                      → GLB bytes (model/gltf-binary),
                                        X-Geo-Hash header; 304 if geo_hash
                                        matches the current build
  POST /api/synthesize {source, path, part, point:[x,y,z], normal?, shape?, params?}
                                      → {"candidates": [{text, kind, faces, family
                                         [, span, suggest]}], "shape"}  (face-paint
                                         reverse lookup; runs in the warm worker)
  POST /api/edit      {op, source, path, …}
                                      → {"path", "source", …}  (structured source
                                         mutation via edit.py — op ∈ add_finish
                                         {selector, material} | name_operand {span,
                                         name} | delete {line, col}; checker-gated,
                                         a refused edit is 400 {"refused": true})

Shape selection: explicit `shape`, else the ShapeDef matching the file stem,
else the last ShapeDef (same rule as the Blender worker/export).
"""
from __future__ import annotations

import argparse
import hashlib
import json
import math
import os
import queue
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

from . import ast as A
from . import clips
from . import ir
from . import modules
from . import picks
from . import edit as _edit          # pure-python source-mutation seam (finish/naming)
from .checker import check_text
from .parser_postfreeze import parse
# span-exact source rewrites (AST-located literals; no pattern matching) --
# re-exported under the same names the endpoints and tests call
from .rewrite import (
    rewrite_move_literal, rewrite_move_literal_vec, rewrite_rotate_literal,
    rewrite_scalar_literal, rewrite_scale_literal_vec, rewrite_scale_value_literal,
    rewrite_scalar_components_literal, rewrite_frame_orientation_components,
    rewrite_rotated_vec_components, rewrite_axis_segment_components_move,
    rewrite_axis_segment_components_rotate, rewrite_anchor_origin_literal,
    rewrite_mount_origin_literal, rewrite_mount_sample_literal,
    rewrite_placement_literal, rewrite_frame_orientation_literal,
    rewrite_anchor_orientation_literal, rewrite_mount_orientation_literal,
)

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(HERE)

EVAL_LOCK = threading.Lock()      # the evaluator keeps module-level state
WORKER_LOCK = threading.Lock()    # one Blender, one job at a time

CFG = {
    # The editable design workspace: the IDE loads and saves here by default.
    # Shipped library sources live in aitna/assets/lib (fork them in with
    # `--root aitna/assets/lib`, or copy a file into designs/ to start).
    "root": os.path.join(SKILL, "designs"),
    "blender": os.environ.get("BLENDER", "blender"),
    "ui": None,
    "job_timeout": 300.0,
}
DOCS = {                          # /api/docs?name=... -> spec/*.md (whitelist, no path traversal)
    "cheatsheet": "aitna_cheatsheet.md",
    "opsem": "aitna_operational_semantics.md",
}
CACHE_DIR = tempfile.mkdtemp(prefix="aitna-ide-")
GLB_CACHE: dict = {}              # (path, shape, lint tier) -> cached GLB + review
_JOB_IDS = __import__("itertools").count(1)

_worker = {"proc": None}


# --------------------------------------------------------------------------- #
#  compiler helpers (pure)                                                     #
# --------------------------------------------------------------------------- #
def _pick_shape(nodes, path, want):
    shapes = [n for n in nodes if isinstance(n, A.ShapeDef)]
    if not shapes:
        raise ValueError("no shape in file")
    if want:
        for n in shapes:
            if n.name == want:
                return n
        raise ValueError(f"shape '{want}' not in file")
    stem = os.path.splitext(os.path.basename(path))[0]
    return next((n for n in shapes if n.name == stem), shapes[-1])


def _geo_hash(asset: ir.AssetIR) -> str:
    """Rebuild key = TWO separable content sub-tree hashes concatenated, so an
    incremental rebuild can tell a MATERIAL edit from a GEOMETRY one:

      geo_key      = sha256(parts[].geo)      — the mesh bake
      material_key = sha256(asset.finishes)   — the material/finish bake

    Materials now live in the IR (DECISIONS 8c88f54: the shape's OWN direct/
    composition-site finishes are seeded into AssetIR.finishes, no longer only the
    instanced ones), so a colour/finish edit changes ONLY `material_key` while a
    pose/param edit leaves it untouched — the fast path is preserved by STRUCTURE
    (no more source re-scan). Channel/param metadata deliberately does NOT
    invalidate either sub-key."""
    def _h(payload) -> str:
        return hashlib.sha256(
            json.dumps(payload, sort_keys=True).encode()).hexdigest()[:24]

    geo_key = _h([(p.id, ir.geo_to_json(p.geo)) for p in asset.parts])
    material_key = _h([ir.geo_to_json(f) for f in asset.finishes])
    return geo_key + material_key


def _request_overlays(body) -> dict[str, str]:
    raw = body.get("overlays") or {}
    out = {}
    if not isinstance(raw, dict):
        return out
    for rel, src in raw.items():
        if isinstance(rel, str) and isinstance(src, str):
            out[_safe_rel(rel)] = src
    return out


def _structured_drops(skip_strs, source: str):
    """`AssetIR.skips` (`"{shape}:{part}: {msg}"`) → editor-renderable diagnostics
    (a source line + message per DROPPED / errored part). These are the IR's own
    dropped-node records — an eval-time `E-CAP` (e.g. an `attach` onto an
    un-chartable face), a boolean that annihilated a part, a frozen joint — which
    `/api/ir` already carries; the editor renders them as error markers so a
    silently-dropped part is VISIBLE, not a mystery."""
    lines = source.splitlines()

    def decl_line(part: str) -> int:
        if part.startswith("attach@"):        # the attach loop stamps its own line
            try:
                return int(part.split("@", 1)[1])
            except ValueError:
                return 1
        # a labelled drop names the STATEMENT it belongs to: `attach foo` → the
        # attach line (where the failure is), a bare `foo`/`joint foo` → its decl.
        want = "attach" if part.startswith("attach ") else None
        name = part.split()[-1]
        for i, ln in enumerate(lines, 1):
            toks = ln.split()
            if len(toks) < 2 or toks[1].rstrip("=(:") != name:
                continue
            if want == "attach" and toks[0] == "attach":
                return i
            if want is None and toks[0] in ("part", "joint"):
                return i
        return 1

    out = []
    for s in skip_strs:
        head, _, msg = s.partition(": ")      # split off the "{shape}:{part}" head
        part = head.split(":", 1)[1] if ":" in head else head
        out.append({"line": decl_line(part), "part": part, "message": msg or s})
    return out


def compile_asset(source: str, rel_path: str, shape=None, params=None, overlays=None):
    """(asset_json, geo_hash, shape_name) for the editor's CURRENT text at an
    optional build-time param binding (the IDE's geometry-param sliders)."""
    base_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    with modules.source_overlays(CFG["root"], overlays):
        nodes = parse(source)
        name = _pick_shape(nodes, rel_path, shape).name
        nodes, params = picks.prepare(nodes, base_dir, name, params)
        sd = _pick_shape(nodes, rel_path, name)
        with EVAL_LOCK:
            asset = ir.compile_ir(sd, dict(params or {}), program=nodes,
                                  base_dir=base_dir,
                                  source=os.path.join(CFG["root"], rel_path),
                                  source_root=CFG["root"])
    return ir.asset_to_json(asset), _geo_hash(asset), sd.name


TRACK_CACHE: dict = {}


def channel_tracks(source: str, rel_path: str, shape=None, samples=24, overlays=None,
                   params=None, each=map):
    """Per-channel DOF tracks: for each `animate` channel, sample the whole
    assembly's joint DOF magnitudes across the channel's domain (via
    evaluator.dof_values — the same per-frame re-assembly drive_rig uses), so a
    runtime that cannot evaluate Aitna expressions can still pose COUPLED
    joints by interpolating these tables. Direct joint channels don't need a
    table (the client drives the DOF straight); they're included anyway for
    uniformity when listed as drivers.

    `params` is the slider binding. Every sample binds `params` plus the
    driver, so the table belongs to the design on screen. The cache compares
    `params` beside the rig key, because a slider can change a coupled DOF
    and leave the rig record as it was.

    `each` is the `map` over the samples, which do not depend on each other. A
    corpus gate gives one that uses all the cores."""
    params = dict(params or {})
    base_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    with modules.source_overlays(CFG["root"], overlays):
        nodes = parse(source)
        name = _pick_shape(nodes, rel_path, shape).name
        nodes, params = picks.prepare(nodes, base_dir, name, params)
        sd = _pick_shape(nodes, rel_path, name)
        with EVAL_LOCK:
            from .bpy import evaluator as E
            asset = ir.compile_ir(sd, dict(params), program=nodes, base_dir=base_dir)
            key = hashlib.sha256(json.dumps(
                [rel_path, sd.name, samples,
                 [[j.id, j.kind, j.dof, j.rest, j.domain, list(j.drivers)]
                  for j in asset.joints],
                 [[c.name, c.mode, c.domain, c.period] for c in asset.channels],
                 sorted(asset.drivers)], sort_keys=True, default=str).encode()
            ).hexdigest()[:24]
            hit = TRACK_CACHE.get((rel_path, sd.name))
            if hit and hit["key"] == key and hit["params"] == params:
                return hit["tracks"]
            metas = {n: dict(m) for n, m in E.shape_params(sd, nodes, base_dir).items()}
            out = {"rig_key": key, "samples": samples, "channels": {}}
            shown = clips.view([
                (ch, {**metas.get(ch.name, {}), "mode": ch.mode, "period": ch.period,
                      **({"domain": ch.domain} if ch.domain else {}), "clip": ch.clip and (ch.clip,)})
                for ch in asset.channels])
            for ch, _ in shown:
                if ch.name not in asset.drivers:
                    continue                      # direct joint channel — no table
                dom = ch.domain or metas.get(ch.name, {}).get("domain")
                if not isinstance(dom, (tuple, list)):
                    dom = (0.0, 2 * math.pi) \
                        if metas.get(ch.name, {}).get("kind") == "angle" else (0.0, 1.0)
                lo, hi = float(dom[0]), float(dom[1])
                vals = [lo + (hi - lo) * i / (samples - 1) for i in range(samples)]
                joints: dict = {}
                # dof_values and the IR both speak the canonical `::` joint
                # id (A8/R7 unification) — no bridge needed.
                for dv in each(lambda v: E.dof_values(
                        sd, {**params, ch.name: v}, program=nodes,
                        base_dir=base_dir), vals):
                    for jn in asset.drivers[ch.name]:
                        joints.setdefault(jn, []).append(
                            round(dv.get(jn, 0.0), 9))
                out["channels"][ch.name] = {"domain": [lo, hi], "values": vals,
                                            "joints": joints}
            TRACK_CACHE[(rel_path, sd.name)] = {"key": key, "params": params,
                                                "tracks": out}
            return out


# --------------------------------------------------------------------------- #
#  warm Blender worker                                                         #
# --------------------------------------------------------------------------- #
def _reap(proc):
    """Kill the worker (if still alive) and wait() so the kernel reaps it.
    Every site that discards a worker must call this — a killed/dropped child
    that is never wait()ed lingers as a <defunct> zombie under this service."""
    if proc is None:
        return
    try:
        if proc.poll() is None:
            proc.kill()
        proc.wait(timeout=5)
    except Exception:
        pass


def _spawn_worker():
    proc = subprocess.Popen(
        [CFG["blender"], "-b", "-P", os.path.join(HERE, "bpy", "ide_worker.py")],
        stdin=subprocess.PIPE, stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL, text=True, cwd=SKILL)
    # a dedicated reader thread pumps stdout into a queue: select()-on-a-
    # buffered-stream starves (readline buffers past the fd), and Blender's
    # own chatter shares the pipe with the @@RESULT frames.
    q: queue.Queue = queue.Queue()

    def pump():
        for raw in proc.stdout:
            line = raw.strip()
            if line.startswith("@@RESULT "):
                q.put(json.loads(line[len("@@RESULT "):]))
            elif line:
                print(f"  [worker] {line}", file=sys.stderr)
        q.put(None)                                   # EOF sentinel

    threading.Thread(target=pump, daemon=True).start()
    proc._aitna_results = q                           # type: ignore[attr-defined]
    res = _read_result(proc, timeout=120.0)
    if not (res and res.get("ready")):
        _reap(proc)
        raise RuntimeError("Blender worker failed to start")
    return proc


def _read_result(proc, timeout):
    """Next @@RESULT frame from the worker's reader queue; None on timeout/EOF."""
    try:
        return proc._aitna_results.get(timeout=timeout)
    except queue.Empty:
        return None


def worker_job(job: dict) -> dict:
    with WORKER_LOCK:
        proc = _worker["proc"]
        if proc is None or proc.poll() is not None:
            print("  [service] starting Blender worker…", file=sys.stderr)
            proc = _worker["proc"] = _spawn_worker()
        try:
            proc.stdin.write(json.dumps(job) + "\n")
            proc.stdin.flush()
        except (BrokenPipeError, OSError):
            _reap(proc)
            _worker["proc"] = None
            return {"ok": False, "error": "worker pipe broken (respawn on retry)"}
        res = _read_result(proc, CFG["job_timeout"])
        if res is None:                      # hang (boolean landmine) or crash
            _reap(proc)
            _worker["proc"] = None
            return {"ok": False,
                    "error": f"worker timed out/died after {CFG['job_timeout']}s "
                             f"(killed; respawns on next request)"}
        return res


def apply_edit_op(op, source, base_dir, body):
    """Dispatch one `/api/edit` structured mutation to the edit.py seam. Pure (no
    Blender, no HTTP) so it is unit-testable; returns (new_source, info) or raises
    ValueError/KeyError (a refusal — the caller maps it to a 400)."""
    if op == "add_finish":
        # upsert: repaint an existing finish on the same target in place, else insert
        # (grouped with the finish run) — never stack a duplicate (N-FINISH-OVERRIDE).
        return _edit.upsert_finish(source, body["selector"], body["material"],
                                   shape=body.get("shape"), base_dir=base_dir)
    if op == "replace":
        return _edit.replace_statement(source, int(body["line"]), int(body["col"]),
                                       body["text"], base_dir=base_dir)
    if op == "name_operand":
        return _edit.extract_to_let(source, tuple(body["span"]), body["name"],
                                    ann=body.get("ann") or "Solid",
                                    shape=body.get("shape"), base_dir=base_dir)
    if op == "name_surface":
        # name a FACE: author `surface <name> = <selector>` (a reusable region handle)
        return _edit.name_surface(source, body["name"], body["selector"],
                                  shape=body.get("shape"), base_dir=base_dir)
    if op == "delete":
        return _edit.delete_statement(source, int(body["line"]), int(body["col"]),
                                      base_dir=base_dir)
    raise ValueError(f"unknown edit op {op!r}")


def run_synth(source: str, rel_path: str, part, point, normal=None,
              shape=None, params=None, overlays=None):
    """The face-paint SYNTHESIZE seam: a world hit (`part`, `point`, optional
    `normal`) → the ranked candidate selectors. Needs a realize, so it rides the same
    warm-worker + scratch-file mechanism as `build_glb` (no caching — a click is
    one-shot). Returns (candidates, shape_name)."""
    src_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    jid = next(_JOB_IDS)
    scratch = os.path.join(src_dir, f".ide_scratch_{jid}.aitna")
    with open(scratch, "w") as fh:
        fh.write(source)
    try:
        job = {"op": "synthesize", "src": scratch, "shape": shape, "part": part,
               "point": [float(x) for x in point],
               "normal": [float(x) for x in normal] if normal else None,
               "params": dict(params or {}), "overlays": dict(overlays or {}),
               "overlay_root": CFG["root"]}
        res = worker_job(job)
        if not res.get("ok"):              # cold-start hiccup → one respawn+retry
            res = worker_job(job)
    finally:
        try:
            os.unlink(scratch)
        except OSError:
            pass
    if not res.get("ok"):
        raise RuntimeError(res.get("error", "worker failed"))
    return res.get("candidates") or [], res.get("shape")


def build_glb(source: str, rel_path: str, shape=None, params=None, overlays=None,
              lint_tier="standard"):
    """Compile → geometry hash → cached GLB or a warm-worker build. `params`
    is a build-time binding (geometry sliders); it flows into the hash via the
    compiled part geometry, so the cache stays sound."""
    if lint_tier not in ("standard", "animation", "mechanism"):
        raise ValueError(f"unknown physical review tier {lint_tier!r}")
    asset_json, ghash, shape_name = compile_asset(
        source, rel_path, shape, params, overlays=overlays)
    # Geometry bytes are tier-independent, but review findings are not. Keep
    # each selected rung in its own cache entry so a standard cache hit can
    # never masquerade as a completed mechanism sweep.
    key = (rel_path, shape_name, lint_tier)
    hit = GLB_CACHE.get(key)
    if hit and hit["hash"] == ghash:
        return hit["glb"], ghash, shape_name, True, hit.get("review") or {}
    # the worker reads a FILE so imports resolve against the real directory:
    # scratch file lives NEXT TO the original (same base_dir), explicit shape.
    # Per-job unique name — concurrent builds must not clobber each other's
    # scratch (first finisher's cleanup deleted the shared file mid-job).
    src_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    jid = next(_JOB_IDS)
    scratch = os.path.join(src_dir, f".ide_scratch_{jid}.aitna")
    out = os.path.join(CACHE_DIR, f"{shape_name}_{jid}.glb")
    with open(scratch, "w") as fh:
        fh.write(source)
    try:
        job = {"src": scratch, "shape": shape_name, "out": out,
               "params": dict(params or {}),
               "geo_tier": lint_tier,
               "overlays": dict(overlays or {}),
               "overlay_root": CFG["root"]}
        res = worker_job(job)
        if not res.get("ok"):          # cold-start hiccup → one respawn+retry
            print(f"  [service] worker retry after: {res.get('error')}",
                  file=sys.stderr)
            res = worker_job(job)
    finally:
        try:
            os.unlink(scratch)
        except OSError:
            pass
    if not res.get("ok"):
        raise RuntimeError(res.get("error", "worker failed"))
    glb = open(out, "rb").read()
    # Build review: the piece-count stat + ALL build-time diagnostics (geo_review +
    # eval-time E-DROP), keyed to parts. Cached alongside the GLB so a cache-hit still
    # reports them, not just a fresh build.
    review = {"parts": res.get("parts"), "pieces": res.get("pieces"),
              "islands": res.get("islands"), "advisories": res.get("advisories") or [],
              "not_run": res.get("not_run") or []}
    review["lint_tier"] = res.get("lint_tier") or lint_tier
    GLB_CACHE[key] = {"hash": ghash, "glb": glb, "review": review}
    return glb, ghash, shape_name, False, review


# --------------------------------------------------------------------------- #
#  HTTP                                                                        #
# --------------------------------------------------------------------------- #
def _safe_rel(rel: str) -> str:
    p = os.path.normpath(rel).replace("\\", "/")
    if p.startswith("..") or os.path.isabs(p):
        raise ValueError("path escapes workspace")
    return p


def _rewrite_target_paths(request_rel: str, refs) -> list[str]:
    found = set()

    def _visit(ref):
        if not isinstance(ref, dict):
            return
        path = ref.get("path")
        if isinstance(path, str) and path:
            found.add(_safe_rel(path))

    if isinstance(refs, dict):
        if any(isinstance(v, dict) and "line" in v for v in refs.values()):
            for ref in refs.values():
                _visit(ref)
        else:
            _visit(refs)
            for ref in refs.values():
                if isinstance(ref, dict):
                    _visit(ref)
    elif isinstance(refs, (list, tuple)):
        for ref in refs:
            _visit(ref)
    return sorted(found or {request_rel})


def _rewrite_request_source(body, refs):
    request_rel = _safe_rel(body.get("path", "buffer.aitna"))
    overlays = _request_overlays(body)
    targets = _rewrite_target_paths(request_rel, refs)
    if len(targets) > 1:
        raise ValueError("rewrite refs must target one source file")
    target_rel = targets[0]
    if target_rel == request_rel:
        return target_rel, body["source"]
    if target_rel in overlays:
        return target_rel, overlays[target_rel]
    target_full = os.path.join(CFG["root"], target_rel)
    return target_rel, open(target_full).read()


def _rewrite_response(target_rel: str, source: str, **extra):
    return {"path": target_rel, "source": source, **extra}


class Handler(BaseHTTPRequestHandler):
    protocol_version = "HTTP/1.1"

    def log_message(self, fmt, *args):   # quieter default log
        sys.stderr.write("  [http] %s\n" % (fmt % args))

    # -- plumbing ----------------------------------------------------------
    def _send(self, code, body: bytes, ctype="application/json", extra=None):
        self.send_response(code)
        self.send_header("Content-Type", ctype)
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Access-Control-Allow-Origin", "*")
        self.send_header("Access-Control-Allow-Methods", "GET, PUT, POST, OPTIONS")
        self.send_header("Access-Control-Allow-Headers", "Content-Type")
        for k, v in (extra or {}).items():
            self.send_header(k, v)
        self.end_headers()
        self.wfile.write(body)

    def _json(self, code, obj, extra=None):
        self._send(code, json.dumps(obj).encode(), extra=extra)

    def _body(self):
        n = int(self.headers.get("Content-Length") or 0)
        return json.loads(self.rfile.read(n) or b"{}")

    def do_OPTIONS(self):
        self._send(204, b"")

    # -- routes ------------------------------------------------------------
    def do_GET(self):
        try:
            path, _, query = self.path.partition("?")
            if path == "/api/files":
                files = sorted(
                    os.path.relpath(os.path.join(dp, f), CFG["root"])
                    for dp, _, fs in os.walk(CFG["root"]) for f in fs
                    if f.endswith(".aitna") and not f.startswith("."))
                return self._json(200, {"files": files, "root": CFG["root"]})
            if path == "/api/file":
                rel = _safe_rel(dict(p.split("=", 1) for p in query.split("&")
                                     if "=" in p).get("path", ""))
                src = open(os.path.join(CFG["root"], rel)).read()
                return self._json(200, {"path": rel, "source": src})
            if path == "/api/docs":
                name = dict(p.split("=", 1) for p in query.split("&")
                            if "=" in p).get("name", "")
                fname = DOCS.get(name)
                if not fname:
                    return self._json(400, {"error": f"unknown doc {name!r}"})
                md = open(os.path.join(SKILL, "spec", fname)).read()
                return self._json(200, {"name": name, "markdown": md})
            return self._static(path)
        except FileNotFoundError:
            self._json(404, {"error": "not found"})
        except Exception as e:                          # noqa: BLE001
            self._json(500, {"error": f"{type(e).__name__}: {e}"})

    def do_PUT(self):
        try:
            body = self._body()
            if self.path == "/api/file":
                rel = _safe_rel(body["path"])
                if not rel.endswith(".aitna"):
                    raise ValueError("only .aitna files")
                full = os.path.join(CFG["root"], rel)
                os.makedirs(os.path.dirname(full), exist_ok=True)
                with open(full, "w") as fh:
                    fh.write(body["source"])
                return self._json(200, {"ok": True})
            self._json(404, {"error": "not found"})
        except Exception as e:                          # noqa: BLE001
            self._json(500, {"error": f"{type(e).__name__}: {e}"})

    def do_POST(self):
        try:
            body = self._body()
            if self.path == "/api/check":
                return self._check(body)
            if self.path == "/api/probe":
                return self._probe(body)
            if self.path == "/api/outline":
                return self._outline(body)
            if self.path == "/api/ir":
                return self._ir(body)
            if self.path == "/api/glb":
                return self._glb(body)
            if self.path == "/api/synthesize":
                return self._synthesize(body)
            if self.path == "/api/edit":
                return self._edit(body)
            if self.path == "/api/tracks":
                return self._tracks(body)
            if self.path == "/api/rewrite_move":
                return self._rewrite_move(body)
            if self.path == "/api/rewrite_move_vec":
                return self._rewrite_move_vec(body)
            if self.path == "/api/rewrite_rotate":
                return self._rewrite_rotate(body)
            if self.path == "/api/rewrite_scalar":
                return self._rewrite_scalar(body)
            if self.path == "/api/rewrite_scale":
                return self._rewrite_scale(body)
            if self.path == "/api/rewrite_scale_value":
                return self._rewrite_scale_value(body)
            if self.path == "/api/rewrite_scalar_components":
                return self._rewrite_scalar_components(body)
            if self.path == "/api/rewrite_frame_components_rotate":
                return self._rewrite_frame_components_rotate(body)
            if self.path == "/api/rewrite_rotated_vec_components":
                return self._rewrite_rotated_vec_components(body)
            if self.path == "/api/rewrite_axis_segment_components_move":
                return self._rewrite_axis_segment_components_move(body)
            if self.path == "/api/rewrite_axis_segment_components_rotate":
                return self._rewrite_axis_segment_components_rotate(body)
            if self.path == "/api/rewrite_anchor_move":
                return self._rewrite_anchor_move(body)
            if self.path == "/api/rewrite_anchor_rotate":
                return self._rewrite_anchor_rotate(body)
            if self.path == "/api/rewrite_mount_move":
                return self._rewrite_mount_move(body)
            if self.path == "/api/rewrite_mount_rotate":
                return self._rewrite_mount_rotate(body)
            if self.path == "/api/rewrite_mount_sample":
                return self._rewrite_mount_sample(body)
            if self.path == "/api/rewrite_placement_move":
                return self._rewrite_placement_move(body)
            if self.path == "/api/rewrite_placement_rotate":
                return self._rewrite_placement_rotate(body)
            self._json(404, {"error": "not found"})
        except Exception as e:                          # noqa: BLE001
            self._json(500, {"error": f"{type(e).__name__}: {e}"})

    # -- handlers ----------------------------------------------------------
    def _check(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        base_dir = os.path.dirname(os.path.join(CFG["root"], rel))
        with modules.source_overlays(CFG["root"], _request_overlays(body)):
            with EVAL_LOCK:
                r = check_text(body["source"], name=rel, base_dir=base_dir)
        self._json(200, {
            "valid": r.valid,
            "parsed": r.parsed,
            "shapes": r.shapes,
            "rigs": r.rigs,
            "diagnostics": [
                {"code": d.code, "msg": d.msg, "line": d.line, "col": d.col,
                 "severity": d.severity, "stage": "check"} for d in r.diagnostics],
        })

    def _probe(self, body):
        # hover introspection: the numeric literal at (line, col) + its role
        # (enclosing call head, arg slot, vector component, owning statement)
        from .rewrite import probe_literal
        try:
            r = probe_literal(body["source"], int(body.get("line") or 0),
                              int(body.get("col") or 0))
        except ValueError:
            r = None                      # mid-edit parse break: just no hover
        self._json(200, {"probe": r})

    def _outline(self, body):
        # authored-structure tree (parse-only; one node per SOURCE construct)
        from .outline import build_outline
        try:
            out = build_outline(body["source"])
        except ValueError as ex:
            return self._json(200, {"outline": None, "error": str(ex)})
        self._json(200, {"outline": out})

    def _ir(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        asset_json, ghash, shape = compile_asset(
            body["source"], rel, body.get("shape"), body.get("params"),
            overlays=_request_overlays(body))
        self._json(200, {"asset": asset_json, "geo_hash": ghash, "shape": shape,
                         "drops": _structured_drops(asset_json.get("skips") or [],
                                                    body["source"])})

    def _tracks(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        self._json(200, channel_tracks(
            body["source"], rel, body.get("shape"),
            int(body.get("samples") or 24),
            overlays=_request_overlays(body), params=body.get("params")))

    def _glb(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        glb, ghash, shape, cached, review = build_glb(
            body["source"], rel, body.get("shape"), body.get("params"),
            overlays=_request_overlays(body),
            lint_tier=body.get("lint_tier") or "standard")
        # The build review (piece count + ALL build-time diagnostics) rides a header (the
        # body is the binary GLB) so it isn't silent — even on an `unchanged` response the
        # client can still show it. Omitted when empty.
        extra = {"X-Geo-Hash": ghash}
        if review:
            extra["X-Aitna-Review"] = json.dumps(review)
        if body.get("geo_hash") == ghash:      # client already has these meshes
            return self._json(200, {"geo_hash": ghash, "unchanged": True,
                                    "review": review}, extra=extra)
        self._send(200, glb, ctype="model/gltf-binary",
                   extra={**extra, "X-Shape": shape,
                          "X-Cache": "hit" if cached else "build"})

    def _synthesize(self, body):
        # Face-paint reverse lookup: {part, point[, normal]} on the current source →
        # ranked candidate selectors ({text, kind, faces, family}; an `isolable` candidate
        # also carries {span, suggest} for the naming path). Runs in the warm worker.
        pt = body.get("point")
        if not (isinstance(pt, (list, tuple)) and len(pt) == 3):
            return self._json(400, {"error": "point must be [x, y, z]"})
        if not body.get("part"):
            return self._json(400, {"error": "part is required"})
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        cands, shape = run_synth(
            body["source"], rel, body["part"], pt, body.get("normal"),
            shape=body.get("shape"), params=body.get("params"),
            overlays=_request_overlays(body))
        self._json(200, {"candidates": cands, "shape": shape})

    def _edit(self, body):
        # Structured source mutation (edit.py): add a finish, run the naming path, or
        # delete a statement. Each is a checker-gated span splice; a REFUSAL (bad edit /
        # gate failure) is a 400 with the reason, never a corrupt buffer.
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        base_dir = os.path.dirname(os.path.join(CFG["root"], rel))
        try:
            src2, info = apply_edit_op(body.get("op"), body["source"], base_dir, body)
        except (ValueError, KeyError) as ex:
            return self._json(400, {"error": str(ex), "refused": True})
        self._json(200, _rewrite_response(rel, src2, **info))

    def _rewrite_move(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_move_literal(
            source, ref, body.get("axis"), float(body.get("delta") or 0.0))
        self._json(200, _rewrite_response(rel, src2, move=vals))

    def _rewrite_move_vec(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_move_literal_vec(source, ref, body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, move=vals))

    def _rewrite_rotate(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, val = rewrite_rotate_literal(
            source, ref, body.get("axis"), float(body.get("delta") or 0.0))
        self._json(200, _rewrite_response(rel, src2, angle=val))

    def _rewrite_scalar(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, val = rewrite_scalar_literal(source, ref, float(body.get("delta") or 0.0))
        self._json(200, _rewrite_response(rel, src2, value=val))

    def _rewrite_scale(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_scale_literal_vec(source, ref, body.get("scale") or {})
        self._json(200, _rewrite_response(rel, src2, scale=vals))

    def _rewrite_scale_value(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_scale_value_literal(
            source, ref, body.get("scale") or {}, body.get("scale_kind") or "")
        self._json(200, _rewrite_response(rel, src2, scale=vals))

    def _rewrite_scalar_components(self, body):
        refs = body.get("refs") or {}
        rel, source = _rewrite_request_source(body, refs)
        src2, vals = rewrite_scalar_components_literal(
            source, refs, body.get("values") or {}, body.get("op") or "add")
        self._json(200, _rewrite_response(rel, src2, values=vals))

    def _rewrite_frame_components_rotate(self, body):
        normal_refs = body.get("normal_refs") or {}
        up_refs = body.get("up_refs") or {}
        rel, source = _rewrite_request_source(body, [normal_refs, up_refs])
        src2, vals = rewrite_frame_orientation_components(
            source, normal_refs, up_refs, body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, basis=vals))

    def _rewrite_rotated_vec_components(self, body):
        refs = body.get("refs") or {}
        rel, source = _rewrite_request_source(body, refs)
        src2, vals = rewrite_rotated_vec_components(source, refs, body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, vec=vals))

    def _rewrite_axis_segment_components_move(self, body):
        start_refs = body.get("start_refs") or {}
        end_refs = body.get("end_refs") or {}
        rel, source = _rewrite_request_source(body, [start_refs, end_refs])
        src2, vals = rewrite_axis_segment_components_move(
            source, start_refs, end_refs, body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, segment=vals))

    def _rewrite_axis_segment_components_rotate(self, body):
        start_refs = body.get("start_refs") or {}
        end_refs = body.get("end_refs") or {}
        rel, source = _rewrite_request_source(body, [start_refs, end_refs])
        src2, vals = rewrite_axis_segment_components_rotate(
            source, start_refs, end_refs, body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, segment=vals))

    def _rewrite_anchor_move(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_anchor_origin_literal(
            source, ref, body.get("anchor_kind"), body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, origin=vals))

    def _rewrite_anchor_rotate(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_anchor_orientation_literal(
            source, ref, body.get("anchor_kind"), body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, basis=vals))

    def _rewrite_mount_move(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_mount_origin_literal(
            source, ref, body.get("mount_kind"), body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, origin=vals))

    def _rewrite_mount_rotate(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_mount_orientation_literal(
            source, ref, body.get("mount_kind"), body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, basis=vals))

    def _rewrite_mount_sample(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_mount_sample_literal(
            source, ref, body.get("mount_kind"), body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, sample=vals))

    def _rewrite_placement_move(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_placement_literal(
            source, ref, body.get("placement_kind"), body.get("delta") or {})
        self._json(200, _rewrite_response(rel, src2, origin=vals))

    def _rewrite_placement_rotate(self, body):
        ref = body.get("source_ref") or {}
        rel, source = _rewrite_request_source(body, ref)
        src2, vals = rewrite_frame_orientation_literal(source, ref, body.get("quat") or {})
        self._json(200, _rewrite_response(rel, src2, basis=vals))

    # -- static UI ----------------------------------------------------------
    MIME = {".html": "text/html", ".js": "text/javascript", ".mjs": "text/javascript",
            ".css": "text/css", ".json": "application/json", ".svg": "image/svg+xml",
            ".map": "application/json", ".wasm": "application/wasm"}

    def _static(self, path):
        if not CFG["ui"]:
            return self._json(404, {"error": "no UI dir configured (--ui)"})
        rel = _safe_rel(path.lstrip("/") or "index.html")
        full = os.path.join(CFG["ui"], rel)
        if os.path.isdir(full):
            full = os.path.join(full, "index.html")
        ext = os.path.splitext(full)[1]
        with open(full, "rb") as fh:
            self._send(200, fh.read(), ctype=self.MIME.get(ext, "application/octet-stream"))


def main(argv=None):
    ap = argparse.ArgumentParser(description="Aitna IDE service")
    ap.add_argument("--port", type=int, default=5177)
    ap.add_argument("--host", default="0.0.0.0",
                    help="bind address (default all interfaces — reachable "
                         "from the LAN like the game dev server; use "
                         "127.0.0.1 to keep it VM-local)")
    ap.add_argument("--root", default=CFG["root"])
    ap.add_argument("--blender", default=CFG["blender"])
    ap.add_argument("--ui", default=None)
    o = ap.parse_args(argv)
    CFG["root"] = os.path.abspath(o.root)
    # Make the workspace before the first request, not on the first FAILURE.
    # `designs/` is gitignored and starts empty, so a fresh checkout has no
    # such directory; `/api/glb` writes its scratch source there, so the whole
    # renderer used to fail on a bare FileNotFoundError that reads as a broken
    # build. A missing workspace is a first-run condition, not an error.
    try:
        os.makedirs(CFG["root"], exist_ok=True)
    except OSError as ex:
        print(f"cannot make the workspace {CFG['root']}: {ex}", file=sys.stderr)
        return 2
    CFG["blender"] = o.blender
    CFG["ui"] = os.path.abspath(o.ui) if o.ui else None
    srv = ThreadingHTTPServer((o.host, o.port), Handler)
    print(f"aitna IDE service on http://{o.host}:{o.port}  "
          f"(root {CFG['root']}, ui {CFG['ui'] or '—'})")
    try:
        srv.serve_forever()
    except KeyboardInterrupt:
        pass
    finally:
        p = _worker["proc"]
        if p and p.poll() is None:
            try:
                p.stdin.write('{"quit": true}\n')
                p.stdin.flush()
            except OSError:
                pass
            p.terminate()
            _reap(p)          # graceful quit sent above; ensure it's reaped
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
