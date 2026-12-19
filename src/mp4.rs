//! Native ISO-BMFF (MP4/MOV) prober, std-only.
//!
//! Reads ftyp / moov(mvhd, trak/tkhd/mdia(mdhd, hdlr, elng)/minf/stbl), sample
//! entries (`stsd`) and sample-entry child boxes: `colr` (nclx/nclc colour),
//! `pasp` (pixel aspect ratio), `clap` (clean aperture), `btrt` (bitrate),
//! `fiel` (field order), codec configuration (`avcC` SPS, `hvcC`, `vpcC`,
//! `av1C`), plus `stts`/`stsz` timing and sample tables.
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
    /// Extended per-video-track metadata aligned with `video_codecs`.
    pub video_track_info: Vec<VideoTrackInfo>,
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
    /// `samplesize` field of the sample entry (offset 18).
    pub sample_size: Option<u16>,
    /// `mdhd` media timescale of the audio track.
    pub media_timescale: Option<u32>,
    /// `mdhd` packed ISO 639-2/T language code (3 chars, e.g. `eng`).
    pub language: Option<String>,
    /// `elng` extended language tag (e.g. `en-US`), when present.
    pub extended_language: Option<String>,
}

/// `btrt` box (buffer size / max bitrate / average bitrate, bits per second).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BitRateInfo {
    pub buffer_size_db: u32,
    pub max_bitrate: u32,
    pub avg_bitrate: u32,
}

/// `clap` clean aperture (rational values as stored in the box).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CleanAperture {
    pub width_n: u32,
    pub width_d: u32,
    pub height_n: u32,
    pub height_d: u32,
    pub horiz_off_n: i32,
    pub horiz_off_d: u32,
    pub vert_off_n: i32,
    pub vert_off_d: u32,
}

impl CleanAperture {
    /// Clean aperture width/height in pixels (rounded).
    pub fn size(&self) -> (i64, i64) {
        let w = if self.width_d > 0 { self.width_n as f64 / self.width_d as f64 } else { 0.0 };
        let h = if self.height_d > 0 { self.height_n as f64 / self.height_d as f64 } else { 0.0 };
        (w.round() as i64, h.round() as i64)
    }

    /// Clean aperture rectangle `[L, T, R, B]` inside a `sample_w` x `sample_h`
    /// sample (aperture centered on sample center plus the stored offsets).
    pub fn rect(&self, sample_w: i64, sample_h: i64) -> [i64; 4] {
        let (cw, ch) = self.size();
        let hx = if self.horiz_off_d > 0 { self.horiz_off_n as f64 / self.horiz_off_d as f64 } else { 0.0 };
        let vy = if self.vert_off_d > 0 { self.vert_off_n as f64 / self.vert_off_d as f64 } else { 0.0 };
        let left = ((sample_w - cw) as f64 / 2.0 + hx).floor() as i64;
        let top = ((sample_h - ch) as f64 / 2.0 + vy).floor() as i64;
        [left, top, left + cw, top + ch]
    }
}

/// Decoded codec configuration (from `avcC`/`hvcC`/`vpcC`/`av1C`).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CodecConfig {
    /// Child box the config came from (`avcC`, `hvcC`, `vpcC`, `av1C`).
    pub config_box: String,
    pub profile: Option<u8>,
    pub bit_depth_luma: Option<u8>,
    pub bit_depth_chroma: Option<u8>,
    /// 0 = monochrome, 1 = 4:2:0, 2 = 4:2:2, 3 = 4:4:4.
    pub chroma_format: Option<u8>,
    /// `video_full_range_flag` from the AVC SPS VUI (or vpcC full-range bit).
    pub video_full_range: Option<bool>,
    /// AVC SPS `frame_mbs_only_flag`.
    pub frame_mbs_only: Option<bool>,
    /// Frame rate from SPS VUI timing info (`time_scale / (2*num_units_in_tick)`).
    pub timing_fps: Option<(u32, u32)>,
}

impl CodecConfig {
    pub fn chroma_name(&self) -> Option<&'static str> {
        self.chroma_format.map(|c| match c {
            0 => "4:0:0 (monochrome)",
            1 => "4:2:0",
            2 => "4:2:2",
            3 => "4:4:4",
            _ => "unknown",
        })
    }
}

