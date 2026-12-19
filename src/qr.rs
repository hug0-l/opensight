//! Pure-Rust QR Code (Model 2) encoder — byte mode, error-correction level L,
//! versions 1–9 (up to 230 bytes of payload).
//!
//! Used by the test-signal renderer for the QR overlay. The implementation
//! follows ISO/IEC 18004: byte-mode data encoding, Reed–Solomon error
//! correction over GF(2^8) with primitive polynomial 0x11D, function patterns
//! (finders, separators, timing, alignment, dark module, format/version info),
//! all eight data masks with the standard penalty score, and codeword
//! interleaving for multi-block versions.

/// A rendered QR matrix (`size × size`, dark = true).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    pub version: u8,
    pub mask: u8,
    pub size: usize,
    pub modules: Vec<bool>,
}

impl QrCode {
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }
}

/// (size, total data codewords, EC codewords per block, block count) for ECC level L.
const VERSIONS: [(usize, usize, usize, usize); 9] = [
    (21, 19, 7, 1),
    (25, 34, 10, 1),
    (29, 55, 15, 1),
    (33, 80, 20, 1),
    (37, 108, 26, 1),
    (41, 136, 18, 2),
    (45, 156, 20, 2),
    (49, 194, 24, 2),
    (53, 232, 30, 2),
];

/// Alignment pattern centre coordinates per version (1..=9).
const ALIGN: [&[usize]; 9] = [
    &[],
    &[6, 18],
    &[6, 22],
    &[6, 26],
    &[6, 30],
    &[6, 34],
    &[6, 22, 38],
    &[6, 24, 42],
    &[6, 26, 46],
];

pub const MAX_BYTES: usize = 230;

fn gf_mul(x: u8, y: u8) -> u8 {
    let mut z: u8 = 0;
    for i in (0..8).rev() {
        let carry = if z & 0x80 != 0 { 0x1D } else { 0 };
        z = (z << 1) ^ carry;
        if ((y >> i) & 1) != 0 {
            z ^= x;
        }
    }
    z
}

/// Reed–Solomon generator polynomial of the given degree (highest power omitted).
fn rs_generator(degree: usize) -> Vec<u8> {
    let mut result = vec![0u8; degree];
    result[degree - 1] = 1;
    let mut root: u8 = 1;
    for _ in 0..degree {
        for j in 0..degree {
            result[j] = gf_mul(result[j], root);
            if j + 1 < degree {
                result[j] ^= result[j + 1];
            }
        }
        root = gf_mul(root, 2);
    }
    result
}

/// Compute `degree` Reed–Solomon error-correction codewords for `data`.
pub fn reed_solomon_remainder(data: &[u8], degree: usize) -> Vec<u8> {
    let divisor = rs_generator(degree);
    let mut remainder = vec![0u8; degree];
    for &b in data {
        let factor = b ^ remainder[0];
        remainder.remove(0);
        remainder.push(0);
        for (i, coef) in divisor.iter().enumerate() {
            remainder[i] ^= gf_mul(*coef, factor);
        }
    }
    remainder
}

fn push_bits(bits: &mut Vec<bool>, value: u32, count: usize) {
    for i in (0..count).rev() {
        bits.push(((value >> i) & 1) != 0);
    }
}

fn mask_condition(mask: u8, x: usize, y: usize) -> bool {
    match mask {
        0 => (x + y) % 2 == 0,
        1 => y % 2 == 0,
        2 => x % 3 == 0,
        3 => (x + y) % 3 == 0,
        4 => (y / 2 + x / 3) % 2 == 0,
        5 => (x * y) % 2 + (x * y) % 3 == 0,
        6 => ((x * y) % 2 + (x * y) % 3) % 2 == 0,
        7 => ((x + y) % 2 + (x * y) % 3) % 2 == 0,
        _ => false,
    }
}

fn format_bits(mask: u8) -> u16 {
    // Error-correction level L has format indicator 01.
    let data: u16 = (0b01 << 3) | (mask as u16 & 0b111);
    let mut rem = data;
    for _ in 0..10 {
        rem = (rem << 1) ^ ((rem >> 9) * 0x537);
    }
    (((data << 10) | rem) ^ 0x5412) & 0x7FFF
}

