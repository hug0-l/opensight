//! Native GXF (General eXchange Format) probe.
//!
//! Ported from the documented GXF packet layout: every packet starts with a
//! 16-byte leader `00 00 00 00 01 <type> <u32be total_len> 00 00 00 00 E1 E2`.
//! The MAP packet (type `0xBC`) carries version bytes `E0 FF`, a material
//! description tag block and a track-description list; media packets (`0xBF`)
//! follow (index `0xFC`, UMF `0xFD`, EOS `0xFB`).

const PKT_MAP: u8 = 0xBC;
const PKT_MEDIA: u8 = 0xBF;
const PKT_EOS: u8 = 0xFB;
const PKT_FLT: u8 = 0xFC;
const PKT_UMF: u8 = 0xFD;

const MAT_NAME: u8 = 0x40;
const MAT_FIRST_FIELD: u8 = 0x41;
const MAT_LAST_FIELD: u8 = 0x42;
const MAT_SIZE: u8 = 0x45;

const TRACK_NAME: u8 = 0x4C;
const TRACK_FPS: u8 = 0x50;
const TRACK_LINES: u8 = 0x51;
const TRACK_FPF: u8 = 0x52;

const FPS_TABLE: [(u32, u32); 9] = [
    (60, 1),
    (60_000, 1001),
    (50, 1),
    (30, 1),
    (30_000, 1001),
    (25, 1),
    (24, 1),
    (24_000, 1001),
    (0, 0),
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GxfTrack {
    pub track_type: u8,
    pub track_id: u8,
    pub media: &'static str,
    pub fps_num: u32,
    pub fps_den: u32,
    pub fields_per_frame: u32,
    pub lines: u32,
    pub name: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct GxfInfo {
    pub version_major: u8,
    pub version_minor: u8,
    pub material_name: String,
    pub first_field: Option<u32>,
    pub last_field: Option<u32>,
    pub material_size: Option<u32>,
    pub fps_num: u32,
    pub fps_den: u32,
    pub video_tracks: usize,
    pub audio_tracks: usize,
    pub data_tracks: usize,
    pub tracks: Vec<GxfTrack>,
    pub map_packets: usize,
    pub media_packets: usize,
    pub other_packets: usize,
    pub has_eos: bool,
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}

fn be32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*d.get(o)?, *d.get(o + 1)?, *d.get(o + 2)?, *d.get(o + 3)?]))
}

fn packet_header(d: &[u8], pos: usize) -> Option<(u8, usize)> {
    let h = d.get(pos..pos + 16)?;
    if h[0..4] != [0, 0, 0, 0] || h[4] != 1 {
        return None;
    }
    let packet_type = h[5];
    let total = be32(h, 6)? as usize;
    if total < 16 || total >> 24 != 0 || be32(h, 10)? != 0 || h[14] != 0xE1 || h[15] != 0xE2 {
        return None;
    }
    Some((packet_type, total))
}

fn media_kind(track_type: u8) -> &'static str {
    match track_type {
        3 | 4 | 11 | 12 | 13 | 14 | 15 | 16 | 20 | 22 | 23 | 25 | 26 | 29 | 30 => "video",
        9 | 10 | 17 => "audio",
        7 | 8 | 24 => "data",
        _ => "unknown",
    }
}

/// Parse the material tag block (tag u8, len u8, value) updating `info`.
fn parse_material_tags(section: &[u8], info: &mut GxfInfo) {
    let mut p = 0usize;
    while p + 2 <= section.len() {
        let tag = section[p];
        let tlen = section[p + 1] as usize;
        p += 2;
        if p + tlen > section.len() {
            return;
        }
        let val = &section[p..p + tlen];
        match tag {
            MAT_NAME => info.material_name = String::from_utf8_lossy(val).trim_end_matches('\0').to_string(),
            MAT_FIRST_FIELD if tlen == 4 => info.first_field = be32(val, 0),
            MAT_LAST_FIELD if tlen == 4 => info.last_field = be32(val, 0),
            MAT_SIZE if tlen == 4 => info.material_size = be32(val, 0),
            _ => {}
        }
        p += tlen;
    }
}

