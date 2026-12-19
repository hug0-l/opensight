//! Pure-Rust QR Code (Model 2) encoder — byte mode, ECC levels L/M/Q/H,
//! versions 1–40 (all standard sizes, auto-selected by payload length).
//!
//! Follows ISO/IEC 18004: byte-mode data encoding (8-bit count for versions
//! 1–9, 16-bit count for versions 10–40), optional UTF-8 ECI (assignment 26)
//! header, Reed–Solomon error correction over GF(2^8) with primitive
//! polynomial 0x11D, block splitting/grouping and interleaving for all versions,
//! function patterns (finders, separators, timing, alignment, dark module,
//! format/version information), all eight data masks and the standard penalty
//! score.

/// Error-correction level (format bits: L=01, M=00, Q=11, H=10).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QrEcc {
    L,
    M,
    Q,
    H,
}

impl QrEcc {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "l" | "low" => Some(Self::L),
            "m" | "medium" => Some(Self::M),
            "q" | "quartile" => Some(Self::Q),
            "h" | "high" => Some(Self::H),
            _ => None,
        }
    }
    pub fn as_str(self) -> &'static str {
        match self {
            Self::L => "L",
            Self::M => "M",
            Self::Q => "Q",
            Self::H => "H",
        }
    }
    fn index(self) -> usize {
        match self {
            Self::L => 0,
            Self::M => 1,
            Self::Q => 2,
            Self::H => 3,
        }
    }
    fn format_indicator(self) -> u16 {
        match self {
            Self::L => 0b01,
            Self::M => 0b00,
            Self::Q => 0b11,
            Self::H => 0b10,
        }
    }
}

/// A rendered QR matrix (`size × size`, dark = true).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct QrCode {
    pub version: u8,
    pub ecc: QrEcc,
    pub mask: u8,
    pub size: usize,
    pub modules: Vec<bool>,
    pub eci: bool,
}

impl QrCode {
    pub fn is_dark(&self, x: usize, y: usize) -> bool {
        x < self.size && y < self.size && self.modules[y * self.size + x]
    }
}