/// Extended per-video-track metadata.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct VideoTrackInfo {
    pub codec: String,
    /// `tkhd` display width/height (container-declared).
    pub tkhd_width: Option<u32>,
    pub tkhd_height: Option<u32>,
    /// `tkhd` duration (movie timescale ticks).
    pub tkhd_duration: Option<u64>,
    /// `mdhd` media timescale.
    pub media_timescale: Option<u32>,
    /// `mdhd` duration (media timescale ticks).
    pub media_duration: Option<u64>,
    /// `mdhd` language (3 chars).
    pub language: Option<String>,
    /// `elng` extended language tag.
    pub extended_language: Option<String>,
    /// VisualSampleEntry width/height.
    pub width: Option<u32>,
    pub height: Option<u32>,
    /// VisualSampleEntry `depth` field (offset 74).
    pub depth: Option<u16>,
    /// VisualSampleEntry Pascal compressor name (offset 42).
    pub compressor_name: Option<String>,
    /// `pasp` hSpacing:vSpacing.
    pub pixel_aspect: Option<(u32, u32)>,
    /// `clap` clean aperture.
    pub clean_aperture: Option<CleanAperture>,
    /// `btrt` bitrate box.
    pub bitrate: Option<BitRateInfo>,
    /// `fiel` (field_count, field_order).
    pub field: Option<(u16, u16)>,
    /// Decoded codec configuration.
    pub codec_config: Option<CodecConfig>,
    /// Sum of `stts` sample counts and total duration ticks.
    pub stts_samples: Option<u64>,
    pub stts_duration: Option<u64>,
    /// `stsz` sample count and total sample bytes.
    pub stsz_samples: Option<u64>,
    pub stsz_bytes: Option<u64>,
    /// Codec-level alpha capability from the sample-entry fourcc / depth.
    pub alpha_capable: bool,
}

impl VideoTrackInfo {
    /// Frame rate implied by the sample table: `(samples * timescale) / duration`.
    pub fn stts_fps(&self) -> Option<(u64, u64)> {
        let samples = self.stts_samples?;
        let duration = self.stts_duration?;
        let timescale = self.media_timescale? as u64;
        if samples == 0 || duration == 0 || timescale == 0 {
            return None;
        }
        let num = samples.saturating_mul(timescale);
        let g = gcd_u64(num, duration);
        Some((num / g, duration / g))
    }

    /// Average bitrate implied by `stsz` bytes and `mdhd` duration, in bit/s.
    pub fn sample_table_bitrate(&self) -> Option<u64> {
        let bytes = self.stsz_bytes?;
        let duration = self.media_duration?;
        let timescale = self.media_timescale? as u64;
        if bytes == 0 || duration == 0 || timescale == 0 {
            return None;
        }
        Some((bytes.saturating_mul(8).saturating_mul(timescale)) / duration)
    }

    /// Frame rate described as `(num, den)`.
    pub fn timing_fps(&self) -> Option<(u32, u32)> {
        self.codec_config.as_ref().and_then(|c| c.timing_fps)
    }
}

