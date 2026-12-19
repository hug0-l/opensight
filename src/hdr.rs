//! HDR transfer functions and the observed the original media engine SDR tone-mapping pipeline.
//!
//! Pure Rust, no dependencies. Constants and formulas mirror the HLSL shader strings
//! observed in `the original executable` (see `cleanroom-spec/evidence/switch-export-analysis-gaps.md`
//! §5.1, SW-07), not ITU-R BT.2390/BT.2408:
//!
//! * PQ source: `PQ_EOTF` (nits) → **Reinhard** `c / (MaxDisplayLuminance + c)` →
//!   fixed BT.2020→BT.709 matrix → linear exposure gain → saturate → `pow(x, 1/2.2)`.
//! * HLG source: `HLG_EOTF` → per-channel `pow(c, 1/HLGGamma)` → fixed BT.2020→BT.709
//!   matrix → linear exposure gain → saturate → `pow(x, 1/2.2)`.
//!
//! Units: [`pq_eotf`] returns display luminance in **nits** (0..10000) and [`pq_oetf`]
//! consumes nits, so `MaxDisplayLuminance` (default 1000 nits) enters Reinhard directly.
//! [`hlg_eotf`] / [`hlg_oetf`] operate on the normalized ARIB STD-B67 signal (0..1).
//! Tone-map inputs are normalized encoded RGB in 0..1; outputs are gamma-encoded
//! BT.709 SDR RGB saturated to 0..1.

/// ST.2084 / BT.2100 PQ constant `m1 = 2610/16384` (0.1593017578125).
pub const PQ_M1: f64 = 2610.0 / 16384.0;
/// ST.2084 / BT.2100 PQ constant `m2 = 2523/4096 * 128` (78.84375).
pub const PQ_M2: f64 = 2523.0 / 4096.0 * 128.0;
/// ST.2084 / BT.2100 PQ constant `c1 = 3424/4096` (0.8359375).
pub const PQ_C1: f64 = 3424.0 / 4096.0;
/// ST.2084 / BT.2100 PQ constant `c2 = 2413/4096 * 32` (18.8515625).
pub const PQ_C2: f64 = 2413.0 / 4096.0 * 32.0;
/// ST.2084 / BT.2100 PQ constant `c3 = 2392/4096 * 32` (18.6875).
pub const PQ_C3: f64 = 2392.0 / 4096.0 * 32.0;
/// PQ peak luminance in nits (signal 1.0 represents 10000 nits).
pub const PQ_PEAK_NITS: f64 = 10000.0;

/// ARIB STD-B67 HLG OETF constant `a`.
pub const HLG_A: f64 = 0.17883277;
/// ARIB STD-B67 HLG OETF constant `b` (`1 - 4a`).
pub const HLG_B: f64 = 0.28466892;
/// ARIB STD-B67 HLG OETF constant `c` (`0.5 - a ln(4a)`).
pub const HLG_C: f64 = 0.55991073;

/// BT.2020 luma coefficients `(Kr, Kg, Kb)` used by the HLG OOTF.
pub const BT2020_LUMA: [f64; 3] = [0.2627, 0.6780, 0.0593];

/// Fixed BT.2020 → BT.709 3x3 matrix from the observed tone-map shader.
pub const BT2020_TO_BT709: [[f64; 3]; 3] = [
    [1.6605, -0.5876, -0.0728],
    [-0.1246, 1.1329, -0.0083],
    [-0.0182, -0.1006, 1.1187],
];

/// Display gamma exponent used by `EncodeDisplayGamma` / `DecodeDisplayGamma`.
pub const DISPLAY_GAMMA: f64 = 2.2;

/// Parameters mirroring the observed `ToneMapParams` HLSL constant buffer.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ToneMapConfig {
    /// HLSL `MaxDisplayLuminance`: peak luminance in nits for PQ tone-mapping (e.g. 1000.0).
    pub max_display_luminance: f32,
    /// HLSL `HLGGamma`: HLG gamma for display adaptation (typically 1.2).
    pub hlg_gamma: f32,
    /// HLSL `ViewExposureGain`: linear exposure gain (`1.0 = none`).
    pub view_exposure_gain: f32,
}

