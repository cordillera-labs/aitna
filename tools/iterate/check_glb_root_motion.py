"""Independent binary glTF 2.0 translation-channel decoder for gait acceptance.

Reads the actual GLB buffer, not exporter IR. No third-party dependencies.
Usage: python tools/iterate/check_glb_root_motion.py walking-leg.glb --node root --stride 0.46 --period 2.4 --cycles 3
"""
import argparse
import json
import math
import struct
from pathlib import Path


def read_glb(path):
    data = Path(path).read_bytes()
    if len(data) < 20 or data[:4] != b"glTF":
        raise ValueError("not a GLB")
    magic, version, total = struct.unpack_from("<4sII", data)
    if version != 2 or total != len(data):
        raise ValueError("invalid GLB header or length")
    offset = 12
    chunks = []
    while offset < len(data):
        if offset + 8 > len(data):
            raise ValueError("truncated GLB chunk header")
        size, kind = struct.unpack_from("<I4s", data, offset)
        offset += 8
        if size % 4 or offset + size > len(data):
            raise ValueError("invalid GLB chunk length")
        chunks.append((kind, data[offset:offset + size]))
        offset += size
    if not chunks or chunks[0][0] != b"JSON":
        raise ValueError("missing GLB JSON chunk")
    doc = json.loads(chunks[0][1])
    binary = next((payload for kind, payload in chunks[1:] if kind == b"BIN\x00"), None)
    if binary is None:
        raise ValueError("missing GLB binary chunk")
    return doc, binary


def accessor(doc, binary, index):
    spec = doc["accessors"][index]
    if spec.get("sparse") is not None:
        raise ValueError("sparse animation accessors unsupported")
    if spec.get("componentType") != 5126 or spec.get("normalized", False):
        raise ValueError("animation accessor must contain FLOAT coordinates")
    components = {"SCALAR": 1, "VEC3": 3}.get(spec["type"])
    if components is None:
        raise ValueError("unsupported animation accessor type")
    view = doc["bufferViews"][spec["bufferView"]]
    if view.get("buffer", 0) != 0:
        raise ValueError("animation accessor references external buffer")
    if spec.get("count", 0) < 1:
        raise ValueError("animation accessor must contain samples")
    stride = view.get("byteStride", components * 4)
    if stride < components * 4 or stride % 4:
        raise ValueError("invalid accessor stride")
    start = view.get("byteOffset", 0) + spec.get("byteOffset", 0)
    view_start = view.get("byteOffset", 0)
    view_end = view_start + view["byteLength"]
    if start < 0 or view_start < 0 or view["byteLength"] < 0 or view_end > len(binary):
        raise ValueError("buffer view exceeds GLB binary")
    values = []
    for i in range(spec["count"]):
        pos = start + i * stride
        if pos < view_start or pos + components * 4 > view_end:
            raise ValueError("accessor exceeds buffer view")
        row = struct.unpack_from("<" + "f" * components, binary, pos)
        if not all(math.isfinite(v) for v in row):
            raise ValueError("nonfinite animation coordinate")
        values.append(row[0] if components == 1 else row)
    return values


def translation_tracks(doc, binary, node_name):
    nodes = [i for i, node in enumerate(doc.get("nodes", []))
             if node.get("name") == node_name]
    if len(nodes) != 1:
        raise ValueError(f"expected exactly one node named {node_name!r}, found {len(nodes)}")
    tracks = []
    for animation in doc.get("animations", []):
        for channel in animation.get("channels", []):
            target = channel["target"]
            if target.get("node") != nodes[0] or target.get("path") != "translation":
                continue
            sampler = animation["samplers"][channel["sampler"]]
            if sampler.get("interpolation", "LINEAR") != "LINEAR":
                raise ValueError("root translation must use LINEAR interpolation")
            if doc["accessors"][sampler["input"]]["type"] != "SCALAR":
                raise ValueError("root channel times must be SCALAR")
            if doc["accessors"][sampler["output"]]["type"] != "VEC3":
                raise ValueError("root channel positions must be VEC3")
            times = accessor(doc, binary, sampler["input"])
            positions = accessor(doc, binary, sampler["output"])
            if len(times) != len(positions) or len(times) < 2:
                raise ValueError("root channel has inconsistent key counts")
            if not all(b > a >= 0 for a, b in zip(times, times[1:])):
                raise ValueError("root channel has nonincreasing key times")
            tracks.append((times, positions))
    if not tracks:
        raise ValueError(f"no binary translation channel for node {node_name!r}")
    return tracks


