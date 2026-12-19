//! Integration coverage for the round-24 gaps:
//! * deep native MPEG-TS probe (streams/descriptors/PES/PCR/SCTE-35) in inspect + analysis
//! * CPU tone-map wired into POST /api/transcode (ffmpeg rawvideo pipe, real output file)
//! * extended iTunes package metadata builder (chapters/timecode/comment/title/locale/
//!   provider/vendor/accessibility/artwork) via HTTP route and CLI
//! * DProperty editability API + inspector indicator assets
use std::process::Command;

use opensight_engine::analysis::{AnalysisContext, AnalysisEngine};
use opensight_engine::ffmpeg;
use opensight_engine::inspect::{analysis_report, inspect_json};
use opensight_engine::mpegts;
use opensight_engine::ui::{Request, UiState, APP_JS, STYLE_CSS};
use serde_json::{json, Value};

fn post(path: &str, body: &Value) -> Request {
    Request {
        method: "POST".into(),
        path: path.into(),
        body: serde_json::to_vec(body).unwrap(),
        headers: Vec::new(),
    }
}

fn get(path: &str) -> Request {
    Request { method: "GET".into(), path: path.into(), body: Vec::new(), headers: Vec::new() }
}

fn body_json(resp: &opensight_engine::ui::Response) -> Value {
    serde_json::from_slice(&resp.body).unwrap_or_else(|e| panic!("bad JSON ({e}): {}", String::from_utf8_lossy(&resp.body)))
}

