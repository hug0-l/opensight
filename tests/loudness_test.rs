//! ITU-R BS.1770-4 loudness tests: K-weighting calibration, gating, silence,
//! WAV decoding, CLI `opensight loudness` and HTTP `POST /api/loudness`.
use std::f64::consts::TAU;
use std::process::Command;

use opensight_engine::loudness::{
    analyze_pcm, analyze_wav, channel_weights, ABSOLUTE_GATE_LUFS, ANALYSIS_RATE, RELATIVE_GATE_LU,
};
use opensight_engine::ui::{Request, Response, UiState};
use serde_json::{json, Value};

fn sine(freq: f64, amplitude: f32, seconds: f64, sample_rate: u32, channels: usize) -> Vec<f32> {
    let frames = (seconds * sample_rate as f64).round() as usize;
    let mut out = Vec::with_capacity(frames * channels);
    for n in 0..frames {
        let t = n as f64 / sample_rate as f64;
        let v = (amplitude as f64 * (TAU * freq * t).sin()) as f32;
        for _ in 0..channels {
            out.push(v);
        }
    }
    out
}

fn wav_bytes(format_tag: u16, channels: u16, sample_rate: u32, bits: u16, data: &[u8]) -> Vec<u8> {
    let block_align = channels * (bits / 8);
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
    v.extend_from_slice(&(36u32 + data.len() as u32).to_le_bytes());
    v.extend_from_slice(b"WAVE");
    v.extend_from_slice(b"fmt ");
    v.extend_from_slice(&16u32.to_le_bytes());
    v.extend_from_slice(&format_tag.to_le_bytes());
    v.extend_from_slice(&channels.to_le_bytes());
    v.extend_from_slice(&sample_rate.to_le_bytes());
    v.extend_from_slice(&(sample_rate * block_align as u32).to_le_bytes());
    v.extend_from_slice(&block_align.to_le_bytes());
    v.extend_from_slice(&bits.to_le_bytes());
    v.extend_from_slice(b"data");
    v.extend_from_slice(&(data.len() as u32).to_le_bytes());
    v.extend_from_slice(data);
    if data.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn wav_pcm16(pcm: &[f32], channels: u16, sample_rate: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(pcm.len() * 2);
    for &s in pcm {
        let q = (s.clamp(-1.0, 1.0) as f64 * 32767.0).round() as i16;
        data.extend_from_slice(&q.to_le_bytes());
    }
    wav_bytes(1, channels, sample_rate, 16, &data)
}

fn wav_pcm24(pcm: &[f32], channels: u16, sample_rate: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(pcm.len() * 3);
    for &s in pcm {
        let q = (s.clamp(-1.0, 1.0) as f64 * 8_388_607.0).round() as i32;
        let b = q.to_le_bytes();
        data.extend_from_slice(&b[0..3]);
    }
    wav_bytes(1, channels, sample_rate, 24, &data)
}

fn wav_float32(pcm: &[f32], channels: u16, sample_rate: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(pcm.len() * 4);
    for &s in pcm {
        data.extend_from_slice(&s.to_le_bytes());
    }
    wav_bytes(3, channels, sample_rate, 32, &data)
}

fn temp_path(name: &str, ext: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("opensight_loudness_{}_{}.{}", name, std::process::id(), ext));
    p
}

fn post(path: &str, body: Value) -> Request {
    Request {
        method: "POST".into(),
        path: path.into(),
        body: serde_json::to_vec(&body).unwrap(),
        headers: Vec::new(),
    }
}

fn post_raw(path: &str, body: &[u8]) -> Request {
    Request { method: "POST".into(), path: path.into(), body: body.to_vec(), headers: Vec::new() }
}

fn body_json(resp: &Response) -> Value {
    serde_json::from_slice(&resp.body).expect("response body is JSON")
}

