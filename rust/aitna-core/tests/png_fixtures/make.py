#!/usr/bin/env python3
"""Regenerate the PNG decoder fixtures next to this file.

    python3 rust/aitna-core/tests/png_fixtures/make.py

The unit tests in `src/png.rs` rebuild the expected pixels from `pix` below, so
the two formulas must stay equal. Python's `zlib.compress(level=9)` writes
dynamic-Huffman blocks for `dynamic.png`; the script checks that it does.
"""
import os
import struct
import zlib

HERE = os.path.dirname(os.path.abspath(__file__))


def pix(x, y, c):
    """The sample of channel `c` at `(x, y)`: 8 bits. Mirrored in png.rs."""
    return (x * 37 + y * 91 + c * 53 + (x * y) % 17) & 255


def chunk(kind, body):
    crc = zlib.crc32(kind + body) & 0xFFFFFFFF
    return struct.pack(">I", len(body)) + kind + body + struct.pack(">I", crc)


def paeth(a, b, c):
    p = a + b - c
    pa, pb, pc = abs(p - a), abs(p - b), abs(p - c)
    if pa <= pb and pa <= pc:
        return a
    return b if pb <= pc else c


def filt(kind, row, prev, bpp):
    out = bytearray()
    for i, v in enumerate(row):
        a = row[i - bpp] if i >= bpp else 0
        b = prev[i]
        c = prev[i - bpp] if i >= bpp else 0
        if kind == 0:
            p = 0
        elif kind == 1:
            p = a
        elif kind == 2:
            p = b
        elif kind == 3:
            p = (a + b) // 2
        else:
            p = paeth(a, b, c)
        out.append((v - p) & 255)
    return bytes(out)


def png(w, h, depth, ctype, rows, filters, extra=b"", interlace=0, level=9):
    """`rows`: unfiltered scanline bytes. `filters`: the filter type per row."""
    bpp = max(1, len(rows[0]) // w)
    raw = bytearray()
    prev = bytes(len(rows[0]))
    for y, row in enumerate(rows):
        k = filters[y % len(filters)]
        raw.append(k)
        raw += filt(k, row, prev, bpp)
        prev = row
    ihdr = struct.pack(">IIBBBBB", w, h, depth, ctype, 0, 0, interlace)
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + extra
            + chunk(b"IDAT", zlib.compress(bytes(raw), level)) + chunk(b"IEND", b""))


def rows_of(w, h, channels, depth=8):
    rows = []
    for y in range(h):
        r = bytearray()
        for x in range(w):
            for c in range(channels):
                v = pix(x, y, c)
                r += bytes([v]) if depth == 8 else bytes([v, (v * 7) & 255])
        rows.append(bytes(r))
    return rows


def write(name, data):
    with open(os.path.join(HERE, name), "wb") as fh:
        fh.write(data)


W, H = 13, 9
for k, name in ((1, "sub"), (2, "up"), (3, "average"), (4, "paeth")):
    write(f"filter_{name}.png", png(W, H, 8, 2, rows_of(W, H, 3), [k]))
write("filter_mixed.png", png(W, H, 8, 2, rows_of(W, H, 3), [0, 1, 2, 3, 4]))
write("gray8.png", png(W, H, 8, 0, rows_of(W, H, 1), [4]))
write("graya8.png", png(W, H, 8, 4, rows_of(W, H, 2), [1]))
write("rgba8.png", png(W, H, 8, 6, rows_of(W, H, 4), [3]))
write("rgb16.png", png(W, H, 16, 2, rows_of(W, H, 3, 16), [2]))

# Palette: index = pix(x, y, 0) % 5; the palette entry i is (i*50, 255 - i*50, i).
pal = b"".join(bytes([i * 50, 255 - i * 50, i]) for i in range(5))
prow = [bytes(pix(x, y, 0) % 5 for x in range(W)) for y in range(H)]
write("palette8.png", png(W, H, 8, 3, prow, [1], extra=chunk(b"PLTE", pal)))
# Depth 4 palette and an interlaced RGB: the decoder must refuse both.
write("palette4.png", png(W, 2, 4, 3, [bytes((W + 1) // 2)] * 2, [0], extra=chunk(b"PLTE", pal)))
write("interlaced.png", png(W, H, 8, 2, rows_of(W, H, 3), [0], interlace=1))

# Dynamic Huffman: a 64 x 48 RGB image with some structure and some noise.
dw, dh = 64, 48
drows = rows_of(dw, dh, 3)
data = png(dw, dh, 8, 2, drows, [0, 1, 2, 3, 4])
# The signature (8) and the IHDR chunk (25) and the IDAT header (8) and the zlib
# header (2) come first: byte 43 holds BFINAL (bit 0) and BTYPE (bits 1-2).
assert (data[43] >> 1) & 3 == 2, "expected a dynamic-Huffman first block"
write("dynamic.png", data)
