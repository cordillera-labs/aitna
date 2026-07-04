"""Aitna IDE service — the local compiler+geometry backend for the web IDE.

    python -m aitna.service [--port 5177] [--root aitna/assets/reroute]
                            [--blender blender] [--ui ide/dist]

Pure-Python HTTP (stdlib only). Fast endpoints run the pure compiler in-process;
mesh builds go to ONE warm Blender child (aitna/bpy/ide_worker.py — the
WARM_BLENDER_DESIGN pattern), guarded by a geometry-hash cache so edits that
only touch params / animation / materials-in-place never pay a Blender round
trip (E-ANIM guarantees animated params can't change meshes — that invariant is
what makes the fast path sound).

API (JSON unless noted; CORS open — the vite dev server runs on another port):

  GET  /api/files                     → {"files": ["robot_rover.aitna", …]}
  GET  /api/file?path=REL             → {"path", "source"}
  PUT  /api/file      {path, source}  → {"ok": true}   (workspace-jailed)
  POST /api/check     {source, path}  → {"valid", "diagnostics":[{code,msg,line,
                                          col,severity}], "shapes", "rigs"}
  POST /api/ir        {source, path, shape?}
                                      → {"asset": <aitna_ir wire JSON>,
                                         "geo_hash": h, "skips": […]}
  POST /api/glb       {source, path, shape?, geo_hash?}
                                      → GLB bytes (model/gltf-binary),
                                        X-Geo-Hash header; 304 if geo_hash
                                        matches the current build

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
from . import ir
from .checker import check_text
from .parser import parse

HERE = os.path.dirname(os.path.abspath(__file__))
SKILL = os.path.dirname(HERE)

EVAL_LOCK = threading.Lock()      # the evaluator keeps module-level state
WORKER_LOCK = threading.Lock()    # one Blender, one job at a time

CFG = {
    "root": os.path.join(HERE, "assets", "reroute"),
    "blender": os.environ.get("BLENDER", "blender"),
    "ui": None,
    "job_timeout": 300.0,
}
CACHE_DIR = tempfile.mkdtemp(prefix="aitna-ide-")
GLB_CACHE: dict = {}              # (path, shape) -> {"hash": h, "glb": bytes}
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
    """Hash of everything that affects the MESHES (part geometry + finishes —
    finish edits restyle GLB materials, so they invalidate too). Channel/param
    metadata changes deliberately do NOT invalidate."""
    payload = {
        "parts": [(p.id, ir.geo_to_json(p.geo)) for p in asset.parts],
        "finishes": [ir.geo_to_json(f) for f in asset.finishes],
    }
    return hashlib.sha256(
        json.dumps(payload, sort_keys=True).encode()).hexdigest()[:24]


def compile_asset(source: str, rel_path: str, shape=None, params=None):
    """(asset_json, geo_hash, shape_name) for the editor's CURRENT text at an
    optional build-time param binding (the IDE's geometry-param sliders)."""
    base_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    nodes = parse(source)
    sd = _pick_shape(nodes, rel_path, shape)
    with EVAL_LOCK:
        asset = ir.compile_ir(sd, dict(params or {}), program=nodes,
                              base_dir=base_dir, source=rel_path)
    return ir.asset_to_json(asset), _geo_hash(asset), sd.name


TRACK_CACHE: dict = {}


def channel_tracks(source: str, rel_path: str, shape=None, samples=24):
    """Per-channel DOF tracks: for each `animate` channel, sample the whole
    assembly's joint DOF magnitudes across the channel's domain (via
    evaluator.dof_values — the same per-frame re-assembly drive_rig uses), so a
    runtime that cannot evaluate Aitna expressions can still pose COUPLED
    joints by interpolating these tables. Direct joint channels don't need a
    table (the client drives the DOF straight); they're included anyway for
    uniformity when listed as drivers."""
    base_dir = os.path.dirname(os.path.join(CFG["root"], rel_path))
    nodes = parse(source)
    sd = _pick_shape(nodes, rel_path, shape)
    with EVAL_LOCK:
        from .bpy import evaluator as E
        asset = ir.compile_ir(sd, {}, program=nodes, base_dir=base_dir)
        key = hashlib.sha256(json.dumps(
            [rel_path, sd.name, samples,
             [[j.id, j.kind, j.dof, j.rest, j.domain, list(j.drivers)]
              for j in asset.joints],
             [[c.name, c.mode, c.domain, c.period] for c in asset.channels],
             sorted(asset.drivers)], sort_keys=True, default=str).encode()
        ).hexdigest()[:24]
        hit = TRACK_CACHE.get((rel_path, sd.name))
        if hit and hit["key"] == key:
            return hit["tracks"]
        metas = {n: dict(m) for n, m in E.shape_params(sd).items()}
        out = {"rig_key": key, "samples": samples, "channels": {}}
        for ch in asset.channels:
            if ch.name not in asset.drivers:
                continue                      # direct joint channel — no table
            dom = ch.domain or metas.get(ch.name, {}).get("domain")
            if not isinstance(dom, (tuple, list)):
                dom = (0.0, 2 * math.pi) \
                    if metas.get(ch.name, {}).get("kind") == "angle" else (0.0, 1.0)
            lo, hi = float(dom[0]), float(dom[1])
            vals = [lo + (hi - lo) * i / (samples - 1) for i in range(samples)]
            joints: dict = {}
            for v in vals:
                # dof_values speaks the FLAT projection (evaluator assembly
                # names); the IR speaks canonical `::` ids — bridge explicitly.
                dv = E.dof_values(sd, {ch.name: v}, program=nodes,
                                  base_dir=base_dir)
                for jn in asset.drivers[ch.name]:
                    joints.setdefault(jn, []).append(
                        round(dv.get(ir.flat_name(jn), 0.0), 9))
            out["channels"][ch.name] = {"domain": [lo, hi], "values": vals,
                                        "joints": joints}
        TRACK_CACHE[(rel_path, sd.name)] = {"key": key, "tracks": out}
        return out


# --------------------------------------------------------------------------- #
#  warm Blender worker                                                         #
# --------------------------------------------------------------------------- #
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
        proc.kill()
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
            _worker["proc"] = None
            return {"ok": False, "error": "worker pipe broken (respawn on retry)"}
        res = _read_result(proc, CFG["job_timeout"])
        if res is None:                      # hang (boolean landmine) or crash
            proc.kill()
            _worker["proc"] = None
            return {"ok": False,
                    "error": f"worker timed out/died after {CFG['job_timeout']}s "
                             f"(killed; respawns on next request)"}
        return res


def build_glb(source: str, rel_path: str, shape=None, params=None):
    """Compile → geometry hash → cached GLB or a warm-worker build. `params`
    is a build-time binding (geometry sliders); it flows into the hash via the
    compiled part geometry, so the cache stays sound."""
    asset_json, ghash, shape_name = compile_asset(source, rel_path, shape, params)
    key = (rel_path, shape_name)
    hit = GLB_CACHE.get(key)
    if hit and hit["hash"] == ghash:
        return hit["glb"], ghash, shape_name, True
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
               "params": dict(params or {})}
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
    GLB_CACHE[key] = {"hash": ghash, "glb": glb}
    return glb, ghash, shape_name, False


