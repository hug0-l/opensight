//! CPU tone-map path mirroring the recovered fixed-function pipeline:
//!
//! * `ToneMapOptions { max_display_luminance: f32, hlg_gamma: f32 }` (8 bytes, this
//!   field order).
//! * A 65,536-entry lookup table keyed by raw binary16 bits. PQ inputs go through
//!   the PQ EOTF followed by a Reinhard-style shoulder against `max_display_luminance`;
//!   HLG inputs go through the HLG EOTF then `pow(x, 1 / hlg_gamma)`; SDR inputs use
//!   the decoded half value directly. Non-finite entries become `0.0`.
//! * The table is cached per `(transfer, max_display_luminance bits, hlg_gamma bits)`.
//! * A 4,096-entry display gamma table `trunc(pow(i / 4095, 0.454545438) * 255 + 0.5)`.
//! * A row converter reading 4 x `u16` half-float values per pixel (3 used) and
//!   writing BGRA8 with opaque alpha, with a BT.2020 -> BT.709 3x3 matrix option.
//!
//! The exact mapping inside the PQ/HLG branches is documented as derived: the
//! study recovered the table keying, the gamma formula and the row signature, not
//! constant defaults or the `flag5 == 9` special case.

use std::collections::HashMap;
use std::sync::Mutex;

pub const GAMMA_LUT_SIZE: usize = 4096;
pub const TONE_LUT_SIZE: usize = 65_536;
pub const GAMMA_EXPONENT: f32 = 0.454545438;

pub const PQ_M1: f32 = 2610.0 / 16384.0;
pub const PQ_M2: f32 = 2523.0 / 4096.0 * 128.0;
pub const PQ_C1: f32 = 3424.0 / 4096.0;
pub const PQ_C2: f32 = 2413.0 / 4096.0 * 32.0;
pub const PQ_C3: f32 = 2392.0 / 4096.0 * 32.0;
pub const HLG_A: f32 = 0.17883277;
pub const HLG_B: f32 = 0.28466892;
pub const HLG_C: f32 = 0.55991073;

/// BT.2020 -> BT.709 matrix (same coefficients as the GPU tone-map shader).
pub const BT2020_TO_BT709: [[f32; 3]; 3] = [
    [1.6605, -0.5876, -0.0728],
    [-0.1246, 1.1329, -0.0083],
    [-0.0182, -0.1006, 1.1187],
];

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneMapOptions {
    pub max_display_luminance: f32,
    pub hlg_gamma: f32,
}

