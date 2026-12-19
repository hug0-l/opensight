//! Native MXF (Material eXchange Format, SMPTE ST 377-1) probe.
//!
//! Walks the KLV structure (16-byte key + BER length + value), parses the first
//! Partition Pack (version, KAG, partition offsets, operational pattern UL,
//! essence-container batch), detects Primer/Index/Footer partitions and counts
//! essence descriptors found in Header Metadata local sets (CDCI, RGBA, PCM,
//! Wave, MPEG-2, AVC, HEVC, MultipleDescriptor, FileDescriptor).

pub const PARTITION_KEY_PREFIX: [u8; 14] = [
    0x06, 0x0E, 0x2B, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0D, 0x01, 0x02, 0x01, 0x01, 0x02,
];

/// Local-set / metadata keys shared prefix `06 0E 2B 34 02 53 01 01 0D 01 01 01 01 01 xx xx`.
const METADATA_PREFIX: [u8; 14] = [
    0x06, 0x0E, 0x2B, 0x34, 0x02, 0x53, 0x01, 0x01, 0x0D, 0x01, 0x01, 0x01, 0x01, 0x01,
];

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct MxfInfo {
    pub major_version: u16,
    pub minor_version: u16,
    pub kag_size: u32,
    pub this_partition: u64,
    pub previous_partition: u64,
    pub footer_partition: u64,
    pub header_byte_count: u64,
    pub index_byte_count: u64,
    pub index_sid: u32,
    pub body_offset: u64,
    pub body_sid: u32,
    pub operational_pattern: String,
    pub operational_pattern_name: String,
    pub essence_containers: Vec<String>,
    pub klv_packets: usize,
    pub partition_packs: usize,
    pub body_partitions: usize,
    pub footer_partitions: usize,
    pub has_primer_pack: bool,
    pub has_index_segment: bool,
    pub has_rip: bool,
    /// Descriptor local sets found in header metadata.
    pub cdci_descriptors: usize,
    pub rgba_descriptors: usize,
    pub pcm_descriptors: usize,
    pub wave_descriptors: usize,
    pub mpeg2_descriptors: usize,
    pub avc_descriptors: usize,
    pub multiple_descriptors: usize,
    pub file_descriptors: usize,
    pub sequences: usize,
    pub source_clips: usize,
}

impl MxfInfo {
    pub fn video_track_count(&self) -> usize {
        self.cdci_descriptors + self.rgba_descriptors + self.mpeg2_descriptors + self.avc_descriptors
    }
    pub fn audio_track_count(&self) -> usize {
        self.pcm_descriptors + self.wave_descriptors
    }
}

fn hex_ul(ul: &[u8]) -> String {
    ul.iter().map(|b| format!("{b:02x}")).collect::<Vec<_>>().join("")
}

fn ber_length(d: &[u8], pos: usize) -> Option<(usize, usize)> {
    let first = *d.get(pos)?;
    if first < 0x80 {
        return Some((first as usize, pos + 1));
    }
    let n = (first & 0x7F) as usize;
    if n == 0 || n > 8 {
        return None;
    }
    let mut len: u64 = 0;
    for i in 0..n {
        len = (len << 8) | *d.get(pos + 1 + i)? as u64;
    }
    if len > usize::MAX as u64 {
        return None;
    }
    Some((len as usize, pos + 1 + n))
}

fn be16(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_be_bytes([*d.get(o)?, *d.get(o + 1)?]))
}
fn be32(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_be_bytes([*d.get(o)?, *d.get(o + 1)?, *d.get(o + 2)?, *d.get(o + 3)?]))
}
fn be64(d: &[u8], o: usize) -> Option<u64> {
    let b = d.get(o..o + 8)?;
    Some(u64::from_be_bytes(b.try_into().ok()?))
}

/// Recognise the SMPTE RP 224 / ISO operational pattern label family
/// (`06 0E 2B 34 04 01 01 01 0D 01 02 01 01 xx xx xx`) and decode its
/// qualifier bytes to the familiar OP names.
pub fn operational_pattern_name(ul: &[u8]) -> String {
    const OP_PREFIX: [u8; 13] = [0x06, 0x0E, 0x2B, 0x34, 0x04, 0x01, 0x01, 0x01, 0x0D, 0x01, 0x02, 0x01, 0x01];
    if ul.len() < 16 || ul[..13] != OP_PREFIX {
        return "unknown".to_string();
    }
    // Byte 13: 0x01-0x0D identifies the OP class/item (standard table); the
    // common ones produced by tooling are OP1a/1b/1c, OP2a, OP3a, OPAtom.
    let item = ul[13];
    match item {
        0x01 => "OP1a".into(),
        0x02 => "OP1b".into(),
        0x03 => "OP1c".into(),
        0x10 => "OP2a".into(),
        0x11 => "OP2b".into(),
        0x12 => "OP2c".into(),
        0x20 => "OP3a".into(),
        0x21 => "OP3b".into(),
        0x22 => "OP3c".into(),
        0x0D => "OPAtom".into(),
        _ => format!("OP(0x{item:02x})"),
    }
}

