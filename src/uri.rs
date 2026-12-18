//! SW-03 URL handling decision.
//!
//! Clean-room choice: no XML task schema. Accept
//! - `switch://open?file=<urlencoded path>` -> [`UriAction::Open`] with the decoded path;
//! - `switch-license://…` -> [`UriAction::License`] (opens OpenSight's own licence UI);
//! - anything else -> [`UriAction::Unknown`], which callers ignore harmlessly.
use serde_json::{json, Value};

pub const OPEN_PREFIX: &str = "switch://";
pub const LICENSE_PREFIX: &str = "switch-license://";

/// Parsed action for a command-line / protocol URL.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UriAction {
    Open { file: String },
    License,
    Unknown,
}

impl UriAction {
    pub fn action_name(&self) -> &'static str {
        match self {
            UriAction::Open { .. } => "open",
            UriAction::License => "license",
            UriAction::Unknown => "unknown",
        }
    }

    /// JSON representation printed by the CLI.
    pub fn to_json(&self) -> Value {
        match self {
            UriAction::Open { file } => json!({"action": "open", "file": file}),
            UriAction::License => json!({"action": "license"}),
            UriAction::Unknown => json!({"action": "unknown"}),
        }
    }
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Percent-decode a URI component (`%XX` -> byte). Invalid escapes are kept verbatim;
/// `+` is left as a literal plus (file paths may contain it). Invalid UTF-8 is replaced.
pub fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0usize;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(hi), Some(lo)) = (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                out.push((hi << 4) | lo);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_open(rest: &str) -> UriAction {
    let Some((verb, query)) = rest.split_once('?') else {
        return UriAction::Unknown;
    };
    if !verb.eq_ignore_ascii_case("open") {
        return UriAction::Unknown;
    }
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        if key.eq_ignore_ascii_case("file") {
            let decoded = percent_decode(value);
            if decoded.is_empty() {
                return UriAction::Unknown;
            }
            return UriAction::Open { file: decoded };
        }
    }
    UriAction::Unknown
}

/// Parse a protocol URI into an action. Scheme and verb are matched case-insensitively.
pub fn parse_uri(uri: &str) -> UriAction {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return UriAction::Unknown;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with(LICENSE_PREFIX) {
        return UriAction::License;
    }
    if lower.starts_with(OPEN_PREFIX) {
        return parse_open(&trimmed[OPEN_PREFIX.len()..]);
    }
    UriAction::Unknown
}

/// Alias for [`parse_uri`] (dispatch point for protocol URL events).
pub fn dispatch(uri: &str) -> UriAction {
    parse_uri(uri)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn percent_decode_handles_escapes_and_unicode() {
        assert_eq!(percent_decode("C%3a%5CUsers%5Cmy%20file%201.mp4"), "C:\\Users\\my file 1.mp4");
        assert_eq!(percent_decode("a+b"), "a+b");
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87.mov"), "中文.mov");
        // malformed escapes stay verbatim
        assert_eq!(percent_decode("100%ZZ%2"), "100%ZZ%2");
        assert_eq!(percent_decode("%"), "%");
        assert_eq!(percent_decode("plain"), "plain");
    }

    #[test]
    fn open_uri_percent_decodes_file() {
        assert_eq!(
            parse_uri("switch://open?file=C%3A%5CMedia%5Cclip%201.mp4"),
            UriAction::Open { file: "C:\\Media\\clip 1.mp4".into() }
        );
        assert_eq!(
            dispatch("SWITCH://OPEN?file=%2Ftmp%2Fa+b.mov"),
            UriAction::Open { file: "/tmp/a+b.mov".into() }
        );
        // extra query parameters are ignored; file need not be first
        assert_eq!(
            parse_uri("switch://open?foo=1&file=clip.mkv&bar=2"),
            UriAction::Open { file: "clip.mkv".into() }
        );
    }

    #[test]
    fn license_and_unknown_uris() {
        assert_eq!(parse_uri("switch-license://activate"), UriAction::License);
        assert_eq!(dispatch("SWITCH-LICENSE://anything?x=1"), UriAction::License);
        for bad in [
            "",
            "   ",
            "https://example.com/open?file=x",
            "switch://other?file=x",
            "switch://open",
            "switch://open?file=",
            "switch://open?file",
            "switch://open?foo=1",
            "switch-license:no-slashes",
            "wirecast://open?file=x",
        ] {
            assert_eq!(parse_uri(bad), UriAction::Unknown, "input: {bad:?}");
            assert_eq!(dispatch(bad), UriAction::Unknown, "input: {bad:?}");
        }
    }

    #[test]
    fn action_json_shapes() {
        assert_eq!(
            UriAction::Open { file: "C:\\a b.mp4".into() }.to_json(),
            json!({"action": "open", "file": "C:\\a b.mp4"})
        );
        assert_eq!(UriAction::License.to_json(), json!({"action": "license"}));
        assert_eq!(UriAction::Unknown.to_json(), json!({"action": "unknown"}));
        assert_eq!(UriAction::Open { file: String::new() }.action_name(), "open");
        assert_eq!(UriAction::License.action_name(), "license");
        assert_eq!(UriAction::Unknown.action_name(), "unknown");
    }
}
