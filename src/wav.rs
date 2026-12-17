//! WAV (RIFF/WAVE) prober, std-only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct WavInfo {
    pub format_tag: u16,
    pub channels: u16,
    pub sample_rate: u32,
    pub bits_per_sample: u16,
    pub data_bytes: u32,
    pub duration_millis: u64,
}

pub fn probe_wav(data: &[u8]) -> Result<WavInfo, String> {
    if data.len() < 12 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err("not a RIFF/WAVE file".into());
    }
    let mut info = WavInfo::default();
    let mut i = 12usize;
    let mut have_fmt = false;
    while i + 8 <= data.len() {
        let id = &data[i..i + 4];
        let size = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
        let body_start = i + 8;
        let body_end = body_start.saturating_add(size).min(data.len());
        if id == b"fmt " && body_end - body_start >= 16 {
            let b = &data[body_start..body_end];
            info.format_tag = u16::from_le_bytes([b[0], b[1]]);
            info.channels = u16::from_le_bytes([b[2], b[3]]);
            info.sample_rate = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
            info.bits_per_sample = u16::from_le_bytes([b[14], b[15]]);
            have_fmt = true;
        } else if id == b"data" {
            info.data_bytes = size as u32;
        }
        i = body_start.saturating_add(size + (size & 1));
    }
    if !have_fmt {
        return Err("missing fmt chunk".into());
    }
    let bytes_per_frame = info.channels as u64 * (info.bits_per_sample as u64 / 8);
    if info.sample_rate > 0 && bytes_per_frame > 0 {
        let frames = info.data_bytes as u64 / bytes_per_frame;
        info.duration_millis = frames * 1000 / info.sample_rate as u64;
    }
    Ok(info)
}
