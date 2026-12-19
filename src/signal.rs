//! Test signal generator for the New Test Signal dialog and `POST /api/test-signal`.
//!
//! Frames are rendered natively in Rust (base pattern + frame counter, moving
//! rectangle, noise, random rectangles, picture-properties panel and burned-in
//! timecode text) and encoded through the optional FFmpeg bridge (`libx264` +
//! `aac`) into MP4/MOV or MPEG-TS. PCM WAV output is written natively with no
//! external process, so audio-only signals work without FFmpeg installed.
use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

static SIG_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// Validation / generation error with its HTTP status mapping.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SignalError {
    /// 400 — the request or one of its fields is invalid.
    Invalid(String),
    /// 422 — the signal was valid but FFmpeg could not be run or failed.
    Encode(String),
}

impl SignalError {
    pub fn status(&self) -> u16 {
        match self {
            SignalError::Invalid(_) => 400,
            SignalError::Encode(_) => 422,
        }
    }
    pub fn message(&self) -> &str {
        match self {
            SignalError::Invalid(m) | SignalError::Encode(m) => m,
        }
    }
}

fn inv(msg: impl Into<String>) -> SignalError {
    SignalError::Invalid(msg.into())
}

pub const FRAME_RATES: [f64; 8] = [23.976, 24.0, 25.0, 29.97, 30.0, 50.0, 59.94, 60.0];
pub const PIXEL_FORMATS: [&str; 3] = ["yuv420p", "yuv422p", "yuv444p"];
pub const FIELD_ORDERS: [&str; 3] = ["progressive", "tff", "bff"];
pub const COLOR_SPACES: [&str; 3] = ["bt709", "bt601", "bt2020"];
pub const RANGES: [&str; 2] = ["limited", "full"];
pub const TRANSFERS: [&str; 4] = ["bt709", "srgb", "smpte2084", "arib-std-b67"];
pub const BASE_PATTERNS: [&str; 4] = ["bars", "gradient", "checker", "solid"];
pub const OVERLAYS: [&str; 7] = [
    "frame_counter",
    "moving_rectangle",
    "noise",
    "random_rectangles",
    "picture_properties",
    "timecode",
    "qr",
];
pub const SAMPLE_RATES: [u32; 8] = [8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000];
pub const AUDIO_FORMATS: [&str; 3] = ["pcm_s16le", "pcm_s24le", "pcm_f32le"];
pub const AUDIO_CONTENTS: [&str; 4] = ["tone", "sweep", "silence", "noise"];
pub const MAX_DURATION_SECS: f64 = 600.0;
pub const MAX_OUTPUT_BYTES: u64 = 512 * 1024 * 1024;

#[derive(Debug, Clone)]
struct AudioSpec {
    include: bool,
    sample_rate: u32,
    format: String,
    channels: u16,
    content: String,
    tone_hz: f64,
    attenuation_db: f64,
}

#[derive(Debug, Clone)]
struct VideoSpec {
    width: u32,
    height: u32,
    fps: f64,
    fps_num: u32,
    fps_den: u32,
    pixel_format: String,
    field_order: String,
    par_h: u32,
    par_v: u32,
    color_space: String,
    range: String,
    transfer: String,
    base_pattern: String,
    matte: [u8; 3],
    overlays: Vec<String>,
    burn_in: String,
    qr_ecc: crate::qr::QrEcc,
}

#[derive(Debug, Clone)]
struct DurationSpec {
    total_frames: u64,
    duration_ms: u64,
}

#[derive(Debug, Clone)]
struct TestSignalSpec {
    pub output: String,
    pub container: String,
    pub video: VideoSpec,
    pub audio: AudioSpec,
    pub duration: DurationSpec,
}

fn get_u64(obj: &serde_json::Map<String, Value>, key: &str, default: u64) -> Result<u64, SignalError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64))
            .ok_or_else(|| inv(format!("{key} must be a non-negative whole number"))),
        Some(Value::String(s)) => s
            .trim()
            .parse::<u64>()
            .map_err(|_| inv(format!("{key} must be a non-negative whole number"))),
        Some(_) => Err(inv(format!("{key} must be a non-negative whole number"))),
    }
}

fn get_f64(obj: &serde_json::Map<String, Value>, key: &str, default: f64) -> Result<f64, SignalError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|f| f.is_finite())
            .ok_or_else(|| inv(format!("{key} must be a finite number"))),
        Some(Value::String(s)) => s
            .trim()
            .parse::<f64>()
            .ok()
            .filter(|f| f.is_finite())
            .ok_or_else(|| inv(format!("{key} must be a finite number"))),
        Some(_) => Err(inv(format!("{key} must be a finite number"))),
    }
}

fn get_str(obj: &serde_json::Map<String, Value>, key: &str, default: &str) -> Result<String, SignalError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default.to_string()),
        Some(Value::String(s)) => Ok(s.trim().to_string()),
        Some(_) => Err(inv(format!("{key} must be a string"))),
    }
}

fn get_bool(obj: &serde_json::Map<String, Value>, key: &str, default: bool) -> Result<bool, SignalError> {
    match obj.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(_) => Err(inv(format!("{key} must be a boolean"))),
    }
}

fn parse_hex_color(raw: &str) -> Option<[u8; 3]> {
    let s = raw.trim().trim_start_matches('#');
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let r = u8::from_str_radix(&s[0..2], 16).ok()?;
    let g = u8::from_str_radix(&s[2..4], 16).ok()?;
    let b = u8::from_str_radix(&s[4..6], 16).ok()?;
    Some([r, g, b])
}

fn parse_rational(raw: &str, what: &str, max: u32) -> Result<(u32, u32), SignalError> {
    let (a, b) = raw
        .split_once(':')
        .or_else(|| raw.split_once('/'))
        .ok_or_else(|| inv(format!("{what} must look like \"h:v\" (two positive whole numbers)")))?;
    let n: u32 = a
        .trim()
        .parse()
        .ok()
        .filter(|v| *v >= 1 && *v <= max)
        .ok_or_else(|| inv(format!("{what} numerator must be between 1 and {max}")))?;
    let d: u32 = b
        .trim()
        .parse()
        .ok()
        .filter(|v| *v >= 1 && *v <= max)
        .ok_or_else(|| inv(format!("{what} denominator must be between 1 and {max}")))?;
    Ok((n, d))
}

