//! SW-03 URL handling: action parsing plus URL -> XML task conversion and dispatch.
//!
//! [`parse_uri`] keeps the small CLI action model (`open` / `license` / `unknown`).
//! [`to_xml_task`] implements the native-compatible XML task schema:
//! - `switch://open?...`    -> `<open file="..." .../>`
//! - `switch://close?...`   -> `<close file="..."/>`
//! - `switch://server?...`  -> `<server port="..." file="..."/>`
//! - `switch://license?...` / `switch-license://<payload>` -> `<license serialNumber="..."/>`
//!
//! Query parameter names are lowercased (values are percent-decoded, case preserved),
//! known schema attributes are emitted in canonical order, and attribute values are
//! XML-escaped. Unknown schemes/verbs or invalid/missing required attributes yield `None`.
use crate::Engine;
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

// ---- SW-03: URL -> XML task schema -------------------------------------------

/// One parsed XML task: root element name and ordered attributes.
#[derive(Debug, Clone, PartialEq, Eq)]
struct XmlTask {
    root: &'static str,
    attributes: Vec<(String, String)>,
}

impl XmlTask {
    fn attr(&self, name: &str) -> Option<&str> {
        self.attributes
            .iter()
            .find(|(k, _)| k == name)
            .map(|(_, v)| v.as_str())
    }

    fn to_xml(&self) -> String {
        let mut out = String::new();
        out.push('<');
        out.push_str(self.root);
        for (name, value) in &self.attributes {
            out.push(' ');
            out.push_str(name);
            out.push_str("=\"");
            out.push_str(&xml_escape_attr(value));
            out.push('"');
        }
        out.push_str("/>");
        out
    }
}

/// Escape a value for use inside a double-quoted XML attribute.
fn xml_escape_attr(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

/// Parse a URL query into percent-decoded `(lowercased key, value)` pairs.
/// Keys are lowercased like the original URL parser; values keep their case.
/// A later duplicate key replaces the earlier value; pairs without `=` are skipped.
fn parse_query_pairs(query: &str) -> Vec<(String, String)> {
    let mut pairs: Vec<(String, String)> = Vec::new();
    for pair in query.split('&') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        let key = percent_decode(key).to_ascii_lowercase();
        if key.is_empty() {
            continue;
        }
        let value = percent_decode(value);
        if let Some(existing) = pairs.iter_mut().find(|(k, _)| *k == key) {
            existing.1 = value;
        } else {
            pairs.push((key, value));
        }
    }
    pairs
}

fn query_value<'a>(pairs: &'a [(String, String)], key: &str) -> Option<&'a str> {
    pairs.iter().find(|(k, _)| k == key).map(|(_, v)| v.as_str())
}

fn required_value(pairs: &[(String, String)], key: &str) -> Option<String> {
    query_value(pairs, key)
        .filter(|v| !v.is_empty())
        .map(str::to_string)
}

fn valid_port(value: &str) -> bool {
    !value.is_empty() && value.bytes().all(|b| b.is_ascii_digit()) && value.parse::<u16>().is_ok()
}

fn valid_double(value: &str) -> bool {
    value.parse::<f64>().map(|v| v.is_finite()).unwrap_or(false)
}

fn valid_int(value: &str) -> bool {
    value.parse::<i64>().is_ok()
}

fn parse_xml_task(uri: &str) -> Option<XmlTask> {
    let trimmed = uri.trim();
    if trimmed.is_empty() {
        return None;
    }
    let lower = trimmed.to_ascii_lowercase();
    if lower.starts_with(LICENSE_PREFIX) {
        return parse_license_scheme(&trimmed[LICENSE_PREFIX.len()..]);
    }
    if !lower.starts_with(OPEN_PREFIX) {
        return None;
    }
    let rest = &trimmed[OPEN_PREFIX.len()..];
    let (verb_raw, query) = rest.split_once('?').unwrap_or((rest, ""));
    let verb_lower = verb_raw.to_ascii_lowercase();
    // Native URL parser erases from the first '/' in the command (trailing path/slash).
    let verb = verb_lower.split('/').next().unwrap_or("");
    let pairs = parse_query_pairs(query);
    match verb {
        "open" => {
            let file = required_value(&pairs, "file")?;
            let mut attributes = vec![("file".to_string(), file)];
            for key in ["jumptotime", "jumptotimecode", "timecodesource", "jumptoframe"] {
                let Some(value) = query_value(&pairs, key) else {
                    continue;
                };
                if value.is_empty() {
                    continue;
                }
                match key {
                    "jumptotime" if !valid_double(value) => return None,
                    "jumptoframe" if !valid_int(value) => return None,
                    _ => {}
                }
                attributes.push((key.to_string(), value.to_string()));
            }
            Some(XmlTask { root: "open", attributes })
        }
        "close" => {
            let file = required_value(&pairs, "file")?;
            Some(XmlTask {
                root: "close",
                attributes: vec![("file".to_string(), file)],
            })
        }
        "server" => {
            let port = required_value(&pairs, "port")?;
            if !valid_port(&port) {
                return None;
            }
            let file = required_value(&pairs, "file")?;
            Some(XmlTask {
                root: "server",
                attributes: vec![("port".to_string(), port), ("file".to_string(), file)],
            })
        }
        "license" => {
            // URL keys are lowercased; the task schema attribute is camelCase.
            let serial = required_value(&pairs, "serialnumber")?;
            Some(XmlTask {
                root: "license",
                attributes: vec![("serialNumber".to_string(), serial)],
            })
        }
        _ => None,
    }
}