fn temp_dir(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("opensight_deep_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

// ---------------------------------------------------------------------------
// synthetic MPEG-TS fixtures
// ---------------------------------------------------------------------------

fn ts_packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
    let mut p = vec![0x47u8];
    p.push(if pusi { 0x40 } else { 0 } | ((pid >> 8) as u8 & 0x1F));
    p.push((pid & 0xFF) as u8);
    p.push(0x10);
    p.extend_from_slice(payload);
    p.resize(188, 0xFF);
    p
}

fn ts_packet_pcr(pid: u16, pcr_base: u64) -> Vec<u8> {
    let mut p = vec![0x47u8];
    p.push((pid >> 8) as u8 & 0x1F);
    p.push((pid & 0xFF) as u8);
    p.push(0x30);
    p.push(183);
    p.push(0x10);
    p.extend_from_slice(&[
        (pcr_base >> 25) as u8,
        (pcr_base >> 17) as u8,
        (pcr_base >> 9) as u8,
        (pcr_base >> 1) as u8,
        ((pcr_base & 1) as u8) << 7 | 0x7E,
        0x00,
    ]);
    p.resize(188, 0xFF);
    p
}

fn synthetic_ts(with_pcr: bool) -> Vec<u8> {
    let mut data = Vec::new();
    let pat: Vec<u8> = vec![0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0, 0, 0, 0];
    data.extend(ts_packet(0, true, &pat));
    let mut streams: Vec<u8> = Vec::new();
    streams.extend_from_slice(&[0x1B, 0xE1, 0x01, 0xF0, 6, 0x05, 4, b'H', b'D', b'M', b'V']);
    streams.extend_from_slice(&[0x0F, 0xE1, 0x02, 0xF0, 8, 0x0A, 6, b'e', b'n', b'g', 0, b's', b'p']);
    streams.extend_from_slice(&[0x86, 0xE1, 0x03, 0xF0, 0]);
    let section_len = 9 + 4 + streams.len() + 4 - 3;
    let mut pmt: Vec<u8> = vec![0x00, 0x02, 0xB0 | ((section_len >> 8) as u8 & 0x0F), (section_len & 0xFF) as u8];
    pmt.extend_from_slice(&[0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00]);
    pmt.extend_from_slice(&streams);
    pmt.extend_from_slice(&[0, 0, 0, 0]);
    data.extend(ts_packet(0x100, true, &pmt));
    if with_pcr {
        data.extend(ts_packet_pcr(0x101, 90_000));
        data.extend(ts_packet_pcr(0x101, 180_000));
    }
    for _ in 0..3 {
        let mut pes = vec![0x00, 0x00, 0x01, 0xE0, 0x00, 0x00, 0x80, 0x00, 0x00];
        pes.extend_from_slice(&[0xAA; 60]);
        data.extend(ts_packet(0x101, true, &pes));
    }
    let mut apes = vec![0x00, 0x00, 0x01, 0xC0, 0x00, 0x00, 0x80, 0x00, 0x00];
    apes.extend_from_slice(&[0xBB; 30]);
    data.extend(ts_packet(0x102, true, &apes));
    let mut scte = vec![0x00, 0x00, 0x01, 0xFC, 0x00, 0x00];
    let mut sec = vec![0u8; 20];
    sec[0] = 0xFC;
    sec[13] = 0x05; // splice_insert
    scte.extend_from_slice(&sec);
    data.extend(ts_packet(0x103, true, &scte));
    data
}

#[test]
fn deep_mpegts_probe_feeds_inspect_and_analysis() {
    let bytes = synthetic_ts(true);
    let info = mpegts::probe_ts(&bytes).unwrap();
    assert_eq!(info.programs, 1);
    assert_eq!(info.pmt_pids, vec![0x100]);
    assert_eq!(info.pcr_pid, Some(0x101));
    assert_eq!(info.pcr_samples, 2);
    assert_eq!(info.pcr_min_90k, Some(90_000));
    assert_eq!(info.pcr_max_90k, Some(180_000));
    assert_eq!(info.video_streams, 1);
    assert_eq!(info.audio_streams, 1);
    assert_eq!(info.streams.len(), 3);
    let audio = info.streams.iter().find(|s| s.pid == 0x102).unwrap();
    assert_eq!(audio.languages, vec!["eng"]);
    assert_eq!(audio.descriptors[0].tag, 0x0A);
    assert_eq!(audio.descriptors[0].name, "ISO_639_language_descriptor");
    let video = info.streams.iter().find(|s| s.pid == 0x101).unwrap();
    assert_eq!(video.codec, "H.264/AVC");
    assert_eq!(video.registration.as_deref(), Some("HDMV"));
    assert_eq!(video.pes_packets, 3);
    assert_eq!(info.scte35_packets, 1);
    assert_eq!(info.scte35_events, 1);

    let report = inspect_json("deep.ts", &bytes).unwrap();
    assert_eq!(report["format"], "MPEG-TS");
    assert_eq!(report["packets"], info.packets);
    assert_eq!(report["programs"], 1);
    assert_eq!(report["pcrSamples"], 2);
    assert_eq!(report["pcrPid"], 0x101);
    assert_eq!(report["pcrMin90k"], 90_000);
    assert_eq!(report["pcrMax90k"], 180_000);
    assert_eq!(report["pesPackets"], 5);
    assert_eq!(report["pmtPids"], json!([256]));
    assert_eq!(report["streams"].as_array().unwrap().len(), 3);
    let audio_json = report["streams"].as_array().unwrap().iter().find(|s| s["pid"] == 0x102).unwrap();
    assert_eq!(audio_json["kind"], "audio");
    assert_eq!(audio_json["languages"], json!(["eng"]));
    assert_eq!(audio_json["pesPackets"], 1);
    assert_eq!(audio_json["descriptors"][0]["name"], "ISO_639_language_descriptor");
    assert_eq!(report["scte35"]["present"], true);
    assert_eq!(report["scte35"]["packets"], 1);
    assert_eq!(report["scte35"]["events"], 1);
    let pes = report["pesCounts"].as_array().unwrap();
    assert!(pes.iter().any(|p| p["pid"] == 0x101 && p["packets"] == 3));
    assert!(pes.iter().any(|p| p["pid"] == 0x102 && p["packets"] == 1));

    let analysis = analysis_report("deep.ts", &bytes);
    let findings = analysis["findings"].as_array().unwrap();
    let ids: Vec<&str> = findings.iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"container-ok"));
    assert!(ids.contains(&"ts-stream-language"));
    assert!(ids.contains(&"ts-scte35"));
    assert!(!ids.contains(&"ts-no-pcr"));
    let ok = findings.iter().find(|f| f["id"] == "container-ok").unwrap();
    let msg = ok["message"].as_str().unwrap();
    assert!(msg.contains("5 PES packet(s)"), "{msg}");
    assert!(msg.contains("2 PCR sample(s)"), "{msg}");
    let scte = findings.iter().find(|f| f["id"] == "ts-scte35").unwrap();
    assert!(scte["message"].as_str().unwrap().contains("1 splice event(s)"));

    // PES packets without any PCR sample -> ts-no-pcr warning.
    let no_pcr = synthetic_ts(false);
    let findings = AnalysisEngine::v1().run(&AnalysisContext::new("nopcr.ts", &no_pcr));
    let ids: Vec<&str> = findings.iter().map(|f| f.id.as_str()).collect();
    assert!(ids.contains(&"ts-no-pcr"), "ids: {ids:?}");
}

