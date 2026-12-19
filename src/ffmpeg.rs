//! Optional runtime FFmpeg/FFprobe bridge.
//!
//! Codec policy (clean-room-spec 95): open containers/codecs are handled natively; the
//! patent-encumbered codec set is only reachable through an optional external FFmpeg
//! process — never a static GPL link. All functions degrade cleanly when the binaries are
//! not installed (callers get an `Err`; nothing panics).
use std::ffi::OsStr;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Value};

static FRAME_TMP_SEQ: AtomicU64 = AtomicU64::new(0);

/// ffmpeg binary (override with `OPENSIGHT_FFMPEG`).
pub fn ffmpeg_bin() -> PathBuf {
    std::env::var_os("OPENSIGHT_FFMPEG")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ffmpeg"))
}

/// ffprobe binary (override with `OPENSIGHT_FFPROBE`).
pub fn ffprobe_bin() -> PathBuf {
    std::env::var_os("OPENSIGHT_FFPROBE")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("ffprobe"))
}

fn first_version_line<S: AsRef<OsStr>>(bin: S) -> Option<String> {
    let out = Command::new(bin).arg("-version").output().ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    text.lines()
        .next()
        .map(|l| l.trim().to_string())
        .filter(|l| !l.is_empty())
}

/// Bridge capability report: first `-version` line of each binary plus `available`.
pub fn capability() -> Value {
    let ffmpeg = first_version_line(ffmpeg_bin());
    let ffprobe = first_version_line(ffprobe_bin());
    json!({
        "ffmpeg": ffmpeg,
        "ffprobe": ffprobe,
        "available": ffmpeg.is_some() && ffprobe.is_some(),
    })
}

/// Run ffprobe and return its JSON (`-show_format -show_streams -show_chapters`).
pub fn probe_json(path: &str) -> Result<Value, String> {
    let out = Command::new(ffprobe_bin())
        .args([
            "-v",
            "error",
            "-print_format",
            "json",
            "-show_format",
            "-show_streams",
            "-show_chapters",
        ])
        .arg(path)
        .output()
        .map_err(|e| format!("ffprobe not runnable: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffprobe failed: {}", err.trim()));
    }
    serde_json::from_slice(&out.stdout).map_err(|e| format!("ffprobe JSON parse error: {e}"))
}

/// Extract one video frame as an image file at `at_secs` (e.g. PNG/JPEG by extension).
pub fn extract_frame(input: &str, output: &str, at_secs: f64) -> Result<(), String> {
    let t = format!("{at_secs:.3}");
    let out = Command::new(ffmpeg_bin())
        .args(["-y", "-v", "error", "-ss", &t, "-i", input, "-frames:v", "1"])
        .arg(output)
        .output()
        .map_err(|e| format!("ffmpeg not runnable: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffmpeg failed: {}", err.trim()));
    }
    Ok(())
}

/// Extract one video frame at `at_secs` and return the PNG bytes. Uses a unique
/// temporary file that is always removed before returning.
pub fn extract_frame_png(input: &str, at_secs: f64) -> Result<Vec<u8>, String> {
    if !at_secs.is_finite() || at_secs < 0.0 {
        return Err("frame time must be a finite non-negative number of seconds".into());
    }
    let seq = FRAME_TMP_SEQ.fetch_add(1, Ordering::Relaxed);
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut tmp = std::env::temp_dir();
    tmp.push(format!("opensight_frame_{}_{}_{}.png", std::process::id(), seq, stamp));
    let tmp_str = tmp
        .to_str()
        .ok_or_else(|| "temporary frame path is not valid UTF-8".to_string())?;
    let extracted = extract_frame(input, tmp_str, at_secs);
    let result = match extracted {
        Ok(()) => std::fs::read(&tmp).map_err(|e| format!("cannot read extracted frame: {e}")),
        Err(e) => Err(e),
    };
    let _ = std::fs::remove_file(&tmp);
    let bytes = result?;
    if bytes.is_empty() {
        return Err("ffmpeg produced an empty frame".into());
    }
    Ok(bytes)
}