fn gcd_u64(mut a: u64, mut b: u64) -> u64 {
    while b != 0 {
        let t = a % b;
        a = b;
        b = t;
    }
    a.max(1)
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

fn parse_clean_aperture(body: &[u8]) -> Option<CleanAperture> {
    if body.len() < 32 {
        return None;
    }
    Some(CleanAperture {
        width_n: be32(body, 0)?,
        width_d: be32(body, 4)?,
        height_n: be32(body, 8)?,
        height_d: be32(body, 12)?,
        horiz_off_n: be32(body, 16)? as i32,
        horiz_off_d: be32(body, 20)?,
        vert_off_n: be32(body, 24)? as i32,
        vert_off_d: be32(body, 28)?,
    })
}

fn parse_btrt(body: &[u8]) -> Option<BitRateInfo> {
    if body.len() < 12 {
        return None;
    }
    Some(BitRateInfo {
        buffer_size_db: be32(body, 0)?,
        max_bitrate: be32(body, 4)?,
        avg_bitrate: be32(body, 8)?,
    })
}

fn parse_hvcc(body: &[u8]) -> Option<CodecConfig> {
    if body.len() < 19 {
        return None;
    }
    Some(CodecConfig {
        config_box: "hvcC".into(),
        profile: Some(body[1] & 0x1F),
        chroma_format: Some(body[16] & 0x03),
        bit_depth_luma: Some(8 + (body[17] & 0x07)),
        bit_depth_chroma: Some(8 + (body[18] & 0x07)),
        ..Default::default()
    })
}

fn parse_vpcc(body: &[u8]) -> Option<CodecConfig> {
    // FullBox: version/flags (4) then profile/level/bitdepth+chroma+range.
    if body.len() < 10 {
        return None;
    }
    let packed = body[6];
    Some(CodecConfig {
        config_box: "vpcC".into(),
        profile: Some(body[4]),
        bit_depth_luma: Some(packed >> 4),
        bit_depth_chroma: Some(packed >> 4),
        chroma_format: Some((packed >> 1) & 0x07),
        video_full_range: Some((packed & 0x01) != 0),
        ..Default::default()
    })
}

fn parse_av1c(body: &[u8]) -> Option<CodecConfig> {
    if body.len() < 4 {
        return None;
    }
    let profile = body[1] >> 5;
    let b2 = body[2];
    let high_bitdepth = (b2 & 0x40) != 0;
    let twelve_bit = (b2 & 0x20) != 0;
    let monochrome = (b2 & 0x10) != 0;
    let chroma_x = (b2 & 0x08) != 0;
    let chroma_y = (b2 & 0x04) != 0;
    let bit_depth = if profile == 2 && high_bitdepth {
        if twelve_bit { 12 } else { 10 }
    } else if high_bitdepth {
        10
    } else {
        8
    };
    let chroma = if monochrome {
        0
    } else if chroma_x && chroma_y {
        3
    } else if chroma_x {
        2
    } else {
        1
    };
    Some(CodecConfig {
        config_box: "av1C".into(),
        profile: Some(profile),
        bit_depth_luma: Some(bit_depth),
        bit_depth_chroma: Some(bit_depth),
        chroma_format: Some(chroma),
        ..Default::default()
    })
}

/// Remove H.264 emulation prevention bytes (`00 00 03` -> `00 00`).
fn rbsp_unescape(nal: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(nal.len());
    let mut zeros = 0usize;
    for &b in nal {
        if b == 0x03 && zeros >= 2 {
            zeros = 0;
            continue;
        }
        out.push(b);
        if b == 0 {
            zeros += 1;
        } else {
            zeros = 0;
        }
    }
    out
}

struct BitReader<'a> {
    data: &'a [u8],
    bit: usize,
}

