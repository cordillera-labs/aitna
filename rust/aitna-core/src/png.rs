//! A minimal PNG encoder, and the DEFLATE stream it needs.
//!
//! The realizer bakes a procedural pattern to a raster and embeds it in the GLB
//! buffer. glTF names PNG and JPEG as the two image formats a viewer must read,
//! so PNG is the only choice a hand-rolled encoder can make. This module is the
//! whole path: DEFLATE with the FIXED Huffman tables, a zlib wrapper, and the
//! PNG chunk layout.
//!
//! # Why fixed Huffman and not stored blocks
//!
//! A stored (uncompressed) DEFLATE block is 20 lines shorter and produces a
//! legal PNG. It also makes a 256×256 RGB image 196 KiB of GLB buffer. The
//! images this encoder writes are procedural patterns — a checker is the same
//! 8 KiB row repeated — so LZ77 with the fixed tables takes the same image to
//! under 2 KiB. Measured on the corpus in `P-tex-report.md`. The dynamic tables
//! would win a further ~20 % and cost a Huffman-tree builder; that trade does
//! not pay here.
//!
//! Nothing in this module is Aitna-specific. It is stdlib-only in spirit: no
//! crate dependency, one code path on every target.

// ---------------------------------------------------------------------------
// checksums
// ---------------------------------------------------------------------------

fn crc32(data: &[u8]) -> u32 {
    let mut table = [0u32; 256];
    for (i, t) in table.iter_mut().enumerate() {
        let mut c = i as u32;
        for _ in 0..8 {
            c = if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 };
        }
        *t = c;
    }
    let mut c = 0xFFFF_FFFFu32;
    for &b in data {
        c = table[((c ^ b as u32) & 0xFF) as usize] ^ (c >> 8);
    }
    c ^ 0xFFFF_FFFF
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for &x in data {
        a = (a + x as u32) % 65521;
        b = (b + a) % 65521;
    }
    (b << 16) | a
}

// ---------------------------------------------------------------------------
// the bit writer
// ---------------------------------------------------------------------------

/// DEFLATE packs two kinds of field into one stream, and they run in OPPOSITE
/// bit orders. A plain value (a block header, an extra-bits field) goes in
/// LSB first. A Huffman CODE goes in MSB first. The two methods keep that
/// distinction in the type of call, so a caller cannot get it wrong silently.
struct BitWriter {
    out: Vec<u8>,
    acc: u32,
    n: u32,
}

impl BitWriter {
    fn new() -> Self {
        BitWriter { out: Vec::new(), acc: 0, n: 0 }
    }
    /// A plain value, LSB first.
    fn bits(&mut self, v: u32, n: u32) {
        self.acc |= v << self.n;
        self.n += n;
        while self.n >= 8 {
            self.out.push((self.acc & 0xFF) as u8);
            self.acc >>= 8;
            self.n -= 8;
        }
    }
    /// A Huffman code, MSB first.
    fn code(&mut self, v: u32, n: u32) {
        for i in (0..n).rev() {
            self.bits((v >> i) & 1, 1);
        }
    }
    fn finish(mut self) -> Vec<u8> {
        if self.n > 0 {
            self.out.push((self.acc & 0xFF) as u8);
        }
        self.out
    }
}

/// The fixed literal/length code for symbol `s`, as (code, bit count).
fn fixed_lit(s: u32) -> (u32, u32) {
    match s {
        0..=143 => (0x30 + s, 8),
        144..=255 => (0x190 + s - 144, 9),
        256..=279 => (s - 256, 7),
        _ => (0xC0 + s - 280, 8),
    }
}

const LEN_BASE: [u32; 29] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258,
];
const LEN_EXTRA: [u32; 29] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0,
];
const DIST_BASE: [u32; 30] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577,
];
const DIST_EXTRA: [u32; 30] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13,
];

const WINDOW: usize = 32768;
const MIN_MATCH: usize = 3;
const MAX_MATCH: usize = 258;
/// How far back the encoder follows one hash chain. A pattern raster repeats at
/// row period, so the FIRST few candidates already carry the long match; a
/// deeper walk buys under 1 % and costs linear time.
const MAX_CHAIN: usize = 64;
const HASH_BITS: u32 = 15;