/// Validate and normalise a `/api/test-signal` request body.
fn parse_spec(spec: &Value) -> Result<TestSignalSpec, SignalError> {
    let root = spec.as_object().ok_or_else(|| inv("request body must be a JSON object"))?;
    let output = root
        .get("output")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .ok_or_else(|| inv("output is required"))?;
    if output.contains('\0') {
        return Err(inv("output must not contain NUL bytes"));
    }
    let ext = std::path::Path::new(output)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    let container = match ext.as_str() {
        "mp4" | "m4v" | "mov" => "mp4",
        "ts" | "m2ts" | "mts" => "mpegts",
        "wav" => "wav",
        _ => {
            return Err(inv(
                "output must end in .mp4, .mov, .ts, .m2ts or .wav",
            ))
        }
    };

    let empty = serde_json::Map::new();
    // -------- video --------
    let vobj = match root.get("video") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(o)) => o,
        Some(_) => return Err(inv("video must be an object")),
    };
    let width = get_u64(vobj, "width", 1280)?;
    let height = get_u64(vobj, "height", 720)?;
    if !(16..=7680).contains(&width) || width % 2 != 0 {
        return Err(inv("video.width must be an even number between 16 and 7680"));
    }
    if !(16..=4320).contains(&height) || height % 2 != 0 {
        return Err(inv("video.height must be an even number between 16 and 4320"));
    }
    let fps = get_f64(vobj, "frame_rate", 25.0)?;
    let matched = FRAME_RATES
        .iter()
        .copied()
        .find(|r| (r - fps).abs() < 0.001)
        .ok_or_else(|| inv("video.frame_rate must be one of 23.976, 24, 25, 29.97, 30, 50, 59.94, 60"))?;
    let (fps_num, fps_den) = match matched {
        f if (f - 23.976).abs() < 0.001 => (24000, 1001),
        f if (f - 29.97).abs() < 0.001 => (30000, 1001),
        f if (f - 59.94).abs() < 0.001 => (60000, 1001),
        f => (f.round() as u32, 1),
    };
    let pixel_format = get_str(vobj, "pixel_format", "yuv420p")?;
    if !PIXEL_FORMATS.contains(&pixel_format.as_str()) {
        return Err(inv("video.pixel_format must be yuv420p, yuv422p or yuv444p"));
    }
    let field_order = get_str(vobj, "field_order", "progressive")?;
    if !FIELD_ORDERS.contains(&field_order.as_str()) {
        return Err(inv("video.field_order must be progressive, tff or bff"));
    }
    let (par_h, par_v) = match vobj.get("pixel_aspect_ratio") {
        None | Some(Value::Null) => (1, 1),
        Some(Value::String(s)) => parse_rational(s, "video.pixel_aspect_ratio", 1000)?,
        Some(Value::Object(o)) => {
            let h = get_u64(o, "h", 1)?;
            let v = get_u64(o, "v", 1)?;
            if !(1..=1000).contains(&h) || !(1..=1000).contains(&v) {
                return Err(inv("video.pixel_aspect_ratio must use positive whole numbers up to 1000"));
            }
            (h as u32, v as u32)
        }
        Some(_) => return Err(inv("video.pixel_aspect_ratio must be \"h:v\"")),
    };
    let color_space = get_str(vobj, "color_space", "bt709")?;
    if !COLOR_SPACES.contains(&color_space.as_str()) {
        return Err(inv("video.color_space must be bt709, bt601 or bt2020"));
    }
    let range = get_str(vobj, "range", "limited")?;
    if !RANGES.contains(&range.as_str()) {
        return Err(inv("video.range must be limited or full"));
    }
    let transfer = get_str(vobj, "transfer", "bt709")?;
    let transfer = match transfer.as_str() {
        "bt709" | "sdr" => "bt709".to_string(),
        "srgb" => "srgb".to_string(),
        "smpte2084" | "pq" => "smpte2084".to_string(),
        "arib-std-b67" | "hlg" => "arib-std-b67".to_string(),
        _ => return Err(inv("video.transfer must be bt709, srgb, smpte2084 or arib-std-b67")),
    };
    let base_pattern = get_str(vobj, "base_pattern", "bars")?;
    if !BASE_PATTERNS.contains(&base_pattern.as_str()) {
        return Err(inv("video.base_pattern must be bars, gradient, checker or solid"));
    }
    let matte_raw = get_str(vobj, "matte", "#101820")?;
    let matte = parse_hex_color(&matte_raw)
        .ok_or_else(|| inv("video.matte must be a hex colour like #101820"))?;
    let mut overlays: Vec<String> = Vec::new();
    match vobj.get("overlays") {
        None | Some(Value::Null) => {}
        Some(Value::Array(items)) => {
            for (i, item) in items.iter().enumerate() {
                let name = item
                    .as_str()
                    .ok_or_else(|| inv(format!("video.overlays[{i}] must be a string")))?;
                if !OVERLAYS.contains(&name) {
                    return Err(inv(format!(
                        "video.overlays[{i}] must be one of {}",
                        OVERLAYS.join(", ")
                    )));
                }
                if !overlays.iter().any(|o| o == name) {
                    overlays.push(name.to_string());
                }
            }
        }
        Some(_) => return Err(inv("video.overlays must be an array of overlay names")),
    }
    let burn_in = get_str(vobj, "burn_in", "")?;
    if burn_in.chars().count() > 32 {
        return Err(inv("video.burn_in must be 32 characters or fewer"));
    }
    if burn_in.chars().any(|c| !c.is_ascii() || c.is_ascii_control()) {
        return Err(inv("video.burn_in must contain printable ASCII characters"));
    }
    let qr_ecc_raw = get_str(vobj, "qr_ecc", "l")?;
    let qr_ecc = crate::qr::QrEcc::parse(&qr_ecc_raw)
        .ok_or_else(|| inv("video.qr_ecc must be l, m, q or h"))?;

    // -------- audio --------
    let aobj = match root.get("audio") {
        None | Some(Value::Null) => &empty,
        Some(Value::Object(o)) => o,
        Some(_) => return Err(inv("audio must be an object")),
    };
    let include = get_bool(aobj, "include", true)?;
    let sample_rate = get_u64(aobj, "sample_rate", 48000)?;
    if !SAMPLE_RATES.contains(&(sample_rate as u32)) || sample_rate > u32::MAX as u64 {
        return Err(inv("audio.sample_rate must be one of 8000, 11025, 16000, 22050, 32000, 44100, 48000, 96000"));
    }
    let aformat = get_str(aobj, "format", "pcm_s16le")?;
    if !AUDIO_FORMATS.contains(&aformat.as_str()) {
        return Err(inv("audio.format must be pcm_s16le, pcm_s24le or pcm_f32le"));
    }
    let channels = get_u64(aobj, "channels", 2)?;
    if !(1..=8).contains(&channels) {
        return Err(inv("audio.channels must be between 1 and 8"));
    }
    let content = get_str(aobj, "content", "tone")?;
    if !AUDIO_CONTENTS.contains(&content.as_str()) {
        return Err(inv("audio.content must be tone, sweep, silence or noise"));
    }
    let tone_hz = get_f64(aobj, "tone_frequency", 1000.0)?;
    if !(20.0..=20000.0).contains(&tone_hz) {
        return Err(inv("audio.tone_frequency must be between 20 and 20000 Hz"));
    }
    let attenuation_db = get_f64(aobj, "attenuation_db", 6.0)?;
    if !(0.0..=60.0).contains(&attenuation_db) {
        return Err(inv("audio.attenuation_db must be between 0 and 60 dB"));
    }
    if container == "wav" && !include {
        return Err(inv("audio.include must be true for WAV output"));
    }

    // -------- duration --------
    let dobj = match root.get("duration") {
        Some(Value::Object(o)) => o,
        _ => return Err(inv("duration is required")),
    };
    let hours = get_u64(dobj, "hours", 0)?;
    let minutes = get_u64(dobj, "minutes", 0)?;
    let seconds = get_u64(dobj, "seconds", 0)?;
    let frames = get_u64(dobj, "frames", 0)?;
    if hours > 23 {
        return Err(inv("duration.hours must be between 0 and 23"));
    }
    if minutes > 59 {
        return Err(inv("duration.minutes must be between 0 and 59"));
    }
    if seconds > 59 {
        return Err(inv("duration.seconds must be between 0 and 59"));
    }
    if frames > 999 {
        return Err(inv("duration.frames must be between 0 and 999"));
    }
    let base_secs = hours * 3600 + minutes * 60 + seconds;
    let total_secs = base_secs as f64 + frames as f64 / fps;
    let total_frames = (base_secs as f64 * fps).round() as u64 + frames;
    if total_frames == 0 {
        return Err(inv("duration must be at least one frame"));
    }
    if total_secs > MAX_DURATION_SECS {
        return Err(inv(format!(
            "duration must not exceed {MAX_DURATION_SECS:.0} seconds"
        )));
    }
    let duration_ms = (total_frames as f64 * 1000.0 / fps).round() as u64;

    Ok(TestSignalSpec {
        output: output.to_string(),
        container: container.to_string(),
        video: VideoSpec {
            width: width as u32,
            height: height as u32,
            fps: matched,
            fps_num,
            fps_den,
            pixel_format,
            field_order,
            par_h,
            par_v,
            color_space,
            range,
            transfer,
            base_pattern,
            matte,
            overlays,
            burn_in,
            qr_ecc,
        },
        audio: AudioSpec {
            include,
            sample_rate: sample_rate as u32,
            format: aformat,
            channels: channels as u16,
            content,
            tone_hz,
            attenuation_db,
        },
        duration: DurationSpec {
            total_frames,
            duration_ms,
        },
    })
}

