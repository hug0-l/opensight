//! ITU-R BS.1770-4 programme loudness (K-weighting + gating) for PCM audio.
//!
//! Clean-room note on constants: the the original product payload only exposes loudness *names*
//! (`GatedLoudness70`, `RelativeGateOffset`, `MaxLoudness400Ms`, `MaxLoudness3Sec`,
//! `ShortTerm3sUngatedLoudness`, `EbuR128Analyzer`, ...) and the *format* strings
//! `%.2f LUFS` / `%.2f LU`. No numeric threshold literal exists in the payload
//! (`evidence/switch-runtime-constants.md` §3, evidence gap G5). Every numeric value
//! below therefore comes from the public ITU-R BS.1770-4 recommendation itself:
//!
//! * K-weighting = stage-1 high-shelf + stage-2 high-pass biquads at 48 kHz
//!   (the coefficient sets tabulated for 48 kHz in BS.1770-4);
//! * 400 ms momentary blocks with 75 % overlap (100 ms hop);
//! * 3 s short-term windows (100 ms hop, max reported);
//! * absolute gate -70 LUFS, relative gate -10 LU below the absolute-gated mean;
//! * loudness = -0.691 + 10 log10(sum_ch G_ch * mean_square_ch);
//! * channel weights: L = R = 1.0, mono = 1.0; classic 5.1 layout uses
//!   L/R/C = 1.0, LFE = 0, Ls/Rs = 1.41.
//!
//! `analyze_pcm` works at 48 kHz directly; other rates are converted to 48 kHz by
//! linear interpolation before filtering (not a substitute for a band-limited
//! resampler for compliance measurements, but level-accurate for programme loudness).
use serde_json::{json, Value};

use crate::wav;

/// Public standard implemented by this module.
pub const STANDARD: &str = "ITU-R BS.1770-4";
/// Analysis sample rate the K-weighting coefficients are valid for.
pub const ANALYSIS_RATE: u32 = 48_000;
/// Absolute gate in LUFS.
pub const ABSOLUTE_GATE_LUFS: f64 = -70.0;
/// Relative gate offset in LU.
pub const RELATIVE_GATE_LU: f64 = -10.0;
/// Offset added to the gated mean-square loudness.
pub const LOUDNESS_OFFSET: f64 = -0.691;
/// Momentary block length in seconds.
pub const BLOCK_SECONDS: f64 = 0.4;
/// Momentary block hop in seconds (75 % overlap of a 400 ms block).
pub const HOP_SECONDS: f64 = 0.1;
/// Short-term window length in seconds.
pub const SHORT_TERM_SECONDS: f64 = 3.0;

/// Stage 1 (high-shelf pre-filter) feed-forward coefficients at 48 kHz.
pub const K_STAGE1_B: [f64; 3] = [1.53512485958697, -2.69169618940638, 1.19839281085285];
/// Stage 1 feedback coefficients (`a0 = 1`).
pub const K_STAGE1_A: [f64; 3] = [1.0, -1.69065929318241, 0.73248077421585];
/// Stage 2 (RLB high-pass) feed-forward coefficients at 48 kHz.
pub const K_STAGE2_B: [f64; 3] = [1.0, -2.0, 1.0];
/// Stage 2 feedback coefficients (`a0 = 1`).
pub const K_STAGE2_A: [f64; 3] = [1.0, -1.99004745483398, 0.99007225036621];

/// Loudness measurement result. Silent/too-short material yields `None` (JSON `null`)
/// instead of `-inf`, which JSON cannot represent.
#[derive(Debug, Clone, PartialEq)]
pub struct LoudnessReport {
    /// Gated integrated loudness in LUFS (absolute + relative gate).
    pub integrated_lufs: Option<f64>,
    /// Maximum momentary (400 ms) loudness in LUFS, ungated.
    pub momentary_max_lufs: Option<f64>,
    /// Maximum short-term (3 s) loudness in LUFS, ungated.
    pub short_term_max_lufs: Option<f64>,
    /// Ungated mean over all momentary blocks (diagnostic).
    pub ungated_lufs: Option<f64>,
    /// Relative gate threshold actually applied (diagnostic).
    pub relative_gate_lufs: Option<f64>,
    /// Number of 400 ms blocks evaluated.
    pub momentary_blocks: usize,
    /// Number of blocks passing both gates and averaged for the integrated value.
    pub gated_blocks: usize,
    /// Number of 3 s windows evaluated.
    pub short_term_blocks: usize,
    pub channels: usize,
    /// Sample rate the measurement was performed at (always 48 kHz).
    pub sample_rate: u32,
    /// Sample rate of the input PCM.
    pub source_sample_rate: u32,
    /// Input frame count (per channel).
    pub frames: usize,
    /// Input duration in seconds.
    pub duration_seconds: f64,
    /// True when input was resampled to 48 kHz before filtering.
    pub resampled: bool,
    /// Human-readable notes (e.g. why a value is `None`).
    pub notes: Vec<String>,
}

