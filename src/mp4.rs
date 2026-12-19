//! Minimal ISO-BMFF (MP4/MOV) prober, std-only.
//! Reads ftyp / moov(mvhd, trak/mdia/hdlr), sample entries (`stsd`) and per-track
//! `colr` boxes (nclx/nclc colour primaries, transfer, matrix, full-range flag).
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
    /// Subtitle sample-entry codecs (e.g. wvtt, stpp, sbtl, tx3g), in subtitle track order.
    pub subtitle_codecs: Vec<String>,
    /// Colour information per video track, aligned with `video_codecs` (default when no `colr`).
    pub video_colour: Vec<ColourInfo>,
    /// Audio sample-entry details per audio track, aligned with `audio_codecs`.
    pub audio_track_info: Vec<AudioTrackInfo>,
    /// Container-declared display size of the first video track (`tkhd` width/height,
    /// 16.16 fixed point rounded), when non-zero.
    pub display_width: Option<u32>,
    pub display_height: Option<u32>,
    /// Essence-declared size of the first video track's sample entry
    /// (VisualSampleEntry width/height), when non-zero.
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
}

/// Parsed `colr` box attached to a video track.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ColourInfo {
    /// Colour type fourcc (`nclx`, `nclc`, `prof`, `rICC`, ...); empty when no `colr` box exists.
    pub colour_type: String,
    pub primaries: Option<u16>,
    pub transfer: Option<u16>,
    pub matrix: Option<u16>,
    /// Present for `nclx` only (full_range_flag).
    pub full_range: Option<bool>,
}

impl ColourInfo {
    /// True when the transfer characteristics denote PQ (ST 2084) or HLG (ST 2100).
    pub fn is_hdr(&self) -> bool {
        matches!(self.transfer, Some(16) | Some(18))
    }
}

/// Parsed audio sample entry (`mp4a`, `alac`, `ac-3`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct AudioTrackInfo {
    pub codec: String,
    pub channels: Option<u16>,
    pub sample_rate: Option<u32>,
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    d.get(o..o + 2).map(|b| u16::from_be_bytes([b[0], b[1]]))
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

/// Readable name for an ISO/IEC 23091-2 (H.273) colour primaries code.
pub fn colour_primaries_name(code: u16) -> &'static str {
    match code {
        0 => "Reserved",
        1 => "BT.709",
        2 => "Unspecified",
        3 => "Reserved",
        4 => "BT.470 System M",
        5 => "BT.470 System B/G",
        6 => "SMPTE 170M",
        7 => "SMPTE 240M",
        8 => "Film",
        9 => "BT.2020",
        10 => "SMPTE ST 428-1",
        11 => "SMPTE RP 431-2 (DCI-P3)",
        12 => "SMPTE EG 432-1 (Display P3)",
        22 => "EBU Tech 3213",
        13..=21 => "Reserved",
        _ => "Unknown",
    }
}

/// Readable name for an ISO/IEC 23091-2 (H.273) transfer characteristics code.
pub fn transfer_characteristics_name(code: u16) -> &'static str {
    match code {
        0 => "Reserved",
        1 => "BT.709",
        2 => "Unspecified",
        3 => "Reserved",
        4 => "Gamma 2.2 (BT.470 M)",
        5 => "Gamma 2.8 (BT.470 B/G)",
        6 => "SMPTE 170M",
        7 => "SMPTE 240M",
        8 => "Linear",
        9 => "Log (100:1)",
        10 => "Log sqrt (100:1)",
        11 => "IEC 61966-2-4",
        12 => "BT.1361",
        13 => "sRGB / sYCC (IEC 61966-2-1)",
        14 => "BT.2020 (10-bit)",
        15 => "BT.2020 (12-bit)",
        16 => "SMPTE ST 2084 (PQ)",
        17 => "SMPTE ST 428-1",
        18 => "ARIB STD-B67 (HLG)",
        _ => "Unknown",
    }
}

/// Readable name for an ISO/IEC 23091-2 (H.273) matrix coefficients code.
pub fn matrix_coefficients_name(code: u16) -> &'static str {
    match code {
        0 => "RGB (Identity)",
        1 => "BT.709",
        2 => "Unspecified",
        3 => "Reserved",
        4 => "FCC",
        5 => "BT.470 System B/G",
        6 => "SMPTE 170M",
        7 => "SMPTE 240M",
        8 => "YCgCo",
        9 => "BT.2020 non-constant luminance",
        10 => "BT.2020 constant luminance",
        11 => "SMPTE ST 2085 (YCgCo-Re)",
        12 => "Chromaticity-derived non-constant luminance",
        13 => "Chromaticity-derived constant luminance",
        14 => "ICC",
        _ => "Unknown",
    }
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