fn parse_track_tags(section: &[u8], track: &mut GxfTrack) {
    let mut p = 0usize;
    while p + 2 <= section.len() {
        let tag = section[p];
        let tlen = section[p + 1] as usize;
        p += 2;
        if p + tlen > section.len() {
            return;
        }
        let val = &section[p..p + tlen];
        match tag {
            TRACK_NAME => track.name = String::from_utf8_lossy(val).trim_end_matches('\0').to_string(),
            TRACK_FPS if tlen == 4 => {
                if let Some(v) = be32(val, 0) {
                    let idx = if (1..=9).contains(&v) { v as usize - 1 } else { 8 };
                    track.fps_num = FPS_TABLE[idx].0;
                    track.fps_den = FPS_TABLE[idx].1;
                }
            }
            TRACK_FPF if tlen == 4 => {
                if let Some(v) = be32(val, 0) {
                    track.fields_per_frame = v;
                }
            }
            TRACK_LINES if tlen == 4 => {
                if let Some(v) = be32(val, 0) {
                    track.lines = v;
                }
            }
            _ => {}
        }
        p += tlen;
    }
}

/// Probe a GXF stream buffer.
pub fn probe_gxf(data: &[u8]) -> Result<GxfInfo, String> {
    let (first_type, first_len) = packet_header(data, 0).ok_or("not a GXF packet leader")?;
    if first_type != PKT_MAP {
        return Err("GXF does not start with a MAP packet".into());
    }
    if first_len > data.len() {
        return Err("GXF MAP packet truncated".into());
    }
    let payload = &data[16..first_len];
    if payload.len() < 4 {
        return Err("GXF MAP payload too short".into());
    }
    if payload[0] != 0xE0 || payload[1] != 0xFF {
        return Err("unknown GXF map version or preamble".into());
    }
    let mut info = GxfInfo {
        version_major: 0xE0,
        version_minor: 0xFF,
        ..Default::default()
    };
    let material_len = be16(payload, 2).ok_or("short GXF material length")? as usize;
    let mat_start = 4usize;
    let mat_end = mat_start + material_len;
    if mat_end > payload.len() {
        return Err("GXF material section exceeds MAP packet".into());
    }
    parse_material_tags(&payload[mat_start..mat_end], &mut info);

    let tracks_len = be16(payload, mat_end).ok_or("short GXF track section length")? as usize;
    let tracks_start = mat_end + 2;
    let tracks_end = tracks_start + tracks_len;
    if tracks_end > payload.len() {
        return Err("GXF track description exceeds MAP packet".into());
    }
    let mut p = tracks_start;
    while p + 4 <= tracks_end {
        let raw_type = payload[p];
        let raw_id = payload[p + 1];
        let track_len = be16(payload, p + 2).unwrap_or(0) as usize;
        p += 4;
        if p + track_len > tracks_end {
            return Err("GXF track entry truncated".into());
        }
        if raw_type & 0x80 == 0 || raw_id & 0xC0 != 0xC0 {
            // Invalid track entry: skip it like the reference parser.
            p += track_len;
            continue;
        }
        let track_type = raw_type & 0x7F;
        let track_id = raw_id & 0x3F;
        let mut track = GxfTrack {
            track_type,
            track_id,
            media: media_kind(track_type),
            ..Default::default()
        };
        parse_track_tags(&payload[p..p + track_len], &mut track);
        if (info.fps_num == 0 || info.fps_den == 0) && track.fps_num != 0 && track.fps_den != 0 {
            info.fps_num = track.fps_num;
            info.fps_den = track.fps_den;
        }
        match track.media {
            "video" => info.video_tracks += 1,
            "audio" => info.audio_tracks += 1,
            "data" => info.data_tracks += 1,
            _ => {}
        }
        info.tracks.push(track);
        p += track_len;
    }

    // Walk subsequent packets (FLT index, UMF, media, EOS).
    let mut pos = first_len;
    info.map_packets = 1;
    let mut guard = 0usize;
    while pos + 16 <= data.len() && guard < 1_000_000 {
        guard += 1;
        let Some((ptype, total)) = packet_header(data, pos) else { break };
        if pos + total > data.len() {
            break;
        }
        match ptype {
            PKT_MAP => info.map_packets += 1,
            PKT_MEDIA => info.media_packets += 1,
            PKT_FLT | PKT_UMF => info.other_packets += 1,
            PKT_EOS => {
                info.has_eos = true;
                break;
            }
            _ => info.other_packets += 1,
        }
        pos += total;
    }
    if info.fps_num == 0 || info.fps_den == 0 {
        // Documented fallback for audio-only or FPS-less files (60000/1001 fields).
        info.fps_num = 60_000;
        info.fps_den = 1001;
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn packet(ptype: u8, payload: &[u8]) -> Vec<u8> {
        let total = 16 + payload.len();
        let mut p = vec![0, 0, 0, 0, 1, ptype];
        p.extend_from_slice(&(total as u32).to_be_bytes());
        p.extend_from_slice(&[0, 0, 0, 0, 0xE1, 0xE2]);
        p.extend_from_slice(payload);
        p
    }

    #[test]
    fn parses_map_tracks_and_packets() {
        // MAP payload: version E0 FF, material section, track section.
        let mut mat = Vec::new();
        mat.push(MAT_NAME);
        mat.push(4);
        mat.extend_from_slice(b"clip");
        mat.push(MAT_FIRST_FIELD);
        mat.push(4);
        mat.extend_from_slice(&0u32.to_be_bytes());
        mat.push(MAT_LAST_FIELD);
        mat.push(4);
        mat.extend_from_slice(&50u32.to_be_bytes());

        let mut track_v = Vec::new();
        track_v.push(TRACK_FPS);
        track_v.push(4);
        track_v.extend_from_slice(&6u32.to_be_bytes()); // 25 fps
        track_v.push(TRACK_LINES);
        track_v.push(4);
        track_v.extend_from_slice(&1080u32.to_be_bytes());

        let mut tracks = Vec::new();
        tracks.extend_from_slice(&[0x80 | 20, 0xC0 | 1]);
        tracks.extend_from_slice(&(track_v.len() as u16).to_be_bytes());
        tracks.extend_from_slice(&track_v);
        let track_a = vec![0x80 | 9, 0xC0 | 2, 0, 0];
        tracks.extend_from_slice(&track_a);

        let mut map_payload = vec![0xE0, 0xFF];
        map_payload.extend_from_slice(&(mat.len() as u16).to_be_bytes());
        map_payload.extend_from_slice(&mat);
        map_payload.extend_from_slice(&(tracks.len() as u16).to_be_bytes());
        map_payload.extend_from_slice(&tracks);

        let mut stream = packet(PKT_MAP, &map_payload);
        stream.extend_from_slice(&packet(PKT_FLT, &[0; 8]));
        stream.extend_from_slice(&packet(PKT_MEDIA, &[20, 1, 0, 0, 0, 0]));
        stream.extend_from_slice(&packet(PKT_MEDIA, &[9, 2, 0, 0, 0, 0]));
        stream.extend_from_slice(&packet(PKT_EOS, &[]));

        let info = probe_gxf(&stream).unwrap();
        assert_eq!(info.material_name, "clip");
        assert_eq!(info.first_field, Some(0));
        assert_eq!(info.last_field, Some(50));
        assert_eq!(info.fps_num, 25);
        assert_eq!(info.fps_den, 1);
        assert_eq!(info.video_tracks, 1);
        assert_eq!(info.audio_tracks, 1);
        assert_eq!(info.media_packets, 2);
        assert!(info.has_eos);
        assert!(probe_gxf(b"not gxf at all").is_err());
    }
}
