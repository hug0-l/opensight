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

pub(crate) fn chunk_span(data: &[u8], wanted: &[u8; 4]) -> Option<(usize, usize)> {
    let mut i = 12usize;
    while i + 8 <= data.len() {
        let id = &data[i..i + 4];
        let size = u32::from_le_bytes([data[i + 4], data[i + 5], data[i + 6], data[i + 7]]) as usize;
        let start = i + 8;
        let end = start.saturating_add(size).min(data.len());
        if id == wanted {
            return Some((start, end));
        }
        i = start.saturating_add(size + (size & 1));
    }
    None
}

/// Trim a PCM WAV to `[start_ms, end_ms)` (end 0 or beyond EOF = end of file).
/// Rebuilds a canonical RIFF/WAVE file: original fmt chunk + sliced data chunk.
pub fn trim_wav(data: &[u8], start_ms: u64, end_ms: u64) -> Result<Vec<u8>, String> {
    let info = probe_wav(data)?;
    let block_align = info.channels as u64 * (info.bits_per_sample as u64 / 8);
    if block_align == 0 || info.sample_rate == 0 {
        return Err("unsupported wav format".into());
    }
    let (fmt_start, fmt_end) = chunk_span(data, b"fmt ").ok_or("missing fmt chunk")?;
    let (data_start, data_end) = chunk_span(data, b"data").ok_or("missing data chunk")?;
    let total_frames = ((data_end - data_start) as u64) / block_align;
    let start_frame = (start_ms * info.sample_rate as u64 / 1000).min(total_frames);
    let end_frame = if end_ms == 0 { total_frames } else { (end_ms * info.sample_rate as u64 / 1000).min(total_frames) };
    if end_frame <= start_frame {
        return Err("empty trim range".into());
    }
    let cut_start = data_start + (start_frame * block_align) as usize;
    let cut_end = data_start + (end_frame * block_align) as usize;
    let payload = &data[cut_start..cut_end];
    let fmt = &data[fmt_start..fmt_end];
    let data_len = payload.len() as u32;
    let fmt_len = fmt.len() as u32;
    let riff_len = 4 + (8 + fmt_len) + (8 + data_len) + (if fmt_len & 1 == 1 { 1 } else { 0 }) + (data_len & 1);
    let mut out = Vec::with_capacity(riff_len as usize + 8);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_len.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&fmt_len.to_le_bytes());
    out.extend_from_slice(fmt);
    if fmt_len & 1 == 1 { out.push(0); }
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    out.extend_from_slice(payload);
    if data_len & 1 == 1 { out.push(0); }
    Ok(out)
}