impl Default for ToneMapConfig {
    fn default() -> Self {
        Self {
            max_display_luminance: 1000.0,
            hlg_gamma: 1.2,
            view_exposure_gain: 1.0,
        }
    }
}

/// HLG system gamma for a given display peak luminance (nits), matching the recovered
/// CPU code formula `1.2 + 0.42 * log10(Lw / 1000)` (evidence/switch-runtime-constants.md).
/// Non-positive / non-finite peaks fall back to the reference 1.2.
pub fn hlg_system_gamma(display_peak_nits: f32) -> f32 {
    if !display_peak_nits.is_finite() || display_peak_nits <= 0.0 {
        return 1.2;
    }
    (1.2 + 0.42 * (display_peak_nits as f64 / 1000.0).log10()) as f32
}

#[inline]
fn clamp01(x: f64) -> f64 {
    if x.is_nan() {
        0.0
    } else {
        x.clamp(0.0, 1.0)
    }
}

#[inline]
fn exposure_gain_f64(gain: f64) -> f64 {
    if gain.is_finite() {
        gain.max(0.0)
    } else {
        1.0
    }
}

// ---------------------------------------------------------------------------
// ST.2084 PQ
// ---------------------------------------------------------------------------

fn pq_eotf_f64(encoded: f64) -> f64 {
    let n = clamp01(encoded);
    let np = n.powf(1.0 / PQ_M2);
    let num = (np - PQ_C1).max(0.0);
    let den = PQ_C2 - PQ_C3 * np;
    let l = (num / den).max(0.0).powf(1.0 / PQ_M1);
    PQ_PEAK_NITS * l
}

fn pq_oetf_f64(nits: f64) -> f64 {
    let y = if nits.is_nan() {
        0.0
    } else {
        (nits / PQ_PEAK_NITS).clamp(0.0, 1.0)
    };
    let ym = y.powf(PQ_M1);
    let num = PQ_C1 + PQ_C2 * ym;
    let den = 1.0 + PQ_C3 * ym;
    (num / den).powf(PQ_M2)
}

/// ST.2084 PQ EOTF: encoded signal `0..1` → display luminance in nits (`0..10000`).
pub fn pq_eotf(encoded: f32) -> f32 {
    pq_eotf_f64(encoded as f64) as f32
}

/// ST.2084 PQ OETF (inverse EOTF): display luminance in nits (`0..10000`) → signal `0..1`.
pub fn pq_oetf(nits: f32) -> f32 {
    pq_oetf_f64(nits as f64) as f32
}

// ---------------------------------------------------------------------------
// ARIB STD-B67 HLG
// ---------------------------------------------------------------------------

fn hlg_oetf_f64(e: f64) -> f64 {
    let e = clamp01(e);
    if e <= 1.0 / 12.0 {
        (3.0 * e).sqrt()
    } else {
        HLG_A * (12.0 * e - HLG_B).ln() + HLG_C
    }
}

fn hlg_eotf_f64(ep: f64) -> f64 {
    let ep = clamp01(ep);
    if ep <= 0.5 {
        ep * ep / 3.0
    } else {
        (((ep - HLG_C) / HLG_A).exp() + HLG_B) / 12.0
    }
}

/// ARIB STD-B67 HLG OETF: scene linear `0..1` → non-linear signal `0..1`.
pub fn hlg_oetf(scene_linear: f32) -> f32 {
    hlg_oetf_f64(scene_linear as f64) as f32
}

/// ARIB STD-B67 HLG inverse OETF (EOTF): non-linear signal `0..1` → scene linear `0..1`.
pub fn hlg_eotf(signal: f32) -> f32 {
    hlg_eotf_f64(signal as f64) as f32
}

fn hlg_ootf_f64(scene: [f64; 3], system_gamma: f64, peak_nits: f64) -> [f64; 3] {
    let scene_luma = (scene[0] * BT2020_LUMA[0]
        + scene[1] * BT2020_LUMA[1]
        + scene[2] * BT2020_LUMA[2])
        .max(1e-6);
    let gamma = if system_gamma.is_finite() && system_gamma > 0.0 {
        system_gamma
    } else {
        1.2
    };
    let peak = if peak_nits.is_finite() && peak_nits > 0.0 {
        peak_nits
    } else {
        0.0
    };
    // displayLinear = peak * pow(max(sceneLuma, 1e-6), gamma - 1) * sceneLinear
    let wd = peak * scene_luma.powf(gamma - 1.0);
    [wd * scene[0], wd * scene[1], wd * scene[2]]
}

