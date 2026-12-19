//! Minimal AVI (RIFF) prober: main header, stream types (vids/auds/txts), video
//! codec fourcc and audio stream format (WAVEFORMATEX channels/rate/bits), std-only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AviInfo {
    pub width: u32,
    pub height: u32,
    pub microseconds_per_frame: u32,
    pub total_frames: u32,
    pub declared_streams: u32,
    pub video_streams: usize,
    pub audio_streams: usize,
    pub text_streams: usize,
    pub duration_millis: u64,
    /// First video stream codec fourcc (strh fccHandler, else strf biCompression).
    pub video_codec: String,
    /// Audio stream formats in audio-stream order (default when strf is missing).
    pub audio_track_info: Vec<AviAudioInfo>,
    /// First video stream header (`strh`) sample rate: `dwScale`, `dwRate`, `dwLength`.
    pub video_scale: u32,
    pub video_rate: u32,
    pub video_length: u32,
    /// Raw `strh.fccHandler` fourcc of the first video stream (non-blank only).
    pub video_handler: String,
    /// Raw `strf` BITMAPINFOHEADER `biCompression` fourcc of the first video stream
    /// (non-blank only).
    pub video_compression: String,
    /// `strf` BITMAPINFOHEADER `biWidth` / `|biHeight|` of the first video stream.
    pub essence_width: u32,
    pub essence_height: u32,
    /// `strf` BITMAPINFOHEADER `biBitCount` of the first video stream.
    pub essence_bit_count: u16,
}

/// WAVEFORMATEX fields from an AVI audio stream `strf` chunk plus the matching
/// stream header (`strh`) timing fields.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AviAudioInfo {
    pub format_tag: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    /// WAVEFORMATEX `nAvgBytesPerSec`.
    pub avg_bytes_per_sec: u32,
    /// WAVEFORMATEX `nBlockAlign`.
    pub block_align: u16,
    /// `strh` `dwScale`/`dwRate`/`dwLength`/`dwSampleSize` of this audio stream.
    pub strh_scale: u32,
    pub strh_rate: u32,
    pub strh_length: u32,
    pub strh_sample_size: u32,
}

