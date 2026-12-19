//! Tests for the new OpenSight UI feature surfaces and their backend routes:
//! test-signal generator, document edit session model, growing-file watch,
//! reveal helper, iTunes catalog route and embedded asset wiring/presence.
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use opensight_engine::ui::{self, Request, Response, UiState, APP_JS, INDEX_HTML, STYLE_CSS};
use serde_json::{json, Value};

static SEQ: AtomicU64 = AtomicU64::new(0);

fn get(path: &str) -> Request {
    Request { method: "GET".into(), path: path.into(), body: Vec::new(), headers: Vec::new() }
}

fn post(path: &str, body: Value) -> Request {
    Request { method: "POST".into(), path: path.into(), body: serde_json::to_vec(&body).unwrap(), headers: Vec::new() }
}

fn body_json(resp: &Response) -> Value {
    serde_json::from_slice(&resp.body).expect("response body is JSON")
}

fn body_text(resp: &Response) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
}

fn query_path(path: &str) -> String {
    let mut out = String::new();
    for b in path.as_bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(*b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

fn tmp_path(tag: &str, ext: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    std::env::temp_dir().join(format!("opensight_feat_{}_{}_{}.{}", tag, std::process::id(), n, ext))
}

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

/// Minimal ISO-BMFF sample: mp42, 3 s, video + audio + subtitle tracks.
fn sample_mp4() -> Vec<u8> {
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
    moov_body.extend(trak("text"));
    let moov = bx("moov", &moov_body);
    let mdat = bx("mdat", &[1u8; 32]);
    [ftyp, moov, mdat].concat()
}

fn write_tmp(tag: &str, ext: &str, bytes: &[u8]) -> PathBuf {
    let p = tmp_path(tag, ext);
    std::fs::write(&p, bytes).unwrap();
    p
}

fn valid_signal(output: &str) -> Value {
    json!({
        "output": output,
        "video": {
            "width": 320, "height": 180, "frame_rate": 25,
            "pixel_format": "yuv420p", "field_order": "progressive",
            "pixel_aspect_ratio": "1:1", "color_space": "bt709",
            "range": "limited", "transfer": "bt709",
            "base_pattern": "bars", "matte": "#101820",
            "overlays": ["frame_counter", "moving_rectangle", "noise", "random_rectangles", "picture_properties", "timecode"],
            "burn_in": "OPENSIGHT"
        },
        "audio": {
            "include": true, "sample_rate": 48000, "format": "pcm_s16le",
            "channels": 2, "content": "tone", "tone_frequency": 1000,
            "attenuation_db": 6
        },
        "duration": { "hours": 0, "minutes": 0, "seconds": 0, "frames": 10 }
    })
}

// ---------------------------------------------------------------------------
// New Test Signal API
// ---------------------------------------------------------------------------

#[test]
fn test_signal_route_validation_errors_and_method() {
    let mut state = UiState::new();
    assert_eq!(state.handle(&get("/api/test-signal")).status, 405);

    for raw in [&b""[..], &b"[]"[..], &b"not json"[..]] {
        let req = Request { method: "POST".into(), path: "/api/test-signal".into(), body: raw.to_vec(), headers: Vec::new() };
        assert_eq!(state.handle(&req).status, 400);
    }

    let out = tmp_path("sig", "mp4");
    let out_s = out.to_string_lossy().into_owned();
    let wav_out = tmp_path("sigwav", "wav");
    let wav_s = wav_out.to_string_lossy().into_owned();

    let cases: Vec<(Value, &str)> = vec![
        (json!({ "output": "" }), "output"),
        (json!({ "output": "x.bmp" }), ".mp4"),
        (valid_signal(&out_s).tap(|v| v["video"]["width"] = json!(321)), "even"),
        (valid_signal(&out_s).tap(|v| v["video"]["width"] = json!(8)), "between 16"),
        (valid_signal(&out_s).tap(|v| v["video"]["height"] = json!(9000)), "between 16"),
        (valid_signal(&out_s).tap(|v| v["video"]["frame_rate"] = json!(26)), "frame_rate"),
        (valid_signal(&out_s).tap(|v| v["video"]["pixel_format"] = json!("rgb24")), "pixel_format"),
        (valid_signal(&out_s).tap(|v| v["video"]["field_order"] = json!("tt")), "field_order"),
        (valid_signal(&out_s).tap(|v| v["video"]["pixel_aspect_ratio"] = json!("0:1")), "pixel_aspect_ratio"),
        (valid_signal(&out_s).tap(|v| v["video"]["color_space"] = json!("bt2021")), "color_space"),
        (valid_signal(&out_s).tap(|v| v["video"]["range"] = json!("studio")), "range"),
        (valid_signal(&out_s).tap(|v| v["video"]["transfer"] = json!("log")), "transfer"),
        (valid_signal(&out_s).tap(|v| v["video"]["base_pattern"] = json!("noise")), "base_pattern"),
        (valid_signal(&out_s).tap(|v| v["video"]["matte"] = json!("red")), "matte"),
        (valid_signal(&out_s).tap(|v| v["video"]["overlays"] = json!(["qr"])), "overlays"),
        (valid_signal(&out_s).tap(|v| v["video"]["burn_in"] = json!("x".repeat(33))), "burn_in"),
        (valid_signal(&out_s).tap(|v| v["audio"]["sample_rate"] = json!(12345)), "sample_rate"),
        (valid_signal(&out_s).tap(|v| v["audio"]["format"] = json!("mp3")), "format"),
        (valid_signal(&out_s).tap(|v| v["audio"]["channels"] = json!(9)), "channels"),
        (valid_signal(&out_s).tap(|v| v["audio"]["content"] = json!("chirp")), "content"),
        (valid_signal(&out_s).tap(|v| v["audio"]["tone_frequency"] = json!(10)), "tone_frequency"),
        (valid_signal(&out_s).tap(|v| v["audio"]["attenuation_db"] = json!(90)), "attenuation_db"),
        (valid_signal(&out_s).tap(|v| v["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 0, "frames": 0})), "at least one frame"),
        (valid_signal(&out_s).tap(|v| v["duration"] = json!({"hours": 0, "minutes": 11, "seconds": 0, "frames": 0})), "must not exceed"),
        (valid_signal(&out_s).tap(|v| v["duration"] = json!({"hours": 0, "minutes": 60, "seconds": 0, "frames": 0})), "minutes"),
        (valid_signal(&out_s).tap(|v| v["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 0, "frames": 5})).tap(|v| v["video"]["width"] = json!("wide")), "width"),
        (valid_signal(&wav_s).tap(|v| v["audio"]["include"] = json!(false)), "WAV"),
    ];
    for (body, needle) in cases {
        let resp = state.handle(&post("/api/test-signal", body.clone()));
        assert_eq!(resp.status, 400, "expected 400 for {body}: {}", body_text(&resp));
        let err = body_json(&resp)["error"].as_str().unwrap_or("").to_string();
        assert!(err.contains(needle), "error {err:?} should mention {needle:?} for {body}");
    }
    assert!(!out.exists());
    assert!(!wav_out.exists());
}

trait Tap: Sized {
    fn tap(self, f: impl FnOnce(&mut Self)) -> Self;
}
impl Tap for Value {
    fn tap(mut self, f: impl FnOnce(&mut Self)) -> Self {
        f(&mut self);
        self
    }
}

#[test]
fn test_signal_route_writes_wav_natively() {
    let mut state = UiState::new();
    let out = tmp_path("sigwav", "wav");
    let out_s = out.to_string_lossy().into_owned();
    let mut spec = valid_signal(&out_s);
    spec["video"]["width"] = json!(1280);
    spec["video"]["height"] = json!(720);
    // seconds=1 at 25 fps => 25 frames => 48000 samples at 48 kHz.
    spec["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 1, "frames": 0});
    spec["audio"]["content"] = json!("tone");
    let resp = state.handle(&post("/api/test-signal", spec));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "test signal");
    assert_eq!(v["container"], "wav");
    assert_eq!(v["output"], out_s);
    assert_eq!(v["audio"]["included"], true);
    assert_eq!(v["audio"]["samples"], 48000);
    assert_eq!(v["audio"]["sample_rate"], 48000);
    assert_eq!(v["audio"]["channels"], 2);
    assert!(v["video"].is_null());
    assert_eq!(v["duration_ms"], 1000);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(v["size"].as_u64().unwrap() as usize, bytes.len());
    assert!(bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WAVE");
    let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    assert_eq!(data_len, 48000 * 2 * 2, "stereo 16-bit PCM data length");
    assert_eq!(bytes.len(), 44 + data_len);
    // Tone should not be all zero (attenuation 6 dB -> non-silent samples).
    assert!(bytes[44..].iter().any(|b| *b != 0));

    // Silence content writes an all-zero data chunk of the same size.
    let quiet = tmp_path("sigwav_silence", "wav");
    let mut spec2 = valid_signal(&quiet.to_string_lossy());
    spec2["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 1, "frames": 0});
    spec2["audio"]["content"] = json!("silence");
    spec2["audio"]["format"] = json!("pcm_f32le");
    spec2["audio"]["channels"] = json!(1);
    let resp = state.handle(&post("/api/test-signal", spec2));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let bytes = std::fs::read(&quiet).unwrap();
    let data_len = u32::from_le_bytes([bytes[40], bytes[41], bytes[42], bytes[43]]) as usize;
    assert_eq!(data_len, 48000 * 4);
    assert!(bytes[44..].iter().all(|b| *b == 0));
    let _ = std::fs::remove_file(&quiet);
    let _ = std::fs::remove_file(&out);
}

#[test]
fn test_signal_route_writes_mp4_and_ts_when_ffmpeg_available() {
    let cap = opensight_engine::ffmpeg::capability();
    if cap["available"] != true {
        eprintln!("skipping test-signal video generation: ffmpeg/ffprobe not available");
        return;
    }
    let mut state = UiState::new();

    // --- MP4: 10 frames at 25 fps = 400 ms, all overlays + audio ---
    let mp4 = tmp_path("sigmp4", "mp4");
    let mp4_s = mp4.to_string_lossy().into_owned();
    let resp = state.handle(&post("/api/test-signal", valid_signal(&mp4_s)));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "test signal");
    assert_eq!(v["container"], "mp4");
    assert_eq!(v["frames"], 10);
    assert_eq!(v["duration_ms"], 400);
    assert_eq!(v["video"]["width"], 320);
    assert_eq!(v["video"]["height"], 180);
    assert_eq!(v["video"]["pixel_format"], "yuv420p");
    assert_eq!(v["video"]["field_order"], "progressive");
    assert_eq!(v["video"]["color_space"], "bt709");
    assert_eq!(v["video"]["range"], "limited");
    assert_eq!(v["video"]["transfer"], "bt709");
    assert_eq!(v["video"]["overlays"].as_array().unwrap().len(), 6);
    assert_eq!(v["audio"]["included"], true);
    let size = std::fs::metadata(&mp4).unwrap().len();
    assert!(size > 1000, "mp4 output too small: {size}");
    assert_eq!(v["size"].as_u64().unwrap(), size);
    // Native probe recognises the generated file as ISO-BMFF with 1 video + 1 audio track.
    let insp = state.handle(&post("/api/inspect", json!({ "path": mp4_s })));
    assert_eq!(insp.status, 200, "{}", body_text(&insp));
    let iv = body_json(&insp);
    assert_eq!(iv["format"], "ISO-BMFF");
    assert_eq!(iv["video track count"], 1);
    assert_eq!(iv["audio track count"], 1);
    let dur = iv["estimated duration"].as_u64().unwrap();
    assert!((350..=500).contains(&dur), "unexpected mp4 duration {dur}");

    // --- MPEG-TS: interlaced TFF, yuv422p, 5 frames at 29.97 fps, no audio ---
    let ts = tmp_path("sigts", "ts");
    let ts_s = ts.to_string_lossy().into_owned();
    let mut ts_spec = valid_signal(&ts_s);
    ts_spec["video"]["frame_rate"] = json!(29.97);
    ts_spec["video"]["pixel_format"] = json!("yuv422p");
    ts_spec["video"]["field_order"] = json!("tff");
    ts_spec["video"]["range"] = json!("full");
    ts_spec["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 0, "frames": 5});
    ts_spec["audio"]["include"] = json!(false);
    let resp = state.handle(&post("/api/test-signal", ts_spec));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["container"], "mpegts");
    assert_eq!(v["frames"], 5);
    assert_eq!(v["video"]["field_order"], "tff");
    assert_eq!(v["video"]["pixel_format"], "yuv422p");
    assert!(v["audio"].is_null());
    assert!(std::fs::metadata(&ts).unwrap().len() > 500);
    let insp = state.handle(&post("/api/inspect", json!({ "path": ts_s })));
    assert_eq!(insp.status, 200, "{}", body_text(&insp));
    let iv = body_json(&insp);
    assert_eq!(iv["format"], "MPEG-TS");
    assert_eq!(iv["video track count"], 1);

    // --- BFF + yuv444p MP4 without audio renders as well ---
    let bff = tmp_path("sigbff", "mp4");
    let bff_s = bff.to_string_lossy().into_owned();
    let mut bff_spec = valid_signal(&bff_s);
    bff_spec["video"]["field_order"] = json!("bff");
    bff_spec["video"]["pixel_format"] = json!("yuv444p");
    bff_spec["video"]["transfer"] = json!("smpte2084");
    bff_spec["video"]["color_space"] = json!("bt2020");
    bff_spec["audio"]["content"] = json!("sweep");
    bff_spec["duration"] = json!({"hours": 0, "minutes": 0, "seconds": 0, "frames": 3});
    let resp = state.handle(&post("/api/test-signal", bff_spec));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert!(std::fs::metadata(&bff).unwrap().len() > 500);

    let _ = std::fs::remove_file(&mp4);
    let _ = std::fs::remove_file(&ts);
    let _ = std::fs::remove_file(&bff);
}

// ---------------------------------------------------------------------------
// Document edit session model
// ---------------------------------------------------------------------------

fn open_sample(state: &mut UiState) -> (PathBuf, String) {
    let mp4 = write_tmp("edit", "mp4", &sample_mp4());
    let path = mp4.to_string_lossy().into_owned();
    let resp = state.handle(&post("/api/inspect", json!({ "path": path })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    (mp4, path)
}

#[test]
fn document_edit_route_updates_engine_and_session_state() {
    let mut state = UiState::new();
    // No document open -> 400.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "metadata", "action": "add", "value": { "name": "X" } })));
    assert_eq!(resp.status, 400);
    assert!(body_json(&resp)["error"].as_str().unwrap().contains("no document open"));

    let (mp4, _path) = open_sample(&mut state);
    let initial = body_json(&state.handle(&get("/api/state")));
    assert_eq!(initial["edits"]["chapters"], json!([]));
    assert_eq!(initial["edits"]["flags"], json!([]));
    assert_eq!(initial["edits"]["metadata"], json!([]));
    assert!(initial["edits"]["clean_aperture"].is_null());

    // Crop and resize go through the Engine document.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "crop", "value": { "left": 10, "top": 20, "right": 30, "bottom": 40 } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "resize", "value": { "width": 1280, "height": 720 } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&state.handle(&post("/api/command", json!({ "command": "inspect video" }))));
    assert_eq!(v["replies"][0]["crop left"], 10);
    assert_eq!(v["replies"][0]["crop top"], 20);
    assert_eq!(v["replies"][0]["display width"], 1280);
    assert_eq!(v["replies"][0]["display height"], 720);
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["engine"]["document"]["video"]["crop_right"], 30);
    assert_eq!(s["engine"]["document"]["video"]["display_width"], 1280);

    // Clean aperture + PAR + colour + video language.
    for (field, value, check) in [
        ("clean_aperture", json!({"left": 2, "top": 4, "right": 6, "bottom": 8}), json!({"left": 2, "top": 4, "right": 6, "bottom": 8})),
        ("pixel_aspect_ratio", json!({"h": 16, "v": 11}), json!({"h": 16, "v": 11, "label": "16:11"})),
    ] {
        let resp = state.handle(&post("/api/document/edit", json!({ "field": field, "value": value })));
        assert_eq!(resp.status, 200, "{field}: {}", body_text(&resp));
        let s = body_json(&state.handle(&get("/api/state")));
        assert_eq!(s["edits"][field], check, "{field} not persisted");
    }
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "color",
        "value": { "primaries": "bt709", "matrix": "bt709", "transfer": "smpte2084", "range": "full" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "video_language", "value": "eng" })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));

    // Audio mute / solo / language (index 0 of 1 audio track).
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "audio", "index": 0, "value": { "mute": true, "solo": true, "language": "fra" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    // Subtitle language / encoding / timecode / start timecode.
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "subtitle",
        "value": { "language": "eng", "encoding": "UTF-8", "timecode_format": "30 NDF", "start_timecode": "01:00:00:00" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    // Trim.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "trim", "value": { "in_ms": 1000, "out_ms": 5000 } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));

    // Chapters: add, update, remove.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "chapter", "action": "add", "value": { "title": "Intro", "start_ms": 0 } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "chapter", "action": "add", "value": { "title": "Scene One", "start_ms": 1500 } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "chapter", "action": "update", "index": 1, "value": { "title": "Scene 1" } })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));

    // Flags: add, update, remove.
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "flag", "action": "add",
        "value": { "title": "Check frame", "details": "Review color", "start_ms": 100, "end_ms": 500, "level": "warning" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "flag", "action": "update", "index": 0, "value": { "details": "Reviewed", "level": "info" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));

    // Metadata add with and without raw key, then remove by name.
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "metadata", "action": "add", "value": { "name": "Camera Operator", "value": "Alex" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "metadata", "action": "add", "value": { "name": "Custom", "key": "raw_key_1", "value": "42" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));

    let s = body_json(&state.handle(&get("/api/state")));
    let e = &s["edits"];
    assert_eq!(e["clean_aperture"], json!({"left": 2, "top": 4, "right": 6, "bottom": 8}));
    assert_eq!(e["pixel_aspect_ratio"]["label"], "16:11");
    assert_eq!(e["color"], json!({"primaries": "bt709", "matrix": "bt709", "transfer": "smpte2084", "range": "full"}));
    assert_eq!(e["video_language"], "eng");
    assert_eq!(e["audio"]["0"], json!({"mute": true, "solo": true, "language": "fra"}));
    assert_eq!(e["subtitle"]["start_timecode"], "01:00:00:00");
    assert_eq!(e["trim"], json!({"in_ms": 1000, "out_ms": 5000}));
    assert_eq!(e["chapters"].as_array().unwrap().len(), 2);
    assert_eq!(e["chapters"][1]["title"], "Scene 1");
    assert_eq!(e["flags"].as_array().unwrap().len(), 1);
    assert_eq!(e["flags"][0]["details"], "Reviewed");
    assert_eq!(e["flags"][0]["level"], "info");
    assert_eq!(e["metadata"].as_array().unwrap().len(), 2);
    assert_eq!(e["metadata"][0], json!({"name": "Camera Operator", "key": "camera_operator", "value": "Alex"}));
    assert_eq!(e["metadata"][1], json!({"name": "Custom", "key": "raw_key_1", "value": "42"}));

    // Remove chapter, flag and metadata entries.
    assert_eq!(state.handle(&post("/api/document/edit", json!({ "field": "chapter", "action": "remove", "index": 0 }))).status, 200);
    assert_eq!(state.handle(&post("/api/document/edit", json!({ "field": "flag", "action": "remove", "index": 0 }))).status, 200);
    assert_eq!(state.handle(&post("/api/document/edit", json!({ "field": "metadata", "action": "remove", "name": "Custom" }))).status, 200);
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["edits"]["chapters"][0]["title"], "Scene 1");
    assert_eq!(s["edits"]["flags"], json!([]));
    assert_eq!(s["edits"]["metadata"].as_array().unwrap().len(), 1);
    assert_eq!(s["edits"]["metadata"][0]["name"], "Camera Operator");

    // Invalid edits are rejected with JSON 400 errors and leave state intact.
    let bad: Vec<Value> = vec![
        json!({"field": "bogus"}),
        json!({"field": 42}),
        json!({"field": "crop", "value": {"left": 5000, "top": 0, "right": 0, "bottom": 0}}),
        json!({"field": "resize", "value": {"width": 0, "height": 10}}),
        json!({"field": "clean_aperture", "value": {"left": 1}}),
        json!({"field": "pixel_aspect_ratio", "value": "1:0"}),
        json!({"field": "color", "value": {"primaries": "nope"}}),
        json!({"field": "audio", "index": 5, "value": {"mute": true}}),
        json!({"field": "audio", "index": 0, "value": {"mute": "yes"}}),
        json!({"field": "subtitle", "value": {"start_timecode": "01:99:00:00"}}),
        json!({"field": "trim", "value": {"in_ms": 5000, "out_ms": 1000}}),
        json!({"field": "chapter", "action": "add", "value": {"title": "", "start_ms": 0}}),
        json!({"field": "chapter", "action": "remove", "index": 9}),
        json!({"field": "flag", "action": "add", "value": {"title": "x", "start_ms": 500, "end_ms": 100}}),
        json!({"field": "flag", "action": "update", "index": 4, "value": {"title": "x"}}),
        json!({"field": "metadata", "action": "add", "value": {"name": ""}}),
        json!({"field": "metadata", "action": "remove", "name": "Missing"}),
    ];
    for body in bad {
        let resp = state.handle(&post("/api/document/edit", body.clone()));
        assert_eq!(resp.status, 400, "expected 400 for {body}: {}", body_text(&resp));
        assert!(body_json(&resp)["error"].is_string());
    }
    let s2 = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s2["edits"], s["edits"], "rejected edits must not mutate state");

    // Reset clears session edits.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "reset" })));
    assert_eq!(resp.status, 200);
    let s = body_json(&state.handle(&get("/api/state")));
    assert!(s["edits"]["clean_aperture"].is_null());
    assert_eq!(s["edits"]["metadata"], json!([]));
    assert_eq!(s["edits"]["trim"], json!({}));

    // Inspecting another file resets the session edits.
    state.handle(&post("/api/document/edit", json!({ "field": "video_language", "value": "deu" })));
    let wav = write_tmp("edit_wav", "wav", &{
        let data_len: u32 = 1600;
        let mut v = b"RIFF".to_vec();
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&16000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        v.resize(v.len() + data_len as usize, 0);
        v
    });
    let resp = state.handle(&post("/api/inspect", json!({ "path": wav.to_string_lossy() })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let s = body_json(&state.handle(&get("/api/state")));
    assert!(s["edits"]["video_language"].is_null());
    assert_eq!(s["edits"]["metadata"], json!([]));
    let _ = std::fs::remove_file(&mp4);
    let _ = std::fs::remove_file(&wav);
}

// ---------------------------------------------------------------------------
// Watch / reveal / iTunes catalog routes
// ---------------------------------------------------------------------------

#[test]
fn watch_and_reveal_routes_validate_and_work() {
    let mut state = UiState::new();
    let media = write_tmp("watch", "mp4", &sample_mp4());
    let path = media.to_string_lossy().into_owned();
    let q = query_path(&path);

    assert_eq!(state.handle(&get("/api/watch")).status, 400);
    assert_eq!(state.handle(&get("/api/watch?path=")).status, 400);
    assert_eq!(state.handle(&get(&format!("/api/watch?path={}", query_path("C:/definitely/not/here/opensight_watch_missing.bin")))).status, 404);
    assert_eq!(state.handle(&post("/api/watch", json!({}))).status, 405);
    let resp = state.handle(&get(&format!("/api/watch?path={q}")));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "file watch");
    assert_eq!(v["exists"], true);
    assert_eq!(v["path"], path);
    assert_eq!(v["size"].as_u64().unwrap(), std::fs::metadata(&media).unwrap().len());
    assert!(v["modified_unix"].as_u64().is_some());

    // Reveal dry-run reports the platform command without launching anything.
    assert_eq!(state.handle(&get("/api/reveal")).status, 405);
    assert_eq!(state.handle(&post("/api/reveal", json!({}))).status, 400);
    assert_eq!(state.handle(&post("/api/reveal", json!({"path": "C:/definitely/not/here/opensight_reveal_missing.mp4", "dry_run": true}))).status, 404);
    let resp = state.handle(&post("/api/reveal", json!({"path": path, "dry_run": true})));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "reveal");
    assert_eq!(v["dry_run"], true);
    assert_eq!(v["revealed"], false);
    assert_eq!(v["path"], path);
    assert!(v["directory"].as_str().is_some());
    assert!(!v["program"].as_str().unwrap_or("").is_empty());
    assert!(v["args"].as_array().unwrap().iter().any(|a| a.as_str().unwrap_or("").contains(&path) || a.as_str() == Some(v["directory"].as_str().unwrap())));
    let _ = std::fs::remove_file(&media);
}

#[test]
fn itunes_rules_route_exposes_nine_profiles_and_rule_catalog() {
    let mut state = UiState::new();
    let resp = state.handle(&get("/api/itunes/rules"));
    assert_eq!(resp.status, 200);
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["profiles"].as_array().unwrap().len(), 9);
    assert_eq!(v["rules"].as_array().unwrap().len(), 69);
    assert_eq!(v["territories"], 250);
    assert_eq!(v["profiles"][8]["name"], "Film (HD)");
    assert_eq!(state.handle(&post("/api/itunes/rules", json!({}))).status, 405);

    // Validation report still works through the existing route for the iTMS UI flow.
    let payload = json!({
        "package": {
            "package_name": "My_Film_Package",
            "asset_type": "Feature",
            "provider_name": "Partner Label",
            "preview_territory": "Worldwide (WW)",
            "metadata_language": "en-US",
            "primary_asset_locale": "en-US",
            "primary_asset_name": "primary.mov",
            "profile": 8
        }
    });
    let resp = state.handle(&post("/api/itunes/validate", payload));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "itunes validation");
    assert_eq!(v["profile"]["name"], "Film (HD)");
    assert!(v["violations"].is_array());
}

// ---------------------------------------------------------------------------
// Embedded UI assets
// ---------------------------------------------------------------------------

#[test]
fn ui_assets_include_all_new_dialogs_controls_and_wiring() {
    for id in [
        // New Test Signal dialog
        "signal-dialog", "signal-form", "signal-output", "signal-container",
        "signal-res-preset", "signal-width", "signal-height", "signal-fps",
        "signal-pixfmt", "signal-field", "signal-par", "signal-colorspace",
        "signal-range", "signal-transfer", "signal-pattern", "signal-matte",
        "signal-burnin", "signal-overlay-frame_counter", "signal-overlay-moving_rectangle",
        "signal-overlay-noise", "signal-overlay-random_rectangles",
        "signal-overlay-picture_properties", "signal-overlay-timecode",
        "signal-audio-include", "signal-audio-rate", "signal-audio-format",
        "signal-audio-channels", "signal-audio-content", "signal-audio-tone",
        "signal-audio-atten", "signal-hours", "signal-minutes", "signal-seconds",
        "signal-frames", "signal-cancel", "signal-ok", "signal-validation", "signal-error",
        // Export Details + Progress
        "export-details-dialog", "export-details-cancel", "export-details-confirm",
        "export-confirm-rows", "export-confirm-args", "export-progress-dialog",
        "export-progress-list", "export-progress-close", "export-progress-clear",
        "export-progress-open",
        // Add Metadata + Support Information
        "add-metadata-dialog", "add-metadata-form", "add-metadata-name", "add-metadata-key",
        "add-metadata-value", "add-metadata-cancel", "add-metadata-add", "add-metadata-error",
        "support-dialog", "support-case", "support-reveal", "support-copy", "support-output",
        "support-close",
        // Preferences tabs + fields
        "pref-tab-general", "pref-tab-update", "pref-tab-display", "pref-tab-audio",
        "pref-panel-general", "pref-panel-update", "pref-panel-display", "pref-panel-audio",
        "pref-watch-growing", "pref-update-auto", "pref-update-check", "pref-version",
        "pref-last-checked", "pref-update-status", "pref-hw-decode", "pref-hw-render",
        "pref-hw-status", "pref-reduced-scale", "pref-decode-scale", "pref-log-transfer",
        "pref-external-audio-lock", "pref-drc-mode", "pref-drc-cut", "pref-drc-boost",
        // iTunes metadata + validation
        "itunes-metadata-dialog", "itunes-metadata-form", "itunes-package-name",
        "itunes-provider", "itunes-locale", "itunes-title", "itunes-title-locale",
        "itunes-vendor-id", "itunes-asset-type", "itunes-territory", "itunes-metadata-lang",
        "itunes-primary-locale", "itunes-primary-name", "itunes-profile", "itunes-asset-path",
        "itunes-timecode-format", "itunes-out-dir", "itunes-metadata-cancel",
        "itunes-metadata-continue", "itunes-validation-dialog", "itunes-validation-profile",
        "itunes-validation-summary", "itunes-errors-table", "itunes-validation-continue",
        "itunes-validation-revalidate", "itunes-validation-cancel", "itunes-build-result",
    ] {
        assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "index.html missing control id {id}");
    }
    for label in [
        "New Test Signal", "Video", "Audio", "Duration", "Container", "Timecode",
        "Export Details", "Export Progress",
        "Export with the following parameters?", "Add Metadata", "Raw Key", "Name",
        "Support Information", "Case Number", "Reveal", "Cancel", "Clear",
        "General", "Update", "Display",
        "iTunes Store Package Metadata", "iTunes Store Package Validation",
        "Continue", "Build Package",
    ] {
        assert!(INDEX_HTML.contains(label), "index.html missing label {label}");
    }
    let combined = format!("{INDEX_HTML}\n{APP_JS}");
    for label in ["Container:", "Video:", "Audio:", "Timecode:", "Restrictions:"] {
        assert!(combined.contains(label), "export details row label {label} missing from embedded assets");
    }
    // The Export Details / Progress rows are rendered into the modal containers.
    assert!(INDEX_HTML.contains("itunes-errors-table"));
    // Both profile selectors list the 9 documented profiles.
    let meta_profile_section = {
        let start = INDEX_HTML.find("id=\"itunes-profile\"").unwrap();
        let end = INDEX_HTML[start..].find("</select>").unwrap() + start;
        &INDEX_HTML[start..end]
    };
    let val_profile_section = {
        let start = INDEX_HTML.find("id=\"itunes-validation-profile\"").unwrap();
        let end = INDEX_HTML[start..].find("</select>").unwrap() + start;
        &INDEX_HTML[start..end]
    };
    let profiles = [
        "Music Video (NTSC)", "Music Video (PAL)", "Music Video (HD)",
        "Television (NTSC)", "Television (PAL)", "Television (HD)",
        "Film (NTSC)", "Film (PAL)", "Film (HD)",
    ];
    for profile in profiles {
        assert!(meta_profile_section.contains(profile), "metadata profile select missing {profile}");
        assert!(val_profile_section.contains(profile), "validation profile select missing {profile}");
    }

    for needle in [
        "/api/test-signal", "/api/document/edit", "/api/watch", "/api/reveal",
        "/api/hwaccel", "/api/itunes/validate", "/api/itunes/build",
        "openSignalDialog", "validateSignalForm", "submitSignal",
        "openExportDetails", "confirmExportDetails", "performExport",
        "openExportProgress", "renderExportProgress", "cancelExportJob", "revealExportJob",
        "clearExportJobs", "AbortController", "export-progress-dialog",
        "openAddMetadataDialog", "submitAddMetadata", "openSupportDialog", "buildSupportReport",
        "revealSupportInfo", "switchPrefTab", "checkForUpdates", "loadHwaccelAvailability",
        "hwaccelSummary", "applyAudioPrefs", "drcGain", "checkGrowingFile",
        "applyDocEdit", "audio_language", "clean_aperture", "pixel_aspect_ratio",
        "video_language", "openItunesMetadataDialog", "continueItunesMetadata",
        "runItunesValidation", "buildItunesPackage", "buildItunesMedia",
        "iTunesValidationTable", "ITUNES_PROFILES",
        "new-test-signal", "add-metadata", "support-info", "itunes-package", "export-progress",
    ] {
        assert!(APP_JS.contains(needle), "app.js missing wiring piece {needle}");
    }
    for needle in [
        "new-test-signal", "add-metadata", "support-info", "itunes-package", "export-progress",
        "export-details-dialog", "export-progress-dialog", "itunes-validation-dialog",
    ] {
        assert!(APP_JS.contains(needle), "app.js missing dialog/menu wiring {needle}");
    }
    assert!(APP_JS.contains("`/api/watch?path=${encodeURIComponent(path)}`"));
    assert!(APP_JS.contains("postJson('/api/test-signal'") || APP_JS.contains("postJson('/api/test-signal'"));
    assert!(APP_JS.contains("postJson('/api/itunes/validate'"));
    assert!(APP_JS.contains("postJson('/api/itunes/build'"));
    assert!(APP_JS.contains("fetchJson('/api/hwaccel')"));
    assert!(APP_JS.contains("postJson('/api/reveal'"));

    // Self-contained assets: no remote URLs introduced and no vendor names added.
    for (name, text) in [("index.html", INDEX_HTML), ("app.js", APP_JS), ("style.css", STYLE_CSS)] {
        for needle in ["//cdn.", "fonts.googleapis", "unpkg.com", "jsdelivr", "cdnjs"] {
            assert!(!text.contains(needle), "{name} must not reference {needle}");
        }
        for vendor in ["Telestream", "Wirecast", "NewTek", "NVIDIA"] {
            assert!(!text.contains(vendor), "{name} must not mention vendor/product name {vendor}");
        }
    }
    assert!(!APP_JS.contains("http://") && !APP_JS.contains("https://"));
    assert!(!STYLE_CSS.contains("http://") && !STYLE_CSS.contains("https://"));
    for line in INDEX_HTML.lines() {
        if line.contains("http://") || line.contains("https://") {
            assert!(line.contains("xmlns='http://www.w3.org/2000/svg'"), "unexpected URL line: {line}");
        }
    }
    for needle in [
        ".pref-tabs", ".pref-tab.is-active", ".signal-section", ".signal-grid",
        ".export-confirm-row", ".export-progress-row", ".itunes-grid", ".insp-edit-panel",
        ".dprop-badge.is-live",
    ] {
        assert!(STYLE_CSS.contains(needle), "style.css missing class {needle}");
    }
    let _ = ui::PRODUCT;
}