/// Error-correction codewords per block, indexed by [ECC][version].
const ECC_CODEWORDS_PER_BLOCK: [[u8; 41]; 4] = [
    // L
    [0, 7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28, 28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // M
    [0, 10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26, 26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28],
    // Q
    [0, 13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30, 28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
    // H
    [0, 17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28, 30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30],
];

/// Number of error-correction blocks, indexed by [ECC][version].
const NUM_ERROR_CORRECTION_BLOCKS: [[u8; 41]; 4] = [
    // L
    [0, 1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8, 8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25],
    // M
    [0, 1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16, 17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49],
    // Q
    [0, 1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20, 23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68],
    // H
    [0, 1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25, 25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81],
];

/// Maximum byte-mode payload (no ECI) for version 40 / ECC L.
pub const MAX_BYTES: usize = 2953;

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

fn format_bits(ecc: QrEcc, mask: u8) -> u16 {
    let data: u16 = (ecc.format_indicator() << 3) | (mask as u16 & 0b111);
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

fn write_format(modules: &mut [bool], size: usize, ecc: QrEcc, mask: u8) {
    let bits = format_bits(ecc, mask);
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
    for y in 0..size.saturating_sub(1) {
        for x in 0..size.saturating_sub(1) {
            let c = get(x, y);
            if get(x + 1, y) == c && get(x, y + 1) == c && get(x + 1, y + 1) == c {
                score += 3;
            }
        }
    }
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
    let dark = modules.iter().filter(|m| **m).count() as f64;
    let total = (size * size) as f64;
    let percent = dark / total;
    score += 10 * ((percent * 100.0 - 50.0).abs() / 5.0).floor() as u32;
    score
}

/// Total codewords (data + ECC) and remainder bits for a version.
fn raw_data_modules(version: u8) -> usize {
    let ver = version as usize;
    let mut result = (16 * ver + 128) * ver + 64;
    if ver >= 2 {
        let numalign = ver / 7 + 2;
        result -= (25 * numalign - 10) * numalign - 55;
        if ver >= 7 {
            result -= 36;
        }
    }
    result
}

fn total_codewords(version: u8) -> usize {
    raw_data_modules(version) / 8
}

fn ecc_per_block(ecc: QrEcc, version: u8) -> usize {
    ECC_CODEWORDS_PER_BLOCK[ecc.index()][version as usize] as usize
}

fn num_blocks(ecc: QrEcc, version: u8) -> usize {
    NUM_ERROR_CORRECTION_BLOCKS[ecc.index()][version as usize] as usize
}

fn data_codewords(ecc: QrEcc, version: u8) -> usize {
    total_codewords(version) - ecc_per_block(ecc, version) * num_blocks(ecc, version)
}

/// Alignment pattern centre coordinates for a version (empty for v1).
fn alignment_positions(version: u8) -> Vec<usize> {
    if version == 1 {
        return Vec::new();
    }
    let size = version as usize * 4 + 17;
    let numalign = version as usize / 7 + 2;
    let step = if version == 32 {
        26
    } else {
        ((version as usize * 4 + numalign * 2 + 1) / (numalign * 2 - 2)) * 2
    };
    let mut result = Vec::with_capacity(numalign);
    let mut pos = size - 7;
    for _ in 0..numalign - 1 {
        result.push(pos);
        pos = pos.saturating_sub(step);
    }
    result.push(6);
    result.reverse();
    result
}

/// Maximum byte-mode payload length (bytes) for an ECC level / version.
pub fn max_payload_bytes(ecc: QrEcc, version: u8) -> usize {
    if !(1..=40).contains(&version) {
        return 0;
    }
    let data_bits = data_codewords(ecc, version) * 8;
    let count_bits = if version <= 9 { 8 } else { 16 };
    let overhead = 4 + count_bits;
    if data_bits < overhead {
        0
    } else {
        (data_bits - overhead) / 8
    }
}

/// Decode payload bytes from the ECI (UTF-8) rule: ASCII payloads stay plain
/// (compatibility with earlier releases), non-ASCII payloads use UTF-8 ECI 26.
pub fn auto_eci(text: &str) -> bool {
    !text.is_ascii()
}

fn build_qr(
    text: &str,
    ecc: QrEcc,
    forced_mask: Option<u8>,
    forced_version: Option<u8>,
    include_eci: bool,
) -> Result<QrCode, String> {
    let bytes = text.as_bytes();
    if bytes.is_empty() {
        return Err("QR text must not be empty".into());
    }
    let eci_header_bits = if include_eci { 4 + 8 } else { 0 };
    let version = match forced_version {
        Some(v) if (1..=40).contains(&v) => {
            let needed_bits = eci_header_bits + 4 + (if v <= 9 { 8 } else { 16 }) + bytes.len() * 8;
            if needed_bits > data_codewords(ecc, v) * 8 {
                return Err(format!(
                    "QR text ({} bytes) does not fit version {v} at ECC {}",
                    bytes.len(),
                    ecc.as_str()
                ));
            }
            v
        }
        Some(v) => return Err(format!("QR version must be 1..=40 (got {v})")),
        None => {
            let mut chosen = None;
            for v in 1..=40u8 {
                let count_bits = if v <= 9 { 8 } else { 16 };
                let needed_bits = eci_header_bits + 4 + count_bits + bytes.len() * 8;
                if needed_bits <= data_codewords(ecc, v) * 8 {
                    chosen = Some(v);
                    break;
                }
            }
            chosen.ok_or_else(|| {
                format!(
                    "QR text is too long ({} bytes; max {} for ECC {})",
                    bytes.len(),
                    max_payload_bytes(ecc, 40),
                    ecc.as_str()
                )
            })?
        }
    };
    let size = version as usize * 4 + 17;
    let data_cw = data_codewords(ecc, version);
    let blocks = num_blocks(ecc, version);
    let ecc_len = ecc_per_block(ecc, version);
    let total_cw = total_codewords(version);

    // --- Data bit stream ---
    let mut bits: Vec<bool> = Vec::new();
    if include_eci {
        push_bits(&mut bits, 0b0111, 4); // ECI mode indicator
        push_bits(&mut bits, 26, 8); // ECI assignment 26 = UTF-8
    }
    push_bits(&mut bits, 0b0100, 4); // byte mode
    push_bits(&mut bits, bytes.len() as u32, if version <= 9 { 8 } else { 16 });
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

    // --- Split into short/long blocks, compute ECC, interleave ---
    let block_len = total_cw / blocks; // total codewords per block (floor)
    let num_short = blocks - (total_cw % blocks);
    let short_data_len = block_len - ecc_len;
    let long_data_len = short_data_len + 1;
    let mut data_blocks: Vec<Vec<u8>> = Vec::with_capacity(blocks);
    let mut offset = 0usize;
    for b in 0..blocks {
        let len = if b < num_short { short_data_len } else { long_data_len };
        data_blocks.push(data_bytes[offset..offset + len].to_vec());
        offset += len;
    }
    let ecc_blocks: Vec<Vec<u8>> = data_blocks
        .iter()
        .map(|block| reed_solomon_remainder(block, ecc_len))
        .collect();
    let mut codewords: Vec<u8> = Vec::with_capacity(data_cw + ecc_len * blocks);
    let max_data_len = long_data_len;
    for i in 0..max_data_len {
        for block in &data_blocks {
            if i < block.len() {
                codewords.push(block[i]);
            }
        }
    }
    for i in 0..ecc_len {
        for block in &ecc_blocks {
            codewords.push(block[i]);
        }
    }
    debug_assert_eq!(codewords.len(), total_cw);

    // --- Function patterns ---
    let mut modules = vec![false; size * size];
    let mut function = vec![false; size * size];
    let set_fn = |modules: &mut Vec<bool>, function: &mut Vec<bool>, x: usize, y: usize, dark: bool| {
        if x < size && y < size {
            modules[y * size + x] = dark;
            function[y * size + x] = true;
        }
    };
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
    let align = alignment_positions(version);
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
    if version >= 7 {
        for i in 0..18 {
            let a = size - 11 + i % 3;
            let b = i / 3;
            reserve(&mut function, a, b);
            reserve(&mut function, b, a);
        }
    }
    set_fn(&mut modules, &mut function, 8, size - 8, true);

    // --- Data module placement ---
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

    // --- Choose mask (forced or lowest penalty); format/version written after scoring ---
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
        let score = penalty_score(&candidate, size);
        if best.as_ref().map_or(true, |(best_score, _, _)| score < *best_score) {
            best = Some((score, mask, candidate));
        }
    }
    let (_, mask, mut final_modules) = best.expect("at least one mask candidate");
    write_format(&mut final_modules, size, ecc, mask);
    if version >= 7 {
        write_version(&mut final_modules, size, version);
    }
    Ok(QrCode { version, ecc, mask, size, modules: final_modules, eci: include_eci })
}

/// Encode `text` as a QR Code with ECC level L and the lowest-penalty mask.
/// ASCII payloads stay plain byte mode; non-ASCII payloads carry UTF-8 ECI 26.
pub fn encode_qr(text: &str) -> Result<QrCode, String> {
    build_qr(text, QrEcc::L, None, None, auto_eci(text))
}

/// Encode with explicit ECC level, optional forced mask and optional forced
/// version; `eci`: `None` = automatic (non-ASCII UTF-8), `Some(true)` = always
/// include UTF-8 ECI 26, `Some(false)` = never include ECI.
pub fn encode_qr_options(
    text: &str,
    ecc: QrEcc,
    mask: Option<u8>,
    version: Option<u8>,
    eci: Option<bool>,
) -> Result<QrCode, String> {
    let include_eci = eci.unwrap_or_else(|| auto_eci(text));
    build_qr(text, ecc, mask, version, include_eci)
}

/// Encode `text` with a fixed mask pattern `0..=7` at ECC level L.
pub fn encode_qr_with_mask(text: &str, mask: u8) -> Result<QrCode, String> {
    encode_qr_options(text, QrEcc::L, Some(mask), None, None)
}

/// Encode `text` at a specific ECC level (ASCII compatibility: no ECI unless needed).
pub fn encode_qr_ecc(text: &str, ecc: QrEcc) -> Result<QrCode, String> {
    encode_qr_options(text, ecc, None, None, None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn format_info_matches_bch_and_known_values() {
        assert_eq!(format_bits(QrEcc::L, 0), 0x77C4);
        assert_eq!(format_bits(QrEcc::L, 7), 0x6976);
        // ECC level bits after removing the 0x5412 format XOR mask: M=00, Q=11, H=10.
        let header = |ecc: QrEcc| ((format_bits(ecc, 0) ^ 0x5412) >> 10) >> 3;
        assert_eq!(header(QrEcc::M), 0b00);
        assert_eq!(header(QrEcc::Q), 0b11);
        assert_eq!(header(QrEcc::H), 0b10);
        assert_eq!(header(QrEcc::L), 0b01);
        for ecc in [QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H] {
            for mask in 0..8u8 {
                let bits = format_bits(ecc, mask);
                let unmasked = bits ^ 0x5412;
                let data = (unmasked >> 10) & 0x1F;
                let mut rem = data;
                for _ in 0..10 {
                    rem = (rem << 1) ^ ((rem >> 9) * 0x537);
                }
                assert_eq!((data << 10) | rem, unmasked);
                assert_eq!(data >> 3, ecc.format_indicator());
                assert_eq!((data & 0x7) as u8, mask);
            }
        }
    }

    #[test]
    fn gf256_and_reed_solomon_vectors() {
        assert_eq!(gf_mul(0x57, 0x83), 0x31); // GF(256) with QR polynomial 0x11D
        assert_eq!(gf_mul(2, 0x80), 0x1D);
        assert_eq!(gf_mul(0, 123), 0);
        assert_eq!(gf_mul(1, 123), 123);
        let data = b"OPENSIGHT";
        let rem = reed_solomon_remainder(data, 10);
        assert_eq!(rem.len(), 10);
        assert!(rem.iter().any(|b| *b != 0));
        let mut extended = data.to_vec();
        extended.extend_from_slice(&rem);
        assert!(reed_solomon_remainder(&extended, 10).iter().all(|b| *b == 0));
    }

    #[test]
    fn version_tables_match_standard_sizes_and_capacities() {
        assert_eq!(raw_data_modules(1), 208);
        assert_eq!(total_codewords(1), 26);
        assert_eq!(total_codewords(40), 3706);
        assert_eq!(data_codewords(QrEcc::L, 1), 19);
        assert_eq!(data_codewords(QrEcc::L, 9), 232);
        assert_eq!(data_codewords(QrEcc::L, 10), 274);
        assert_eq!(data_codewords(QrEcc::L, 40), 2956);
        assert_eq!(data_codewords(QrEcc::M, 40), 2334);
        assert_eq!(data_codewords(QrEcc::Q, 40), 1666);
        assert_eq!(data_codewords(QrEcc::H, 40), 1276);
        assert_eq!(max_payload_bytes(QrEcc::L, 1), 17);
        assert_eq!(max_payload_bytes(QrEcc::L, 2), 32);
        assert_eq!(max_payload_bytes(QrEcc::L, 9), 230);
        assert_eq!(max_payload_bytes(QrEcc::L, 10), 271);
        assert_eq!(max_payload_bytes(QrEcc::L, 40), 2953);
        assert_eq!(max_payload_bytes(QrEcc::M, 40), 2331);
        assert_eq!(max_payload_bytes(QrEcc::Q, 40), 1663);
        assert_eq!(max_payload_bytes(QrEcc::H, 40), 1273);
        // Alignment centres from the standard table.
        assert_eq!(alignment_positions(1), Vec::<usize>::new());
        assert_eq!(alignment_positions(2), vec![6, 18]);
        assert_eq!(alignment_positions(7), vec![6, 22, 38]);
        assert_eq!(alignment_positions(32), vec![6, 34, 60, 86, 112, 138]);
        assert_eq!(alignment_positions(40), vec![6, 30, 58, 86, 114, 142, 170]);
        // Multi-group block structure: version 5-Q has 2 short + 2 long blocks.
        assert_eq!(total_codewords(5), 134);
        assert_eq!(num_blocks(QrEcc::Q, 5), 4);
        assert_eq!(ecc_per_block(QrEcc::Q, 5), 18);
        assert_eq!(data_codewords(QrEcc::Q, 5), 62);
    }

    #[test]
    fn versions_spans_all_40_with_structure() {
        // Forced versions 1..=40 at every ECC level: valid matrix geometry,
        // finder patterns, timing, dark module, format and version info.
        for ecc in [QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H] {
            for version in 1..=40u8 {
                let text = format!("v{version}-{}", ecc.as_str());
                let qr = encode_qr_options(&text, ecc, Some(0), Some(version), Some(false))
                    .unwrap_or_else(|e| panic!("v{version} {}: {e}", ecc.as_str()));
                let size = version as usize * 4 + 17;
                assert_eq!(qr.size, size);
                assert_eq!((qr.version, qr.ecc, qr.mask), (version, ecc, 0));
                assert_eq!(qr.modules.len(), size * size);
                for &(ox, oy) in &[(0usize, 0usize), (size - 7, 0), (0, size - 7)] {
                    for dy in 0..7 {
                        for dx in 0..7 {
                            let border = dx == 0 || dy == 0 || dx == 6 || dy == 6;
                            let core = (2..=4).contains(&dx) && (2..=4).contains(&dy);
                            assert_eq!(qr.is_dark(ox + dx, oy + dy), border || core, "v{version} finder");
                        }
                    }
                }
                for i in 8..size - 8 {
                    assert_eq!(qr.is_dark(i, 6), i % 2 == 0, "v{version} timing row");
                    assert_eq!(qr.is_dark(6, i), i % 2 == 0, "v{version} timing col");
                }
                assert!(qr.is_dark(8, size - 8), "v{version} dark module");
                if version >= 7 {
                    let bits = version_bits(version);
                    for i in 0..18 {
                        let dark = ((bits >> i) & 1) != 0;
                        let a = size - 11 + i % 3;
                        let b = i / 3;
                        assert_eq!(qr.is_dark(a, b), dark, "v{version} version info");
                        assert_eq!(qr.is_dark(b, a), dark, "v{version} version info mirrored");
                    }
                }
                // Alignment pattern at each non-finder centre.
                let align = alignment_positions(version);
                for (i, &cy) in align.iter().enumerate() {
                    for (j, &cx) in align.iter().enumerate() {
                        if (i == 0 && j == 0) || (i == 0 && j == align.len() - 1) || (i == align.len() - 1 && j == 0) {
                            continue;
                        }
                        for dy in -2i32..=2 {
                            for dx in -2i32..=2 {
                                let expected = dx.abs().max(dy.abs()) != 1;
                                assert_eq!(qr.is_dark((cx as i32 + dx) as usize, (cy as i32 + dy) as usize), expected);
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn payload_length_selects_expected_versions_and_rejects_overflow() {
        // ECC L capacity boundaries.
        for (len, version) in [
            (1usize, 1u8), (17, 1), (18, 2), (32, 2), (53, 3), (78, 4), (106, 5),
            (134, 6), (154, 7), (192, 8), (230, 9), (271, 10), (2953, 40),
        ] {
            let text = "a".repeat(len);
            let qr = encode_qr(&text).unwrap_or_else(|e| panic!("len {len}: {e}"));
            assert_eq!(qr.version, version, "ECC L payload length {len}");
            assert_eq!(qr.eci, false, "ASCII payload must not carry ECI");
        }
        // At tighter ECC levels the same payload needs a larger version.
        let text = "a".repeat(230);
        let versions: Vec<u8> = [QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H]
            .iter()
            .map(|ecc| encode_qr_ecc(&text, *ecc).unwrap().version)
            .collect();
        assert_eq!(versions[0], 9);
        assert!(versions[1] > 9 && versions[2] > versions[1] && versions[3] > versions[2], "{versions:?}");
        // Overflow at every ECC level.
        for ecc in [QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H] {
            let max = max_payload_bytes(ecc, 40);
            assert!(encode_qr_ecc(&"a".repeat(max), ecc).is_ok());
            let err = encode_qr_ecc(&"a".repeat(max + 1), ecc).unwrap_err();
            assert!(err.contains("too long"), "{err}");
        }
        assert!(encode_qr("").is_err());
        assert!(encode_qr_options("X", QrEcc::L, Some(8), None, None).is_err());
        assert!(encode_qr_options("X", QrEcc::L, None, Some(41), None).is_err());
        assert!(encode_qr_options(&"a".repeat(60), QrEcc::L, None, Some(1), None).is_err());
        // Version 10+ uses a 16-bit character count indicator: 272 bytes needs v11 at L.
        assert_eq!(encode_qr(&"b".repeat(272)).unwrap().version, 11);
    }

    #[test]
    fn utf8_eci_mode_roundtrips_and_marks_header() {
        let text = "OpénSight 世界";
        let qr = encode_qr(text).unwrap();
        assert!(qr.eci, "non-ASCII text uses UTF-8 ECI 26");
        assert_eq!(decode_payload(&qr).unwrap().0, text.as_bytes());
        // Explicit ECI even for ASCII, and explicit suppression.
        let forced = encode_qr_options("ASCII", QrEcc::M, Some(1), None, Some(true)).unwrap();
        assert!(forced.eci);
        assert_eq!(decode_payload(&forced).unwrap().0, b"ASCII");
        let plain = encode_qr_options("ASCII", QrEcc::M, Some(1), None, Some(false)).unwrap();
        assert!(!plain.eci);
        assert_eq!(decode_payload(&plain).unwrap().0, b"ASCII");
        // Non-ASCII without ECI still encodes the same UTF-8 bytes.
        let no_eci = encode_qr_options(text, QrEcc::Q, Some(3), None, Some(false)).unwrap();
        assert!(!no_eci.eci);
        assert_eq!(decode_payload(&no_eci).unwrap().0, text.as_bytes());
    }

    /// Test-side QR decoder: reads format info, unmasks, traverses data modules,
    /// deinterleaves blocks, verifies Reed–Solomon syndromes, and parses the
    /// byte-mode / ECI payload.
    fn decode_payload(qr: &QrCode) -> Result<(Vec<u8>, Option<u8>), String> {
        let size = qr.size;
        let version = qr.version;
        let ecc = qr.ecc;
        // Read format bits from the first copy.
        let mut fmt: u16 = 0;
        let coords: [(usize, usize); 15] = [
            (8, 0), (8, 1), (8, 2), (8, 3), (8, 4), (8, 5), (8, 7), (8, 8), (7, 8),
            (5, 8), (4, 8), (3, 8), (2, 8), (1, 8), (0, 8),
        ];
        for (i, (x, y)) in coords.iter().enumerate() {
            if qr.is_dark(*x, *y) {
                fmt |= 1 << i;
            }
        }
        let unmasked = fmt ^ 0x5412;
        let data5 = (unmasked >> 10) & 0x1F;
        let mask = (data5 & 0x7) as u8;
        let ecc_bits = data5 >> 3;
        let expect_ecc = match ecc {
            QrEcc::L => 0b01,
            QrEcc::M => 0b00,
            QrEcc::Q => 0b11,
            QrEcc::H => 0b10,
        };
        if ecc_bits != expect_ecc {
            return Err(format!("format ECC bits {ecc_bits:#b} != {expect_ecc:#b}"));
        }
        // Build a function-module map using the standard rules.
        let mut function = vec![false; size * size];
        let mut mark = |x: usize, y: usize| {
            if x < size && y < size {
                function[y * size + x] = true;
            }
        };
        for &(ox, oy) in &[(0usize, 0usize), (size - 8, 0), (0, size - 8)] {
            for dy in 0..8 {
                for dx in 0..8 {
                    mark(ox + dx, oy + dy);
                }
            }
        }
        for i in 0..size {
            mark(i, 6);
            mark(6, i);
        }
        let align = alignment_positions(version);
        for (i, &cy) in align.iter().enumerate() {
            for (j, &cx) in align.iter().enumerate() {
                if (i == 0 && j == 0) || (i == 0 && j == align.len() - 1) || (i == align.len() - 1 && j == 0) {
                    continue;
                }
                for dy in -2i32..=2 {
                    for dx in -2i32..=2 {
                        mark((cx as i32 + dx) as usize, (cy as i32 + dy) as usize);
                    }
                }
            }
        }
        // Format information + dark module.
        for i in 0..9 {
            mark(8, i);
            mark(i, 8);
        }
        for i in 0..8 {
            mark(size - 1 - i, 8);
            mark(8, size - 1 - i);
        }
        if version >= 7 {
            for i in 0..18 {
                let a = size - 11 + i % 3;
                let b = i / 3;
                mark(a, b);
                mark(b, a);
            }
        }
        // Extract masked data bits in zig-zag order.
        let mut raw_bits: Vec<bool> = Vec::new();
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
                        let mut bit = qr.is_dark(x, y);
                        if mask_condition(mask, x, y) {
                            bit = !bit;
                        }
                        raw_bits.push(bit);
                    }
                }
            }
            right -= 2;
        }
        let total_cw = total_codewords(version);
        let mut codewords = Vec::with_capacity(total_cw);
        for i in 0..total_cw {
            let mut byte = 0u8;
            for b in 0..8 {
                if raw_bits.get(i * 8 + b).copied().unwrap_or(false) {
                    byte |= 1 << (7 - b);
                }
            }
            codewords.push(byte);
        }
        let blocks = num_blocks(ecc, version);
        let ecc_len = ecc_per_block(ecc, version);
        let block_len = total_cw / blocks;
        let num_short = blocks - (total_cw % blocks);
        let short_data = block_len - ecc_len;
        let long_data = short_data + 1;
        let mut data_blocks: Vec<Vec<u8>> = vec![Vec::new(); blocks];
        let mut idx = 0usize;
        for i in 0..long_data {
            for (b, block) in data_blocks.iter_mut().enumerate() {
                let len = if b < num_short { short_data } else { long_data };
                if i < len {
                    block.push(codewords[idx]);
                    idx += 1;
                }
            }
        }
        let mut ecc_blocks: Vec<Vec<u8>> = vec![Vec::new(); blocks];
        for _ in 0..ecc_len {
            for block in ecc_blocks.iter_mut() {
                block.push(codewords[idx]);
                idx += 1;
            }
        }
        // Verify RS syndromes (the appended remainder must yield zero remainder).
        for (b, block) in data_blocks.iter().enumerate() {
            let mut full = block.clone();
            full.extend_from_slice(&ecc_blocks[b]);
            let check = reed_solomon_remainder(&full, ecc_len);
            if check.iter().any(|x| *x != 0) {
                return Err(format!("RS check failed for block {b}"));
            }
        }
        let mut data: Vec<u8> = data_blocks.into_iter().flatten().collect();
        // Bit reader.
        let mut pos_bits: usize = 0;
        let read = |n: usize, data: &[u8], pos: &mut usize| -> Result<u32, String> {
            let mut v = 0u32;
            for _ in 0..n {
                let byte_idx = *pos / 8;
                if byte_idx >= data.len() {
                    return Err("truncated bitstream".into());
                }
                let bit = (data[byte_idx] >> (7 - (*pos % 8))) & 1;
                v = (v << 1) | bit as u32;
                *pos += 1;
            }
            Ok(v)
        };
        let mut eci = None;
        let mut mode = read(4, &data, &mut pos_bits)?;
        if mode == 0b0111 {
            let assign = read(8, &data, &mut pos_bits)?;
            if assign != 26 {
                return Err(format!("unexpected ECI assignment {assign}"));
            }
            eci = Some(26);
            mode = read(4, &data, &mut pos_bits)?;
        }
        if mode != 0b0100 {
            return Err(format!("expected byte mode, got {mode:#06b}"));
        }
        let count_bits = if version <= 9 { 8 } else { 16 };
        let len = read(count_bits, &data, &mut pos_bits)? as usize;
        let mut payload = Vec::with_capacity(len);
        for _ in 0..len {
            payload.push(read(8, &data, &mut pos_bits)? as u8);
        }
        let _ = &mut data;
        Ok((payload, eci.map(|_| 26)))
    }

    #[test]
    fn independent_decoder_roundtrips_all_versions_and_ecc_levels() {
        let cases: [(QrEcc, u8, &str); 10] = [
            (QrEcc::L, 1, "A"),
            (QrEcc::M, 1, "HELLO"),
            (QrEcc::Q, 2, "Quartile test 123"),
            (QrEcc::H, 4, "High\nredundancy"),
            (QrEcc::L, 7, "version seven block interleave"),
            (QrEcc::M, 10, "0123456789 version ten sixteen bit count"),
            (QrEcc::Q, 20, "Q level version 20 payload"),
            (QrEcc::H, 27, "H level version 27 payload"),
            (QrEcc::L, 40, "version 40 max block groups"),
            (QrEcc::M, 40, "v40 m level payload 1234567890"),
        ];
        for (ecc, version, text) in cases {
            let qr = encode_qr_options(text, ecc, None, Some(version), None).unwrap();
            let (payload, eci) = decode_payload(&qr).unwrap_or_else(|e| panic!("decode v{version} {}: {e}", ecc.as_str()));
            assert_eq!(String::from_utf8(payload).unwrap(), text, "v{version} {}", ecc.as_str());
            assert_eq!(eci, None);
        }
        // UTF-8 ECI round-trip on a larger version.
        let text = "OpenSight café 日本語 QR";
        let qr = encode_qr_options(text, QrEcc::Q, Some(5), Some(12), Some(true)).unwrap();
        let (payload, eci) = decode_payload(&qr).unwrap();
        assert_eq!(String::from_utf8(payload).unwrap(), text);
        assert_eq!(eci, Some(26));
    }

    fn matrix_fnv(qr: &QrCode) -> u64 {
        let mut h: u64 = 0xcbf29ce484222325;
        for y in 0..qr.size {
            for x in 0..qr.size {
                h ^= if qr.is_dark(x, y) { b'1' as u64 } else { b'0' as u64 };
                h = h.wrapping_mul(0x100000001b3);
            }
        }
        h
    }

    #[test]
    fn reference_hashes_cover_all_ecc_levels_versions_and_eci() {
        // FNV-1a 64 of the matrix rows, cross-checked against an independent
        // ISO/IEC 18004 encoder for forced versions/masks and auto selection.
        let forced: [(QrEcc, u8, u8, &str, usize, u64); 10] = [
            (QrEcc::L, 1, 2, "x", 21, 14746440896940038455),
            (QrEcc::L, 10, 2, "x", 57, 7127358023324583173),
            (QrEcc::L, 40, 5, "Ref-L-v40", 177, 5952494959233638951),
            (QrEcc::M, 1, 2, "x", 21, 14727175110459261933),
            (QrEcc::M, 10, 5, "Ref-M-v10", 57, 5405062708503424177),
            (QrEcc::M, 20, 2, "x", 97, 12578214268786678569),
            (QrEcc::Q, 1, 2, "x", 21, 80815214096465923),
            (QrEcc::Q, 27, 2, "x", 125, 6647843517817683239),
            (QrEcc::H, 1, 2, "x", 21, 3024031393078789161),
            (QrEcc::H, 40, 2, "x", 177, 11563201860450676575),
        ];
        for (ecc, version, mask, text, size, hash) in forced {
            let qr = encode_qr_options(text, ecc, Some(mask), Some(version), Some(false)).unwrap();
            assert_eq!((qr.size, qr.mask), (size, mask), "v{version} {}", ecc.as_str());
            assert_eq!(matrix_fnv(&qr), hash, "reference hash v{version} {}", ecc.as_str());
            assert_eq!(decode_payload(&qr).unwrap().0, text.as_bytes());
        }
        let auto: [(QrEcc, &str, u8, u8, usize, u64, bool); 7] = [
            (QrEcc::L, "OPENSIGHT 00:00:00:00", 2, 2, 25, 5624686077567627947, false),
            (QrEcc::M, "Hello, World! 1234567890", 2, 2, 25, 15792822063120026433, false),
            (QrEcc::Q, "https://example.invalid/path?x=1&y=2", 4, 2, 33, 15556053790502718956, false),
            (QrEcc::H, "High ECC payload with some length 0123456789", 5, 2, 37, 7766892331744541783, false),
            (QrEcc::L, "OpénSight 世界 UTF-8 ECI test", 3, 7, 29, 5082650026725211945, true),
            (QrEcc::Q, "café 日本", 2, 1, 25, 10785486366299982915, true),
            (QrEcc::L, "ASCII comp", 1, 2, 21, 2511083065191622795, false),
        ];
        for (ecc, text, version, mask, size, hash, eci) in auto {
            let qr = encode_qr_ecc(text, ecc).unwrap();
            assert_eq!(
                (qr.version, qr.mask, qr.size, qr.eci),
                (version, mask, size, eci),
                "auto {text:?} {}",
                ecc.as_str()
            );
            assert_eq!(matrix_fnv(&qr), hash, "auto reference hash {text:?}");
            assert_eq!(String::from_utf8(decode_payload(&qr).unwrap().0).unwrap(), text);
        }
    }

    #[test]
    fn known_reference_vector_matches_independent_encoder() {
        // Version 2-L, mask 2 matrix for "OPENSIGHT 00:00:00:00" (cross-checked
        // against an independent ISO/IEC 18004 encoder).
        let qr = encode_qr("OPENSIGHT 00:00:00:00").unwrap();
        assert_eq!((qr.version, qr.mask, qr.size, qr.ecc), (2, 2, 25, QrEcc::L));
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
        let qr8 = encode_qr_options("A", QrEcc::H, Some(3), None, None).unwrap();
        assert_eq!((qr8.version, qr8.ecc, qr8.mask), (1, QrEcc::H, 3));
    }

    #[test]
    fn mask_choice_and_validation() {
        let auto = encode_qr("OPENSIGHT 00:00:00:00").unwrap();
        assert!(auto.mask < 8);
        assert_eq!(auto.version, 2);
        let fixed = encode_qr_with_mask("OPENSIGHT 00:00:00:00", auto.mask).unwrap();
        assert_eq!(fixed, auto);
        for ecc in [QrEcc::L, QrEcc::M, QrEcc::Q, QrEcc::H] {
            for mask in 0..8 {
                let fixed = encode_qr_options("MASK TEST", ecc, Some(mask), None, Some(false)).unwrap();
                assert_eq!(fixed.mask, mask);
                let bits = format_bits(ecc, mask);
                assert_eq!(fixed.is_dark(8, 0), (bits & 1) != 0);
                assert_eq!(decode_payload(&fixed).unwrap().0, b"MASK TEST");
            }
        }
        assert_eq!(encode_qr_with_mask("X", 8).unwrap_err(), "mask must be 0..=7");
        assert!(encode_qr("").is_err());
        assert_eq!(encode_qr("determinism").unwrap(), encode_qr("determinism").unwrap());
    }
}
