//! SW-04 conflict coverage: 20 documented conflict IDs, concrete container-vs-essence
//! heuristics (ISO-BMFF tkhd/colr, AVI avih/strh/strf), missing audio, and the
//! `GET /api/conflicts/schema` endpoint.
use opensight_engine::analysis::{
    conflict_schema_json, conflict_spec, AnalysisContext, AnalysisEngine, ConflictProvider,
    AnalysisProvider, Finding, CONFLICTS,
};
use opensight_engine::inspect::analysis_report;
use opensight_engine::ui::{Request, UiState};
use opensight_engine::{Document, Track};
use serde_json::Value;

// ---------------------------------------------------------------------------
// MP4 fixtures
// ---------------------------------------------------------------------------

fn bx(typ: &str, body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ.as_bytes());
    v.extend_from_slice(body);
    v
}

fn tkhd(width: u32, height: u32) -> Vec<u8> {
    let mut b = vec![0u8; 84];
    b[76..80].copy_from_slice(&(width << 16).to_be_bytes());
    b[80..84].copy_from_slice(&(height << 16).to_be_bytes());
    bx("tkhd", &b)
}

fn colr_nclx(primaries: u16, transfer: u16, matrix: u16, full_range: bool) -> Vec<u8> {
    let mut payload = b"nclx".to_vec();
    payload.extend_from_slice(&primaries.to_be_bytes());
    payload.extend_from_slice(&transfer.to_be_bytes());
    payload.extend_from_slice(&matrix.to_be_bytes());
    payload.push(if full_range { 0x80 } else { 0x00 });
    bx("colr", &payload)
}

fn visual_entry(codec: &str, width: u16, height: u16, children: &[u8]) -> Vec<u8> {
    let mut body = vec![0u8; 78];
    body[24..26].copy_from_slice(&width.to_be_bytes());
    body[26..28].copy_from_slice(&height.to_be_bytes());
    body.extend_from_slice(children);
    bx(codec, &body)
}

fn trak_video(tkhd_box: Option<Vec<u8>>, entry: Vec<u8>) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(b"vide");
    hdlr.extend_from_slice(&[0u8; 12]);
    let mut stsd = vec![0u8; 8];
    stsd[7] = 1;
    stsd.extend(entry);
    let stbl = bx("stbl", &bx("stsd", &stsd));
    let minf = bx("minf", &stbl);
    let mdia = bx("mdia", &[bx("hdlr", &hdlr), minf].concat());
    let mut body = Vec::new();
    if let Some(t) = tkhd_box {
        body.extend(t);
    }
    body.extend(mdia);
    bx("trak", &body)
}

fn trak_audio() -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(b"soun");
    hdlr.extend_from_slice(&[0u8; 12]);
    bx("trak", &bx("mdia", &bx("hdlr", &hdlr)))
}

fn mp4_with(video: Vec<u8>, audio: bool) -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&4000u32.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(video);
    if audio {
        moov_body.extend(trak_audio());
    }
    [ftyp, bx("moov", &moov_body), bx("mdat", &[0u8; 8])].concat()
}

// ---------------------------------------------------------------------------
// AVI fixtures
// ---------------------------------------------------------------------------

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

fn strh_video(handler: &[u8; 4], scale: u32, rate: u32, length: u32) -> Vec<u8> {
    let mut b = vec![0u8; 56];
    b[0..4].copy_from_slice(b"vids");
    b[4..8].copy_from_slice(handler);
    b[20..24].copy_from_slice(&scale.to_le_bytes());
    b[24..28].copy_from_slice(&rate.to_le_bytes());
    b[32..36].copy_from_slice(&length.to_le_bytes());
    chunk(b"strh", &b)
}

fn strf_video(width: i32, height: i32, compression: &[u8; 4]) -> Vec<u8> {
    let mut b = vec![0u8; 40];
    b[0..4].copy_from_slice(&40u32.to_le_bytes());
    b[4..8].copy_from_slice(&width.to_le_bytes());
    b[8..12].copy_from_slice(&height.to_le_bytes());
    b[12..14].copy_from_slice(&1u16.to_le_bytes());
    b[14..16].copy_from_slice(&24u16.to_le_bytes());
    b[16..20].copy_from_slice(compression);
    chunk(b"strf", &b)
}