impl Default for LoudnessReport {
    fn default() -> Self {
        Self {
            integrated_lufs: None,
            momentary_max_lufs: None,
            short_term_max_lufs: None,
            ungated_lufs: None,
            relative_gate_lufs: None,
            momentary_blocks: 0,
            gated_blocks: 0,
            short_term_blocks: 0,
            channels: 0,
            sample_rate: ANALYSIS_RATE,
            source_sample_rate: 0,
            frames: 0,
            duration_seconds: 0.0,
            resampled: false,
            notes: Vec::new(),
        }
    }
}

impl LoudnessReport {
    /// JSON shape shared by the CLI, the HTTP API and tests.
    pub fn to_json(&self) -> Value {
        json!({
            "kind": "loudness",
            "standard": STANDARD,
            "integrated_lufs": self.integrated_lufs,
            "momentary_max_lufs": self.momentary_max_lufs,
            "short_term_max_lufs": self.short_term_max_lufs,
            "ungated_lufs": self.ungated_lufs,
            "relative_gate_lufs": self.relative_gate_lufs,
            "momentary_blocks": self.momentary_blocks,
            "gated_blocks": self.gated_blocks,
            "short_term_blocks": self.short_term_blocks,
            "channels": self.channels,
            "sample_rate": self.sample_rate,
            "source_sample_rate": self.source_sample_rate,
            "frames": self.frames,
            "duration_seconds": self.duration_seconds,
            "resampled": self.resampled,
            "gating": {
                "absolute_lufs": ABSOLUTE_GATE_LUFS,
                "relative_lu": RELATIVE_GATE_LU,
                "block_seconds": BLOCK_SECONDS,
                "hop_seconds": HOP_SECONDS,
                "short_term_seconds": SHORT_TERM_SECONDS,
            },
            "notes": self.notes,
        })
    }
}

/// Channel weights `G_ch` for BS.1770 summing.
/// Mono and stereo use weight 1.0 on every channel (L/R = 1.0, mono = 1.0).
/// 4/5 channel layouts weight the surround pair 1.41; 6-channel 5.1 is
/// `L, R, C, LFE, Ls, Rs` (LFE excluded, surrounds 1.41). Other layouts use 1.0.
pub fn channel_weights(channels: usize) -> Vec<f64> {
    match channels {
        0 => Vec::new(),
        1 => vec![1.0],
        2 => vec![1.0, 1.0],
        3 => vec![1.0, 1.0, 1.0],
        4 => vec![1.0, 1.0, 1.41, 1.41],
        5 => vec![1.0, 1.0, 1.0, 1.41, 1.41],
        6 => vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41],
        n => vec![1.0; n],
    }
}

#[derive(Debug, Clone, Copy, Default)]
struct Biquad {
    b0: f64,
    b1: f64,
    b2: f64,
    a1: f64,
    a2: f64,
    x1: f64,
    x2: f64,
    y1: f64,
    y2: f64,
}

impl Biquad {
    fn new(b: [f64; 3], a: [f64; 3]) -> Self {
        let a0 = a[0];
        Self {
            b0: b[0] / a0,
            b1: b[1] / a0,
            b2: b[2] / a0,
            a1: a[1] / a0,
            a2: a[2] / a0,
            ..Default::default()
        }
    }

    #[inline]
    fn process(&mut self, x: f64) -> f64 {
        let y = self.b0 * x + self.b1 * self.x1 + self.b2 * self.x2 - self.a1 * self.y1 - self.a2 * self.y2;
        self.x2 = self.x1;
        self.x1 = x;
        self.y2 = self.y1;
        self.y1 = y;
        y
    }
}

fn loudness_from_energy(mean_square: f64) -> Option<f64> {
    if mean_square > 0.0 && mean_square.is_finite() {
        let l = LOUDNESS_OFFSET + 10.0 * mean_square.log10();
        l.is_finite().then_some(l)
    } else {
        None
    }
}

