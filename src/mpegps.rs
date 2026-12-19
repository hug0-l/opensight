//! Native MPEG-1/2 Program Stream (PS) probe: pack headers, system headers,
//! Program Stream Map and PES packets with per-stream payload accounting.

use std::collections::BTreeMap;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MpegPsInfo {
    pub pack_headers: usize,
    pub system_headers: usize,
    pub program_stream_maps: usize,
    pub pes_packets: usize,
    pub padding_packets: usize,
    pub other_packets: usize,
    pub video_streams: usize,
    pub audio_streams: usize,
    pub private_streams: usize,
    pub mux_rate: Option<u32>,
    pub stream_payload_bytes: u64,
    pub video_payload_bytes: u64,
    pub audio_payload_bytes: u64,
    /// PES count per elementary stream id (0xE0..=0xEF video, 0xC0..=0xDF audio, ...).
    pub stream_counts: BTreeMap<u8, usize>,
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}

/// True when the buffer starts like an MPEG program stream (pack header).
pub fn looks_like_ps(data: &[u8]) -> bool {
    data.len() >= 12 && data[..4] == [0, 0, 1, 0xBA]
}

/// Probe an MPEG-1/2 Program Stream.
pub fn probe_mpegps(data: &[u8]) -> Result<MpegPsInfo, String> {
    if !looks_like_ps(data) {
        return Err("not an MPEG program stream (missing pack header)".into());
    }
    let mut info = MpegPsInfo::default();
    let mut pos = 0usize;
    let n = data.len();
    while pos + 4 <= n {
        if data[pos] != 0 || data[pos + 1] != 0 || data[pos + 2] != 1 {
            pos += 1;
            continue;
        }
        let code = data[pos + 3];
        match code {
            0xBA => {
                info.pack_headers += 1;
                // MPEG-2 pack header: 14 bytes with 6-byte SCR and 22-bit mux_rate.
                let is_mpeg2 = pos + 4 < n && (data[pos + 4] & 0xC0) == 0x40;
                if is_mpeg2 && pos + 13 < n {
                    if info.mux_rate.is_none() {
                        let rate = (((data[pos + 10] & 0x7F) as u32) << 15)
                            | ((data[pos + 11] as u32) << 7)
                            | ((data[pos + 12] as u32) >> 1);
                        info.mux_rate = Some(rate);
                    }
                    pos += 14;
                } else {
                    // MPEG-1 pack header is 12 bytes, with a 22-bit mux_rate at +9..+11.
                    if pos + 11 < n && info.mux_rate.is_none() && (data[pos + 4] & 0xF0) == 0x20 {
                        let rate = (((data[pos + 9] & 0x7F) as u32) << 15)
                            | ((data[pos + 10] as u32) << 7)
                            | ((data[pos + 11] as u32) >> 1);
                        info.mux_rate = Some(rate);
                    }
                    pos += 12;
                }
            }
            0xBB => {
                info.system_headers += 1;
                let len = be16(data, pos + 4).unwrap_or(0) as usize;
                pos += 6 + len;
            }
            0xBC => {
                info.program_stream_maps += 1;
                let len = be16(data, pos + 4).unwrap_or(0) as usize;
                pos += 6 + len;
            }
            0xBE => {
                info.padding_packets += 1;
                let len = be16(data, pos + 4).unwrap_or(0) as usize;
                pos += 6 + len;
            }
            0xB9 => {
                // MPEG_program_end_code
                info.other_packets += 1;
                pos += 4;
            }
            0xC0..=0xDF | 0xE0..=0xEF | 0xBD | 0xBF | 0xF0..=0xFD => {
                info.pes_packets += 1;
                *info.stream_counts.entry(code).or_insert(0) += 1;
                if (0xE0..=0xEF).contains(&code) {
                    info.video_streams = info.video_streams.max(1);
                }
                // Unique stream ids counted after the scan.
                let len = be16(data, pos + 4).unwrap_or(0) as usize;
                let packet_end = if len > 0 {
                    (pos + 6 + len).min(n)
                } else {
                    // Unbounded video PES: advance to the next pack/system header or
                    // another start code >= 0xB9 (avoid matching video elementary
                    // start codes 0x00..0xB8 inside the payload).
                    let mut p = pos + 6;
                    while p + 4 <= n {
                        if data[p] == 0 && data[p + 1] == 0 && data[p + 2] == 1 {
                            let c = data[p + 3];
                            if c == 0xBA || c == 0xBB || c == 0xB9 || (0xC0..=0xFF).contains(&c) {
                                break;
                            }
                        }
                        p += 4;
                    }
                    p.min(n)
                };
                let payload = if len > 0 {
                    // MPEG-2 PES header: flags(2) + header-data-length(1) + optional header data.
                    let mpeg2 = data.get(pos + 6).map(|b| b & 0xC0 == 0x80).unwrap_or(false);
                    let hdr = if mpeg2 {
                        3 + data.get(pos + 8).copied().unwrap_or(0) as usize
                    } else {
                        2 + data.get(pos + 6).copied().unwrap_or(0) as usize
                    };
                    len.saturating_sub(hdr) as u64
                } else {
                    packet_end.saturating_sub(pos + 6) as u64
                };
                info.stream_payload_bytes += payload;
                if (0xE0..=0xEF).contains(&code) {
                    info.video_payload_bytes += payload;
                } else if (0xC0..=0xDF).contains(&code) {
                    info.audio_payload_bytes += payload;
                }
                if code == 0xBD || code == 0xBF {
                    info.private_streams += 1;
                }
                pos = packet_end.max(pos + 4);
            }
            _ => pos += 4,
        }
    }
    // Distinct elementary stream counts.
    info.video_streams = info.stream_counts.keys().filter(|id| (0xE0..=0xEF).contains(*id)).count();
    info.audio_streams = info.stream_counts.keys().filter(|id| (0xC0..=0xDF).contains(*id)).count();
    if info.pack_headers == 0 {
        return Err("no MPEG pack header found".into());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pes(stream_id: u8, payload: &[u8]) -> Vec<u8> {
        // MPEG-2 PES header: flags 0x80,0x00, header data length 0 => 9 bytes total header.
        let len = (3 + payload.len()) as u16;
        let mut out = vec![0, 0, 1, stream_id];
        out.extend_from_slice(&len.to_be_bytes());
        out.extend_from_slice(&[0x80, 0x00, 0x00]);
        out.extend_from_slice(payload);
        out
    }

    #[test]
    fn parses_pack_system_psm_and_pes_streams() {
        let mut data = vec![0u8; 0];
        // MPEG-2 pack header with mux_rate encoded as 0x3E76 (e.g. 100800 * 50 bytes/s style).
        let mut pack = vec![0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 0x01, 0x20, 0x20, 0xF8];
        // Ensure marker bits look like MPEG-2 pack: pos+4 byte 0x44 -> &0xC0 == 0x40.
        pack[10] = (0x01u8) | ((0x100u32 >> 8) as u8 & 0x7F);
        pack[11] = 0x20;
        pack[12] = 0xFC;
        data.extend_from_slice(&pack);
        // system header: length 6
        let mut sys = vec![0, 0, 1, 0xBB, 0, 6];
        sys.extend_from_slice(&[0x80, 0, 0, 0, 0, 0]);
        data.extend_from_slice(&sys);
        // PSM length 4
        data.extend_from_slice(&[0, 0, 1, 0xBC, 0, 4, 0xE0, 0xFF, 0, 0]);
        data.extend_from_slice(&pes(0xE0, &[0xAB; 100]));
        data.extend_from_slice(&pes(0xC0, &[0xCD; 40]));
        data.extend_from_slice(&pes(0xBD, &[0xEF; 10]));

        let info = probe_mpegps(&data).unwrap();
        assert_eq!(info.pack_headers, 1);
        assert_eq!(info.system_headers, 1);
        assert_eq!(info.program_stream_maps, 1);
        assert_eq!(info.pes_packets, 3);
        assert_eq!(info.video_streams, 1);
        assert_eq!(info.audio_streams, 1);
        assert_eq!(info.private_streams, 1);
        assert_eq!(info.video_payload_bytes, 100);
        assert_eq!(info.audio_payload_bytes, 40);
        assert!(info.mux_rate.is_some());
        assert!(probe_mpegps(b"not a ps").is_err());
    }
}