fn sample_avi(avih_chunk: Vec<u8>, strh_chunk: Vec<u8>, strf_chunk: Vec<u8>) -> Vec<u8> {
    let video = list(b"strl", &[strh_chunk, strf_chunk].concat());
    let hdrl = list(b"hdrl", &[avih_chunk, video].concat());
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    body.extend_from_slice(&chunk(b"idx1", &[0u8; 16]));
    chunk(b"RIFF", &body)
}

fn simple_avi(avih_chunk: Vec<u8>, strh_chunk: Vec<u8>, strf_chunk: Vec<u8>) -> Vec<u8> {
    // RIFF size field is ignored by the probe; same layout as analysis_test fixtures.
    sample_avi(avih_chunk, strh_chunk, strf_chunk)
}

fn run_conflicts(path: &str, bytes: &[u8]) -> Vec<Finding> {
    ConflictProvider.analyze(&AnalysisContext::new(path, bytes))
}

fn ids(findings: &[Finding]) -> Vec<&str> {
    findings.iter().map(|f| f.id.as_str()).collect()
}

fn message(findings: &[Finding], id: &str) -> String {
    findings
        .iter()
        .find(|f| f.id == id)
        .unwrap_or_else(|| panic!("expected finding {id}, got {:?}", ids(findings)))
        .message
        .clone()
}

// ---------------------------------------------------------------------------
// schema
// ---------------------------------------------------------------------------

#[test]
fn schema_has_the_twenty_documented_conflict_ids() {
    let documented = [
        "VideoSizeConflict", "DurationConflict", "FrameCountConflict", "TimeScaleConflict",
        "FormatConflict", "BitRateConflict", "BitDepthConflict", "SubsamplingConflict",
        "ColorSpaceConflict", "ColorPrimariesConflict", "ColorMatrixCoefficientsConflict",
        "ColorTransferCharacteristicsConflict", "RangeConflict", "AlphaChannelConflict",
        "LanguageConflict", "FrameRateAndFieldOrderConflict", "FramerateConflict",
        "FieldOrderConflict", "PixelAspectRatioConflict", "CleanApertureConflict",
    ];
    assert_eq!(CONFLICTS.len(), 20);
    let ids: Vec<&str> = CONFLICTS.iter().map(|c| c.id).collect();
    assert_eq!(ids, documented);

    let schema = conflict_schema_json();
    assert_eq!(schema["kind"], "conflicts schema");
    assert_eq!(schema["count"], 20);
    assert_eq!(schema["inline_count"], 14);
    let schema_ids: Vec<&str> = schema["conflicts"].as_array().unwrap().iter().map(|c| c["id"].as_str().unwrap()).collect();
    assert_eq!(schema_ids, documented);
    let exec_only: Vec<&str> = schema["executable_only"].as_array().unwrap().iter().map(|x| x.as_str().unwrap()).collect();
    assert_eq!(
        exec_only,
        vec![
            "VideoSizeConflict", "FrameCountConflict", "TimeScaleConflict", "FormatConflict",
            "FramerateConflict", "FieldOrderConflict"
        ]
    );
    assert_eq!(schema["conflicts"].as_array().unwrap().iter().filter(|c| c["inline"] == true).count(), 14);

    // Literal template provenance.
    let video_size = conflict_spec("VideoSizeConflict").unwrap();
    assert_eq!(
        video_size.template,
        "Conflict detected. The container says the dimensions are %dx%d, but the essence says the dimensions are %dx%d."
    );
    assert_eq!(video_size.template_status, "literal");
    assert_eq!(video_size.evidence_offset, 7473456);
    assert!(!video_size.inline);
    assert_eq!(conflict_spec("CleanApertureConflict").unwrap().template_status, "literal");
    assert_eq!(conflict_spec("CleanApertureConflict").unwrap().evidence_offset, 7473664);
    assert_eq!(conflict_spec("LanguageConflict").unwrap().template_status, "literal");
    assert_eq!(conflict_spec("FrameRateAndFieldOrderConflict").unwrap().evidence_offset, 7473808);
    assert_eq!(conflict_spec("TimeScaleConflict").unwrap().evidence_offset, 7474064);
    assert_eq!(conflict_spec("DurationConflict").unwrap().template_status, "fragment");
    assert_eq!(conflict_spec("BitRateConflict").unwrap().template_status, "inferred");
    assert_eq!(conflict_spec("FieldOrderConflict").unwrap().template_status, "inferred");
    assert_eq!(conflict_spec("NopeConflict"), None);

    // Honest gap notes are part of the schema.
    let notes = schema["notes"].as_array().unwrap();
    assert!(notes.len() >= 4);
    assert!(notes.iter().any(|n| n.as_str().unwrap().contains("tolerance")));
    assert!(schema["implemented_checks"].as_array().unwrap().len() >= 8);
}

