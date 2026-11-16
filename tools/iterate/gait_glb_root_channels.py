"""Independently decode glTF 2.0 GLB translation animation samples.

This intentionally uses only the Python standard library, not Aitna's exporter.
Run: python tools/iterate/gait_glb_root_channels.py clip.glb Root --stride 0.46 --period 2.4
"""
import argparse
import json
import math
import struct
from pathlib import Path


def read_glb(path):
    data = Path(path).read_bytes()
    if len(data) < 20 or data[:4] != b"glTF":
        raise ValueError("not a GLB file")
    magic, version, total = struct.unpack_from("<III", data)
    if version != 2 or total != len(data):
        raise ValueError("invalid GLB header/length")
    chunks = {}
    offset = 12
    while offset < total:
        if offset + 8 > total:
            raise ValueError("truncated chunk header")
        size, kind = struct.unpack_from("<I4s", data, offset)
        offset += 8
        if size % 4 or offset + size > total or kind in chunks:
            raise ValueError("invalid/duplicate GLB chunk")
        chunks[kind] = data[offset:offset + size]
        offset += size
    if b"JSON" not in chunks or b"BIN\x00" not in chunks:
        raise ValueError("GLB must contain JSON and BIN chunks")
    return json.loads(chunks[b"JSON"]), chunks[b"BIN\x00"]


def accessor(doc, binary, index, expected_type):
    spec = doc["accessors"][index]
    if spec["type"] != expected_type or spec["componentType"] != 5126:
        raise ValueError("expected float32 " + expected_type + " accessor")
    if spec.get("sparse"):
        raise ValueError("sparse animation accessor unsupported")
    view = doc["bufferViews"][spec["bufferView"]]
    if view.get("buffer") != 0:
        raise ValueError("animation accessor must reference GLB BIN buffer")
    count = spec["count"]
    width = {"SCALAR": 1, "VEC3": 3, "VEC4": 4}[expected_type]
    stride = view.get("byteStride", width * 4)
    view_start = view.get("byteOffset", 0)
    view_length = view["byteLength"]
    accessor_offset = spec.get("byteOffset", 0)
    start = view_start + accessor_offset
    end_in_view = accessor_offset + (count - 1) * stride + width * 4
    # An accessor may not borrow bytes from the next bufferView even when
    # the complete BIN chunk is long enough to satisfy the read.
    if (stride < width * 4 or stride % 4 or view_start < 0
            or view_length < 0 or accessor_offset < 0 or count < 1
            or start % 4 or end_in_view > view_length):
        raise ValueError("invalid animation accessor layout")
    if view_start + view_length > len(binary):
        raise ValueError("animation bufferView exceeds binary buffer")
    return [struct.unpack_from("<" + "f" * width, binary, start + i * stride)
            for i in range(count)]


def translation_keys(doc, binary, node_name):
    matches = [i for i, node in enumerate(doc["nodes"])
               if node.get("name") == node_name]
    if len(matches) != 1:
        raise ValueError("root node name must identify exactly one node")
    result = []
    for animation in doc.get("animations", []):
        for channel in animation.get("channels", []):
            target = channel["target"]
            if target.get("node") != matches[0] or target.get("path") != "translation":
                continue
            sampler = animation["samplers"][channel["sampler"]]
            if sampler.get("interpolation", "LINEAR") != "LINEAR":
                raise ValueError("root translation requires LINEAR interpolation")
            times = [row[0] for row in accessor(doc, binary, sampler["input"], "SCALAR")]
            positions = accessor(doc, binary, sampler["output"], "VEC3")
            if len(times) != len(positions) or not all(
                    math.isfinite(t) and math.isfinite(x)
                    for t, p in zip(times, positions) for x in (t, *p)):
                raise ValueError("invalid root translation samples")
            if any(b <= a for a, b in zip(times, times[1:])):
                raise ValueError("root animation times are not strictly increasing")
            result.append((times, positions))
    if len(result) != 1:
        raise ValueError("expected exactly one animated root translation channel")
    return result[0]



