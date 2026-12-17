use opensight_engine::avi::probe_avi;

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

fn sample_avi() -> Vec<u8> {
    let hdrl = list(b"hdrl", &[
        avih(1280, 720, 33367, 300, 2),
        list(b"strl", &strh(b"vids")),
        list(b"strl", &strh(b"auds")),
    ].concat());
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&hdrl);
    body.extend_from_slice(&chunk(b"idx1", &[0u8; 16]));
    chunk(b"RIFF", &body)
}

#[test]
fn avi_probe_main_header_and_streams() {
    let info = probe_avi(&sample_avi()).unwrap();
    assert_eq!((info.width, info.height), (1280, 720));
    assert_eq!(info.microseconds_per_frame, 33367);
    assert_eq!(info.total_frames, 300);
    assert_eq!(info.declared_streams, 2);
    assert_eq!(info.video_streams, 1);
    assert_eq!(info.audio_streams, 1);
    assert_eq!(info.text_streams, 0);
    assert_eq!(info.duration_millis, 300 * 33367 / 1000);
    assert!(probe_avi(b"RIFF....WAVE").is_err());
    assert!(probe_avi(b"not a riff file").is_err());
    // header-only AVI without streams is rejected
    let mut body = b"AVI ".to_vec();
    body.extend_from_slice(&chunk(b"junk", &[0u8; 4]));
    let bare = chunk(b"RIFF", &body);
    assert!(probe_avi(&bare).is_err());
}
