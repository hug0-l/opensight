//! Image header probes (PNG / JPEG / GIF / BMP) — std-only.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ImageInfo {
    pub format: &'static str,
    pub width: u32,
    pub height: u32,
}

pub fn probe_image(data: &[u8]) -> Result<ImageInfo, String> {
    // PNG
    if data.len() >= 24 && &data[0..8] == b"\x89PNG\r\n\x1a\n" && &data[12..16] == b"IHDR" {
        let w = u32::from_be_bytes([data[16], data[17], data[18], data[19]]);
        let h = u32::from_be_bytes([data[20], data[21], data[22], data[23]]);
        return Ok(ImageInfo { format: "PNG", width: w, height: h });
    }
    // GIF
    if data.len() >= 10 && (&data[0..6] == b"GIF87a" || &data[0..6] == b"GIF89a") {
        let w = u16::from_le_bytes([data[6], data[7]]) as u32;
        let h = u16::from_le_bytes([data[8], data[9]]) as u32;
        return Ok(ImageInfo { format: "GIF", width: w, height: h });
    }
    // BMP
    if data.len() >= 26 && &data[0..2] == b"BM" {
        let w = i32::from_le_bytes([data[18], data[19], data[20], data[21]]).unsigned_abs();
        let h = i32::from_le_bytes([data[22], data[23], data[24], data[25]]).unsigned_abs();
        return Ok(ImageInfo { format: "BMP", width: w, height: h });
    }
    // JPEG: scan markers for SOF0..SOF15 (excluding DHT/DAC/JPG)
    if data.len() >= 4 && data[0] == 0xFF && data[1] == 0xD8 {
        let mut i = 2usize;
        while i + 3 < data.len() {
            if data[i] != 0xFF { i += 1; continue; }
            let marker = data[i + 1];
            if marker == 0xD8 || marker == 0x01 || (0xD0..=0xD7).contains(&marker) { i += 2; continue; }
            if marker == 0xD9 { break; }
            if i + 3 >= data.len() { break; }
            let seg_len = u16::from_be_bytes([data[i + 2], data[i + 3]]) as usize;
            let is_sof = (0xC0..=0xCF).contains(&marker) && marker != 0xC4 && marker != 0xC8 && marker != 0xCC;
            if is_sof {
                if i + 8 >= data.len() { return Err("truncated SOF".into()); }
                let h = u16::from_be_bytes([data[i + 5], data[i + 6]]) as u32;
                let w = u16::from_be_bytes([data[i + 7], data[i + 8]]) as u32;
                return Ok(ImageInfo { format: "JPEG", width: w, height: h });
            }
            if seg_len < 2 { break; }
            i += 2 + seg_len;
        }
        return Err("JPEG SOF not found".into());
    }
    Err("not a supported image".into())
}
