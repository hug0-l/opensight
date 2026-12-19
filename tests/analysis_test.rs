//! SW-04 analysis provider + v1 sanity checks + CLI `analyze` integration tests.
use std::process::Command;

use opensight_engine::analysis::{
    millis_discontinuities, probe_media, timecode_discontinuities, AnalysisContext, AnalysisEngine,
    AnalysisProvider, Finding, MediaProbe, Severity,
};
use opensight_engine::{Document, Track};
use serde_json::Value;

// ---------- fixtures ----------

fn bx(typ: &str, body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ.as_bytes());
    v.extend_from_slice(body);
    v
}

fn trak(handler: &str) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler.as_bytes());
    hdlr.extend_from_slice(&[0u8; 12]);
    bx("trak", &bx("mdia", &bx("hdlr", &hdlr)))
}

fn sample_mp4(with_subtitle: bool) -> Vec<u8> {
    let mut ftyp_body = b"mp42".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 0, 0]);
    ftyp_body.extend_from_slice(b"mp42isom");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&600u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&1800u32.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(trak("vide"));
    moov_body.extend(trak("soun"));
    if with_subtitle {
        moov_body.extend(trak("text"));
    }
    let moov = bx("moov", &moov_body);
    let mdat = bx("mdat", &[1u8; 32]);
    [ftyp, moov, mdat].concat()
}

fn sample_wav(format_tag: u16, channels: u16, sample_rate: u32, bits: u16, data_len: u32) -> Vec<u8> {
    let mut d = Vec::new();
    d.extend_from_slice(b"RIFF");
    d.extend_from_slice(&(36 + data_len).to_le_bytes());
    d.extend_from_slice(b"WAVE");
    d.extend_from_slice(b"fmt ");
    d.extend_from_slice(&16u32.to_le_bytes());
    d.extend_from_slice(&format_tag.to_le_bytes());
    d.extend_from_slice(&channels.to_le_bytes());
    d.extend_from_slice(&sample_rate.to_le_bytes());
    d.extend_from_slice(&(sample_rate * 4).to_le_bytes());
    d.extend_from_slice(&4u16.to_le_bytes());
    d.extend_from_slice(&bits.to_le_bytes());
    d.extend_from_slice(b"data");
    d.extend_from_slice(&data_len.to_le_bytes());
    d.resize(d.len() + data_len as usize, 0);
    d
}

fn ts_packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
    let mut p = vec![0x47u8];
    p.push(if pusi { 0x40 } else { 0 } | ((pid >> 8) as u8 & 0x1F));
    p.push((pid & 0xFF) as u8);
    p.push(0x10);
    p.extend_from_slice(payload);
    p.resize(188, 0xFF);
    p
}

fn sample_ts(with_pat: bool) -> Vec<u8> {
    let mut data = Vec::new();
    if with_pat {
        let pat: Vec<u8> = vec![0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0, 0, 0, 0];
        data.extend(ts_packet(0, true, &pat));
        let pmt: Vec<u8> = vec![0x00, 0x02, 0xB0, 0x17, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00,
                                0x1B, 0xE1, 0x01, 0xF0, 0x00, 0x0F, 0xE1, 0x02, 0xF0, 0x00, 0, 0, 0, 0];
        data.extend(ts_packet(0x100, true, &pmt));
        for _ in 0..4 {
            data.extend(ts_packet(0x101, false, &[0xAB; 100]));
        }
    } else {
        for _ in 0..4 {
            data.extend(ts_packet(0x1FFF, false, &[0xFF; 100]));
        }
    }
    data
}

fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.extend_from_slice(&(body.len() as u32).to_le_bytes());
    v.extend_from_slice(body);
    if body.len() % 2 == 1 {
        v.push(0);
    }
    v
}

fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut inner = kind.to_vec();
    inner.extend_from_slice(body);
    chunk(b"LIST", &inner)
}

fn avih(width: u32, height: u32, micros: u32, frames: u32, streams: u32) -> Vec<u8> {
    let mut b = vec![0u8; 56];
    b[0..4].copy_from_slice(&micros.to_le_bytes());
    b[16..20].copy_from_slice(&frames.to_le_bytes());
    b[24..28].copy_from_slice(&streams.to_le_bytes());
    b[32..36].copy_from_slice(&width.to_le_bytes());
    b[36..40].copy_from_slice(&height.to_le_bytes());
    chunk(b"avih", &b)
}

