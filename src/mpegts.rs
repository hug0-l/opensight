//! Native MPEG-TS (ISO/IEC 13818-1) prober, std-only.
//!
//! Parses sync + 188-byte packet framing, PAT programs, PMT elementary streams
//! (stream types and ES/program descriptors including ISO 639 language and
//! registration descriptors), PES packet starts per PID, PCR samples taken
//! from adaptation fields, and SCTE-35 splice_info_section presence/events.
use std::collections::BTreeMap;

/// One PMT descriptor (tag + decoded payload).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TsDescriptor {
    pub tag: u8,
    pub length: usize,
    pub name: String,
    /// ISO 639 language codes (tag 0x0A language descriptor, tag 0x59 subtitling).
    pub languages: Vec<String>,
    /// 4-character format identifier (tag 0x05 registration descriptor).
    pub registration: Option<String>,
    /// Raw descriptor payload as lowercase hex.
    pub raw_hex: String,
}

/// One elementary stream declared by a PMT.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TsStream {
    pub program: u16,
    pub pid: u16,
    pub stream_type: u8,
    /// Human-readable codec/stream-type name.
    pub codec: String,
    /// `video`, `audio`, `subtitle`, `scte35`, `data` or `unknown`.
    pub kind: String,
    pub descriptors: Vec<TsDescriptor>,
    pub languages: Vec<String>,
    pub registration: Option<String>,
    /// Number of PES packet starts observed on this PID.
    pub pes_packets: usize,
}

/// PES start count for one PID.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TsPidCount {
    pub pid: u16,
    pub packets: usize,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct TsInfo {
    pub packets: usize,
    pub programs: usize,
    pub video_streams: usize,
    pub audio_streams: usize,
    pub subtitle_streams: usize,
    pub data_streams: usize,
    /// Program Map Table PIDs found in the PAT.
    pub pmt_pids: Vec<u16>,
    /// Program PCR PID (first PMT, when declared).
    pub pcr_pid: Option<u16>,
    /// Elementary streams declared by PMTs.
    pub streams: Vec<TsStream>,
    /// PES packet start counts per elementary PID.
    pub pes_counts: Vec<TsPidCount>,
    /// Total PES packet starts over all elementary PIDs.
    pub pes_packets: usize,
    /// Number of adaptation fields carrying a PCR.
    pub pcr_samples: usize,
    /// Minimum/maximum PCR base (90 kHz ticks) observed.
    pub pcr_min_90k: Option<u64>,
    pub pcr_max_90k: Option<u64>,
    /// SCTE-35 splice_info_section payloads seen on SCTE-35 PIDs.
    pub scte35_packets: usize,
    /// Splice events counted in those sections (splice_insert=1, schedule=count).
    pub scte35_events: usize,
}

/// Readable name for an MPEG-TS PMT `stream_type`.
pub fn stream_type_name(stream_type: u8) -> &'static str {
    match stream_type {
        0x01 => "MPEG-1 Video",
        0x02 => "MPEG-2 Video",
        0x03 => "MPEG-1 Audio",
        0x04 => "MPEG-2 Audio",
        0x05 => "Private Sections",
        0x06 => "Private PES",
        0x0F => "AAC ADTS",
        0x10 => "MPEG-4 Visual",
        0x11 => "AAC LATM",
        0x12 => "MPEG-4 SL/FlexMux",
        0x13 => "MPEG-4 SL",
        0x1B => "H.264/AVC",
        0x1C => "MPEG-4 Audio",
        0x20 => "MPEG-4 MVC",
        0x21 => "JPEG 2000",
        0x24 => "H.265/HEVC",
        0x25 => "HEVC Temporal Subset",
        0x42 => "AVS",
        0x80 => "PCM Bluralay",
        0x81 => "AC-3",
        0x82 => "DTS",
        0x83 => "TrueHD",
        0x86 => "SCTE-35",
        0x87 => "E-AC-3",
        0x8A => "DTS-HD",
        0x91 => "AC-4",
        0xEA => "VC-1",
        _ => "Unknown",
    }
}

