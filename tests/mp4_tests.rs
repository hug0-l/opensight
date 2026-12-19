use opensight_engine::mp4::{
    colour_primaries_name, matrix_coefficients_name, transfer_characteristics_name,
};
use opensight_engine::probe_mp4;

fn bx(typ: &str, body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ.as_bytes());
    v.extend_from_slice(body);
    v
}

fn trak(handler: &str, codec: &str) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler.as_bytes());
    hdlr.extend_from_slice(&[0u8; 12]);
    let mut stsd = vec![0u8; 8]; // version/flags + entry_count (patched below)
    stsd[7] = 1;
    let mut entry = 16u32.to_be_bytes().to_vec(); // sample entry size
    entry.extend_from_slice(codec.as_bytes());    // format fourcc
    entry.extend_from_slice(&[0u8; 8]);           // reserved + fields
    stsd.extend(entry);
    let stbl = bx("stbl", &bx("stsd", &stsd));
    let minf = bx("minf", &stbl);
    bx("trak", &bx("mdia", &[bx("hdlr", &hdlr), minf].concat()))
}

fn trak_with_entry(handler: &str, entry: Vec<u8>) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler.as_bytes());
    hdlr.extend_from_slice(&[0u8; 12]);
    let mut stsd = vec![0u8; 8]; // version/flags + entry_count (patched below)
    stsd[7] = 1;
    stsd.extend(entry);
    let stbl = bx("stbl", &bx("stsd", &stsd));
    let minf = bx("minf", &stbl);
    bx("trak", &bx("mdia", &[bx("hdlr", &hdlr), minf].concat()))
}

/// VisualSampleEntry: 78-byte header (width/height/depth) + optional child boxes.
fn visual_entry(codec: &str, width: u16, height: u16, children: &[u8]) -> Vec<u8> {
    let mut body = vec![0u8; 78];
    body[24..26].copy_from_slice(&width.to_be_bytes());
    body[26..28].copy_from_slice(&height.to_be_bytes());
    body[74..76].copy_from_slice(&0x0018u16.to_be_bytes());
    body.extend_from_slice(children);
    bx(codec, &body)
}

/// AudioSampleEntry version 0: channelcount at 16, 16.16 samplerate at 24.
fn audio_entry(codec: &str, channels: u16, sample_rate: u32) -> Vec<u8> {
    let mut body = vec![0u8; 28];
    body[16..18].copy_from_slice(&channels.to_be_bytes());
    body[24..28].copy_from_slice(&(sample_rate << 16).to_be_bytes());
    bx(codec, &body)
}

fn colr_nclx(primaries: u16, transfer: u16, matrix: u16, full_range: bool) -> Vec<u8> {
    let mut payload = b"nclx".to_vec();
    payload.extend_from_slice(&primaries.to_be_bytes());
    payload.extend_from_slice(&transfer.to_be_bytes());
    payload.extend_from_slice(&matrix.to_be_bytes());
    payload.push(if full_range { 0x80 } else { 0x00 });
    bx("colr", &payload)
}

fn rich_mp4() -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&4000u32.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);
    // HDR10-style BT.2020 / PQ / BT.2020-NCL, full range.
    let video = trak_with_entry(
        "vide",
        visual_entry("hvc1", 3840, 2160, &colr_nclx(9, 16, 9, true)),
    );
    let audio = trak_with_entry("soun", audio_entry("mp4a", 2, 48000));
    let subtitle = trak_with_entry("subt", bx("wvtt", &[0u8; 8]));
    moov_body.extend(video);
    moov_body.extend(audio);
    moov_body.extend(subtitle);
    let moov = bx("moov", &moov_body);
    let mdat = bx("mdat", &[0u8; 8]);
    [ftyp, moov, mdat].concat()
}