fn strh(kind: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 56];
    b[0..4].copy_from_slice(kind);
    chunk(b"strh", &b)
}

fn sample_avi(width: u32, height: u32, declared: u32) -> Vec<u8> {
    let hdrl = list(b"hdrl", &[
        avih(width, height, 33367, 300, declared),
        list(b"strl", &strh(b"vids")),
        list(b"strl", &strh(b"auds")),
    ].concat());
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    body.extend_from_slice(&chunk(b"idx1", &[0u8; 16]));
    chunk(b"RIFF", &body)
}

fn sz(n: usize) -> Vec<u8> {
    assert!(n < 127);
    vec![0x80 | n as u8]
}
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.extend(sz(body.len()));
    v.extend_from_slice(body);
    v
}

fn sample_mkv(track_types: &[u8]) -> Vec<u8> {
    let ebml_header = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let timecode_scale = el(&[0x2A, 0xD7, 0xB1], &[0x0F, 0x42, 0x40]);
    let duration = el(&[0x44, 0x89], &2000.0f64.to_be_bytes());
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &[timecode_scale, duration].concat());
    if track_types.is_empty() {
        let segment = el(&[0x18, 0x53, 0x80, 0x67], &info);
        return [ebml_header, segment].concat();
    }
    let mut tracks_body = Vec::new();
    for t in track_types {
        tracks_body.extend(el(&[0xAE], &el(&[0x83], &[*t])));
    }
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &tracks_body);
    let segment = el(&[0x18, 0x53, 0x80, 0x67], &[info, tracks].concat());
    [ebml_header, segment].concat()
}

fn sample_png(width: u32, height: u32) -> Vec<u8> {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&width.to_be_bytes());
    png.extend_from_slice(&height.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    png
}

fn ids(findings: &[Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.id.as_str()).collect()
}

fn analyze(path: &str, bytes: &[u8]) -> Vec<Finding> {
    AnalysisEngine::v1().run(&AnalysisContext::new(path, bytes))
}

// ---------- container sanity ----------

#[test]
fn prober_dispatch_recognises_all_formats() {
    assert!(matches!(probe_media(&sample_mp4(true)), Some(MediaProbe::IsoBmff(_))));
    assert!(matches!(probe_media(&sample_wav(1, 2, 48000, 16, 64)), Some(MediaProbe::Wav(_))));
    assert!(matches!(probe_media(&sample_ts(true)), Some(MediaProbe::MpegTs(_))));
    assert!(matches!(probe_media(&sample_avi(1280, 720, 2)), Some(MediaProbe::Avi(_))));
    assert!(matches!(probe_media(&sample_mkv(&[1, 2, 17])), Some(MediaProbe::Ebml(_))));
    assert!(matches!(probe_media(&sample_png(1920, 1080)), Some(MediaProbe::Image(_))));
    let garbage = b"not a media file at all";
    assert!(probe_media(garbage).is_none());
}

#[test]
fn clean_containers_report_ok_info_rows() {
    let mp4 = analyze("clip.mp4", &sample_mp4(true));
    assert_eq!(mp4[0].severity, Severity::Info);
    assert_eq!(mp4[0].id, "container-ok");
    assert!(mp4[0].message.contains("1 video, 1 audio, 1 subtitle"));
    assert_eq!(ids(&mp4), vec!["container-ok"]);

    let wav = analyze("a.wav", &sample_wav(1, 2, 48000, 16, 64));
    assert_eq!(ids(&wav), vec!["container-ok"]);
    assert_eq!(wav[0].severity, Severity::Info);

    let ts = analyze("a.ts", &sample_ts(true));
    assert_eq!(ids(&ts), vec!["container-ok"]);

    let avi = analyze("a.avi", &sample_avi(1280, 720, 2));
    assert_eq!(ids(&avi), vec!["container-ok"]);

    let mkv = analyze("a.mkv", &sample_mkv(&[1, 2, 17]));
    assert_eq!(ids(&mkv), vec!["container-ok"]);
    assert!(mkv[0].message.contains("1 video, 1 audio, 1 subtitle"));

    let png = analyze("a.png", &sample_png(1920, 1080));
    assert_eq!(ids(&png), vec!["image-ok"]);
    assert_eq!(png[0].severity, Severity::Info);
}

