//! Embedded Web GUI tests: direct handler routing, API contracts, body/head guards,
//! a real TCP roundtrip, and the `opensight ui` CLI with a pre-opened file.
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use opensight_engine::engine::VERSION;
use opensight_engine::hdr::{self, ToneMapConfig};
use opensight_engine::ui::{self, Request, Response, UiState, APP_JS, INDEX_HTML, STYLE_CSS};
use serde_json::{json, Value};

fn get(path: &str) -> Request {
    Request { method: "GET".into(), path: path.into(), body: Vec::new(), headers: Vec::new() }
}

fn post(path: &str, body: Value) -> Request {
    Request {
        method: "POST".into(),
        path: path.into(),
        body: serde_json::to_vec(&body).unwrap(),
        headers: Vec::new(),
    }
}

/// Percent-encode a local path for use in a query string.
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

fn body_json(resp: &Response) -> Value {
    serde_json::from_slice(&resp.body).expect("response body is JSON")
}

fn body_text(resp: &Response) -> String {
    String::from_utf8_lossy(&resp.body).into_owned()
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

/// Minimal ISO-BMFF sample: mp42, timescale 600, duration 1800 (3 s), 3 tracks.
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

fn trak_with_entry(handler: &str, entry: Vec<u8>) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler.as_bytes());
    hdlr.extend_from_slice(&[0u8; 12]);
    let mut stsd = vec![0u8; 8];
    stsd[7] = 1;
    stsd.extend(entry);
    let stbl = bx("stbl", &bx("stsd", &stsd));
    let minf = bx("minf", &stbl);
    bx("trak", &bx("mdia", &[bx("hdlr", &hdlr), minf].concat()))
}

/// MP4 carrying HDR10 colr nclx, a stereo 48 kHz mp4a entry and a wvtt subtitle entry.
fn sample_mp4_rich() -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&2000u32.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);

    let mut visual = vec![0u8; 78];
    visual[24..26].copy_from_slice(&3840u16.to_be_bytes());
    visual[26..28].copy_from_slice(&2160u16.to_be_bytes());
    let mut colr = b"nclx".to_vec();
    colr.extend_from_slice(&9u16.to_be_bytes());
    colr.extend_from_slice(&16u16.to_be_bytes());
    colr.extend_from_slice(&9u16.to_be_bytes());
    colr.push(0x80);
    visual.extend(bx("colr", &colr));
    moov_body.extend(trak_with_entry("vide", bx("hvc1", &visual)));

    let mut audio = vec![0u8; 28];
    audio[16..18].copy_from_slice(&2u16.to_be_bytes());
    audio[24..28].copy_from_slice(&(48000u32 << 16).to_be_bytes());
    moov_body.extend(trak_with_entry("soun", bx("mp4a", &audio)));

    moov_body.extend(trak_with_entry("subt", bx("wvtt", &[0u8; 8])));
    let moov = bx("moov", &moov_body);
    [ftyp, moov, bx("mdat", &[0u8; 8])].concat()
}

/// Minimal RIFF/AVI with an H264 video stream and a stereo 48 kHz 16-bit PCM audio stream.
fn sample_avi() -> Vec<u8> {
    fn chunk(id: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut v = id.to_vec();
        v.extend_from_slice(&(body.len() as u32).to_le_bytes());
        v.extend_from_slice(body);
        if body.len() % 2 == 1 { v.push(0); }
        v
    }
    fn list(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
        let mut inner = kind.to_vec();
        inner.extend_from_slice(body);
        chunk(b"LIST", &inner)
    }
    let mut avih = vec![0u8; 56];
    avih[0..4].copy_from_slice(&33367u32.to_le_bytes());
    avih[16..20].copy_from_slice(&300u32.to_le_bytes());
    avih[24..28].copy_from_slice(&2u32.to_le_bytes());
    avih[32..36].copy_from_slice(&1280u32.to_le_bytes());
    avih[36..40].copy_from_slice(&720u32.to_le_bytes());
    let mut vstrh = vec![0u8; 56];
    vstrh[0..4].copy_from_slice(b"vids");
    vstrh[4..8].copy_from_slice(b"H264");
    let mut astrh = vec![0u8; 56];
    astrh[0..4].copy_from_slice(b"auds");
    let mut strf = vec![0u8; 18];
    strf[0..2].copy_from_slice(&1u16.to_le_bytes());
    strf[2..4].copy_from_slice(&2u16.to_le_bytes());
    strf[4..8].copy_from_slice(&48000u32.to_le_bytes());
    strf[14..16].copy_from_slice(&16u16.to_le_bytes());
    let hdrl = list(
        b"hdrl",
        &[
            chunk(b"avih", &avih),
            list(b"strl", &chunk(b"strh", &vstrh)),
            list(b"strl", &[chunk(b"strh", &astrh), chunk(b"strf", &strf)].concat()),
        ]
        .concat(),
    );
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    chunk(b"RIFF", &body)
}

/// Minimal 16-bit mono PCM WAV: 8000 Hz, 1600 data bytes (0.1 s).
fn sample_wav() -> Vec<u8> {
    let data_len: u32 = 800 * 2;
    let mut v = Vec::new();
    v.extend_from_slice(b"RIFF");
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
}

fn temp_file(name: &str, ext: &str, bytes: &[u8]) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("opensight_ui_{}_{}.{}", name, std::process::id(), ext));
    std::fs::write(&p, bytes).unwrap();
    p
}

// ---------------------------------------------------------------------------
// Embedded assets and routing
// ---------------------------------------------------------------------------

#[test]
fn index_route_serves_embedded_html_with_mount() {
    let mut state = UiState::new();
    let resp = state.handle(&get("/"));
    assert_eq!(resp.status, 200);
    assert!(resp.content_type.starts_with("text/html"), "{}", resp.content_type);
    let html = body_text(&resp);
    assert_eq!(html, INDEX_HTML);
    assert!(html.contains("OpenSight"), "product name missing");
    assert!(html.contains("id=\"app\""), "app mount missing");
    assert!(html.contains("/ui/app.js"), "app script missing");
    assert!(html.contains("/ui/style.css"), "stylesheet missing");
}

#[test]
fn assets_are_self_contained_without_external_requests() {
    // No CDNs, remote fonts, remote scripts or absolute network URLs in any asset.
    for (name, text) in [("index.html", INDEX_HTML), ("app.js", APP_JS), ("style.css", STYLE_CSS)] {
        for needle in [
            "//cdn.",
            "fonts.googleapis",
            "fonts.gstatic",
            "unpkg.com",
            "jsdelivr",
            "cdnjs",
            "@import",
            "url(http",
        ] {
            assert!(!text.contains(needle), "{name} must not reference {needle}");
        }
    }
    // HTML only mentions http:// inside SVG namespace declarations (xmlns), never as a fetch target.
    for line in INDEX_HTML.lines() {
        if line.contains("http://") || line.contains("https://") {
            assert!(
                line.contains("xmlns='http://www.w3.org/2000/svg'") || line.contains("xmlns=\"http://www.w3.org/2000/svg\""),
                "unexpected network URL in index.html: {line}"
            );
        }
    }
    assert!(!APP_JS.contains("http://") && !APP_JS.contains("https://"));
    assert!(!STYLE_CSS.contains("http://") && !STYLE_CSS.contains("https://"));
}

