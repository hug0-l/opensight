//! Native ASF (Advanced Systems Format / WMV / WMA) probe.
//!
//! Parses the ASF Header Object (GUID `75B22630-668E-11CF-A6D9-00AA0062CE6C`),
//! its child objects (File Properties, Stream Properties, Header Extension) and
//! detects the Data Object that follows.

const ASF_HEADER: [u8; 16] = [
    0x30, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const ASF_DATA: [u8; 16] = [
    0x36, 0x26, 0xB2, 0x75, 0x8E, 0x66, 0xCF, 0x11, 0xA6, 0xD9, 0x00, 0xAA, 0x00, 0x62, 0xCE, 0x6C,
];
const ASF_FILE_PROPERTIES: [u8; 16] = [
    0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11, 0x8E, 0xE4, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_STREAM_PROPERTIES: [u8; 16] = [
    0x91, 0x07, 0xDC, 0xB7, 0xB7, 0xA9, 0xCF, 0x11, 0x8E, 0xE6, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_HEADER_EXTENSION: [u8; 16] = [
    0xB5, 0x03, 0xBF, 0x5F, 0x2E, 0xA9, 0xCF, 0x11, 0x8E, 0xE3, 0x00, 0xC0, 0x0C, 0x20, 0x53, 0x65,
];
const ASF_STREAM_TYPE_VIDEO: [u8; 16] = [
    0xC0, 0xEF, 0x19, 0xBC, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];
const ASF_STREAM_TYPE_AUDIO: [u8; 16] = [
    0x40, 0x9E, 0x69, 0xF8, 0x4D, 0x5B, 0xCF, 0x11, 0xA8, 0xFD, 0x00, 0x80, 0x5F, 0x5C, 0x44, 0x2B,
];

#[derive(Debug, Clone, Default, PartialEq)]
pub struct AsfInfo {
    pub header_size: u64,
    pub header_objects: u32,
    pub file_size: u64,
    pub creation_date: u64,
    pub data_packets_count: u64,
    pub play_duration_100ns: u64,
    pub send_duration_100ns: u64,
    pub preroll_ms: u64,
    pub duration_millis: u64,
    pub flags: u32,
    pub min_packet_size: u32,
    pub max_packet_size: u32,
    pub max_bitrate: u32,
    pub video_streams: usize,
    pub audio_streams: usize,
    pub other_streams: usize,
    pub has_header_extension: bool,
    pub data_object_offset: Option<u64>,
    pub video_width: Option<u32>,
    pub video_height: Option<u32>,
    pub audio_channels: Option<u16>,
    pub audio_sample_rate: Option<u32>,
    pub audio_bits_per_sample: Option<u16>,
}

fn le16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn le32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes([*d.get(o)?, *d.get(o + 1)?, *d.get(o + 2)?, *d.get(o + 3)?]))
}
fn le64(d: &[u8], o: usize) -> Option<u64> {
    let b = d.get(o..o + 8)?;
    Some(u64::from_le_bytes(b.try_into().ok()?))
}

/// Probe an ASF buffer starting with the Header Object.
pub fn probe_asf(data: &[u8]) -> Result<AsfInfo, String> {
    if data.len() < 30 || data[..16] != ASF_HEADER {
        return Err("not an ASF header object".into());
    }
    let header_size = le64(data, 16).unwrap_or(0);
    let count = le32(data, 24).unwrap_or(0);
    if data[28] != 0x01 || data[29] != 0x02 {
        return Err("invalid ASF header reserved bytes".into());
    }
    if header_size < 30 || header_size as usize > data.len() {
        return Err("ASF header size is truncated or invalid".into());
    }
    let mut info = AsfInfo {
        header_size,
        header_objects: count,
        ..Default::default()
    };
    let mut pos = 30usize;
    let header_end = header_size as usize;
    let mut seen = 0u32;
    while pos + 24 <= header_end && seen < count.max(1).min(1024) {
        let guid = &data[pos..pos + 16];
        let size = le64(data, pos + 16).unwrap_or(0) as usize;
        if size < 24 || pos + size > header_end {
            break;
        }
        let body = &data[pos + 24..pos + size];
        if guid == ASF_FILE_PROPERTIES && body.len() >= 80 {
            info.file_size = le64(body, 16).unwrap_or(0);
            info.creation_date = le64(body, 24).unwrap_or(0);
            info.data_packets_count = le64(body, 32).unwrap_or(0);
            info.play_duration_100ns = le64(body, 40).unwrap_or(0);
            info.send_duration_100ns = le64(body, 48).unwrap_or(0);
            info.preroll_ms = le64(body, 56).unwrap_or(0);
            info.flags = le32(body, 64).unwrap_or(0);
            info.min_packet_size = le32(body, 68).unwrap_or(0);
            info.max_packet_size = le32(body, 72).unwrap_or(0);
            info.max_bitrate = le32(body, 76).unwrap_or(0);
            let play_ms = info.play_duration_100ns / 10_000;
            info.duration_millis = play_ms.saturating_sub(info.preroll_ms);
        } else if guid == ASF_STREAM_PROPERTIES && body.len() >= 54 {
            let stream_type = &body[..16];
            let type_specific_len = le32(body, 40).unwrap_or(0) as usize;
            let type_data = body.get(54..54 + type_specific_len).unwrap_or(&[]);
            if stream_type == ASF_STREAM_TYPE_VIDEO {
                info.video_streams += 1;
                if info.video_width.is_none() && type_data.len() >= 8 {
                    info.video_width = le32(type_data, 0);
                    info.video_height = le32(type_data, 4);
                }
            } else if stream_type == ASF_STREAM_TYPE_AUDIO {
                info.audio_streams += 1;
                if info.audio_sample_rate.is_none() && type_data.len() >= 8 {
                    // WAVEFORMATEX at the start: formatTag, channels, sampleRate, avgBytesPerSec, blockAlign, bits.
                    info.audio_channels = le16(type_data, 2);
                    info.audio_sample_rate = le32(type_data, 4);
                    info.audio_bits_per_sample = le16(type_data, 14);
                }
            } else {
                info.other_streams += 1;
            }
        } else if guid == ASF_HEADER_EXTENSION {
            info.has_header_extension = true;
        }
        pos += size;
        seen += 1;
    }
    // Locate the Data Object after the header.
    if header_end + 16 <= data.len() && data[header_end..header_end + 16] == ASF_DATA {
        info.data_object_offset = Some(header_end as u64);
    } else if let Some(found) = data[header_end..].windows(16).position(|w| w == ASF_DATA) {
        info.data_object_offset = Some((header_end + found) as u64);
    }
    if info.file_size == 0 && info.video_streams == 0 && info.audio_streams == 0 && info.data_object_offset.is_none() {
        return Err("ASF header contains no file properties, streams or data object".into());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn child(guid: &[u8; 16], body: &[u8]) -> Vec<u8> {
        let mut out = guid.to_vec();
        out.extend_from_slice(&((24 + body.len()) as u64).to_le_bytes());
        out.extend_from_slice(body);
        out
    }

    #[test]
    fn parses_header_file_props_stream_props_and_data_offset() {
        let mut file_props = vec![0u8; 80];
        file_props[16..24].copy_from_slice(&100_000u64.to_le_bytes()); // file size
        file_props[32..40].copy_from_slice(&123u64.to_le_bytes()); // data packets
        file_props[40..48].copy_from_slice(&(10_000_000u64 * 5).to_le_bytes()); // 5 s in 100ns
        file_props[56..64].copy_from_slice(&500u64.to_le_bytes()); // preroll 500 ms
        file_props[68..72].copy_from_slice(&3200u32.to_le_bytes());
        file_props[72..76].copy_from_slice(&6400u32.to_le_bytes());
        file_props[76..80].copy_from_slice(&1_500_000u32.to_le_bytes());

        let mut video_type = vec![0u8; 12];
        video_type[0..4].copy_from_slice(&1920u32.to_le_bytes());
        video_type[4..8].copy_from_slice(&1080u32.to_le_bytes());
        let mut vbody = vec![0u8; 54];
        vbody[..16].copy_from_slice(&ASF_STREAM_TYPE_VIDEO);
        vbody[40..44].copy_from_slice(&(video_type.len() as u32).to_le_bytes());
        vbody.extend_from_slice(&video_type);

        let mut audio_type = vec![0u8; 16];
        audio_type[0..2].copy_from_slice(&1u16.to_le_bytes()); // PCM
        audio_type[2..4].copy_from_slice(&2u16.to_le_bytes()); // stereo
        audio_type[4..8].copy_from_slice(&48000u32.to_le_bytes());
        audio_type[14..16].copy_from_slice(&16u16.to_le_bytes());
        let mut abody = vec![0u8; 54];
        abody[..16].copy_from_slice(&ASF_STREAM_TYPE_AUDIO);
        abody[40..44].copy_from_slice(&(audio_type.len() as u32).to_le_bytes());
        abody.extend_from_slice(&audio_type);

        let mut header_payload = Vec::new();
        header_payload.extend_from_slice(&1u32.to_le_bytes()); // 1 object count placeholder
        header_payload.push(0x01);
        header_payload.push(0x02);
        header_payload.extend_from_slice(&child(&ASF_FILE_PROPERTIES, &file_props));
        header_payload.extend_from_slice(&child(&ASF_STREAM_PROPERTIES, &vbody));
        header_payload.extend_from_slice(&child(&ASF_STREAM_PROPERTIES, &abody));
        let mut data = ASF_HEADER.to_vec();
        data.extend_from_slice(&((30 + header_payload.len() - 6) as u64).to_le_bytes());
        data.extend_from_slice(&3u32.to_le_bytes());
        data.push(0x01);
        data.push(0x02);
        data.extend_from_slice(&header_payload[6..]);
        data.extend_from_slice(&ASF_DATA);
        data.extend_from_slice(&[0u8; 16]);

        let info = probe_asf(&data).unwrap();
        assert_eq!(info.header_objects, 3);
        assert_eq!(info.file_size, 100_000);
        assert_eq!(info.data_packets_count, 123);
        assert_eq!(info.play_duration_100ns, 50_000_000);
        assert_eq!(info.duration_millis, 4500);
        assert_eq!(info.max_bitrate, 1_500_000);
        assert_eq!(info.video_streams, 1);
        assert_eq!(info.audio_streams, 1);
        assert_eq!(info.video_width, Some(1920));
        assert_eq!(info.video_height, Some(1080));
        assert_eq!(info.audio_channels, Some(2));
        assert_eq!(info.audio_sample_rate, Some(48000));
        assert!(info.data_object_offset.is_some());
        assert!(probe_asf(b"not asf").is_err());
    }
}