/// First sample entry of an `stsd` box payload (version/flags, entry_count, entry boxes).
struct SampleEntry<'a> {
    format: String,
    body: &'a [u8],
}

fn first_sample_entry<'a>(stsd: &'a [u8]) -> Option<SampleEntry<'a>> {
    if stsd.len() < 16 {
        return None;
    }
    let entries = &stsd[8..];
    let size = be32(entries, 0)? as usize;
    let format = fourcc(&entries[4..8]);
    let end = if size >= 8 && size <= entries.len() { size } else { entries.len() };
    Some(SampleEntry { format, body: &entries[8..end] })
}

fn sample_entry<'a>(stbl: &'a [u8]) -> Option<SampleEntry<'a>> {
    let list = boxes(stbl).ok()?;
    for (typ, body) in list {
        if typ == "stsd" {
            if let Some(entry) = first_sample_entry(body) {
                return Some(entry);
            }
        }
    }
    None
}

fn parse_colr(body: &[u8]) -> Option<ColourInfo> {
    if body.len() < 4 {
        return None;
    }
    let colour_type = fourcc(&body[0..4]);
    let mut info = ColourInfo { colour_type, primaries: None, transfer: None, matrix: None, full_range: None };
    match info.colour_type.as_str() {
        "nclx" | "nclc" => {
            if body.len() >= 10 {
                info.primaries = be16(body, 4);
                info.transfer = be16(body, 6);
                info.matrix = be16(body, 8);
            }
            if info.colour_type == "nclx" && body.len() >= 11 {
                info.full_range = Some((body[10] & 0x80) != 0);
            }
        }
        _ => {}
    }
    Some(info)
}

/// Locate the first `colr` box inside a visual sample entry: after the 78-byte
/// VisualSampleEntry header normally, with a tolerant fallback over the whole body.
fn visual_colour(body: &[u8]) -> Option<ColourInfo> {
    if body.len() >= 78 {
        if let Ok(list) = boxes(&body[78..]) {
            for (typ, b) in list {
                if typ == "colr" {
                    if let Some(c) = parse_colr(b) {
                        return Some(c);
                    }
                }
            }
        }
    }
    if let Ok(list) = boxes(body) {
        for (typ, b) in list {
            if typ == "colr" {
                if let Some(c) = parse_colr(b) {
                    return Some(c);
                }
            }
        }
    }
    None
}

fn parse_audio_entry(entry: &SampleEntry<'_>) -> AudioTrackInfo {
    let b = entry.body;
    let mut out = AudioTrackInfo { codec: entry.format.clone(), channels: None, sample_rate: None };
    // ISO AudioSampleEntry: SampleEntry (8) + version/revision/vendor (8), then
    // channelcount (2) at 16, samplesize (2) at 18, samplerate 16.16 at 24.
    if b.len() >= 28 {
        let version = be16(b, 8).unwrap_or(0);
        if version == 2 && b.len() >= 44 {
            // QuickTime SoundDescriptionV2: f64 sample rate at 32, u32 channels at 40.
            if let Some(raw) = b.get(32..40) {
                let rate = f64::from_be_bytes([raw[0], raw[1], raw[2], raw[3], raw[4], raw[5], raw[6], raw[7]]);
                if rate.is_finite() && rate > 0.0 && rate <= u32::MAX as f64 {
                    out.sample_rate = Some(rate.round() as u32);
                }
            }
            if let Some(ch) = be32(b, 40).filter(|&c| c > 0 && c <= u16::MAX as u32) {
                out.channels = Some(ch as u16);
            }
            return out;
        }
        if let Some(ch) = be16(b, 16).filter(|&c| c > 0) {
            out.channels = Some(ch);
        }
        if let Some(fixed) = be32(b, 24) {
            let rate = fixed >> 16;
            if rate > 0 {
                out.sample_rate = Some(rate);
            }
        }
    } else {
        if let Some(ch) = be16(b, 16).filter(|&c| c > 0) {
            out.channels = Some(ch);
        }
    }
    out
}

#[derive(Default)]
struct TrackSummary {
    video_tracks: usize,
    audio_tracks: usize,
    subtitle_tracks: usize,
    video_codecs: Vec<String>,
    audio_codecs: Vec<String>,
    subtitle_codecs: Vec<String>,
    video_colour: Vec<ColourInfo>,
    audio_track_info: Vec<AudioTrackInfo>,
    display_width: Option<u32>,
    display_height: Option<u32>,
    video_width: Option<u32>,
    video_height: Option<u32>,
}

