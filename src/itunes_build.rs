//! iTunes Store Package (`.itmsp`) builder: package-name sanitizer/validator, a
//! std-only MD5 implementation, and `metadata.xml` generation with asset copying.
//!
//! Recovered behaviours (impl study §2.3):
//! * Package name sanitizer: characters outside `[A-Za-z0-9_]` become `_`, leading
//!   underscores are stripped, and short names are padded with `0` to length 6.
//!   A name is valid when it is already equal to its sanitized form, is at least 6
//!   characters long and does not start with `_`.
//! * Package folder suffix is `itmsp`, containing `metadata.xml` plus the copied
//!   data files referenced by `<data_file role="...">`.
//! * Metadata uses package version `film5.2` and namespace
//!   `http://apple.com/itunes/importer`, normalises locale `_` to `-`, defaults the
//!   asset territory to `WW`, and records each file's size and MD5 checksum.
//! * XML comment header carries the generator/version line.
//! * Assets record type (`full`/`preview`), territory, locale, data-file role,
//!   crop attributes (`crop.left/right/top/bottom`), accessibility info for full
//!   assets (`accessibility role="captions"` + reason code, image.* attributes),
//!   optional `program.start.timecode` for additional files.
//! * Chapters carry `timecode_format` strings from the recovered enum table
//!   (`30/999 1000/nonDrop`, `30/999 1000/dropNTSC`, `24/999 1000/nonDrop`,
//!   `25/1 1/nonDrop`), per-chapter start time, localized titles, and optional
//!   chapter artwork hashed with MD5 and copied into the package.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub const PACKAGE_VERSION: &str = "film5.2";
pub const PACKAGE_NAMESPACE: &str = "http://apple.com/itunes/importer";
pub const PACKAGE_SUFFIX: &str = "itmsp";

/// Recovered `TitleTimecodeType` -> chapters timecode-format strings.
pub const TIMECODE_FORMATS: [&str; 4] = [
    "30/999 1000/nonDrop",
    "30/999 1000/dropNTSC",
    "24/999 1000/nonDrop",
    "25/1 1/nonDrop",
];

/// Resolve a caller-supplied timecode format (exact recovered string or a short
/// alias) to the exact timecode-format string.
pub fn resolve_timecode_format(raw: &str) -> Option<&'static str> {
    let norm: String = raw
        .trim()
        .chars()
        .filter(|c| !c.is_whitespace())
        .flat_map(|c| c.to_lowercase())
        .collect();
    match norm.as_str() {
        "30/9991000/nondrop" | "30nondrop" | "30ndf" | "nondrop30" | "nondrop" => Some(TIMECODE_FORMATS[0]),
        "30/9991000/dropntsc" | "30dropntsc" | "30df" | "dropntsc" | "29.97drop" => Some(TIMECODE_FORMATS[1]),
        "24/9991000/nondrop" | "24nondrop" | "24ndf" | "nondrop24" => Some(TIMECODE_FORMATS[2]),
        "25/11/nondrop" | "25nondrop" | "25ndf" | "nondrop25" => Some(TIMECODE_FORMATS[3]),
        _ => None,
    }
}

/// Sanitize a package name per the recovered algorithm.
pub fn sanitize_package_name(input: &str) -> String {
    let mut out = String::with_capacity(input.len().max(6));
    for ch in input.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    while out.starts_with('_') {
        out.remove(0);
    }
    while out.len() < 6 {
        out.push('0');
    }
    out
}

/// A package name is valid when sanitize(name) == name, length >= 6, and it does
/// not start with `_`.
pub fn is_valid_package_name(input: &str) -> bool {
    input.len() >= 6
        && !input.starts_with('_')
        && input
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_')
        && sanitize_package_name(input) == input
}