#[test]
fn http_conflicts_schema_route() {
    let mut state = UiState::new();
    let resp = state.handle(&Request::new("GET", "/api/conflicts/schema"));
    assert_eq!(resp.status, 200);
    assert!(resp.content_type.starts_with("application/json"));
    let v: Value = serde_json::from_slice(&resp.body).unwrap();
    assert_eq!(v, conflict_schema_json());
    assert_eq!(v["count"], 20);
    assert_eq!(v["conflicts"].as_array().unwrap().len(), 20);
    for id in ["VideoSizeConflict", "FrameRateAndFieldOrderConflict", "CleanApertureConflict", "FramerateConflict"] {
        assert!(v["conflicts"].as_array().unwrap().iter().any(|c| c["id"] == id), "missing {id}");
    }
    // Method guard.
    let resp = state.handle(&Request::new("POST", "/api/conflicts/schema"));
    assert_eq!(resp.status, 405);
    let resp = state.handle(&Request { method: "POST".into(), path: "/api/conflicts/schema".into(), body: b"{}".to_vec(), headers: Vec::new() });
    assert_eq!(resp.status, 405);
}

// ---------------------------------------------------------------------------
// ISO-BMFF conflicts
// ---------------------------------------------------------------------------

#[test]
fn mp4_container_vs_essence_dimensions_conflict() {
    let video = trak_video(
        Some(tkhd(1920, 1080)),
        visual_entry("avc1", 1440, 1080, &[]),
    );
    let findings = run_conflicts("sized.mp4", &mp4_with(video, true));
    assert_eq!(ids(&findings), vec!["VideoSizeConflict"]);
    assert_eq!(
        findings[0].message,
        "Conflict detected. The container says the dimensions are 1920x1080, but the essence says the dimensions are 1440x1080."
    );
    assert_eq!(findings[0].severity, opensight_engine::analysis::Severity::Warning);

    // Matching tkhd and sample-entry dimensions -> no conflict.
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 1920, 1080, &[]));
    assert!(run_conflicts("ok.mp4", &mp4_with(video, true)).is_empty());

    // Without tkhd (or without sample-entry dimensions) there is nothing to compare.
    let video = trak_video(None, visual_entry("avc1", 1440, 1080, &[]));
    assert!(run_conflicts("no-tkhd.mp4", &mp4_with(video, true)).is_empty());
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 0, 0, &[]));
    assert!(run_conflicts("no-essence-size.mp4", &mp4_with(video, true)).is_empty());
}

#[test]
fn mp4_unknown_or_reserved_colour_codes_are_flagged() {
    // 2 = Unspecified for primaries/transfer/matrix in the colour code tables.
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("hvc1", 1920, 1080, &colr_nclx(2, 2, 2, false)));
    let findings = run_conflicts("unknown-colour.mp4", &mp4_with(video, true));
    assert_eq!(
        ids(&findings),
        vec![
            "ColorPrimariesConflict",
            "ColorTransferCharacteristicsConflict",
            "ColorMatrixCoefficientsConflict"
        ]
    );
    assert_eq!(
        message(&findings, "ColorPrimariesConflict"),
        "Conflict detected. The container says the color primaries is Unspecified (2), but the essence colour metadata is unknown."
    );
    assert!(message(&findings, "ColorTransferCharacteristicsConflict").contains("Unspecified (2)"));
    assert!(message(&findings, "ColorMatrixCoefficientsConflict").contains("Unspecified (2)"));

    // Reserved code 0 for primaries and transfer; matrix 0 (RGB identity) is a valid code.
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("hvc1", 1920, 1080, &colr_nclx(0, 0, 0, false)));
    let findings = run_conflicts("reserved-colour.mp4", &mp4_with(video, true));
    assert_eq!(ids(&findings), vec!["ColorPrimariesConflict", "ColorTransferCharacteristicsConflict"]);

    // Fully specified HDR10 colour (BT.2020 / PQ / BT.2020-NCL) -> no colour conflicts.
    let video = trak_video(Some(tkhd(3840, 2160)), visual_entry("hvc1", 3840, 2160, &colr_nclx(9, 16, 9, true)));
    assert!(run_conflicts("hdr.mp4", &mp4_with(video, true)).is_empty());
    // No colr box -> no colour guesses.
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 1920, 1080, &[]));
    assert!(run_conflicts("no-colr.mp4", &mp4_with(video, true)).is_empty());
}

