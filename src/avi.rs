//! Minimal AVI (RIFF) prober: main header + stream types (vids/auds/txts), std-only.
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
}

fn le32(d: &[u8], o: usize) -> u32 {
    u32::from_le_bytes([d[o], d[o + 1], d[o + 2], d[o + 3]])
}

fn walk_chunks<'a>(body: &'a [u8], info: &mut AviInfo) {
    let mut i = 0usize;
    while i + 8 <= body.len() {
        let id = &body[i..i + 4];
        let size = le32(body, i + 4) as usize;
        let start = i + 8;
        let end = start.saturating_add(size).min(body.len());
        let chunk = &body[start..end];
        match id {
            b"avih" if chunk.len() >= 40 => {
                info.microseconds_per_frame = le32(chunk, 0);
                info.total_frames = le32(chunk, 16);
                info.declared_streams = le32(chunk, 24);
                info.width = le32(chunk, 32);
                info.height = le32(chunk, 36);
            }
            b"LIST" if chunk.len() >= 4 => {
                let list_type = &chunk[0..4];
                if list_type == b"hdrl" || list_type == b"strl" {
                    walk_chunks(&chunk[4..], info);
                }
            }
            b"strh" if chunk.len() >= 8 => match &chunk[0..4] {
                b"vids" => info.video_streams += 1,
                b"auds" => info.audio_streams += 1,
                b"txts" => info.text_streams += 1,
                _ => {}
            },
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
