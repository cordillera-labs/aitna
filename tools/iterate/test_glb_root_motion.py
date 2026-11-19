"""Independent synthetic-GLB regressions for the real-binary root-motion gate.

Run: python -m unittest tools.iterate.test_glb_root_motion -v
The fixture is constructed as GLB bytes; no exporter IR is trusted.
"""
import json
import struct
import tempfile
import unittest
from pathlib import Path

from tools.iterate.check_glb_root_motion import (
    accessor, audit_root, read_glb, translation_tracks,
)


def glb_fixture(xs=(0.0, 0.23, 0.46, 0.69, 0.92, 1.15, 1.38),
                times=(0.0, 1.2, 2.4, 3.6, 4.8, 6.0, 7.2),
                node="root", interpolation="LINEAR"):
    keys = b"".join(struct.pack("<f", t) for t in times)
    values = b"".join(struct.pack("<fff", x, 0.0, 0.0) for x in xs)
    binary = keys + values
    doc = {
        "asset": {"version": "2.0"},
        "buffers": [{"byteLength": len(binary)}],
        "bufferViews": [
            {"buffer": 0, "byteOffset": 0, "byteLength": len(keys)},
            {"buffer": 0, "byteOffset": len(keys), "byteLength": len(values)},
        ],
        "accessors": [
            {"bufferView": 0, "componentType": 5126, "count": len(times), "type": "SCALAR"},
            {"bufferView": 1, "componentType": 5126, "count": len(xs), "type": "VEC3"},
        ],
        "nodes": [{"name": node}],
        "animations": [{
            "samplers": [{"input": 0, "output": 1, "interpolation": interpolation}],
            "channels": [{"sampler": 0, "target": {"node": 0, "path": "translation"}}],
        }],
    }
    encoded = json.dumps(doc, separators=(",", ":")).encode()
    encoded += b" " * (-len(encoded) % 4)
    binary += b"\x00" * (-len(binary) % 4)
    return (struct.pack("<4sII", b"glTF", 2, 12 + 8 + len(encoded) + 8 + len(binary))
            + struct.pack("<I4s", len(encoded), b"JSON") + encoded
            + struct.pack("<I4s", len(binary), b"BIN\x00") + binary)


class RootBinaryAcceptanceTests(unittest.TestCase):
    def decode(self, blob):
        with tempfile.TemporaryDirectory() as directory:
            path = Path(directory) / "actual.glb"
            path.write_bytes(blob)
            return read_glb(path)

    def test_three_cycles_real_binary_and_off_grid_probes(self):
        doc, binary = self.decode(glb_fixture())
        tracks = translation_tracks(doc, binary, "root")
        self.assertEqual(len(tracks), 1)
        report = audit_root(*tracks[0], stride=0.46, period=2.4, cycles=3)
        self.assertEqual(report["keys"], 7)
        self.assertAlmostEqual(report["terminal_root_x_m"], 1.38, places=6)
        self.assertLess(report["max_root_error_m"], 1e-6)

    def test_nonzero_authored_rest_translation_preserves_physical_displacement(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        translated = [(x + 2.5, y - 0.8, z + 0.4) for x, y, z in positions]
        report = audit_root(times, translated, stride=.46, period=2.4, cycles=3)
        self.assertAlmostEqual(report["terminal_root_x_m"], 1.38, places=6)
        self.assertLess(report["max_root_error_m"], 1e-6)

    def test_nonzero_rest_translation_still_rejects_secondary_axis_drift(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        translated = [(x + 2.5, y - 0.8, z + 0.4) for x, y, z in positions]
        translated[4] = (translated[4][0], translated[4][1] + .02, translated[4][2])
        with self.assertRaisesRegex(ValueError, "lateral or vertical drift"):
            audit_root(times, translated, stride=.46, period=2.4, cycles=3)

    def test_missing_root_channel_fails_closed(self):
        doc, binary = self.decode(glb_fixture(node="other"))
        with self.assertRaisesRegex(ValueError, "exactly one node"):
            translation_tracks(doc, binary, "root")

    def test_step_interpolation_is_not_accepted_as_travel(self):
        doc, binary = self.decode(glb_fixture(interpolation="STEP"))
        with self.assertRaisesRegex(ValueError, "LINEAR"):
            translation_tracks(doc, binary, "root")

    def test_wrapping_root_fails_even_with_valid_binary(self):
        doc, binary = self.decode(glb_fixture(xs=(0, .23, .46, .69, .92, .80, 1.38)))
        with self.assertRaisesRegex(ValueError, "wraps or moves backwards"):
            audit_root(*translation_tracks(doc, binary, "root")[0],
                       stride=.46, period=2.4, cycles=3)

    def test_wrong_physical_stride_fails_at_binary_keys(self):
        doc, binary = self.decode(glb_fixture(xs=(0, .20, .40, .60, .80, 1., 1.20)))
        with self.assertRaisesRegex(ValueError, "binary root translation error"):
            audit_root(*translation_tracks(doc, binary, "root")[0],
                       stride=.46, period=2.4, cycles=3)

    def test_off_axis_drift_fails_even_when_x_is_exact(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        drifting = list(positions)
        drifting[3] = (drifting[3][0], 0.025, -0.01)
        with self.assertRaisesRegex(ValueError, "lateral or vertical drift"):
            audit_root(times, drifting, stride=.46, period=2.4, cycles=3)

    def test_nonfinite_secondary_axis_fails_closed(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        invalid = list(positions)
        invalid[2] = (invalid[2][0], float("nan"), 0.0)
        with self.assertRaisesRegex(ValueError, "nonfinite coordinates"):
            audit_root(times, invalid, stride=.46, period=2.4, cycles=3)

    def test_direct_audit_rejects_truncated_position_track(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        with self.assertRaisesRegex(ValueError, "matching time and position"):
            audit_root(times, positions[:-1], stride=.46, period=2.4, cycles=3)

    def test_direct_audit_rejects_duplicate_or_reordered_key_times(self):
        doc, binary = self.decode(glb_fixture())
        times, positions = translation_tracks(doc, binary, "root")[0]
        for malformed in (times[:3] + [times[2]] + times[4:],
                          times[:3] + [times[4], times[3]] + times[5:]):
            with self.subTest(times=malformed):
                with self.assertRaisesRegex(ValueError, "increase strictly"):
                    audit_root(malformed, positions, stride=.46, period=2.4, cycles=3)

    def test_reject_scalar_translation_output(self):
        doc, binary = self.decode(glb_fixture())
        doc["accessors"][1]["type"] = "SCALAR"
        with self.assertRaisesRegex(ValueError, "positions must be VEC3"):
            translation_tracks(doc, binary, "root")

    def test_reject_vector_time_input(self):
        doc, binary = self.decode(glb_fixture())
        doc["accessors"][0]["type"] = "VEC3"
        with self.assertRaisesRegex(ValueError, "times must be SCALAR"):
            translation_tracks(doc, binary, "root")

    def test_reject_negative_buffer_offset(self):
        doc, binary = self.decode(glb_fixture())
        doc["bufferViews"][0]["byteOffset"] = -4
        with self.assertRaisesRegex(ValueError, "exceeds GLB binary"):
            accessor(doc, binary, 0)

    def test_truncated_binary_accessor_fails_closed(self):
        doc, binary = self.decode(glb_fixture())
        doc["bufferViews"][1]["byteLength"] -= 4
        with self.assertRaisesRegex(ValueError, "exceeds buffer view"):
            accessor(doc, binary, 1)


if __name__ == "__main__":
    unittest.main()