/// Linear-interpolate interleaved frames from `from_hz` to `to_hz`.
fn resample_linear(interleaved: &[f32], channels: usize, from_hz: u32, to_hz: u32) -> Vec<f64> {
    let in_frames = interleaved.len() / channels;
    if in_frames == 0 {
        return Vec::new();
    }
    let out_frames = ((in_frames as u64) * (to_hz as u64) / (from_hz as u64)).max(1) as usize;
    let ratio = from_hz as f64 / to_hz as f64;
    let mut out = vec![0.0f64; out_frames * channels];
    for i in 0..out_frames {
        let pos = i as f64 * ratio;
        let i0 = (pos.floor() as usize).min(in_frames - 1);
        let i1 = (i0 + 1).min(in_frames - 1);
        let frac = pos - i0 as f64;
        for c in 0..channels {
            let a = interleaved[i0 * channels + c] as f64;
            let b = interleaved[i1 * channels + c] as f64;
            out[i * channels + c] = a + (b - a) * frac;
        }
    }
    out
}

/// Analyze interleaved PCM (`f32`, nominal range -1.0..=1.0) and return the
/// BS.1770-4 loudness report. Non-48 kHz input is linearly resampled to 48 kHz.
pub fn analyze_pcm(interleaved: &[f32], channels: usize, sample_rate: u32) -> LoudnessReport {
    let mut report = LoudnessReport {
        channels,
        source_sample_rate: sample_rate,
        ..Default::default()
    };
    if channels == 0 || sample_rate == 0 {
        report.notes.push("no channels or zero sample rate: nothing to measure".into());
        return report;
    }
    let in_frames = interleaved.len() / channels;
    report.frames = in_frames;
    report.duration_seconds = in_frames as f64 / sample_rate as f64;
    if in_frames == 0 {
        report.notes.push("empty PCM buffer".into());
        return report;
    }

    let pcm: Vec<f64>;
    if sample_rate == ANALYSIS_RATE {
        pcm = interleaved[..in_frames * channels].iter().map(|&v| v as f64).collect();
    } else {
        report.resampled = true;
        report.notes.push(format!(
            "resampled from {sample_rate} Hz to {ANALYSIS_RATE} Hz by linear interpolation; 48 kHz BS.1770-4 K-weighting coefficients used"
        ));
        pcm = resample_linear(&interleaved[..in_frames * channels], channels, sample_rate, ANALYSIS_RATE);
    }
    let n = pcm.len() / channels;
    if n == 0 {
        report.notes.push("empty PCM buffer after resampling".into());
        return report;
    }

    let weights = channel_weights(channels);
    // Weighted K-filtered energy per frame, then prefix sums for O(1) window means.
    let mut prefix = vec![0.0f64; n + 1];
    let mut filters: Vec<(Biquad, Biquad)> = (0..channels)
        .map(|_| (Biquad::new(K_STAGE1_B, K_STAGE1_A), Biquad::new(K_STAGE2_B, K_STAGE2_A)))
        .collect();
    let mut acc = 0.0f64;
    for i in 0..n {
        let mut energy = 0.0f64;
        for (c, (s1, s2)) in filters.iter_mut().enumerate() {
            let x = pcm[i * channels + c];
            let y = s2.process(s1.process(x));
            energy += weights[c] * y * y;
        }
        acc += energy;
        prefix[i + 1] = acc;
    }

    let block_len = (BLOCK_SECONDS * ANALYSIS_RATE as f64).round() as usize; // 19200
    let hop = (HOP_SECONDS * ANALYSIS_RATE as f64).round() as usize; // 4800
    let short_len = (SHORT_TERM_SECONDS * ANALYSIS_RATE as f64).round() as usize; // 144000

    let window_means = |len: usize| -> Vec<f64> {
        let mut means = Vec::new();
        if len == 0 || n < len {
            return means;
        }
        let mut start = 0usize;
        while start + len <= n {
            let energy = prefix[start + len] - prefix[start];
            means.push((energy / len as f64).max(0.0));
            start += hop;
        }
        means
    };

    let momentary = window_means(block_len);
    report.momentary_blocks = momentary.len();
    let momentary_loudness: Vec<f64> = momentary.iter().filter_map(|&z| loudness_from_energy(z)).collect();
    report.momentary_max_lufs = momentary_loudness.iter().copied().reduce(f64::max);

    let short_term = window_means(short_len);
    report.short_term_blocks = short_term.len();
    let short_loudness: Vec<f64> = short_term.iter().filter_map(|&z| loudness_from_energy(z)).collect();
    report.short_term_max_lufs = short_loudness.iter().copied().reduce(f64::max);

    // Ungated mean over all momentary blocks (silent blocks contribute zero energy).
    if !momentary.is_empty() {
        let mean_all = momentary.iter().sum::<f64>() / momentary.len() as f64;
        report.ungated_lufs = loudness_from_energy(mean_all);
    }

    // Integrated loudness with absolute (-70 LUFS) and relative (-10 LU) gates.
    let abs_gated: Vec<f64> = momentary
        .iter()
        .zip(momentary_loudness.iter())
        .filter(|(_, &l)| l > ABSOLUTE_GATE_LUFS)
        .map(|(&z, _)| z)
        .collect();
    if abs_gated.is_empty() {
        report.notes.push(format!(
            "no 400 ms block exceeds the absolute gate ({ABSOLUTE_GATE_LUFS} LUFS)"
        ));
        return report;
    }
    let mean_abs = abs_gated.iter().sum::<f64>() / abs_gated.len() as f64;
    let relative_gate = match loudness_from_energy(mean_abs) {
        Some(l) => l + RELATIVE_GATE_LU,
        None => return report,
    };
    report.relative_gate_lufs = Some(relative_gate);

    let mut gated_sum = 0.0f64;
    let mut gated_count = 0usize;
    for (&z, &l) in momentary.iter().zip(momentary_loudness.iter()) {
        if l > ABSOLUTE_GATE_LUFS && l > relative_gate {
            gated_sum += z;
            gated_count += 1;
        }
    }
    report.gated_blocks = gated_count;
    if gated_count == 0 {
        report.notes.push("no block passed the relative gate".into());
        return report;
    }
    report.integrated_lufs = loudness_from_energy(gated_sum / gated_count as f64);
    report
}