fn le16(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn le32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

fn fourcc(d: &[u8]) -> String {
    let trimmed: Vec<u8> = d.iter().copied().take_while(|&b| b != 0).collect();
    if trimmed.is_empty() {
        String::new()
    } else {
        String::from_utf8_lossy(&trimmed).into_owned()
    }
}

fn is_blank(bytes: &[u8]) -> bool {
    bytes.iter().all(|&b| b == 0 || b == b' ')
}

fn parse_strf(kind: &[u8; 4], strf: &[u8], strh: &[u8]) -> Option<AviAudioInfo> {
    if kind != b"auds" || strf.len() < 16 {
        return None;
    }
    Some(AviAudioInfo {
        format_tag: le16(strf, 0).unwrap_or(0),
        channels: le16(strf, 2).unwrap_or(0),
        sample_rate: le32(strf, 4).unwrap_or(0),
        bits_per_sample: le16(strf, 14).unwrap_or(0),
        avg_bytes_per_sec: le32(strf, 8).unwrap_or(0),
        block_align: le16(strf, 12).unwrap_or(0),
        strh_scale: if strh.len() >= 36 { le32(strh, 20).unwrap_or(0) } else { 0 },
        strh_rate: if strh.len() >= 36 { le32(strh, 24).unwrap_or(0) } else { 0 },
        strh_length: if strh.len() >= 36 { le32(strh, 32).unwrap_or(0) } else { 0 },
        strh_sample_size: if strh.len() >= 48 { le32(strh, 44).unwrap_or(0) } else { 0 },
    })
}

/// Parse one `strl` LIST body: associate its `strh` stream header with its `strf`.
fn parse_strl(body: &[u8], info: &mut AviInfo) {
    let mut kind = [0u8; 4];
    let mut handler: Vec<u8> = Vec::new();
    let mut strf: &[u8] = &[];
    let mut strh_chunk: &[u8] = &[];
    let mut i = 0usize;
    while i + 8 <= body.len() {
        let id = &body[i..i + 4];
        let size = le32(body, i + 4).unwrap_or(0) as usize;
        let start = i + 8;
        let end = start.saturating_add(size).min(body.len());
        let chunk = &body[start..end];
        match id {
            b"strh" if chunk.len() >= 8 => {
                kind.copy_from_slice(&chunk[0..4]);
                handler = chunk[4..8].to_vec();
                strh_chunk = chunk;
            }
            b"strf" => strf = chunk,
            _ => {}
        }
        i = start.saturating_add(size + (size & 1));
    }
    match &kind {
        b"vids" => {
            let first = info.video_streams == 0;
            info.video_streams += 1;
            let handler_codec =
                if handler.len() == 4 && !is_blank(&handler) { fourcc(&handler) } else { String::new() };
            // BITMAPINFOHEADER: biCompression is a fourcc at offset 16 (0 = BI_RGB).
            let compression =
                if strf.len() >= 20 && !is_blank(&strf[16..20]) { fourcc(&strf[16..20]) } else { String::new() };
            let codec = if !handler_codec.is_empty() { handler_codec.clone() } else { compression.clone() };
            if info.video_codec.is_empty() && !codec.is_empty() {
                info.video_codec = codec;
            }
            if first {
                info.video_handler = handler_codec;
                info.video_compression = compression;
                if strh_chunk.len() >= 36 {
                    info.video_scale = le32(strh_chunk, 20).unwrap_or(0);
                    info.video_rate = le32(strh_chunk, 24).unwrap_or(0);
                    info.video_length = le32(strh_chunk, 32).unwrap_or(0);
                }
                if strf.len() >= 12 {
                    let w = le32(strf, 4).unwrap_or(0) as i32;
                    let h = le32(strf, 8).unwrap_or(0) as i32;
                    let (w, h) = (w.unsigned_abs(), h.unsigned_abs());
                    if w > 0 && h > 0 {
                        info.essence_width = w;
                        info.essence_height = h;
                    }
                }
                if strf.len() >= 16 {
                    info.essence_bit_count = le16(strf, 14).unwrap_or(0);
                }
            }
        }
        b"auds" => {
            info.audio_streams += 1;
            info.audio_track_info.push(parse_strf(b"auds", strf, strh_chunk).unwrap_or_default());
        }
        b"txts" => info.text_streams += 1,
        _ => {}
    }
}

fn walk_chunks<'a>(body: &'a [u8], info: &mut AviInfo) {
    let mut i = 0usize;
    while i + 8 <= body.len() {
        let id = &body[i..i + 4];
        let size = le32(body, i + 4).unwrap_or(0) as usize;
        let start = i + 8;
        let end = start.saturating_add(size).min(body.len());
        let chunk = &body[start..end];
        match id {
            b"avih" if chunk.len() >= 40 => {
                info.microseconds_per_frame = le32(chunk, 0).unwrap_or(0);
                info.total_frames = le32(chunk, 16).unwrap_or(0);
                info.declared_streams = le32(chunk, 24).unwrap_or(0);
                info.width = le32(chunk, 32).unwrap_or(0);
                info.height = le32(chunk, 36).unwrap_or(0);
            }
            b"LIST" if chunk.len() >= 4 => {
                let list_type = &chunk[0..4];
                if list_type == b"hdrl" {
                    walk_chunks(&chunk[4..], info);
                } else if list_type == b"strl" {
                    parse_strl(&chunk[4..], info);
                }
            }
            _ => {}
        }
        i = start.saturating_add(size + (size & 1));
    }
}

pub fn probe_avi(data: &[u8]) -> Result<AviInfo, String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"AVI " {
        return Err("not a RIFF/AVI file".into());
    }
    let mut info = AviInfo::default();
    walk_chunks(&data[12..], &mut info);
    if info.microseconds_per_frame > 0 && info.total_frames > 0 {
        info.duration_millis = info.total_frames as u64 * info.microseconds_per_frame as u64 / 1000;
    }
    if info.declared_streams == 0 && info.video_streams + info.audio_streams + info.text_streams == 0 {
        return Err("no AVI streams found".into());
    }
    Ok(info)
}
