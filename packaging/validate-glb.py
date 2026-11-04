#!/usr/bin/env python3
"""Reject missing, empty, truncated or zero-mesh GLB exports (stdlib-only)."""
import json
from pathlib import Path
import struct
import sys


def validate(path):
    data = Path(path).read_bytes()
    if len(data) < 28:
        raise ValueError("GLB is too small")
    magic, version, length = struct.unpack_from("<4sII", data)
    if (magic, version, length) != (b"glTF", 2, len(data)):
        raise ValueError("GLB magic/version/length invalid")
    chunks = []
    offset = 12
    while offset < length:
        if offset + 8 > length:
            raise ValueError("truncated chunk header")
        size, kind = struct.unpack_from("<I4s", data, offset)
        offset += 8
        if size % 4 or offset + size > length:
            raise ValueError("truncated or unaligned chunk")
        chunks.append((kind, data[offset:offset + size]))
        offset += size
    if len(chunks) != 2 or [kind for kind, _ in chunks] != [b"JSON", b"BIN\0"]:
        raise ValueError("expected JSON and BIN chunks")
    doc = json.loads(chunks[0][1])
    if doc.get("asset", {}).get("version") != "2.0":
        raise ValueError("not glTF 2.0")
    meshes = doc.get("meshes", [])
    if not meshes:
        raise ValueError("no meshes exported")
    if not doc.get("nodes"):
        raise ValueError("no scene nodes")
    buffers = doc.get("buffers", [])
    if not buffers or buffers[0]["byteLength"] > len(chunks[1][1]):
        raise ValueError("BIN buffer too short")
    accessors = doc.get("accessors", [])
    vertices = triangles = 0
    for mesh in meshes:
        for prim in mesh.get("primitives", []):
            attrs = prim.get("attributes", {})
            if "POSITION" not in attrs or "indices" not in prim:
                raise ValueError("missing positions/indices")
            positions = accessors[attrs["POSITION"]]["count"]
            indices = accessors[prim["indices"]]["count"]
            if positions <= 0 or indices <= 0 or indices % 3:
                raise ValueError("empty or invalid triangle primitive")
            vertices += positions
            triangles += indices // 3
    summary = {"file": str(path), "bytes": len(data), "meshes": len(meshes),
               "vertices": vertices, "triangles": triangles,
               "materials": len(doc.get("materials", [])),
               "animations": len(doc.get("animations", []))}
    print(json.dumps(summary, indent=2))
    return summary


if __name__ == "__main__":
    if len(sys.argv) < 2:
        sys.exit("usage: validate-glb.py <file.glb>...")
    for filename in sys.argv[1:]:
        validate(filename)
