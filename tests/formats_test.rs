use opensight_engine::{mpegts, wav, ws};

#[test]
fn wav_probe_basic() {
    // 48 kHz, stereo, 16-bit PCM, 1 second of data
    let data_len: u32 = 48000 * 2 * 2;
    let mut d = Vec::new();
    d.extend_from_slice(b"RIFF");
    d.extend_from_slice(&(36 + data_len).to_le_bytes());
    d.extend_from_slice(b"WAVE");
    d.extend_from_slice(b"fmt ");
    d.extend_from_slice(&16u32.to_le_bytes());
    d.extend_from_slice(&1u16.to_le_bytes()); // PCM
    d.extend_from_slice(&2u16.to_le_bytes()); // channels
    d.extend_from_slice(&48000u32.to_le_bytes());
    d.extend_from_slice(&(48000u32 * 4).to_le_bytes());
    d.extend_from_slice(&4u16.to_le_bytes());
    d.extend_from_slice(&16u16.to_le_bytes());
    d.extend_from_slice(b"data");
    d.extend_from_slice(&data_len.to_le_bytes());
    d.resize(d.len() + data_len as usize, 0);
    let info = wav::probe_wav(&d).unwrap();
    assert_eq!(info.channels, 2);
    assert_eq!(info.sample_rate, 48000);
    assert_eq!(info.bits_per_sample, 16);
    assert_eq!(info.duration_millis, 1000);
    assert!(wav::probe_wav(b"not a wav").is_err());
}

fn make_wav_ramp(seconds: u32) -> Vec<u8> {
    let sr = 48000u32;
    let ch = 2u16;
    let frames = sr * seconds;
    let data_len = frames * ch as u32 * 2;
    let mut d = Vec::new();
    d.extend_from_slice(b"RIFF");
    d.extend_from_slice(&(36 + data_len).to_le_bytes());
    d.extend_from_slice(b"WAVE");
    d.extend_from_slice(b"fmt ");
    d.extend_from_slice(&16u32.to_le_bytes());
    d.extend_from_slice(&1u16.to_le_bytes());
    d.extend_from_slice(&ch.to_le_bytes());
    d.extend_from_slice(&sr.to_le_bytes());
    d.extend_from_slice(&(sr * ch as u32 * 2).to_le_bytes());
    d.extend_from_slice(&(ch * 2).to_le_bytes());
    d.extend_from_slice(&16u16.to_le_bytes());
    d.extend_from_slice(b"data");
    d.extend_from_slice(&data_len.to_le_bytes());
    for i in 0..frames {
        let l = (i % 32000) as i16;
        let r = -l;
        d.extend_from_slice(&l.to_le_bytes());
        d.extend_from_slice(&r.to_le_bytes());
    }
    d
}

#[test]
fn wav_trim_slices_pcm() {
    let wav = make_wav_ramp(1);
    let trimmed = wav::trim_wav(&wav, 250, 750).unwrap();
    let info = wav::probe_wav(&trimmed).unwrap();
    assert_eq!(info.duration_millis, 500);
    assert_eq!(info.data_bytes, 48000 * 2 * 2 / 2); // 0.5 s stereo 16-bit
    // first frame of the trimmed file == original frame at 0.25 s (frame 12000)
    let orig_frame = 12000u32;
    let expected_l = (orig_frame % 32000) as i16;
    let first = &trimmed[trimmed.len() - info.data_bytes as usize..][..4];
    assert_eq!(i16::from_le_bytes([first[0], first[1]]), expected_l);
    assert_eq!(i16::from_le_bytes([first[2], first[3]]), -expected_l);
    // end 0 = to EOF
    let all = wav::trim_wav(&wav, 0, 0).unwrap();
    assert_eq!(wav::probe_wav(&all).unwrap().duration_millis, 1000);
    // invalid range
    assert!(wav::trim_wav(&wav, 800, 200).is_err());
    assert!(wav::trim_wav(&wav, 2000, 3000).is_err());
    assert!(wav::trim_wav(b"nope", 0, 100).is_err());
}

#[test]
fn ws_crypto_vectors() {
    // RFC 6455 §1.3 example
    assert_eq!(ws::accept_key("dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    assert_eq!(ws::base64_encode(b"Man"), "TWFu");
    assert_eq!(ws::base64_encode(b"Ma"), "TWE=");
    assert_eq!(ws::sha1(b"abc"), [0xa9, 0x99, 0x3e, 0x36, 0x47, 0x06, 0x81, 0x6a, 0xba, 0x3e, 0x25, 0x71, 0x78, 0x50, 0xc2, 0x6c, 0x9c, 0xd0, 0xd8, 0x9d]);
}

fn ts_packet(pid: u16, pusi: bool, payload: &[u8]) -> Vec<u8> {
    let mut p = vec![0x47u8];
    p.push(if pusi { 0x40 } else { 0 } | ((pid >> 8) as u8 & 0x1F));
    p.push((pid & 0xFF) as u8);
    p.push(0x10); // payload only
    p.extend_from_slice(payload);
    p.resize(188, 0xFF);
    p
}

#[test]
fn mpegts_probe_pat_pmt() {
    let mut data = Vec::new();
    // PAT: pointer 0, table_id 0, section_length 13, tsid, ver, sec, last, program 1 -> PID 0x100, CRC
    let pat: Vec<u8> = vec![0x00, 0x00, 0xB0, 0x0D, 0x00, 0x01, 0xC1, 0x00, 0x00, 0x00, 0x01, 0xE1, 0x00, 0, 0, 0, 0];
    data.extend(ts_packet(0, true, &pat));
    // PMT at 0x100: pointer 0, table_id 2, section_length 18, prog 1, ver, sec, last, PCR PID, prog info len 0,
    // stream 0x1B (H.264) pid 0x101, es info 0; stream 0x0F (AAC) pid 0x102, es info 0; CRC
    let pmt: Vec<u8> = vec![0x00, 0x02, 0xB0, 0x17, 0x00, 0x01, 0xC1, 0x00, 0x00, 0xE1, 0x01, 0xF0, 0x00,
                            0x1B, 0xE1, 0x01, 0xF0, 0x00, 0x0F, 0xE1, 0x02, 0xF0, 0x00, 0, 0, 0, 0];
    data.extend(ts_packet(0x100, true, &pmt));
    for _ in 0..4 { data.extend(ts_packet(0x101, false, &[0xAB; 100])); }
    let info = mpegts::probe_ts(&data).unwrap();
    assert_eq!(info.packets, 6);
    assert_eq!(info.programs, 1);
    assert_eq!(info.video_streams, 1);
    assert_eq!(info.audio_streams, 1);
    let mut bad = data.clone();
    bad[188 * 2] = 0;
    assert!(mpegts::probe_ts(&bad).is_err());
}