#[test]
fn mpegts_real_ffmpeg_stream_with_languages_and_pcr() {
    if ffmpeg::capability()["available"] != true {
        eprintln!("skipping: ffmpeg/ffprobe not available");
        return;
    }
    let dir = temp_dir("tsreal");
    let out = dir.join("multi.ts");
    let status = Command::new(ffmpeg::ffmpeg_bin())
        .args([
            "-y", "-v", "error",
            "-f", "lavfi", "-i", "testsrc2=size=160x90:rate=25:duration=0.4",
            "-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000:duration=0.4",
            "-f", "lavfi", "-i", "sine=frequency=660:sample_rate=48000:duration=0.4",
            "-map", "0:v", "-map", "1:a", "-map", "2:a",
            "-metadata:s:a:0", "language=eng",
            "-metadata:s:a:1", "language=fra",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-c:a", "aac", "-f", "mpegts",
        ])
        .arg(&out)
        .status()
        .expect("run ffmpeg");
    if !status.success() {
        eprintln!("skipping: ffmpeg could not generate the TS fixture");
        return;
    }
    let bytes = std::fs::read(&out).unwrap();
    let info = mpegts::probe_ts(&bytes).expect("probe real TS");
    assert!(info.packets > 10);
    assert_eq!(info.programs, 1);
    assert_eq!(info.pmt_pids.len(), 1);
    assert!(info.pcr_pid.is_some());
    assert!(info.pcr_samples > 0, "real TS should carry PCR samples");
    assert!(info.pcr_max_90k.unwrap() >= info.pcr_min_90k.unwrap());
    assert!(info.video_streams >= 1);
    assert!(info.audio_streams >= 2);
    assert!(info.pes_packets > 0);
    let video = info.streams.iter().find(|s| s.kind == "video").expect("video stream");
    assert_eq!(video.codec, "H.264/AVC");
    assert!(video.pes_packets > 0);
    let audio: Vec<&mpegts::TsStream> = info.streams.iter().filter(|s| s.kind == "audio").collect();
    assert_eq!(audio.len(), 2);
    let langs: Vec<String> = audio.iter().flat_map(|s| s.languages.iter().cloned()).collect();
    assert!(langs.contains(&"eng".to_string()), "langs: {langs:?}");
    assert!(langs.contains(&"fra".to_string()), "langs: {langs:?}");
    assert!(audio.iter().all(|s| s.pes_packets > 0));
    // Inspect JSON mirrors the probe and SCTE-35 is absent in this stream.
    let report = inspect_json("multi.ts", &bytes).unwrap();
    assert_eq!(report["pcrSamples"].as_u64().unwrap() as usize, info.pcr_samples);
    assert_eq!(report["scte35"]["present"], false);
    let analysis = analysis_report("multi.ts", &bytes);
    let findings = analysis["findings"].as_array().unwrap();
    let ids: Vec<&str> = findings.iter().map(|f| f["id"].as_str().unwrap()).collect();
    assert!(ids.contains(&"container-ok"));
    assert!(!ids.contains(&"ts-no-pcr"), "real TS has PCR: {ids:?}");
    assert!(ids.contains(&"ts-stream-language"));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// CPU tone-map transcode
// ---------------------------------------------------------------------------

fn make_hdr_clip(dir: &std::path::Path) -> Option<std::path::PathBuf> {
    let input = dir.join("hdr_in.mp4");
    let status = Command::new(ffmpeg::ffmpeg_bin())
        .args([
            "-y", "-v", "error",
            "-f", "lavfi", "-i", "testsrc2=size=64x48:rate=10:duration=0.4",
            "-c:v", "libx264", "-preset", "ultrafast", "-pix_fmt", "yuv420p",
            "-color_primaries", "bt2020", "-color_trc", "smpte2084", "-colorspace", "bt2020nc",
            "-an",
        ])
        .arg(&input)
        .status()
        .ok()?;
    status.success().then_some(input)
}

fn decode_rgb(path: &std::path::Path) -> Vec<u8> {
    let out = Command::new(ffmpeg::ffmpeg_bin())
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "rawvideo", "-pix_fmt", "rgb24", "pipe:1"])
        .output()
        .expect("run ffmpeg decode");
    assert!(out.status.success(), "decode failed: {}", String::from_utf8_lossy(&out.stderr));
    out.stdout
}

