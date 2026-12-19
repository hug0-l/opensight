//! OpenSight Engine: plain-text WebSocket command dispatcher.
//! Protocol: requests are plain text (case-insensitive; lowercased before matching),
//! replies are JSON strings (Switch Engine-class, native-verified in
//! cleanroom-spec/evidence/switch-engine-native-findings.md).
use serde_json::{json, Value};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

#[derive(Clone, Debug, Default)]
pub struct Track {
    pub kind: &'static str,
    pub label: String,
}

#[derive(Clone, Debug)]
pub struct VideoProps {
    pub encoded_width: u32,
    pub encoded_height: u32,
    pub display_width: u32,
    pub display_height: u32,
    pub crop_left: u32,
    pub crop_top: u32,
    pub crop_right: u32,
    pub crop_bottom: u32,
    pub frame_count: u64,
    pub duration_millis: u64,
    pub time_scale: u32,
}

impl Default for VideoProps {
    fn default() -> Self {
        Self {
            encoded_width: 1920,
            encoded_height: 1080,
            display_width: 1920,
            display_height: 1080,
            crop_left: 0,
            crop_top: 0,
            crop_right: 0,
            crop_bottom: 0,
            frame_count: 0,
            duration_millis: 0,
            time_scale: 30000,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Document {
    pub path: String,
    pub duration_millis: u64,
    pub video: VideoProps,
    pub audio: Vec<Track>,
    pub subtitles: Vec<Track>,
}

impl Document {
    pub fn new(path: impl Into<String>) -> Self {
        Self {
            path: path.into(),
            duration_millis: 0,
            video: VideoProps::default(),
            audio: Vec::new(),
            subtitles: Vec::new(),
        }
    }
    pub fn file_name(&self) -> String {
        self.path
            .rsplit(|c| c == '/' || c == '\\')
            .next()
            .unwrap_or(&self.path)
            .to_string()
    }
}

#[derive(Clone, Debug)]
pub struct Captions {
    pub enabled: bool,
    pub kind: String,
    pub channel: i64,
}

impl Default for Captions {
    fn default() -> Self {
        Self { enabled: false, kind: "CEA-608".into(), channel: 1 }
    }
}

#[derive(Clone, Debug)]
pub struct LicenseInfo {
    pub level_name: String,
    pub level_number: i64,
    pub effective_level_number: i64,
    pub restricted: bool,
    pub restriction_reason: String,
    pub restriction_url: String,
    pub support_plan: String,
    pub support_expiration_date: String,
    pub support_covers_this_release: bool,
    pub support_renewal_url: String,
}

impl Default for LicenseInfo {
    fn default() -> Self {
        Self {
            level_name: "OpenSight Community".into(),
            level_number: 1,
            effective_level_number: 1,
            restricted: false,
            restriction_reason: String::new(),
            restriction_url: String::new(),
            support_plan: "none".into(),
            support_expiration_date: String::new(),
            support_covers_this_release: false,
            support_renewal_url: String::new(),
        }
    }
}

pub struct Engine {
    document: Option<Document>,
    server_port: Option<u16>,
    pub image_requests: Vec<(String, String)>,
    pub streaming_audio: bool,
    pub streaming_meters: bool,
    pub loop_on: bool,
    pub loop_trim: bool,
    pub gutters: bool,
    pub captions: Captions,
    pub license: LicenseInfo,
    pub last_action: Option<String>,
}

impl Default for Engine {
    fn default() -> Self {
        Self::new()
    }
}

impl Engine {
    pub fn new() -> Self {
        Self {
            document: None,
            server_port: None,
            image_requests: Vec::new(),
            streaming_audio: false,
            streaming_meters: false,
            loop_on: false,
            loop_trim: false,
            gutters: false,
            captions: Captions::default(),
            license: LicenseInfo::default(),
            last_action: None,
        }
    }

    pub fn document(&self) -> Option<&Document> {
        self.document.as_ref()
    }
    pub fn document_mut(&mut self) -> Option<&mut Document> {
        self.document.as_mut()
    }
    pub fn set_document(&mut self, doc: Document) {
        self.document = Some(doc);
    }
    pub fn server_port(&self) -> Option<u16> {
        self.server_port
    }

    fn error(command: &str, message: &str) -> String {
        json!({"kind": "error", "command": command, "message": message}).to_string()
    }

    fn parse_uint(s: &str) -> Option<u32> {
        let s = s.trim();
        if !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()) {
            s.parse::<u32>().ok()
        } else {
            None
        }
    }

    /// Feed one WebSocket text message; get zero or more JSON reply strings.
    pub fn handle_text(&mut self, message: &str) -> Vec<String> {
        let cmd = message.to_lowercase();
        let mut out: Vec<String> = Vec::new();

        // ---- layer 1: exact dispatch ----
        match cmd.as_str() {
            "version" => {
                out.push(json!({
                    "kind": "version",
                    "version": VERSION,
                    "display version": format!("OpenSight {VERSION}"),
                    "major": 0, "minor": 1, "bugfix": 0, "revision": 0
                }).to_string());
                return out;
            }
            "inspect container" => {
                if let Some(d) = &self.document {
                    out.push(json!({
                        "kind": "container properties",
                        "path": d.path,
                        "file name": d.file_name(),
                        "size": 0,
                        "estimated duration": d.duration_millis,
                        "video track count": 1,
                        "audio track count": d.audio.len(),
                        "subtitle track count": d.subtitles.len(),
                        "license required": false
                    }).to_string());
                }
                return out;
            }
            "inspect video" => {
                if let Some(d) = &self.document {
                    let v = &d.video;
                    out.push(json!({
                        "kind": "video properties",
                        "encoded width": v.encoded_width,
                        "encoded height": v.encoded_height,
                        "duration in scale": v.duration_millis,
                        "duration": d.duration_millis,
                        "frame count": v.frame_count,
                        "time scale": v.time_scale,
                        "format": "", "subsampling": "", "colorspace": "",
                        "color primaries": "", "color matrix coefficients": "",
                        "color transfer characteristics": "", "language": "",
                        "frame rate and field order": "",
                        "crop left": v.crop_left, "crop right": v.crop_right,
                        "crop top": v.crop_top, "crop bottom": v.crop_bottom,
                        "crop width": v.encoded_width.saturating_sub(v.crop_left + v.crop_right),
                        "crop height": v.encoded_height.saturating_sub(v.crop_top + v.crop_bottom),
                        "resize width": v.display_width, "resize height": v.display_height,
                        "clean aperture": "", "pixel aspect ratio": "1:1",
                        "display width": v.display_width, "display height": v.display_height,
                        "license required": false, "dynamic range": "",
                        "mastering display primaries": "", "mastering display red primary": "",
                        "mastering display green primary": "", "mastering display blue primary": "",
                        "mastering display white point": "", "mastering display luminance": "",
                        "max content light level": 0, "max picture light level": 0,
                        "metadata": {}
                    }).to_string());
                }
                return out;
            }
            "send audio" => { self.streaming_audio = true; return out; }
            "stop audio" => { self.streaming_audio = false; return out; }
            "send meters" => { self.streaming_meters = true; return out; }
            "stop meters" => { self.streaming_meters = false; return out; }
            "stop server" => { self.server_port = None; return out; }
            "close window" => { self.server_port = None; self.document = None; return out; }
            "loop on" => { self.loop_on = true; return out; }
            "loop off" => { self.loop_on = false; return out; }
            "loop trim on" => { self.loop_trim = true; return out; }
            "loop trim off" => { self.loop_trim = false; return out; }
            "gutters on" => { self.gutters = true; return out; }
            "gutters off" => { self.gutters = false; return out; }
            "play" | "pause" | "reverse" | "slow forward" | "slow backward" | "j" | "k" | "l"
            | "step forward" | "step backward" | "skip forward 1" | "skip backward 1"
            | "skip forward 10" | "skip backward 10" | "next chapter" | "previous chapter"
            | "next flag" | "previous flag" | "jump to start" | "jump to end" => {
                self.last_action = Some(cmd.clone());
                return out;
            }
            _ => {}
        }

        if let Some(rest) = cmd.strip_prefix("inspect audio ") {
            match Self::parse_uint(rest) {
                Some(i) => {
                    if let Some(r) = self.inspect_track(true, i) { out.push(r); }
                }
                None => out.push(Self::error("inspect audio", "Invalid parameters.")),
            }
            return out;
        }
        if let Some(rest) = cmd.strip_prefix("inspect subtitle ") {
            match Self::parse_uint(rest) {
                Some(i) => {
                    if let Some(r) = self.inspect_track(false, i) { out.push(r); }
                }
                None => out.push(Self::error("inspect subtitle", "Invalid parameters.")),
            }
            return out;
        }
        if cmd.starts_with("start server ") {
            let raw_rest = message.trim();
            let raw_rest = &raw_rest["start server ".len()..];
            out.extend(self.start_server(raw_rest));
            return out;
        }
        if cmd.starts_with("license ") {
            out.extend(self.license_cmd(&cmd));
            return out;
        }
        if cmd.starts_with("captions ") {
            out.extend(self.captions_cmd(&cmd));
            return out;
        }
        if cmd.starts_with("video ") {
            self.video_cmd(&cmd);
            return out;
        }
        if let Some(rest) = cmd.strip_prefix("image at ") {
            if self.document.is_some() {
                for kind in ["index", "time", "timecode"] {
                    if let Some(v) = rest.strip_prefix(kind) {
                        if let Some(v) = v.strip_prefix(' ') {
                            let v = v.trim();
                            if !v.is_empty() {
                                self.image_requests.push((kind.to_string(), v.to_string()));
                            }
                        }
                    }
                }
            }
            return out;
        }
        // "add ..." / "remove ..." / "jump to ..." are handled by the player/document layer (no JSON).
        out
    }

    fn inspect_track(&self, audio: bool, index: u32) -> Option<String> {
        let kind = if audio { "audio" } else { "subtitle" };
        let cmd = format!("inspect {kind} {index}");
        let Some(d) = &self.document else {
            return Some(Self::error(&cmd, "No document is open."));
        };
        let tracks = if audio { &d.audio } else { &d.subtitles };
        if index as usize >= tracks.len() {
            return Some(Self::error(
                &cmd,
                &format!("Track index {index} is out of range. {} {kind} track(s) available.", tracks.len()),
            ));
        }
        let label = tracks[index as usize].label.clone();
        let v = if audio {
            json!({"kind": "audio properties", "index": index, "label": label,
                   "channels": [], "metadata": {}})
        } else {
            json!({"kind": "subtitle properties", "index": index, "label": label,
                   "type": "CEA-608", "metadata": {}})
        };
        Some(v.to_string())
    }

    fn license_cmd(&self, cmd: &str) -> Vec<String> {
        let mut out = Vec::new();
        if self.document.is_none() {
            return out;
        }
        if cmd == "license level" {
            let l = &self.license;
            out.push(json!({
                "kind": "license level",
                "level name": l.level_name, "level number": l.level_number,
                "effective level number": l.effective_level_number,
                "restricted": l.restricted, "restriction reason": l.restriction_reason,
                "restriction url": l.restriction_url, "support plan": l.support_plan,
                "support expiration date": l.support_expiration_date,
                "support covers this release": l.support_covers_this_release,
                "support renewal url": l.support_renewal_url
            }).to_string());
        } else if cmd.starts_with("license set") {
            out.push(Self::error(
                "license set",
                "Setting the license level through the Switch Engine API is no longer supported. Switch 6.0 and later must be purchased.",
            ));
        }
        out
    }

    fn captions_cmd(&mut self, cmd: &str) -> Vec<String> {
        let mut out = Vec::new();
        let rest = cmd.strip_prefix("captions ").unwrap_or("").trim();
        match rest {
            "settings" => out.push(json!({
                "kind": "captions settings", "enabled": self.captions.enabled,
                "type": self.captions.kind, "channel": self.captions.channel
            }).to_string()),
            "on" => self.captions.enabled = true,
            "off" => self.captions.enabled = false,
            _ => {
                if let Some(v) = rest.strip_prefix("cea-608 cc ") {
                    if let Some(n) = Self::parse_uint(v) {
                        self.captions.kind = "CEA-608".into();
                        self.captions.channel = n as i64 - 1;
                    }
                } else if let Some(v) = rest.strip_prefix("cea-708 service ") {
                    if let Some(n) = Self::parse_uint(v) {
                        self.captions.kind = "CEA-708".into();
                        self.captions.channel = n as i64 + 9;
                    }
                } else if let Some(v) = rest.strip_prefix("teletext page ") {
                    if let Some(n) = Self::parse_uint(v) {
                        self.captions.kind = "Teletext".into();
                        self.captions.channel = n as i64;
                    }
                }
            }
        }
        out
    }

    fn video_cmd(&mut self, cmd: &str) {
        if let Some(rest) = cmd.strip_prefix("video size ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() >= 2 {
                if let (Some(w), Some(h)) = (Self::parse_uint(parts[0]), Self::parse_uint(parts[1])) {
                    if let Some(d) = self.document.as_mut() {
                        d.video.display_width = w;
                        d.video.display_height = h;
                    }
                }
            }
        } else if let Some(rest) = cmd.strip_prefix("video crop ") {
            let parts: Vec<&str> = rest.split_whitespace().collect();
            if parts.len() == 4 {
                let vals: Vec<Option<u32>> = parts.iter().map(|p| Self::parse_uint(p)).collect();
                if vals.iter().all(|v| v.is_some()) {
                    if let Some(d) = self.document.as_mut() {
                        d.video.crop_left = vals[0].unwrap();
                        d.video.crop_top = vals[1].unwrap();
                        d.video.crop_right = vals[2].unwrap();
                        d.video.crop_bottom = vals[3].unwrap();
                    }
                }
            }
        } else if cmd.trim() == "video revert" {
            if let Some(d) = self.document.as_mut() {
                d.video.crop_left = 0;
                d.video.crop_top = 0;
                d.video.crop_right = 0;
                d.video.crop_bottom = 0;
            }
        }
    }

    fn start_server(&mut self, rest: &str) -> Vec<String> {
        let mut out = Vec::new();
        let parts: Vec<&str> = rest.split_whitespace().collect();
        let port = parts.first().and_then(|p| Self::parse_uint(p));
        let path = if parts.len() > 1 { parts[1..].join(" ") } else { String::new() };
        let (Some(port), true) = (port, !path.is_empty()) else {
            out.push(Self::error(
                "start server",
                "Invalid parameters. Expected: start server <port> <filepath>",
            ));
            return out;
        };
        let port16 = (port & 0xFFFF) as u16;
        if port16 <= 1023 || self.server_port == Some(port16) {
            out.push(Self::error(
                "start server",
                &format!("Port {port16} is already in use by a Switch Engine server."),
            ));
            return out;
        }
        if self.server_port.is_some() {
            return out; // a server already runs on this document: host logs the refusal
        }
        self.server_port = Some(port16);
        self.document = Some(Self::open_document(&path));
        out
    }

    /// Build a document from a file: real ISO-BMFF probe when possible, defaults otherwise.
    pub fn open_document(path: &str) -> Document {
        match std::fs::read(path) {
            Ok(bytes) => Self::document_from_bytes(path, &bytes),
            Err(_) => Document::new(path),
        }
    }

    /// Build a document from already-loaded file bytes (ISO-BMFF probe when possible).
    pub fn document_from_bytes(path: &str, bytes: &[u8]) -> Document {
        let mut doc = Document::new(path);
        if let Ok(info) = crate::mp4::probe_mp4(bytes) {
            doc.duration_millis = info.duration_millis;
            doc.video.duration_millis = info.duration_millis;
            doc.video.time_scale = info.timescale.max(1);
            if info.timescale > 0 {
                doc.video.frame_count = info.duration.saturating_mul(30000) / info.timescale as u64;
            }
            doc.audio = (0..info.audio_tracks)
                .map(|i| Track { kind: "audio", label: format!("Audio {}", i + 1) })
                .collect();
            doc.subtitles = (0..info.subtitle_tracks)
                .map(|i| Track { kind: "subtitle", label: format!("Subtitle {}", i + 1) })
                .collect();
        }
        doc
    }
}

/// Convenience: parse one reply string into a JSON value.
pub fn parse_reply(s: &str) -> Value {
    serde_json::from_str(s).unwrap_or(Value::Null)
}