#[test]
fn unrecognised_media_is_an_error_finding() {
    let findings = analyze("garbage.bin", b"not a media file at all");
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].id, "unrecognised-media");
    assert_eq!(findings[0].severity, Severity::Error);
    assert!(findings[0].message.contains("garbage.bin"));
}

#[test]
fn container_sanity_flags_format_anomalies() {
    // MP4 with ftyp only: probe succeeds with zero tracks.
    let mut ftyp_body = b"mp42".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 0, 0]);
    let bare_mp4 = bx("ftyp", &ftyp_body);
    let mp4 = analyze("bare.mp4", &bare_mp4);
    assert!(ids(&mp4).contains(&"no-tracks"));
    assert_eq!(mp4[0].id, "container-ok");

    // WAV: invalid zero channel rate, empty data, non-PCM tag.
    let wav = analyze("bad.wav", &sample_wav(2, 0, 48000, 16, 0));
    assert!(ids(&wav).contains(&"wav-invalid-format"));
    assert!(ids(&wav).contains(&"wav-empty-data"));
    assert!(ids(&wav).contains(&"wav-non-pcm"));
    let invalid = wav.iter().find(|f| f.id == "wav-invalid-format").unwrap();
    assert_eq!(invalid.severity, Severity::Error);

    // MPEG-TS with sync packets but no PAT/PMT.
    let ts = analyze("empty.ts", &sample_ts(false));
    assert!(ids(&ts).contains(&"ts-no-programs"));
    assert!(ids(&ts).contains(&"ts-no-elementary-streams"));
    assert_eq!(ts[0].id, "container-ok");

    // AVI declared stream count mismatch + zero dimensions.
    let avi = analyze("bad.avi", &sample_avi(0, 0, 3));
    assert!(ids(&avi).contains(&"avi-stream-count-mismatch"));
    assert!(ids(&avi).contains(&"avi-zero-dimensions"));

    // Matroska with no TrackEntry and with unknown TrackType 3.
    let mkv = analyze("empty.mkv", &sample_mkv(&[]));
    assert!(ids(&mkv).contains(&"ebml-no-tracks"));
    let mkv2 = analyze("odd.mkv", &sample_mkv(&[3]));
    assert!(ids(&mkv2).contains(&"ebml-unknown-track-types"));

    // PNG with zero dimensions.
    let png = analyze("zero.png", &sample_png(0, 1080));
    assert!(ids(&png).contains(&"image-zero-dimensions"));
    let err = png.iter().find(|f| f.id == "image-zero-dimensions").unwrap();
    assert_eq!(err.severity, Severity::Error);
}

// ---------- missing-subtitle ----------

#[test]
fn missing_subtitle_fires_when_expected_but_probe_shows_zero() {
    let engine = AnalysisEngine::v1();
    let mp4_no_sub = sample_mp4(false);
    let mp4_with_sub = sample_mp4(true);

    // Expected subtitle count from the caller, container has none.
    let ctx = AnalysisContext::new("clip.mp4", &mp4_no_sub).with_expected_subtitles(1);
    let findings = engine.run(&ctx);
    assert!(ids(&findings).contains(&"missing-subtitle"));
    let f = findings.iter().find(|f| f.id == "missing-subtitle").unwrap();
    assert_eq!(f.severity, Severity::Warning);
    assert!(f.message.contains("expected 1"));
    assert!(f.message.contains("found 0"));

    // Expected one, container declares one -> clean.
    let ctx = AnalysisContext::new("clip.mp4", &mp4_with_sub).with_expected_subtitles(1);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // Document declares a subtitle track but the media probe reports zero.
    let mut doc = Document::new("clip.mp4");
    doc.subtitles.push(Track { kind: "subtitle", label: "Subtitle 1".into() });
    let ctx = AnalysisContext::new("clip.mp4", &mp4_no_sub).with_document(&doc);
    assert!(ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // Document declares one and probe also finds one -> clean.
    let ctx = AnalysisContext::new("clip.mp4", &mp4_with_sub).with_document(&doc);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // No expectation -> never fires, even when probe shows zero subtitles.
    let ctx = AnalysisContext::new("clip.mp4", &mp4_no_sub);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));
}