fn parse_partition_pack(value: &[u8], info: &mut MxfInfo, _kind: u8) {
    if value.len() < 84 {
        return;
    }
    if info.operational_pattern.is_empty() {
        info.major_version = be16(value, 0).unwrap_or(0);
        info.minor_version = be16(value, 2).unwrap_or(0);
        info.kag_size = be32(value, 4).unwrap_or(0);
        info.this_partition = be64(value, 8).unwrap_or(0);
        info.previous_partition = be64(value, 16).unwrap_or(0);
        info.footer_partition = be64(value, 24).unwrap_or(0);
        info.header_byte_count = be64(value, 32).unwrap_or(0);
        info.index_byte_count = be64(value, 40).unwrap_or(0);
        info.index_sid = be32(value, 48).unwrap_or(0);
        info.body_offset = be64(value, 52).unwrap_or(0);
        info.body_sid = be32(value, 60).unwrap_or(0);
        let op = &value[64..80];
        info.operational_pattern = hex_ul(op);
        info.operational_pattern_name = operational_pattern_name(op);
        // EssenceContainer batch: u32 count followed by count entries of
        // u32 item_length + UL bytes (normally 16-byte ULs).
        if let Some(count) = be32(value, 80) {
            let mut off = 84usize;
            for _ in 0..count.min(64) {
                let Some(item_len) = be32(value, off) else { break };
                off += 4;
                let item_len = (item_len as usize).min(64);
                if off + item_len > value.len() || item_len < 16 {
                    break;
                }
                info.essence_containers.push(hex_ul(&value[off..off + 16]));
                off += item_len;
            }
        }
    }
}

