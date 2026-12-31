//! A minimal PNG encoder and decoder, and the DEFLATE streams they need.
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
//! # The decoder
//!
//! [`decode_rgb8`] reads the PNG of an author's `texture(image: …)` leaf into
//! 8-bit RGB, so a composed texture can sample it (the texture-sort plan, §2.6).
//! It inflates all three DEFLATE block types and checks the Adler-32 and the
//! chunk CRCs. It reads each colour type at each bit depth that PNG permits, with
//! and without the Adam7 interlace.
//! The image size is checked against [`MAX_DIM`] BEFORE any allocation.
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
            c = if c & 1 != 0 {
                0xEDB8_8320 ^ (c >> 1)
            } else {
                c >> 1
            };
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
    // 5552 is the largest block for which `b` cannot overflow a `u32`.
    let (mut a, mut b) = (1u32, 0u32);
    for block in data.chunks(5552) {
        for &x in block {
            a += x as u32;
            b += a;
        }
        a %= 65521;
        b %= 65521;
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
        BitWriter {
            out: Vec::new(),
            acc: 0,
            n: 0,
        }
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
                // A longer match agrees at the byte after the best one so far.
                if data[cand + best_len] != data[i + best_len] {
                    cand = prev[cand];
                    continue;
                }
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
    encode(w, h, rgb, 3)
}

/// The same with an alpha: `rgba` holds `w · h · 4` bytes.
pub fn encode_rgba8(w: u32, h: u32, rgba: &[u8]) -> Vec<u8> {
    encode(w, h, rgba, 4)
}

fn encode(w: u32, h: u32, px: &[u8], n: usize) -> Vec<u8> {
    let row = w as usize * n;
    assert_eq!(px.len(), h as usize * row, "a pixel has {n} bytes");
    let mut raw = Vec::with_capacity(h as usize * (1 + row));
    for y in 0..h as usize {
        raw.push(0u8);
        raw.extend_from_slice(&px[y * row..(y + 1) * row]);
    }
    let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
    let mut ihdr = Vec::with_capacity(13);
    ihdr.extend_from_slice(&w.to_be_bytes());
    ihdr.extend_from_slice(&h.to_be_bytes());
    // bit depth 8, and colour type 2 (RGB) or 6 (RGBA)
    ihdr.extend_from_slice(&[8, if n == 4 { 6 } else { 2 }, 0, 0, 0]);
    chunk(&mut out, b"IHDR", &ihdr);
    chunk(&mut out, b"IDAT", &zlib(&raw));
    chunk(&mut out, b"IEND", &[]);
    out
}

// ---------------------------------------------------------------------------
// the decoder
// ---------------------------------------------------------------------------

/// The largest width or height the decoder accepts. A 4096 × 4096 RGB image is
/// 48 MiB, which keeps a decode inside the memory of the wasm module.
pub const MAX_DIM: u32 = 4096;

/// The seven passes of an interlaced PNG: the first column and row, and the steps.
const ADAM7: [(usize, usize, usize, usize); 7] = [
    (0, 0, 8, 8),
    (4, 0, 8, 8),
    (0, 4, 4, 8),
    (2, 0, 4, 4),
    (0, 2, 2, 4),
    (1, 0, 2, 2),
    (0, 1, 1, 2),
];

/// A decoded image: 8-bit RGB, row-major, the FIRST row stored in the file first.
/// The alpha channel of the file, if any, is dropped (the texture-sort plan, R4).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decoded {
    pub w: u32,
    pub h: u32,
    /// `w · h · 3` bytes.
    pub rgb: Vec<u8>,
}

/// Reads DEFLATE fields LSB first. An overrun is an `Err`, never a panic.
struct BitSource<'a> {
    d: &'a [u8],
    pos: usize, // in bits
}

impl BitSource<'_> {
    fn bit(&mut self) -> Result<u32, String> {
        let byte = self
            .d
            .get(self.pos >> 3)
            .ok_or("the compressed data ends early")?;
        let b = (byte >> (self.pos & 7)) & 1;
        self.pos += 1;
        Ok(b as u32)
    }
    fn bits(&mut self, n: u32) -> Result<u32, String> {
        let mut v = 0;
        for i in 0..n {
            v |= self.bit()? << i;
        }
        Ok(v)
    }
    /// Skip to the next byte boundary and return the byte offset.
    fn align(&mut self) -> usize {
        self.pos = (self.pos + 7) & !7;
        self.pos >> 3
    }
}