#[test]
fn stereo_1khz_sine_at_minus20_dbfs_is_about_minus20_lufs() {
    // A -20 dBFS sine has peak amplitude 0.1 (0 dBFS = full-scale sine, peak 1.0);
    // EBU Tech 3341 calibration: stereo 1 kHz sine at -23 dBFS peak reads -23.0 LUFS.
    let pcm = sine(1000.0, 0.1, 4.0, ANALYSIS_RATE, 2);
    let r = analyze_pcm(&pcm, 2, ANALYSIS_RATE);
    let integrated = r.integrated_lufs.expect("integrated loudness");
    assert!(
        (integrated - (-20.0)).abs() < 1.0,
        "stereo 1 kHz at -20 dBFS: integrated {integrated} LUFS (expected ~ -20)"
    );
    // The standard K-weighting makes the reading land within 0.1 LU of -20.0.
    assert!((integrated - (-20.0)).abs() < 0.2, "integrated {integrated}");
    let momentary = r.momentary_max_lufs.expect("momentary max");
    assert!((momentary - (-20.0)).abs() < 0.2, "momentary max {momentary}");
    let short_term = r.short_term_max_lufs.expect("short-term max");
    assert!((short_term - (-20.0)).abs() < 0.2, "short-term max {short_term}");
    assert_eq!(r.channels, 2);
    assert_eq!(r.sample_rate, ANALYSIS_RATE);
    assert_eq!(r.source_sample_rate, 48_000);
    assert!(!r.resampled);
    assert_eq!(r.frames, 192_000);
    assert!((r.duration_seconds - 4.0).abs() < 1e-6);
    // 400 ms blocks, 100 ms hop -> 37 blocks; 3 s windows -> 11 windows.
    assert_eq!(r.momentary_blocks, 37);
    assert_eq!(r.short_term_blocks, 11);
    assert_eq!(r.gated_blocks, 37, "every steady-state block passes both gates");
    assert!(r.relative_gate_lufs.unwrap() < -29.0 && r.relative_gate_lufs.unwrap() > -31.0);

    let v = r.to_json();
    assert_eq!(v["kind"], "loudness");
    assert_eq!(v["standard"], "ITU-R BS.1770-4");
    assert_eq!(v["gating"]["absolute_lufs"], ABSOLUTE_GATE_LUFS);
    assert_eq!(v["gating"]["relative_lu"], RELATIVE_GATE_LU);
    assert_eq!(v["gating"]["block_seconds"], 0.4);
    assert_eq!(v["gating"]["short_term_seconds"], 3.0);
}

#[test]
fn mono_and_stereo_channel_weights() {
    assert_eq!(channel_weights(0), Vec::<f64>::new());
    assert_eq!(channel_weights(1), vec![1.0]);
    assert_eq!(channel_weights(2), vec![1.0, 1.0]);
    assert_eq!(channel_weights(6), vec![1.0, 1.0, 1.0, 0.0, 1.41, 1.41]);

    // Mono weight 1.0: one channel of the same sine is 10*log10(2) ~ 3.01 LU quieter
    // than the identical signal in both stereo channels.
    let mono = sine(1000.0, 0.1, 4.0, ANALYSIS_RATE, 1);
    let stereo = sine(1000.0, 0.1, 4.0, ANALYSIS_RATE, 2);
    let lm = analyze_pcm(&mono, 1, ANALYSIS_RATE).integrated_lufs.unwrap();
    let ls = analyze_pcm(&stereo, 2, ANALYSIS_RATE).integrated_lufs.unwrap();
    assert!((lm - (-23.01)).abs() < 0.2, "mono integrated {lm}");
    assert!((ls - lm - 3.0103).abs() < 0.05, "stereo {ls} vs mono {lm}");
}