/// BT.2100 HLG OOTF: scene-linear RGB `0..1` → display-linear RGB in nits for the
/// given system gamma and display peak. Uses BT.2020 luma coefficients
/// `(0.2627, 0.6780, 0.0593)`:
/// `display = peak * max(luma, 1e-6)^(gamma - 1) * scene`.
pub fn hlg_ootf(scene_linear: [f32; 3], system_gamma: f32, display_peak_nits: f32) -> [f32; 3] {
    let out = hlg_ootf_f64(
        [
            scene_linear[0] as f64,
            scene_linear[1] as f64,
            scene_linear[2] as f64,
        ],
        system_gamma as f64,
        display_peak_nits as f64,
    );
    [out[0] as f32, out[1] as f32, out[2] as f32]
}

// ---------------------------------------------------------------------------
// Colour matrix and display gamma
// ---------------------------------------------------------------------------

fn bt2020_to_bt709_f64(rgb: [f64; 3]) -> [f64; 3] {
    let m = &BT2020_TO_BT709;
    [
        m[0][0] * rgb[0] + m[0][1] * rgb[1] + m[0][2] * rgb[2],
        m[1][0] * rgb[0] + m[1][1] * rgb[1] + m[1][2] * rgb[2],
        m[2][0] * rgb[0] + m[2][1] * rgb[1] + m[2][2] * rgb[2],
    ]
}

/// Convert linear BT.2020 RGB to linear BT.709 RGB using the fixed shader matrix.
pub fn bt2020_to_bt709(rgb: [f32; 3]) -> [f32; 3] {
    let out = bt2020_to_bt709_f64([rgb[0] as f64, rgb[1] as f64, rgb[2] as f64]);
    [out[0] as f32, out[1] as f32, out[2] as f32]
}

fn encode_display_gamma_f64(x: f64) -> f64 {
    clamp01(x).powf(1.0 / DISPLAY_GAMMA)
}

fn decode_display_gamma_f64(x: f64) -> f64 {
    clamp01(x).powf(DISPLAY_GAMMA)
}

/// HLSL `EncodeDisplayGamma`: `pow(saturate(x), 1/2.2)`.
pub fn encode_display_gamma(linear: f32) -> f32 {
    encode_display_gamma_f64(linear as f64) as f32
}

/// HLSL `DecodeDisplayGamma`: `pow(saturate(x), 2.2)`.
pub fn decode_display_gamma(encoded: f32) -> f32 {
    decode_display_gamma_f64(encoded as f64) as f32
}

// ---------------------------------------------------------------------------
// Exposure
// ---------------------------------------------------------------------------

/// Apply a linear-light exposure gain (`1.0 = none`).
///
/// Identity for a gain of exactly `1.0`; negative or zero gains clamp to black and a
/// non-finite gain is treated as `1.0`. Results are not upper-clamped so HDR linear
/// values may exceed `1.0`; callers saturate before gamma encoding.
pub fn exposure_adjust(linear_rgb: [f32; 3], gain: f32) -> [f32; 3] {
    if gain == 1.0 {
        return linear_rgb;
    }
    let g = exposure_gain_f64(gain as f64) as f32;
    [
        linear_rgb[0] * g,
        linear_rgb[1] * g,
        linear_rgb[2] * g,
    ]
}

// ---------------------------------------------------------------------------
// Tone mapping
// ---------------------------------------------------------------------------