impl Default for ToneMapOptions {
    fn default() -> Self {
        Self {
            max_display_luminance: 1000.0,
            hlg_gamma: 1.2,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum TransferFn {
    /// SDR (code 0 in our own mapping).
    Sdr = 0,
    /// PQ / SMPTE ST 2084.
    Pq = 1,
    /// HLG / ARIB STD-B67.
    Hlg = 2,
}

impl TransferFn {
    pub fn from_u8(v: u8) -> Option<Self> {
        match v {
            0 => Some(Self::Sdr),
            1 => Some(Self::Pq),
            2 => Some(Self::Hlg),
            _ => None,
        }
    }
}

/// Decode an IEEE 754 binary16 value (manual, no dependency).
pub fn half_to_f32(bits: u16) -> f32 {
    let sign = ((bits >> 15) & 1) as u32;
    let exp = ((bits >> 10) & 0x1f) as u32;
    let frac = (bits & 0x03ff) as u32;
    let out = if exp == 0 {
        if frac == 0 {
            sign << 31
        } else {
            // subnormal: frac * 2^-24
            let mut m = frac;
            let mut e: i32 = -14;
            while m & 0x0400 == 0 {
                m <<= 1;
                e -= 1;
            }
            m &= 0x03ff;
            ((sign << 31) | (((e + 127) as u32) << 23) | (m << 13)) as u32
        }
    } else if exp == 0x1f {
        ((sign << 31) | 0x7f80_0000 | (frac << 13)) as u32
    } else {
        ((sign << 31) | ((exp + 112) << 23) | (frac << 13)) as u32
    };
    f32::from_bits(out)
}

fn pq_eotf_f32(v: f32) -> f32 {
    if !v.is_finite() || v <= 0.0 {
        return 0.0;
    }
    let p = v.clamp(0.0, 1.0).powf(1.0 / PQ_M2);
    let num = (p - PQ_C1).max(0.0);
    let den = PQ_C2 - PQ_C3 * p;
    if den <= 0.0 {
        return 0.0;
    }
    (num / den).powf(1.0 / PQ_M1).max(0.0)
}

fn hlg_eotf_f32(v: f32) -> f32 {
    if !v.is_finite() {
        return 0.0;
    }
    if v <= 0.0 {
        0.0
    } else if v <= 0.5 {
        (v * v) / 3.0
    } else {
        let t = ((v - HLG_C) / HLG_A).exp() + HLG_B;
        t / 12.0
    }
}

/// Evaluate one table entry for the recovered transfer function.
pub fn evaluate_entry(bits: u16, transfer: TransferFn, opts: ToneMapOptions) -> f32 {
    let h = half_to_f32(bits);
    if !h.is_finite() {
        return 0.0;
    }
    match transfer {
        TransferFn::Sdr => h,
        TransferFn::Pq => {
            let nits = pq_eotf_f32(h);
            if nits <= 0.0 {
                0.0
            } else {
                let peak = opts.max_display_luminance.max(1.0);
                // Reinhard shoulder against the configured display luminance.
                (nits / (1.0 + nits / peak)) / peak
            }
        }
        TransferFn::Hlg => {
            let linear = hlg_eotf_f32(h);
            let gamma = if opts.hlg_gamma.is_finite() && opts.hlg_gamma > 0.0 {
                opts.hlg_gamma
            } else {
                1.2
            };
            linear.max(0.0).powf(1.0 / gamma)
        }
    }
}

/// Build the full 65,536-entry half-float-bit-keyed lookup table.
pub fn build_tone_lut(transfer: TransferFn, opts: ToneMapOptions) -> Vec<f32> {
    (0..TONE_LUT_SIZE)
        .map(|i| evaluate_entry(i as u16, transfer, opts))
        .collect()
}

/// The recovered 4,096-entry display gamma byte table.
pub fn build_gamma_lut() -> Vec<u8> {
    (0..GAMMA_LUT_SIZE)
        .map(|i| {
            let v = ((i as f32 / (GAMMA_LUT_SIZE - 1) as f32).powf(GAMMA_EXPONENT) * 255.0 + 0.5)
                .trunc();
            v.clamp(0.0, 255.0) as u8
        })
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct CacheKey {
    pub transfer: u8,
    pub max_lum_bits: u32,
    pub hlg_gamma_bits: u32,
}

/// Cached tone-map tables keyed by `(transfer, max_display_luminance bits,
/// hlg_gamma bits)`.
pub struct ToneMapCaches {
    tone: Mutex<HashMap<CacheKey, Vec<f32>>>,
    gamma: Vec<u8>,
}

impl Default for ToneMapCaches {
    fn default() -> Self {
        Self::new()
    }
}

impl ToneMapCaches {
    pub fn new() -> Self {
        Self {
            tone: Mutex::new(HashMap::new()),
            gamma: build_gamma_lut(),
        }
    }

    pub fn lut(&self, transfer: TransferFn, opts: ToneMapOptions) -> Vec<f32> {
        let key = CacheKey {
            transfer: transfer as u8,
            max_lum_bits: opts.max_display_luminance.to_bits(),
            hlg_gamma_bits: opts.hlg_gamma.to_bits(),
        };
        let mut guard = self.tone.lock().unwrap_or_else(|e| e.into_inner());
        guard
            .entry(key)
            .or_insert_with(|| build_tone_lut(transfer, opts))
            .clone()
    }

    pub fn gamma_lut(&self) -> &[u8] {
        &self.gamma
    }
}

fn encode_gamma(gamma_lut: &[u8], value: f32) -> u8 {
    if !value.is_finite() || value <= 0.0 {
        return 0;
    }
    let idx = if value >= 1.0 {
        GAMMA_LUT_SIZE - 1
    } else {
        (value * (GAMMA_LUT_SIZE - 1) as f32) as usize
    };
    gamma_lut[idx.min(GAMMA_LUT_SIZE - 1)]
}

/// Convert one row of RGBA half-float pixels (4 x u16 per pixel, 3 used) into
/// BGRA8 bytes with opaque alpha.
///
/// `transfer` is the encoded u8 from the recovered row signature (0/1/2 map to
/// SDR/PQ/HLG; other values fall back to SDR). `flag5` is accepted for signature
/// parity; the only known special value `9` is not yet identified and maps the
/// same way as other values. `apply_matrix` applies the BT.2020 -> BT.709 3x3.
pub fn tone_map_row_to_bgra8(
    src_half_rgba: &[u16],
    dst_bgra: &mut [u8],
    width: usize,
    transfer: u8,
    _flag5: u8,
    opts: ToneMapOptions,
    caches: &ToneMapCaches,
    apply_matrix: bool,
) -> Result<(), String> {
    if src_half_rgba.len() < width * 4 {
        return Err(format!(
            "source row too short: need {} u16, got {}",
            width * 4,
            src_half_rgba.len()
        ));
    }
    if dst_bgra.len() < width * 4 {
        return Err(format!(
            "destination row too short: need {} bytes, got {}",
            width * 4,
            dst_bgra.len()
        ));
    }
    let tf = TransferFn::from_u8(transfer).unwrap_or(TransferFn::Sdr);
    let lut = caches.lut(tf, opts);
    let gamma = caches.gamma_lut();
    for x in 0..width {
        let base = x * 4;
        let r = lut[src_half_rgba[base] as usize];
        let g = lut[src_half_rgba[base + 1] as usize];
        let b = lut[src_half_rgba[base + 2] as usize];
        let (r, g, b) = if apply_matrix {
            (
                BT2020_TO_BT709[0][0] * r + BT2020_TO_BT709[0][1] * g + BT2020_TO_BT709[0][2] * b,
                BT2020_TO_BT709[1][0] * r + BT2020_TO_BT709[1][1] * g + BT2020_TO_BT709[1][2] * b,
                BT2020_TO_BT709[2][0] * r + BT2020_TO_BT709[2][1] * g + BT2020_TO_BT709[2][2] * b,
            )
        } else {
            (r, g, b)
        };
        let out = x * 4;
        dst_bgra[out] = encode_gamma(gamma, b);
        dst_bgra[out + 1] = encode_gamma(gamma, g);
        dst_bgra[out + 2] = encode_gamma(gamma, r);
        dst_bgra[out + 3] = 0xFF;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn half_decoding_covers_zero_one_inf_and_subnormal() {
        assert_eq!(half_to_f32(0x0000), 0.0);
        assert_eq!(half_to_f32(0x3C00), 1.0);
        assert_eq!(half_to_f32(0x4000), 2.0);
        assert_eq!(half_to_f32(0xBC00), -1.0);
        assert!(half_to_f32(0x7C00).is_infinite());
        assert!(half_to_f32(0x7E00).is_nan());
        assert!((half_to_f32(0x0001) - 5.9604645e-8).abs() < 1e-12);
    }

    #[test]
    fn lut_sizes_and_non_finite_entries() {
        let opts = ToneMapOptions::default();
        let lut = build_tone_lut(TransferFn::Sdr, opts);
        assert_eq!(lut.len(), TONE_LUT_SIZE);
        assert_eq!(lut[0x3C00], 1.0);
        assert_eq!(lut[0x7C00], 0.0);
        assert_eq!(lut[0x7E00], 0.0);
        let pq = build_tone_lut(TransferFn::Pq, opts);
        assert!(pq[0x3C00] > 0.0 && pq[0x3C00] <= 1.0);
        let hlg = build_tone_lut(TransferFn::Hlg, opts);
        assert!((hlg[0x0000]).abs() < 1e-6);
        assert!(hlg[0x3C00] > 0.0);
    }

    #[test]
    fn gamma_lut_matches_recovered_formula() {
        let g = build_gamma_lut();
        assert_eq!(g.len(), GAMMA_LUT_SIZE);
        assert_eq!(g[0], 0);
        assert_eq!(g[GAMMA_LUT_SIZE - 1], 255);
        for i in [1usize, 100, 1024, 2048, 4095] {
            let expect = ((i as f32 / 4095.0).powf(GAMMA_EXPONENT) * 255.0 + 0.5).trunc() as u8;
            assert_eq!(g[i], expect, "index {i}");
        }
    }

    #[test]
    fn row_writes_bgra_with_opaque_alpha_and_matrix() {
        let caches = ToneMapCaches::new();
        let opts = ToneMapOptions::default();
        let src: Vec<u16> = vec![0x3C00, 0x3800, 0x3400, 0, 0, 0, 0, 0];
        let mut dst = vec![0u8; 8];
        tone_map_row_to_bgra8(&src, &mut dst, 2, 0, 0, opts, &caches, false).unwrap();
        assert_eq!(dst[3], 0xFF);
        assert_eq!(dst[7], 0xFF);
        assert!(dst[0] < dst[2]); // blue < red
        assert_eq!(dst[4] | dst[5] | dst[6], 0);
        let mut dst2 = vec![0u8; 8];
        tone_map_row_to_bgra8(&src, &mut dst2, 2, 0, 9, opts, &caches, true).unwrap();
        assert_eq!(dst2[3], 0xFF);
        // Cache hit returns an equal table and keeps a single entry.
        let a = caches.lut(TransferFn::Sdr, opts);
        let b = caches.lut(TransferFn::Sdr, opts);
        assert_eq!(a, b);
        assert_eq!(caches.tone.lock().unwrap().len(), 1);
        // Short destination is rejected.
        let mut tiny = vec![0u8; 3];
        assert!(tone_map_row_to_bgra8(&src, &mut tiny, 2, 0, 0, opts, &caches, false).is_err());
    }
}