def rotation_keys(doc, binary, node_name):
    """Decode a uniquely named joint's quaternion rotation channel from a real GLB.

    glTF quaternion components are (x,y,z,w), and are normalized before
    interpolation. This decoder deliberately does not depend on Aitna's IR.
    """
    matches = [i for i, node in enumerate(doc["nodes"])
               if node.get("name") == node_name]
    if len(matches) != 1:
        raise ValueError("joint node name must identify exactly one node")
    result = []
    for animation in doc.get("animations", []):
        for channel in animation.get("channels", []):
            target = channel["target"]
            if target.get("node") != matches[0] or target.get("path") != "rotation":
                continue
            sampler = animation["samplers"][channel["sampler"]]
            if sampler.get("interpolation", "LINEAR") != "LINEAR":
                raise ValueError("joint rotation requires LINEAR interpolation")
            times = [row[0] for row in accessor(doc, binary, sampler["input"], "SCALAR")]
            quaternions = accessor(doc, binary, sampler["output"], "VEC4")
            if len(times) != len(quaternions) or len(times) < 2:
                raise ValueError("invalid joint rotation sample count")
            if not all(math.isfinite(t) for t in times) or any(
                    b <= a for a, b in zip(times, times[1:])):
                raise ValueError("joint rotation times must be finite and increasing")
            for q in quaternions:
                norm = math.sqrt(sum(v*v for v in q))
                if not math.isfinite(norm) or abs(norm - 1) > 1e-3:
                    raise ValueError("joint rotation quaternion must be finite and unit length")
            result.append((times, quaternions))
    if len(result) != 1:
        raise ValueError("expected exactly one animated joint rotation channel")
    return result[0]


def interpolate_rotation(a, b, fraction):
    """Independent glTF LINEAR quaternion interpolation (shortest-arc slerp)."""
    if not math.isfinite(fraction) or not 0 <= fraction <= 1:
        raise ValueError("interpolation fraction must be in [0,1]")
    dot = sum(x*y for x, y in zip(a, b))
    if dot < 0:
        b = tuple(-v for v in b)
        dot = -dot
    dot = min(1.0, max(-1.0, dot))
    if dot > 0.9995:
        q = tuple(x + fraction*(y-x) for x, y in zip(a, b))
    else:
        angle = math.acos(dot)
        denom = math.sin(angle)
        wa = math.sin((1-fraction)*angle)/denom
        wb = math.sin(fraction*angle)/denom
        q = tuple(wa*x + wb*y for x, y in zip(a, b))
    length = math.sqrt(sum(v*v for v in q))
    return tuple(v/length for v in q)


def audit_root(times, positions, period, stride):
    if not math.isfinite(period) or period <= 0 or not math.isfinite(stride) or stride <= 0:
        raise ValueError("invalid gait period or stride")
    if len(times) < 2 or abs(times[0]) > 1e-6 or abs(times[-1] - period) > 1e-5:
        raise ValueError("root keys must cover the entire authored period")
    # Check all actual exported keys, plus independent off-keyframe LINEAR
    # interpolation. A wrapped terminal key cannot satisfy this test.
    worst = 0.0
    for i, (t, p) in enumerate(zip(times, positions)):
        worst = max(worst, abs(p[0] - stride * t / period))
        if i + 1 < len(times):
            for fraction in (0.125, 0.375, 0.625, 0.875):
                u = t + (times[i + 1] - t) * fraction
                interpolated = p[0] + (positions[i + 1][0] - p[0]) * fraction
                worst = max(worst, abs(interpolated - stride * u / period))
    return {"keys": len(times), "max_root_x_error_m": worst,
            "terminal_root_x_m": positions[-1][0]}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("glb")
    parser.add_argument("node_name")
    parser.add_argument("--stride", type=float, required=True)
    parser.add_argument("--period", type=float, required=True)
    parser.add_argument("--tolerance", type=float, default=1e-5)
    args = parser.parse_args()
    if not math.isfinite(args.tolerance) or args.tolerance <= 0:
        parser.error("tolerance must be finite and positive")
    doc, binary = read_glb(args.glb)
    times, positions = translation_keys(doc, binary, args.node_name)
    report = audit_root(times, positions, args.period, args.stride)
    print(json.dumps(report, sort_keys=True))
    if report["max_root_x_error_m"] > args.tolerance:
        parser.exit(1, "root translation fails decoded GLB tolerance\n")


if __name__ == "__main__":
    main()