/// Observed PQ → SDR tone map (HLSL `ToneMapParams`):
/// `PQ_EOTF` → Reinhard `c / (MaxDisplayLuminance + c)` → BT.2020→BT.709 →
/// linear `ViewExposureGain` → saturate → `pow(x, 1/2.2)`.
///
/// `rgb` is encoded PQ BT.2020 in `0..1`; the result is gamma-encoded BT.709 SDR RGB
/// in `0..1`.
pub fn tone_map_pq_to_sdr(rgb: [f32; 3], cfg: &ToneMapConfig) -> [f32; 3] {
    let lin = [
        pq_eotf_f64(rgb[0] as f64),
        pq_eotf_f64(rgb[1] as f64),
        pq_eotf_f64(rgb[2] as f64),
    ];
    let max_display = cfg.max_display_luminance as f64;
    let reinhard = lin.map(|c| {
        let den = max_display + c;
        if den != 0.0 {
            c / den
        } else {
            0.0
        }
    });
    let mapped = bt2020_to_bt709_f64(reinhard);
    let gain = exposure_gain_f64(cfg.view_exposure_gain as f64);
    [
        encode_display_gamma_f64(mapped[0] * gain) as f32,
        encode_display_gamma_f64(mapped[1] * gain) as f32,
        encode_display_gamma_f64(mapped[2] * gain) as f32,
    ]
}

/// Observed HLG → SDR tone map (HLSL `ToneMapParams`):
/// `HLG_EOTF` → per-channel `pow(max(c, 0), 1/HLGGamma)` → BT.2020→BT.709 →
/// linear `ViewExposureGain` → saturate → `pow(x, 1/2.2)`.
///
/// `rgb` is encoded HLG BT.2020 in `0..1`; the result is gamma-encoded BT.709 SDR RGB
/// in `0..1`.
pub fn tone_map_hlg_to_sdr(rgb: [f32; 3], cfg: &ToneMapConfig) -> [f32; 3] {
    let gamma = cfg.hlg_gamma as f64;
    let inverse_gamma = if gamma.is_finite() && gamma > 0.0 {
        1.0 / gamma
    } else {
        1.0
    };
    let adapted = rgb.map(|v| hlg_eotf_f64(v as f64).max(0.0).powf(inverse_gamma));
    let mapped = bt2020_to_bt709_f64(adapted);
    let gain = exposure_gain_f64(cfg.view_exposure_gain as f64);
    [
        encode_display_gamma_f64(mapped[0] * gain) as f32,
        encode_display_gamma_f64(mapped[1] * gain) as f32,
        encode_display_gamma_f64(mapped[2] * gain) as f32,
    ]
}