/* --------------------------------------------------------------- audio PCM */

fn write_sample(out: &mut Vec<u8>, format: &str, sample: f64) {
    let s = sample.clamp(-1.0, 1.0);
    match format {
        "pcm_s24le" => {
            let v = (s * 8_388_607.0).round() as i32;
            let b = v.to_le_bytes();
            out.extend_from_slice(&b[0..3]);
        }
        "pcm_f32le" => out.extend_from_slice(&(s as f32).to_le_bytes()),
        _ => {
            let v = (s * 32_767.0).round() as i16;
            out.extend_from_slice(&v.to_le_bytes());
        }
    }
}

/// Deterministic white-noise sample in -1..1 from a sample index.
fn noise_sample(index: u64) -> f64 {
    let mut x = index.wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ 0xD1B5_4A32_D192_ED03;
    x ^= x >> 30;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    let unit = (x >> 11) as f64 / (1u64 << 53) as f64; // 0..1
    unit * 2.0 - 1.0
}

fn audio_sample(spec: &AudioSpec, n: u64, sample_rate: u32) -> f64 {
    let amp = 10f64.powf(-spec.attenuation_db / 20.0);
    let t = n as f64 / sample_rate as f64;
    match spec.content.as_str() {
        "silence" => 0.0,
        "noise" => amp * noise_sample(n),
        "sweep" => {
            let f0 = 100.0f64;
            let f1 = spec.tone_hz.clamp(200.0, 16000.0);
            let k = (f1 / f0).ln();
            // Linear-in-log frequency chirp with a 1 s sweep period.
            let period = 1.0f64;
            let u = (t % period) / period;
            let phase = 2.0 * std::f64::consts::PI * f0 * period / k * ((f1 / f0).powf(u) - 1.0);
            amp * 0.8 * phase.sin()
        }
        _ => {
            let phase = 2.0 * std::f64::consts::PI * spec.tone_hz * t;
            amp * 0.8 * phase.sin()
        }
    }
}