#[test]
fn asset_routes_serve_javascript_and_css() {
    let mut state = UiState::new();

    let js = state.handle(&get("/ui/app.js"));
    assert_eq!(js.status, 200);
    assert!(js.content_type.starts_with("application/javascript"), "{}", js.content_type);
    assert_eq!(body_text(&js), APP_JS);
    assert!(APP_JS.contains("/api/state") && APP_JS.contains("/api/inspect"));
    assert!(APP_JS.contains("/api/command") && APP_JS.contains("/api/hdr"));

    let css = state.handle(&get("/ui/style.css"));
    assert_eq!(css.status, 200);
    assert!(css.content_type.starts_with("text/css"), "{}", css.content_type);
    assert_eq!(body_text(&css), STYLE_CSS);
}

#[test]
fn unknown_routes_and_wrong_methods_return_json_errors() {
    let mut state = UiState::new();

    let missing = state.handle(&get("/nope"));
    assert_eq!(missing.status, 404);
    assert!(missing.content_type.starts_with("application/json"));
    assert!(body_json(&missing)["error"].as_str().unwrap().contains("not found"));

    for req in [
        get("/api/inspect"),
        get("/api/command"),
        get("/api/hdr"),
        post("/", json!({})),
        post("/ui/app.js", json!({})),
        Request { method: "PUT".into(), path: "/api/state".into(), body: Vec::new(), headers: Vec::new() },
    ] {
        let resp = state.handle(&req);
        assert_eq!(resp.status, 405, "{} {}", req.method, req.path);
        assert!(resp.content_type.starts_with("application/json"));
        assert!(body_json(&resp)["error"].as_str().unwrap().contains("method not allowed"));
    }
}

// ---------------------------------------------------------------------------
// State
// ---------------------------------------------------------------------------

#[test]
fn state_route_reports_product_version_and_no_document() {
    let mut state = UiState::new();
    let resp = state.handle(&get("/api/state"));
    assert_eq!(resp.status, 200);
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["product"], "OpenSight");
    assert_eq!(v["version"], VERSION);
    assert_eq!(v["document_open"], false);
    assert!(v["document"].is_null());
    assert!(v["analysis"].is_null());
    assert!(state.loaded_path().is_none());
}

// ---------------------------------------------------------------------------
// HDR calculator API
// ---------------------------------------------------------------------------

