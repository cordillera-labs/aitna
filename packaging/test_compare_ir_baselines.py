"""Strict IR comparison regression tests."""
import subprocess
import sys
import tempfile
import unittest
from pathlib import Path

SCRIPT = Path(__file__).with_name("compare_ir_baselines.py")

def report(diff):
    return ("top-level shapes compiled: 2\nPASS (byte-exact) 1\n"
            "FAIL (structural mismatch) 1\nSKIP (unported / parse) 0\n"
            "ref-fail (reference couldn't) 0\nPROV-ONLY (provenance only) 0\n"
            "  aitna/eval/programs/example.aitna::example\n    first diff: " + diff + "\n")

class BaselineComparisonTests(unittest.TestCase):
    def compare(self, old, new):
        with tempfile.TemporaryDirectory() as tmp:
            a, b = Path(tmp)/"a.txt", Path(tmp)/"b.txt"
            a.write_text(report(old))
            b.write_text(report(new))
            return subprocess.run([sys.executable, str(SCRIPT), str(a), str(b)], capture_output=True, text=True)

    def test_verbosity_only_does_not_fail(self):
        diff = "$.joint[0]  py=0.1(f)  rust=0.2(f)"
        result = self.compare(diff + "  [+19 more; --verbose lists them]", diff)
        self.assertEqual(result.returncode, 0, result.stderr)

    def test_changed_number_still_fails(self):
        a = "$.joint[0]  py=0.1(f)  rust=0.2(f)"
        b = "$.joint[0]  py=0.1(f)  rust=0.3(f)"
        result = self.compare(a + "  [+19 more; --verbose lists them]", b)
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("changed IR discrepancies", result.stderr)

    def test_changed_path_still_fails(self):
        result = self.compare("$.joint[0]  py=0.1(f)  rust=0.2(f)", "$.joint[1]  py=0.1(f)  rust=0.2(f)")
        self.assertNotEqual(result.returncode, 0)

if __name__ == "__main__":
    unittest.main()
