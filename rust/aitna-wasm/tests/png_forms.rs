//! The PNG decoder of the core reads every form of the format (AF-222). The `image`
//! crate is the independent reader: both must give the same pixels.
//!
//! Before AF-222 the core refused a depth under 8 and an interlaced file, and the
//! export then showed the missing-texture marker with no message.

fn crc(data: &[u8]) -> u32 {
    !data.iter().fold(!0u32, |c, b| {
        (0..8).fold(c ^ *b as u32, |c, _| if c & 1 != 0 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 })
    })
}

/// A PNG that holds `raw` (the filtered lines) in stored DEFLATE blocks.
fn png(w: u32, h: u32, depth: u8, ctype: u8, interlace: u8, raw: &[u8]) -> Vec<u8> {
    let mut z = vec![0x78, 0x01];
    let blocks = raw.chunks(65535).count();
    for (i, b) in raw.chunks(65535).enumerate() {
        z.push((i + 1 == blocks) as u8);
        z.extend((b.len() as u16).to_le_bytes());
        z.extend((!(b.len() as u16)).to_le_bytes());
        z.extend(b);
    }
    let (a, b) = raw.iter().fold((1u32, 0u32), |(a, b), x| {
        let a = (a + *x as u32) % 65521;
        (a, (b + a) % 65521)
    });
    z.extend((b << 16 | a).to_be_bytes());
    let mut head = [w.to_be_bytes(), h.to_be_bytes()].concat();
    head.extend([depth, ctype, 0, 0, interlace]);
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |kind: &[u8], body: &[u8]| {
        out.extend((body.len() as u32).to_be_bytes());
        let all = [kind, body].concat();
        out.extend(&all);
        out.extend(crc(&all).to_be_bytes());
    };
    chunk(b"IHDR", &head);
    if ctype == 3 {
        let colours: Vec<u8> =
            (0..1usize << depth).flat_map(|i| [i * 37 + 5, i * 91 + 7, i * 13 + 200]).map(|v| v as u8).collect();
        chunk(b"PLTE", &colours);
    }
    chunk(b"IDAT", &z);
    chunk(b"IEND", &[]);
    out
}

#[test]
fn every_png_form_decodes_as_the_image_crate_reads_it() {
    let passes = [(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)];
    let forms = [(0, 1, &[1, 2, 4, 8, 16][..]), (2, 3, &[8, 16]), (3, 1, &[1, 2, 4, 8]), (4, 2, &[8, 16]), (6, 4, &[8, 16])];
    let mut seed = 1u32;
    for (w, h) in [(1u32, 1u32), (2, 2), (5, 3), (9, 11), (17, 8)] {
        for (ctype, channels, depths) in forms {
            for &depth in depths {
                for interlace in [0u8, 1] {
                    let whole = [(0, 0, 1, 1)];
                    let mut raw = Vec::new();
                    for &(x0, y0, dx, dy) in if interlace == 1 { &passes[..] } else { &whole[..] } {
                        let (cols, rows) = (w.saturating_sub(x0).div_ceil(dx), h.saturating_sub(y0).div_ceil(dy));
                        if cols == 0 {
                            continue;
                        }
                        for y in 0..rows {
                            raw.push((y % 5) as u8); // each filter in turn
                            for _ in 0..(cols * channels * depth as u32).div_ceil(8) {
                                seed = seed.wrapping_mul(1_103_515_245).wrapping_add(12345);
                                raw.push((seed >> 16) as u8);
                            }
                        }
                    }
                    let label = format!("{w}x{h}, type {ctype}, depth {depth}, interlace {interlace}");
                    let file = png(w, h, depth, ctype, interlace, &raw);
                    let ours = aitna_core::png::decode_rgb8(&file).unwrap_or_else(|e| panic!("{label}: {e}"));
                    let theirs = image::load_from_memory(&file).unwrap_or_else(|e| panic!("{label}: {e}"));
                    assert_eq!((ours.w, ours.h), (w, h), "{label}");
                    // `image` rounds a 16-bit sample, and the core keeps its high byte
                    let most = (depth == 16) as u8;
                    for (a, b) in ours.rgb.iter().zip(theirs.to_rgb8().into_raw()) {
                        assert!(a.abs_diff(b) <= most, "{label}: {a} is not {b}");
                    }
                }
            }
        }
    }
}
