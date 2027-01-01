"""Export a textured program at two texture sizes, and read the size of each picture in the file.

    python3 tools/ci/texture_size_smoke.py rust/target/release/aitna OUT_DIR
"""
import json
import struct
import subprocess
import sys
from pathlib import Path

PROGRAM = "aitna/eval/programs/tex_patterns_probe.aitna"


def export(cli, size, out):
    glb = Path(out, f"{size}.glb")
    with open(Path(out, f"{size}.json"), "w") as report:
        subprocess.run([cli, "export", "glb", PROGRAM, "--texture-size", size, "-o", glb, "--json"],
                       stdout=report, check=True)
    return glb


def widths(path):
    data = path.read_bytes()
    json_len = struct.unpack_from("<I", data, 12)[0]
    doc = json.loads(data[20:20 + json_len])
    binary = 20 + json_len + 8
    out = []
    for item in doc.get("images", []):
        p = binary + doc["bufferViews"][item["bufferView"]].get("byteOffset", 0)
        if data[p:p + 8] == b"\x89PNG\r\n\x1a\n":
            out.append(struct.unpack_from(">I", data, p + 16)[0])
    return out


if __name__ == "__main__":
    cli, out = sys.argv[1:]
    Path(out).mkdir(parents=True, exist_ok=True)
    files = [export(cli, size, out) for size in ("auto", "512")]
    subprocess.run([sys.executable, "packaging/validate-glb.py", *files], check=True)
    auto, exact = map(widths, files)
    assert auto and exact, (auto, exact)
    # a solid atlas per material: between `atlas::MIN_PX` and `texbake::FINE_MAX_PX`
    assert all(256 <= px <= 4096 for px in auto), auto
    # `--texture-size` is the size of each picture that the export bakes
    assert set(exact) == {512} and max(auto) > 512, (auto, exact)
    print("auto:", auto, "512:", exact)