/// A canonical Huffman code: the count of codes per length, and the symbols in
/// code order (the method of zlib's `puff.c`).
struct Huffman {
    count: [u16; 16],
    symbol: Vec<u16>,
}

impl Huffman {
    fn new(lengths: &[u8]) -> Result<Huffman, String> {
        let mut count = [0u16; 16];
        for &l in lengths {
            count[l as usize] += 1;
        }
        // An over-subscribed set of lengths is not a prefix code.
        let mut left = 1i32;
        for &c in &count[1..] {
            left = (left << 1) - c as i32;
            if left < 0 {
                return Err("a Huffman code is over-subscribed".into());
            }
        }
        let mut offs = [0u16; 16];
        for l in 1..15 {
            offs[l + 1] = offs[l] + count[l];
        }
        let mut symbol = vec![0u16; lengths.len()];
        for (s, &l) in lengths.iter().enumerate() {
            if l != 0 {
                symbol[offs[l as usize] as usize] = s as u16;
                offs[l as usize] += 1;
            }
        }
        Ok(Huffman { count, symbol })
    }

    fn decode(&self, bits: &mut BitSource) -> Result<u16, String> {
        let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
        for len in 1..16 {
            code |= bits.bit()? as i32;
            let count = self.count[len] as i32;
            if code - count < first {
                return Ok(self.symbol[(index + (code - first)) as usize]);
            }
            index += count;
            first += count;
            first <<= 1;
            code <<= 1;
        }
        Err("a Huffman code is not in the table".into())
    }
}

/// The order in which a dynamic block lists its code-length code lengths.
const CLEN_ORDER: [usize; 19] = [
    16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
];

/// Inflate one raw DEFLATE stream. `limit` is the largest output the caller
/// accepts: the stream is an `Err` as soon as it passes it, so a hostile
/// stream cannot grow the buffer.
fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    const LONG: &str = "the image data is longer than its header says";
    let mut bits = BitSource { d: data, pos: 0 };
    let mut out: Vec<u8> = Vec::new();
    loop {
        let last = bits.bits(1)?;
        match bits.bits(2)? {
            0 => {
                let at = bits.align();
                let head = data
                    .get(at..at + 4)
                    .ok_or("the compressed data ends early")?;
                let len = u16::from_le_bytes([head[0], head[1]]) as usize;
                let nlen = u16::from_le_bytes([head[2], head[3]]);
                if nlen != !(len as u16) {
                    return Err("a stored block has a bad length check".into());
                }
                let body = data
                    .get(at + 4..at + 4 + len)
                    .ok_or("the compressed data ends early")?;
                if out.len() + len > limit {
                    return Err(LONG.into());
                }
                out.extend_from_slice(body);
                bits.pos = (at + 4 + len) * 8;
            }
            t @ (1 | 2) => {
                let (lit, dist) = if t == 1 {
                    let mut l = [8u8; 288];
                    l[144..256].fill(9);
                    l[256..280].fill(7);
                    (Huffman::new(&l)?, Huffman::new(&[5u8; 30])?)
                } else {
                    let nlen = bits.bits(5)? as usize + 257;
                    let ndist = bits.bits(5)? as usize + 1;
                    let ncode = bits.bits(4)? as usize + 4;
                    if nlen > 286 || ndist > 30 {
                        return Err("a dynamic block has too many codes".into());
                    }
                    let mut cl = [0u8; 19];
                    for &o in CLEN_ORDER.iter().take(ncode) {
                        cl[o] = bits.bits(3)? as u8;
                    }
                    let clh = Huffman::new(&cl)?;
                    let mut lengths = vec![0u8; nlen + ndist];
                    let mut i = 0;
                    while i < nlen + ndist {
                        let sym = clh.decode(&mut bits)?;
                        if sym < 16 {
                            lengths[i] = sym as u8;
                            i += 1;
                            continue;
                        }
                        let (value, rep) = match sym {
                            16 => {
                                if i == 0 {
                                    return Err("a length repeat has nothing to repeat".into());
                                }
                                (lengths[i - 1], 3 + bits.bits(2)? as usize)
                            }
                            17 => (0, 3 + bits.bits(3)? as usize),
                            _ => (0, 11 + bits.bits(7)? as usize),
                        };
                        if i + rep > nlen + ndist {
                            return Err("a code-length run passes the end of its table".into());
                        }
                        lengths[i..i + rep].fill(value);
                        i += rep;
                    }
                    if lengths[256] == 0 {
                        return Err("a dynamic block has no end-of-block code".into());
                    }
                    (
                        Huffman::new(&lengths[..nlen])?,
                        Huffman::new(&lengths[nlen..])?,
                    )
                };
                loop {
                    let sym = lit.decode(&mut bits)? as usize;
                    if sym < 256 {
                        if out.len() >= limit {
                            return Err(LONG.into());
                        }
                        out.push(sym as u8);
                    } else if sym == 256 {
                        break;
                    } else {
                        let li = sym - 257;
                        if li >= 29 {
                            return Err("a length symbol is out of range".into());
                        }
                        let len = (LEN_BASE[li] + bits.bits(LEN_EXTRA[li])?) as usize;
                        let di = dist.decode(&mut bits)? as usize;
                        if di >= 30 {
                            return Err("a distance symbol is out of range".into());
                        }
                        let d = (DIST_BASE[di] + bits.bits(DIST_EXTRA[di])?) as usize;
                        if d > out.len() {
                            return Err("a match reaches before the start of the data".into());
                        }
                        if out.len() + len > limit {
                            return Err(LONG.into());
                        }
                        for _ in 0..len {
                            out.push(out[out.len() - d]);
                        }
                    }
                }
            }
            _ => return Err("a DEFLATE block has the reserved type 3".into()),
        }
        if last == 1 {
            return Ok(out);
        }
    }
}