/// Pure-Rust MD5 (RFC 1321) used for the `<checksum type="md5">` value.
pub fn md5_hex(data: &[u8]) -> String {
    const S: [u32; 64] = [
        7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 7, 12, 17, 22, 5, 9, 14, 20, 5, 9, 14, 20,
        5, 9, 14, 20, 5, 9, 14, 20, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 4, 11, 16, 23, 6,
        10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21, 6, 10, 15, 21,
    ];
    const K: [u32; 64] = [
        0xd76aa478, 0xe8c7b756, 0x242070db, 0xc1bdceee, 0xf57c0faf, 0x4787c62a, 0xa8304613,
        0xfd469501, 0x698098d8, 0x8b44f7af, 0xffff5bb1, 0x895cd7be, 0x6b901122, 0xfd987193,
        0xa679438e, 0x49b40821, 0xf61e2562, 0xc040b340, 0x265e5a51, 0xe9b6c7aa, 0xd62f105d,
        0x02441453, 0xd8a1e681, 0xe7d3fbc8, 0x21e1cde6, 0xc33707d6, 0xf4d50d87, 0x455a14ed,
        0xa9e3e905, 0xfcefa3f8, 0x676f02d9, 0x8d2a4c8a, 0xfffa3942, 0x8771f681, 0x6d9d6122,
        0xfde5380c, 0xa4beea44, 0x4bdecfa9, 0xf6bb4b60, 0xbebfbc70, 0x289b7ec6, 0xeaa127fa,
        0xd4ef3085, 0x04881d05, 0xd9d4d039, 0xe6db99e5, 0x1fa27cf8, 0xc4ac5665, 0xf4292244,
        0x432aff97, 0xab9423a7, 0xfc93a039, 0x655b59c3, 0x8f0ccc92, 0xffeff47d, 0x85845dd1,
        0x6fa87e4f, 0xfe2ce6e0, 0xa3014314, 0x4e0811a1, 0xf7537e82, 0xbd3af235, 0x2ad7d2bb,
        0xeb86d391,
    ];
    let mut msg = data.to_vec();
    let bit_len = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_le_bytes());
    let (mut a0, mut b0, mut c0, mut d0) =
        (0x67452301u32, 0xefcdab89u32, 0x98badcfeu32, 0x10325476u32);
    for chunk in msg.chunks_exact(64) {
        let mut m = [0u32; 16];
        for (i, w) in chunk.chunks_exact(4).enumerate() {
            m[i] = u32::from_le_bytes([w[0], w[1], w[2], w[3]]);
        }
        let (mut a, mut b, mut c, mut d) = (a0, b0, c0, d0);
        for i in 0..64 {
            let (f, g) = match i {
                0..=15 => ((b & c) | (!b & d), i),
                16..=31 => ((d & b) | (!d & c), (5 * i + 1) % 16),
                32..=47 => (b ^ c ^ d, (3 * i + 5) % 16),
                _ => (c ^ (b | !d), (7 * i) % 16),
            };
            let f = f.wrapping_add(a).wrapping_add(K[i]).wrapping_add(m[g]);
            a = d;
            d = c;
            c = b;
            b = b.wrapping_add(f.rotate_left(S[i]));
        }
        a0 = a0.wrapping_add(a);
        b0 = b0.wrapping_add(b);
        c0 = c0.wrapping_add(c);
        d0 = d0.wrapping_add(d);
    }
    let mut out = String::with_capacity(32);
    for word in [a0, b0, c0, d0] {
        for byte in word.to_le_bytes() {
            out.push_str(&format!("{byte:02x}"));
        }
    }
    out
}

/// MD5 of an existing file, mirroring `CreateHashForFilePath` diagnostics.
pub fn hash_file(path: &Path) -> Result<String, String> {
    let data = std::fs::read(path).map_err(|_| format!("Cannot open {}", path.display()))?;
    if data.is_empty() {
        return Err(format!("CreateHashForFilePath: Fail file size 0 for {}", path.display()));
    }
    Ok(md5_hex(&data))
}

fn xml_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

fn normalize_locale(locale: &str) -> String {
    locale.trim().replace('_', "-")
}