fn classify_stream(stream_type: u8, descriptors: &[TsDescriptor]) -> &'static str {
    match stream_type {
        0x01 | 0x02 | 0x10 | 0x1B | 0x1C | 0x20 | 0x21 | 0x24 | 0x25 | 0x42 | 0xEA => "video",
        0x03 | 0x04 | 0x0F | 0x11 | 0x12 | 0x81 | 0x82 | 0x83 | 0x87 | 0x8A | 0x91 => "audio",
        0x86 => "scte35",
        0x06 => {
            for d in descriptors {
                if let Some(reg) = d.registration.as_deref() {
                    match reg {
                        "AC-3" | "EAC3" | "AC-4" | "DTS1" | "DTS2" | "DTS3" | "BSSD" => return "audio",
                        "CUEI" => return "scte35",
                        "HDMV" | "ID3 " | "KLVA" | "Opus" => return "data",
                        _ => {}
                    }
                }
                if d.tag == 0x59 || d.tag == 0x46 {
                    return "subtitle";
                }
            }
            "data"
        }
        0x05 => "data",
        _ => "data",
    }
}

fn parse_pat(payload: &[u8]) -> Option<Vec<(u16, u16)>> {
    // pointer_field then section: table_id(1) ... section_length(2)
    if payload.is_empty() {
        return None;
    }
    let p = payload[0] as usize + 1;
    let sec = payload.get(p..)?;
    if sec.len() < 12 || sec[0] != 0x00 {
        return None;
    }
    let section_len = (((sec[1] & 0x0F) as usize) << 8) | sec[2] as usize;
    let end = (3 + section_len).min(sec.len());
    if end < 12 {
        return None;
    }
    let mut out = Vec::new();
    let mut i = 8;
    while i + 4 <= end.saturating_sub(4) {
        let program = u16::from_be_bytes([sec[i], sec[i + 1]]);
        if program != 0 {
            let pid = (((sec[i + 2] & 0x1F) as u16) << 8) | sec[i + 3] as u16;
            out.push((program, pid));
        }
        i += 4;
    }
    Some(out)
}

fn parse_descriptors(data: &[u8]) -> Vec<TsDescriptor> {
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 2 <= data.len() {
        let tag = data[i];
        let len = data[i + 1] as usize;
        let start = i + 2;
        let end = start.saturating_add(len);
        if end > data.len() {
            break;
        }
        let body = &data[start..end];
        let mut desc = TsDescriptor {
            tag,
            length: len,
            name: match tag {
                0x05 => "registration_descriptor",
                0x0A => "ISO_639_language_descriptor",
                0x0B => "system_clock_descriptor",
                0x0E => "maximum_bitrate_descriptor",
                0x10 => "smoothing_buffer_descriptor",
                0x46 => "VBI_teletext_descriptor",
                0x52 => "stream_identifier_descriptor",
                0x56 => "teletext_descriptor",
                0x59 => "subtitling_descriptor",
                0x6A => "AC-3_descriptor",
                0x7A => "enhanced_AC-3_descriptor",
                0x83 => "logical_channel_descriptor",
                _ => "unknown",
            }
            .to_string(),
            languages: Vec::new(),
            registration: None,
            raw_hex: body.iter().map(|b| format!("{b:02x}")).collect(),
        };
        match tag {
            0x05 if body.len() >= 4 => {
                desc.registration = Some(String::from_utf8_lossy(&body[..4]).into_owned());
            }
            0x0A => {
                for chunk in body.chunks_exact(4) {
                    let code = String::from_utf8_lossy(&chunk[0..3]).into_owned();
                    desc.languages.push(code);
                }
            }
            0x59 => {
                for chunk in body.chunks_exact(5) {
                    let code = String::from_utf8_lossy(&chunk[0..3]).into_owned();
                    desc.languages.push(code);
                }
            }
            _ => {}
        }
        out.push(desc);
        i = end;
    }
    out
}

struct PmtInfo {
    pcr_pid: Option<u16>,
    program_descriptors: Vec<TsDescriptor>,
    streams: Vec<TsStream>,
}