#[test]
fn hdr_route_maps_pq_and_hlg_like_the_library() {
    let mut state = UiState::new();
    let cfg = ToneMapConfig::default();

    let input = [0.5f32, 0.25, 0.75];
    let resp = state.handle(&post("/api/hdr", json!({ "transfer": "pq", "rgb": input })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "hdr tone map");
    assert_eq!(v["transfer"], "pq");
    assert_eq!(v["input"], json!(input));
    let out = v["output"].as_array().expect("output array");
    assert_eq!(out.len(), 3);
    let expected = hdr::tone_map_pq_to_sdr(input, &cfg);
    for (got, want) in out.iter().zip(expected) {
        let g = got.as_f64().unwrap();
        assert!((g - want as f64).abs() < 1e-6, "pq channel {g} vs {want}");
        assert!((0.0..=1.0).contains(&g), "out of range {g}");
    }
    assert_eq!(v["config"]["max_display_luminance"], 1000.0);
    assert!((v["config"]["hlg_gamma"].as_f64().unwrap() - 1.2).abs() < 1e-6);
    assert_eq!(v["config"]["view_exposure_gain"], 1.0);

    // HLG with a case-insensitive transfer name.
    let input = [0.2f32, 0.4, 0.6];
    let resp = state.handle(&post("/api/hdr", json!({ "transfer": "HLG", "rgb": input })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "hdr tone map");
    assert_eq!(v["transfer"], "hlg");
    assert_eq!(v["input"], json!(input));
    let expected = hdr::tone_map_hlg_to_sdr(input, &cfg);
    for (got, want) in v["output"].as_array().unwrap().iter().zip(expected) {
        let g = got.as_f64().unwrap();
        assert!((g - want as f64).abs() < 1e-6, "hlg channel {g} vs {want}");
        assert!((0.0..=1.0).contains(&g), "out of range {g}");
    }
}

#[test]
fn hdr_route_rejects_bad_bodies_with_json_errors() {
    let mut state = UiState::new();
    for body in [
        json!({ "transfer": "srgb", "rgb": [0.5, 0.5, 0.5] }),
        json!({ "transfer": "pq", "rgb": [0.5, 0.5] }),
        json!({ "transfer": "pq", "rgb": [0.5, 0.5, 0.5, 0.5] }),
        json!({ "transfer": "pq", "rgb": [0.5, "x", 0.5] }),
        json!({ "transfer": "pq", "rgb": [0.5, 0.5, null] }),
        json!({ "transfer": "pq", "rgb": [1e300, 0.0, 0.0] }),
        json!({ "transfer": "pq" }),
        json!({ "rgb": [0.5, 0.5, 0.5] }),
    ] {
        let resp = state.handle(&post("/api/hdr", body.clone()));
        assert_eq!(resp.status, 400, "expected 400 for {body}");
        assert!(resp.content_type.starts_with("application/json"));
        assert!(body_json(&resp)["error"].is_string(), "error JSON missing for {body}");
    }

    for raw in [&b""[..], &b"{not json"[..], &b"[1,2,3]"[..], &b"\"text\""[..]] {
        let req = Request { method: "POST".into(), path: "/api/hdr".into(), body: raw.to_vec(), headers: Vec::new() };
        let resp = state.handle(&req);
        assert_eq!(resp.status, 400, "raw body {:?}", String::from_utf8_lossy(raw));
        assert!(body_json(&resp)["error"].is_string());
    }
}

// ---------------------------------------------------------------------------
// Inspector API + state + Engine console coherence
// ---------------------------------------------------------------------------

#[test]
fn inspect_route_probes_media_analyses_and_feeds_state_and_console() {
    let mp4 = temp_file("inspect", "mp4", &sample_mp4());
    let mp4_str = mp4.to_str().unwrap().to_string();
    let mut state = UiState::new();

    let resp = state.handle(&post("/api/inspect", json!({ "path": mp4_str })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert!(resp.content_type.starts_with("application/json"));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "container properties");
    assert_eq!(v["format"], "ISO-BMFF");
    assert_eq!(v["path"], mp4_str);
    assert_eq!(v["major brand"], "mp42");
    assert_eq!(v["estimated duration"], 3000);
    assert_eq!(v["video track count"], 1);
    assert_eq!(v["audio track count"], 1);
    assert_eq!(v["subtitle track count"], 1);
    assert!(v["size"].as_u64().unwrap() > 0);
    assert!(v["video codecs"].is_array());
    assert!(v["audio codecs"].is_array());

    let analysis = &v["analysis"];
    assert_eq!(analysis["kind"], "analysis");
    assert_eq!(analysis["path"], mp4_str);
    let findings = analysis["findings"].as_array().expect("findings array");
    assert_eq!(analysis["finding count"].as_u64().unwrap() as usize, findings.len());
    let providers: Vec<&str> = analysis["providers"].as_array().unwrap().iter().filter_map(Value::as_str).collect();
    assert!(providers.contains(&"container-sanity"));
    assert!(providers.contains(&"missing-subtitle"));
    assert!(
        findings.iter().any(|f| f["severity"] == "info" && f["message"].as_str().unwrap().contains("ISO-BMFF")),
        "expected container-ok info finding in {findings:?}"
    );
    for f in findings {
        assert!(f["severity"].is_string() && f["id"].is_string() && f["message"].is_string());
    }

    // /api/state now reports the same document and analysis.
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document_open"], true);
    assert_eq!(s["document"]["path"], mp4_str);
    assert_eq!(s["document"]["format"], "ISO-BMFF");
    assert_eq!(s["document"]["major brand"], "mp42");
    assert_eq!(s["analysis"]["findings"], analysis["findings"]);
    assert_eq!(state.loaded_path(), Some(mp4_str.as_str()));

    // The Engine console operates on the file the inspector opened.
    let cmd = body_json(&state.handle(&post("/api/command", json!({ "command": "inspect container" }))));
    assert_eq!(cmd["replies"][0]["kind"], "container properties");
    assert_eq!(cmd["replies"][0]["audio track count"], 1);
    assert_eq!(cmd["replies"][0]["estimated duration"], 3000);

    // Inspecting a file of another format replaces the document and its analysis.
    let wav = temp_file("inspect", "wav", &sample_wav());
    let wav_str = wav.to_str().unwrap().to_string();
    let resp = state.handle(&post("/api/inspect", json!({ "path": wav_str })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["format"], "WAV");
    assert_eq!(v["sample rate"], 8000);
    assert!(v["analysis"]["findings"].as_array().unwrap().iter().any(|f| f["id"] == "container-ok"));
    assert_eq!(state.loaded_path(), Some(wav_str.as_str()));
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document"]["format"], "WAV");

    let _ = std::fs::remove_file(&mp4);
    let _ = std::fs::remove_file(&wav);
}

#[test]
fn inspect_route_exposes_colour_audio_subtitle_and_avi_metadata() {
    let mp4 = temp_file("inspect_rich", "mp4", &sample_mp4_rich());
    let mp4_str = mp4.to_str().unwrap().to_string();
    let mut state = UiState::new();

    let resp = state.handle(&post("/api/inspect", json!({ "path": mp4_str })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["format"], "ISO-BMFF");
    // New fields are present and backward-compatible existing fields remain.
    assert_eq!(v["video codecs"], json!(["hvc1"]));
    assert_eq!(v["subtitleCodecs"], json!(["wvtt"]));
    let colour = &v["videoColour"][0];
    assert_eq!(colour["track"], 1);
    assert_eq!(colour["colourType"], "nclx");
    assert_eq!(colour["primaries"], 9);
    assert_eq!(colour["primariesName"], "BT.2020");
    assert_eq!(colour["transfer"], 16);
    assert_eq!(colour["transferName"], "SMPTE ST 2084 (PQ)");
    assert_eq!(colour["matrix"], 9);
    assert_eq!(colour["matrixName"], "BT.2020 non-constant luminance");
    assert_eq!(colour["fullRange"], true);
    assert_eq!(colour["hdr"], true);
    assert_eq!(v["audioTracks"][0]["track"], 1);
    assert_eq!(v["audioTracks"][0]["codec"], "mp4a");
    assert_eq!(v["audioTracks"][0]["channels"], 2);
    assert_eq!(v["audioTracks"][0]["sampleRate"], 48000);
    // /api/state carries the same document fields.
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document"]["videoColour"][0]["colourType"], "nclx");
    assert_eq!(s["document"]["audioTracks"][0]["sampleRate"], 48000);
    assert_eq!(s["document"]["subtitleCodecs"], json!(["wvtt"]));
    // UI assets consume the new fields and render an HDR badge.
    for needle in ["videoColour", "audioTracks", "subtitleCodecs", "hdr-badge"] {
        assert!(APP_JS.contains(needle), "app.js missing metadata wiring: {needle}");
    }
    let _ = std::fs::remove_file(&mp4);

    let avi = temp_file("inspect_rich", "avi", &sample_avi());
    let avi_str = avi.to_str().unwrap().to_string();
    let resp = state.handle(&post("/api/inspect", json!({ "path": avi_str })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert_eq!(v["format"], "AVI");
    assert_eq!(v["videoCodec"], "H264");
    assert_eq!(v["audioTracks"][0]["formatTag"], 1);
    assert_eq!(v["audioTracks"][0]["channels"], 2);
    assert_eq!(v["audioTracks"][0]["sampleRate"], 48000);
    assert_eq!(v["audioTracks"][0]["bitsPerSample"], 16);
    let _ = std::fs::remove_file(&avi);
}

#[test]
fn inspect_route_guards_paths_and_malformed_media() {
    let mut state = UiState::new();

    let missing = state.handle(&post("/api/inspect", json!({ "path": "C:/definitely/not/here/opensight_ui_missing.mp4" })));
    assert_eq!(missing.status, 404);
    assert!(body_json(&missing)["error"].as_str().unwrap().contains("cannot read"));
    assert!(state.loaded_path().is_none());

    for body in [
        json!({}),
        json!({ "path": 5 }),
        json!({ "path": null }),
        json!({ "path": "" }),
        json!({ "path": "   " }),
        json!({ "path": "bad\u{0000}path" }),
    ] {
        let resp = state.handle(&post("/api/inspect", body.clone()));
        assert_eq!(resp.status, 400, "expected 400 for {body}");
        assert!(body_json(&resp)["error"].is_string());
    }

    let not_media = temp_file("notmedia", "bin", b"this is definitely not a media container");
    let resp = state.handle(&post("/api/inspect", json!({ "path": not_media.to_str().unwrap() })));
    assert_eq!(resp.status, 422);
    let err = body_json(&resp)["error"].as_str().unwrap().to_string();
    assert!(err.contains("unrecognised or malformed media"), "{err}");
    assert!(state.loaded_path().is_none());
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document_open"], false);

    for raw in [&b""[..], &b"{"[..], &b"[]"[..]] {
        let req = Request { method: "POST".into(), path: "/api/inspect".into(), body: raw.to_vec(), headers: Vec::new() };
        assert_eq!(state.handle(&req).status, 400);
    }
    let _ = std::fs::remove_file(&not_media);
}

#[test]
fn command_route_returns_engine_replies_and_keeps_state_in_sync() {
    let mut state = UiState::new();

    let v = body_json(&state.handle(&post("/api/command", json!({ "command": "version" }))));
    assert_eq!(v["kind"], "engine replies");
    assert_eq!(v["command"], "version");
    assert_eq!(v["replies"][0]["kind"], "version");
    assert_eq!(v["replies"][0]["version"], VERSION);
    assert_eq!(v["replies"][0]["display version"], format!("OpenSight {VERSION}"));

    // Engine errors and accepted-but-silent commands are both passed through.
    let v = body_json(&state.handle(&post("/api/command", json!({ "command": "inspect audio 0" }))));
    assert_eq!(v["replies"][0]["kind"], "error");
    let v = body_json(&state.handle(&post("/api/command", json!({ "command": "loop on" }))));
    assert_eq!(v["replies"], json!([]));

    // `start server <port> <file>` opens a document for the console; the GUI view follows it.
    let mp4 = temp_file("cmd", "mp4", &sample_mp4());
    let mp4_str = mp4.to_str().unwrap().to_string();
    let cmd = format!("start server 20000 {mp4_str}");
    let v = body_json(&state.handle(&post("/api/command", json!({ "command": cmd }))));
    assert_eq!(v["replies"], json!([]));
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document_open"], true);
    assert_eq!(s["document"]["path"], mp4_str);
    assert_eq!(s["analysis"]["kind"], "analysis");

    // Mutating the Engine document (not its path) keeps the GUI document.
    state.handle(&post("/api/command", json!({ "command": "video size 1280 720" })));
    assert_eq!(state.loaded_path(), Some(mp4_str.as_str()));
    let v = body_json(&state.handle(&post("/api/command", json!({ "command": "inspect video" }))));
    assert_eq!(v["replies"][0]["display width"], 1280);
    assert_eq!(v["replies"][0]["display height"], 720);

    // `close window` clears the document in both Engine and GUI.
    state.handle(&post("/api/command", json!({ "command": "close window" })));
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document_open"], false);
    assert!(s["document"].is_null());
    assert!(s["analysis"].is_null());
    assert!(state.loaded_path().is_none());

    for body in [json!({}), json!({ "command": 12 }), json!({ "command": null })] {
        let resp = state.handle(&post("/api/command", body.clone()));
        assert_eq!(resp.status, 400, "expected 400 for {body}");
        assert!(body_json(&resp)["error"].is_string());
    }
    let _ = std::fs::remove_file(&mp4);
}

// ---------------------------------------------------------------------------
// Real TCP roundtrip over the std-only server
// ---------------------------------------------------------------------------

fn parse_response(raw: &[u8]) -> (u16, HashMap<String, String>, Vec<u8>) {
    let split = raw.windows(4).position(|w| w == b"\r\n\r\n").expect("response head terminator");
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let status: u16 = head
        .lines()
        .next()
        .expect("status line")
        .split_whitespace()
        .nth(1)
        .expect("status code")
        .parse()
        .expect("numeric status");
    let mut headers = HashMap::new();
    for line in head.lines().skip(1) {
        if let Some((k, v)) = line.split_once(':') {
            headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
        }
    }
    (status, headers, raw[split + 4..].to_vec())
}

fn tcp_exchange(addr: std::net::SocketAddr, raw_request: &[u8]) -> (u16, HashMap<String, String>, Vec<u8>) {
    let mut stream = TcpStream::connect(addr).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.set_write_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(raw_request).unwrap();
    let mut raw = Vec::new();
    stream.read_to_end(&mut raw).unwrap();
    parse_response(&raw)
}

#[test]
fn tcp_roundtrip_serves_assets_api_and_rejects_oversized_bodies() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(UiState::new()));
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(4) {
            let mut stream = stream.unwrap();
            ui::handle_stream(&mut stream, &state);
        }
    });

    // 1) GET / → HTML asset with security headers.
    let (status, headers, body) = tcp_exchange(
        addr,
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("text/html"));
    assert_eq!(headers["content-length"].parse::<usize>().unwrap(), body.len());
    assert_eq!(headers["connection"], "close");
    assert!(headers["content-security-policy"].contains("default-src 'none'"));
    assert!(headers["content-security-policy"].contains("media-src 'self'"));
    let html = String::from_utf8_lossy(&body);
    assert!(html.contains("OpenSight") && html.contains("id=\"app\""));

    // 2) GET /api/state with a query string → JSON state.
    let (status, headers, body) = tcp_exchange(
        addr,
        b"GET /api/state?fresh=1 HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("application/json"));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["product"], "OpenSight");
    assert_eq!(v["document_open"], false);

    // 3) POST /api/hdr with a Content-Length body.
    let payload = json!({ "transfer": "pq", "rgb": [0.5, 0.5, 0.5] }).to_string();
    let req = format!(
        "POST /api/hdr HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    let (status, headers, body) = tcp_exchange(addr, req.as_bytes());
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("application/json"));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["kind"], "hdr tone map");
    assert_eq!(v["transfer"], "pq");
    assert_eq!(v["output"].as_array().unwrap().len(), 3);

    // 4) Declared body larger than the cap is rejected before reading it.
    let (status, headers, body) = tcp_exchange(
        addr,
        b"POST /api/hdr HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 999999999\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 413);
    assert!(headers["content-type"].starts_with("application/json"));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert!(v["error"].as_str().unwrap().contains("exceeds"));
    assert!(ui::MAX_BODY_BYTES < 999_999_999);

    server.join().unwrap();
}

// ---------------------------------------------------------------------------
// CLI: `opensight ui <port> [file]`
// ---------------------------------------------------------------------------

#[test]
fn cli_ui_serves_preloaded_file_and_validates_arguments() {
    let exe = env!("CARGO_BIN_EXE_opensight");

    // Ports <= 1023 are refused before binding.
    let out = Command::new(exe).args(["ui", "80"]).output().unwrap();
    assert_eq!(out.status.code(), Some(64));
    assert!(String::from_utf8_lossy(&out.stderr).contains("port must be an integer > 1023"));

    // An unreadable warm-up file fails fast with the CLI's "cannot read" code.
    let out = Command::new(exe)
        .args(["ui", "8123", "C:/definitely/not/here/opensight-ui-missing.bin"])
        .output()
        .unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read"));

    // Free port, then spawn `opensight ui <port> <mp4>`.
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mp4 = temp_file("cli", "mp4", &sample_mp4());
    let mp4_str = mp4.to_str().unwrap().to_string();
    let mut child = Command::new(exe)
        .args(["ui", &port.to_string(), &mp4_str])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    let addr = std::net::SocketAddr::from(([127, 0, 0, 1], port));
    let start = Instant::now();
    let ready = loop {
        if TcpStream::connect(addr).is_ok() {
            break true;
        }
        if start.elapsed() >= Duration::from_secs(10) {
            break false;
        }
        std::thread::sleep(Duration::from_millis(30));
    };
    assert!(ready, "opensight ui did not start listening on port {port}");

    let (status, headers, body) = tcp_exchange(
        addr,
        b"GET /api/state HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("application/json"));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["product"], "OpenSight");
    assert_eq!(v["version"], VERSION);
    assert_eq!(v["document_open"], true);
    assert_eq!(v["document"]["path"], mp4_str);
    assert_eq!(v["document"]["format"], "ISO-BMFF");
    assert_eq!(v["document"]["major brand"], "mp42");
    assert_eq!(v["analysis"]["kind"], "analysis");
    assert!(v["analysis"]["finding count"].as_u64().unwrap() >= 1);

    // The served HTML is the embedded asset.
    let (status, headers, body) = tcp_exchange(
        addr,
        b"GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("text/html"));
    assert!(String::from_utf8_lossy(&body).contains("OpenSight"));

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&mp4);
}

// ---------------------------------------------------------------------------
// Layout / functional-partition alignment (menu spine, Inspector tabs, panels)
// ---------------------------------------------------------------------------

fn slice_between<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let from = text.find(start).unwrap_or_else(|| panic!("missing start marker: {start}"));
    let rest = &text[from + start.len()..];
    let to = rest.find(end).unwrap_or_else(|| panic!("missing end marker: {end}"));
    &rest[..to]
}

#[test]
fn layout_contains_menu_spine_inspector_tabs_and_panels() {
    let combined = format!("{INDEX_HTML}\n{APP_JS}");

    // 9-menu spine: File, Edit, View, Playback, Audio, Subtitles, Window, Help, Tools.
    let spine = slice_between(APP_JS, "const MENU_SPINE = [", "\n  ];");
    assert_eq!(spine.matches("{ id: '").count(), 9, "MENU_SPINE must define exactly 9 top-level menus");
    for menu in ["File", "Edit", "View", "Playback", "Audio", "Subtitles", "Window", "Help", "Tools"] {
        assert!(spine.contains(&format!("label: '{menu}'")), "top-level menu {menu} missing");
    }
    assert!(INDEX_HTML.contains("id=\"menubar\""), "menubar mount missing");

    // Evidence-compatible menu groups and entries inside the spine.
    for label in [
        "Open File…",
        "Open Recent",
        "Close Window",
        "Stop Server",
        "Inspect",
        "Allow Editing",
        "Control",
        "Overlay Badges",
        "Loop On",
        "Loop Trim On",
        "Send Meters",
        "Show Subtitles / Closed Captions",
        "CEA-608 CC 1",
        "CEA-708 Service 1",
        "Teletext Page 100",
        "Show Welcome Screen",
        "Show Inspector",
        "Show Analysis",
        "Show Video Scopes",
        "Show Audio Meters",
        "Show Timecode",
        "Show Export",
        "Show HDR Calculator",
        "Show Engine Console",
        "Diagnostics",
        "About OpenSight",
    ] {
        assert!(spine.contains(label), "menu entry {label} missing from MENU_SPINE");
    }

    // Runnable menu items map onto real Engine protocol commands; unbuilt ones stay marked planned.
    for command in [
        "close window",
        "stop server",
        "play",
        "pause",
        "reverse",
        "slow forward",
        "slow backward",
        "step forward",
        "step backward",
        "skip forward 1",
        "skip backward 1",
        "skip forward 10",
        "skip backward 10",
        "next chapter",
        "previous chapter",
        "next flag",
        "previous flag",
        "jump to start",
        "jump to end",
        "loop on",
        "loop off",
        "loop trim on",
        "loop trim off",
        "send audio",
        "stop audio",
        "send meters",
        "stop meters",
        "captions on",
        "captions off",
        "captions settings",
        "captions cea-608 cc 1",
        "captions cea-708 service 1",
        "captions teletext page 100",
        "inspect subtitle 0",
        "gutters on",
        "gutters off",
        "version",
    ] {
        assert!(
            spine.contains(&format!("command: '{command}'")),
            "runnable Engine command {command} missing from MENU_SPINE"
        );
    }
    // Every menu item is a real command or an implemented client action (no dead "planned" entries).
    assert!(!spine.contains("planned: true"), "menu items must not be dead planned placeholders");
    for action in [
        "preferences",
        "copy-timecode",
        "copy-frame-url",
        "mark-in",
        "mark-out",
        "clear-marks",
        "stop-playback",
        "mute-toggle",
        "volume-up",
        "volume-down",
        "shortcuts",
    ] {
        assert!(spine.contains(&format!("action: '{action}'")), "menu action {action} missing from MENU_SPINE");
    }
    assert!(INDEX_HTML.contains("data-action=\"export-frame\"") && INDEX_HTML.contains("data-action=\"export-inspector\""));

    // Inspector: 6 tabs + Inspect/Edit toggle in the static HTML.
    for (slug, label) in [
        ("container", "Container"),
        ("video", "Video"),
        ("audio", "Audio"),
        ("subtitles", "Subtitles"),
        ("time", "Time"),
        ("flags", "Flags"),
    ] {
        assert!(
            INDEX_HTML.contains(&format!("data-inspector-tab=\"{slug}\"")),
            "inspector tab {label} missing"
        );
        assert!(INDEX_HTML.contains(&format!(">{label}</button>")), "inspector tab label {label} missing");
    }
    assert!(INDEX_HTML.contains("id=\"mode-inspect\"") && INDEX_HTML.contains(">Inspect</button>"));
    assert!(INDEX_HTML.contains("id=\"mode-edit\"") && INDEX_HTML.contains(">Edit</button>"));

    // Inspector section, row, table and empty-state names from the layout outline.
    for name in [
        "File",
        "Metadata",
        "Secondary Audio",
        "Secondary Subtitles",
        "Video Properties",
        "AudioDetails",
        "SubtitleDetails",
        "Timecode",
        "Trim",
        "Chapters",
        "AudioTrackTable",
        "MetadataTable",
        "TimecodeTable",
        "ChaptersTable",
        "FlagsTable",
        "VideoMetadataTable",
        "AudioMetadataTable",
        "SubtitleMetadataTable",
        "FileTabMetadataTable",
        "Engine Session Edit",
        "No Video",
        "No Audio",
        "No Subtitles",
        "No Selection",
        "No flags reported.",
        "No chapters reported.",
    ] {
        assert!(combined.contains(name), "inspector section/table/state name {name} missing");
    }

    // Dock panels, placeholders, Export two-beat flow and Tools/Diagnostics tabs.
    for panel in [
        "Analysis",
        "Scopes",
        "Meters",
        "Export",
        "HDR Calculator",
        "Engine Console",
        "Tools / Diagnostics",
        "Video Scopes",
        "Audio Meters",
        "Luma",
        "Vector",
        "Component Parade",
        "Export Details",
        "Export Progress",
        "Export with the following parameters?",
        "Restrictions:",
        "Clear",
        "No document to analyze.",
        "issue(s) found",
        "Conflicts",
        "Description",
    ] {
        assert!(combined.contains(panel), "panel/label {panel} missing from the embedded assets");
    }

    // Exactly 14 conflict badges in the Video tab, each wired to the Analysis tab.
    let conflicts = slice_between(APP_JS, "const CONFLICTS = [", "\n  ];");
    assert_eq!(conflicts.matches("{ id: '").count(), 14, "expected exactly 14 conflict badges");
    for label in [
        "Bit Rate",
        "Bit Depth",
        "Chroma Subsampling",
        "Color Space",
        "Color Primaries",
        "Matrix Coefficients",
        "Transfer Characteristics",
        "Range",
        "Alpha Channel",
        "Language",
        "Duration",
        "Frame Rate & Field Order",
        "Clean Aperture",
        "Pixel Aspect Ratio",
    ] {
        assert!(conflicts.contains(label), "conflict badge {label} missing");
    }
    assert!(APP_JS.contains("conflictBadge("), "conflict badge renderer missing");
    assert!(APP_JS.contains("setDockTab('analysis')"), "conflict badge must jump to the Analysis tab");

    // Welcome / empty state: recents in localStorage + HDR/Engine shortcuts.
    assert!(INDEX_HTML.contains("id=\"welcome-view\""), "welcome view missing");
    assert!(INDEX_HTML.contains("id=\"welcome-form\""), "welcome open form missing");
    assert!(INDEX_HTML.contains("id=\"recents-list\"") && INDEX_HTML.contains("Recent Media"));
    assert!(INDEX_HTML.contains("id=\"welcome-hdr\"") && INDEX_HTML.contains("id=\"welcome-console\""));
    assert!(APP_JS.contains("opensight.recentFiles") && APP_JS.contains("localStorage"));
}

#[test]
fn state_route_includes_engine_session_summary_and_file_timestamps() {
    let mp4 = temp_file("engine_summary", "mp4", &sample_mp4());
    let mp4_str = mp4.to_str().unwrap().to_string();
    let mut state = UiState::new();

    // Before any document: the engine summary is still present with defaults.
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["engine"]["document_open"], false);
    assert!(s["engine"]["document"].is_null());
    assert_eq!(s["engine"]["captions"]["enabled"], false);
    assert_eq!(s["engine"]["captions"]["kind"], "CEA-608");
    assert_eq!(s["engine"]["loop_on"], false);
    assert_eq!(s["engine"]["gutters"], false);
    assert_eq!(s["engine"]["streaming_audio"], false);
    assert_eq!(s["engine"]["streaming_meters"], false);

    // Inspecting attaches file timestamps and populates the Engine document summary.
    let resp = state.handle(&post("/api/inspect", json!({ "path": mp4_str })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let v = body_json(&resp);
    assert!(v["file modified unix"].as_u64().is_some(), "modified timestamp missing: {v}");
    assert!(v["file created unix"].as_u64().is_some(), "created timestamp missing: {v}");
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["document"]["file modified unix"], v["file modified unix"]);
    let eng = &s["engine"];
    assert_eq!(eng["document_open"], true);
    assert_eq!(eng["document"]["path"], mp4_str);
    assert_eq!(eng["document"]["duration_millis"], 3000);
    assert_eq!(eng["document"]["video"]["time_scale"], 600);
    assert_eq!(eng["document"]["video"]["frame_count"], 90000);
    assert_eq!(eng["document"]["video"]["display_width"], 1920);
    assert_eq!(eng["document"]["video"]["display_height"], 1080);
    assert_eq!(eng["document"]["audio"], json!(["Audio 1"]));
    assert_eq!(eng["document"]["subtitles"], json!(["Subtitle 1"]));

    // Engine commands alter the session summary without dropping the inspected document.
    for command in [
        "loop on",
        "captions on",
        "captions cea-708 service 1",
        "send meters",
        "gutters on",
        "video size 1280 720",
        "video crop 10 20 30 40",
    ] {
        let resp = state.handle(&post("/api/command", json!({ "command": command })));
        assert_eq!(resp.status, 200, "{command}: {}", body_text(&resp));
    }
    let s = body_json(&state.handle(&get("/api/state")));
    let eng = &s["engine"];
    assert_eq!(eng["loop_on"], true);
    assert_eq!(eng["captions"]["enabled"], true);
    assert_eq!(eng["captions"]["kind"], "CEA-708");
    assert_eq!(eng["captions"]["channel"], 10);
    assert_eq!(eng["streaming_meters"], true);
    assert_eq!(eng["gutters"], true);
    assert_eq!(eng["document"]["video"]["display_width"], 1280);
    assert_eq!(eng["document"]["video"]["display_height"], 720);
    assert_eq!(eng["document"]["video"]["crop_left"], 10);
    assert_eq!(eng["document"]["video"]["crop_top"], 20);
    assert_eq!(eng["document"]["video"]["crop_right"], 30);
    assert_eq!(eng["document"]["video"]["crop_bottom"], 40);
    assert_eq!(s["document_open"], true);
    assert_eq!(s["document"]["format"], "ISO-BMFF");

    // `video revert` resets the crop values in the summary.
    state.handle(&post("/api/command", json!({ "command": "video revert" })));
    let s = body_json(&state.handle(&get("/api/state")));
    assert_eq!(s["engine"]["document"]["video"]["crop_left"], 0);
    assert_eq!(s["engine"]["document"]["video"]["crop_bottom"], 0);
    assert_eq!(s["engine"]["document"]["video"]["display_width"], 1280);

    let _ = std::fs::remove_file(&mp4);
}

#[test]
fn transcode_route_validates_and_runs_when_ffmpeg_available() {
    let mut state = UiState::new();
    assert_eq!(state.handle(&post("/api/transcode", json!({}))).status, 400);
    assert_eq!(
        state.handle(&post("/api/transcode", json!({"input": "missing-file-xyz.wav", "output": "x.wav"}))).status,
        404
    );
    assert_eq!(
        state.handle(&post("/api/transcode", json!({"input": "a", "output": "b", "args": [1]}))).status,
        400
    );
    let cap = opensight_engine::ffmpeg::capability();
    if cap["available"] != true { return; }
    let dir = std::env::temp_dir().join(format!("opensight_ui_transcode_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("in.wav");
    std::fs::write(&src, sample_wav()).unwrap();
    let dst = dir.join("out.wav");
    let resp = state.handle(&post("/api/transcode", json!({
        "input": src.to_str().unwrap(), "output": dst.to_str().unwrap(), "args": ["-c", "copy"]
    })));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    let b = body_json(&resp);
    assert_eq!(b["kind"], "transcoded");
    assert!(std::fs::metadata(&dst).unwrap().len() > 0);
    assert_eq!(b["size"].as_u64().unwrap(), std::fs::metadata(&dst).unwrap().len());
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// /api/media, /api/frame and real GUI wiring
// ---------------------------------------------------------------------------

#[test]
fn media_route_serves_bytes_content_type_and_range() {
    let bytes: Vec<u8> = (0..64u8).collect();
    let mp4 = temp_file("media", "mp4", &bytes);
    let encoded = query_path(mp4.to_str().unwrap());
    let mut state = UiState::new();

    // Full read: 200 + Content-Type + Accept-Ranges.
    let resp = state.handle(&get(&format!("/api/media?path={encoded}")));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert_eq!(resp.content_type, "video/mp4");
    assert_eq!(resp.body, bytes);
    assert!(resp.headers.iter().any(|(k, v)| k == "Accept-Ranges" && v == "bytes"));

    // Range read: 206 + Content-Range + exact slice.
    let range_req = Request {
        method: "GET".into(),
        path: format!("/api/media?path={encoded}"),
        body: Vec::new(),
        headers: vec![("Range".into(), "bytes=2-5".into())],
    };
    let resp = state.handle(&range_req);
    assert_eq!(resp.status, 206, "{}", body_text(&resp));
    assert_eq!(resp.content_type, "video/mp4");
    assert_eq!(resp.body, bytes[2..=5]);
    assert!(resp.headers.iter().any(|(k, v)| k == "Content-Range" && v == "bytes 2-5/64"));
    assert!(resp.headers.iter().any(|(k, v)| k == "Accept-Ranges" && v == "bytes"));

    // Open-ended and suffix ranges.
    let open = Request {
        method: "GET".into(),
        path: format!("/api/media?path={encoded}"),
        body: Vec::new(),
        headers: vec![("range".into(), "bytes=60-".into())],
    };
    let resp = state.handle(&open);
    assert_eq!(resp.status, 206);
    assert_eq!(resp.body, bytes[60..64]);
    assert!(resp.headers.iter().any(|(k, v)| k == "Content-Range" && v == "bytes 60-63/64"));

    let suffix = Request {
        method: "GET".into(),
        path: format!("/api/media?path={encoded}"),
        body: Vec::new(),
        headers: vec![("Range".into(), "bytes=-3".into())],
    };
    let resp = state.handle(&suffix);
    assert_eq!(resp.status, 206);
    assert_eq!(resp.body, bytes[61..64]);
    assert!(resp.headers.iter().any(|(k, v)| k == "Content-Range" && v == "bytes 61-63/64"));

    // Unsatisfiable range: 416 with total size and JSON error.
    let bad = Request {
        method: "GET".into(),
        path: format!("/api/media?path={encoded}"),
        body: Vec::new(),
        headers: vec![("Range".into(), "bytes=100-200".into())],
    };
    let resp = state.handle(&bad);
    assert_eq!(resp.status, 416);
    assert!(resp.content_type.starts_with("application/json"));
    assert!(body_json(&resp)["error"].is_string());
    assert!(resp.headers.iter().any(|(k, v)| k == "Content-Range" && v == "bytes */64"));

    // Content-Type mapping by extension.
    let wav = temp_file("media_ct", "wav", &sample_wav());
    let resp = state.handle(&get(&format!("/api/media?path={}", query_path(wav.to_str().unwrap()))));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, "audio/wav");
    assert_eq!(resp.body, sample_wav());
    let png = temp_file("media_ct", "png", b"\x89PNG\r\n\x1a\n");
    let resp = state.handle(&get(&format!("/api/media?path={}", query_path(png.to_str().unwrap()))));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, "image/png");
    let bin = temp_file("media_ct", "bin", b"abc");
    let resp = state.handle(&get(&format!("/api/media?path={}", query_path(bin.to_str().unwrap()))));
    assert_eq!(resp.status, 200);
    assert_eq!(resp.content_type, "application/octet-stream");

    // Errors: missing parameter, empty path, missing file, directory, wrong method.
    let resp = state.handle(&get("/api/media"));
    assert_eq!(resp.status, 400);
    assert!(body_json(&resp)["error"].is_string());
    let resp = state.handle(&get("/api/media?path="));
    assert_eq!(resp.status, 400);
    let resp = state.handle(&get(&format!("/api/media?path={}", query_path("C:/definitely/not/here/opensight_media_missing.mp4"))));
    assert_eq!(resp.status, 404);
    assert!(body_json(&resp)["error"].as_str().unwrap().contains("cannot read"));
    let resp = state.handle(&post("/api/media", json!({})));
    assert_eq!(resp.status, 405);

    let _ = std::fs::remove_file(&mp4);
    let _ = std::fs::remove_file(&wav);
    let _ = std::fs::remove_file(&png);
    let _ = std::fs::remove_file(&bin);
}

#[test]
fn tcp_roundtrip_serves_media_with_range_header() {
    let bytes: Vec<u8> = (0..32u8).collect();
    let mp4 = temp_file("media_tcp", "webm", &bytes);
    let encoded = query_path(mp4.to_str().unwrap());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(UiState::new()));
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(1) {
            let mut stream = stream.unwrap();
            ui::handle_stream(&mut stream, &state);
        }
    });
    let raw = format!(
        "GET /api/media?path={encoded} HTTP/1.1\r\nHost: 127.0.0.1\r\nRange: bytes=4-9\r\nConnection: close\r\n\r\n"
    );
    let (status, headers, body) = tcp_exchange(addr, raw.as_bytes());
    assert_eq!(status, 206);
    assert_eq!(headers["content-type"], "video/webm");
    assert_eq!(headers["accept-ranges"], "bytes");
    assert_eq!(headers["content-range"], "bytes 4-9/32");
    assert_eq!(headers["content-length"], "6");
    assert_eq!(body, bytes[4..=9]);
    server.join().unwrap();
    let _ = std::fs::remove_file(&mp4);
}

#[test]
fn frame_route_validates_and_extracts_png_when_ffmpeg_available() {
    let mut state = UiState::new();

    // Validation without spawning ffmpeg.
    let resp = state.handle(&get("/api/frame"));
    assert_eq!(resp.status, 400);
    assert!(body_json(&resp)["error"].is_string());
    let resp = state.handle(&get("/api/frame?path="));
    assert_eq!(resp.status, 400);
    let resp = state.handle(&get(&format!("/api/frame?path={}", query_path("C:/definitely/not/here/opensight_frame_missing.mp4"))));
    assert_eq!(resp.status, 404);
    let wav = temp_file("frame_bad", "wav", &sample_wav());
    let wav_q = query_path(wav.to_str().unwrap());
    for bad_t in ["-1", "abc", "NaN", "inf"] {
        let resp = state.handle(&get(&format!("/api/frame?path={wav_q}&t={bad_t}")));
        assert_eq!(resp.status, 400, "t={bad_t}");
        assert!(body_json(&resp)["error"].is_string());
    }
    assert_eq!(state.handle(&post("/api/frame", json!({}))).status, 405);
    let _ = std::fs::remove_file(&wav);

    let cap = opensight_engine::ffmpeg::capability();
    if cap["available"] != true {
        eprintln!("skipping frame extraction: ffmpeg/ffprobe not available");
        return;
    }
    let dir = std::env::temp_dir().join(format!("opensight_ui_frame_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let src = dir.join("src.mp4");
    let status = Command::new(opensight_engine::ffmpeg::ffmpeg_bin())
        .args([
            "-y", "-v", "error", "-f", "lavfi", "-i",
            "testsrc=duration=0.4:size=64x48:rate=10", "-pix_fmt", "yuv420p", "-c:v", "mpeg4",
        ])
        .arg(&src)
        .status()
        .expect("spawn ffmpeg");
    assert!(status.success(), "ffmpeg lavfi clip generation failed");

    let resp = state.handle(&get(&format!("/api/frame?path={}&t=0.1", query_path(src.to_str().unwrap()))));
    assert_eq!(resp.status, 200, "{}", body_text(&resp));
    assert_eq!(resp.content_type, "image/png");
    assert!(resp.body.starts_with(b"\x89PNG\r\n\x1a\n"), "frame response must be PNG");
    assert!(resp.body.len() > 8);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn ui_assets_wire_real_player_scopes_meters_export_and_preferences() {
    // Stage media element usage.
    assert!(APP_JS.contains("/api/media?path=${encodeURIComponent(path)}"), "media URL builder missing");
    assert!(APP_JS.contains("/api/frame?path=${encodeURIComponent(path)}"), "frame URL builder missing");
    assert!(APP_JS.contains("document.createElement('video')"), "video element creation missing");
    assert!(APP_JS.contains("video.controls = true"), "video controls must be enabled");
    assert!(APP_JS.contains("document.createElement('audio')"), "audio element creation missing");
    assert!(APP_JS.contains("audio.controls = true"), "audio controls must be enabled");
    assert!(APP_JS.contains("document.createElement('img')"), "image element creation missing");
    assert!(INDEX_HTML.contains("id=\"stage-media\""), "stage media host missing");

    // Transport wired to the real media element.
    for needle in [
        "currentTime",
        "playbackRate",
        "el.loop = true",
        "element.loop",
        "el.play()",
        "el.pause()",
        "stepFrames(",
        "seekTo(",
        "formatTimecode(",
        "scrubber.addEventListener('input'",
    ] {
        assert!(APP_JS.contains(needle), "transport wiring missing: {needle}");
    }

    // WebAudio analyser graph, meters canvas and scopes canvases.
    for needle in [
        "createMediaElementSource",
        "createAnalyser",
        "createChannelSplitter",
        "getFloatTimeDomainData",
        "drawMeters(",
        "drawScopes(",
        "drawFrameLuma(",
        "drawFrameVector(",
        "drawFrameParade(",
        "captureFramePixels(",
        "drawImage(",
        "getImageData(",
    ] {
        assert!(APP_JS.contains(needle), "live monitor wiring missing: {needle}");
    }
    for id in ["meters-canvas", "scope-luma", "scope-vector", "scope-parade"] {
        assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "canvas {id} missing from HTML");
    }
    assert!(!STYLE_CSS.contains("PLACEHOLDER"), "placeholder scope styling must be removed");
    assert!(!INDEX_HTML.contains("badge-planned"), "planned badges must be removed from HTML");
    assert!(!INDEX_HTML.contains("not built in this build"), "dead 'not built' copy must be removed");

    // Export form + FFmpeg bridge args + Preferences dialog.
    for needle in [
        "/api/transcode",
        "buildExportArgs(",
        "mp4-h264-aac",
        "webm-vp9-opus",
        "libx264",
        "libvpx-vp9",
        "libopus",
        "exportJobs",
        "Saved ${formatBytes(job.size)}",
        "opensight.preferences",
        "normalizePrefs(",
        "savePreferencesFromDialog(",
        "function applyPlaybackPrefs(",
        "applyPlaybackPrefs(",
        "pref-dialog",
    ] {
        assert!(APP_JS.contains(needle), "export/preferences wiring missing: {needle}");
    }
    for id in [
        "export-output",
        "export-preset",
        "export-start",
        "export-end",
        "export-run",
        "export-jobs",
        "export-clear",
        "pref-dialog",
        "pref-loop",
        "pref-speed",
        "pref-overlays",
        "pref-export-preset",
        "pref-export-dir",
    ] {
        assert!(INDEX_HTML.contains(&format!("id=\"{id}\"")), "form control {id} missing from HTML");
    }
    assert!(INDEX_HTML.contains("value=\"mp4-h264-aac\"") && INDEX_HTML.contains("value=\"webm-vp9-opus\""));
}

#[test]
fn tcp_roundtrip_serves_conflicts_schema_loudness_and_itunes_routes() {
    // 4 s stereo 16-bit 48 kHz 1 kHz sine, amplitude 0.1 (-20 dBFS sine -> ~ -20 LUFS).
    let sr = 48_000u32;
    let frames = (sr as usize) * 4;
    let mut data = Vec::with_capacity(frames * 4);
    for n in 0..frames {
        let v = (0.1 * (2.0 * std::f64::consts::PI * 1000.0 * n as f64 / sr as f64).sin() * 32767.0).round() as i16;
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
    let wav_path = temp_file("tcp_loudness", "wav", &wav);

    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let state = Arc::new(Mutex::new(UiState::new()));
    let server = std::thread::spawn(move || {
        for stream in listener.incoming().take(3) {
            let mut stream = stream.unwrap();
            ui::handle_stream(&mut stream, &state);
        }
    });

    // 1) GET /api/conflicts/schema
    let (status, headers, body) = tcp_exchange(
        addr,
        b"GET /api/conflicts/schema HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\n\r\n",
    );
    assert_eq!(status, 200);
    assert!(headers["content-type"].starts_with("application/json"));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["kind"], "conflicts schema");
    assert_eq!(v["count"], 20);
    assert_eq!(v["conflicts"].as_array().unwrap().len(), 20);

    // 2) POST /api/loudness
    let payload = json!({ "path": wav_path.display().to_string() }).to_string();
    let req = format!(
        "POST /api/loudness HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    let (status, _headers, body) = tcp_exchange(addr, req.as_bytes());
    assert_eq!(status, 200);
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["kind"], "loudness");
    let integrated = v["integrated_lufs"].as_f64().unwrap();
    assert!((integrated - (-20.0)).abs() < 1.0, "integrated {integrated}");
    assert!((v["momentary_max_lufs"].as_f64().unwrap() - (-20.0)).abs() < 1.0);

    // 3) POST /api/itunes/validate
    let payload = json!({
        "package": {
            "asset_type": "Feature",
            "provider_name": "Partner Label",
            "preview_territory": "Worldwide (WW)",
            "metadata_language": "en-US",
            "primary_asset_locale": "en-US",
            "primary_asset_name": "primary.mov",
            "profile": 8
        },
        "media": {
            "container": "MOV", "video_codec": "ProRes 422 HQ", "width": 1920, "height": 1080,
            "colorspace": "BT.709", "frame_rate": 23.976, "scan_order": "progressive",
            "display_aspect_ratio": "16:9",
            "audio": [{ "channels": ["L", "R"], "sample_rate": 48000, "bit_depth": 24, "codec": "Linear PCM" }]
        }
    })
    .to_string();
    let req = format!(
        "POST /api/itunes/validate HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
        payload.len(),
        payload
    );
    let (status, _headers, body) = tcp_exchange(addr, req.as_bytes());
    assert_eq!(status, 200, "{}", String::from_utf8_lossy(&body));
    let v: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(v["kind"], "itunes validation");
    assert_eq!(v["ok"], true);
    assert_eq!(v["violation count"], 0);
    assert_eq!(v["profile"]["name"], "Film (HD)");

    server.join().unwrap();
    let _ = std::fs::remove_file(&wav_path);
}