fn sanitize_xml_comment(s: &str) -> String {
    s.replace("--", "- -").replace('>', "&gt;")
}

/// Resolve and validate an asset territory: empty -> `WW`, 2 chars as-is, longer
/// territories require extraction (not available statically -> recovered error).
pub fn resolve_territory(raw: Option<&str>) -> Result<String, String> {
    let t = raw.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("WW");
    if t.len() <= 2 {
        Ok(t.to_string())
    } else {
        Err("Unable to extract territory code.".into())
    }
}

fn value_to_attr_text(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

/// Build an `.itmsp` package directory from a JSON spec.
///
/// Spec fields: `name` (required), `provider` (required), `locale` (required),
/// optional `out_dir` (default `./itunes`), `title`, `title_locale`, `comment`,
/// `vendor_id`, `chapters` and `timecode_format`; `assets` array of
/// `{type: "full"|"preview", path, territory?, locale?, role?,
///   crop?: "..." | {left,top,right,bottom},
///   program_start_timecode?, accessibility?: {captions_available?,
///   reason_code?, textless_master?, burned_subtitles_locale?,
///   burned_forced_narrative_locale?}}`.
///
/// Chapter fields: `{start_time, title, locale?, image?}`.
pub fn build_package(spec: &Value, default_out: &Path) -> Result<Value, String> {
    let obj = spec.as_object().ok_or("spec must be a JSON object")?;
    let raw_name = obj
        .get("name")
        .and_then(Value::as_str)
        .ok_or("spec.name is required")?;
    if !is_valid_package_name(raw_name) {
        return Err(format!(
            "package name '{raw_name}' is invalid (sanitized: '{}')",
            sanitize_package_name(raw_name)
        ));
    }
    let provider = obj
        .get("provider")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .ok_or("spec.provider is required")?;
    let locale = normalize_locale(
        obj.get("locale")
            .and_then(Value::as_str)
            .filter(|s| !s.trim().is_empty())
            .ok_or("spec.locale is required")?,
    );
    let title_locale = obj
        .get("title_locale")
        .and_then(Value::as_str)
        .map(normalize_locale)
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| locale.clone());
    let assets = obj
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("spec.assets must be an array")?;
    if assets.is_empty() {
        return Err("spec.assets must contain at least one asset".into());
    }
    // Validate the timecode format before creating any files.
    let timecode_format = match obj.get("timecode_format") {
        None | Some(Value::Null) => TIMECODE_FORMATS[0],
        Some(Value::String(s)) => {
            resolve_timecode_format(s).ok_or("Invalid time code type encountered.")?
        }
        Some(Value::Number(n)) => {
            let idx = n.as_u64().filter(|i| *i < TIMECODE_FORMATS.len() as u64).ok_or("Invalid time code type encountered.")? as usize;
            TIMECODE_FORMATS[idx]
        }
        _ => return Err("Invalid time code type encountered.".into()),
    };
    let out_root = match obj.get("out_dir").and_then(Value::as_str) {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir.trim()),
        _ => default_out.to_path_buf(),
    };
    let package_name = format!("{raw_name}.{PACKAGE_SUFFIX}");
    let package_dir = out_root.join(&package_name);
    std::fs::create_dir_all(&package_dir).map_err(|e| format!("create {}: {e}", package_dir.display()))?;

    let mut warnings: Vec<String> = Vec::new();
    let mut asset_xml = String::new();
    let mut asset_report = Vec::new();
    for (i, asset) in assets.iter().enumerate() {
        let a = asset
            .as_object()
            .ok_or_else(|| format!("assets[{i}] must be an object"))?;
        let kind = a.get("type").and_then(Value::as_str).unwrap_or("full");
        if kind != "full" && kind != "preview" {
            return Err(format!("assets[{i}].type must be 'full' or 'preview'"));
        }
        let src = a
            .get("path")
            .and_then(Value::as_str)
            .ok_or_else(|| format!("assets[{i}].path is required"))?;
        let src_path = Path::new(src);
        let bytes = std::fs::read(src_path)
            .map_err(|e| format!("assets[{i}] cannot read '{src}': {e}"))?;
        let file_name = src_path
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or_else(|| format!("assets[{i}].path has no file name"))?
            .to_string();
        let territory = resolve_territory(a.get("territory").and_then(Value::as_str))?;
        let asset_locale = normalize_locale(
            a.get("locale")
                .and_then(Value::as_str)
                .filter(|s| !s.trim().is_empty())
                .unwrap_or(&locale),
        );
        let role = a.get("role").and_then(Value::as_str).unwrap_or("source");
        let md5 = md5_hex(&bytes);
        let dest = package_dir.join(&file_name);
        std::fs::write(&dest, &bytes).map_err(|e| format!("write {}: {e}", dest.display()))?;

        let mut attrs: Vec<(String, String)> = Vec::new();
        match a.get("crop") {
            Some(Value::String(crop)) if !crop.trim().is_empty() => {
                // Legacy single crop attribute kept for compatibility.
                attrs.push(("_crop_attr".into(), crop.trim().to_string()));
            }
            Some(Value::Object(crop)) => {
                for key in ["left", "right", "top", "bottom"] {
                    if let Some(v) = crop.get(key).and_then(value_to_attr_text) {
                        attrs.push((format!("crop.{key}"), v));
                    }
                }
            }
            _ => {}
        }
        if let Some(tc) = a.get("program_start_timecode").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
            attrs.push(("program.start.timecode".into(), tc.trim().to_string()));
        }
        if kind == "full" {
            let acc = a.get("accessibility").and_then(Value::as_object);
            let captions_available = acc
                .and_then(|o| o.get("captions_available"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let reason = acc
                .and_then(|o| o.get("reason_code"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let textless = acc
                .and_then(|o| o.get("textless_master"))
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let burned_sub = acc
                .and_then(|o| o.get("burned_subtitles_locale"))
                .and_then(Value::as_str)
                .map(normalize_locale);
            let burned_forced = acc
                .and_then(|o| o.get("burned_forced_narrative_locale"))
                .and_then(Value::as_str)
                .map(normalize_locale);
            if textless {
                attrs.push(("image.textless_master".into(), String::new()));
            }
            if let Some(l) = burned_sub.filter(|s| !s.is_empty()) {
                attrs.push(("image.burned_subtitles.locale".into(), l));
            }
            if let Some(l) = burned_forced.filter(|s| !s.is_empty()) {
                attrs.push(("image.burned_forced_narrative.locale".into(), l));
            }
            let acc_xml = if captions_available {
                "      <accessibility_info>\n        <accessibility role=\"captions\" available=\"true\"/>\n      </accessibility_info>\n".to_string()
            } else {
                format!(
                    "      <accessibility_info>\n        <accessibility role=\"captions\" available=\"false\" reason_code=\"{}\"/>\n      </accessibility_info>\n",
                    xml_escape(reason)
                )
            };
            asset_xml.push_str(&format!(
                "    <asset type=\"{}\" territory=\"{}\" locale=\"{}\">\n{}",
                xml_escape(kind),
                xml_escape(&territory),
                xml_escape(&asset_locale),
                acc_xml
            ));
        } else {
            asset_xml.push_str(&format!(
                "    <asset type=\"{}\" territory=\"{}\" locale=\"{}\">\n",
                xml_escape(kind),
                xml_escape(&territory),
                xml_escape(&asset_locale)
            ));
        }
        let legacy_crop = attrs
            .iter()
            .position(|(k, _)| k == "_crop_attr")
            .map(|idx| attrs.remove(idx).1);
        let crop_attr = legacy_crop.map(|c| format!(" crop=\"{}\"", xml_escape(&c))).unwrap_or_default();
        asset_xml.push_str(&format!(
            "      <data_file role=\"{}\"{}>\n        <locale>{}</locale>\n        <file_name>{}</file_name>\n        <size>{}</size>\n        <checksum type=\"md5\">{}</checksum>\n",
            xml_escape(role),
            crop_attr,
            xml_escape(&asset_locale),
            xml_escape(&file_name),
            bytes.len(),
            md5
        ));
        for (name, value) in &attrs {
            if value.is_empty() {
                asset_xml.push_str(&format!("        <attribute name=\"{}\"></attribute>\n", xml_escape(name)));
            } else {
                asset_xml.push_str(&format!("        <attribute name=\"{}\">{}</attribute>\n", xml_escape(name), xml_escape(value)));
            }
        }
        asset_xml.push_str("      </data_file>\n    </asset>\n");
        asset_report.push(json!({
            "type": kind,
            "territory": territory,
            "locale": asset_locale,
            "role": role,
            "file_name": file_name,
            "size": bytes.len(),
            "md5": md5,
            "attributes": attrs.iter().map(|(k, v)| json!({"name": k, "value": v})).collect::<Vec<_>>(),
            "copied_to": dest.display().to_string(),
        }));
    }

    // Chapters with localized titles and optional artwork.
    let mut chapters_xml = String::new();
    let mut chapter_report = Vec::new();
    if let Some(chapters) = obj.get("chapters").and_then(Value::as_array) {
        for (ci, ch) in chapters.iter().enumerate() {
            let c = ch
                .as_object()
                .ok_or_else(|| format!("chapters[{ci}] must be an object"))?;
            let start_time = c
                .get("start_time")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("chapters[{ci}].start_time is required"))?;
            let title = c
                .get("title")
                .and_then(Value::as_str)
                .ok_or_else(|| format!("chapters[{ci}].title is required"))?;
            let ch_locale = c
                .get("locale")
                .and_then(Value::as_str)
                .map(normalize_locale)
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| title_locale.clone());
            chapters_xml.push_str(&format!("  <chapter start_time=\"{}\">\n", xml_escape(start_time)));
            chapters_xml.push_str(&format!(
                "    <titles>\n      <title locale=\"{}\">{}</title>\n    </titles>\n",
                xml_escape(&ch_locale),
                xml_escape(title)
            ));
            let mut artwork_json = Value::Null;
            if let Some(image) = c.get("image").and_then(Value::as_str).filter(|s| !s.trim().is_empty()) {
                let src = Path::new(image);
                match std::fs::read(src) {
                    Ok(bytes) if !bytes.is_empty() => {
                        let file_name = src
                            .file_name()
                            .and_then(|n| n.to_str())
                            .map(|s| s.to_string())
                            .unwrap_or_else(|| format!("chapter_{ci}.jpg"));
                        let dest = package_dir.join(&file_name);
                        std::fs::write(&dest, &bytes)
                            .map_err(|e| format!("write {}: {e}", dest.display()))?;
                        let md5 = md5_hex(&bytes);
                        let image_name = file_name.clone();
                        chapters_xml.push_str(&format!(
                            "    <artwork file_name=\"{}\" size=\"{}\" checksum_type=\"md5\" checksum=\"{}\"/>\n",
                            xml_escape(&file_name),
                            bytes.len(),
                            md5
                        ));
                        artwork_json = json!({
                            "file_name": image_name,
                            "size": bytes.len(),
                            "md5": md5,
                            "copied_to": dest.display().to_string(),
                        });
                    }
                    Ok(_) => warnings.push(format!(
                        "Unable to create chapter image file at {image}. It has been omitted from the metadata.xml file."
                    )),
                    Err(_) => warnings.push(format!(
                        "Unable to create chapter image file at {image}. It has been omitted from the metadata.xml file."
                    )),
                }
            }
            chapters_xml.push_str("  </chapter>\n");
            chapter_report.push(json!({
                "start_time": start_time,
                "title": title,
                "locale": ch_locale,
                "artwork": artwork_json,
            }));
        }
    }

    let title_el = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|t| format!("  <title locale=\"{}\">{}</title>\n", xml_escape(&title_locale), xml_escape(t)))
        .unwrap_or_default();
    let comment_text = obj.get("comment").and_then(Value::as_str).unwrap_or("").trim();
    let comment_line = if comment_text.is_empty() {
        format!(
            "iTunes Film Metadata generated by OpenSight version {} ({locale})",
            env!("CARGO_PKG_VERSION")
        )
    } else {
        format!(
            "iTunes Film Metadata generated by OpenSight version {} ({locale}): {comment_text}",
            env!("CARGO_PKG_VERSION")
        )
    };
    let vendor_el = obj
        .get("vendor_id")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|v| format!("  <vendor_id>{}</vendor_id>\n", xml_escape(v)))
        .unwrap_or_default();
    let chapters_block = if chapters_xml.is_empty() {
        String::new()
    } else {
        format!(
            "  <chapters timecode_format=\"{}\">\n{}  </chapters>\n",
            xml_escape(timecode_format),
            chapters_xml
        )
    };
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- {} -->\n<package version=\"{PACKAGE_VERSION}\" xmlns=\"{PACKAGE_NAMESPACE}\" language=\"{}\">\n  <provider>{}</provider>\n  <language>{}</language>\n{}{}{}{}  <assets>\n{}{}  </assets>\n</package>\n",
        sanitize_xml_comment(&comment_line),
        xml_escape(&locale),
        xml_escape(provider),
        xml_escape(&locale),
        title_el,
        vendor_el,
        chapters_block,
        "",
        asset_xml,
        ""
    );
    let metadata_path = package_dir.join("metadata.xml");
    std::fs::write(&metadata_path, xml.as_bytes())
        .map_err(|e| format!("write {}: {e}", metadata_path.display()))?;
    Ok(json!({
        "ok": true,
        "package_name": raw_name,
        "package_dir": package_dir.display().to_string(),
        "metadata_path": metadata_path.display().to_string(),
        "metadata_xml": xml,
        "locale": locale,
        "title_locale": title_locale,
        "timecode_format": timecode_format,
        "assets": asset_report,
        "chapters": chapter_report,
        "warnings": warnings,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitizer_and_validator_match_recovered_rules() {
        assert_eq!(sanitize_package_name("My Film!"), "My_Film_");
        assert_eq!(sanitize_package_name("__abc"), "abc000");
        assert_eq!(sanitize_package_name("a"), "a00000");
        assert!(is_valid_package_name("My_Film_01"));
        assert!(!is_valid_package_name("My Film 01"));
        assert!(!is_valid_package_name("_abcdef"));
        assert!(!is_valid_package_name("short"));
        assert_eq!(sanitize_package_name("My_Film_01"), "My_Film_01");
    }

    #[test]
    fn md5_matches_rfc1321_vectors() {
        assert_eq!(md5_hex(b""), "d41d8cd98f00b204e9800998ecf8427e");
        assert_eq!(md5_hex(b"abc"), "900150983cd24fb0d6963f7d28e17f72");
        assert_eq!(
            md5_hex(b"The quick brown fox jumps over the lazy dog"),
            "9e107d9d372bb6826bd81d3542a419d6"
        );
    }

    #[test]
    fn timecode_formats_match_recovered_table() {
        assert_eq!(resolve_timecode_format("30/999 1000/nonDrop"), Some("30/999 1000/nonDrop"));
        assert_eq!(resolve_timecode_format("30/999 1000/dropNTSC"), Some("30/999 1000/dropNTSC"));
        assert_eq!(resolve_timecode_format("24/999 1000/nonDrop"), Some("24/999 1000/nonDrop"));
        assert_eq!(resolve_timecode_format("25/1 1/nonDrop"), Some("25/1 1/nonDrop"));
        assert_eq!(resolve_timecode_format("30ndf"), Some("30/999 1000/nonDrop"));
        assert_eq!(resolve_timecode_format("bogus"), None);
        assert_eq!(resolve_territory(None).unwrap(), "WW");
        assert_eq!(resolve_territory(Some("US")).unwrap(), "US");
        assert_eq!(resolve_territory(Some("USA")).unwrap_err(), "Unable to extract territory code.");
    }

    #[test]
    fn builds_itmsp_folder_with_metadata_and_assets() {
        let tmp = std::env::temp_dir().join(format!("os-itunes-build-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let media = tmp.join("clip.mov");
        std::fs::write(&media, b"hello").unwrap();
        let spec = json!({
            "name": "My_Film_01",
            "provider": "Test Provider",
            "locale": "en_US",
            "out_dir": tmp.join("out").display().to_string(),
            "title": "Film & Test",
            "assets": [{"type": "full", "path": media.display().to_string()}]
        });
        let out = build_package(&spec, Path::new("unused")).unwrap();
        assert_eq!(out["package_name"], "My_Film_01");
        let meta = PathBuf::from(out["metadata_path"].as_str().unwrap());
        assert!(meta.is_file());
        assert!(meta.parent().unwrap().ends_with("My_Film_01.itmsp"));
        let xml = std::fs::read_to_string(&meta).unwrap();
        assert!(xml.contains("version=\"film5.2\""));
        assert!(xml.contains("http://apple.com/itunes/importer"));
        assert!(xml.contains("<language>en-US</language>"));
        assert!(xml.contains("territory=\"WW\""));
        assert!(xml.contains("<size>5</size>"));
        assert!(xml.contains("5d41402abc4b2a76b9719d911017c592"));
        assert!(meta.parent().unwrap().join("clip.mov").is_file());
        // Full assets get the accessibility info block by default.
        assert!(xml.contains("<accessibility_info>"));
        assert!(xml.contains("role=\"captions\""));
        assert!(xml.contains("available=\"false\""));
        assert!(build_package(&json!({"name": "bad name", "provider": "x", "locale": "en", "assets": []}), &tmp).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }

    #[test]
    fn builds_extended_metadata_with_chapters_accessibility_and_attributes() {
        let tmp = std::env::temp_dir().join(format!("os-itunes-build-ext-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).unwrap();
        let media = tmp.join("feature.mov");
        std::fs::write(&media, b"movie-bytes").unwrap();
        let subs = tmp.join("feature.scc");
        std::fs::write(&subs, b"Scenarist_SCC V1.0").unwrap();
        let art1 = tmp.join("chapter1.jpg");
        std::fs::write(&art1, b"jpeg-one").unwrap();
        let art2 = tmp.join("chapter2.jpg");
        std::fs::write(&art2, b"jpeg-two").unwrap();
        let spec = json!({
            "name": "Feature_01",
            "provider": "Studio",
            "locale": "fr_FR",
            "title_locale": "fr",
            "title": "Un Film",
            "comment": "review pass",
            "vendor_id": "VENDOR123",
            "timecode_format": "25/1 1/nonDrop",
            "out_dir": tmp.join("out").display().to_string(),
            "assets": [
                {
                    "type": "full",
                    "path": media.display().to_string(),
                    "territory": "FR",
                    "crop": {"left": 2, "right": 4, "top": 1, "bottom": 3},
                    "accessibility": {"textless_master": true, "burned_subtitles_locale": "fr_FR"}
                },
                {
                    "type": "full",
                    "path": subs.display().to_string(),
                    "role": "subtitles",
                    "locale": "fr_FR",
                    "program_start_timecode": "-01:00:00:00"
                }
            ],
            "chapters": [
                {"start_time": "00:00:00:00", "title": "Début", "image": art1.display().to_string()},
                {"start_time": "00:05:00:00", "title": "Suite", "locale": "en_US", "image": art2.display().to_string()}
            ]
        });
        let out = build_package(&spec, Path::new("unused")).unwrap();
        let xml = out["metadata_xml"].as_str().unwrap().to_string();
        assert!(xml.contains("language=\"fr-FR\""));
        assert!(xml.contains("<provider>Studio</provider>"));
        assert!(xml.contains("<language>fr-FR</language>"));
        assert!(xml.contains("<vendor_id>VENDOR123</vendor_id>"));
        assert!(xml.contains("<title locale=\"fr\">Un Film</title>"));
        assert!(xml.contains("OpenSight"));
        assert!(xml.contains("review pass"));
        assert!(xml.contains("<!--"));
        assert!(xml.contains("timecode_format=\"25/1 1/nonDrop\""));
        assert!(xml.contains("<chapter start_time=\"00:00:00:00\">"));
        assert!(xml.contains("<title locale=\"fr\">Début</title>"));
        assert!(xml.contains("<title locale=\"en-US\">Suite</title>"));
        assert!(xml.contains("<artwork file_name=\"chapter1.jpg\" size=\"8\" checksum_type=\"md5\""));
        assert!(xml.contains(&format!("checksum=\"{}\"", md5_hex(b"jpeg-one"))));
        assert!(xml.contains("<attribute name=\"crop.left\">2</attribute>"));
        assert!(xml.contains("<attribute name=\"crop.right\">4</attribute>"));
        assert!(xml.contains("<attribute name=\"crop.top\">1</attribute>"));
        assert!(xml.contains("<attribute name=\"crop.bottom\">3</attribute>"));
        assert!(xml.contains("<accessibility role=\"captions\" available=\"false\" reason_code=\"\"/>"));
        assert!(xml.contains("<attribute name=\"image.textless_master\"></attribute>"));
        assert!(xml.contains("<attribute name=\"image.burned_subtitles.locale\">fr-FR</attribute>"));
        assert!(xml.contains("<data_file role=\"subtitles\""));
        assert!(xml.contains("<attribute name=\"program.start.timecode\">-01:00:00:00</attribute>"));
        let pkg = PathBuf::from(out["package_dir"].as_str().unwrap());
        assert!(pkg.join("feature.mov").is_file());
        assert!(pkg.join("feature.scc").is_file());
        assert!(pkg.join("chapter1.jpg").is_file());
        assert!(pkg.join("chapter2.jpg").is_file());
        assert_eq!(out["chapters"].as_array().unwrap().len(), 2);
        assert_eq!(out["chapters"][0]["artwork"]["md5"], md5_hex(b"jpeg-one"));
        // Missing artwork is omitted from metadata with a warning, not a hard failure.
        let loose = json!({
            "name": "Feature_01", "provider": "Studio", "locale": "en_US",
            "out_dir": tmp.join("out2").display().to_string(),
            "assets": [{"type": "preview", "path": media.display().to_string()}],
            "chapters": [{"start_time": "00:00:00:00", "title": "One", "image": tmp.join("missing.jpg").display().to_string()}]
        });
        let out = build_package(&loose, Path::new("unused")).unwrap();
        assert!(!out["metadata_xml"].as_str().unwrap().contains("<artwork"));
        assert_eq!(out["warnings"].as_array().unwrap().len(), 1);
        assert!(out["warnings"][0].as_str().unwrap().contains("omitted from the metadata.xml file"));
        // Invalid timecode format is rejected with the recovered message.
        let bad = json!({
            "name": "Feature_01", "provider": "Studio", "locale": "en_US",
            "timecode_format": "bogus",
            "assets": [{"type": "preview", "path": media.display().to_string()}]
        });
        assert_eq!(build_package(&bad, &tmp).unwrap_err(), "Invalid time code type encountered.");
        let bad_tc = json!({
            "name": "Feature_01", "provider": "Studio", "locale": "en_US",
            "assets": [{"type": "preview", "path": media.display().to_string(), "territory": "USA"}]
        });
        assert_eq!(build_package(&bad_tc, &tmp).unwrap_err(), "Unable to extract territory code.");
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