fn version_bits(version: u8) -> u32 {
    let mut rem = version as u32;
    for _ in 0..12 {
        rem = (rem << 1) ^ ((rem >> 11) * 0x1F25);
    }
    ((version as u32) << 12) | rem
}

fn write_format(modules: &mut [bool], size: usize, mask: u8) {
    let bits = format_bits(mask);
    let bit = |i: usize| ((bits >> i) & 1) != 0;
    for i in 0..6 {
        modules[i * size + 8] = bit(i);
    }
    modules[7 * size + 8] = bit(6);
    modules[8 * size + 8] = bit(7);
    modules[8 * size + 7] = bit(8);
    for i in 9..15 {
        modules[8 * size + (14 - i)] = bit(i);
    }
    // Second copy.
    for i in 0..8 {
        modules[8 * size + (size - 1 - i)] = bit(i);
    }
    for i in 8..15 {
        modules[(size - 15 + i) * size + 8] = bit(i);
    }
}

fn write_version(modules: &mut [bool], size: usize, version: u8) {
    let bits = version_bits(version);
    for i in 0..18 {
        let bit = ((bits >> i) & 1) != 0;
        let a = size - 11 + i % 3;
        let b = i / 3;
        modules[b * size + a] = bit;
        modules[a * size + b] = bit;
    }
}

fn penalty_score(modules: &[bool], size: usize) -> u32 {
    let mut score: u32 = 0;
    let get = |x: usize, y: usize| modules[y * size + x];

    // Rule 1: runs of five or more same-colour modules in rows and columns.
    for y in 0..size {
        let mut run_color = get(0, y);
        let mut run_len: u32 = 1;
        for x in 1..size {
            let c = get(x, y);
            if c == run_color {
                run_len += 1;
                if run_len == 5 {
                    score += 3;
                } else if run_len > 5 {
                    score += 1;
                }
            } else {
                run_color = c;
                run_len = 1;
            }
        }
    }
    for x in 0..size {
        let mut run_color = get(x, 0);
        let mut run_len: u32 = 1;
        for y in 1..size {
            let c = get(x, y);
            if c == run_color {
                run_len += 1;
                if run_len == 5 {
                    score += 3;
                } else if run_len > 5 {
                    score += 1;
                }
            } else {
                run_color = c;
                run_len = 1;
            }
        }
    }

    // Rule 2: 2x2 blocks of same colour.
    for y in 0..size.saturating_sub(1) {
        for x in 0..size.saturating_sub(1) {
            let c = get(x, y);
            if get(x + 1, y) == c && get(x, y + 1) == c && get(x + 1, y + 1) == c {
                score += 3;
            }
        }
    }

    // Rule 3: finder-like 1:1:3:1:1 patterns with a four-module light area
    // before or after them (the symbol edge counts as light area).
    fn scan_n3(seq: &[bool], score: &mut u32) {
        const PATTERN: [bool; 7] = [true, false, true, true, true, false, true];
        let n = seq.len();
        let mut idx = 0usize;
        while idx + 7 <= n {
            if seq[idx..idx + 7] == PATTERN {
                let before_light = idx == 0 || !seq[idx.saturating_sub(4)..idx].iter().any(|b| *b);
                let after = idx + 7;
                let after_light = after >= n || !seq[after..(after + 4).min(n)].iter().any(|b| *b);
                if before_light || after_light {
                    *score += 40;
                    idx += 7;
                } else {
                    idx += 4;
                }
            } else {
                idx += 1;
            }
        }
    }
    let mut line = vec![false; size];
    for y in 0..size {
        for x in 0..size {
            line[x] = get(x, y);
        }
        scan_n3(&line, &mut score);
    }
    for x in 0..size {
        for y in 0..size {
            line[y] = get(x, y);
        }
        scan_n3(&line, &mut score);
    }

    // Rule 4: balance of dark and light modules (deviation from 50% in 5% steps).
    let dark = modules.iter().filter(|m| **m).count() as f64;
    let total = (size * size) as f64;
    let percent = dark / total;
    score += 10 * ((percent * 100.0 - 50.0).abs() / 5.0).floor() as u32;
    score
}