fn parse_pmt(payload: &[u8], program: u16) -> Option<PmtInfo> {
    if payload.is_empty() {
        return None;
    }
    let p = payload[0] as usize + 1;
    let sec = payload.get(p..)?;
    if sec.len() < 16 || sec[0] != 0x02 {
        return None;
    }
    let section_len = (((sec[1] & 0x0F) as usize) << 8) | sec[2] as usize;
    let end = (3 + section_len).min(sec.len());
    if end < 16 {
        return None;
    }
    let pcr_pid = (((sec[8] & 0x1F) as u16) << 8) | sec[9] as u16;
    let program_info_len = (((sec[10] & 0x0F) as usize) << 8) | sec[11] as usize;
    let prog_end = (12 + program_info_len).min(end.saturating_sub(4));
    let program_descriptors = parse_descriptors(&sec[12..prog_end.max(12)]);
    let mut i = prog_end;
    let desc_end = end.saturating_sub(4);
    let mut streams = Vec::new();
    while i + 5 <= desc_end {
        let stream_type = sec[i];
        let pid = (((sec[i + 1] & 0x1F) as u16) << 8) | sec[i + 2] as u16;
        let es_info_len = (((sec[i + 3] & 0x0F) as usize) << 8) | sec[i + 4] as usize;
        let d_start = i + 5;
        let d_end = d_start.saturating_add(es_info_len).min(desc_end);
        let descriptors = parse_descriptors(&sec[d_start..d_end]);
        let mut languages = Vec::new();
        let mut registration = None;
        for d in &descriptors {
            languages.extend(d.languages.iter().cloned());
            if registration.is_none() {
                if let Some(r) = &d.registration {
                    registration = Some(r.clone());
                }
            }
        }
        let kind = classify_stream(stream_type, &descriptors).to_string();
        streams.push(TsStream {
            program,
            pid,
            stream_type,
            codec: stream_type_name(stream_type).to_string(),
            kind,
            descriptors,
            languages,
            registration,
            pes_packets: 0,
        });
        i = d_start.saturating_add(es_info_len);
    }
    Some(PmtInfo {
        pcr_pid: (pcr_pid != 0x1FFF).then_some(pcr_pid),
        program_descriptors,
        streams,
    })
}

/// Decode a PCR from the adaptation field of one 188-byte packet.
fn adaptation_pcr(pkt: &[u8]) -> Option<u64> {
    let afc = (pkt[3] >> 4) & 0x03;
    if afc != 2 && afc != 3 {
        return None;
    }
    let af_len = pkt[4] as usize;
    if af_len < 7 || pkt.len() < 12 {
        return None;
    }
    if pkt[5] & 0x10 == 0 {
        return None;
    }
    let b = &pkt[6..12];
    let base = ((b[0] as u64) << 25)
        | ((b[1] as u64) << 17)
        | ((b[2] as u64) << 9)
        | ((b[3] as u64) << 1)
        | ((b[4] as u64) >> 7);
    Some(base) // 90 kHz ticks
}

/// Count splice events in a SCTE-35 `splice_info_section`.
fn scte35_event_count(section: &[u8]) -> usize {
    if section.len() < 14 || section[0] != 0xFC {
        return 0;
    }
    // Header: table_id(1) flags+len(2) protocol(1) enc+alg+pts_adj(5) cw(1)
    // tier+splice_command_length(2) splice_command_type(1) = 14 bytes.
    let cmd = section[13];
    let body = &section[14..];
    match cmd {
        0xFF => 0,             // splice_null
        0x05 => 1,             // splice_insert
        0x04 => body.first().map(|&n| n as usize).unwrap_or(0), // splice_schedule
        0x00 => 1,             // splice_pad
        _ => 1,
    }
}

fn payload_offset(pkt: &[u8]) -> Option<usize> {
    let afc = (pkt[3] >> 4) & 0x03;
    if afc == 0 || afc == 2 {
        return None;
    }
    let mut off = 4usize;
    if afc == 3 {
        off += 1 + pkt[4] as usize;
    }
    (off < 188).then_some(off)
}