impl<'a> BitReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, bit: 0 }
    }
    fn u(&mut self, n: u32) -> Option<u32> {
        if n > 32 {
            return None;
        }
        let mut v: u32 = 0;
        for _ in 0..n {
            let byte = *self.data.get(self.bit / 8)?;
            let bit = (byte >> (7 - (self.bit % 8))) & 1;
            v = (v << 1) | bit as u32;
            self.bit += 1;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0u32;
        while self.u(1)? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        if zeros == 0 {
            return Some(0);
        }
        let rest = self.u(zeros)?;
        Some(((1u64 << zeros) - 1 + rest as u64) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let ue = self.ue()? as i64;
        let k = (ue + 1) / 2;
        Some(if ue % 2 == 1 { k as i32 } else { -(k as i32) })
    }
}

/// Parse the first SPS inside an `avcC` decoder configuration record.
fn parse_avcc(body: &[u8]) -> Option<CodecConfig> {
    if body.len() < 8 {
        return None;
    }
    let profile = body[1];
    let num_sps = (body[5] & 0x1F) as usize;
    if num_sps == 0 {
        return Some(CodecConfig {
            config_box: "avcC".into(),
            profile: Some(profile),
            bit_depth_luma: Some(8),
            bit_depth_chroma: Some(8),
            chroma_format: Some(1),
            ..Default::default()
        });
    }
    let off = 6usize;
    let len = be16(body, off)? as usize;
    let nal = body.get(off + 2..off + 2 + len)?;
    let mut cfg = parse_h264_sps(nal)?;
    if cfg.profile.is_none() {
        cfg.profile = Some(profile);
    }
    Some(cfg)
}

fn parse_h264_sps(nal: &[u8]) -> Option<CodecConfig> {
    let rbsp = rbsp_unescape(nal);
    let mut r = BitReader::new(&rbsp);
    let _forbidden = r.u(1)?;
    let _nal_ref = r.u(2)?;
    if r.u(5)? != 7 {
        return None;
    }
    let profile_idc = r.u(8)? as u8;
    let _constraints = r.u(8)?;
    let _level_idc = r.u(8)?;
    let _sps_id = r.ue()?;
    let mut chroma = 1u8;
    let mut bd_luma = 8u8;
    let mut bd_chroma = 8u8;
    if matches!(profile_idc, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135 | 144) {
        let cf = r.ue()?;
        chroma = cf as u8;
        if cf == 3 {
            let _sep = r.u(1)?;
        }
        bd_luma = 8 + r.ue()? as u8;
        bd_chroma = 8 + r.ue()? as u8;
        let _bypass = r.u(1)?;
        if r.u(1)? == 1 {
            let n = if cf != 3 { 8 } else { 12 };
            for i in 0..n {
                if r.u(1)? == 1 {
                    let size = if i < 6 { 16 } else { 64 };
                    let mut last = 8i32;
                    let mut next = 8i32;
                    for _ in 0..size {
                        if next != 0 {
                            let delta = r.se()?;
                            next = (last + delta + 256) % 256;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    let _log2_max_frame_num = r.ue()?;
    let poc_type = r.ue()?;
    if poc_type == 0 {
        let _ = r.ue()?;
    } else if poc_type == 1 {
        let _ = r.u(1)?;
        let _ = r.se()?;
        let _ = r.se()?;
        let n = r.ue()?;
        for _ in 0..n.min(256) {
            let _ = r.se()?;
        }
    }
    let _max_ref = r.ue()?;
    let _gaps = r.u(1)?;
    let _w_mbs = r.ue()?;
    let _h_map = r.ue()?;
    let frame_mbs_only = r.u(1)? == 1;
    if !frame_mbs_only {
        let _mbaff = r.u(1)?;
    }
    let _direct8 = r.u(1)?;
    if r.u(1)? == 1 {
        for _ in 0..4 {
            let _ = r.ue()?;
        }
    }
    let mut cfg = CodecConfig {
        config_box: "avcC".into(),
        profile: Some(profile_idc),
        bit_depth_luma: Some(bd_luma),
        bit_depth_chroma: Some(bd_chroma),
        chroma_format: Some(chroma),
        frame_mbs_only: Some(frame_mbs_only),
        ..Default::default()
    };
    let vui = r.u(1).unwrap_or(0);
    if vui == 1 {
        if r.u(1).unwrap_or(0) == 1 {
            let idc = r.u(8).unwrap_or(0);
            if idc == 255 {
                let _ = r.u(16);
                let _ = r.u(16);
            }
        }
        if r.u(1).unwrap_or(0) == 1 {
            let _ = r.u(1);
        }
        if r.u(1).unwrap_or(0) == 1 {
            let _format = r.u(3);
            cfg.video_full_range = r.u(1).map(|v| v == 1);
            if r.u(1).unwrap_or(0) == 1 {
                let _ = r.u(8);
                let _ = r.u(8);
                let _ = r.u(8);
            }
        }
        if r.u(1).unwrap_or(0) == 1 {
            let _ = r.ue();
            let _ = r.ue();
        }
        if r.u(1).unwrap_or(0) == 1 {
            let num_units = r.u(32).unwrap_or(0);
            let time_scale = r.u(32).unwrap_or(0);
            if num_units > 0 && time_scale > 0 {
                cfg.timing_fps = Some((time_scale, num_units.saturating_mul(2)));
            }
        }
    }
    Some(cfg)
}

#[derive(Default)]
struct VisualExtras {
    colour: Option<ColourInfo>,
    pixel_aspect: Option<(u32, u32)>,
    clean_aperture: Option<CleanAperture>,
    field: Option<(u16, u16)>,
    bitrate: Option<BitRateInfo>,
    codec_config: Option<CodecConfig>,
    depth: Option<u16>,
    compressor_name: Option<String>,
}

fn parse_visual_extras(body: &[u8]) -> VisualExtras {
    let mut ex = VisualExtras::default();
    if body.len() >= 78 {
        let d = be16(body, 74).unwrap_or(0);
        if d != 0 {
            ex.depth = Some(d);
        }
        let nlen = (body[42] as usize).min(31);
        if nlen > 0 && 43 + nlen <= body.len() {
            let name = String::from_utf8_lossy(&body[43..43 + nlen]).trim().to_string();
            if !name.is_empty() {
                ex.compressor_name = Some(name);
            }
        }
    }
    let mut children: Option<Vec<(String, &[u8])>> = None;
    if body.len() > 78 {
        if let Ok(list) = boxes(&body[78..]) {
            children = Some(list);
        }
    }
    if children.is_none() {
        if let Ok(list) = boxes(body) {
            if list.iter().any(|(t, _)| matches!(t.as_str(), "colr" | "pasp" | "clap" | "btrt" | "fiel" | "avcC" | "hvcC" | "vpcC" | "av1C")) {
                children = Some(list);
            }
        }
    }
    if let Some(list) = children {
        for (typ, b) in list {
            match typ.as_str() {
                "colr" => {
                    if ex.colour.is_none() {
                        ex.colour = parse_colr(b);
                    }
                }
                "pasp" => {
                    if b.len() >= 8 {
                        if let (Some(h), Some(v)) = (be32(b, 0), be32(b, 4)) {
                            if h > 0 && v > 0 {
                                ex.pixel_aspect = Some((h, v));
                            }
                        }
                    }
                }
                "clap" => ex.clean_aperture = parse_clean_aperture(b),
                "btrt" => ex.bitrate = parse_btrt(b),
                "fiel" if b.len() >= 2 => ex.field = Some((b[0] as u16, b[1] as u16)),
                "avcC" => ex.codec_config = parse_avcc(b),
                "hvcC" => ex.codec_config = parse_hvcc(b),
                "vpcC" => ex.codec_config = parse_vpcc(b),
                "av1C" => ex.codec_config = parse_av1c(b),
                _ => {}
            }
        }
    }
    ex
}

fn decode_language(v: u16) -> Option<String> {
    if v == 0 || v == 0x7FFF {
        return None;
    }
    let c0 = ((v >> 10) & 0x1F) as u8;
    let c1 = ((v >> 5) & 0x1F) as u8;
    let c2 = (v & 0x1F) as u8;
    let ch = |c: u8| (c >= 1 && c <= 26).then(|| (c + 0x60) as char);
    Some(format!("{}{}{}", ch(c0)?, ch(c1)?, ch(c2)?))
}

/// Decode `mdhd` timescale, duration and language.
fn parse_mdhd(body: &[u8]) -> (Option<u32>, Option<u64>, Option<String>) {
    let Some(&version) = body.first() else {
        return (None, None, None);
    };
    if version == 1 {
        let timescale = be32(body, 20);
        let duration = be64(body, 24);
        let lang = be16(body, 32).and_then(decode_language);
        (timescale, duration, lang)
    } else {
        let timescale = be32(body, 12);
        let duration = be32(body, 16).map(|d| d as u64);
        let lang = be16(body, 20).and_then(decode_language);
        (timescale, duration, lang)
    }
}

/// Decode `elng` extended language tag (FullBox: version/flags + string).
fn parse_elng(body: &[u8]) -> Option<String> {
    let raw = body.get(4..)?;
    let end = raw.iter().position(|&b| b == 0).unwrap_or(raw.len());
    let s = String::from_utf8_lossy(&raw[..end]).trim().to_string();
    (!s.is_empty()).then_some(s)
}

/// Decode `tkhd` duration and width/height (16.16 fixed point, rounded).
fn parse_tkhd(body: &[u8]) -> (Option<u64>, Option<(u32, u32)>) {
    let Some(&version) = body.first() else {
        return (None, None);
    };
    let (dur_off, dim_off) = if version == 1 { (28usize, 88usize) } else { (20usize, 76usize) };
    let duration = if version == 1 { be64(body, dur_off) } else { be32(body, dur_off).map(|d| d as u64) };
    let dims = if body.len() >= dim_off + 8 {
        match (be32(body, dim_off), be32(body, dim_off + 4)) {
            (Some(w), Some(h)) => {
                let w = w.saturating_add(0x8000) >> 16;
                let h = h.saturating_add(0x8000) >> 16;
                (w > 0 && h > 0).then_some((w, h))
            }
            _ => None,
        }
    } else {
        None
    };
    (duration, dims)
}

/// Parse `stts` (decoding time to sample): returns (total samples, total duration ticks).
fn parse_stts(body: &[u8]) -> Option<(u64, u64)> {
    let count = be32(body, 4)? as usize;
    let mut samples = 0u64;
    let mut duration = 0u64;
    let mut off = 8usize;
    for _ in 0..count.min(1_000_000) {
        let sc = be32(body, off)? as u64;
        let sd = be32(body, off + 4)? as u64;
        samples = samples.saturating_add(sc);
        duration = duration.saturating_add(sc.saturating_mul(sd));
        off += 8;
    }
    Some((samples, duration))
}

/// Parse `stsz` (sample sizes): returns (sample_count, total_bytes).
fn parse_stsz(body: &[u8]) -> Option<(u64, u64)> {
    let sample_size = be32(body, 4)? as u64;
    let sample_count = be32(body, 8)? as u64;
    if sample_size > 0 {
        return Some((sample_count, sample_size.saturating_mul(sample_count)));
    }
    let available = (body.len().saturating_sub(12) / 4) as u64;
    let n = sample_count.min(available).min(5_000_000);
    let mut total = 0u64;
    for i in 0..n as usize {
        total = total.saturating_add(be32(body, 12 + i * 4)? as u64);
    }
    Some((sample_count, total))
}

/// Parse `stz2` (compact sample sizes): returns (sample_count, total_bytes).
fn parse_stz2(body: &[u8]) -> Option<(u64, u64)> {
    let field_size = *body.get(7)? as usize;
    let sample_count = be32(body, 8)? as u64;
    let mut total = 0u64;
    match field_size {
        4 => {
            for i in 0..sample_count as usize {
                let byte = *body.get(12 + i / 2)?;
                let v = if i % 2 == 0 { byte >> 4 } else { byte & 0x0F };
                total += v as u64;
            }
        }
        8 => {
            for i in 0..sample_count as usize {
                total += *body.get(12 + i)? as u64;
            }
        }
        16 => {
            for i in 0..sample_count as usize {
                total += be16(body, 12 + i * 2)? as u64;
            }
        }
        _ => return None,
    }
    Some((sample_count, total))
}

/// True when the sample-entry fourcc is known to carry an alpha channel.
pub fn codec_alpha_capable(codec: &str) -> bool {
    matches!(codec, "ap4h" | "ap4x" | "png " | "rle " | "qtrp" | "ARGB" | "RGBA")
}

fn parse_audio_entry(entry: &SampleEntry<'_>, mdhd_timescale: Option<u32>, language: Option<String>, extended_language: Option<String>) -> AudioTrackInfo {
    let b = entry.body;
    let mut out = AudioTrackInfo {
        codec: entry.format.clone(),
        channels: None,
        sample_rate: None,
        sample_size: None,
        media_timescale: mdhd_timescale,
        language,
        extended_language,
    };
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
        if let Some(bits) = be16(b, 18).filter(|&c| c > 0) {
            out.sample_size = Some(bits);
        }
        if let Some(fixed) = be32(b, 24) {
            let rate = fixed >> 16;
            if rate > 0 {
                out.sample_rate = Some(rate);
            }
        }
    } else if let Some(ch) = be16(b, 16).filter(|&c| c > 0) {
        out.channels = Some(ch);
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
    video_track_info: Vec<VideoTrackInfo>,
    display_width: Option<u32>,
    display_height: Option<u32>,
    video_width: Option<u32>,
    video_height: Option<u32>,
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
        let mut extras = VisualExtras::default();
        let mut visual_dims: Option<(u32, u32)> = None;
        let mut tkhd_dims: Option<(u32, u32)> = None;
        let mut tkhd_duration: Option<u64> = None;
        let mut mdhd_timescale: Option<u32> = None;
        let mut mdhd_duration: Option<u64> = None;
        let mut language: Option<String> = None;
        let mut extended_language: Option<String> = None;
        let mut stts: Option<(u64, u64)> = None;
        let mut stsz: Option<(u64, u64)> = None;
        for (t2, trak_body) in boxes(trak)? {
            if t2 == "tkhd" {
                let (dur, dims) = parse_tkhd(trak_body);
                tkhd_duration = dur;
                tkhd_dims = dims;
                continue;
            }
            if t2 != "mdia" {
                continue;
            }
            for (t3, mdia_body) in boxes(trak_body)? {
                if t3 == "hdlr" && mdia_body.len() >= 12 {
                    handler = fourcc(&mdia_body[8..12]);
                } else if t3 == "mdhd" {
                    let (ts, dur, lang) = parse_mdhd(mdia_body);
                    mdhd_timescale = ts;
                    mdhd_duration = dur;
                    language = lang;
                } else if t3 == "elng" {
                    extended_language = parse_elng(mdia_body);
                } else if t3 == "minf" {
                    for (t4, minf_body) in boxes(mdia_body).unwrap_or_default() {
                        if t4 != "stbl" {
                            continue;
                        }
                        for (t5, stbl_body) in boxes(minf_body).unwrap_or_default() {
                            match t5.as_str() {
                                "stsd" => {
                                    if let Some(entry) = first_sample_entry(stbl_body) {
                                        codec = entry.format.clone();
                                        if handler == "vide" {
                                            extras = parse_visual_extras(entry.body);
                                            visual_dims = match (be16(entry.body, 24), be16(entry.body, 26)) {
                                                (Some(w), Some(h)) if w > 0 && h > 0 => Some((w as u32, h as u32)),
                                                _ => None,
                                            };
                                        } else {
                                            sample_body = Some(entry.body.to_vec());
                                        }
                                    }
                                }
                                "stts" => stts = parse_stts(stbl_body),
                                "stsz" => stsz = parse_stsz(stbl_body),
                                "stz2" => stsz = parse_stz2(stbl_body),
                                _ => {}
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
                summary.video_codecs.push(codec.clone());
                summary.video_colour.push(extras.colour.clone().unwrap_or_default());
                let alpha_capable = codec_alpha_capable(&codec) || extras.depth == Some(32);
                summary.video_track_info.push(VideoTrackInfo {
                    codec: codec.clone(),
                    tkhd_width: tkhd_dims.map(|d| d.0),
                    tkhd_height: tkhd_dims.map(|d| d.1),
                    tkhd_duration,
                    media_timescale: mdhd_timescale,
                    media_duration: mdhd_duration,
                    language: language.clone(),
                    extended_language: extended_language.clone(),
                    width: visual_dims.map(|d| d.0),
                    height: visual_dims.map(|d| d.1),
                    depth: extras.depth,
                    compressor_name: extras.compressor_name.clone(),
                    pixel_aspect: extras.pixel_aspect,
                    clean_aperture: extras.clean_aperture.clone(),
                    bitrate: extras.bitrate.clone(),
                    field: extras.field,
                    codec_config: extras.codec_config.clone(),
                    stts_samples: stts.map(|s| s.0),
                    stts_duration: stts.map(|s| s.1),
                    stsz_samples: stsz.map(|s| s.0),
                    stsz_bytes: stsz.map(|s| s.1),
                    alpha_capable,
                });
            }
            "soun" => {
                summary.audio_tracks += 1;
                summary.audio_codecs.push(codec.clone());
                let info = match sample_body {
                    Some(body) => {
                        let entry = SampleEntry { format: codec, body: &body };
                        parse_audio_entry(&entry, mdhd_timescale, language.clone(), extended_language.clone())
                    }
                    None => AudioTrackInfo {
                        codec,
                        channels: None,
                        sample_rate: None,
                        sample_size: None,
                        media_timescale: mdhd_timescale,
                        language: language.clone(),
                        extended_language: extended_language.clone(),
                    },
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
    info.video_track_info = summary.video_track_info;
    info.display_width = summary.display_width;
    info.display_height = summary.display_height;
    info.video_width = summary.video_width;
    info.video_height = summary.video_height;
    Ok(info)
}