#[test]
fn analysis_report_includes_conflict_findings_end_to_end() {
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 1440, 1080, &colr_nclx(2, 16, 9, true)));
    let bytes = mp4_with(video, true);
    let report = analysis_report("bad.mp4", &bytes);
    assert_eq!(report["kind"], "analysis");
    let providers: Vec<&str> = report["providers"].as_array().unwrap().iter().map(|p| p.as_str().unwrap()).collect();
    assert_eq!(providers, vec!["container-sanity", "conflicts", "missing-subtitle"]);
    let findings = report["findings"].as_array().unwrap();
    assert!(findings.iter().any(|f| f["id"] == "container-ok"));
    let vs = findings.iter().find(|f| f["id"] == "VideoSizeConflict").expect("VideoSizeConflict row");
    assert_eq!(vs["severity"], "warning");
    assert_eq!(
        vs["message"],
        "Conflict detected. The container says the dimensions are 1920x1080, but the essence says the dimensions are 1440x1080."
    );
    assert!(findings.iter().any(|f| f["id"] == "ColorPrimariesConflict"));
    assert!(!findings.iter().any(|f| f["id"] == "ColorTransferCharacteristicsConflict"));
}

// ---------------------------------------------------------------------------
// AVI conflicts
// ---------------------------------------------------------------------------

#[test]
fn avi_reports_size_format_frame_count_and_duration_conflicts() {
    // 30000/1001 fps matches 1e6/33367 within tolerance, so no frame-rate conflict.
    let bytes = sample_avi(
        avih(1920, 1080, 33367, 300, 2),
        strh_video(b"H264", 1001, 30000, 250),
        strf_video(1440, 1080, b"XVID"),
    );
    let findings = run_conflicts("mismatch.avi", &bytes);
    assert_eq!(
        ids(&findings),
        vec!["VideoSizeConflict", "FormatConflict", "FrameCountConflict", "DurationConflict"]
    );
    assert_eq!(
        message(&findings, "VideoSizeConflict"),
        "Conflict detected. The container says the dimensions are 1920x1080, but the essence says the dimensions are 1440x1080."
    );
    assert_eq!(
        message(&findings, "FormatConflict"),
        "Conflict detected. The container says the format is H264, but the essence says it is XVID."
    );
    assert_eq!(
        message(&findings, "FrameCountConflict"),
        "Conflict detected. The container says the frame count is 300, but the essence says it is 250."
    );
    assert_eq!(
        message(&findings, "DurationConflict"),
        "Conflict detected. The container says the duration is 10010 ms, but the essence says it is 8342 ms."
    );
}

#[test]
fn avi_frame_rate_conflict_uses_documented_template() {
    // Container main header: 40000 us/frame = 25 fps; stream header: 30000/1001 = 29.97 fps.
    let bytes = sample_avi(
        avih(1280, 720, 40000, 300, 2),
        strh_video(b"H264", 1001, 30000, 300),
        strf_video(1280, 720, b"H264"),
    );
    let findings = run_conflicts("fps.avi", &bytes);
    assert_eq!(ids(&findings), vec!["FrameRateAndFieldOrderConflict", "DurationConflict"]);
    assert_eq!(
        message(&findings, "FrameRateAndFieldOrderConflict"),
        "Conflict detected. The container says the frame rate is 1000000:40000, but the essence says it is 30000:1001."
    );
    // Container duration 300 * 40 ms = 12000 ms; essence duration 300 * 1001/30000 s = 10010 ms.
    assert!(message(&findings, "DurationConflict").contains("12000 ms"));
    assert!(message(&findings, "DurationConflict").contains("10010 ms"));
}

