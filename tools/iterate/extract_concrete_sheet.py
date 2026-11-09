#!/usr/bin/env python3
"""Extract six *candidate* concrete maps from an AI-generated contact sheet.

Usage: python3 tools/iterate/extract_concrete_sheet.py SHEET.png OUTPUT_DIR
Requires Pillow. The source is a presentation sheet, not validated PBR data:
these maps are not guaranteed tileable or physically mutually consistent.
"""
import argparse
from pathlib import Path
from PIL import Image

CROPS = {
    "albedo": (14, 8, 503, 482),
    "height": (525, 8, 1014, 482),
    "normal": (1033, 8, 1522, 482),
    "roughness": (14, 527, 503, 981),
    "ao": (525, 527, 1014, 981),
    "damage_mask": (1033, 527, 1522, 981),
}

def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("sheet", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    with Image.open(args.sheet) as image:
        if image.size != (1536, 1024):
            raise ValueError(f"Expected original 1536x1024 contact sheet, got {image.size}")
        args.output.mkdir(parents=True, exist_ok=True)
        for name, rect in CROPS.items():
            target = args.output / f"concrete_{name}.png"
            image.crop(rect).save(target, optimize=True)
            print(target)

if __name__ == "__main__":
    main()
