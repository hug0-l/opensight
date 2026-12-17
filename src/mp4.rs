//! Minimal ISO-BMFF (MP4/MOV) prober, std-only.
//! Reads ftyp / moov(mvhd, trak/mdia/hdlr) to fill container + track counts.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Mp4Info {
    pub major_brand: String,
    pub compatible_brands: Vec<String>,
    pub timescale: u32,
    pub duration: u64,
    pub duration_millis: u64,
    pub video_tracks: usize,
    pub audio_tracks: usize,
    pub subtitle_tracks: usize,
    /// FourCC sample-entry codecs per track (e.g. avc1, hvc1, mp4a), in track order.
    pub video_codecs: Vec<String>,
    pub audio_codecs: Vec<String>,
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]))
}
fn be64(d: &[u8], o: usize) -> Option<u64> {
    d.get(o..o + 8).map(|b| u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]))
}
fn fourcc(d: &[u8]) -> String {
    String::from_utf8_lossy(d).into_owned()
}

/// Split a buffer into `(type, body)` boxes with bounds checks.
fn boxes(data: &[u8]) -> Result<Vec<(String, &[u8])>, String> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 8 <= data.len() {
        let size = be32(data, i).ok_or("truncated box size")? as u64;
        let typ = fourcc(&data[i + 4..i + 8]);
        let (hdr, total) = if size == 1 {
            let big = be64(data, i + 8).ok_or("truncated largesize")?;
            (16usize, big)
        } else if size == 0 {
            (8usize, (data.len() - i) as u64)
        } else {
            (8usize, size)
        };
        if total < hdr as u64 || i as u64 + total > data.len() as u64 {
            return Err(format!("invalid box size for {typ}"));
        }
        out.push((typ, &data[i + hdr..i + total as usize]));
        i += total as usize;
    }
    Ok(out)
}

fn sample_entry_codec(stbl: &[u8]) -> String {
    let Ok(boxes) = boxes(stbl) else { return String::new() };
    for (typ, body) in boxes {
        if typ == "stsd" && body.len() >= 16 {
            // version/flags (4) + entry_count (4) + sample entry: size (4) + format (4)
            return fourcc(&body[12..16]);
        }
    }
    String::new()
}

fn track_info(moov: &[u8]) -> Result<(usize, usize, usize, Vec<String>, Vec<String>), String> {
    let mut counts = [0usize; 3]; // video, audio, subtitle
    let mut video_codecs = Vec::new();
    let mut audio_codecs = Vec::new();
    for (typ, trak) in boxes(moov)? {
        if typ != "trak" {
            continue;
        }
        let mut handler = String::new();
        let mut codec = String::new();
        for (t2, mdia) in boxes(trak)? {
            if t2 != "mdia" {
                continue;
            }
            for (t3, mdia_body) in boxes(mdia)? {
                if t3 == "hdlr" && mdia_body.len() >= 12 {
                    handler = fourcc(&mdia_body[8..12]);
                } else if t3 == "minf" {
                    for (t4, minf_body) in boxes(mdia_body).unwrap_or_default() {
                        if t4 == "stbl" {
                            codec = sample_entry_codec(minf_body);
                        }
                    }
                }
            }
        }
        match handler.as_str() {
            "vide" => { counts[0] += 1; video_codecs.push(codec); }
            "soun" => { counts[1] += 1; audio_codecs.push(codec); }
            "subt" | "sbtl" | "text" | "clcp" => counts[2] += 1,
            _ => {}
        }
    }
    Ok((counts[0], counts[1], counts[2], video_codecs, audio_codecs))
}

/// Probe an ISO-BMFF byte buffer.
pub fn probe_mp4(data: &[u8]) -> Result<Mp4Info, String> {
    if data.len() < 8 {
        return Err("too small".into());
    }
    let top = boxes(data)?;
    let mut info = Mp4Info::default();
    let mut moov: Option<&[u8]> = None;
    for (typ, body) in &top {
        if typ == "ftyp" {
            if body.len() < 8 {
                return Err("bad ftyp".into());
            }
            info.major_brand = fourcc(&body[0..4]);
            let mut i = 8;
            while i + 4 <= body.len() {
                info.compatible_brands.push(fourcc(&body[i..i + 4]));
                i += 4;
            }
        } else if typ == "moov" {
            moov = Some(body);
        }
    }
    let Some(moov) = moov else { return Ok(info); };
    for (typ, body) in boxes(moov)? {
        if typ == "mvhd" {
            if body.len() < 4 {
                continue;
            }
            let version = body[0];
            if version == 1 {
                info.timescale = be32(body, 20).unwrap_or(0);
                info.duration = be64(body, 24).unwrap_or(0);
            } else {
                info.timescale = be32(body, 12).unwrap_or(0);
                info.duration = be32(body, 16).unwrap_or(0) as u64;
            }
            if info.timescale > 0 {
                info.duration_millis = info.duration.saturating_mul(1000) / info.timescale as u64;
            }
        }
    }
    let (v, a, s, vc, ac) = track_info(moov)?;
    info.video_tracks = v;
    info.audio_tracks = a;
    info.subtitle_tracks = s;
    info.video_codecs = vc;
    info.audio_codecs = ac;
    Ok(info)
}