/// Decode a RIFF/WAVE byte buffer (PCM 8/16/24/32-bit, IEEE float 32/64-bit) and
/// analyze it. Returns an error for non-WAV data or unsupported encodings.
pub fn analyze_wav(bytes: &[u8]) -> Result<LoudnessReport, String> {
    let info = wav::probe_wav(bytes)?;
    if info.channels == 0 || info.sample_rate == 0 {
        return Err(format!(
            "unsupported WAV format: channels={}, sample rate={}",
            info.channels, info.sample_rate
        ));
    }
    let (start, end) = wav::chunk_span(bytes, b"data").ok_or("missing data chunk")?;
    let data = &bytes[start..end];
    let channels = info.channels as usize;
    let bits = info.bits_per_sample as usize;
    let bytes_per_sample = bits.div_ceil(8);
    if bytes_per_sample == 0 {
        return Err("unsupported WAV bit depth: 0".into());
    }
    let frame_bytes = channels * bytes_per_sample;
    let frames = data.len() / frame_bytes;
    let sample_count = frames * channels;
    let mut pcm: Vec<f32> = Vec::with_capacity(sample_count);

    match info.format_tag {
        1 | 0xFFFE => match bits {
            8 => pcm.extend(data[..sample_count].iter().map(|&b| (b as f32 - 128.0) / 128.0)),
            16 => pcm.extend(data[..sample_count * 2].chunks_exact(2).map(|c| {
                i16::from_le_bytes([c[0], c[1]]) as f32 / 32768.0
            })),
            24 => pcm.extend(data[..sample_count * 3].chunks_exact(3).map(|c| {
                let v = i32::from_le_bytes([0, c[0], c[1], c[2]]) >> 8;
                v as f32 / 8_388_608.0
            })),
            32 => pcm.extend(data[..sample_count * 4].chunks_exact(4).map(|c| {
                i32::from_le_bytes([c[0], c[1], c[2], c[3]]) as f32 / 2_147_483_648.0
            })),
            other => {
                return Err(format!(
                    "unsupported PCM bit depth: {other} (supported: 8, 16, 24, 32)"
                ))
            }
        },
        3 => match bits {
            32 => pcm.extend(data[..sample_count * 4].chunks_exact(4).map(|c| {
                f32::from_le_bytes([c[0], c[1], c[2], c[3]])
            })),
            64 => pcm.extend(data[..sample_count * 8].chunks_exact(8).map(|c| {
                f64::from_le_bytes([c[0], c[1], c[2], c[3], c[4], c[5], c[6], c[7]]) as f32
            })),
            other => return Err(format!("unsupported IEEE float bit depth: {other} (supported: 32, 64)")),
        },
        tag => {
            return Err(format!(
                "unsupported WAV format tag {tag} (supported: 1 PCM, 3 IEEE float, 0xFFFE extensible)"
            ))
        }
    }
    Ok(analyze_pcm(&pcm, channels, info.sample_rate))
}