#[test]
fn silence_reports_none_instead_of_negative_infinity() {
    let silence = vec![0.0f32; 48_000 * 2 * 2];
    let r = analyze_pcm(&silence, 2, 48_000);
    assert_eq!(r.integrated_lufs, None);
    assert_eq!(r.momentary_max_lufs, None);
    assert_eq!(r.short_term_max_lufs, None);
    assert_eq!(r.ungated_lufs, None);
    assert_eq!(r.relative_gate_lufs, None);
    assert_eq!(r.gated_blocks, 0);
    assert_eq!(r.momentary_blocks, 17);
    assert!(r.notes.iter().any(|n| n.contains("absolute gate")), "notes: {:?}", r.notes);
    let v = r.to_json();
    assert!(v["integrated_lufs"].is_null());
    assert!(v["momentary_max_lufs"].is_null());
    assert!(v["short_term_max_lufs"].is_null());
}

#[test]
fn buffers_shorter_than_one_block_or_empty_are_handled() {
    let short = sine(1000.0, 0.1, 0.1, 48_000, 2);
    let r = analyze_pcm(&short, 2, 48_000);
    assert_eq!(r.integrated_lufs, None);
    assert_eq!(r.momentary_blocks, 0);
    assert_eq!(r.short_term_blocks, 0);
    assert_eq!(r.momentary_max_lufs, None);

    let empty = analyze_pcm(&[], 2, 48_000);
    assert_eq!(empty.integrated_lufs, None);
    assert_eq!(empty.frames, 0);
    assert!(!empty.notes.is_empty());

    let zero_channels = analyze_pcm(&[0.1, 0.2], 0, 48_000);
    assert_eq!(zero_channels.integrated_lufs, None);
    let zero_rate = analyze_pcm(&[0.1, 0.2], 1, 0);
    assert_eq!(zero_rate.integrated_lufs, None);
}

#[test]
fn relative_gate_excludes_quiet_blocks_from_integrated_loudness() {
    // 4 s loud (-20 dBFS peak) followed by 4 s quiet (-40 dBFS peak = -20 dB lower).
    let loud = sine(1000.0, 0.1, 4.0, 48_000, 2);
    let quiet = sine(1000.0, 0.01, 4.0, 48_000, 2);
    let mut pcm = loud.clone();
    pcm.extend_from_slice(&quiet);
    let r = analyze_pcm(&pcm, 2, 48_000);
    let integrated = r.integrated_lufs.expect("integrated");
    let ungated = r.ungated_lufs.expect("ungated");
    let relative_gate = r.relative_gate_lufs.expect("relative gate");

    // Without the relative gate the two halves average to about -23 LUFS
    // (0.5 * (0.01 + 0.001) in energy terms). Per BS.1770 the relative threshold is
    // 10 LU under the absolute-gated mean: the loud half (-20 LUFS) and the quiet half
    // (-40 LUFS) average in energy to ~ -22.97 LUFS, so the gate sits at ~ -32.97 LUFS
    // and the quiet -40 LUFS blocks are dropped.
    assert!(
        (integrated - (-20.0)).abs() < 0.5,
        "gated integrated {integrated} should sit near the loud half (-20 LUFS)"
    );
    assert!((ungated - (-23.0)).abs() < 0.7, "ungated {ungated} should sit near -23 LUFS");
    assert!(integrated - ungated > 2.0, "relative gate must lift integrated by > 2 LU ({integrated} vs {ungated})");
    assert!(
        (relative_gate - (-32.96)).abs() < 0.5,
        "relative gate {relative_gate} should be ~ -32.96 LUFS (abs-gated mean ~ -22.96 minus 10 LU)"
    );
    assert!(relative_gate < -30.0 && relative_gate > -35.0);
    assert!(
        r.gated_blocks < r.momentary_blocks,
        "quiet blocks must be excluded: {} gated of {}",
        r.gated_blocks,
        r.momentary_blocks
    );
    // 8 s -> 77 momentary blocks; quiet blocks are ~33 of them.
    assert_eq!(r.momentary_blocks, 77);
    assert!(r.gated_blocks >= 37 && r.gated_blocks <= 43, "gated blocks {}", r.gated_blocks);
    // Momentary/short-term maxima are ungated: they report the loud half (~ -20 LUFS).
    assert!((r.momentary_max_lufs.unwrap() - (-20.0)).abs() < 0.3);
    assert!((r.short_term_max_lufs.unwrap() - (-20.0)).abs() < 0.3);

    // The quiet half on its own (no louder block) still passes the absolute gate
    // and reads ~ -40 LUFS.
    let quiet_only = analyze_pcm(&quiet, 2, 48_000);
    let q = quiet_only.integrated_lufs.unwrap();
    assert!((q - (-40.0)).abs() < 0.5, "quiet-only integrated {q}");
}

