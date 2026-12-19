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
            "base_pattern": "bars", "matte": "#101820", "qr_ecc": "l",
            "overlays": ["frame_counter", "moving_rectangle", "noise", "random_rectangles", "picture_properties", "timecode", "qr"],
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
        (valid_signal(&out_s).tap(|v| v["video"]["overlays"] = json!(["barcode"])), "overlays"),
        (valid_signal(&out_s).tap(|v| v["video"]["burn_in"] = json!("x".repeat(33))), "burn_in"),
        (valid_signal(&out_s).tap(|v| v["video"]["qr_ecc"] = json!("x")), "qr_ecc"),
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
    assert_eq!(v["video"]["overlays"].as_array().unwrap().len(), 7);
    assert!(v["video"]["overlays"].as_array().unwrap().iter().any(|o| o == "qr"));
    assert_eq!(v["video"]["qr_ecc"], "L");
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
        "signal-overlay-picture_properties", "signal-overlay-timecode", "signal-overlay-qr", "signal-qr-ecc",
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
        "/api/export/start", "/api/export/status", "/api/export/cancel", "/api/export/clear",
        "openSignalDialog", "validateSignalForm", "submitSignal",
        "openExportDetails", "confirmExportDetails", "performExport",
        "openExportProgress", "renderExportProgress", "cancelExportJob", "revealExportJob",
        "clearExportJobs", "export-progress-dialog", "buildAsyncExportRequest",
        "pollExportJob", "stripCpuVideoEncodeArgs", "hw_decode",
        "export_overrides", "overridePixelFormat", "frameScaleSpec", "frameUrl",
        "openAddMetadataDialog", "submitAddMetadata", "openSupportDialog", "buildSupportReport",
        "revealSupportInfo", "switchPrefTab", "checkForUpdates", "loadHwaccelAvailability",
        "hwaccelSummary", "applyAudioPrefs", "drcGain", "checkGrowingFile",
        "applyDocEdit", "audio_language", "clean_aperture", "pixel_aspect_ratio",
        "video_language", "openItunesMetadataDialog", "continueItunesMetadata",
        "runItunesValidation", "buildItunesPackage", "buildItunesMedia",
        "iTunesValidationTable", "ITUNES_PROFILES",
        "new-test-signal", "add-metadata", "support-info", "itunes-package", "export-progress",
        "qr_ecc", "parseScaleFactor", "overrideAudioEncoder", "overrideCompatibilityError",
        "audio_codec", "audio_bitrate", "mediaUrl", "stream_copy", "hw_fallback_reason",
        "tone_map", "streamCopy", "hwFallbackReason", "toneMap",
    ] {
        assert!(APP_JS.contains(needle), "app.js missing wiring piece {needle}");
    }
    assert!(APP_JS.contains("scale=${scale.text}") || APP_JS.contains("&scale="));
    assert!(APP_JS.contains("signal-qr-ecc"));
    assert!(APP_JS.contains("SIGNAL_OVERLAYS = ['frame_counter', 'moving_rectangle', 'noise', 'random_rectangles', 'picture_properties', 'timecode', 'qr']"));
    assert!(APP_JS.contains("export-confirm-edit") || APP_JS.contains("export-confirm"));
    assert!(APP_JS.contains("postJson('/api/export/cancel'"));
    assert!(APP_JS.contains("fetchJson(`/api/export/status?id=${job.serverId}`)"));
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
    assert!(APP_JS.contains("postJson('/api/export/start'") || APP_JS.contains("postJson('/api/export/start'"));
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

// ---------------------------------------------------------------------------
// Follow-up tests: async export jobs, cancellation, overrides, hw decode, frame scale
// ---------------------------------------------------------------------------

fn sample_wav_bytes(seconds: f64) -> Vec<u8> {
    let sr = 48000u32;
    let frames = ((sr as f64) * seconds) as usize;
    let mut data = Vec::with_capacity(frames * 4);
    for n in 0..frames {
        let v = (0.2 * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / sr as f64).sin() * 32767.0).round() as i16;
        data.extend_from_slice(&v.to_le_bytes());
        data.extend_from_slice(&v.to_le_bytes());
    }
    let data_len = data.len() as u32;
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data_len).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&sr.to_le_bytes());
    wav.extend_from_slice(&(sr * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data_len.to_le_bytes());
    wav.extend_from_slice(&data);
    wav
}

fn ffmpeg_available() -> bool {
    opensight_engine::ffmpeg::capability()["available"] == true
}