#[test]
fn missing_subtitle_handles_other_containers_and_unknown_counts() {
    let engine = AnalysisEngine::v1();
    let wav = sample_wav(1, 2, 48000, 16, 64);
    let ts = sample_ts(true);
    let avi = sample_avi(1280, 720, 2);
    let mkv = sample_mkv(&[1, 17]);
    let png = sample_png(64, 64);

    // WAV/MPEG-TS expose a subtitle count of zero -> triggers when expected.
    let ctx = AnalysisContext::new("a.wav", &wav).with_expected_subtitles(1);
    assert!(ids(&engine.run(&ctx)).contains(&"missing-subtitle"));
    let ctx = AnalysisContext::new("a.ts", &ts).with_expected_subtitles(1);
    assert!(ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // AVI text stream counts as subtitles; sample_avi has no txts stream, so the
    // declared subtitle is missing. Matroska subtitle track counts as present.
    let mut doc = Document::new("a.avi");
    doc.subtitles.push(Track { kind: "subtitle", label: "S".into() });
    let ctx = AnalysisContext::new("a.avi", &avi).with_document(&doc);
    assert!(ids(&engine.run(&ctx)).contains(&"missing-subtitle"));
    let ctx = AnalysisContext::new("a.mkv", &mkv).with_expected_subtitles(1);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // Images have no track table -> unknown, do not claim missing subtitles.
    let ctx = AnalysisContext::new("a.png", &png).with_expected_subtitles(1);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));

    // Unrecognised media -> probe cannot confirm zero, so no missing-subtitle finding.
    let ctx = AnalysisContext::new("x.bin", b"garbage").with_expected_subtitles(1);
    assert!(!ids(&engine.run(&ctx)).contains(&"missing-subtitle"));
}

// ---------- timecode helpers ----------

#[test]
fn timecode_continuities_produce_no_findings() {
    let fps25 = ["00:00:59:23", "00:00:59:24", "00:01:00:00", "00:01:00:01"];
    assert!(timecode_discontinuities(&fps25, 25.0).is_empty());
    // 29.97 drop-frame: ;29 -> ;02 across the minute boundary is consecutive.
    let df = ["00:00:59;28", "00:00:59;29", "00:01:00;02", "00:01:00;03"];
    assert!(timecode_discontinuities(&df, 30000.0 / 1001.0).is_empty());
}

#[test]
fn timecode_gaps_duplicates_and_backwards_are_flagged() {
    let gap = timecode_discontinuities(&["00:00:00:00", "00:00:00:02", "00:00:00:03"], 25.0);
    assert_eq!(gap.len(), 1);
    assert_eq!(gap[0].id, "timecode-discontinuity");
    assert_eq!(gap[0].severity, Severity::Warning);
    assert!(gap[0].message.contains("+2"));
    assert!(gap[0].message.contains("gap"));

    let dup = timecode_discontinuities(&["00:00:00:05", "00:00:00:05"], 25.0);
    assert_eq!(dup.len(), 1);
    assert!(dup[0].message.contains("duplicate/backward"));

    let back = timecode_discontinuities(&["00:00:00:02", "00:00:00:00"], 25.0);
    assert_eq!(back.len(), 1);
    assert!(back[0].message.contains("-2"));
    assert!(back[0].message.contains("duplicate/backward"));
}

#[test]
fn invalid_timecodes_are_error_findings_and_do_not_break_pairing() {
    let only_bad = timecode_discontinuities(&["bogus", "01:00:00"], 25.0);
    assert_eq!(only_bad.len(), 2);
    assert!(only_bad.iter().all(|f| f.id == "invalid-timecode" && f.severity == Severity::Error));

    let mixed = timecode_discontinuities(&["00:00:00:00", "nope", "00:00:00:01"], 25.0);
    assert_eq!(ids(&mixed), vec!["invalid-timecode"]);
}