#[test]
fn absolute_gate_drops_blocks_below_minus70_lufs() {
    // Peak amplitude 0.00005 (-86 dBFS) -> ~ -86 LUFS blocks, below the -70 LUFS gate.
    let very_quiet = sine(1000.0, 0.00005, 2.0, 48_000, 2);
    let r = analyze_pcm(&very_quiet, 2, 48_000);
    assert_eq!(r.integrated_lufs, None);
    assert_eq!(r.gated_blocks, 0);
    assert_eq!(r.relative_gate_lufs, None);
    let momentary = r.momentary_max_lufs.expect("ungated momentary still reports the quiet level");
    assert!((momentary - (-86.0)).abs() < 1.0, "momentary {momentary}");
    assert!(momentary < ABSOLUTE_GATE_LUFS);
    assert!(r.ungated_lufs.is_some());
}

#[test]
fn non_48k_input_is_resampled_and_noted() {
    let pcm = sine(1000.0, 0.1, 4.0, 44_100, 2);
    let r = analyze_pcm(&pcm, 2, 44_100);
    assert!(r.resampled);
    assert_eq!(r.source_sample_rate, 44_100);
    assert_eq!(r.sample_rate, 48_000);
    assert_eq!(r.frames, 176_400);
    let integrated = r.integrated_lufs.unwrap();
    assert!((integrated - (-20.0)).abs() < 0.5, "44.1 kHz resampled integrated {integrated}");
    assert!(r.notes.iter().any(|n| n.contains("resampled")));
}

#[test]
fn wav_pcm16_pcm24_and_float32_decode_to_the_same_level() {
    let pcm = sine(1000.0, 0.1, 4.0, 48_000, 2);
    for (name, bytes) in [
        ("pcm16", wav_pcm16(&pcm, 2, 48_000)),
        ("pcm24", wav_pcm24(&pcm, 2, 48_000)),
        ("float32", wav_float32(&pcm, 2, 48_000)),
    ] {
        let r = analyze_wav(&bytes).unwrap_or_else(|e| panic!("{name}: {e}"));
        let integrated = r.integrated_lufs.unwrap();
        assert!(
            (integrated - (-20.0)).abs() < 0.2,
            "{name}: integrated {integrated} LUFS (expected ~ -20)"
        );
        assert_eq!(r.channels, 2);
        assert_eq!(r.source_sample_rate, 48_000);
    }

    // Mono 16-bit WAV at 48 kHz: ~ -23 LUFS.
    let mono = sine(1000.0, 0.1, 4.0, 48_000, 1);
    let r = analyze_wav(&wav_pcm16(&mono, 1, 48_000)).unwrap();
    assert!((r.integrated_lufs.unwrap() - (-23.0)).abs() < 0.3);
}