fn hash3(d: &[u8], i: usize) -> usize {
    let v = (d[i] as u32) << 16 | (d[i + 1] as u32) << 8 | d[i + 2] as u32;
    ((v.wrapping_mul(0x9E37_79B1)) >> (32 - HASH_BITS)) as usize
}

/// One DEFLATE stream, a single fixed-Huffman block, greedy LZ77.
fn deflate(data: &[u8]) -> Vec<u8> {
    let mut w = BitWriter::new();
    w.bits(1, 1); // BFINAL
    w.bits(1, 2); // BTYPE = fixed Huffman
    let n = data.len();
    let mut head = vec![usize::MAX; 1 << HASH_BITS];
    let mut prev = vec![usize::MAX; n.max(1)];
    let mut i = 0usize;
    while i < n {
        let mut best_len = 0usize;
        let mut best_dist = 0usize;
        if i + MIN_MATCH <= n {
            let h = hash3(data, i);
            let mut cand = head[h];
            let limit = i.saturating_sub(WINDOW);
            let mut walked = 0;
            while cand != usize::MAX && cand >= limit && walked < MAX_CHAIN {
                walked += 1;
                let max = MAX_MATCH.min(n - i);
                let mut l = 0;
                while l < max && data[cand + l] == data[i + l] {
                    l += 1;
                }
                if l > best_len {
                    best_len = l;
                    best_dist = i - cand;
                    if l == max {
                        break;
                    }
                }
                cand = prev[cand];
            }
        }
        if best_len >= MIN_MATCH {
            // length symbol
            let li = LEN_BASE.partition_point(|&b| b <= best_len as u32) - 1;
            let (c, nb) = fixed_lit(257 + li as u32);
            w.code(c, nb);
            w.bits(best_len as u32 - LEN_BASE[li], LEN_EXTRA[li]);
            // distance symbol
            let di = DIST_BASE.partition_point(|&b| b <= best_dist as u32) - 1;
            w.code(di as u32, 5);
            w.bits(best_dist as u32 - DIST_BASE[di], DIST_EXTRA[di]);
            for k in 0..best_len {
                let p = i + k;
                if p + MIN_MATCH <= n {
                    let h = hash3(data, p);
                    prev[p] = head[h];
                    head[h] = p;
                }
            }
            i += best_len;
        } else {
            let (c, nb) = fixed_lit(data[i] as u32);
            w.code(c, nb);
            if i + MIN_MATCH <= n {
                let h = hash3(data, i);
                prev[i] = head[h];
                head[h] = i;
            }
            i += 1;
        }
    }
    let (c, nb) = fixed_lit(256); // end of block
    w.code(c, nb);
    w.finish()
}

/// zlib container: the 2-byte header, the DEFLATE stream, the Adler-32 trailer.
fn zlib(data: &[u8]) -> Vec<u8> {
    let mut out = vec![0x78, 0x01]; // CM=8, CINFO=7, FLEVEL=0, FCHECK makes 0x7801 % 31 == 0
    out.extend_from_slice(&deflate(data));
    out.extend_from_slice(&adler32(data).to_be_bytes());
    out
}

fn chunk(out: &mut Vec<u8>, kind: &[u8; 4], body: &[u8]) {
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    let mut crc_in = Vec::with_capacity(4 + body.len());
    crc_in.extend_from_slice(kind);
    crc_in.extend_from_slice(body);
    out.extend_from_slice(&crc_in);
    out.extend_from_slice(&crc32(&crc_in).to_be_bytes());
}