/// Generate a tiny real H.264/AAC MP4 with FFmpeg's lavfi inputs.
fn make_real_mp4(tag: &str, seconds: &str, w: &str, h: &str) -> PathBuf {
    let out = tmp_path(tag, "mp4");
    let out_s = out.to_string_lossy().into_owned();
    let dur = format!("duration={seconds}");
    let size = format!("size={w}x{h}");
    let status = std::process::Command::new(opensight_engine::ffmpeg::ffmpeg_bin())
        .args([
            "-y", "-v", "error",
            "-f", "lavfi", "-i", &format!("testsrc2={size}:rate=25:{dur}"),
            "-f", "lavfi", "-i", &format!("sine=frequency=1000:sample_rate=48000:{dur}"),
            "-c:v", "libx264", "-preset", "veryfast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-shortest", &out_s,
        ])
        .status()
        .expect("spawn ffmpeg");
    assert!(status.success(), "ffmpeg test input generation failed");
    out
}

fn png_dimensions(bytes: &[u8]) -> (u32, u32) {
    assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "not a PNG");
    let w = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let h = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    (w, h)
}

#[test]
fn export_job_routes_validate_and_run_to_completion() {
    let mut state = UiState::new();
    // Method and validation checks.
    assert_eq!(state.handle(&get("/api/export/start")).status, 405);
    assert_eq!(state.handle(&post("/api/export/jobs", json!({}))).status, 405);
    assert_eq!(state.handle(&get("/api/export/status")).status, 400);
    assert_eq!(state.handle(&get("/api/export/status?id=abc")).status, 400);
    assert_eq!(state.handle(&get("/api/export/status?id=999")).status, 404);
    assert_eq!(state.handle(&get("/api/export/cancel")).status, 405);
    assert_eq!(state.handle(&post("/api/export/cancel", json!({}))).status, 400);
    assert_eq!(state.handle(&post("/api/export/cancel", json!({"id": 999}))).status, 404);
    assert_eq!(state.handle(&get("/api/export/clear")).status, 405);
    assert_eq!(state.handle(&post("/api/export/start", json!({}))).status, 400);
    assert_eq!(state.handle(&post("/api/export/start", json!({"input": "missing-async-xyz.wav", "output": "x.wav"}))).status, 404);

    let jobs = body_json(&state.handle(&get("/api/export/jobs")));
    assert_eq!(jobs["kind"], "export jobs");
    assert_eq!(jobs["jobs"], json!([]));

    if !ffmpeg_available() {
        eprintln!("skipping async export job run: ffmpeg not available");
        return;
    }
    let input = write_tmp("async_in", "wav", &sample_wav_bytes(0.3));
    let output = tmp_path("async_out", "wav");
    // tone_map is accepted for async jobs; malformed tone_map options are 400.
    let bad = state.handle(&post("/api/export/start", json!({
        "input": input.to_string_lossy(), "output": output.to_string_lossy(),
        "args": ["-c", "copy"], "tone_map": {}
    })));
    assert_eq!(bad.status, 400);
    assert!(body_json(&bad)["error"].as_str().unwrap().contains("tone_map"));

    let resp = state.handle(&post("/api/export/start", json!({
        "input": input.to_string_lossy(), "output": output.to_string_lossy(),
        "args": ["-c", "copy"]
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let start = body_json(&resp);
    assert_eq!(start["kind"], "export job");
    let id = start["id"].as_u64().expect("job id");
    assert_eq!(id, 1);
    assert_eq!(start["status"], "running");
    assert_eq!(start["job"]["output"], output.to_string_lossy().as_ref());

    let mut finished = None;
    for _ in 0..200 {
        let s = body_json(&state.handle(&get(&format!("/api/export/status?id={id}"))));
        assert_eq!(s["kind"], "export status");
        let job = &s["job"];
        assert_eq!(job["id"], 1);
        if job["status"] != "running" {
            finished = Some(job.clone());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let job = finished.expect("async export job must finish");
    assert_eq!(job["status"], "ok", "job failed: {job}");
    assert!(job["size"].as_u64().unwrap() > 0);
    assert_eq!(job["progress"].as_f64(), Some(1.0));
    assert!(job["finished_at"].as_u64().is_some());
    assert_eq!(job["stream_copy"], true, "copy job must report stream_copy");
    assert!(job["tone_map"].is_null());
    assert!(job["hw_fallback_reason"].is_null());
    assert_eq!(job["hw_decode"]["requested"], Value::Null);
    assert!(output.exists() && std::fs::metadata(&output).unwrap().len() == job["size"].as_u64().unwrap());

    let list = body_json(&state.handle(&get("/api/export/jobs")));
    assert_eq!(list["jobs"].as_array().unwrap().len(), 1);
    let clear = body_json(&state.handle(&post("/api/export/clear", json!({}))));
    assert_eq!(clear["kind"], "export clear");
    assert_eq!(clear["removed"], 1);
    assert_eq!(clear["jobs"], json!([]));
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
}

#[test]
fn export_job_cancel_kills_ffmpeg_and_removes_partial_output() {
    if !ffmpeg_available() {
        eprintln!("skipping export cancel test: ffmpeg not available");
        return;
    }
    let input = make_real_mp4("cancel_in", "0.4", "320", "180");
    let output = tmp_path("cancel_out", "mp4");
    let out_s = output.to_string_lossy().into_owned();
    let mut state = UiState::new();
    // A deliberately long encode: a second lavfi input looped/limited to 120 s at 720p, slow preset.
    let resp = state.handle(&post("/api/export/start", json!({
        "input": input.to_string_lossy(),
        "output": out_s,
        "args": [
            "-f", "lavfi", "-i", "testsrc2=size=1280x720:rate=30:duration=600",
            "-map", "1:v:0", "-t", "120", "-c:v", "libx264", "-preset", "slow", "-an"
        ]
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let id = body_json(&resp)["id"].as_u64().unwrap();
    // Give ffmpeg a moment to start encoding before cancelling.
    for _ in 0..40 {
        let s = body_json(&state.handle(&get(&format!("/api/export/status?id={id}"))));
        if s["job"]["status"] != "running" {
            panic!("long encode finished before cancel could be tested: {s}");
        }
        if output.exists() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    std::thread::sleep(std::time::Duration::from_millis(120));
    let cancel = state.handle(&post("/api/export/cancel", json!({ "id": id })));
    assert_eq!(cancel.status, 200, "{}", body_text(&cancel));
    let cancel_json = body_json(&cancel);
    assert_eq!(cancel_json["kind"], "export cancel");
    assert_eq!(cancel_json["job"]["cancel_requested"], true);

    let started = std::time::Instant::now();
    let mut cancelled = None;
    while started.elapsed() < std::time::Duration::from_secs(5) {
        let s = body_json(&state.handle(&get(&format!("/api/export/status?id={id}"))));
        let job = &s["job"];
        if job["status"] != "running" {
            cancelled = Some(job.clone());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let job = cancelled.expect("cancel must stop the job within 5 s");
    assert_eq!(job["status"], "cancelled", "job: {job}");
    assert_eq!(job["cancel_requested"], true);
    assert!(job["error"].as_str().unwrap_or("").contains("cancelled"));
    assert!(job["finished_at"].as_u64().is_some());
    assert!(!output.exists(), "partial output must be removed on cancel");
    assert!(started.elapsed() < std::time::Duration::from_secs(5));

    // Cancelling an already finished job just returns its state.
    let again = state.handle(&post("/api/export/cancel", json!({ "id": id })));
    assert_eq!(again.status, 200);
    assert_eq!(body_json(&again)["job"]["status"], "cancelled");
    // Clear removes the cancelled job from the server registry.
    let cleared = body_json(&state.handle(&post("/api/export/clear", json!({}))));
    assert_eq!(cleared["removed"], 1);
    let _ = std::fs::remove_file(&input);
}

#[test]
fn transcode_route_applies_overrides_and_hw_decode_with_cpu_fallback() {
    let mut state = UiState::new();
    if !ffmpeg_available() {
        eprintln!("skipping transcode override/hw decode test: ffmpeg not available");
        return;
    }
    let input = make_real_mp4("ovr_in", "0.6", "320", "180");
    let input_s = input.to_string_lossy().into_owned();

    // Invalid override/hw_decode payloads are 400 JSON errors.
    for (field, value) in [
        ("hw_decode", json!("bogus")),
        ("hw_decode", json!(42)),
    ] {
        let mut body = json!({
            "input": input_s, "output": tmp_path("bad", "mp4").to_string_lossy(), "args": []
        });
        body[field] = value;
        let resp = state.handle(&post("/api/transcode", body));
        assert_eq!(resp.status, 400, "{field} invalid should be 400: {}", body_text(&resp));
        assert!(body_json(&resp)["error"].is_string());
    }
    for ov in [
        json!({"codec": "vp8"}),
        json!({"bitrate": "fast"}),
        json!({"frame_rate": 0}),
        json!({"frame_rate": 500}),
        json!({"pixel_format": "yuv999p"}),
        json!({"bit_depth": 9}),
        json!({"chroma_subsampling": "4:1:1"}),
        json!({"alpha_channel": "yes"}),
        json!({"duration_ms": 0}),
        json!({"nonsense": 1}),
    ] {
        let resp = state.handle(&post("/api/transcode", json!({
            "input": input_s, "output": tmp_path("badov", "mp4").to_string_lossy(), "overrides": ov
        })));
        assert_eq!(resp.status, 400, "expected 400 for overrides {ov}: {}", body_text(&resp));
    }
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": tmp_path("badov", "mp4").to_string_lossy(), "overrides": "nope"
    })));
    assert_eq!(resp.status, 400);

    // Legacy CPU transcode with an overrides object: codec H.264, 300k, 10 fps,
    // yuv444p and an explicit container muxer (.out output, -f mp4 applied).
    let out_bin = tmp_path("ovr_out", "out");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s,
        "output": out_bin.to_string_lossy(),
        "args": [],
        "overrides": {
            "codec": "h264", "bitrate": "300k", "frame_rate": 10,
            "pixel_format": "yuv444p", "container": "mp4"
        }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "transcoded");
    assert_eq!(v["size"].as_u64().unwrap(), std::fs::metadata(&out_bin).unwrap().len());
    let args = v["args"].as_array().unwrap().iter().filter_map(Value::as_str).collect::<Vec<_>>();
    assert!(args.windows(2).any(|w| w == ["-c:v", "libx264"]), "codec override arg missing: {args:?}");
    assert!(args.windows(2).any(|w| w == ["-b:v", "300k"]), "bitrate override arg missing");
    assert!(args.windows(2).any(|w| w == ["-r", "10"]), "frame_rate override arg missing");
    assert!(args.windows(2).any(|w| w == ["-pix_fmt", "yuv444p"]), "pixel_format override arg missing");
    assert!(args.windows(2).any(|w| w == ["-f", "mp4"]), "container override arg missing");
    let probe = opensight_engine::ffmpeg::probe_json(out_bin.to_str().unwrap()).expect("probe overridden output");
    let video = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").expect("video stream");
    assert_eq!(video["codec_name"], "h264", "video stream: {video}");
    assert_eq!(video["pix_fmt"], "yuv444p", "video stream: {video}");
    // -r 10 sets a 10 fps frame rate (probe reports it as r_frame_rate or avg_frame_rate).
    let rates = [video["r_frame_rate"].as_str().unwrap_or(""), video["avg_frame_rate"].as_str().unwrap_or("")];
    assert!(rates.iter().any(|r| r.starts_with("10/")), "expected 10 fps, got {rates:?}");
    let _ = std::fs::remove_file(&out_bin);

    // Legacy transcode with hw_decode: accepted, validated at runtime, CPU fallback reported.
    let out_dec = tmp_path("hwdec_legacy", "mp4");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": out_dec.to_string_lossy(), "args": ["-c", "copy"], "hw_decode": "auto"
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "transcoded");
    assert_eq!(v["hw_decode"]["requested"], "auto");
    assert!(v["hw_decode"]["attempts"].as_u64().unwrap() >= 1);
    let used = &v["hw_decode"]["used"];
    let fallback = v["hw_decode"]["fallback"].as_bool().unwrap();
    assert!(used.is_string() || used.is_null());
    assert_eq!(fallback, used.is_null());
    assert!(out_dec.exists());
    let _ = std::fs::remove_file(&out_dec);

    // Hardware-encode request path with hw_decode (explicit CPU prefer still exercises
    // the documented encode/hw_decode report; hardware availability varies by host).
    let out_hw = tmp_path("hwenc", "mp4");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": out_hw.to_string_lossy(), "args": [],
        "codec": "h264", "prefer": "cpu", "hw_decode": "qsv", "bitrate": "400k"
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "transcoded");
    assert_eq!(v["encoder"], "libx264");
    assert_eq!(v["hardware"], false);
    assert!(v["size"].as_u64().unwrap() > 0);
    assert_eq!(v["hw_decode"]["requested"], "qsv");
    assert!(v["hw_decode"]["attempts"].as_u64().unwrap() >= 1);
    assert!(out_hw.exists());
    let _ = std::fs::remove_file(&out_hw);
    let _ = std::fs::remove_file(&input);
}

#[test]
fn frame_route_supports_scale_for_reduced_size_png() {
    let mut state = UiState::new();
    if !ffmpeg_available() {
        eprintln!("skipping frame scale test: ffmpeg not available");
        return;
    }
    let input = make_real_mp4("scale_in", "0.5", "320", "180");
    let q = query_path(&input.to_string_lossy());

    let full = state.handle(&get(&format!("/api/frame?path={q}&t=0.1")));
    assert_eq!(full.status, 200, "{}", body_text(&full));
    assert_eq!(png_dimensions(&full.body), (320, 180));

    for (param, expected) in [
        ("1/4", (80, 45)),
        ("1/2", (160, 90)),
        ("0.25", (80, 45)),
        ("50%", (160, 90)),
        ("25", (80, 45)),
    ] {
        let resp = state.handle(&get(&format!("/api/frame?path={q}&t=0.1&scale={param}")));
        assert_eq!(resp.status, 200, "scale={param}: {}", body_text(&resp));
        assert_eq!(resp.content_type, "image/png");
        assert_eq!(png_dimensions(&resp.body), expected, "scale={param}");
        assert!(resp.body.len() < full.body.len(), "scaled PNG should be smaller for scale={param}");
    }
    for bad in ["0", "-1", "abc", "1/0", "2/1", "200%", "", "0/4"] {
        let resp = state.handle(&get(&format!("/api/frame?path={q}&t=0.1&scale={bad}")));
        assert_eq!(resp.status, 400, "scale={bad} should be 400");
        assert!(body_json(&resp)["error"].is_string());
    }
    let _ = std::fs::remove_file(&input);
}

#[test]
fn document_edit_export_overrides_validate_merge_and_clear() {
    let mut state = UiState::new();
    let (mp4, _path) = open_sample(&mut state);

    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "export_overrides",
        "value": {
            "codec": "h264", "bitrate": "5M", "bit_depth": 10,
            "chroma_subsampling": "4:2:2", "alpha_channel": true,
            "duration_ms": 2500, "frame_rate": 30, "container": "ts",
            "audio_codec": "aac", "audio_bitrate": "128k", "scale": "50%"
        }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let s = body_json(&state.handle(&get("/api/state")));
    let ov = &s["edits"]["export_overrides"];
    assert_eq!(ov["codec"], "h264");
    assert_eq!(ov["bitrate"], "5M");
    assert_eq!(ov["bit_depth"], 10);
    assert_eq!(ov["chroma_subsampling"], "4:2:2");
    assert_eq!(ov["alpha_channel"], true);
    assert_eq!(ov["duration_ms"], 2500);
    assert_eq!(ov["frame_rate"].as_f64(), Some(30.0));
    assert_eq!(ov["container"], "ts");
    assert_eq!(ov["audio_codec"], "aac");
    assert_eq!(ov["audio_bitrate"], "128k");
    assert_eq!(ov["scale"], "1/2", "percentage scale normalises to a reduced fraction");

    // Partial update merges and null/empty values clear individual keys.
    let resp = state.handle(&post("/api/document/edit", json!({
        "field": "export_overrides",
        "value": { "bitrate": "8000k", "codec": null, "frame_rate": "29.97", "video_codec": "hevc", "scale": "1/4", "audio_bitrate": "192k" }
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let s = body_json(&state.handle(&get("/api/state")));
    let ov = &s["edits"]["export_overrides"];
    assert_eq!(ov["codec"], "hevc", "alias video_codec and merge order");
    assert_eq!(ov["bitrate"], "8000k");
    assert_eq!(ov["frame_rate"].as_f64(), Some(29.97));
    assert_eq!(ov["bit_depth"], 10);
    assert_eq!(ov["scale"], "1/4");
    assert_eq!(ov["audio_bitrate"], "192k");

    // Clearing a key via null.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "export_overrides", "value": { "alpha_channel": null, "container": "" } })));
    assert_eq!(resp.status, 200);
    let s = body_json(&state.handle(&get("/api/state")));
    assert!(s["edits"]["export_overrides"].get("alpha_channel").is_none());
    assert!(s["edits"]["export_overrides"].get("container").is_none());
    assert_eq!(s["edits"]["export_overrides"]["bitrate"], "8000k");

    // Invalid values are rejected and leave state untouched.
    let before = s["edits"]["export_overrides"].clone();
    for value in [
        json!({"codec": "vp8"}),
        json!({"bitrate": "fast"}),
        json!({"frame_rate": 0}),
        json!({"frame_rate": 500}),
        json!({"pixel_format": "nope"}),
        json!({"bit_depth": 9}),
        json!({"chroma_subsampling": "4:1:1"}),
        json!({"alpha_channel": "yes"}),
        json!({"duration_ms": 0}),
        json!({"container": "avi"}),
        json!({"audio_codec": "vorbis"}),
        json!({"audio_bitrate": "fast"}),
        json!({"scale": "2/1"}),
        json!({"scale": "200%"}),
        json!({"scale": "abc"}),
        json!({"unknown_key": 1}),
    ] {
        let resp = state.handle(&post("/api/document/edit", json!({ "field": "export_overrides", "value": value.clone() })));
        assert_eq!(resp.status, 400, "expected 400 for override {value}: {}", body_text(&resp));
    }
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "export_overrides", "value": "nope" })));
    assert_eq!(resp.status, 400);
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["edits"]["export_overrides"], before);

    // null clears all overrides; reset also restores the empty object.
    let resp = state.handle(&post("/api/document/edit", json!({ "field": "export_overrides", "value": null })));
    assert_eq!(resp.status, 200);
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["edits"]["export_overrides"], json!({}));
    state.handle(&post("/api/document/edit", json!({ "field": "export_overrides", "value": { "codec": "av1" } })));
    state.handle(&post("/api/document/edit", json!({ "field": "reset" })));
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["edits"]["export_overrides"], json!({}));
    let _ = std::fs::remove_file(&mp4);
}

// ---------------------------------------------------------------------------
// Final follow-up tests: tone-map async, deterministic decode fallback, WebM VP9,
// audio/scale overrides, compatibility guidance, scaled media proxy
// ---------------------------------------------------------------------------

#[test]
fn export_job_supports_tone_map_and_cancellation() {
    if !ffmpeg_available() {
        eprintln!("skipping async tone-map job test: ffmpeg not available");
        return;
    }
    let mut state = UiState::new();
    let input = make_real_mp4("tmjob_in", "0.4", "160", "90");
    let output = tmp_path("tmjob_out", "mp4");
    let resp = state.handle(&post("/api/export/start", json!({
        "input": input.to_string_lossy(),
        "output": output.to_string_lossy(),
        "args": [],
        "tone_map": {"transfer": "pq", "max_display_luminance": 1000}
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let id = body_json(&resp)["id"].as_u64().unwrap();
    let mut finished = None;
    for _ in 0..400 {
        let s = body_json(&state.handle(&get(&format!("/api/export/status?id={id}"))));
        let job = &s["job"];
        if job["status"] != "running" {
            finished = Some(job.clone());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
    let job = finished.expect("async tone-map job must finish");
    assert_eq!(job["status"], "ok", "tone-map job failed: {job}");
    assert!(job["size"].as_u64().unwrap() > 0);
    assert_eq!(job["progress"].as_f64(), Some(1.0));
    assert_eq!(job["tone_map"]["applied"], true);
    assert_eq!(job["tone_map"]["path"], "cpu-lut");
    assert_eq!(job["tone_map"]["cpuLut"], true);
    assert_eq!(job["tone_map"]["width"], 160);
    assert_eq!(job["tone_map"]["height"], 90);
    assert!(job["tone_map"]["frames"].as_u64().unwrap() >= 1);
    assert_eq!(job["stream_copy"], false);
    assert!(output.exists() && std::fs::metadata(&output).unwrap().len() == job["size"].as_u64().unwrap());
    let probe = opensight_engine::ffmpeg::probe_json(output.to_str().unwrap()).expect("probe tone-map output");
    assert!(probe["streams"].as_array().unwrap().iter().any(|s| s["codec_type"] == "video"));

    // Cancellable tone-map: use a longer/larger input and slow encoder, then cancel.
    let long_in = make_real_mp4("tmjob_long", "10", "640", "360");
    let cancel_out = tmp_path("tmjob_cancel", "mp4");
    let resp = state.handle(&post("/api/export/start", json!({
        "input": long_in.to_string_lossy(),
        "output": cancel_out.to_string_lossy(),
        "args": ["-c:v", "libx264", "-preset", "slow", "-crf", "18", "-pix_fmt", "yuv420p"],
        "tone_map": {"transfer": "hlg", "max_display_luminance": 1000}
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let cid = body_json(&resp)["id"].as_u64().unwrap();
    // Give the worker a moment to spawn decoder+encoder, then cancel.
    std::thread::sleep(std::time::Duration::from_millis(180));
    let cancel = state.handle(&post("/api/export/cancel", json!({ "id": cid })));
    assert_eq!(cancel.status, 200, "{}", body_text(&cancel));
    let started = std::time::Instant::now();
    let mut cancelled = None;
    while started.elapsed() < std::time::Duration::from_secs(5) {
        let s = body_json(&state.handle(&get(&format!("/api/export/status?id={cid}"))));
        let job = &s["job"];
        if job["status"] != "running" {
            cancelled = Some(job.clone());
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(30));
    }
    let job = cancelled.expect("tone-map job must cancel within 5 s");
    assert_eq!(job["status"], "cancelled", "job: {job}");
    assert_eq!(job["cancel_requested"], true);
    assert!(job["error"].as_str().unwrap_or("").contains("cancelled"));
    assert!(!cancel_out.exists(), "cancelled tone-map partial output must be removed");
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let _ = std::fs::remove_file(&long_in);
}

#[test]
fn hardware_decode_retry_and_fallback_report_are_deterministic() {
    if !ffmpeg_available() {
        eprintln!("skipping deterministic hw_decode fallback test: ffmpeg not available");
        return;
    }
    assert_eq!(opensight_engine::ffmpeg::hw_decode_candidate_plan(None), vec![None]);
    assert_eq!(
        opensight_engine::ffmpeg::hw_decode_candidate_plan(Some("auto")),
        vec![Some("auto".to_string()), None]
    );
    let input = write_tmp("hwdec_fb_in", "wav", &sample_wav_bytes(0.15));
    let output = tmp_path("hwdec_fb_out", "wav");
    let args = vec!["-c".to_string(), "copy".to_string()];
    let candidates = vec![Some("definitely-invalid-hwaccel".to_string()), None];
    let report = opensight_engine::ffmpeg::transcode_with_decode_plan(
        input.to_str().unwrap(),
        output.to_str().unwrap(),
        &args,
        Some("forced-invalid"),
        &candidates,
    )
    .expect("first invalid hw decode attempt must fail and CPU retry must succeed");
    assert_eq!(report["hw_decode"]["requested"], "forced-invalid");
    assert!(report["hw_decode"]["used"].is_null());
    assert_eq!(report["hw_decode"]["fallback"], true);
    assert_eq!(report["hw_decode"]["attempts"], 2);
    assert_eq!(report["stream_copy"], true);
    assert!(std::fs::metadata(&output).unwrap().len() > 0);

    // A plan with only the failing hardware attempt reports an error and cleans partial output.
    let bad = tmp_path("hwdec_fb_bad", "wav");
    let err = opensight_engine::ffmpeg::transcode_with_decode_plan(
        input.to_str().unwrap(),
        bad.to_str().unwrap(),
        &args,
        Some("forced-invalid"),
        &[Some("definitely-invalid-hwaccel".to_string())],
    )
    .unwrap_err();
    assert!(err.contains("ffmpeg failed"), "unexpected error: {err}");
    assert!(!bad.exists(), "failed decode attempt must remove partial output");

    // Route-level requested/attempts/fallback fields stay consistent for a valid API.
    let mut state = UiState::new();
    let out2 = tmp_path("hwdec_fb_route", "wav");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input.to_string_lossy(), "output": out2.to_string_lossy(),
        "args": ["-c", "copy"], "hw_decode": "qsv"
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["hw_decode"]["requested"], "qsv");
    assert!(v["hw_decode"]["attempts"].as_u64().unwrap() >= 1);
    assert_eq!(v["hw_decode"]["fallback"], v["hw_decode"]["used"].is_null());
    assert_eq!(v["stream_copy"], true);
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&output);
    let _ = std::fs::remove_file(&out2);
}

#[test]
fn hardware_render_vp9_webm_copy_and_override_guidance() {
    if !ffmpeg_available() {
        eprintln!("skipping hardware render/override guidance test: ffmpeg not available");
        return;
    }
    let mut state = UiState::new();
    let input = make_real_mp4("hwr_in", "0.5", "320", "180");
    let input_s = input.to_string_lossy().into_owned();

    // Stream copy: remains real stream copy with no encoder injected.
    let copy_out = tmp_path("hwr_copy", "mp4");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": copy_out.to_string_lossy(), "args": ["-c", "copy"]
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["stream_copy"], true);
    assert!(v.get("encoder").is_none(), "copy must not claim an encoder: {v}");
    let probe = opensight_engine::ffmpeg::probe_json(copy_out.to_str().unwrap()).unwrap();
    let vstream = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(vstream["codec_name"], "h264", "copy must preserve source codec");

    // WebM VP9 hardware-render request: selects hardware VP9 when usable, otherwise
    // falls back to CPU libvpx-vp9 with an explicit fallback reason.
    let webm_out = tmp_path("hwr_vp9", "webm");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": webm_out.to_string_lossy(), "args": [],
        "codec": "vp9", "prefer": "auto", "hwaccel": "auto", "bitrate": "400k"
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["codec"], "vp9");
    assert_eq!(v["stream_copy"], false);
    let enc = v["encoder"].as_str().unwrap();
    assert_eq!(v["hardware"], enc != "libvpx-vp9", "hardware flag must match encoder: {v}");
    if enc == "libvpx-vp9" {
        let reason = v["hw_fallback_reason"].as_str().expect("fallback reason must be reported");
        assert!(reason.contains("VP9") || reason.contains("vp9") || reason.contains("WebM"), "{reason}");
    } else {
        assert!(enc.starts_with("vp9_"), "unexpected hardware VP9 encoder {enc}");
    }
    let probe = opensight_engine::ffmpeg::probe_json(webm_out.to_str().unwrap()).unwrap();
    let vstream = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(vstream["codec_name"], "vp9");

    // VP9 hardware request targeting MP4 with force_gpu is rejected with container guidance (422).
    let mp4_out = tmp_path("hwr_vp9_bad", "mp4");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": mp4_out.to_string_lossy(), "args": [],
        "codec": "vp9", "prefer": "auto", "force_gpu": true
    })));
    assert_eq!(resp.status, 422, "{}", body_text(&resp));
    let err = body_json(&resp)["error"].as_str().unwrap_or("").to_string();
    assert!(err.contains("WebM") || err.contains("Matroska"), "guidance: {err}");

    // Container/codec and pixel/bit-depth/alpha compatibility guidance (422).
    let compat_cases = [
        (json!({"codec": "h264", "container": "webm"}), "WebM"),
        (json!({"codec": "hevc", "container": "webm"}), "WebM"),
        (json!({"codec": "h264", "bit_depth": 10, "chroma_subsampling": "4:2:2"}), "hevc"),
        (json!({"codec": "h264", "alpha_channel": true}), "alpha"),
        (json!({"codec": "hevc", "alpha_channel": true}), "alpha"),
        (json!({"codec": "av1", "alpha_channel": true}), "alpha"),
        (json!({"codec": "vp9", "bit_depth": 10}), "10-bit"),
        (json!({"codec": "vp9", "alpha_channel": true, "container": "mp4"}), "webm"),
        (json!({"codec": "copy", "bit_depth": 10}), "copy"),
        (json!({"audio_codec": "copy", "audio_bitrate": "128k"}), "audio_bitrate"),
    ];
    for (ov, needle) in compat_cases {
        let out = tmp_path("hwr_bad", "mp4");
        let resp = state.handle(&post("/api/transcode", json!({
            "input": input_s, "output": out.to_string_lossy(), "args": [], "overrides": ov
        })));
        assert_eq!(resp.status, 422, "expected 422 for {ov}: {}", body_text(&resp));
        let err = body_json(&resp)["error"].as_str().unwrap_or("").to_string();
        assert!(err.to_lowercase().contains(&needle.to_lowercase()), "error for {ov} should mention {needle}: {err}");
        assert!(!out.exists());
    }

    // Valid audio codec/bitrate + scale overrides produce a real scaled/encoded output.
    let ov_out = tmp_path("hwr_ov", "mp4");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": input_s, "output": ov_out.to_string_lossy(), "args": [],
        "overrides": {"codec": "h264", "audio_codec": "aac", "audio_bitrate": "96k", "scale": "1/2", "pixel_format": "yuv420p"}
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let probe = opensight_engine::ffmpeg::probe_json(ov_out.to_str().unwrap()).unwrap();
    let vstream = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(vstream["width"], 160);
    assert_eq!(vstream["height"], 90);
    let astream = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "audio").expect("audio stream");
    assert_eq!(astream["codec_name"], "aac");

    let _ = std::fs::remove_file(&copy_out);
    let _ = std::fs::remove_file(&webm_out);
    let _ = std::fs::remove_file(&ov_out);
    let _ = std::fs::remove_file(&input);
}

#[test]
fn media_route_scaled_proxy_transcodes_caches_and_serves_range() {
    if !ffmpeg_available() {
        eprintln!("skipping scaled media proxy test: ffmpeg not available");
        return;
    }
    let mut state = UiState::new();
    let input = make_real_mp4("proxy_in", "0.5", "320", "180");
    let q = query_path(&input.to_string_lossy());

    // Invalid scale rejected with JSON 400.
    for bad in ["0", "abc", "2/1", "200%", "1/0"] {
        let resp = state.handle(&get(&format!("/api/media?path={q}&scale={bad}")));
        assert_eq!(resp.status, 400, "scale={bad}: {}", body_text(&resp));
        assert!(body_json(&resp)["error"].is_string());
    }
    // Unscaled response is the original media.
    let full = state.handle(&get(&format!("/api/media?path={q}")));
    assert_eq!(full.status, 200);
    assert_eq!(full.content_type, "video/mp4");
    let orig_len = std::fs::metadata(&input).unwrap().len() as usize;
    assert_eq!(full.body.len(), orig_len);

    // Scaled preview proxy: real H.264/AAC MP4 at half dimensions.
    let scaled = state.handle(&get(&format!("/api/media?path={q}&scale=1/2")));
    assert_eq!(scaled.status, 200, "{}", body_text(&scaled));
    assert_eq!(scaled.content_type, "video/mp4");
    assert!(scaled.headers.iter().any(|(k, v)| k == "X-Media-Proxy" && v == "scaled"));
    assert!(scaled.headers.iter().any(|(k, v)| k == "X-Media-Scale" && v == "0.500"));
    assert!(!scaled.body.is_empty() && scaled.body.len() != orig_len, "proxy should transcode the stream");
    let proxy_path = tmp_path("proxy_saved", "mp4");
    std::fs::write(&proxy_path, &scaled.body).unwrap();
    let probe = opensight_engine::ffmpeg::probe_json(proxy_path.to_str().unwrap()).expect("probe scaled proxy output");
    let vstream = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(vstream["width"], 160);
    assert_eq!(vstream["height"], 90);
    assert_eq!(vstream["codec_name"], "h264");

    // Cached response is byte-identical on a second request.
    let cached = state.handle(&get(&format!("/api/media?path={q}&scale=1/2")));
    assert_eq!(cached.status, 200);
    assert_eq!(cached.body, scaled.body);

    // Range requests work on the scaled proxy too.
    let range_req = Request {
        method: "GET".into(),
        path: format!("/api/media?path={q}&scale=1/2"),
        body: Vec::new(),
        headers: vec![("Range".into(), "bytes=0-15".into())],
    };
    let ranged = state.handle(&range_req);
    assert_eq!(ranged.status, 206, "{}", body_text(&ranged));
    assert_eq!(ranged.content_type, "video/mp4");
    assert_eq!(ranged.body, scaled.body[0..16]);
    assert!(ranged.headers.iter().any(|(k, v)| k == "Content-Range" && v == &format!("bytes 0-15/{}", scaled.body.len())));

    // Audio-only media ignores scale (served as the original WAV bytes).
    let wav = write_tmp("proxy_wav", "wav", &sample_wav_bytes(0.1));
    let wq = query_path(&wav.to_string_lossy());
    let resp = state.handle(&get(&format!("/api/media?path={wq}&scale=1/2")));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert_eq!(resp.content_type, "audio/wav");
    assert_eq!(resp.body, std::fs::read(&wav).unwrap());
    let _ = std::fs::remove_file(&proxy_path);
    let _ = std::fs::remove_file(&input);
    let _ = std::fs::remove_file(&wav);
}