fn sample_mp4() -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes()); // timescale
    mvhd[16..20].copy_from_slice(&2500u32.to_be_bytes()); // duration
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(trak("vide", "avc1"));
    moov_body.extend(trak("soun", "mp4a"));
    moov_body.extend(trak("soun", "ac-3"));
    moov_body.extend(trak("text", "tx3g"));
    let moov = bx("moov", &moov_body);
    let mdat = bx("mdat", &[0u8; 16]);
    [ftyp, moov, mdat].concat()
}

#[test]
fn probe_mp4_counts_and_duration() {
    let info = probe_mp4(&sample_mp4()).expect("probe ok");
    assert_eq!(info.major_brand, "isom");
    assert_eq!(info.compatible_brands, vec!["isom".to_string(), "mp42".to_string()]);
    assert_eq!(info.timescale, 1000);
    assert_eq!(info.duration, 2500);
    assert_eq!(info.duration_millis, 2500);
    assert_eq!(info.video_tracks, 1);
    assert_eq!(info.audio_tracks, 2);
    assert_eq!(info.subtitle_tracks, 1);
    assert_eq!(info.video_codecs, vec!["avc1".to_string()]);
    assert_eq!(info.audio_codecs, vec!["mp4a".to_string(), "ac-3".to_string()]);
}

#[test]
fn probe_mp4_colour_audio_and_subtitle_metadata() {
    let info = probe_mp4(&rich_mp4()).expect("probe ok");
    assert_eq!(info.video_tracks, 1);
    assert_eq!(info.audio_tracks, 1);
    assert_eq!(info.subtitle_tracks, 1);
    assert_eq!(info.video_codecs, vec!["hvc1".to_string()]);
    assert_eq!(info.subtitle_codecs, vec!["wvtt".to_string()]);
    assert_eq!(info.video_colour.len(), 1);
    let colour = &info.video_colour[0];
    assert_eq!(colour.colour_type, "nclx");
    assert_eq!(colour.primaries, Some(9));
    assert_eq!(colour.transfer, Some(16));
    assert_eq!(colour.matrix, Some(9));
    assert_eq!(colour.full_range, Some(true));
    assert!(colour.is_hdr());
    assert_eq!(colour_primaries_name(9), "BT.2020");
    assert_eq!(transfer_characteristics_name(16), "SMPTE ST 2084 (PQ)");
    assert_eq!(transfer_characteristics_name(18), "ARIB STD-B67 (HLG)");
    assert_eq!(matrix_coefficients_name(9), "BT.2020 non-constant luminance");
    assert_eq!(info.audio_track_info.len(), 1);
    let audio = &info.audio_track_info[0];
    assert_eq!(audio.codec, "mp4a");
    assert_eq!(audio.channels, Some(2));
    assert_eq!(audio.sample_rate, Some(48000));
    assert_eq!(info.audio_codecs, vec!["mp4a".to_string()]);
}

#[test]
fn probe_mp4_missing_metadata_boxes_stays_empty() {
    let info = probe_mp4(&sample_mp4()).expect("probe ok");
    // Track lists stay aligned with the track counts; missing boxes yield None/empty values.
    assert_eq!(info.video_colour.len(), 1);
    assert_eq!(info.video_colour[0].colour_type, "");
    assert_eq!(info.video_colour[0].primaries, None);
    assert_eq!(info.video_colour[0].transfer, None);
    assert_eq!(info.video_colour[0].matrix, None);
    assert_eq!(info.video_colour[0].full_range, None);
    assert!(!info.video_colour[0].is_hdr());
    assert_eq!(info.audio_track_info.len(), 2);
    assert_eq!(info.audio_track_info[0].codec, "mp4a");
    assert_eq!(info.audio_track_info[0].channels, None);
    assert_eq!(info.audio_track_info[0].sample_rate, None);
    assert_eq!(info.subtitle_codecs, vec!["tx3g".to_string()]);
}

#[test]
fn probe_rejects_bad_data() {
    assert!(probe_mp4(&[]).is_err());
    // box claims more bytes than available
    let mut bad = vec![0, 0, 0, 100];
    bad.extend_from_slice(b"ftyp");
    assert!(probe_mp4(&bad).is_err());
}