# --------------------------------------------------------------------------- #
#  HTTP                                                                        #
# --------------------------------------------------------------------------- #
def _safe_rel(rel: str) -> str:
    p = os.path.normpath(rel).replace("\\", "/")
    if p.startswith("..") or os.path.isabs(p):
        raise ValueError("path escapes workspace")
    return p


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
            if self.path == "/api/ir":
                return self._ir(body)
            if self.path == "/api/glb":
                return self._glb(body)
            if self.path == "/api/tracks":
                return self._tracks(body)
            self._json(404, {"error": "not found"})
        except Exception as e:                          # noqa: BLE001
            self._json(500, {"error": f"{type(e).__name__}: {e}"})

    # -- handlers ----------------------------------------------------------
    def _check(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        base_dir = os.path.dirname(os.path.join(CFG["root"], rel))
        with EVAL_LOCK:
            r = check_text(body["source"], name=rel, base_dir=base_dir)
        self._json(200, {
            "valid": r.valid,
            "parsed": r.parsed,
            "shapes": r.shapes,
            "rigs": r.rigs,
            "diagnostics": [
                {"code": d.code, "msg": d.msg, "line": d.line, "col": d.col,
                 "severity": d.severity} for d in r.diagnostics],
        })

    def _ir(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        asset_json, ghash, shape = compile_asset(
            body["source"], rel, body.get("shape"), body.get("params"))
        self._json(200, {"asset": asset_json, "geo_hash": ghash,
                         "shape": shape})

    def _tracks(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        self._json(200, channel_tracks(
            body["source"], rel, body.get("shape"),
            int(body.get("samples") or 24)))

    def _glb(self, body):
        rel = _safe_rel(body.get("path", "buffer.aitna"))
        glb, ghash, shape, cached = build_glb(
            body["source"], rel, body.get("shape"), body.get("params"))
        if body.get("geo_hash") == ghash:      # client already has these meshes
            return self._json(200, {"geo_hash": ghash, "unchanged": True},
                              extra={"X-Geo-Hash": ghash})
        self._send(200, glb, ctype="model/gltf-binary",
                   extra={"X-Geo-Hash": ghash, "X-Shape": shape,
                          "X-Cache": "hit" if cached else "build"})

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
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