/// Read `tkhd` width/height (16.16 fixed point, rounded). Version 0 puts them at
/// body offset 76, version 1 at 88; zero dimensions yield `None`.
fn parse_tkhd_dims(body: &[u8]) -> Option<(u32, u32)> {
    let version = *body.first()?;
    let off = if version == 1 { 88 } else { 76 };
    if body.len() < off + 8 {
        return None;
    }
    let w = be32(body, off)?;
    let h = be32(body, off + 4)?;
    let w = w.saturating_add(0x8000) >> 16;
    let h = h.saturating_add(0x8000) >> 16;
    (w > 0 && h > 0).then_some((w, h))
}

fn track_info(moov: &[u8]) -> Result<TrackSummary, String> {
    let mut summary = TrackSummary::default();
    for (typ, trak) in boxes(moov)? {
        if typ != "trak" {
            continue;
        }
        let mut handler = String::new();
        let mut codec = String::new();
        let mut sample_body: Option<Vec<u8>> = None;
        let mut colour: Option<ColourInfo> = None;
        let mut tkhd_dims: Option<(u32, u32)> = None;
        let mut visual_dims: Option<(u32, u32)> = None;
        for (t2, trak_body) in boxes(trak)? {
            if t2 == "tkhd" {
                tkhd_dims = parse_tkhd_dims(trak_body);
                continue;
            }
            if t2 != "mdia" {
                continue;
            }
            for (t3, mdia_body) in boxes(trak_body)? {
                if t3 == "hdlr" && mdia_body.len() >= 12 {
                    handler = fourcc(&mdia_body[8..12]);
                } else if t3 == "minf" {
                    for (t4, minf_body) in boxes(mdia_body).unwrap_or_default() {
                        if t4 == "stbl" {
                            if let Some(entry) = sample_entry(minf_body) {
                                codec = entry.format.clone();
                                if handler == "vide" {
                                    colour = visual_colour(entry.body);
                                    visual_dims = match (be16(entry.body, 24), be16(entry.body, 26)) {
                                        (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as u32, h as u32)),
                                        _ => None,
                                    };
                                } else {
                                    sample_body = Some(entry.body.to_vec());
                                }
                            }
                        }
                    }
                }
            }
        }
        match handler.as_str() {
            "vide" => {
                summary.video_tracks += 1;
                if summary.video_tracks == 1 {
                    if let Some((w, h)) = tkhd_dims {
                        summary.display_width = Some(w);
                        summary.display_height = Some(h);
                    }
                    if let Some((w, h)) = visual_dims {
                        summary.video_width = Some(w);
                        summary.video_height = Some(h);
                    }
                }
                summary.video_codecs.push(codec);
                summary.video_colour.push(colour.unwrap_or_default());
            }
            "soun" => {
                summary.audio_tracks += 1;
                summary.audio_codecs.push(codec.clone());
                let info = match sample_body {
                    Some(body) => {
                        let entry = SampleEntry { format: codec, body: &body };
                        parse_audio_entry(&entry)
                    }
                    None => AudioTrackInfo { codec, channels: None, sample_rate: None },
                };
                summary.audio_track_info.push(info);
            }
            "subt" | "sbtl" | "text" | "clcp" => {
                summary.subtitle_tracks += 1;
                summary.subtitle_codecs.push(codec);
            }
            _ => {}
        }
    }
    Ok(summary)
}

/// Probe an ISO-BMFF byte buffer.
pub fn probe_mp4(data: &[u8]) -> Result<Mp4Info, String> {
    if data.len() < 8 {
        return Err("too small".into());
    }
    let top = boxes(data)?;
    let mut info = Mp4Info::default();
    let mut moov: Option<&[u8]> = None;
    let mut saw_ftyp = false;
    for (typ, body) in &top {
        if typ == "ftyp" {
            saw_ftyp = true;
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
    let Some(moov) = moov else {
        if saw_ftyp {
            return Ok(info);
        }
        return Err("not ISO-BMFF (no ftyp or moov box)".into());
    };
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
    let summary = track_info(moov)?;
    info.video_tracks = summary.video_tracks;
    info.audio_tracks = summary.audio_tracks;
    info.subtitle_tracks = summary.subtitle_tracks;
    info.video_codecs = summary.video_codecs;
    info.audio_codecs = summary.audio_codecs;
    info.subtitle_codecs = summary.subtitle_codecs;
    info.video_colour = summary.video_colour;
    info.audio_track_info = summary.audio_track_info;
    info.display_width = summary.display_width;
    info.display_height = summary.display_height;
    info.video_width = summary.video_width;
    info.video_height = summary.video_height;
    Ok(info)
}
