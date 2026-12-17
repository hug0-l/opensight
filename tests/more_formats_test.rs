use opensight_engine::{ebml, image};

fn sz(n: usize) -> Vec<u8> {
    assert!(n < 127, "test sizes are small");
    vec![0x80 | n as u8]
}
fn el(id: &[u8], body: &[u8]) -> Vec<u8> {
    let mut v = id.to_vec();
    v.extend(sz(body.len()));
    v.extend_from_slice(body);
    v
}

fn sample_mkv() -> Vec<u8> {
    let ebml_header = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"matroska"));
    let timecode_scale = el(&[0x2A, 0xD7, 0xB1], &[0x0F, 0x42, 0x40]); // 1_000_000 ns
    let duration = el(&[0x44, 0x89], &2000.0f64.to_be_bytes());
    let info = el(&[0x15, 0x49, 0xA9, 0x66], &[timecode_scale, duration].concat());
    let mut tracks_body = Vec::new();
    for t in [1u8, 2u8, 17u8] {
        tracks_body.extend(el(&[0xAE], &el(&[0x83], &[t])));
    }
    let tracks = el(&[0x16, 0x54, 0xAE, 0x6B], &tracks_body);
    let segment = el(&[0x18, 0x53, 0x80, 0x67], &[info, tracks].concat());
    [ebml_header, segment].concat()
}

#[test]
fn ebml_matroska_probe() {
    let info = ebml::probe_ebml(&sample_mkv()).unwrap();
    assert_eq!(info.doc_type, "matroska");
    assert_eq!(info.timecode_scale, 1_000_000);
    assert_eq!(info.duration_units, 2000.0);
    assert_eq!(info.duration_millis, 2000);
    assert_eq!(info.video_tracks, 1);
    assert_eq!(info.audio_tracks, 1);
    assert_eq!(info.subtitle_tracks, 1);
    assert_eq!(info.track_entries, 3);
    assert!(ebml::probe_ebml(b"not ebml at all").is_err());
    // non-matroska doctype rejected
    let other = el(&[0x1A, 0x45, 0xDF, 0xA3], &el(&[0x42, 0x82], b"other"));
    assert!(ebml::probe_ebml(&other).is_err());
}

#[test]
fn image_probes_png_gif_bmp_jpeg() {
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0, 0, 0, 13];
    png.extend_from_slice(b"IHDR");
    png.extend_from_slice(&1920u32.to_be_bytes());
    png.extend_from_slice(&1080u32.to_be_bytes());
    png.extend_from_slice(&[8, 6, 0, 0, 0]);
    let i = image::probe_image(&png).unwrap();
    assert_eq!((i.format, i.width, i.height), ("PNG", 1920, 1080));

    let mut gif = b"GIF89a".to_vec();
    gif.extend_from_slice(&640u16.to_le_bytes());
    gif.extend_from_slice(&360u16.to_le_bytes());
    gif.extend_from_slice(&[0u8; 8]);
    let i = image::probe_image(&gif).unwrap();
    assert_eq!((i.format, i.width, i.height), ("GIF", 640, 360));

    let mut bmp = vec![0u8; 30];
    bmp[0] = b'B'; bmp[1] = b'M';
    bmp[18..22].copy_from_slice(&320i32.to_le_bytes());
    bmp[22..26].copy_from_slice(&(-240i32).to_le_bytes());
    let i = image::probe_image(&bmp).unwrap();
    assert_eq!((i.format, i.width, i.height), ("BMP", 320, 240));

    // minimal JPEG: SOI, APP0 segment (len 16), SOF0 with 1080x1920
    let mut jpg = vec![0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10];
    jpg.extend_from_slice(&[0u8; 14]);
    jpg.extend_from_slice(&[0xFF, 0xC0, 0x00, 0x11, 0x08, 0x04, 0x38, 0x07, 0x80, 0x03]);
    jpg.extend_from_slice(&[0u8; 12]);
    let i = image::probe_image(&jpg).unwrap();
    assert_eq!((i.format, i.width, i.height), ("JPEG", 1920, 1080));

    assert!(image::probe_image(b"random bytes").is_err());
}