/// HLG → PQ display encoding for the `HDRSwapChain` path: `HLG_EOTF` → BT.2100 OOTF
/// at `cfg.hlg_gamma` / `cfg.max_display_luminance` nits → linear exposure gain →
/// `PQ_OETF`. Returns encoded PQ in `0..1`.
pub fn tone_map_hlg_to_pq(rgb: [f32; 3], cfg: &ToneMapConfig) -> [f32; 3] {
    let scene = [
        hlg_eotf_f64(rgb[0] as f64),
        hlg_eotf_f64(rgb[1] as f64),
        hlg_eotf_f64(rgb[2] as f64),
    ];
    let display = hlg_ootf_f64(
        scene,
        cfg.hlg_gamma as f64,
        cfg.max_display_luminance as f64,
    );
    let gain = exposure_gain_f64(cfg.view_exposure_gain as f64);
    [
        pq_oetf_f64(display[0] * gain) as f32,
        pq_oetf_f64(display[1] * gain) as f32,
        pq_oetf_f64(display[2] * gain) as f32,
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    const GRID: [f32; 5] = [0.0, 0.25, 0.5, 0.75, 1.0];

    #[test]
    fn pq_roundtrip_endpoints_and_monotonic() {
        assert_eq!(pq_eotf(0.0), 0.0);
        assert!((pq_eotf(1.0) - 10000.0).abs() < 1.0);
        assert!((pq_oetf(10000.0) - 1.0).abs() < 1e-6);
        assert!(pq_oetf(0.0).abs() < 1e-5);

        for &nits in &[0.0f32, 0.001, 0.01, 1.0, 10.0, 100.0, 1000.0, 10000.0] {
            let round = pq_eotf(pq_oetf(nits));
            let tol = (nits * 1e-3).max(1e-5);
            assert!(
                (round - nits).abs() <= tol,
                "PQ roundtrip {nits} -> {}",
                round
            );
        }

        let mut prev = -1.0f32;
        for i in 0..=64 {
            let v = pq_eotf(i as f32 / 64.0);
            assert!(v.is_finite());
            assert!(v > prev, "PQ EOTF not strictly monotonic at {i}");
            prev = v;
        }
    }

    #[test]
    fn hlg_roundtrip_continuity_and_monotonic() {
        assert!(hlg_oetf(0.0).abs() < 1e-7);
        assert!((hlg_oetf(1.0) - 1.0).abs() < 1e-4);
        assert!(hlg_eotf(0.0).abs() < 1e-7);
        assert!((hlg_eotf(1.0) - 1.0).abs() < 1e-4);

        // Piecewise breakpoint: OETF(1/12) == 0.5 and EOTF(0.5) == 1/12.
        assert!((hlg_oetf(1.0 / 12.0) - 0.5).abs() < 1e-5);
        assert!((hlg_eotf(0.5) - 1.0 / 12.0).abs() < 1e-6);

        for &e in &[0.0f32, 0.01, 1.0 / 12.0, 0.1, 0.25, 0.5, 0.75, 1.0] {
            let round = hlg_eotf(hlg_oetf(e));
            assert!(
                (round - e).abs() < 2e-4,
                "HLG roundtrip {e} -> {round}"
            );
        }

        let mut prev = -1.0f32;
        for i in 0..=64 {
            let v = hlg_eotf(i as f32 / 64.0);
            assert!(v.is_finite());
            assert!(v >= prev, "HLG EOTF not monotonic at {i}");
            prev = v;
        }
    }

    #[test]
    fn hlg_system_gamma_matches_recovered_formula() {
        assert!((hlg_system_gamma(1000.0) - 1.2).abs() < 1e-6);
        assert!((hlg_system_gamma(4000.0) - (1.2 + 0.42 * 4.0f64.log10() as f32)).abs() < 1e-5);
        assert!((hlg_system_gamma(100.0) - (1.2 + 0.42 * 0.1f32.log10())).abs() < 1e-5);
        assert_eq!(hlg_system_gamma(0.0), 1.2);
        assert_eq!(hlg_system_gamma(f32::NAN), 1.2);
    }

    #[test]
    fn hlg_ootf_neutral_gray_and_peak_scaling() {
        // 0.2627 + 0.6780 + 0.0593 = 1.0000
        assert!((BT2020_LUMA.iter().sum::<f64>() - 1.0).abs() < 1e-3);

        // Neutral scene: display = peak * s^gamma.
        let out = hlg_ootf([0.5, 0.5, 0.5], 1.2, 1000.0);
        let expected = 1000.0f32 * 0.5f32.powf(1.2);
        assert!((expected - 435.2753).abs() < 0.01);
        for c in out {
            assert!(c.is_finite());
            assert!((c - expected).abs() < 0.05, "got {c}, expected {expected}");
        }

        // gamma = 1.0 is a pure peak scaling.
        let linear = hlg_ootf([0.1, 0.5, 1.0], 1.0, 100.0);
        assert!((linear[0] - 10.0).abs() < 1e-3);
        assert!((linear[1] - 50.0).abs() < 2e-3);
        assert!((linear[2] - 100.0).abs() < 5e-3);

        // Doubling the display peak doubles the display light.
        let a = hlg_ootf([0.3, 0.4, 0.2], 1.2, 1000.0);
        let b = hlg_ootf([0.3, 0.4, 0.2], 1.2, 2000.0);
        for i in 0..3 {
            assert!((b[i] - 2.0 * a[i]).abs() < a[i].abs() * 1e-4 + 1e-4);
        }

        // Chromatic scene is scaled by the BT.2020 luma of the whole pixel, not per
        // channel: wd = peak * (0.2627*0.2 + 0.6780*0.7 + 0.0593*0.1)^(gamma-1).
        let scene = [0.2f32, 0.7, 0.1];
        let luma: f32 = 0.2627 * 0.2 + 0.6780 * 0.7 + 0.0593 * 0.1;
        let wd = 1000.0f32 * luma.powf(0.2);
        let chroma = hlg_ootf(scene, 1.2, 1000.0);
        for i in 0..3 {
            let expected = wd * scene[i];
            assert!(
                (chroma[i] - expected).abs() < expected * 1e-4 + 1e-4,
                "channel {i}: got {}, expected {expected}",
                chroma[i]
            );
        }
    }

    #[test]
    fn pq_to_sdr_is_finite_bounded_and_monotonic() {
        let cfg = ToneMapConfig::default();
        for &r in &GRID {
            for &g in &GRID {
                for &b in &GRID {
                    let out = tone_map_pq_to_sdr([r, g, b], &cfg);
                    for c in out {
                        assert!(c.is_finite(), "non-finite {c} for [{r},{g},{b}]");
                        assert!((0.0..=1.0).contains(&c), "out of range {c}");
                    }
                }
            }
        }

        let black = tone_map_pq_to_sdr([0.0; 3], &cfg);
        assert!(black.iter().all(|&c| c == 0.0));
        let white = tone_map_pq_to_sdr([1.0; 3], &cfg);
        let expected = (10000.0f32 / 11000.0f32).powf(1.0 / 2.2);
        assert!((white[1] - expected).abs() < 1e-4);
        assert!(white.iter().all(|&c| c > 0.95 && c <= 1.0));

        // Monotonic neutral ramp.
        let mut prev = -1.0f32;
        for i in 0..=64 {
            let v = i as f32 / 64.0;
            let out = tone_map_pq_to_sdr([v, v, v], &cfg);
            assert!(out[1] > prev, "PQ gray ramp not increasing at {i}");
            prev = out[1];
        }
    }

    #[test]
    fn hlg_to_sdr_is_finite_bounded_and_monotonic() {
        let cfg = ToneMapConfig::default();
        for &r in &GRID {
            for &g in &GRID {
                for &b in &GRID {
                    let out = tone_map_hlg_to_sdr([r, g, b], &cfg);
                    for c in out {
                        assert!(c.is_finite(), "non-finite {c} for [{r},{g},{b}]");
                        assert!((0.0..=1.0).contains(&c), "out of range {c}");
                    }
                }
            }
        }

        let black = tone_map_hlg_to_sdr([0.0; 3], &cfg);
        assert!(black.iter().all(|&c| c.abs() < 1e-6));
        let white = tone_map_hlg_to_sdr([1.0; 3], &cfg);
        assert!(white.iter().all(|&c| c > 0.98 && c <= 1.0), "white {white:?}");

        let mut prev = -1.0f32;
        for i in 0..=64 {
            let v = i as f32 / 64.0;
            let out = tone_map_hlg_to_sdr([v, v, v], &cfg);
            assert!(out[1] > prev, "HLG gray ramp not increasing at {i}");
            prev = out[1];
        }
    }

    #[test]
    fn bt2020_to_bt709_neutral_rows_sum_to_one() {
        for (i, row) in BT2020_TO_BT709.iter().enumerate() {
            let sum: f64 = row.iter().sum();
            assert!((sum - 1.0).abs() < 5e-4, "row {i} sums to {sum}");
        }
        let neutral = bt2020_to_bt709([0.5, 0.5, 0.5]);
        for (i, c) in neutral.into_iter().enumerate() {
            assert!((c - 0.5).abs() < 2e-4, "neutral channel {i} = {c}");
        }
        // Pure BT.2020 green maps to mostly BT.709 green with small R/B leakage.
        let green = bt2020_to_bt709([0.0, 1.0, 9.0 / 100.0]);
        assert!(green[1] > 1.0);
        assert!(green[0] < 0.0);
        assert!((green[0] - (-0.5876 - 0.0728 * 0.09)).abs() < 2e-3);
    }

    #[test]
    fn exposure_adjust_identity_scaling_and_gain_in_tone_maps() {
        let rgb = [0.1f32, 0.25, 0.5];
        assert_eq!(exposure_adjust(rgb, 1.0), rgb);
        let doubled = exposure_adjust(rgb, 2.30103);
        assert!((doubled[0] - 0.230103).abs() < 1e-5);
        assert_eq!(exposure_adjust(doubled, 1.0), doubled);
        assert_eq!(exposure_adjust(rgb, 0.0), [0.0; 3]);
        assert_eq!(exposure_adjust(rgb, -2.0), [0.0; 3]);
        assert_eq!(exposure_adjust(rgb, f32::NAN), rgb);
        assert_eq!(exposure_adjust(rgb, f32::INFINITY), rgb);
        let half = exposure_adjust(rgb, 0.5);
        assert!((half[2] - 0.25).abs() < 1e-7);

        // Exposure gain brightens the linear display light inside both tone maps,
        // while outputs stay finite and bounded.
        let base = ToneMapConfig::default();
        let mut bright = base;
        bright.view_exposure_gain = 2.0;
        let inp = [0.45, 0.4, 0.35];
        let pq_base = tone_map_pq_to_sdr(inp, &base);
        let pq_bright = tone_map_pq_to_sdr(inp, &bright);
        let hlg_base = tone_map_hlg_to_sdr(inp, &base);
        let hlg_bright = tone_map_hlg_to_sdr(inp, &bright);
        assert_eq!(tone_map_pq_to_sdr(inp, &base), pq_base);
        assert_eq!(tone_map_hlg_to_sdr(inp, &base), hlg_base);
        for i in 0..3 {
            assert!(pq_bright[i] > pq_base[i] && pq_bright[i] <= 1.0);
            assert!(hlg_bright[i] > hlg_base[i] && hlg_bright[i] <= 1.0);
        }
        // Gain is applied to linear SDR light before saturate + 2.2 encode:
        // bright = gamma(saturate(2 * decode(base))).
        for i in 0..3 {
            let pq_expected = encode_display_gamma((decode_display_gamma(pq_base[i]) * 2.0).min(1.0));
            let hlg_expected =
                encode_display_gamma((decode_display_gamma(hlg_base[i]) * 2.0).min(1.0));
            assert!((pq_bright[i] - pq_expected).abs() < 1e-4);
            assert!((hlg_bright[i] - hlg_expected).abs() < 1e-4);
        }
        // Display gamma helpers are inverses on 0..1 and saturate outside it.
        assert!((encode_display_gamma(decode_display_gamma(0.4)) - 0.4).abs() < 1e-5);
        assert!((decode_display_gamma(encode_display_gamma(0.3)) - 0.3).abs() < 1e-5);
        assert_eq!(encode_display_gamma(-1.0), 0.0);
        assert_eq!(encode_display_gamma(2.0), 1.0);
        assert_eq!(decode_display_gamma(2.0), 1.0);
        assert_eq!(decode_display_gamma(-1.0), 0.0);
    }

    #[test]
    fn config_defaults_and_hlg_to_pq_scaling() {
        let cfg = ToneMapConfig::default();
        assert_eq!(cfg.max_display_luminance, 1000.0);
        assert_eq!(cfg.hlg_gamma, 1.2);
        assert_eq!(cfg.view_exposure_gain, 1.0);

        for &r in &GRID {
            for &g in &GRID {
                for &b in &GRID {
                    let out = tone_map_hlg_to_pq([r, g, b], &cfg);
                    for c in out {
                        assert!(c.is_finite());
                        assert!((0.0..=1.0).contains(&c));
                    }
                }
            }
        }

        let black = tone_map_hlg_to_pq([0.0; 3], &cfg);
        assert!(black.iter().all(|&c| c.abs() < 1e-5));
        // Neutral HLG white reaches DisplayPeakNits = 1000, so PQ encodes pq_oetf(1000).
        let white = tone_map_hlg_to_pq([1.0; 3], &cfg);
        let expected = pq_oetf(1000.0);
        for c in white {
            assert!(
                (c - expected).abs() < 2e-3,
                "HLG->PQ white {c}, expected {expected}"
            );
        }

        let mut prev = -1.0f32;
        for i in 0..=200 {
            let v = i as f32 / 200.0;
            let out = tone_map_hlg_to_pq([v, v, v], &cfg);
            assert!(out[1] > prev, "HLG->PQ gray ramp not increasing at {i}");
            prev = out[1];
        }
        assert!(prev > 0.7);

        // Linear exposure gain scales the OOTF display nits before PQ encoding.
        let mut bright = cfg;
        bright.view_exposure_gain = 2.0;
        let base_mid = tone_map_hlg_to_pq([0.6, 0.6, 0.6], &cfg);
        let bright_mid = tone_map_hlg_to_pq([0.6, 0.6, 0.6], &bright);
        for i in 0..3 {
            assert!(bright_mid[i] > base_mid[i]);
        }
    }
}
