use opensight_engine::probe_mp4;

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

fn sample_mp4() -> Vec<u8> {
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes()); // timescale
    mvhd[16..20].copy_from_slice(&2500u32.to_be_bytes()); // duration
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(trak("vide"));
    moov_body.extend(trak("soun"));
    moov_body.extend(trak("soun"));
    moov_body.extend(trak("text"));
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
}

#[test]
fn probe_rejects_bad_data() {
    assert!(probe_mp4(&[]).is_err());
    // box claims more bytes than available
    let mut bad = vec![0, 0, 0, 100];
    bad.extend_from_slice(b"ftyp");
    assert!(probe_mp4(&bad).is_err());
}
