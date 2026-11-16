"""Synthetic independent GLB decoder regressions; no Aitna exporter assumed."""
import json
import struct
import tempfile
import unittest
from pathlib import Path
from gait_glb_root_channels import read_glb, translation_keys, audit_root, rotation_keys, interpolate_rotation


def fixture(path, terminal=0.46):
    times = struct.pack("<3f", 0.0, 1.2, 2.4)
    positions = struct.pack("<9f", 0, 0, 0, 0.23, 0, 0, terminal, 0, 0)
    binary = times + positions
    doc = {
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [{"buffer": 0, "byteOffset": 0, "byteLength": len(times)},
                        {"buffer": 0, "byteOffset": len(times), "byteLength": len(positions)}],
        "accessors": [{"bufferView": 0, "componentType": 5126, "count": 3, "type": "SCALAR"},
                      {"bufferView": 1, "componentType": 5126, "count": 3, "type": "VEC3"}],
        "nodes": [{"name": "Root"}],
        "animations": [{"samplers": [{"input": 0, "output": 1, "interpolation": "LINEAR"}],
                        "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}]}]
    }
    js = json.dumps(doc).encode()
    js += b" " * ((-len(js)) % 4)
    total = 12 + 8 + len(js) + 8 + len(binary)
    path.write_bytes(struct.pack("<III", 0x46546c67, 2, total)
                     + struct.pack("<I4s", len(js), b"JSON") + js
                     + struct.pack("<I4s", len(binary), b"BIN\x00") + binary)


class GlbRootChannelTests(unittest.TestCase):
    def test_traveling_root_and_off_grid_interpolation(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "test.glb"
            fixture(path)
            doc, binary = read_glb(path)
            times, positions = translation_keys(doc, binary, "Root")
            report = audit_root(times, positions, 2.4, 0.46)
            self.assertEqual(report["keys"], 3)
            self.assertLess(report["max_root_x_error_m"], 1e-7)

    def test_wrapped_terminal_root_fails(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wrapped.glb"
            fixture(path, terminal=0.0)
            doc, binary = read_glb(path)
            times, positions = translation_keys(doc, binary, "Root")
            self.assertGreater(audit_root(times, positions, 2.4, 0.46)
                               ["max_root_x_error_m"], 0.4)


    def test_accessor_cannot_read_into_adjacent_buffer_view(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "cross-view.glb"
            fixture(path)
            doc, binary = read_glb(path)
            # The BIN chunk contains enough bytes, but the declared time
            # bufferView is shorter than the accessor's three float samples.
            doc["bufferViews"][0]["byteLength"] = 8
            js = json.dumps(doc).encode()
            js += b" " * ((-len(js)) % 4)
            total = 12 + 8 + len(js) + 8 + len(binary)
            path.write_bytes(struct.pack("<III", 0x46546c67, 2, total)
                             + struct.pack("<I4s", len(js), b"JSON") + js
                             + struct.pack("<I4s", len(binary), b"BIN\x00") + binary)
            parsed, payload = read_glb(path)
            with self.assertRaisesRegex(ValueError, "layout"):
                translation_keys(parsed, payload, "Root")

    def test_accessor_rejects_invalid_buffer_reference(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "wrong-buffer.glb"
            fixture(path)
            doc, binary = read_glb(path)
            doc["bufferViews"][0]["buffer"] = 1
            with self.assertRaisesRegex(ValueError, "BIN buffer"):
                translation_keys(doc, binary, "Root")

    def test_truncated_binary_rejected(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "truncated.glb"
            fixture(path)
            path.write_bytes(path.read_bytes()[:-4])
            with self.assertRaises(ValueError):
                read_glb(path)


    def test_quaternion_off_keyframe_slerp(self):
        import math
        q0 = (0.0, 0.0, 0.0, 1.0)
        q1 = (0.0, 0.0, 1.0, 0.0)
        mid = interpolate_rotation(q0, q1, 0.5)
        self.assertAlmostEqual(mid[2], math.sqrt(0.5), places=6)
        self.assertAlmostEqual(mid[3], math.sqrt(0.5), places=6)
        # Antipodal quaternions represent the same orientation.
        self.assertAlmostEqual(interpolate_rotation(q0, tuple(-v for v in q0), 0.5)[3], 1.0)
        with self.assertRaises(ValueError):
            interpolate_rotation(q0, q1, float("nan"))

    def test_binary_joint_rotation_channel(self):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "joint.glb"
            fixture(path)
            doc, binary = read_glb(path)
            times = struct.pack("<2f", 0.0, 2.4)
            rotations = struct.pack("<8f", 0, 0, 0, 1, 0, 0, 1, 0)
            start = len(binary)
            binary += times + rotations
            doc["bufferViews"].extend([
                {"buffer": 0, "byteOffset": start, "byteLength": len(times)},
                {"buffer": 0, "byteOffset": start + len(times), "byteLength": len(rotations)}
            ])
            doc["accessors"].extend([
                {"bufferView": 2, "componentType": 5126, "count": 2, "type": "SCALAR"},
                {"bufferView": 3, "componentType": 5126, "count": 2, "type": "VEC4"}
            ])
            doc["nodes"].append({"name": "Knee"})
            doc["animations"][0]["samplers"].append(
                {"input": 2, "output": 3, "interpolation": "LINEAR"})
            doc["animations"][0]["channels"].append(
                {"sampler": 1, "target": {"node": 1, "path": "rotation"}})
            ts, qs = rotation_keys(doc, binary, "Knee")
            self.assertEqual(len(ts), 2)
            self.assertAlmostEqual(interpolate_rotation(qs[0], qs[1], 0.5)[2],
                                   2**-0.5, places=6)
            # Reject malformed/nonunit quaternion output independently of exporter.
            bad = binary[:-4] + struct.pack("<f", 2.0)
            with self.assertRaisesRegex(ValueError, "unit length"):
                rotation_keys(doc, bad, "Knee")


if __name__ == "__main__":
    unittest.main()