/// Write a PCM WAV file for `spec` spanning `total_frames` video frames (or the
/// exact `seconds` when `total_frames == 0`).
fn write_wav(path: &std::path::Path, spec: &TestSignalSpec, total_frames: u64, exact_seconds: Option<f64>) -> Result<u64, SignalError> {
    let sr = spec.audio.sample_rate;
    let channels = spec.audio.channels as u64;
    let bytes_per_sample: u64 = match spec.audio.format.as_str() {
        "pcm_f32le" => 4,
        "pcm_s24le" => 3,
        _ => 2,
    };
    let frames = match exact_seconds {
        Some(secs) => ((secs * sr as f64).round() as u64).max(1),
        None => ((total_frames as f64 / spec.video.fps * sr as f64).round() as u64).max(1),
    };
    // Cap audio data so a long signal cannot allocate unbounded memory.
    let data_bytes = frames
        .checked_mul(channels)
        .and_then(|v| v.checked_mul(bytes_per_sample))
        .ok_or_else(|| inv("audio duration is too large"))?;
    if data_bytes > 256 * 1024 * 1024 {
        return Err(inv("audio payload is too large (over 256 MiB)"));
    }
    let mut data = Vec::with_capacity(data_bytes as usize);
    for n in 0..frames {
        let s = audio_sample(&spec.audio, n, sr);
        for _ in 0..channels {
            write_sample(&mut data, &spec.audio.format, s);
        }
    }
    let format_tag: u16 = if spec.audio.format == "pcm_f32le" { 3 } else { 1 };
    let block_align = (channels * bytes_per_sample) as u16;
    let byte_rate = sr * block_align as u32;
    let bits = (bytes_per_sample * 8) as u16;
    let data_len = data.len() as u32;
    let mut out = Vec::with_capacity(44 + data.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&format_tag.to_le_bytes());
    out.extend_from_slice(&(channels as u16).to_le_bytes());
    out.extend_from_slice(&sr.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(&data);
    if let Some(parent) = path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| SignalError::Encode(format!("cannot create {}: {e}", parent.display())))?;
        }
    }
    std::fs::write(path, &out)
        .map_err(|e| SignalError::Encode(format!("cannot write {}: {e}", path.display())))?;
    Ok(frames)
}

/* ---------------------------------------------------------- frame renderer */