#[test]
fn transcode_route_applies_cpu_tone_map_to_real_frames() {
    if ffmpeg::capability()["available"] != true {
        eprintln!("skipping: ffmpeg/ffprobe not available");
        return;
    }
    let dir = temp_dir("tonemap");
    let Some(input) = make_hdr_clip(&dir) else {
        eprintln!("skipping: ffmpeg could not generate the HDR-labelled fixture");
        return;
    };
    let plain = dir.join("plain.mp4");
    let mapped = dir.join("mapped.mp4");
    let mapped_hlg = dir.join("mapped_hlg.mp4");
    let mut state = UiState::new();
    let encode_args = json!(["-c:v", "mpeg4", "-q:v", "2", "-pix_fmt", "yuv420p", "-an"]);

    // Baseline without tone-map.
    let resp = state.handle(&post("/api/transcode", &json!({
        "input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "args": encode_args
    })));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    let base = body_json(&resp);
    assert_eq!(base["kind"], "transcoded");
    assert!(base.get("toneMap").is_none());

    // Validation errors for malformed tone_map options.
    for bad in [
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": "pq"}),
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": {}}),
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": {"transfer": "srgb"}}),
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": {"transfer": "pq", "max_display_luminance": -1}}),
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": {"transfer": "hlg", "hlg_gamma": 0}}),
        json!({"input": input.to_str().unwrap(), "output": plain.to_str().unwrap(), "tone_map": {"transfer": "pq", "flag5": 999}}),
    ] {
        let resp = state.handle(&post("/api/transcode", &bad));
        assert_eq!(resp.status, 400, "expected 400 for {bad}: {}", String::from_utf8_lossy(&resp.body));
    }

    // PQ tone-map via the CPU LUT on real decoded frames.
    let resp = state.handle(&post("/api/transcode", &json!({
        "input": input.to_str().unwrap(),
        "output": mapped.to_str().unwrap(),
        "args": encode_args,
        "tone_map": {"transfer": "pq", "max_display_luminance": 1000.0, "hlg_gamma": 1.2, "apply_matrix": true}
    })));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    let body = body_json(&resp);
    assert_eq!(body["kind"], "transcoded");
    assert_eq!(body["toneMap"]["applied"], true);
    assert_eq!(body["toneMap"]["path"], "cpu-lut");
    assert_eq!(body["toneMap"]["transfer"], "pq");
    assert_eq!(body["toneMap"]["applyMatrix"], true);
    assert_eq!(body["toneMap"]["frames"], 4);
    assert_eq!(body["toneMap"]["width"], 64);
    assert_eq!(body["toneMap"]["height"], 48);
    assert_eq!(body["toneMap"]["frameRate"], "10/1");
    let out_len = std::fs::metadata(&mapped).unwrap().len();
    assert!(out_len > 0);
    assert_eq!(body["size"].as_u64().unwrap(), out_len);

    // Output is a real decodable video with the same dimensions.
    let probe = ffmpeg::probe_json(mapped.to_str().unwrap()).unwrap();
    let v = probe["streams"].as_array().unwrap().iter().find(|s| s["codec_type"] == "video").unwrap();
    assert_eq!(v["width"], 64);
    assert_eq!(v["height"], 48);
    assert!(v["codec_name"].as_str().is_some());
    let png = ffmpeg::extract_frame_png(mapped.to_str().unwrap(), 0.1).unwrap();
    assert!(png.starts_with(b"\x89PNG\r\n\x1a\n"));

    // The CPU LUT actually changed pixels compared to the plain encode.
    let plain_px = decode_rgb(&plain);
    let mapped_px = decode_rgb(&mapped);
    assert_eq!(plain_px.len(), mapped_px.len());
    assert_eq!(plain_px.len(), 64 * 48 * 3 * 4);
    assert_ne!(plain_px, mapped_px, "tone-mapped frames should differ from plain pass-through encode");

    // HLG path also works.
    let resp = state.handle(&post("/api/transcode", &json!({
        "input": input.to_str().unwrap(),
        "output": mapped_hlg.to_str().unwrap(),
        "args": encode_args,
        "tone_map": {"transfer": "hlg", "hlg_gamma": 1.2, "apply_matrix": false}
    })));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    let body = body_json(&resp);
    assert_eq!(body["toneMap"]["transfer"], "hlg");
    assert_eq!(body["toneMap"]["applyMatrix"], false);
    assert!(std::fs::metadata(&mapped_hlg).unwrap().len() > 0);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// iTunes package builder route + CLI
// ---------------------------------------------------------------------------

fn extended_spec(dir: &std::path::Path) -> Value {
    let media = dir.join("feature.mov");
    std::fs::write(&media, b"movie-bytes").unwrap();
    let subs = dir.join("feature.scc");
    std::fs::write(&subs, b"Scenarist_SCC V1.0").unwrap();
    let art = dir.join("chapter1.jpg");
    std::fs::write(&art, b"jpeg-one").unwrap();
    json!({
        "name": "Feature_01",
        "provider": "Studio",
        "locale": "en_US",
        "title_locale": "en-US",
        "title": "Feature Film",
        "comment": "premiere cut",
        "vendor_id": "VEND123",
        "timecode_format": "30/999 1000/dropNTSC",
        "out_dir": dir.join("out").display().to_string(),
        "assets": [
            {
                "type": "full",
                "path": media.display().to_string(),
                "territory": "US",
                "crop": {"left": 0, "right": 8, "top": 2, "bottom": 2},
                "accessibility": {"captions_available": false, "reason_code": "captions.unavailable", "textless_master": true}
            },
            {
                "type": "full",
                "path": subs.display().to_string(),
                "role": "subtitles",
                "locale": "en_US",
                "program_start_timecode": "-01:00:00:00"
            }
        ],
        "chapters": [
            {"start_time": "00:00:00:00", "title": "Opening", "image": art.display().to_string()},
            {"start_time": "00:04:30:00", "title": "Finale"}
        ]
    })
}

#[test]
fn itunes_build_route_emits_extended_metadata_xml() {
    let dir = temp_dir("itunesroute");
    let spec = extended_spec(&dir);
    let mut state = UiState::new();
    let resp = state.handle(&post("/api/itunes/build", &spec));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    let out = body_json(&resp);
    assert_eq!(out["ok"], true);
    assert_eq!(out["timecode_format"], "30/999 1000/dropNTSC");
    assert_eq!(out["locale"], "en-US");
    let meta = std::path::PathBuf::from(out["metadata_path"].as_str().unwrap());
    assert!(meta.is_file());
    let xml = std::fs::read_to_string(&meta).unwrap();
    assert!(xml.contains("<!-- iTunes Film Metadata generated by OpenSight"));
    assert!(xml.contains("premiere cut"));
    assert!(xml.contains("<!--") && xml.contains("-->"));
    assert!(xml.contains("<package version=\"film5.2\" xmlns=\"http://apple.com/itunes/importer\" language=\"en-US\">"));
    assert!(xml.contains("<provider>Studio</provider>"));
    assert!(xml.contains("<language>en-US</language>"));
    assert!(xml.contains("<vendor_id>VEND123</vendor_id>"));
    assert!(xml.contains("<title locale=\"en-US\">Feature Film</title>"));
    assert!(xml.contains("<chapters timecode_format=\"30/999 1000/dropNTSC\">"));
    assert!(xml.contains("<chapter start_time=\"00:00:00:00\">"));
    assert!(xml.contains("<title locale=\"en-US\">Opening</title>"));
    assert!(xml.contains("<title locale=\"en-US\">Finale</title>"));
    assert!(xml.contains("<artwork file_name=\"chapter1.jpg\" size=\"8\" checksum_type=\"md5\""));
    assert!(xml.contains("<attribute name=\"crop.right\">8</attribute>"));
    assert!(xml.contains("<attribute name=\"crop.top\">2</attribute>"));
    assert!(xml.contains("<accessibility_info>"));
    assert!(xml.contains("available=\"false\" reason_code=\"captions.unavailable\""));
    assert!(xml.contains("<attribute name=\"image.textless_master\"></attribute>"));
    assert!(xml.contains("<data_file role=\"subtitles\""));
    assert!(xml.contains("<attribute name=\"program.start.timecode\">-01:00:00:00</attribute>"));
    assert!(xml.contains(&format!("checksum=\"{}\"", opensight_engine::itunes_build::md5_hex(b"jpeg-one"))));
    assert!(meta.parent().unwrap().join("chapter1.jpg").is_file());
    assert_eq!(out["chapters"].as_array().unwrap().len(), 2);
    assert_eq!(out["chapters"][0]["artwork"]["md5"], opensight_engine::itunes_build::md5_hex(b"jpeg-one"));

    // Invalid options surface the recovered messages as HTTP 400.
    let bad_tc = state.handle(&post("/api/itunes/build", &{
        let mut s = spec.clone();
        s["out_dir"] = json!(dir.join("out_bad").display().to_string());
        s["timecode_format"] = json!("nope");
        s
    }));
    assert_eq!(bad_tc.status, 400);
    assert!(body_json(&bad_tc)["error"].as_str().unwrap().contains("Invalid time code type encountered."));
    let bad_terr = state.handle(&post("/api/itunes/build", &{
        let mut s = spec.clone();
        s["out_dir"] = json!(dir.join("out_bad2").display().to_string());
        s["assets"][0]["territory"] = json!("USA");
        s
    }));
    assert_eq!(bad_terr.status, 400);
    assert!(body_json(&bad_terr)["error"].as_str().unwrap().contains("Unable to extract territory code."));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn itunes_build_cli_writes_extended_package() {
    let dir = temp_dir("itunescli");
    let spec = extended_spec(&dir);
    let spec_path = dir.join("spec.json");
    std::fs::write(&spec_path, serde_json::to_vec_pretty(&spec).unwrap()).unwrap();
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("itunes-build").arg(&spec_path).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let report: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(report["ok"], true);
    assert_eq!(report["package_name"], "Feature_01");
    let meta = std::path::PathBuf::from(report["metadata_path"].as_str().unwrap());
    assert!(meta.is_file());
    assert!(meta.ends_with("Feature_01.itmsp/metadata.xml") || meta.ends_with("Feature_01.itmsp\\metadata.xml"));
    let xml = std::fs::read_to_string(&meta).unwrap();
    assert!(xml.contains("<chapters timecode_format=\"30/999 1000/dropNTSC\">"));
    assert!(xml.contains("<vendor_id>VEND123</vendor_id>"));
    assert!(xml.contains("<artwork file_name=\"chapter1.jpg\""));
    // Invalid spec exits non-zero with the recovered message.
    let bad_path = dir.join("bad.json");
    let bad_spec = json!({
        "name": "Feature_01", "provider": "x", "locale": "en", "timecode_format": "bogus",
        "assets": [{"type": "preview", "path": dir.join("feature.mov").display().to_string()}]
    });
    std::fs::write(&bad_path, serde_json::to_vec(&bad_spec).unwrap()).unwrap();
    let out = Command::new(exe).arg("itunes-build").arg(&bad_path).output().unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("Invalid time code type encountered."));
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// DProperty editability API + UI indicator
// ---------------------------------------------------------------------------

#[test]
fn properties_editability_route_accepts_single_and_batch() {
    let mut state = UiState::new();
    let resp = state.handle(&post("/api/properties/editability", &json!({"name": "Rate", "flags": 1, "populated": 1})));
    assert_eq!(resp.status, 200, "{}", String::from_utf8_lossy(&resp.body));
    let v = body_json(&resp);
    assert_eq!(v["kind"], "property editability");
    assert_eq!(v["count"], 1);
    assert_eq!(v["properties"][0]["name"], "Rate");
    assert_eq!(v["properties"][0]["isCorrectType"], true);
    assert_eq!(v["properties"][0]["isReadOnly"], true);
    assert_eq!(v["properties"][0]["populated"], true);
    assert_eq!(v["properties"][0]["editable"], false);
    assert_eq!(v["properties"][0]["state"], "read-only");
    assert_eq!(v["properties"][0]["flags"], 1);
    assert_eq!(v["properties"][0]["afterClear"]["populated"], false);

    let resp = state.handle(&post("/api/properties/editability", &json!({"properties": [
        {"name": "Editable", "flags": 0, "populated": 1},
        {"name": "Empty", "flags": 2, "populated": 0},
        {"name": "Locked", "flags": 5, "populated": 1, "aux_c2": 3}
    ]})));
    assert_eq!(resp.status, 200);
    let v = body_json(&resp);
    assert_eq!(v["count"], 3);
    assert_eq!(v["editableCount"], 2);
    assert_eq!(v["readOnlyCount"], 1);
    assert_eq!(v["properties"][0]["editable"], true);
    assert_eq!(v["properties"][1]["populated"], false);
    assert_eq!(v["properties"][1]["editable"], true);
    assert_eq!(v["properties"][2]["isReadOnly"], true);
    assert_eq!(v["properties"][2]["auxC2"], 3);

    // Validation and method guard.
    for bad in [json!({}), json!({"flags": 256}), json!({"flags": "x"}), json!({"properties": {}}), json!({"properties": [42]})] {
        let resp = state.handle(&post("/api/properties/editability", &bad));
        assert_eq!(resp.status, 400, "expected 400 for {bad}");
        assert!(body_json(&resp)["error"].is_string());
    }
    let resp = state.handle(&Request { method: "POST".into(), path: "/api/properties/editability".into(), body: b"not json".to_vec(), headers: Vec::new() });
    assert_eq!(resp.status, 400);
    assert_eq!(state.handle(&get("/api/properties/editability")).status, 405);
}

#[test]
fn inspector_ui_assets_carry_dproperty_indicator() {
    for needle in ["dpropertyEditability", "dprop-badge", "dprop-legend", "DProperty", "flags +0xc4 bit 0"] {
        assert!(APP_JS.contains(needle), "app.js missing DProperty indicator piece: {needle}");
    }
    for needle in [".dprop-badge", ".dprop-legend", ".dprop-badge.is-readonly"] {
        assert!(STYLE_CSS.contains(needle), "style.css missing DProperty indicator class: {needle}");
    }
    let mut state = UiState::new();
    let resp = state.handle(&get("/ui/app.js"));
    assert_eq!(resp.status, 200);
    assert!(String::from_utf8_lossy(&resp.body).contains("dpropertyEditability"));
}