fn build_qr(text: &str, forced_mask: Option<u8>) -> Result<QrCode, String> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err("QR text must not be empty".into());
    }
    if bytes.len() > MAX_BYTES {
        return Err(format!("QR text is too long ({} bytes; max {MAX_BYTES})", bytes.len()));
    }
    // Pick the smallest version whose data capacity fits.
    let mut chosen: Option<(u8, usize, usize, usize, usize)> = None;
    for (idx, &(size, data_cw, ecc_per_block, blocks)) in VERSIONS.iter().enumerate() {
        let version = (idx + 1) as u8;
        let needed_bits = 4 + 8 + bytes.len() * 8;
        if needed_bits <= data_cw * 8 {
            chosen = Some((version, size, data_cw, ecc_per_block, blocks));
            break;
        }
    }
    let (version, size, data_cw, ecc_per_block, blocks) =
        chosen.ok_or_else(|| format!("QR text is too long ({} bytes; max {MAX_BYTES})", bytes.len()))?;

    // --- Data bit stream ---
    let mut bits: Vec<bool> = Vec::new();
    push_bits(&mut bits, 0b0100, 4); // byte mode
    push_bits(&mut bits, bytes.len() as u32, 8); // versions 1..=9 use an 8-bit count
    for &b in bytes {
        push_bits(&mut bits, b as u32, 8);
    }
    let capacity_bits = data_cw * 8;
    for _ in 0..4.min(capacity_bits - bits.len()) {
        bits.push(false);
    }
    while bits.len() % 8 != 0 {
        bits.push(false);
    }
    let mut data_bytes: Vec<u8> = Vec::with_capacity(data_cw);
    for chunk in bits.chunks(8) {
        let mut byte = 0u8;
        for (i, bit) in chunk.iter().enumerate() {
            if *bit {
                byte |= 1 << (7 - i);
            }
        }
        data_bytes.push(byte);
    }
    let pad = [0xECu8, 0x11];
    let mut pad_idx = 0;
    while data_bytes.len() < data_cw {
        data_bytes.push(pad[pad_idx % 2]);
        pad_idx += 1;
    }

    // --- Split into blocks, compute EC, interleave ---
    let block_len = data_cw / blocks;
    let mut data_blocks: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    for b in 0..blocks {
        data_blocks.push(data_bytes[b * block_len..(b + 1) * block_len].to_vec());
    }
    let mut ecc_blocks: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    for block in &data_blocks {
        ecc_blocks.push(reed_solomon_remainder(block, ecc_per_block));
    }
    let mut codewords: Vec<u8> = Vec::with_capacity(data_cw + ecc_per_block * blocks);
    for i in 0..block_len {
        for b in 0..blocks {
            codewords.push(data_blocks[b][i]);
        }
    }
    for i in 0..ecc_per_block {
        for b in 0..blocks {
            codewords.push(ecc_blocks[b][i]);
        }
    }

    // --- Function patterns ---
    let mut modules = vec![false; size * size];
    let mut function = vec![false; size * size];
    let set_fn = |modules: &mut Vec<bool>, function: &mut Vec<bool>, x: usize, y: usize, dark: bool| {
        if x < size && y < size {
            modules[y * size + x] = dark;
            function[y * size + x] = true;
        }
    };

    // Finder patterns + separators (9x9 area around each centre, clipped).
    for &(cy, cx) in &[(3usize, 3usize), (3, size - 4), (size - 4, 3)] {
        for dy in -4i32..=4 {
            for dx in -4i32..=4 {
                let y = cy as i32 + dy;
                let x = cx as i32 + dx;
                if y < 0 || x < 0 || y >= size as i32 || x >= size as i32 {
                    continue;
                }
                let dist = dy.abs().max(dx.abs());
                let dark = dist != 2 && dist != 4;
                set_fn(&mut modules, &mut function, x as usize, y as usize, dark);
            }
        }
    }

    // Timing patterns.
    for i in 0..size {
        if !function[6 * size + i] {
            let dark = i % 2 == 0;
            set_fn(&mut modules, &mut function, i, 6, dark);
        }
        if !function[i * size + 6] {
            let dark = i % 2 == 0;
            set_fn(&mut modules, &mut function, 6, i, dark);
        }
    }

    // Alignment patterns.
    let align = ALIGN[(version - 1) as usize];
    for (i, &cy) in align.iter().enumerate() {
        for (j, &cx) in align.iter().enumerate() {
            if (i == 0 && j == 0) || (i == 0 && j == align.len() - 1) || (i == align.len() - 1 && j == 0) {
                continue;
            }
            for dy in -2i32..=2 {
                for dx in -2i32..=2 {
                    let y = (cy as i32 + dy) as usize;
                    let x = (cx as i32 + dx) as usize;
                    let dark = dy.abs().max(dx.abs()) != 1;
                    set_fn(&mut modules, &mut function, x, y, dark);
                }
            }
        }
    }

    // Reserve format information cells (values written per mask).
    let reserve = |function: &mut Vec<bool>, x: usize, y: usize| {
        if x < size && y < size {
            function[y * size + x] = true;
        }
    };
    for i in 0..6 {
        reserve(&mut function, 8, i);
    }
    reserve(&mut function, 8, 7);
    reserve(&mut function, 8, 8);
    reserve(&mut function, 7, 8);
    for i in 9..15 {
        reserve(&mut function, 14 - i, 8);
    }
    for i in 0..8 {
        reserve(&mut function, size - 1 - i, 8);
    }
    for i in 8..15 {
        reserve(&mut function, 8, size - 15 + i);
    }
    // Version information areas for versions >= 7.
    if version >= 7 {
        for i in 0..18 {
            let a = size - 11 + i % 3;
            let b = i / 3;
            reserve(&mut function, a, b);
            reserve(&mut function, b, a);
        }
    }
    // Dark module.
    set_fn(&mut modules, &mut function, 8, size - 8, true);

    // --- Data module placement (zig-zag, two columns at a time, skipping column 6) ---
    let mut bit_index: usize = 0;
    let total_bits = codewords.len() * 8;
    let mut right = size as i32 - 1;
    while right >= 1 {
        if right == 6 {
            right = 5;
        }
        for vert in 0..size {
            for j in 0..2 {
                let x = (right - j) as usize;
                let upward = ((right + 1) & 2) == 0;
                let y = if upward { size - 1 - vert } else { vert };
                if !function[y * size + x] {
                    let bit = if bit_index < total_bits {
                        ((codewords[bit_index >> 3] >> (7 - (bit_index & 7))) & 1) != 0
                    } else {
                        false
                    };
                    modules[y * size + x] = bit;
                    bit_index += 1;
                }
            }
        }
        right -= 2;
    }

    // --- Choose mask (forced or lowest penalty) ---
    let masks: Vec<u8> = match forced_mask {
        Some(m) if m < 8 => vec![m],
        Some(_) => return Err("mask must be 0..=7".into()),
        None => (0..8).collect(),
    };
    let mut best: Option<(u32, u8, Vec<bool>)> = None;
    for mask in masks {
        let mut candidate = modules.clone();
        for y in 0..size {
            for x in 0..size {
                if !function[y * size + x] && mask_condition(mask, x, y) {
                    let idx = y * size + x;
                    candidate[idx] = !candidate[idx];
                }
            }
        }
        // ISO/IEC 18004 7.8.3: evaluate the masked encoding region before the
        // format/version information modules are added.
        let score = penalty_score(&candidate, size);
        if best.as_ref().map_or(true, |(best_score, _, _)| score < *best_score) {
            best = Some((score, mask, candidate));
        }
    }
    let (_, mask, mut final_modules) = best.expect("at least one mask candidate");
    write_format(&mut final_modules, size, mask);
    if version >= 7 {
        write_version(&mut final_modules, size, version);
    }
    Ok(QrCode { version, mask, size, modules: final_modules })
}