#[test]
fn avi_consistent_headers_produce_no_conflicts() {
    // Top-down DIB (negative biHeight) is compared by absolute height.
    let bytes = sample_avi(
        avih(1280, 720, 33367, 300, 2),
        strh_video(b"XVID", 1001, 30000, 300),
        strf_video(1280, -720, b"XVID"),
    );
    let findings = run_conflicts("clean.avi", &bytes);
    assert!(findings.is_empty(), "unexpected conflicts: {findings:?}");

    // Legacy fixture style: zeroed strh fields and no video strf -> nothing to compare.
    let bytes = simple_avi(
        avih(1280, 720, 33367, 300, 2),
        strh_video(b"\0\0\0\0", 0, 0, 0),
        chunk(b"strf", &[0u8; 16]),
    );
    assert!(run_conflicts("legacy.avi", &bytes).is_empty());
}

// ---------------------------------------------------------------------------
// declared tracks vs probe
// ---------------------------------------------------------------------------

#[test]
fn missing_audio_fires_when_document_declares_audio_but_probe_finds_none() {
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 1920, 1080, &[]));
    let no_audio = mp4_with(video.clone(), false);
    let with_audio = mp4_with(video, true);

    let mut doc = Document::new("clip.mp4");
    doc.audio.push(Track { kind: "audio", label: "Audio 1".into() });
    let engine = AnalysisEngine::v1();

    let findings = engine.run(&AnalysisContext::new("clip.mp4", &no_audio).with_document(&doc));
    assert!(ids(&findings).contains(&"missing-audio"));
    let f = findings.iter().find(|f| f.id == "missing-audio").unwrap();
    assert_eq!(f.severity, opensight_engine::analysis::Severity::Warning);
    assert_eq!(f.message, "expected 1 audio track(s) but media probe found 0");

    // Probe finds the audio stream -> clean.
    let findings = engine.run(&AnalysisContext::new("clip.mp4", &with_audio).with_document(&doc));
    assert!(!ids(&findings).contains(&"missing-audio"));

    // No declared audio track -> nothing to compare.
    let doc_no_audio = Document::new("clip.mp4");
    let findings = engine.run(&AnalysisContext::new("clip.mp4", &no_audio).with_document(&doc_no_audio));
    assert!(!ids(&findings).contains(&"missing-audio"));
}

#[test]
fn declared_subtitle_track_without_essence_still_reports_missing_subtitle() {
    let video = trak_video(Some(tkhd(1920, 1080)), visual_entry("avc1", 1920, 1080, &[]));
    let bytes = mp4_with(video, true);
    let mut doc = Document::new("clip.mp4");
    doc.subtitles.push(Track { kind: "subtitle", label: "Subtitle 1".into() });
    let findings = AnalysisEngine::v1().run(&AnalysisContext::new("clip.mp4", &bytes).with_document(&doc));
    assert!(ids(&findings).contains(&"missing-subtitle"));
    let f = findings.iter().find(|f| f.id == "missing-subtitle").unwrap();
    assert_eq!(f.message, "expected 1 subtitle track(s) but media probe found 0");
    // missing-subtitle is OpenSight's own detector, not one of the 20 documented IDs.
    assert!(conflict_spec("missing-subtitle").is_none());
    assert!(conflict_spec("missing-audio").is_none());
}

#[test]
fn formats_without_independent_container_and_essence_values_emit_no_conflicts() {
    // WAV, PNG and garbage bytes: ConflictProvider stays silent (honest gap, not a pass).
    let mut wav = Vec::new();
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36u32 + 64).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&48000u32.to_le_bytes());
    wav.extend_from_slice(&(48000u32 * 4).to_le_bytes());
    wav.extend_from_slice(&4u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&64u32.to_le_bytes());
    wav.resize(wav.len() + 64, 0);
    assert!(run_conflicts("a.wav", &wav).is_empty());

    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&64u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    assert!(run_conflicts("a.png", &png).is_empty());

    assert!(run_conflicts("garbage.bin", b"not media").is_empty());
}
