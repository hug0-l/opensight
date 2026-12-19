//! iTunes Store Package (`.itmsp`) builder: package-name sanitizer/validator, a
//! std-only MD5 implementation, and `metadata.xml` generation with asset copying.
//!
//! Recovered behaviours:
//! * Package name sanitizer: characters outside `[A-Za-z0-9_]` become `_`, leading
//!   underscores are stripped, and short names are padded with `0` to length 6.
//!   A name is valid when it is already equal to its sanitized form, is at least 6
//!   characters long and does not start with `_`.
//! * Package folder suffix is `itmsp`, containing `metadata.xml` plus the copied
//!   data files referenced by `<data_file role="...">`.
//! * Metadata uses package version `film5.2` and namespace
//!   `http://apple.com/itunes/importer`, normalises locale `_` to `-`, defaults the
//!   asset territory to `WW`, and records each file's size and MD5 checksum.

use std::path::{Path, PathBuf};

use serde_json::{json, Value};

pub const PACKAGE_VERSION: &str = "film5.2";
pub const PACKAGE_NAMESPACE: &str = "http://apple.com/itunes/importer";
pub const PACKAGE_SUFFIX: &str = "itmsp";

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

/// Build an `.itmsp` package directory from a JSON spec.
///
/// Spec fields: `name`, `provider`, `locale`, optional `out_dir` (default
/// `./itunes`), optional `title`/`comment`, and `assets` array of
/// `{type: "full"|"preview", path, territory?, locale?, role?, crop?}`.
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
    let assets = obj
        .get("assets")
        .and_then(Value::as_array)
        .ok_or("spec.assets must be an array")?;
    if assets.is_empty() {
        return Err("spec.assets must contain at least one asset".into());
    }
    let out_root = match obj.get("out_dir").and_then(Value::as_str) {
        Some(dir) if !dir.trim().is_empty() => PathBuf::from(dir.trim()),
        _ => default_out.to_path_buf(),
    };
    let package_name = format!("{raw_name}.{PACKAGE_SUFFIX}");
    let package_dir = out_root.join(&package_name);
    std::fs::create_dir_all(&package_dir).map_err(|e| format!("create {}: {e}", package_dir.display()))?;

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
        let territory = a
            .get("territory")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .unwrap_or("WW")
            .to_string();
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
        let mut crop_attr = String::new();
        if let Some(crop) = a.get("crop").and_then(Value::as_str) {
            crop_attr = format!(" crop=\"{}\"", xml_escape(crop));
        }
        asset_xml.push_str(&format!(
            "    <asset type=\"{}\" territory=\"{}\" locale=\"{}\">\n      <data_file role=\"{}\"{}>\n        <file_name>{}</file_name>\n        <size>{}</size>\n        <checksum type=\"md5\">{}</checksum>\n      </data_file>\n    </asset>\n",
            xml_escape(kind),
            xml_escape(&territory),
            xml_escape(&asset_locale),
            xml_escape(role),
            crop_attr,
            xml_escape(&file_name),
            bytes.len(),
            md5
        ));
        asset_report.push(json!({
            "type": kind,
            "territory": territory,
            "locale": asset_locale,
            "role": role,
            "file_name": file_name,
            "size": bytes.len(),
            "md5": md5,
            "copied_to": dest.display().to_string(),
        }));
    }
    let title_el = obj
        .get("title")
        .and_then(Value::as_str)
        .filter(|s| !s.trim().is_empty())
        .map(|t| format!("  <title>{}</title>\n", xml_escape(t)))
        .unwrap_or_default();
    let xml = format!(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<!-- generated by OpenSight iTunes package builder -->\n<package version=\"{PACKAGE_VERSION}\" xmlns=\"{PACKAGE_NAMESPACE}\">\n  <provider>{}</provider>\n  <language>{}</language>\n{}{}  <assets>\n{}  </assets>\n</package>\n",
        xml_escape(provider),
        xml_escape(&locale),
        title_el,
        "",
        asset_xml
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
        "assets": asset_report,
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
        assert!(build_package(&json!({"name": "bad name", "provider": "x", "locale": "en", "assets": []}), &tmp).is_err());
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