/// Inflate a zlib container: check the header and the Adler-32 trailer.
fn unzlib(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    if data.len() < 6 {
        return Err("the zlib stream is too short".into());
    }
    let (cmf, flg) = (data[0], data[1]);
    if cmf & 0x0F != 8 || !(((cmf as u32) << 8) | flg as u32).is_multiple_of(31) {
        return Err("the zlib header is not valid".into());
    }
    if flg & 0x20 != 0 {
        return Err("the zlib stream asks for a preset dictionary".into());
    }
    let body = &data[2..data.len() - 4];
    let out = inflate(body, limit)?;
    let want = u32::from_be_bytes(data[data.len() - 4..].try_into().unwrap());
    if adler32(&out) != want {
        return Err("the zlib Adler-32 check fails".into());
    }
    Ok(out)
}

/// Undo one scanline filter in place. `prev` is the unfiltered row above.
fn unfilter(kind: u8, row: &mut [u8], prev: &[u8], bpp: usize) -> Result<(), String> {
    match kind {
        0 => {}
        1 => {
            for i in bpp..row.len() {
                row[i] = row[i].wrapping_add(row[i - bpp]);
            }
        }
        2 => {
            for i in 0..row.len() {
                row[i] = row[i].wrapping_add(prev[i]);
            }
        }
        3 => {
            for i in 0..row.len() {
                let left = if i >= bpp { row[i - bpp] as u32 } else { 0 };
                row[i] = row[i].wrapping_add(((left + prev[i] as u32) / 2) as u8);
            }
        }
        4 => {
            for i in 0..row.len() {
                let a = if i >= bpp { row[i - bpp] as i32 } else { 0 };
                let b = prev[i] as i32;
                let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
                let p = a + b - c;
                let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
                let pred = if pa <= pb && pa <= pc {
                    a
                } else if pb <= pc {
                    b
                } else {
                    c
                };
                row[i] = row[i].wrapping_add(pred as u8);
            }
        }
        k => return Err(format!("a scanline has the unknown filter type {k}")),
    }
    Ok(())
}