/// Transcode / remux `input` to `output` with caller-supplied extra ffmpeg arguments.
pub fn transcode(input: &str, output: &str, extra_args: &[String]) -> Result<(), String> {
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-y", "-v", "error", "-i", input]);
    cmd.args(extra_args);
    cmd.arg(output);
    let out = cmd
        .output()
        .map_err(|e| format!("ffmpeg not runnable: {e}"))?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr);
        return Err(format!("ffmpeg failed: {}", err.trim()));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn tmp_dir(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("opensight_ff_{}_{}", tag, std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn tiny_wav() -> Vec<u8> {
        // 0.1 s, 8000 Hz, mono, 16-bit PCM
        let data_len: u32 = 800 * 2;
        let mut v = Vec::new();
        v.extend_from_slice(b"RIFF");
        v.extend_from_slice(&(36 + data_len).to_le_bytes());
        v.extend_from_slice(b"WAVEfmt ");
        v.extend_from_slice(&16u32.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&1u16.to_le_bytes());
        v.extend_from_slice(&8000u32.to_le_bytes());
        v.extend_from_slice(&16000u32.to_le_bytes());
        v.extend_from_slice(&2u16.to_le_bytes());
        v.extend_from_slice(&16u16.to_le_bytes());
        v.extend_from_slice(b"data");
        v.extend_from_slice(&data_len.to_le_bytes());
        v.resize(v.len() + data_len as usize, 0);
        v
    }

    #[test]
    fn capability_is_json_with_booleans() {
        let cap = capability();
        assert!(cap["available"].is_boolean());
        assert!(cap.get("ffmpeg").is_some());
        assert!(cap.get("ffprobe").is_some());
    }

    #[test]
    fn ffprobe_reads_generated_wav_when_available() {
        let cap = capability();
        if cap["ffprobe"].is_null() {
            eprintln!("skipping: ffprobe not available");
            return;
        }
        let dir = tmp_dir("wav");
        let wav_path = dir.join("tiny.wav");
        fs::write(&wav_path, tiny_wav()).unwrap();
        let probe = probe_json(wav_path.to_str().unwrap()).expect("ffprobe should read the wav");
        let streams = probe["streams"].as_array().expect("streams array");
        assert!(!streams.is_empty());
        assert_eq!(streams[0]["codec_type"], "audio");
        assert!(probe["format"].is_object());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn extract_frame_and_transcode_when_available() {
        let cap = capability();
        if cap["available"] != true {
            eprintln!("skipping: ffmpeg/ffprobe not available");
            return;
        }
        let dir = tmp_dir("frame");
        let src = dir.join("src.mp4");
        let extra = vec![
            "-f".to_string(),
            "lavfi".to_string(),
            "-i".to_string(),
            "testsrc=duration=0.4:size=64x48:rate=10".to_string(),
            "-pix_fmt".to_string(),
            "yuv420p".to_string(),
            "-c:v".to_string(),
            "mpeg4".to_string(),
        ];
        transcode_ish(&src, &extra).expect("generate tiny test clip");
        let png = dir.join("frame.png");
        extract_frame(src.to_str().unwrap(), png.to_str().unwrap(), 0.1).expect("extract frame");
        let meta = fs::metadata(&png).unwrap();
        assert!(meta.len() > 0);
        let bytes = extract_frame_png(src.to_str().unwrap(), 0.1).expect("extract frame bytes");
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"), "frame bytes must be PNG");
        assert!(extract_frame_png(src.to_str().unwrap(), -1.0).is_err());
        // ffprobe sees the generated clip
        let probe = probe_json(src.to_str().unwrap()).unwrap();
        assert!(!probe["streams"].as_array().unwrap().is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    // Generate a clip with ffmpeg's lavfi input: ffmpeg -f lavfi -i <desc> <extra> out.
    fn transcode_ish(out_path: &std::path::Path, args: &[String]) -> Result<(), String> {
        let out = Command::new(ffmpeg_bin())
            .args(["-y", "-v", "error"])
            .args(args)
            .arg(out_path)
            .output()
            .map_err(|e| e.to_string())?;
        if !out.status.success() {
            return Err(String::from_utf8_lossy(&out.stderr).into_owned());
        }
        Ok(())
    }

    #[test]
    fn transcode_copy_when_available() {
        let cap = capability();
        if cap["available"] != true {
            eprintln!("skipping: ffmpeg/ffprobe not available");
            return;
        }
        let dir = tmp_dir("transcode");
        let src = dir.join("in.wav");
        let dst = dir.join("out.wav");
        fs::write(&src, tiny_wav()).unwrap();
        transcode(
            src.to_str().unwrap(),
            dst.to_str().unwrap(),
            &["-c".to_string(), "copy".to_string()],
        )
        .expect("copy transcode");
        assert!(fs::metadata(&dst).unwrap().len() > 0);
        let probe = probe_json(dst.to_str().unwrap()).unwrap();
        assert_eq!(probe["streams"][0]["codec_type"], "audio");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn missing_binary_is_a_clean_error() {
        let prev = std::env::var_os("OPENSIGHT_FFPROBE");
        std::env::set_var("OPENSIGHT_FFPROBE", "definitely-not-a-real-ffprobe-xyz");
        let r = probe_json("whatever");
        match prev {
            Some(v) => std::env::set_var("OPENSIGHT_FFPROBE", v),
            None => std::env::remove_var("OPENSIGHT_FFPROBE"),
        }
        assert!(r.is_err());
        let msg = r.unwrap_err();
        assert!(msg.contains("not runnable"), "{msg}");
    }
}
