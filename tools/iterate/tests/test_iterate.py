"""Regression tests for the local Aitna GLB iteration loop."""
import json
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest

ROOT = Path(__file__).resolve().parents[3]
HERE = ROOT / "tools" / "iterate"
sys.path.insert(0, str(HERE))
import iterate


class HarnessTests(unittest.TestCase):
    def test_corrupt_glb_is_rejected(self):
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "bad.glb"
            path.write_bytes(b"glTF")
            with self.assertRaises(ValueError):
                iterate.inspect_glb(path)
            path.write_bytes(b"bad!" + b"\x00" * 24)
            with self.assertRaises(ValueError):
                iterate.inspect_glb(path)

    def test_valid_glb_triangle_is_counted(self):
        doc = {"asset":{"version":"2.0"}, "nodes":[{"mesh":0}],
               "buffers":[{"byteLength":44}],
               "accessors":[{"count":3},{"count":3}],
               "meshes":[{"primitives":[{"attributes":{"POSITION":0},"indices":1}]}]}
        raw = json.dumps(doc).encode()
        raw += b" " * ((-len(raw)) % 4)
        binary = b"\x00" * 44
        blob = (b"glTF" + struct.pack("<II",2,12+8+len(raw)+8+len(binary)) +
                struct.pack("<I4s",len(raw),b"JSON") + raw +
                struct.pack("<I4s",len(binary),b"BIN\x00") + binary)
        with tempfile.TemporaryDirectory() as td:
            path = Path(td) / "tiny.glb"
            path.write_bytes(blob)
            geometry = iterate.inspect_glb(path)
            self.assertEqual(geometry["triangles"],1)
            self.assertEqual(geometry["meshes"],1)

    def test_same_name_different_path_isolated(self):
        self.assertNotEqual(iterate.slug_for(Path("/a/model.aitna")),
                            iterate.slug_for(Path("/b/model.aitna")))

    def test_unsupported_view_fails(self):
        with tempfile.TemporaryDirectory() as td:
            proc = subprocess.run(
                [sys.executable,str(HERE/"render_vtk.py"),"/bad.glb",td,"--views","diagonal"],
                capture_output=True,text=True)
            self.assertNotEqual(proc.returncode,0)
            self.assertIn("unsupported view",proc.stderr)

    def test_compiler_error_detected_despite_zero_exit(self):
        if not shutil.which("aitna"):
            self.skipTest("native Aitna CLI not installed")
        with tempfile.TemporaryDirectory() as td:
            source=Path(td)/"bad.aitna"
            source.write_text("oops = shape { part x = nonexistent(1) }\n")
            with self.assertRaises(RuntimeError):
                iterate.verify_source(source, "aitna")

    def test_relative_image_texture_and_raster_cache_invalidation(self):
        if not shutil.which("aitna"):
            self.skipTest("native Aitna CLI not installed")
        try:
            from PIL import Image
            import vtk
        except ImportError:
            self.skipTest("VTK and Pillow not installed")
        with tempfile.TemporaryDirectory() as td:
            tmp = Path(td)
            tex = tmp / "textures"
            tex.mkdir()
            image = tex / "label.png"
            source = tmp / "textured.aitna"
            source.write_text(
                'textured = shape {\n'
                '  let art: Texture = texture(image: "textures/label.png")\n'
                '  part panel = cube((0.8, 0.8, 0.08))\n'
                '  finish panel with:art uv:box\n'
                '}\n'
            )
            cmd = [sys.executable, str(HERE / "iterate.py"), str(source),
                   "--out", str(tmp / "out"), "--size", "128", "--views", "iso"]
            def build():
                proc = subprocess.run(cmd, capture_output=True, text=True)
                self.assertEqual(proc.returncode, 0, proc.stderr)
                record = json.loads((tmp / "out" / "index.json").read_text())["models"][0]
                with Path(record["glb"]).open("rb") as file:
                    blob = file.read()
                size = struct.unpack_from("<I", blob, 12)[0]
                gltf = json.loads(blob[20:20 + size])
                image_kinds = [
                    value.get("kind")
                    for material in gltf["materials"]
                    for value in material.get("extras", {}).get("aitna_texture", {}).values()
                ]
                self.assertIn("image", image_kinds)
                self.assertNotIn("missing_texture", image_kinds)
                return record

            Image.new("RGB", (16, 16), (230, 180, 45)).save(image)
            first = build()
            self.assertFalse(first["export_cache_hit"])
            self.assertFalse(first["render_cache_hit"])
            second = build()
            self.assertTrue(second["export_cache_hit"])
            self.assertTrue(second["render_cache_hit"])
            Image.new("RGB", (16, 16), (28, 190, 215)).save(image)
            changed = build()
            self.assertFalse(changed["export_cache_hit"])
            self.assertFalse(changed["render_cache_hit"])
            image.unlink()
            with self.assertRaises(FileNotFoundError):
                iterate.tracked_inputs([source])

    def test_export_and_render_cache_and_force(self):
        if not shutil.which("aitna"):
            self.skipTest("native Aitna CLI not installed")
        try:
            import vtk
            from PIL import Image
        except ImportError:
            self.skipTest("VTK and Pillow not installed")
        # Exercise the published native CLI, not the current branch's language.
        # Its release wire uses base_color, whereas current Aitna uses base_colour.
        source=HERE/"fixtures"/"beacon_plinth_release.aitna"
        with tempfile.TemporaryDirectory() as td:
            cmd=[sys.executable,str(HERE/"iterate.py"),str(source),
                 "--out",td,"--size","128","--views","iso,front"]
            def run(extra=()):
                proc=subprocess.run([*cmd,*extra],capture_output=True,text=True)
                self.assertEqual(proc.returncode,0,proc.stderr)
                return json.loads((Path(td)/"index.json").read_text())["models"][0]
            first=run()
            self.assertFalse(first["export_cache_hit"])
            self.assertFalse(first["render_cache_hit"])
            warm=run()
            self.assertTrue(warm["export_cache_hit"])
            self.assertTrue(warm["render_cache_hit"])
            rebuilt=run(["--force"])
            self.assertFalse(rebuilt["export_cache_hit"])
            self.assertFalse(rebuilt["render_cache_hit"])


if __name__ == "__main__":
    unittest.main()