/// 5x7 pixel font (rows top to bottom, bits 4..0 left to right).
fn glyph(c: char) -> Option<[u8; 7]> {
    let g = match c.to_ascii_uppercase() {
        '0' => [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x0E, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'D' => [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'F' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
        'G' => [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0F],
        'H' => [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'J' => [0x07, 0x02, 0x02, 0x02, 0x02, 0x12, 0x0C],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'P' => [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
        'Q' => [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'T' => [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'V' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
        'W' => [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
        'X' => [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
        'Y' => [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
        'Z' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
        '.' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
        ':' => [0x00, 0x0C, 0x0C, 0x00, 0x0C, 0x0C, 0x00],
        '-' => [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '/' => [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
        '_' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
        '=' => [0x00, 0x1F, 0x00, 0x1F, 0x00, 0x00, 0x00],
        '+' => [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
        '(' => [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
        ')' => [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
        '%' => [0x19, 0x1A, 0x02, 0x04, 0x08, 0x0B, 0x13],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08],
        ' ' => [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00],
        _ => return None,
    };
    Some(g)
}

fn fill_rect(buf: &mut [u8], w: usize, h: usize, x0: i64, y0: i64, rw: i64, rh: i64, rgb: [u8; 3]) {
    let xa = x0.max(0) as usize;
    let ya = y0.max(0) as usize;
    let xb = (x0 + rw).min(w as i64).max(0) as usize;
    let yb = (y0 + rh).min(h as i64).max(0) as usize;
    for y in ya..yb {
        let row = y * w * 3;
        for x in xa..xb {
            let p = row + x * 3;
            buf[p] = rgb[0];
            buf[p + 1] = rgb[1];
            buf[p + 2] = rgb[2];
        }
    }
}

fn draw_text(buf: &mut [u8], w: usize, h: usize, text: &str, x: i64, y: i64, scale: i64, rgb: [u8; 3], bg: Option<[u8; 3]>) {
    let chars: Vec<char> = text.chars().collect();
    if chars.is_empty() || scale <= 0 {
        return;
    }
    let char_w = 6 * scale;
    let block_w = char_w * chars.len() as i64;
    let block_h = 7 * scale;
    if let Some(b) = bg {
        let pad = scale;
        fill_rect(buf, w, h, x - pad, y - pad, block_w + pad * 2, block_h + pad * 2, b);
    }
    for (i, ch) in chars.iter().enumerate() {
        let Some(rows) = glyph(*ch) else { continue };
        let cx = x + i as i64 * char_w;
        for (ry, bits) in rows.iter().enumerate() {
            for rx in 0..5 {
                if bits & (1 << (4 - rx)) != 0 {
                    fill_rect(buf, w, h, cx + rx as i64 * scale, y + ry as i64 * scale, scale, scale, rgb);
                }
            }
        }
    }
}

fn text_scale(w: usize, h: usize) -> i64 {
    let base = (w.min(h) / 180).max(1) as i64;
    base.min(6)
}

fn format_tc(frames: u64, fps: f64) -> String {
    let fps_int = fps.round().max(1.0) as u64;
    let ff = frames % fps_int;
    let total_secs = frames / fps_int;
    let s = total_secs % 60;
    let m = (total_secs / 60) % 60;
    let hh = (total_secs / 3600) % 24;
    format!("{hh:02}:{m:02}:{s:02}:{ff:02}")
}

fn level_name(transfer: &str) -> &'static str {
    match transfer {
        "smpte2084" => "PQ",
        "arib-std-b67" => "HLG",
        "srgb" => "SRGB",
        _ => "SDR",
    }
}

/// Render one RGB24 frame of the test signal into `buf`.
fn render_frame(buf: &mut [u8], spec: &TestSignalSpec, frame_index: u64) {
    let v = &spec.video;
    let w = v.width as usize;
    let h = v.height as usize;
    let matte = v.matte;
    let total_frames = spec.duration.total_frames.max(1);
    let t = frame_index as f64 / v.fps;

    // Base pattern.
    match v.base_pattern.as_str() {
        "solid" => {
            for p in buf.chunks_exact_mut(3) {
                p[0] = matte[0];
                p[1] = matte[1];
                p[2] = matte[2];
            }
        }
        "checker" => {
            let cell = (w.min(h) / 8).max(8);
            for y in 0..h {
                for x in 0..w {
                    let on = ((x / cell) + (y / cell)) % 2 == 0;
                    let p = (y * w + x) * 3;
                    let c = if on { [235, 235, 235] } else { matte };
                    buf[p] = c[0];
                    buf[p + 1] = c[1];
                    buf[p + 2] = c[2];
                }
            }
        }
        "gradient" => {
            for y in 0..h {
                let fy = y as f64 / (h.max(1) - 1).max(1) as f64;
                for x in 0..w {
                    let fx = x as f64 / (w.max(1) - 1).max(1) as f64;
                    let p = (y * w + x) * 3;
                    let r = (fx * 235.0 * (1.0 - 0.5 * fy) + matte[0] as f64 * 0.2).min(255.0) as u8;
                    let g = (fy * 235.0 * (1.0 - 0.5 * fx) + matte[1] as f64 * 0.2).min(255.0) as u8;
                    let b = ((1.0 - fx) * 235.0 * fy + matte[2] as f64 * 0.2).min(255.0) as u8;
                    buf[p] = r;
                    buf[p + 1] = g;
                    buf[p + 2] = b;
                }
            }
        }
        _ => {
            // Colour bars: 7 vertical bars over 75%, grayscale steps below.
            const BARS: [[u8; 3]; 7] = [
                [235, 235, 235],
                [235, 235, 16],
                [16, 235, 235],
                [16, 235, 16],
                [235, 16, 235],
                [235, 16, 16],
                [16, 16, 235],
            ];
            let split = (h * 3) / 4;
            for y in 0..h {
                for x in 0..w {
                    let rgb = if y < split {
                        BARS[(x * BARS.len() / w.max(1)).min(BARS.len() - 1)]
                    } else {
                        let step = (x * 8 / w.max(1)).min(7);
                        let val = (16 + step * 31) as u8;
                        [val, val, val]
                    };
                    let p = (y * w + x) * 3;
                    buf[p] = rgb[0];
                    buf[p + 1] = rgb[1];
                    buf[p + 2] = rgb[2];
                }
            }
        }
    }

    let has = |name: &str| v.overlays.iter().any(|o| o == name);
    let scale = text_scale(w, h);

    if has("noise") {
        // Deterministic sparse luminance noise over a grid of pixels.
        let step = 5usize;
        let count = (w / step) * (h / step);
        for i in 0..count as u64 {
            let n = noise_sample(frame_index.wrapping_mul(1_000_003).wrapping_add(i));
            let cell = (i as usize).wrapping_mul(step);
            let row = cell / (w / step + 1);
            let col = cell % (w / step + 1);
            let x = col * step;
            let y = row * step;
            if x >= w || y >= h {
                continue;
            }
            let p = (y * w + x) * 3;
            let delta = (n * 90.0) as i32;
            for c in 0..3 {
                buf[p + c] = (buf[p + c] as i32 + delta).clamp(0, 255) as u8;
            }
        }
    }

    if has("random_rectangles") {
        let mut seed = frame_index.wrapping_mul(0x2545_F491_4F6C_DD1D) ^ 0x9E37_79B9_7F4A_7C15;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for _ in 0..8 {
            let rw = (w as i64 / 10).max(4) + (next() % (w as u64 / 6).max(1)) as i64;
            let rh = (h as i64 / 10).max(4) + (next() % (h as u64 / 6).max(1)) as i64;
            let x = (next() % w.max(1) as u64) as i64;
            let y = (next() % h.max(1) as u64) as i64;
            let rgb = [(next() & 0xFF) as u8, (next() & 0xFF) as u8, (next() & 0xFF) as u8];
            fill_rect(buf, w, h, x, y, rw, rh, rgb);
        }
    }

    if has("moving_rectangle") {
        let rw = (w as i64 / 8).max(8);
        let rh = (h as i64 / 8).max(8);
        let span_x = (w as i64 - rw).max(1);
        let span_y = (h as i64 - rh).max(1);
        // Ping-pong across the frame: 4 second horizontal, 2 second vertical cycle.
        let px = t * span_x as f64 / 4.0;
        let py = t * span_y as f64 / 2.0;
        let tri = |u: f64| -> i64 {
            let m = u.rem_euclid(2.0);
            let k = if m <= 1.0 { m } else { 2.0 - m };
            (k * 1_000.0) as i64
        };
        let x = (span_x * tri(px / span_x.max(1) as f64).min(1000) / 1000).clamp(0, span_x);
        let y = (span_y * tri(py / span_y.max(1) as f64).min(1000) / 1000).clamp(0, span_y);
        fill_rect(buf, w, h, x - 2, y - 2, rw + 4, rh + 4, [0, 0, 0]);
        fill_rect(buf, w, h, x, y, rw, rh, [255, 255, 255]);
    }

    let tc = format_tc(frame_index, v.fps);

    if has("frame_counter") {
        let label = format!("F {frame_index:06}");
        draw_text(buf, w, h, &label, scale * 2, scale * 2, scale, [255, 255, 255], Some([0, 0, 0]));
    }
    if has("timecode") {
        let label = format!("TC {tc}");
        draw_text(buf, w, h, &label, scale * 2, scale * (2 + 7 + 2), scale, [255, 230, 120], Some([0, 0, 0]));
    }
    if has("picture_properties") {
        let lines = [
            "OPENSIGHT TEST SIGNAL".to_string(),
            format!("{}X{} {:.3} FPS", v.width, v.height, v.fps),
            format!(
                "{} {} {} {}",
                v.pixel_format.to_uppercase(),
                v.color_space.to_uppercase(),
                v.range.to_uppercase(),
                level_name(&v.transfer)
            ),
            format!("PAR {}:{} {}", v.par_h, v.par_v, v.field_order.to_uppercase()),
            format!("FRAME {frame_index}/{total_frames} TC {tc}"),
        ];
        let panel_scale = (scale * 3 / 4).max(1);
        let line_h = panel_scale * 8;
        let panel_w = (lines.iter().map(|l| l.chars().count()).max().unwrap_or(0) as i64) * panel_scale * 6 + panel_scale * 4;
        let panel_h = line_h * lines.len() as i64 + panel_scale * 4;
        let x = scale * 2;
        let y = (h as i64 - panel_h - scale * 4).max(scale * 2);
        fill_rect(buf, w, h, x - panel_scale, y - panel_scale, panel_w + panel_scale * 2, panel_h + panel_scale * 2, matte);
        for (i, line) in lines.iter().enumerate() {
            draw_text(buf, w, h, line, x + panel_scale, y + panel_scale + i as i64 * line_h, panel_scale, [235, 240, 245], None);
        }
    }
    if has("qr") {
        // Standards-compliant QR (byte mode, ECC level from the dialog) carrying
        // the signal identity, burned-in timecode and frame counter, so every
        // frame gets its own payload/matrix.
        let payload = format!("OPENSIGHT {tc} F{frame_index:06}");
        if let Ok(qr) = crate::qr::encode_qr_options(&payload, v.qr_ecc, None, None, Some(false)) {
            let quiet = 4usize; // quiet zone in modules (ISO/IEC 18004)
            let span = qr.size + quiet * 2;
            let max_w = (w / 3).max(span) as i64;
            let max_h = (h / 2).max(span) as i64;
            let module_px = (max_w / span as i64).min(max_h / span as i64).max(1);
            let total = span as i64 * module_px;
            if total <= w as i64 && total <= h as i64 {
                let margin = (scale * 2).max(2);
                let x0 = (w as i64 - total - margin).max(0);
                let y0 = margin.min(h as i64 - total).max(0);
                // White quiet zone and light modules.
                fill_rect(buf, w, h, x0, y0, total, total, [255, 255, 255]);
                for my in 0..qr.size {
                    for mx in 0..qr.size {
                        if qr.is_dark(mx, my) {
                            let px = x0 + (quiet + mx) as i64 * module_px;
                            let py = y0 + (quiet + my) as i64 * module_px;
                            fill_rect(buf, w, h, px, py, module_px, module_px, [0, 0, 0]);
                        }
                    }
                }
            }
        }
    }
    if !v.burn_in.is_empty() {
        let text = v.burn_in.to_uppercase();
        let tw = text.chars().count() as i64 * 6 * scale;
        let x = ((w as i64 - tw) / 2).max(0);
        let y = (h as i64 - 8 * scale - scale * 2).max(0);
        draw_text(buf, w, h, &text, x, y, scale, [0, 0, 0], Some([255, 255, 255]));
    }
}

/* ---------------------------------------------------------------- encoding */

fn ffmpeg_color_args(v: &VideoSpec) -> Vec<String> {
    let (primaries, matrix) = match v.color_space.as_str() {
        "bt601" => ("smpte170m", "smpte170m"),
        "bt2020" => ("bt2020", "bt2020nc"),
        _ => ("bt709", "bt709"),
    };
    let trc = match v.transfer.as_str() {
        "srgb" => "iec61966-2-1",
        "smpte2084" => "smpte2084",
        "arib-std-b67" => "arib-std-b67",
        _ => "bt709",
    };
    let range = if v.range == "full" { "pc" } else { "tv" };
    vec![
        "-color_primaries".into(), primaries.into(),
        "-color_trc".into(), trc.into(),
        "-colorspace".into(), matrix.into(),
        "-color_range".into(), range.into(),
    ]
}

fn temp_wav_path() -> std::path::PathBuf {
    let seq = SIG_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("opensight_signal_{}_{}.wav", std::process::id(), seq))
}

/// Generate the signal described by `spec` and write it to `spec.output`.
pub fn generate(spec_value: &Value) -> Result<Value, SignalError> {
    let spec = parse_spec(spec_value)?;
    let out_path = std::path::Path::new(&spec.output);
    let v = &spec.video;
    let overlays: Vec<String> = v.overlays.clone();

    if spec.container == "wav" {
        if let Some(parent) = out_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| SignalError::Encode(format!("cannot create {}: {e}", parent.display())))?;
            }
        }
        let seconds = spec.duration.total_frames as f64 / v.fps;
        let frames = write_wav(out_path, &spec, spec.duration.total_frames, Some(seconds))?;
        let size = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
        if size > MAX_OUTPUT_BYTES {
            let _ = std::fs::remove_file(out_path);
            return Err(SignalError::Encode("generated output exceeds 512 MiB".into()));
        }
        return Ok(json!({
            "kind": "test signal",
            "output": spec.output,
            "container": "wav",
            "size": size,
            "frames": 0,
            "audio_frames": frames,
            "duration_ms": spec.duration.duration_ms,
            "video": Value::Null,
            "audio": {
                "included": true,
                "sample_rate": spec.audio.sample_rate,
                "format": spec.audio.format,
                "channels": spec.audio.channels,
                "content": spec.audio.content,
                "tone_frequency": spec.audio.tone_hz,
                "attenuation_db": spec.audio.attenuation_db,
                "samples": frames,
            },
            "overlays": overlays,
        }));
    }

    // -------- video containers through FFmpeg --------
    if let Some(parent) = out_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)
                .map_err(|e| SignalError::Encode(format!("cannot create {}: {e}", parent.display())))?;
        }
    }
    let total_frames = spec.duration.total_frames;
    let mut wav_path: Option<std::path::PathBuf> = None;
    if spec.audio.include {
        let p = temp_wav_path();
        write_wav(&p, &spec, total_frames, None)?;
        wav_path = Some(p);
    }
    let threads = crate::hwaccel::default_threads().max(1);
    let _slot = crate::hwaccel::acquire_job("libx264", threads, None)
        .map_err(|e| SignalError::Encode(format!("capacity: {e}")))?;

    let mut cmd = Command::new(crate::ffmpeg::ffmpeg_bin());
    cmd.args(["-y", "-v", "error", "-nostdin"]);
    cmd.args([
        "-f", "rawvideo", "-pix_fmt", "rgb24",
        "-s", &format!("{}x{}", v.width, v.height),
        "-r", &format!("{}/{}", v.fps_num, v.fps_den),
        "-i", "pipe:0",
    ]);
    if let Some(wp) = &wav_path {
        cmd.arg("-i").arg(wp);
    }
    cmd.args(["-map", "0:v:0"]);
    if wav_path.is_some() {
        cmd.args(["-map", "1:a:0"]);
    }
    match v.field_order.as_str() {
        "tff" => {
            cmd.args(["-vf", "setfield=tff", "-flags", "+ildct+ilme", "-x264-params", "tff=1"]);
        }
        "bff" => {
            cmd.args(["-vf", "setfield=bff", "-flags", "+ildct+ilme", "-x264-params", "bff=1"]);
        }
        _ => {}
    }
    cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "23", "-pix_fmt", &v.pixel_format]);
    cmd.args(ffmpeg_color_args(v));
    cmd.args(["-threads", &threads.to_string()]);
    if wav_path.is_some() {
        cmd.args([
            "-c:a", "aac", "-b:a", "128k",
            "-ar", &spec.audio.sample_rate.to_string(),
            "-ac", &spec.audio.channels.to_string(),
            "-shortest",
        ]);
    }
    if spec.container == "mpegts" {
        cmd.args(["-f", "mpegts"]);
    } else if spec.output.to_ascii_lowercase().ends_with(".mp4") || spec.output.to_ascii_lowercase().ends_with(".m4v") {
        cmd.args(["-movflags", "+faststart"]);
    }
    cmd.arg(&spec.output);
    cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut child = cmd.spawn().map_err(|e| {
        if let Some(wp) = &wav_path {
            let _ = std::fs::remove_file(wp);
        }
        SignalError::Encode(format!("ffmpeg not runnable: {e}"))
    })?;
    let mut stdin = child.stdin.take().ok_or_else(|| SignalError::Encode("ffmpeg stdin unavailable".into()))?;
    let stderr_pipe = child.stderr.take();
    let err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        if let Some(mut pipe) = stderr_pipe {
            let _ = pipe.read_to_string(&mut s);
        }
        s
    });
    let mut frame_buf = vec![0u8; (v.width as usize) * (v.height as usize) * 3];
    let mut write_err: Option<std::io::Error> = None;
    for i in 0..total_frames {
        render_frame(&mut frame_buf, &spec, i);
        if let Err(e) = stdin.write_all(&frame_buf) {
            write_err = Some(e);
            break;
        }
    }
    drop(stdin);
    let status = child.wait().map_err(|e| SignalError::Encode(format!("wait ffmpeg: {e}")))?;
    let stderr = err_thread.join().unwrap_or_default();
    if let Some(wp) = &wav_path {
        let _ = std::fs::remove_file(wp);
    }
    if !status.success() {
        let _ = std::fs::remove_file(out_path);
        let msg = stderr.trim();
        let detail = if msg.is_empty() { "unknown ffmpeg error".to_string() } else { msg.to_string() };
        return Err(SignalError::Encode(format!("ffmpeg failed: {detail}")));
    }
    if let Some(e) = write_err {
        if !status.success() {
            let _ = std::fs::remove_file(out_path);
            return Err(SignalError::Encode(format!("writing frames to ffmpeg failed: {e}")));
        }
    }
    let size = std::fs::metadata(out_path).map(|m| m.len()).unwrap_or(0);
    if size > MAX_OUTPUT_BYTES {
        let _ = std::fs::remove_file(out_path);
        return Err(SignalError::Encode("generated output exceeds 512 MiB".into()));
    }
    Ok(json!({
        "kind": "test signal",
        "output": spec.output,
        "container": spec.container,
        "size": size,
        "frames": total_frames,
        "duration_ms": spec.duration.duration_ms,
        "video": {
            "width": v.width,
            "height": v.height,
            "frame_rate": v.fps,
            "frame_rate_rational": format!("{}/{}", v.fps_num, v.fps_den),
            "pixel_format": v.pixel_format,
            "field_order": v.field_order,
            "pixel_aspect_ratio": format!("{}:{}", v.par_h, v.par_v),
            "color_space": v.color_space,
            "range": v.range,
            "transfer": v.transfer,
            "base_pattern": v.base_pattern,
            "matte": format!("#{:02x}{:02x}{:02x}", v.matte[0], v.matte[1], v.matte[2]),
            "overlays": overlays,
            "burn_in": v.burn_in,
            "qr_ecc": v.qr_ecc.as_str(),
            "codec": "libx264",
        },
        "audio": if spec.audio.include {
            json!({
                "included": true,
                "sample_rate": spec.audio.sample_rate,
                "format": spec.audio.format,
                "channels": spec.audio.channels,
                "content": spec.audio.content,
                "tone_frequency": spec.audio.tone_hz,
                "attenuation_db": spec.audio.attenuation_db,
            })
        } else {
            Value::Null
        },
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn base_spec() -> Value {
        json!({
            "output": "unused.mp4",
            "video": {
                "width": 160, "height": 90, "frame_rate": 25,
                "pixel_format": "yuv420p", "field_order": "progressive",
                "pixel_aspect_ratio": "1:1", "color_space": "bt709",
                "range": "limited", "transfer": "bt709",
                "base_pattern": "solid", "matte": "#102030",
                "overlays": ["moving_rectangle", "noise", "frame_counter"]
            },
            "audio": { "include": true },
            "duration": { "seconds": 1 }
        })
    }

    #[test]
    fn parse_spec_defaults_and_duration_frames() {
        let spec = parse_spec(&base_spec()).expect("valid spec");
        assert_eq!(spec.container, "mp4");
        assert_eq!(spec.video.width, 160);
        assert_eq!(spec.video.height, 90);
        assert_eq!(spec.video.fps_num, 25);
        assert_eq!(spec.video.fps_den, 1);
        assert_eq!(spec.audio.sample_rate, 48000);
        assert_eq!(spec.audio.channels, 2);
        assert_eq!(spec.audio.format, "pcm_s16le");
        assert_eq!(spec.duration.total_frames, 25);
        assert_eq!(spec.duration.duration_ms, 1000);

        let mut ntsc = base_spec();
        ntsc["video"]["frame_rate"] = json!(29.97);
        ntsc["duration"] = json!({ "hours": 0, "minutes": 0, "seconds": 0, "frames": 30 });
        let spec = parse_spec(&ntsc).expect("ntsc valid");
        assert_eq!((spec.video.fps_num, spec.video.fps_den), (30000, 1001));
        assert_eq!(spec.duration.total_frames, 30);
        // 30 frames at 30000/1001 fps = 1.001 s.
        assert_eq!(spec.duration.duration_ms, 1001);
    }

    #[test]
    fn render_frame_is_deterministic_and_overlays_change_frames() {
        let spec = parse_spec(&base_spec()).unwrap();
        let mut a = vec![0u8; 160 * 90 * 3];
        let mut b = vec![0u8; 160 * 90 * 3];
        let mut c = vec![0u8; 160 * 90 * 3];
        render_frame(&mut a, &spec, 0);
        render_frame(&mut b, &spec, 0);
        render_frame(&mut c, &spec, 7);
        assert_eq!(a, b, "same frame index must render identically");
        assert_ne!(a, c, "moving rectangle / noise / counter must change pixels");
        // Pixel away from the moving rectangle, counter and noise sample grid stays matte.
        let p = (81 * 160 + 151) * 3;
        assert_eq!(&a[p..p + 3], &[0x10, 0x20, 0x30]);
        // Noise overlay makes the frame non-uniform beyond the matte colour.
        assert!(a.chunks_exact(3).any(|p| p != [0x10, 0x20, 0x30]));
    }

    #[test]
    fn qr_overlay_draws_scannable_symbol_in_frame() {
        let mut spec_value = base_spec();
        spec_value["video"]["width"] = json!(330);
        spec_value["video"]["height"] = json!(330);
        spec_value["video"]["base_pattern"] = json!("solid");
        spec_value["video"]["overlays"] = json!(["qr"]);
        let spec = parse_spec(&spec_value).unwrap();
        let assert_layout = |frame: &[u8], w: usize, qr: &crate::qr::QrCode| {
            let span = qr.size + 8;
            let max_w = (w / 3).max(span) as i64;
            let max_h = (w / 2).max(span) as i64;
            let module_px = (max_w / span as i64).min(max_h / span as i64).max(1);
            let total = span as i64 * module_px;
            let margin = 2i64;
            let x0 = (w as i64 - total - margin).max(0);
            let y0 = margin.min(w as i64 - total).max(0);
            let pixel = |x: i64, y: i64| {
                let p = (y as usize * w + x as usize) * 3;
                [frame[p], frame[p + 1], frame[p + 2]]
            };
            for qy in 0..4 {
                for qx in 0..4 {
                    assert_eq!(pixel(x0 + qx * module_px, y0 + qy * module_px), [255, 255, 255], "quiet zone");
                }
            }
            for my in 0..qr.size {
                for mx in 0..qr.size {
                    let expected = if qr.is_dark(mx, my) { [0u8, 0, 0] } else { [255u8, 255, 255] };
                    let px = x0 + (4 + mx as i64) * module_px;
                    let py = y0 + (4 + my as i64) * module_px;
                    assert_eq!(pixel(px, py), expected, "QR module ({mx},{my})");
                }
            }
            // Finder corner module of the symbol is dark.
            assert_eq!(pixel(x0 + 4 * module_px, y0 + 4 * module_px), [0, 0, 0]);
        };
        let payload0 = format!("OPENSIGHT {} F{:06}", format_tc(0, 25.0), 0);
        let qr0 = crate::qr::encode_qr_options(&payload0, crate::qr::QrEcc::L, None, None, Some(false)).unwrap();
        assert!(qr0.version >= 2 && qr0.version <= 9);
        let mut frame = vec![0u8; 330 * 330 * 3];
        render_frame(&mut frame, &spec, 0);
        assert_layout(&frame, 330, &qr0);

        // The frame number is part of the QR payload: frame 1 (same second) differs.
        let payload1 = format!("OPENSIGHT {} F{:06}", format_tc(1, 25.0), 1);
        let qr1 = crate::qr::encode_qr_options(&payload1, crate::qr::QrEcc::L, None, None, Some(false)).unwrap();
        let mut next = vec![0u8; 330 * 330 * 3];
        render_frame(&mut next, &spec, 1);
        assert_ne!(frame, next, "QR payload includes the frame counter");
        assert_layout(&next, 330, &qr1);
        // Timecode changes too.
        let mut later = vec![0u8; 330 * 330 * 3];
        render_frame(&mut later, &spec, 25);
        assert_ne!(frame, later, "QR payload includes the frame timecode");

        // ECC option changes the symbol (H adds error correction / matrix size).
        let mut high = spec_value.clone();
        high["video"]["qr_ecc"] = json!("h");
        let high_spec = parse_spec(&high).unwrap();
        assert_eq!(high_spec.video.qr_ecc, crate::qr::QrEcc::H);
        let qr_h = crate::qr::encode_qr_options(&payload0, crate::qr::QrEcc::H, None, None, Some(false)).unwrap();
        assert_ne!((qr_h.version, qr_h.size), (qr0.version, qr0.size));
        let mut high_frame = vec![0u8; 330 * 330 * 3];
        render_frame(&mut high_frame, &high_spec, 0);
        assert_layout(&high_frame, 330, &qr_h);
        assert_ne!(frame, high_frame, "ECC level changes the rendered QR");
    }

    #[test]
    fn render_frame_base_patterns_are_present() {
        for pattern in ["bars", "gradient", "checker", "solid"] {
            let mut spec_value = base_spec();
            spec_value["video"]["base_pattern"] = json!(pattern);
            spec_value["video"]["overlays"] = json!([]);
            let spec = parse_spec(&spec_value).unwrap();
            let mut buf = vec![0u8; 160 * 90 * 3];
            render_frame(&mut buf, &spec, 0);
            let non_matte = buf.chunks_exact(3).filter(|p| *p != [0x10, 0x20, 0x30]).count();
            if pattern == "solid" {
                assert_eq!(non_matte, 0, "solid matte should fill the frame");
            } else {
                assert!(non_matte > 100, "{pattern} should paint a pattern");
            }
        }
    }

    #[test]
    fn wav_writer_produces_pcm_headers() {
        let mut spec_value = base_spec();
        spec_value["output"] = json!("unused.wav");
        let spec = parse_spec(&spec_value).unwrap();
        let path = std::env::temp_dir().join(format!("opensight_sig_wav_test_{}.wav", std::process::id()));
        let frames = write_wav(&path, &spec, 25, None).unwrap();
        assert_eq!(frames, 48000);
        let bytes = std::fs::read(&path).unwrap();
        assert!(bytes.starts_with(b"RIFF"));
        assert_eq!(&bytes[8..16], b"WAVEfmt ");
        assert_eq!(u16::from_le_bytes([bytes[20], bytes[21]]), 1, "PCM format tag");
        assert_eq!(u16::from_le_bytes([bytes[22], bytes[23]]), 2, "stereo");
        assert_eq!(u32::from_le_bytes([bytes[24], bytes[25], bytes[26], bytes[27]]), 48000);
        assert_eq!(u16::from_le_bytes([bytes[34], bytes[35]]), 16);
        let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
        assert_eq!(data_len, 48000 * 2 * 2);
        assert_eq!(bytes.len(), 44 + data_len);
        let _ = std::fs::remove_file(&path);
    }
}