#[test]
fn wav_decoder_rejects_non_wav_and_unsupported_encodings() {
    assert!(analyze_wav(b"definitely not a wav file").is_err());
    assert!(analyze_wav(b"").is_err());
    // Format tag 2 = ADPCM: unsupported.
    let bad_tag = wav_bytes(2, 2, 48_000, 16, &[0u8; 64]);
    let err = analyze_wav(&bad_tag).unwrap_err();
    assert!(err.contains("unsupported WAV format tag 2"), "{err}");
    // Zero channels.
    let zero_channels = wav_bytes(1, 0, 48_000, 16, &[0u8; 64]);
    assert!(analyze_wav(&zero_channels).is_err());
    // 12-bit PCM is not supported.
    let bad_bits = wav_bytes(1, 2, 48_000, 12, &[0u8; 64]);
    assert!(analyze_wav(&bad_bits).is_err());
}

#[test]
fn cli_loudness_prints_report_and_uses_documented_exit_codes() {
    let wav = temp_path("cli", "wav");
    let pcm = sine(1000.0, 0.1, 4.0, 48_000, 2);
    std::fs::write(&wav, wav_pcm16(&pcm, 2, 48_000)).unwrap();
    let exe = env!("CARGO_BIN_EXE_opensight");

    let out = Command::new(exe).arg("loudness").arg(&wav).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["kind"], "loudness");
    assert_eq!(v["path"], wav.display().to_string().as_str());
    let integrated = v["integrated_lufs"].as_f64().unwrap();
    assert!((integrated - (-20.0)).abs() < 1.0, "integrated {integrated}");
    assert!((v["momentary_max_lufs"].as_f64().unwrap() - (-20.0)).abs() < 0.3);
    assert!(v["short_term_max_lufs"].as_f64().is_some());

    // Missing argument -> usage, exit 64.
    let no_arg = Command::new(exe).arg("loudness").output().unwrap();
    assert_eq!(no_arg.status.code(), Some(64));
    // Unreadable path -> exit 2.
    let missing = Command::new(exe).arg("loudness").arg("C:/definitely/not/here.wav").output().unwrap();
    assert_eq!(missing.status.code(), Some(2));
    // Malformed WAV -> exit 3.
    let bad = temp_path("bad", "wav");
    std::fs::write(&bad, b"not a wave file").unwrap();
    let malformed = Command::new(exe).arg("loudness").arg(&bad).output().unwrap();
    assert_eq!(malformed.status.code(), Some(3));

    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&bad);
}

#[test]
fn http_loudness_route_returns_report_and_json_errors() {
    let wav = temp_path("http", "wav");
    let pcm = sine(1000.0, 0.1, 4.0, 48_000, 2);
    std::fs::write(&wav, wav_pcm16(&pcm, 2, 48_000)).unwrap();
    let bad = temp_path("http_bad", "wav");
    std::fs::write(&bad, b"not a wave file").unwrap();

    let mut state = UiState::new();
    let resp = state.handle(&post("/api/loudness", json!({ "path": wav.display().to_string() })));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "loudness");
    assert!((v["integrated_lufs"].as_f64().unwrap() - (-20.0)).abs() < 1.0);
    assert_eq!(v["path"], wav.display().to_string().as_str());
    assert_eq!(v["gating"]["absolute_lufs"], -70.0);

    // Missing / non-string path -> 400.
    for body in [json!({}), json!({ "path": 5 }), json!({ "path": "   " })] {
        let resp = state.handle(&post("/api/loudness", body));
        assert_eq!(resp.status, 400);
        assert!(body_json(&resp)["error"].is_string());
    }
    // Invalid JSON / non-object -> 400.
    let resp = state.handle(&post_raw("/api/loudness", b"{not json"));
    assert_eq!(resp.status, 400);
    // Nonexistent file -> 404.
    let resp = state.handle(&post("/api/loudness", json!({ "path": "C:/definitely/not/here.wav" })));
    assert_eq!(resp.status, 404);
    // Non-WAV bytes -> 422.
    let resp = state.handle(&post("/api/loudness", json!({ "path": bad.display().to_string() })));
    assert_eq!(resp.status, 422);
    // Method guard -> 405.
    let resp = state.handle(&Request::new("GET", "/api/loudness"));
    assert_eq!(resp.status, 405);

    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&bad);
}