#[test]
fn millis_continuities_tolerate_rounding_and_flag_real_jumps() {
    // 29.97 fps with integer-ms rounding: 33/34 ms steps are fine.
    assert!(millis_discontinuities(&[0, 33, 67, 100, 133, 167], 30000.0 / 1001.0).is_empty());
    // 25 fps exact steps.
    assert!(millis_discontinuities(&[0, 40, 80, 120, 160], 25.0).is_empty());

    let gap = millis_discontinuities(&[0, 33, 100, 133], 30000.0 / 1001.0);
    assert_eq!(gap.len(), 1);
    assert_eq!(gap[0].id, "timecode-discontinuity");
    assert_eq!(gap[0].severity, Severity::Warning);
    assert!(gap[0].message.contains("gap"));
    assert!(gap[0].message.contains("+67 ms"));

    let dup = millis_discontinuities(&[0, 0, 40], 25.0);
    assert_eq!(dup.len(), 1);
    assert!(dup[0].message.contains("duplicate/backward"));

    let back = millis_discontinuities(&[0, 40, 0], 25.0);
    assert_eq!(back.len(), 1);
    assert!(back[0].message.contains("-40 ms"));
    // A gap immediately followed by a backward jump reports both transitions.
    assert_eq!(millis_discontinuities(&[0, 80, 40], 25.0).len(), 2);
}

// ---------- pluggable provider API ----------

struct ByteCountProvider;

impl AnalysisProvider for ByteCountProvider {
    fn name(&self) -> &str {
        "byte-count"
    }
    fn analyze(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding> {
        vec![Finding::info("info", format!("{} saw {} bytes", ctx.path, ctx.bytes.len()))]
    }
}

#[test]
fn custom_provider_can_be_registered_alongside_v1() {
    let mut engine = AnalysisEngine::empty();
    engine.register(Box::new(ByteCountProvider));
    assert_eq!(engine.provider_names(), vec!["byte-count"]);
    let findings = engine.run(&AnalysisContext::new("x.bin", b"abc"));
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0].id, "info");
    assert!(findings[0].message.contains("saw 3 bytes"));

    let mut engine = AnalysisEngine::v1();
    engine.register(Box::new(ByteCountProvider));
    assert_eq!(
        engine.provider_names(),
        vec!["container-sanity", "conflicts", "missing-subtitle", "byte-count"]
    );
    let findings = engine.run(&AnalysisContext::new("x.bin", b"abc"));
    assert_eq!(ids(&findings), vec!["unrecognised-media", "info"]);
}

// ---------- CLI ----------

fn temp_file(name: &str, ext: &str, bytes: &[u8]) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("opensight_analysis_{}_{}.{}", name, std::process::id(), ext));
    std::fs::write(&p, bytes).unwrap();
    p
}

#[test]
fn cli_analyze_prints_findings_json() {
    let path = temp_file("cli", "mp4", &sample_mp4(false));
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("analyze").arg(&path).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["kind"], "analysis");
    assert_eq!(v["finding count"], v["findings"].as_array().unwrap().len());
    let providers: Vec<&str> = v["providers"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert_eq!(providers, vec!["container-sanity", "conflicts", "missing-subtitle"]);
    let findings = v["findings"].as_array().unwrap();
    let ok = findings.iter().find(|f| f["id"] == "container-ok").expect("container-ok finding");
    assert_eq!(ok["severity"], "info");
    assert!(ok["message"].as_str().unwrap().contains("1 video, 1 audio, 0 subtitle"));
    assert!(!findings.iter().any(|f| f["id"] == "missing-subtitle"));
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cli_analyze_reports_error_finding_for_garbage_and_fails_on_unreadable() {
    let path = temp_file("garbage", "bin", b"definitely not media");
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("analyze").arg(&path).output().unwrap();
    assert!(out.status.success());
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    let findings = v["findings"].as_array().unwrap();
    assert_eq!(findings.len(), 1);
    assert_eq!(findings[0]["id"], "unrecognised-media");
    assert_eq!(findings[0]["severity"], "error");
    assert!(findings[0]["message"].as_str().unwrap().contains("unrecognised"));
    let _ = std::fs::remove_file(&path);

    let missing = Command::new(exe).arg("analyze").arg("C:/definitely/not/here/media.mp4").output().unwrap();
    assert!(!missing.status.success());
    assert_eq!(missing.status.code(), Some(2));
}