fn parse_license_scheme(rest: &str) -> Option<XmlTask> {
    let (payload_part, query) = rest.split_once('?').map_or((rest, None), |(p, q)| (p, Some(q)));
    let serial = match query {
        Some(q) => required_value(&parse_query_pairs(q), "serialnumber")?,
        None => percent_decode(payload_part),
    };
    if serial.is_empty() {
        return None;
    }
    Some(XmlTask {
        root: "license",
        attributes: vec![("serialNumber".to_string(), serial)],
    })
}

/// Convert a `switch://` or `switch-license://` URL into the SW-03 XML task schema.
/// Returns `None` for unknown schemes/verbs or invalid/missing required attributes.
pub fn to_xml_task(uri: &str) -> Option<String> {
    parse_xml_task(uri).map(|task| task.to_xml())
}

/// Parse `uri` as an XML task and dispatch it onto `engine`, mapping onto existing
/// Engine text commands where they exist:
/// - `open`    -> opens the document in the engine (`Engine::open_document`);
/// - `close`   -> `close window`;
/// - `server`  -> `start server <port> <file>`;
/// - `license` -> `license set <serialNumber>`.
///
/// Returns the Engine's JSON reply strings (possibly empty), or an error string
/// when the URI does not describe a valid task.
pub fn dispatch_task(engine: &mut Engine, uri: &str) -> Result<Vec<String>, String> {
    let task = parse_xml_task(uri).ok_or_else(|| "unsupported URI or invalid task".to_string())?;
    match task.root {
        "open" => {
            let file = task
                .attr("file")
                .ok_or_else(|| "missing file attribute".to_string())?;
            engine.set_document(Engine::open_document(file));
            Ok(Vec::new())
        }
        "close" => Ok(engine.handle_text("close window")),
        "server" => {
            let port = task
                .attr("port")
                .ok_or_else(|| "missing port attribute".to_string())?;
            let file = task
                .attr("file")
                .ok_or_else(|| "missing file attribute".to_string())?;
            Ok(engine.handle_text(&format!("start server {port} {file}")))
        }
        "license" => {
            let serial = task
                .attr("serialNumber")
                .ok_or_else(|| "missing serialNumber attribute".to_string())?;
            Ok(engine.handle_text(&format!("license set {serial}")))
        }
        _ => Err("unsupported".to_string()),
    }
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

    #[test]
    fn xml_task_open_close_server_license() {
        assert_eq!(
            to_xml_task("switch://open?file=C%3A%5CMedia%5Cclip%201.mp4").as_deref(),
            Some(r#"<open file="C:\Media\clip 1.mp4"/>"#)
        );
        assert_eq!(
            to_xml_task("switch://open?file=clip.mov&jumptotime=12.5&jumptotimecode=01%3A00%3A00%3A00&timecodesource=Media&jumptoframe=300").as_deref(),
            Some(r#"<open file="clip.mov" jumptotime="12.5" jumptotimecode="01:00:00:00" timecodesource="Media" jumptoframe="300"/>"#)
        );
        assert_eq!(
            to_xml_task("switch://close?file=%2Ftmp%2Fa.mov").as_deref(),
            Some(r#"<close file="/tmp/a.mov"/>"#)
        );
        assert_eq!(
            to_xml_task("switch://server?file=C%3A%5Cmedia%5Cclip.mp4&port=8765").as_deref(),
            Some(r#"<server port="8765" file="C:\media\clip.mp4"/>"#)
        );
        assert_eq!(
            to_xml_task("switch-license://activate").as_deref(),
            Some(r#"<license serialNumber="activate"/>"#)
        );
        assert_eq!(
            to_xml_task("switch://license?serialNumber=ABC-123").as_deref(),
            Some(r#"<license serialNumber="ABC-123"/>"#)
        );
    }

    #[test]
    fn xml_task_lowercases_attribute_names_and_escapes_values() {
        assert_eq!(
            to_xml_task("SWITCH://OPEN?FILE=Clip.MP4&JUMPTOTIME=1.5&TimecodeSource=Media&UNKNOWN=ignored").as_deref(),
            Some(r#"<open file="Clip.MP4" jumptotime="1.5" timecodesource="Media"/>"#)
        );
        assert_eq!(
            to_xml_task("switch://open?file=A%26B%22C%3CD%3EE%27F.mp4").as_deref(),
            Some(r#"<open file="A&amp;B&quot;C&lt;D&gt;E&apos;F.mp4"/>"#)
        );
        // trailing slash / path after the verb is removed, case-insensitive scheme
        assert_eq!(
            to_xml_task("  SWITCH://Open/extra?file=a.mp4  ").as_deref(),
            Some(r#"<open file="a.mp4"/>"#)
        );
        assert_eq!(
            to_xml_task("SWITCH-LICENSE://Ser%20123").as_deref(),
            Some(r#"<license serialNumber="Ser 123"/>"#)
        );
        assert_eq!(
            to_xml_task("switch-license://ignored?serialNumber=Q%26R").as_deref(),
            Some(r#"<license serialNumber="Q&amp;R"/>"#)
        );
    }

    #[test]
    fn xml_task_invalid_scheme_verb_and_attributes_are_none() {
        for bad in [
            "",
            "   ",
            "https://example.com/open?file=x",
            "switch://other?file=x",
            "switch://open",
            "switch://open?file=",
            "switch://open?other=1",
            "switch://open?file=x&jumptotime=abc",
            "switch://open?file=x&jumptoframe=abc",
            "switch://close",
            "switch://close?file=",
            "switch://server?port=8765",
            "switch://server?file=x",
            "switch://server?port=abc&file=x",
            "switch://server?port=70000&file=x",
            "switch://license",
            "switch://license?serialNumber=",
            "switch-license://",
            "switch-license://activate?topic=x",
            "not a uri",
        ] {
            assert_eq!(to_xml_task(bad), None, "input: {bad:?}");
        }
    }

    #[test]
    fn dispatch_task_maps_to_engine() {
        let mut eng = Engine::new();
        // license without a document is silent in the Engine
        assert_eq!(dispatch_task(&mut eng, "switch-license://activate"), Ok(Vec::new()));

        assert_eq!(
            dispatch_task(&mut eng, "switch://open?file=C%3A%5Cmedia%5Cclip.mp4"),
            Ok(Vec::new())
        );
        assert_eq!(eng.document().map(|d| d.path.as_str()), Some("C:\\media\\clip.mp4"));

        // with a document open the Engine's deprecated `license set` reply is returned
        let replies = dispatch_task(&mut eng, "switch-license://activate").unwrap();
        assert_eq!(replies.len(), 1);
        let v: Value = serde_json::from_str(&replies[0]).unwrap();
        assert_eq!(v["kind"], "error");
        assert_eq!(v["command"], "license set");

        // server task maps to `start server <port> <file>`
        assert_eq!(
            dispatch_task(&mut eng, "switch://server?port=8765&file=C%3A%5Cmedia%5Cclip.mp4"),
            Ok(Vec::new())
        );
        assert_eq!(eng.server_port(), Some(8765));
        let replies = dispatch_task(&mut eng, "switch://server?port=8765&file=other.mp4").unwrap();
        let v: Value = serde_json::from_str(&replies[0]).unwrap();
        assert_eq!(v["kind"], "error");
        assert_eq!(v["command"], "start server");

        // close task maps to `close window`
        assert_eq!(dispatch_task(&mut eng, "switch://close?file=clip.mp4"), Ok(Vec::new()));
        assert!(eng.document().is_none());
        assert_eq!(eng.server_port(), None);

        assert!(dispatch_task(&mut eng, "https://example.com").is_err());
    }
}
