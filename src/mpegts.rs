//! Minimal MPEG-TS prober (std-only): sync validation + PAT/PMT stream-type census.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TsInfo {
    pub packets: usize,
    pub programs: usize,
    pub video_streams: usize,
    pub audio_streams: usize,
}

fn parse_pat(payload: &[u8]) -> Option<u16> {
    // pointer_field then section: table_id(1) ... section_length(2)
    if payload.is_empty() { return None; }
    let p = payload[0] as usize + 1;
    let sec = payload.get(p..)?;
    if sec.len() < 12 || sec[0] != 0x00 { return None; }
    let section_len = (((sec[1] & 0x0F) as usize) << 8) | sec[2] as usize;
    // 8 bytes of section header + 4 CRC; program entries 4 bytes each
    let end = (3 + section_len).min(sec.len());
    let mut i = 8;
    while i + 4 <= end.saturating_sub(4) {
        let program = u16::from_be_bytes([sec[i], sec[i + 1]]);
        if program != 0 {
            let pid = (((sec[i + 2] & 0x1F) as u16) << 8) | sec[i + 3] as u16;
            return Some(pid);
        }
        i += 4;
    }
    None
}

fn parse_pmt(payload: &[u8]) -> Option<(usize, usize)> {
    if payload.is_empty() { return None; }
    let p = payload[0] as usize + 1;
    let sec = payload.get(p..)?;
    if sec.len() < 16 || sec[0] != 0x02 { return None; }
    let section_len = (((sec[1] & 0x0F) as usize) << 8) | sec[2] as usize;
    let end = (3 + section_len).min(sec.len());
    let program_info_len = (((sec[10] & 0x0F) as usize) << 8) | sec[11] as usize;
    let mut i = 12 + program_info_len;
    let (mut v, mut a) = (0usize, 0usize);
    while i + 5 <= end.saturating_sub(4) {
        let stream_type = sec[i];
        let es_info_len = (((sec[i + 3] & 0x0F) as usize) << 8) | sec[i + 4] as usize;
        match stream_type {
            0x01 | 0x02 | 0x10 | 0x1B | 0x24 | 0xEA => v += 1, // MPEG-1/2 video, MPEG-4, H.264, HEVC, VC-1
            0x03 | 0x04 | 0x0F | 0x11 | 0x81 | 0x87 => a += 1, // MPEG audio, AAC ADTS, LATM, AAC, AC-3, E-AC-3
            _ => {}
        }
        i += 5 + es_info_len;
    }
    Some((v, a))
}

pub fn probe_ts(data: &[u8]) -> Result<TsInfo, String> {
    if data.len() < 188 * 4 {
        return Err("too small for transport stream".into());
    }
    let packets = data.len() / 188;
    let mut checked = 0usize;
    for i in 0..packets.min(16) {
        if data[i * 188] != 0x47 {
            return Err("no MPEG-TS sync byte (0x47) at 188-byte spacing".into());
        }
        checked += 1;
    }
    if checked < 4 {
        return Err("insufficient transport packets".into());
    }
    let mut info = TsInfo { packets, programs: 0, video_streams: 0, audio_streams: 0 };
    let mut pmt_pids: Vec<u16> = Vec::new();
    for i in 0..packets {
        let pkt = &data[i * 188..(i + 1) * 188];
        if pkt[0] != 0x47 { continue; }
        let pid = (((pkt[1] & 0x1F) as u16) << 8) | pkt[2] as u16;
        let pusi = (pkt[1] & 0x40) != 0;
        let afc = (pkt[3] >> 4) & 0x03;
        if !pusi || afc == 0 || afc == 2 { continue; }
        let mut off = 4usize;
        if afc == 3 { off += 1 + pkt[4] as usize; }
        if off >= 188 { continue; }
        let payload = &pkt[off..];
        if pid == 0 {
            if let Some(pid) = parse_pat(payload) { pmt_pids.push(pid); info.programs += 1; }
        } else if pmt_pids.contains(&pid) {
            if let Some((v, a)) = parse_pmt(payload) { info.video_streams += v; info.audio_streams += a; }
        }
    }
    Ok(info)
}