fn pid_of(pkt: &[u8]) -> u16 {
    (((pkt[1] & 0x1F) as u16) << 8) | pkt[2] as u16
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
    let mut info = TsInfo { packets, ..Default::default() };
    let mut pmt_pids: Vec<u16> = Vec::new();
    let mut seen_programs: Vec<u16> = Vec::new();
    let mut pes_per_pid: BTreeMap<u16, usize> = BTreeMap::new();
    let mut scte35_pids: Vec<u16> = Vec::new();

    for i in 0..packets {
        let pkt = &data[i * 188..(i + 1) * 188];
        if pkt[0] != 0x47 {
            continue;
        }
        let pid = pid_of(pkt);
        if let Some(pcr) = adaptation_pcr(pkt) {
            info.pcr_samples += 1;
            info.pcr_min_90k = Some(info.pcr_min_90k.map_or(pcr, |m| m.min(pcr)));
            info.pcr_max_90k = Some(info.pcr_max_90k.map_or(pcr, |m| m.max(pcr)));
        }
        let pusi = (pkt[1] & 0x40) != 0;
        let Some(off) = payload_offset(pkt) else {
            continue;
        };
        let payload = &pkt[off..];
        if pid == 0 && pusi {
            if let Some(entries) = parse_pat(payload) {
                for (program, pmt_pid) in entries {
                    if !seen_programs.contains(&program) {
                        seen_programs.push(program);
                    }
                    if !pmt_pids.contains(&pmt_pid) {
                        pmt_pids.push(pmt_pid);
                    }
                }
            }
            continue;
        }
        if pmt_pids.contains(&pid) && pusi {
            // The program number is not repeated in the PMT; accept the first
            // program that maps to this PMT PID.
            let program = seen_programs.first().copied().unwrap_or(0);
            if let Some(pmt) = parse_pmt(payload, program) {
                if info.pcr_pid.is_none() {
                    info.pcr_pid = pmt.pcr_pid;
                }
                let _ = pmt.program_descriptors;
                for stream in pmt.streams {
                    if stream.kind == "scte35" || stream.stream_type == 0x86 {
                        if !scte35_pids.contains(&stream.pid) {
                            scte35_pids.push(stream.pid);
                        }
                    } else if let Some(reg) = stream.registration.as_deref() {
                        if reg == "CUEI" && !scte35_pids.contains(&stream.pid) {
                            scte35_pids.push(stream.pid);
                        }
                    }
                    if let Some(existing) = info.streams.iter_mut().find(|s| s.pid == stream.pid) {
                        *existing = stream;
                    } else {
                        info.streams.push(stream);
                    }
                }
            }
            continue;
        }
        if pid == 0 || pid == 0x1FFF || pmt_pids.contains(&pid) {
            continue;
        }
        if pusi && payload.len() >= 4 && payload[0] == 0 && payload[1] == 0 && payload[2] == 1 {
            *pes_per_pid.entry(pid).or_insert(0) += 1;
            if scte35_pids.contains(&pid) {
                // SCTE-35 in a PES-like container: stream_id 0xFC or a pointer
                // field followed by table_id 0xFC.
                let after = &payload[3..];
                let pes_header_len = if after.is_empty() { 0 } else { 1usize };
                // PES header for stream ids without optional header (0xFC) is 6 bytes.
                let section = match payload.get(6..) {
                    Some(s) if payload[3] == 0xFC => s,
                    _ => &payload[pes_header_len..],
                };
                let section = if section.first() == Some(&0) && section.get(1) == Some(&0xFC) {
                    &section[1..]
                } else {
                    section
                };
                if section.first() == Some(&0xFC) {
                    info.scte35_packets += 1;
                    info.scte35_events += scte35_event_count(section);
                }
            }
        } else if scte35_pids.contains(&pid) && payload.first() == Some(&0xFC) {
            // Raw section carrying SCTE-35 without a PES wrapper.
            info.scte35_packets += 1;
            info.scte35_events += scte35_event_count(payload);
        }
    }

    info.programs = seen_programs.len();
    info.pmt_pids = pmt_pids;
    info.pes_packets = pes_per_pid.values().sum();
    for (pid, count) in &pes_per_pid {
        info.pes_counts.push(TsPidCount { pid: *pid, packets: *count });
    }
    for stream in &mut info.streams {
        stream.pes_packets = pes_per_pid.get(&stream.pid).copied().unwrap_or(0);
        match stream.kind.as_str() {
            "video" => info.video_streams += 1,
            "audio" => info.audio_streams += 1,
            "subtitle" => info.subtitle_streams += 1,
            "data" => info.data_streams += 1,
            _ => {}
        }
    }
    Ok(info)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ts_packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47u8];
        p.push(if pusi { 0x40 } else { 0 } | ((pid >> 8) as u8 & 0x1F));
        p.push((pid & 0xFF) as u8);
        p.push(0x10);
        p.extend_from_slice(payload);
        p.resize(188, 0xFF);
        p
    }

    fn ts_packet_pcr(pid: u16, pcr_base: u64, payload: &[u8]) -> Vec<u8> {
        let mut p = vec![0x47u8];
        p.push((pid >> 8) as u8 & 0x1F);
        p.push((pid & 0xFF) as u8);
        p.push(0x30); // adaptation + payload
        p.push(183); // adaptation_field_length
        p.push(0x10); // PCR flag
        let b = [
            (pcr_base >> 25) as u8,
            (pcr_base >> 17) as u8,
            (pcr_base >> 9) as u8,
            (pcr_base >> 1) as u8,
            ((pcr_base & 1) as u8) << 7 | 0x7E,
            0x00,
        ];
        p.extend_from_slice(&b);
        p.extend_from_slice(payload);
        p.resize(188, 0xFF);
        p
    }

    #[test]
    fn parses_streams_descriptors_pes_pcr_and_scte35() {
        let mut data = Vec::new();
        let pat: Vec<u8> = vec![0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0, 0, 0, 0];
        data.extend(ts_packet(0, true, &pat));
        // PMT with H.264 (registration descriptor), AAC with ISO 639 language "eng",
        // and SCTE-35 (stream_type 0x86).
        let mut streams: Vec<u8> = Vec::new();
        streams.extend_from_slice(&[0x1B, 0xE1, 0x01, 0xF0, 6, 0x05, 4, b'H', b'D', b'M', b'V']);
        streams.extend_from_slice(&[0x0F, 0xE1, 0x02, 0xF0, 8, 0x0A, 6, b'e', b'n', b'g', 0, b's', b'p']);
        streams.extend_from_slice(&[0x86, 0xE1, 0x03, 0xF0, 0]);
        let section_len = 9 + 4 + streams.len() + 4 - 3;
        let mut pmt: Vec<u8> = vec![0x00, 0x02, 0xB0 | ((section_len >> 8) as u8 & 0x0F), (section_len & 0xFF) as u8];
        pmt.extend_from_slice(&[0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00]);
        pmt.extend_from_slice(&streams);
        pmt.extend_from_slice(&[0, 0, 0, 0]);
        data.extend(ts_packet(0x100, true, &pmt));
        // PCR on the video PID, plus PES starts.
        data.extend(ts_packet_pcr(0x101, 90_000, &[]));
        data.extend(ts_packet_pcr(0x101, 180_000, &[]));
        for _ in 0..3 {
            let mut pes = vec![0x00, 0x00, 0x01, 0xE0, 0x00, 0x00, 0x80, 0x00, 0x00];
            pes.extend_from_slice(&[0xAA; 60]);
            data.extend(ts_packet(0x101, true, &pes));
        }
        let mut apes = vec![0x00, 0x00, 0x01, 0xC0, 0x00, 0x00, 0x80, 0x00, 0x00];
        apes.extend_from_slice(&[0xBB; 30]);
        data.extend(ts_packet(0x102, true, &apes));
        // SCTE-35 splice_insert in a PES packet on PID 0x103 (stream_id 0xFC).
        let mut scte = vec![0x00, 0x00, 0x01, 0xFC, 0x00, 0x00];
        let mut sec = vec![0u8; 20];
        sec[0] = 0xFC;
        sec[13] = 0x05; // splice_insert
        scte.extend_from_slice(&sec);
        data.extend(ts_packet(0x103, true, &scte));

        let info = probe_ts(&data).unwrap();
        assert_eq!(info.programs, 1);
        assert_eq!(info.pmt_pids, vec![0x100]);
        assert_eq!(info.pcr_pid, Some(0x101));
        assert_eq!(info.video_streams, 1);
        assert_eq!(info.audio_streams, 1);
        assert_eq!(info.streams.len(), 3);
        let video = info.streams.iter().find(|s| s.pid == 0x101).unwrap();
        assert_eq!(video.codec, "H.264/AVC");
        assert_eq!(video.registration.as_deref(), Some("HDMV"));
        assert_eq!(video.pes_packets, 3);
        let audio = info.streams.iter().find(|s| s.pid == 0x102).unwrap();
        assert_eq!(audio.languages, vec!["eng"]);
        assert_eq!(audio.descriptors[0].name, "ISO_639_language_descriptor");
        assert_eq!(audio.pes_packets, 1);
        assert_eq!(info.pes_packets, 5); // video(3) + audio(1) + SCTE-35 PES(1)
        assert_eq!(info.pcr_samples, 2);
        assert_eq!(info.pcr_min_90k, Some(90_000));
        assert_eq!(info.pcr_max_90k, Some(180_000));
        assert_eq!(info.scte35_packets, 1);
        assert_eq!(info.scte35_events, 1);
    }

    #[test]
    fn scte35_schedule_counts_events() {
        let mut sec = vec![0u8; 30];
        sec[0] = 0xFC;
        sec[13] = 0x04; // splice_schedule
        sec[14] = 3; // three events
        assert_eq!(scte35_event_count(&sec), 3);
        sec[13] = 0xFF;
        assert_eq!(scte35_event_count(&sec), 0);
    }
}