/// Probe an MXF buffer (at least the first KLV packets must be present).
pub fn probe_mxf(data: &[u8]) -> Result<MxfInfo, String> {
    if data.len() < 32 {
        return Err("too short for MXF".into());
    }
    if data[..14] != PARTITION_KEY_PREFIX {
        return Err("not an MXF partition pack".into());
    }
    let mut info = MxfInfo::default();
    let mut pos = 0usize;
    let mut metadata_sets = 0usize;
    // Walk KLV packets. Header metadata sits in the first few hundred KB; stop
    // scanning essence once we are past the header metadata and index areas or
    // after a generous KLV cap.
    while pos + 17 <= data.len() && info.klv_packets < 200_000 {
        let key = &data[pos..pos + 16];
        let Some((len, value_pos)) = ber_length(data, pos + 16) else { break };
        let value_end = value_pos.checked_add(len).ok_or("KLV length overflow")?;
        if value_end > data.len() {
            // Truncated final KLV is tolerated if earlier packets parsed.
            if info.klv_packets == 0 {
                return Err("MXF KLV value truncated".into());
            }
            break;
        }
        let value = &data[value_pos..value_end];
        info.klv_packets += 1;
        if key[..14] == PARTITION_KEY_PREFIX {
            let kind = key[14];
            info.partition_packs += 1;
            match kind {
                0x01 => {}
                0x02 => info.body_partitions += 1,
                0x03 => info.footer_partitions += 1,
                _ => {}
            }
            parse_partition_pack(value, &mut info, kind);
        } else if key[..14] == METADATA_PREFIX {
            metadata_sets += 1;
            match key[14] {
                0x24 => info.multiple_descriptors += 1,
                0x25 => info.file_descriptors += 1,
                0x28 => info.cdci_descriptors += 1,
                0x29 => info.rgba_descriptors += 1,
                0x47 => info.pcm_descriptors += 1,
                0x48 => info.wave_descriptors += 1,
                0x51 => info.mpeg2_descriptors += 1,
                0x52 => info.avc_descriptors += 1,
                0x0F => info.sequences += 1,
                0x11 => info.source_clips += 1,
                _ => {}
            }
        } else if key[..4] == [0x06, 0x0E, 0x2B, 0x34] && key[5] == 0x01 && key[6] == 0x01 {
            // Primer Pack lives in the header metadata partition.
            info.has_primer_pack = true;
        } else if key[..14] == [0x06, 0x0E, 0x2B, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0D, 0x01, 0x02, 0x01, 0x01, 0x11] {
            info.has_index_segment = true;
        } else if key[..14] == [0x06, 0x0E, 0x2B, 0x34, 0x02, 0x05, 0x01, 0x01, 0x0D, 0x01, 0x02, 0x01, 0x01, 0x11] {
            info.has_rip = true;
        }
        pos = value_end;
        // Once we've seen the primer + some metadata sets and the next packet is
        // an essence container (4-byte essence key count prefix), scanning more
        // is unnecessary for a container-level probe.
        if info.partition_packs >= 1 && metadata_sets > 0 && pos > 1_048_576 && info.klv_packets > 2000 {
            break;
        }
    }
    if info.partition_packs == 0 {
        return Err("no MXF partition pack found".into());
    }
    if info.operational_pattern.is_empty() {
        return Err("MXF partition pack missing operational pattern".into());
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn klv(key: &[u8], value: &[u8]) -> Vec<u8> {
        let mut out = key.to_vec();
        if value.len() < 0x80 {
            out.push(value.len() as u8);
        } else {
            out.push(0x83);
            out.push((value.len() >> 16) as u8);
            out.push((value.len() >> 8) as u8);
            out.push(value.len() as u8);
        }
        out.extend_from_slice(value);
        out
    }

    #[test]
    fn parses_header_partition_and_descriptors() {
        let mut partition = Vec::new();
        partition.extend_from_slice(&1u16.to_be_bytes()); // major
        partition.extend_from_slice(&3u16.to_be_bytes()); // minor
        partition.extend_from_slice(&1u32.to_be_bytes()); // kag 1
        partition.extend_from_slice(&0u64.to_be_bytes()); // this
        partition.extend_from_slice(&0u64.to_be_bytes()); // prev
        partition.extend_from_slice(&4096u64.to_be_bytes()); // footer
        partition.extend_from_slice(&2048u64.to_be_bytes()); // header byte count
        partition.extend_from_slice(&0u64.to_be_bytes()); // index byte count
        partition.extend_from_slice(&0u32.to_be_bytes()); // index sid
        partition.extend_from_slice(&0u64.to_be_bytes()); // body offset
        partition.extend_from_slice(&0u32.to_be_bytes()); // body sid
        let mut op = vec![0u8; 16];
        op[..13].copy_from_slice(&[0x06, 0x0E, 0x2B, 0x34, 0x04, 0x01, 0x01, 0x01, 0x0D, 0x01, 0x02, 0x01, 0x01]);
        op[13] = 0x01;
        op[14] = 0x02;
        op[15] = 0x01;
        partition.extend_from_slice(&op);
        partition.extend_from_slice(&1u32.to_be_bytes());
        partition.extend_from_slice(&16u32.to_be_bytes());
        partition.extend_from_slice(&[0xAA; 16]); // essence container UL

        let mut key = PARTITION_KEY_PREFIX.to_vec();
        key.extend_from_slice(&[0x01, 0x02]);
        let mut data = klv(&key, &partition);
        let mut cdci_key = METADATA_PREFIX.to_vec();
        cdci_key.extend_from_slice(&[0x28, 0x00]);
        data.extend_from_slice(&klv(&cdci_key, &[0x00; 32]));
        let mut wave_key = METADATA_PREFIX.to_vec();
        wave_key.extend_from_slice(&[0x48, 0x00]);
        data.extend_from_slice(&klv(&wave_key, &[0x00; 32]));
        let mut body_key = PARTITION_KEY_PREFIX.to_vec();
        body_key.extend_from_slice(&[0x02, 0x01]);
        data.extend_from_slice(&klv(&body_key, &[0x00; 84]));

        let info = probe_mxf(&data).unwrap();
        assert_eq!(info.major_version, 1);
        assert_eq!(info.minor_version, 3);
        assert_eq!(info.kag_size, 1);
        assert_eq!(info.footer_partition, 4096);
        assert_eq!(info.operational_pattern_name, "OP1a");
        assert_eq!(info.essence_containers, vec!["aa".repeat(16)]);
        assert_eq!(info.partition_packs, 2);
        assert_eq!(info.body_partitions, 1);
        assert_eq!(info.cdci_descriptors, 1);
        assert_eq!(info.wave_descriptors, 1);
        assert_eq!(info.video_track_count(), 1);
        assert_eq!(info.audio_track_count(), 1);
        assert!(probe_mxf(b"not mxf").is_err());
    }
}