def audit_root(times, positions, stride, period, cycles, tolerance=1e-5):
    """Compare decoded physical x displacement at keys AND off-grid probes."""
    if not all(math.isfinite(x) and x > 0 for x in (stride, period, tolerance)):
        raise ValueError("invalid audit parameters")
    if not isinstance(cycles, int) or cycles < 1:
        raise ValueError("cycles must be positive")
    if len(times) != len(positions) or len(times) < 2:
        raise ValueError("root audit requires matching time and position samples")
    if not all(math.isfinite(t) and t >= 0 for t in times):
        raise ValueError("root audit contains invalid key times")
    if not all(right > left for left, right in zip(times, times[1:])):
        raise ValueError("root audit key times must increase strictly")
    duration = period * cycles
    if abs(times[0]) > tolerance or abs(times[-1] - duration) > tolerance:
        raise ValueError("root channel does not cover the authored duration")
    if not positions or any(not isinstance(pos, (tuple, list)) or len(pos) != 3 for pos in positions):
        raise ValueError("root translation must be VEC3")
    if any(not all(math.isfinite(v) for v in pos) for pos in positions):
        raise ValueError("root translation contains nonfinite coordinates")
    # glTF translation keys may include the authored bind/rest translation.
    # Audit displacement relative to the first key, not an arbitrary origin.
    origin = positions[0]
    # A correct x track is insufficient: accidental lateral/vertical drift
    # changes the world-space gait even when every x key is exact.
    if any(abs(pos[1] - origin[1]) > tolerance or
           abs(pos[2] - origin[2]) > tolerance for pos in positions):
        raise ValueError("root translation has unexpected lateral or vertical drift")
    maximum = 0.0
    for i, (t, pos) in enumerate(zip(times, positions)):
        maximum = max(maximum, abs((pos[0] - origin[0]) - stride * t / period))
        if i and pos[0] <= positions[i - 1][0]:
            raise ValueError("root x position wraps or moves backwards")
    for t0, t1, p0, p1 in zip(times, times[1:], positions, positions[1:]):
        for fraction in (0.13, 0.37, 0.73):
            t = t0 + fraction * (t1 - t0)
            decoded = p0[0] + fraction * (p1[0] - p0[0])
            maximum = max(maximum, abs((decoded - origin[0]) - stride * t / period))
    if maximum > tolerance:
        raise ValueError(f"binary root translation error {maximum:.9g} m exceeds {tolerance:.9g} m")
    return {"keys": len(times), "duration_s": times[-1],
            "terminal_root_x_m": positions[-1][0] - origin[0],
            "max_root_error_m": maximum}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("glb", type=Path)
    parser.add_argument("--node", required=True)
    parser.add_argument("--stride", type=float, required=True)
    parser.add_argument("--period", type=float, required=True)
    parser.add_argument("--cycles", type=int, required=True)
    args = parser.parse_args()
    doc, binary = read_glb(args.glb)
    tracks = translation_tracks(doc, binary, args.node)
    if len(tracks) != 1:
        raise ValueError(f"expected one root translation track, found {len(tracks)}")
    print(json.dumps(audit_root(*tracks[0], args.stride, args.period, args.cycles), indent=2))


if __name__ == "__main__":
    main()
