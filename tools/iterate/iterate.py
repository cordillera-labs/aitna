#!/usr/bin/env python3
"""Iterative Aitna GLB render harness. Stdlib driver; VTK + Pillow for images.

    python3 tools/iterate/iterate.py shape.aitna --out /tmp/aitna-previews
    python3 tools/iterate/iterate.py v1.aitna v2.aitna --out /tmp/aitna-previews

Outputs cached GLB + diagnostics + camera PNGs + contact sheet + manifest.
Re-run the same command after edits; unchanged files reuse previous work.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import time

HERE = Path(__file__).resolve().parent
ALL_VIEWS = ("iso", "front", "right", "top", "back", "left", "bottom")


def fingerprint(path: Path) -> str:
    h = hashlib.sha256()
    with path.open("rb") as file:
        for chunk in iter(lambda: file.read(1024 * 1024), b""):
            h.update(chunk)
    return h.hexdigest()


def direct_texture_images(source: Path) -> list[Path]:
    """Resolve image: paths declared directly in the authored source.

    Relative image textures must be resolved against the .aitna file's parent,
    not the harness invocation directory. The native CLI currently loads
    relative images from its process CWD.
    """
    specs = re.findall(r'\bimage\s*:\s*"([^"]+)"', source.read_text())
    paths = []
    for spec in specs:
        if spec.startswith("data:"):
            continue
        path = (source.parent / spec).resolve()
        if not path.is_file():
            raise FileNotFoundError(f"{source}: referenced texture image not found: {spec}")
        if path not in paths:
            paths.append(path)
    return paths


def tracked_inputs(sources: list[Path]) -> dict[str, str]:
    """Hash explicit source files AND their directly referenced image rasters."""
    watched = {}
    for source in sources:
        source = source.resolve()
        for path in [source, *direct_texture_images(source)]:
            watched[str(path)] = fingerprint(path)
    return watched


def run(cmd: list[str], *, timeout: int = 120, cwd: Path | None = None) -> str:
    try:
        result = subprocess.run(cmd, cwd=cwd, capture_output=True, text=True, timeout=timeout)
    except (OSError, subprocess.TimeoutExpired) as exc:
        raise RuntimeError(f"could not execute {cmd[0]}: {exc}") from exc
    if result.returncode != 0:
        raise RuntimeError(f"command failed ({result.returncode}): {' '.join(cmd)}\n{result.stderr[-3000:]}\n{result.stdout[-2000:]}")
    return result.stdout


def inspect_glb(path: Path) -> dict:
    """Small self-contained GLB v2 structure check: never accept empty meshes."""
    data = path.read_bytes()
    if len(data) < 28:
        raise ValueError("GLB too small")
    magic, ver, length = struct.unpack_from("<4sII", data)
    if (magic, ver, length) != (b"glTF", 2, len(data)):
        raise ValueError("GLB header/version/length invalid")
    off = 12
    chunks = []
    while off < len(data):
        if off + 8 > len(data):
            raise ValueError("truncated chunk header")
        size, kind = struct.unpack_from("<I4s", data, off)
        off += 8
        if size % 4 or off + size > len(data):
            raise ValueError("truncated or unaligned GLB chunk")
        chunks.append((kind, data[off:off+size]))
        off += size
    if [kind for kind, _ in chunks] != [b"JSON", b"BIN\x00"]:
        raise ValueError("expected exactly one JSON and one BIN chunk")
    doc = json.loads(chunks[0][1])
    if doc.get("asset", {}).get("version") != "2.0" or not doc.get("nodes"):
        raise ValueError("missing glTF 2.0 asset or scene nodes")
    if not doc.get("buffers") or doc["buffers"][0]["byteLength"] > len(chunks[1][1]):
        raise ValueError("GLB binary buffer truncated")
    accessors=doc.get("accessors",[])
    meshes=doc.get("meshes",[])
    vertices=triangles=0
    for mesh in meshes:
        for prim in mesh.get("primitives",[]):
            attrs=prim.get("attributes",{})
            if "POSITION" not in attrs or "indices" not in prim or prim.get("mode",4)!=4:
                raise ValueError("missing triangle positions/indices")
            vc=accessors[attrs["POSITION"]]["count"]
            ic=accessors[prim["indices"]]["count"]
            if vc<=0 or ic<=0 or ic%3:
                raise ValueError("zero/invalid triangle primitive")
            vertices+=vc
            triangles+=ic//3
    if not vertices or not triangles:
        raise ValueError("empty geometry")
    return {"bytes":len(data),"meshes":len(meshes),"vertices":vertices,"triangles":triangles,"materials":len(doc.get("materials",[])),"animations":len(doc.get("animations",[]))}


def verify_source(source: Path, cli: str) -> dict:
    raw = run([cli,"check","--json",str(source)],timeout=60)
    try:
        check = json.loads(raw)
    except ValueError as exc:
        raise RuntimeError(f"invalid Aitna check result: {raw[:250]}") from exc
    if not check.get("parsed") or any(str(d.get("severity", "")).lower()=="error" or str(d.get("code", "")).startswith("E-") for d in check.get("diags", [])):
        raise RuntimeError(f"source rejected: {json.dumps(check)[:800]}")
    return check


def slug_for(source: Path) -> str:
    safe=re.sub(r"[^a-zA-Z0-9._-]+","-", source.stem).strip(".-") or "model"
    return f"{safe}-{hashlib.sha256(str(source.resolve()).encode()).hexdigest()[:7]}"


def render_one(source: Path, args, cli_fingerprint: str, renderer_fingerprint: str, force=False):
    source=source.resolve()
    if not source.is_file():
        raise FileNotFoundError(source)
    output=args.out / "models" / slug_for(source)
    output.mkdir(parents=True, exist_ok=True)
    glb=output / "model.glb"
    review_path=output / "export-review.json"
    cache_file=output / "cache.json"
    manifest_path=output / "manifest.json"
    views_path=output / "views"
    views=[x.strip() for x in args.views.split(",") if x.strip()]
    if not views or len(views)!=len(set(views)) or any(x not in ALL_VIEWS for x in views):
        raise ValueError("--views must be distinct values from " + ",".join(ALL_VIEWS))
    inputs = tracked_inputs([source])
    source_hash = inputs[str(source)]
    # A changed label/decal raster must invalidate both GLB and render caches.
    export_key=hashlib.sha256(
        (json.dumps(inputs, sort_keys=True) + cli_fingerprint + str(args.target) + str(args.texture_size)).encode()
    ).hexdigest()
    old={}
    if cache_file.exists():
        try:
            old=json.loads(cache_file.read_text())
        except (ValueError, OSError):
            pass
    export_cached=(not force and old.get("export_key")==export_key and glb.exists() and review_path.exists())
    t0=time.monotonic()
    check=verify_source(source,args.cli) if not export_cached else old.get("check",{})
    if not export_cached:
        # The published native exporter currently reads relative image paths
        # from CWD. Run from the source directory for correct, portable textures.
        command=[args.cli,"export","glb",source.name,"-o",str(glb),"--json"]
        if args.target:
            command.extend(["--target",args.target])
        if args.texture_size is not None:
            if args.texture_size != "auto":
                command.extend(["--max-texture-size",args.texture_size])
        review_json=run(command,timeout=180,cwd=source.parent)
        review=json.loads(review_json)
        if review.get("error") or not review.get("parts"):
            raise RuntimeError(f"GLB exporter returned no parts: {review_json[:1000]}")
        review_path.write_text(json.dumps(review,indent=2)+"\n")
    geometry=inspect_glb(glb)
    render_key=hashlib.sha256(f"{fingerprint(glb)}:{renderer_fingerprint}:{args.size}:{','.join(views)}".encode()).hexdigest()
    render_cached=(not force and old.get("render_key")==render_key and
                   all((views_path/f"{v}.png").stat().st_size>8 for v in views
                       if (views_path/f"{v}.png").exists()) and
                   all((views_path/f"{v}.png").exists() for v in views))
    render_info=old.get("render_info",{})
    if not render_cached:
        command=[sys.executable,str(HERE/"render_vtk.py"),str(glb),str(views_path),
                 "--views",",".join(views),"--size",str(args.size)]
        if not os.getenv("DISPLAY"):
            xvfb=shutil.which("xvfb-run")
            if xvfb:
                command=[xvfb,"-a",*command]
        output_json=run(command,timeout=240)
        try:
            render_info=json.loads(output_json.strip().splitlines()[-1])
        except (ValueError, IndexError) as exc:
            raise RuntimeError(f"invalid renderer response: {output_json[-1000:]}") from exc
    elapsed=round(time.monotonic()-t0,3)
    cache_file.write_text(json.dumps({"export_key":export_key,"render_key":render_key,"check":check,"render_info":render_info},indent=2)+"\n")
    manifest={"source":str(source),"name":source.stem,"source_sha256":source_hash,
              "glb":str(glb),"geometry":geometry,"views":{v:str(views_path/f"{v}.png") for v in views},
              "export_cache_hit":export_cached,"render_cache_hit":render_cached,
              "duration_s":elapsed,"diagnostics":check.get("diags",[]),"render":render_info}
    manifest_path.write_text(json.dumps(manifest,indent=2)+"\n")
    print(f"  {source.name}: {geometry['triangles']} triangles, export {'cached' if export_cached else 'new'}, render {'cached' if render_cached else 'new'} ({elapsed:.2f}s)")
    return manifest


def contact_sheet(manifests: list[dict], target: Path, views: list[str], size: int):
    try:
        from PIL import Image, ImageDraw, ImageFont
    except ImportError as exc:
        raise RuntimeError("Pillow is required for contact sheets; install Pillow") from exc
    cell=min(size,640)
    pad=18
    label_height=56
    width=pad+len(views)*(cell+pad)
    height=pad+len(manifests)*(cell+label_height+pad)+64
    img=Image.new("RGB",(width,height),(9,16,25))
    draw=ImageDraw.Draw(img)
    try:
        title_font=ImageFont.truetype("DejaVuSans-Bold.ttf",21)
        caption_font=ImageFont.truetype("DejaVuSans.ttf",17)
    except OSError:
        title_font=caption_font=ImageFont.load_default()
    draw.text((pad,12),"AITNA  /  ITERATION SHEET",font=title_font,fill=(226,237,247))
    for i,m in enumerate(manifests):
        y=64+i*(cell+label_height+pad)
        for j,v in enumerate(views):
            x=pad+j*(cell+pad)
            with Image.open(m["views"][v]) as thumb:
                im=thumb.convert("RGB").resize((cell,cell))
                img.paste(im,(x,y))
            draw.text((x+8,y+cell+9),f"{m['name']}  ·  {v.upper()}",font=caption_font,fill=(228,237,246))
            draw.text((x+8,y+cell+30),f"{m['geometry']['triangles']} tris  ·  {m['geometry']['meshes']} meshes",font=caption_font,fill=(139,166,190))
    target.parent.mkdir(parents=True,exist_ok=True)
    img.save(target)


def main(argv=None):
    parser=argparse.ArgumentParser(description=__doc__,formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("sources",nargs="+",type=Path,help="One or more .aitna files; one row each")
    parser.add_argument("--out",type=Path,default=Path("aitna-renders"))
    parser.add_argument("--cli",default=shutil.which("aitna") or "aitna")
    parser.add_argument("--views",default="iso,front,right,top")
    parser.add_argument("--size",type=int,default=512,help="Pixels per rendered view (128..4096)")
    parser.add_argument("--target",default=None,help="Optional Aitna GLB target profile")
    parser.add_argument("--texture-size",choices=["auto","256","512","1024","2048"],default=None,
                        help="Largest side of a baked texture (the CLI's --max-texture-size)")
    parser.add_argument("--force",action="store_true",help="Disable export/render caches")
    parser.add_argument("--watch",action="store_true",help="Re-render when a source file changes; Ctrl-C to stop")
    args=parser.parse_args(argv)
    if args.size<128 or args.size>4096:
        parser.error("--size must be between 128 and 4096")
    if not Path(args.cli).exists() and not shutil.which(args.cli):
        parser.error("Aitna CLI not found; pass --cli /path/to/aitna")
    args.out=args.out.resolve()
    args.out.mkdir(parents=True,exist_ok=True)
    cli_path=Path(shutil.which(args.cli) or args.cli).resolve()
    args.cli=str(cli_path)  # absolute path also works when export CWD changes
    cli_fingerprint=fingerprint(cli_path)
    renderer_fingerprint=fingerprint(HERE/"render_vtk.py")

    def build_once():
        started=time.monotonic()
        manifests=[render_one(s,args,cli_fingerprint,renderer_fingerprint,args.force)
                   for s in args.sources]
        views=[x.strip() for x in args.views.split(",") if x.strip()]
        sheet=args.out/"contact-sheet.png"
        contact_sheet(manifests,sheet,views,args.size)
        summary={"models":manifests,"contact_sheet":str(sheet),
                 "total_duration_s":round(time.monotonic()-started,3)}
        (args.out/"index.json").write_text(json.dumps(summary,indent=2)+"\n")
        print(f"Contact sheet: {sheet}\nSummary: {args.out/'index.json'}",flush=True)

    build_once()
    if args.watch:
        print("Watching source files (Ctrl-C to stop)...",flush=True)
        known=tracked_inputs(args.sources)
        try:
            while True:
                time.sleep(0.7)
                current=tracked_inputs(args.sources)
                if current!=known:
                    known=current
                    try:
                        build_once()
                    except (OSError,ValueError,RuntimeError) as exc:
                        print(f"Rebuild failed; watching for next edit: {exc}",file=sys.stderr)
        except KeyboardInterrupt:
            print("Watcher stopped")


if __name__=="__main__":
    try:
        main()
    except (OSError,ValueError,RuntimeError) as e:
        sys.exit(f"aitna-iterate: {e}")