/// Encode `text` as a QR Code using the lowest-penalty mask.
pub fn encode_qr(text: &str) -> Result<QrCode, String> {
    build_qr(text, None)
}

/// Encode `text` with a fixed mask pattern `0..=7` (used by tests and tooling).
pub fn encode_qr_with_mask(text: &str, mask: u8) -> Result<QrCode, String> {
    build_qr(text, Some(mask))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_info_matches_bch_and_known_values() {
        // BCH(15,5) generator 0x537, XOR mask 0x5412. For EC level L (01):
        // mask 0 -> 0x77C4, mask 7 -> 0x6976 (well-known format strings).
        assert_eq!(format_bits(0), 0x77C4);
        assert_eq!(format_bits(7), 0x6976);
        for mask in 0..8 {
            let bits = format_bits(mask);
            // Recover the 5 data bits by removing the XOR mask and verify the BCH remainder.
            let unmasked = bits ^ 0x5412;
            let data = (unmasked >> 10) & 0x1F;
            let mut rem = data;
            for _ in 0..10 {
                rem = (rem << 1) ^ ((rem >> 9) * 0x537);
            }
            assert_eq!((data << 10) | rem, unmasked, "mask {mask}");
            assert_eq!(data & 0x18, 0b01 << 3, "ECC level L indicator");
            assert_eq!((data & 0x7) as u8, mask);
        }
    }

    #[test]
    fn gf256_and_reed_solomon_vectors() {
        // GF(256) arithmetic with polynomial 0x11D.
        assert_eq!(gf_mul(0x57, 0x83), 0x31); // GF(256) with QR polynomial 0x11D
        assert_eq!(gf_mul(2, 0x80), 0x1D);
        assert_eq!(gf_mul(0, 123), 0);
        assert_eq!(gf_mul(1, 123), 123);
        // 7 EC codewords for version 1-L "HELLO WORLD" byte-mode-ish data are
        // deterministic; check RS remainder self-consistency: appending the
        // remainder to the message yields zero remainder of the same degree.
        let data = b"OPENSIGHT";
        let rem = reed_solomon_remainder(data, 10);
        assert_eq!(rem.len(), 10);
        assert!(rem.iter().any(|b| *b != 0));
        let mut extended = data.to_vec();
        extended.extend_from_slice(&rem);
        let check = reed_solomon_remainder(&extended, 10);
        assert!(check.iter().all(|b| *b == 0), "RS codeword must be a multiple of the generator");
    }

    #[test]
    fn versions_capacities_and_structure() {
        let cases = [
            ("A", 1u8, 21usize),
            ("OPENSIGHT 00:00:00", 2, 25),
            (&"x".repeat(40)[..], 3, 29),
            (&"y".repeat(60)[..], 4, 33),
            (&"z".repeat(90)[..], 5, 37),
            (&"q".repeat(120)[..], 6, 41),
            (&"w".repeat(150)[..], 7, 45),
            (&"e".repeat(180)[..], 8, 49),
            (&"r".repeat(220)[..], 9, 53),
        ];
        for (text, version, size) in cases {
            let qr = encode_qr(text).unwrap_or_else(|e| panic!("encode failed: {e}"));
            assert_eq!(qr.version, version, "version for len {}", text.len());
            assert_eq!(qr.size, size);
            assert_eq!(qr.modules.len(), size * size);
            assert!(qr.mask < 8);
            // Finder patterns: 7x7 dark border with 3x3 dark core at three corners.
            for &(ox, oy) in &[(0usize, 0usize), (size - 7, 0), (0, size - 7)] {
                for dy in 0..7 {
                    for dx in 0..7 {
                        let on_border = dx == 0 || dy == 0 || dx == 6 || dy == 6;
                        let in_core = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                        let expected = on_border || in_core;
                        assert_eq!(qr.is_dark(ox + dx, oy + dy), expected, "finder at ({ox},{oy}) cell ({dx},{dy})");
                    }
                }
            }
            // Separators are light.
            for i in 0..8 {
                assert!(!qr.is_dark(7, i), "separator column light");
                assert!(!qr.is_dark(i, 7), "separator row light");
                assert!(!qr.is_dark(size - 8, i));
                assert!(!qr.is_dark(i, size - 8));
            }
            // Timing patterns alternate on row 6 / column 6 between finders.
            for i in 8..size - 8 {
                assert_eq!(qr.is_dark(i, 6), i % 2 == 0, "timing row at {i}");
                assert_eq!(qr.is_dark(6, i), i % 2 == 0, "timing column at {i}");
            }
            // Dark module.
            assert!(qr.is_dark(8, size - 8));
            // Format bits encoded around the top-left finder match the chosen mask.
            let bits = format_bits(qr.mask);
            for i in 0..6 {
                assert_eq!(qr.is_dark(8, i), ((bits >> i) & 1) != 0, "format bit {i}");
            }
            assert_eq!(qr.is_dark(8, 7), ((bits >> 6) & 1) != 0);
            assert_eq!(qr.is_dark(8, 8), ((bits >> 7) & 1) != 0);
            assert_eq!(qr.is_dark(7, 8), ((bits >> 8) & 1) != 0);
            for i in 9..15 {
                assert_eq!(qr.is_dark(14 - i, 8), ((bits >> i) & 1) != 0, "format bit {i}");
            }
            // Second copy of the format bits.
            for i in 0..8 {
                assert_eq!(qr.is_dark(size - 1 - i, 8), ((bits >> i) & 1) != 0);
            }
            for i in 8..15 {
                assert_eq!(qr.is_dark(8, size - 15 + i), ((bits >> i) & 1) != 0);
            }
        }
    }

    #[test]
    fn alignment_patterns_and_version_info() {
        // Version 2 has one alignment pattern centred at (18, 18): dark centre,
        // light ring at distance 1, dark outer ring at distance 2.
        let qr2 = encode_qr("HELLO OPENSIGHT 123456").unwrap();
        assert_eq!(qr2.version, 2);
        for dy in -2i32..=2 {
            for dx in -2i32..=2 {
                let expected = dx.abs().max(dy.abs()) != 1;
                assert_eq!(qr2.is_dark((18 + dx) as usize, (18 + dy) as usize), expected);
            }
        }
        // Version 7 carries 18-bit version information in both 6x3 blocks.
        let qr7 = encode_qr(&"v".repeat(150)).unwrap();
        assert_eq!(qr7.version, 7);
        let bits = version_bits(7);
        for i in 0..18 {
            let dark = ((bits >> i) & 1) != 0;
            let a = qr7.size - 11 + i % 3;
            let b = i / 3;
            assert_eq!(qr7.is_dark(a, b), dark, "version info a-block {i}");
            assert_eq!(qr7.is_dark(b, a), dark, "version info b-block {i}");
        }
    }

    #[test]
    fn known_reference_vector_matches_independent_encoder() {
        // Version 2-L, mask 2 matrix for "OPENSIGHT 00:00:00:00" (cross-checked
        // against an independent ISO/IEC 18004 encoder).
        let qr = encode_qr("OPENSIGHT 00:00:00:00").unwrap();
        assert_eq!((qr.version, qr.mask, qr.size), (2, 2, 25));
        let expected = [
            "1111111000101010001111111",
            "1000001010100001001000001",
            "1011101000001001001011101",
            "1011101011101101101011101",
            "1011101001000110001011101",
            "1000001011011101001000001",
            "1111111010101010101111111",
            "0000000001110000000000000",
            "1111101111010100110101010",
            "1001000100101010000000001",
            "1100111010100001001000011",
            "0100100000001001001100001",
            "0101001101101101101101001",
            "1010110010000010010100111",
            "1000011110011001001001111",
            "1011110001110001001010010",
            "1011111100010001111110010",
            "0000000011101100100011001",
            "1111111011000110101010111",
            "1000001000001101100010011",
            "1011101011001011111111011",
            "1011101011000001101001111",
            "1011101011111001110100001",
            "1000001010010010101110001",
            "1111111010110001001101011",
        ];
        for (y, row) in expected.iter().enumerate() {
            let got: String = (0..qr.size).map(|x| if qr.is_dark(x, y) { '1' } else { '0' }).collect();
            assert_eq!(&got, row, "row {y}");
        }
    }

    #[test]
    fn mask_choice_and_validation() {
        let auto = encode_qr("OPENSIGHT 00:00:00:00").unwrap();
        assert!(auto.mask < 8);
        assert_eq!(auto.version, 2);
        // The automatic choice must equal the same version encoded with that fixed mask.
        let fixed = encode_qr_with_mask("OPENSIGHT 00:00:00:00", auto.mask).unwrap();
        assert_eq!(fixed, auto);
        for mask in 0..8 {
            let fixed = encode_qr_with_mask("OPENSIGHT 00:00:00:00", mask).unwrap();
            assert_eq!(fixed.mask, mask);
            // Format bits must encode the forced mask.
            let bits = format_bits(mask);
            assert_eq!(fixed.is_dark(8, 0), (bits & 1) != 0);
        }
        assert_eq!(encode_qr_with_mask("X", 8).unwrap_err(), "mask must be 0..=7");
        assert!(encode_qr("").is_err());
        assert!(encode_qr(&"a".repeat(231)).is_err());
        assert!(encode_qr(&"a".repeat(230)).is_ok());
        // Deterministic output.
        assert_eq!(encode_qr("determinism").unwrap(), encode_qr("determinism").unwrap());
    }
}