/// Decode a PNG file to 8-bit RGB.
///
/// Colour types 0 (grey), 2 (RGB), 3 (palette), 4 (grey and alpha) and 6 (RGB
/// and alpha), at each bit depth of the format. A 16-bit sample keeps its high
/// byte. A grey sample of `d < 8` bits is scaled by `255 / (2^d - 1)`, which is
/// a whole number. A grey image fills all three components with the grey. Alpha
/// and `tRNS` are ignored. A size over [`MAX_DIM`], a bad CRC or Adler-32 and a
/// stream that does not parse are each an `Err`.
pub fn decode_rgb8(data: &[u8]) -> Result<Decoded, String> {
    if data.len() < 8 || data[..8] != [0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A] {
        return Err("not a PNG file (bad signature)".into());
    }
    let mut off = 8usize;
    let mut ihdr: Option<(u32, u32, u8, u8, bool)> = None;
    let mut palette: Vec<[u8; 3]> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut ended = false;
    while off + 12 <= data.len() {
        let len = u32::from_be_bytes(data[off..off + 4].try_into().unwrap()) as usize;
        let kind: [u8; 4] = data[off + 4..off + 8].try_into().unwrap();
        let end = off
            .checked_add(12)
            .and_then(|e| e.checked_add(len))
            .filter(|&e| e <= data.len())
            .ok_or("a PNG chunk passes the end of the file")?;
        let body = &data[off + 8..end - 4];
        let want = u32::from_be_bytes(data[end - 4..end].try_into().unwrap());
        // The critical chunks are checked; an ancillary chunk is skipped unread.
        if matches!(&kind, b"IHDR" | b"PLTE" | b"IDAT") && crc32(&data[off + 4..end - 4]) != want {
            return Err(format!(
                "the {} chunk fails its CRC check",
                String::from_utf8_lossy(&kind)
            ));
        }
        match &kind {
            b"IHDR" => {
                if ihdr.is_some() || body.len() != 13 {
                    return Err("the IHDR chunk is not valid".into());
                }
                let w = u32::from_be_bytes(body[0..4].try_into().unwrap());
                let h = u32::from_be_bytes(body[4..8].try_into().unwrap());
                let (depth, ctype, comp, filt, interlace) =
                    (body[8], body[9], body[10], body[11], body[12]);
                if w == 0 || h == 0 {
                    return Err("the image has a zero width or height".into());
                }
                if w > MAX_DIM || h > MAX_DIM {
                    return Err(format!(
                        "the image is {w}x{h} pixels, over the {MAX_DIM}x{MAX_DIM} limit"
                    ));
                }
                if comp != 0 || filt != 0 {
                    return Err("the PNG compression or filter method is not 0".into());
                }
                if interlace > 1 {
                    return Err(format!("the PNG interlace method {interlace} is not valid"));
                }
                let depth_ok = match ctype {
                    0 => matches!(depth, 1 | 2 | 4 | 8 | 16),
                    3 => matches!(depth, 1 | 2 | 4 | 8),
                    2 | 4 | 6 => matches!(depth, 8 | 16),
                    _ => return Err(format!("the PNG colour type {ctype} is not valid")),
                };
                if !depth_ok {
                    return Err(format!(
                        "the bit depth {depth} is not valid for colour type {ctype}"
                    ));
                }
                ihdr = Some((w, h, depth, ctype, interlace == 1));
            }
            b"PLTE" => {
                if !body.len().is_multiple_of(3) || body.len() > 768 {
                    return Err("the PLTE chunk is not valid".into());
                }
                palette = body.chunks(3).map(|c| [c[0], c[1], c[2]]).collect();
            }
            b"IDAT" => {
                if ihdr.is_none() {
                    return Err("an IDAT chunk comes before IHDR".into());
                }
                idat.extend_from_slice(body);
            }
            b"IEND" => {
                ended = true;
                break;
            }
            _ => {}
        }
        off = end;
    }
    let (w, h, depth, ctype, adam7) = ihdr.ok_or("the PNG has no IHDR chunk")?;
    if !ended {
        return Err("the PNG has no IEND chunk".into());
    }
    if ctype == 3 && palette.is_empty() {
        return Err("a palette PNG has no PLTE chunk".into());
    }
    let channels = match ctype {
        0 | 3 => 1,
        4 => 2,
        2 => 3,
        _ => 4,
    };
    let depth = depth as usize;
    let (wu, hu) = (w as usize, h as usize);
    // The passes of the file, without those that hold no pixel: (x0, y0, dx, dy), and
    // the columns and rows of each. A file with no interlace has one.
    let whole = [(0, 0, 1, 1)];
    let passes = (if adam7 { &ADAM7[..] } else { &whole[..] })
        .iter()
        .map(|&(x0, y0, dx, dy)| {
            let size = (wu.saturating_sub(x0).div_ceil(dx), hu.saturating_sub(y0).div_ceil(dy));
            ((x0, y0, dx, dy), size)
        })
        .filter(|(_, (cols, rows))| *cols > 0 && *rows > 0);
    let stride = |cols: usize| (cols * channels * depth).div_ceil(8);
    let size = passes.clone().map(|(_, (cols, rows))| rows * (stride(cols) + 1)).sum();
    let raw = unzlib(&idat, size)?;
    if raw.len() != size {
        return Err("the image data is shorter than its header says".into());
    }
    // The filters see bytes, so a pixel of less than one byte counts as one.
    let bpp = (channels * depth).div_ceil(8);
    let mut rgb = vec![0u8; wu * hu * 3];
    let mut lines = &raw[..];
    for ((x0, y0, dx, dy), (cols, rows)) in passes {
        let mut prev = vec![0u8; stride(cols)];
        for y in 0..rows {
            let (line, rest) = lines.split_at(stride(cols) + 1);
            lines = rest;
            let mut cur = line[1..].to_vec();
            unfilter(line[0], &mut cur, &prev, bpp)?;
            for x in 0..cols {
                // The first pixel of a packed byte is in its HIGH bits.
                let s = |k: usize| match depth {
                    8 => cur[x * channels + k],
                    16 => cur[(x * channels + k) * 2],
                    d => (cur[x * d / 8] >> (8 - d - x * d % 8)) & ((1 << d) - 1),
                };
                let texel = match ctype {
                    0 if depth < 8 => [s(0) * (255 / ((1 << depth) - 1)) as u8; 3],
                    0 | 4 => [s(0); 3],
                    2 | 6 => [s(0), s(1), s(2)],
                    _ => *palette
                        .get(s(0) as usize)
                        .ok_or("a palette index is outside the PLTE chunk")?,
                };
                let at = ((y0 + y * dy) * wu + x0 + x * dx) * 3;
                rgb[at..at + 3].copy_from_slice(&texel);
            }
            prev = cur;
        }
    }
    Ok(Decoded { w, h, rgb })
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
        let back = inflate_fixed(BitReader {
            d: deflate(&data),
            p: 0,
        });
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

    // ---- the decoder ------------------------------------------------------

    /// The sample of channel `c` at `(x, y)`. `tests/png_fixtures/make.py`
    /// writes the fixtures from the same formula.
    fn pix(x: u32, y: u32, c: u32) -> u8 {
        (x * 37 + y * 91 + c * 53 + (x * y) % 17) as u8
    }

    fn expect_rgb(w: u32, h: u32) -> Vec<u8> {
        let mut v = Vec::new();
        for y in 0..h {
            for x in 0..w {
                v.extend_from_slice(&[pix(x, y, 0), pix(x, y, 1), pix(x, y, 2)]);
            }
        }
        v
    }

    #[test]
    fn decoder_round_trips_the_encoder() {
        // Several sizes, and a byte pattern that is not periodic.
        for (w, h) in [(1u32, 1u32), (2, 3), (17, 5), (64, 64), (100, 7)] {
            let rgb = expect_rgb(w, h);
            let back = decode_rgb8(&encode_rgb8(w, h, &rgb)).unwrap();
            assert_eq!((back.w, back.h), (w, h));
            assert_eq!(back.rgb, rgb, "{w}x{h}");
        }
    }

    #[test]
    fn decoder_reads_dynamic_huffman_blocks_from_zlib() {
        // `dynamic.png` is a Python `zlib.compress(level=9)` stream; `make.py`
        // asserts that its first block is BTYPE 2.
        let data = include_bytes!("../tests/png_fixtures/dynamic.png");
        assert_eq!(
            (data[43] >> 1) & 3,
            2,
            "the fixture must use a dynamic block"
        );
        let d = decode_rgb8(data).unwrap();
        assert_eq!((d.w, d.h), (64, 48));
        assert_eq!(d.rgb, expect_rgb(64, 48));
    }

    #[test]
    fn decoder_undoes_each_scanline_filter() {
        let cases: [(&str, &[u8]); 5] = [
            (
                "sub",
                include_bytes!("../tests/png_fixtures/filter_sub.png"),
            ),
            ("up", include_bytes!("../tests/png_fixtures/filter_up.png")),
            (
                "average",
                include_bytes!("../tests/png_fixtures/filter_average.png"),
            ),
            (
                "paeth",
                include_bytes!("../tests/png_fixtures/filter_paeth.png"),
            ),
            (
                "mixed",
                include_bytes!("../tests/png_fixtures/filter_mixed.png"),
            ),
        ];
        for (name, data) in cases {
            let d = decode_rgb8(data).unwrap();
            assert_eq!((d.w, d.h), (13, 9), "{name}");
            assert_eq!(d.rgb, expect_rgb(13, 9), "filter {name}");
        }
    }

    #[test]
    fn decoder_reads_every_colour_type() {
        let (w, h) = (13u32, 9u32);
        // Type 0: the grey fills all three components.
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/gray8.png")).unwrap();
        let grey: Vec<u8> = (0..h)
            .flat_map(|y| (0..w).flat_map(move |x| [pix(x, y, 0); 3]))
            .collect();
        assert_eq!(d.rgb, grey);
        // Type 4: grey and alpha. The alpha is dropped.
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/graya8.png")).unwrap();
        assert_eq!(d.rgb, grey);
        // Type 6: RGB and alpha. The alpha is dropped.
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/rgba8.png")).unwrap();
        assert_eq!(d.rgb, expect_rgb(w, h));
        // Type 2 at depth 16: the high byte is kept.
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/rgb16.png")).unwrap();
        assert_eq!(d.rgb, expect_rgb(w, h));
        // Type 3: the palette entry i is (i*50, 255 - i*50, i).
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/palette8.png")).unwrap();
        let pal: Vec<u8> = (0..h)
            .flat_map(|y| {
                (0..w).flat_map(move |x| {
                    let i = pix(x, y, 0) % 5;
                    [i * 50, 255 - i * 50, i]
                })
            })
            .collect();
        assert_eq!(d.rgb, pal);
    }

    /// The forms that paint programs write to save space, and Adam7 (AF-222).
    /// `aitna-wasm/tests/png_forms.rs` compares every form with a second decoder.
    #[test]
    fn decoder_reads_packed_and_interlaced_files() {
        let whole = decode_rgb8(include_bytes!("../tests/png_fixtures/palette8.png")).unwrap();
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/palette4.png")).unwrap();
        assert_eq!(d, whole);
        let d = decode_rgb8(include_bytes!("../tests/png_fixtures/interlaced.png")).unwrap();
        assert_eq!((d.w, d.h), (13, 9));
        assert_eq!(d.rgb, expect_rgb(13, 9));
        let bit = |x, y| (pix(x, y, 0) % 5) & 1;
        let one = decode_rgb8(include_bytes!("../tests/png_fixtures/palette1.png")).unwrap();
        let grey = decode_rgb8(include_bytes!("../tests/png_fixtures/gray1.png")).unwrap();
        for (i, (p, g)) in one.rgb.chunks(3).zip(grey.rgb.chunks(3)).enumerate() {
            let b = bit(i as u32 % 13, i as u32 / 13);
            assert_eq!(p, [b * 50, 255 - b * 50, b]);
            assert_eq!(g, [b * 255; 3]);
        }
    }

    #[test]
    fn decoder_reads_a_stored_block() {
        // A zlib stream whose one block is STORED (BTYPE 0), built by hand.
        let rgb = expect_rgb(5, 4);
        let mut raw = Vec::new();
        for y in 0..4usize {
            raw.push(0u8);
            raw.extend_from_slice(&rgb[y * 15..(y + 1) * 15]);
        }
        let mut z = vec![0x78, 0x01, 0x01];
        z.extend_from_slice(&(raw.len() as u16).to_le_bytes());
        z.extend_from_slice(&(!(raw.len() as u16)).to_le_bytes());
        z.extend_from_slice(&raw);
        z.extend_from_slice(&adler32(&raw).to_be_bytes());
        let d = decode_rgb8(&png_with(5, 4, [8, 2, 0, 0, 0], &z)).unwrap();
        assert_eq!(d.rgb, rgb);
    }

    /// A PNG from an IHDR tail (depth, type, 0, 0, interlace) and a zlib body.
    fn png_with(w: u32, h: u32, tail: [u8; 5], z: &[u8]) -> Vec<u8> {
        let mut out = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A];
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&w.to_be_bytes());
        ihdr.extend_from_slice(&h.to_be_bytes());
        ihdr.extend_from_slice(&tail);
        chunk(&mut out, b"IHDR", &ihdr);
        chunk(&mut out, b"IDAT", z);
        chunk(&mut out, b"IEND", &[]);
        out
    }

    #[test]
    fn decoder_refuses_what_it_cannot_read() {
        let err = |d: &[u8]| decode_rgb8(d).unwrap_err();
        let head = |tail| png_with(2, 2, tail, &zlib(&[0; 6]));
        assert!(err(include_bytes!("../tests/png_fixtures/corrupt.png")).contains("shorter"));
        assert!(err(&head([4, 2, 0, 0, 0])).contains("bit depth 4"));
        assert!(err(&head([8, 0, 0, 0, 2])).contains("interlace method 2"));
        assert!(err(b"not a png at all").contains("signature"));
    }

    #[test]
    fn decoder_refuses_a_big_image_before_it_allocates() {
        // The header says 4097 x 1. The IDAT body is junk: the size check must
        // fire first, so the junk is never inflated.
        let e = decode_rgb8(&png_with(MAX_DIM + 1, 1, [8, 2, 0, 0, 0], &[0xFF; 8])).unwrap_err();
        assert!(e.contains("limit"), "{e}");
        // 4096 x 4096 is the largest legal size. A short stream then fails on
        // the data, not on the size.
        let e = decode_rgb8(&png_with(MAX_DIM, MAX_DIM, [8, 2, 0, 0, 0], &[0xFF; 8])).unwrap_err();
        assert!(!e.contains("limit"), "{e}");
        let e = decode_rgb8(&png_with(0, 5, [8, 2, 0, 0, 0], &[0; 8])).unwrap_err();
        assert!(e.contains("zero"), "{e}");
    }

    #[test]
    fn decoder_bounds_the_inflated_size_by_the_header() {
        // A valid stream with MORE data than a 1 x 1 header allows.
        let rgb = expect_rgb(4, 4);
        let big = decode_rgb8(&encode_rgb8(4, 4, &rgb)).unwrap();
        assert_eq!(big.rgb, rgb);
        let mut raw = Vec::new();
        for y in 0..4usize {
            raw.push(0u8);
            raw.extend_from_slice(&rgb[y * 12..(y + 1) * 12]);
        }
        let e = decode_rgb8(&png_with(1, 1, [8, 2, 0, 0, 0], &zlib(&raw))).unwrap_err();
        assert!(e.contains("longer"), "{e}");
    }

    #[test]
    fn decoder_returns_err_for_a_corrupt_stream_and_never_panics() {
        let good = encode_rgb8(8, 8, &expect_rgb(8, 8));
        // Every truncation.
        for n in 0..good.len() {
            let _ = decode_rgb8(&good[..n]);
            assert!(decode_rgb8(&good[..n]).is_err(), "truncated at {n}");
        }
        // Every single-byte change. Either an Err or the same pixels back
        // (a change inside an ancillary field): never a panic.
        for i in 0..good.len() {
            let mut bad = good.clone();
            bad[i] ^= 0x5A;
            let _ = decode_rgb8(&bad);
        }
        // The same on the dynamic-Huffman fixture, to reach the table decoder.
        let dynamic = include_bytes!("../tests/png_fixtures/dynamic.png");
        for i in 0..dynamic.len() {
            let mut bad = dynamic.to_vec();
            bad[i] ^= 0xFF;
            let _ = decode_rgb8(&bad);
        }
        // A bad Adler-32 is an Err. The trailer sits before the IEND chunk.
        let mut bad = good.clone();
        let adler_at = bad.len() - 12 - 4 - 4;
        bad[adler_at] ^= 1;
        // The CRC of the IDAT chunk now fails first; recompute it.
        let idat_start = 8 + 25;
        let len = u32::from_be_bytes(bad[idat_start..idat_start + 4].try_into().unwrap()) as usize;
        let crc = crc32(&bad[idat_start + 4..idat_start + 8 + len]);
        bad[idat_start + 8 + len..idat_start + 12 + len].copy_from_slice(&crc.to_be_bytes());
        let e = decode_rgb8(&bad).unwrap_err();
        assert!(e.contains("Adler"), "{e}");
    }
}