/// One 8-bit RGB PNG. `rgb` holds `w · h · 3` bytes, row-major, top row first.
///
/// Every scanline takes filter type 0 (None). A filter would help a photograph;
/// these rasters are periodic, and LZ77 already reads the period straight out
/// of the unfiltered bytes.
pub fn encode_rgb8(w: u32, h: u32, rgb: &[u8]) -> Vec<u8> {
    assert_eq!(rgb.len(), (w * h * 3) as usize, "rgb holds w·h·3 bytes");
    let mut raw = Vec::with_capacity((h * (1 + w * 3)) as usize);
    for y in 0..h as usize {
        raw.push(0u8);
        let off = y * w as usize * 3;
        raw.extend_from_slice(&rgb[off..off + w as usize * 3]);
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    ihdr.extend_from_slice(&[8, 2, 0, 0, 0]); // bit depth 8, colour type 2 (RGB)
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The one property the encoder must hold: a decoder gets the bytes back.
    /// This inflates the stream with an independent reader, so a bug in the
    /// writer cannot hide behind a matching bug in the reader.
    fn inflate_fixed(mut bits: BitReader) -> Vec<u8> {
        let mut out: Vec<u8> = Vec::new();
        let bfinal = bits.bits(1);
        assert_eq!(bfinal, 1);
        assert_eq!(bits.bits(2), 1, "fixed Huffman block");
        loop {
            // decode one literal/length symbol from the fixed table
            let mut v = bits.code(7);
            let sym = if v <= 0b0010111 {
                v + 256
            } else {
                v = (v << 1) | bits.code(1);
                if (0b00110000..=0b10111111).contains(&v) {
                    v - 0b00110000
                } else if (0b11000000..=0b11000111).contains(&v) {
                    v - 0b11000000 + 280
                } else {
                    v = (v << 1) | bits.code(1);
                    assert!((0b110010000..=0b111111111).contains(&v), "valid 9-bit code");
                    v - 0b110010000 + 144
                }
            };
            if sym == 256 {
                return out;
            }
            if sym < 256 {
                out.push(sym as u8);
                continue;
            }
            let li = (sym - 257) as usize;
            let len = LEN_BASE[li] + bits.bits(LEN_EXTRA[li]);
            let di = bits.code(5) as usize;
            let dist = DIST_BASE[di] + bits.bits(DIST_EXTRA[di]);
            for _ in 0..len {
                let b = out[out.len() - dist as usize];
                out.push(b);
            }
        }
    }

    struct BitReader {
        d: Vec<u8>,
        p: usize,
    }
    impl BitReader {
        fn bit(&mut self) -> u32 {
            let b = (self.d[self.p >> 3] >> (self.p & 7)) & 1;
            self.p += 1;
            b as u32
        }
        fn bits(&mut self, n: u32) -> u32 {
            let mut v = 0;
            for i in 0..n {
                v |= self.bit() << i;
            }
            v
        }
        fn code(&mut self, n: u32) -> u32 {
            let mut v = 0;
            for _ in 0..n {
                v = (v << 1) | self.bit();
            }
            v
        }
    }

    #[test]
    fn deflate_round_trips_a_repetitive_raster() {
        let mut data = Vec::new();
        for y in 0..64u32 {
            for x in 0..64u32 {
                let c = if (x / 8 + y / 8) % 2 == 0 { 0xF0 } else { 0x10 };
                data.extend_from_slice(&[c, c, c]);
            }
        }
        let z = deflate(&data);
        assert!(z.len() * 8 < data.len(), "LZ77 must beat 8× on a checker");
        let back = inflate_fixed(BitReader { d: z, p: 0 });
        assert_eq!(back, data);
    }

    #[test]
    fn deflate_round_trips_incompressible_bytes() {
        // A linear congruential sequence: no long match, so the encoder falls
        // back to literals and the stream must still decode exactly.
        let mut s = 12345u32;
        let data: Vec<u8> = (0..4096)
            .map(|_| {
                s = s.wrapping_mul(1103515245).wrapping_add(12345);
                (s >> 16) as u8
            })
            .collect();
        let back = inflate_fixed(BitReader { d: deflate(&data), p: 0 });
        assert_eq!(back, data);
    }

    #[test]
    fn png_carries_the_signature_and_three_chunks() {
        let px = vec![0u8; 4 * 3 * 3];
        let png = encode_rgb8(4, 3, &px);
        assert_eq!(&png[..8], &[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
        let s = String::from_utf8_lossy(&png);
        assert!(s.contains("IHDR") && s.contains("IDAT") && s.contains("IEND"));
    }

    #[test]
    fn adler_and_crc_match_the_published_vectors() {
        assert_eq!(adler32(b"Wikipedia"), 0x11E6_0398);
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
    }
}
