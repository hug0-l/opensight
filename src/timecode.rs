//! SMPTE studio timecode helpers: HH:MM:SS:FF (non-drop) and HH:MM:SS;FF (drop-frame 29.97).
pub const FPS_2997: f64 = 30000.0 / 1001.0;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Timecode {
    pub hours: u32,
    pub minutes: u32,
    pub seconds: u32,
    pub frames: u32,
    pub drop_frame: bool,
}

fn nominal_fps(fps: f64) -> u32 {
    if (fps - 29.97).abs() < 0.02 {
        30
    } else if (fps - 59.94).abs() < 0.02 {
        60
    } else {
        fps.round().max(1.0) as u32
    }
}

impl Timecode {
    pub fn new(h: u32, m: u32, s: u32, f: u32) -> Self {
        Self { hours: h, minutes: m, seconds: s, frames: f, drop_frame: false }
    }

    /// Parse "HH:MM:SS:FF" (non-drop) or "HH:MM:SS;FF" (drop-frame).
    pub fn parse(text: &str) -> Result<Self, String> {
        let drop = text.contains(';');
        let norm = text.replace(';', ":");
        let parts: Vec<&str> = norm.split(':').collect();
        if parts.len() != 4 {
            return Err(format!("bad timecode '{text}': expected HH:MM:SS:FF"));
        }
        let p = |i: usize| parts[i].trim().parse::<u32>().map_err(|_| format!("bad timecode field in '{text}'"));
        let (h, m, s, f) = (p(0)?, p(1)?, p(2)?, p(3)?);
        if m > 59 || s > 59 || f > 59 {
            return Err(format!("timecode out of range: '{text}'"));
        }
        Ok(Self { hours: h, minutes: m, seconds: s, frames: f, drop_frame: drop })
    }

    pub fn format(&self, drop_frame: bool) -> String {
        let sep = if drop_frame { ';' } else { ':' };
        format!("{:02}:{:02}:{:02}{}{:02}", self.hours, self.minutes, self.seconds, sep, self.frames)
    }

    /// Absolute frame count for a given fps. Drop-frame arithmetic follows SMPTE 12M
    /// (2 frame numbers dropped per minute except every 10th minute for 29.97; 4 for 59.94).
    pub fn to_frame_number(&self, fps: f64) -> u64 {
        let nf = nominal_fps(fps);
        let total_minutes = self.hours as u64 * 60 + self.minutes as u64;
        let base = ((self.hours as u64 * 3600 + self.minutes as u64 * 60 + self.seconds as u64) * nf as u64) + self.frames as u64;
        if self.drop_frame && (nf == 30 || nf == 60) {
            let dropped_per_min = if nf == 30 { 2 } else { 4 };
            base - dropped_per_min * (total_minutes - total_minutes / 10)
        } else {
            base
        }
    }

    pub fn from_frame_number(mut n: u64, fps: f64, drop_frame: bool) -> Self {
        let nf = nominal_fps(fps) as u64;
        if drop_frame && (nf == 30 || nf == 60) {
            let dropped_per_min = if nf == 30 { 2 } else { 4 };
            let frames_per_10min = nf * 600 - dropped_per_min * 9;
            let frames_per_min = nf * 60 - dropped_per_min;
            let d = n / frames_per_10min;
            let m = n % frames_per_10min;
            n += dropped_per_min * 9 * d + if m > dropped_per_min { dropped_per_min * ((m - dropped_per_min) / frames_per_min) } else { 0 };
        }
        let f = (n % nf) as u32;
        let total_secs = n / nf;
        let s = (total_secs % 60) as u32;
        let m = ((total_secs / 60) % 60) as u32;
        let h = (total_secs / 3600) as u32;
        Self { hours: h, minutes: m, seconds: s, frames: f, drop_frame }
    }
}

impl std::fmt::Display for Timecode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.format(self.drop_frame))
    }
}
