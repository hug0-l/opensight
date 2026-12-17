//! Minimal ISO-BMFF-free EBML/Matroska probe (std-only): DocType, timecode scale, duration, track types.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MkvInfo {
    pub doc_type: String,
    pub timecode_scale: u64,
    pub duration_units: f64,
    pub duration_millis: u64,
    pub video_tracks: usize,
    pub audio_tracks: usize,
    pub subtitle_tracks: usize,
    pub track_entries: usize,
}

fn read_id(d: &[u8], p: usize) -> Option<(u64, usize)> {
    let b = *d.get(p)?;
    if b == 0 { return None; }
    let len = b.leading_zeros() as usize + 1;
    if len > 4 || p + len > d.len() { return None; }
    let mut v = 0u64;
    for i in 0..len { v = (v << 8) | d[p + i] as u64; }
    Some((v, len))
}

fn read_size(d: &[u8], p: usize) -> Option<(u64, usize)> {
    let b = *d.get(p)?;
    if b == 0 { return None; }
    let len = b.leading_zeros() as usize + 1;
    if len > 8 || p + len > d.len() { return None; }
    let mask = (1u16 << (8 - len)) as u64 - 1;
    let mut v = (b as u64) & mask;
    for i in 1..len { v = (v << 8) | d[p + i] as u64; }
    Some((v, len))
}

fn children(body: &[u8]) -> Vec<(u64, &[u8])> {
    let mut out = Vec::new();
    let mut p = 0usize;
    while p < body.len() {
        let Some((id, il)) = read_id(body, p) else { break };
        let Some((size, sl)) = read_size(body, p + il) else { break };
        if size == u64::MAX { break; }
        let start = p + il + sl;
        let end = match start.checked_add(size as usize) { Some(e) if e <= body.len() => e, _ => break };
        out.push((id, &body[start..end]));
        p = end;
    }
    out
}

fn read_uint(body: &[u8]) -> u64 {
    let mut v = 0u64;
    for &b in body.iter().take(8) { v = (v << 8) | b as u64; }
    v
}

fn read_float(body: &[u8]) -> Option<f64> {
    match body.len() {
        4 => Some(f32::from_be_bytes([body[0], body[1], body[2], body[3]]) as f64),
        8 => Some(f64::from_be_bytes([body[0], body[1], body[2], body[3], body[4], body[5], body[6], body[7]])),
        _ => None,
    }
}

pub fn probe_ebml(data: &[u8]) -> Result<MkvInfo, String> {
    let mut info = MkvInfo { timecode_scale: 1_000_000, ..Default::default() };
    // EBML header 0x1A45DFA3
    let (id, il) = read_id(data, 0).ok_or("not EBML")?;
    if id != 0x1A45_DFA3 { return Err("not an EBML header".into()); }
    let (hsize, hsl) = read_size(data, il).ok_or("bad EBML header size")?;
    let hstart = il + hsl;
    let hend = hstart.checked_add(hsize as usize).filter(|&e| e <= data.len()).ok_or("truncated EBML header")?;
    let mut is_matroska = false;
    for (cid, cbody) in children(&data[hstart..hend]) {
        if cid == 0x4282 { // DocType
            info.doc_type = String::from_utf8_lossy(cbody).trim_end_matches('\0').to_string();
            if info.doc_type == "matroska" || info.doc_type == "webm" { is_matroska = true; }
        }
    }
    if !is_matroska { return Err("EBML DocType is not matroska/webm".into()); }
    // Segment 0x18538067
    let (sid, sil) = read_id(data, hend).ok_or("no segment")?;
    if sid != 0x1853_8067 { return Err("no Segment element".into()); }
    let (ssize, ssl) = read_size(data, hend + sil).ok_or("bad segment size")?;
    let sstart = hend + sil + ssl;
    let send = if ssize == u64::MAX { data.len() } else { sstart.checked_add(ssize as usize).filter(|&e| e <= data.len()).ok_or("truncated segment")? };
    for (cid, cbody) in children(&data[sstart..send]) {
        if cid == 0x1549_A966 { // Info
            for (iid, ibody) in children(cbody) {
                match iid {
                    0x2AD7_B1 => info.timecode_scale = read_uint(ibody).max(1), // TimecodeScale (ns)
                    0x4489 => info.duration_units = read_float(ibody).unwrap_or(0.0), // Duration (float)
                    _ => {}
                }
            }
        } else if cid == 0x1654_AE6B { // Tracks
            for (tid, tbody) in children(cbody) {
                if tid == 0xAE { // TrackEntry
                    info.track_entries += 1;
                    for (fid, fbody) in children(tbody) {
                        if fid == 0x83 { // TrackType
                            match read_uint(fbody) {
                                1 => info.video_tracks += 1,
                                2 => info.audio_tracks += 1,
                                17 => info.subtitle_tracks += 1,
                                _ => {}
                            }
                        }
                    }
                }
            }
        }
    }
    if info.duration_units > 0.0 && info.timecode_scale > 0 {
        info.duration_millis = (info.duration_units * info.timecode_scale as f64 / 1_000_000.0) as u64;
    }
    Ok(info)
}
