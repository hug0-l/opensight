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
/// When `scale` is in `(0, 1]` the frame is downscaled with FFmpeg's `scale` filter.
pub fn extract_frame_scaled(input: &str, output: &str, at_secs: f64, scale: Option<f64>) -> Result<(), String> {
    if let Some(s) = scale {
        if !s.is_finite() || s <= 0.0 || s > 1.0 {
            return Err("frame scale must be a finite number in (0, 1]".into());
        }
    }
    let t = format!("{at_secs:.3}");
    let mut cmd = Command::new(ffmpeg_bin());
    cmd.args(["-y", "-v", "error", "-ss", &t, "-i", input]);
    if let Some(s) = scale {
        if s < 1.0 {
            let vf = format!("scale=trunc(iw*{s:.6}):trunc(ih*{s:.6})");
            cmd.args(["-vf", &vf]);
        }
    }
    cmd.args(["-frames:v", "1"]);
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

/// Extract one video frame at `at_secs` (no scaling).
pub fn extract_frame(input: &str, output: &str, at_secs: f64) -> Result<(), String> {
    extract_frame_scaled(input, output, at_secs, None)
}

/// Extract one video frame at `at_secs` and return the PNG bytes. Uses a unique
/// temporary file that is always removed before returning.
pub fn extract_frame_png(input: &str, at_secs: f64) -> Result<Vec<u8>, String> {
    extract_frame_png_scaled(input, at_secs, None)
}

/// Like [`extract_frame_png`] with an optional downscale factor in `(0, 1]`.
pub fn extract_frame_png_scaled(input: &str, at_secs: f64, scale: Option<f64>) -> Result<Vec<u8>, String> {
    if !at_secs.is_finite() || at_secs < 0.0 {
        return Err("frame time must be a finite non-negative number of seconds".into());
    }
    if let Some(s) = scale {
        if !s.is_finite() || s <= 0.0 || s > 1.0 {
            return Err("frame scale must be a finite number in (0, 1]".into());
        }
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
    let extracted = extract_frame_scaled(input, tmp_str, at_secs, scale);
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

/// Hardware-accelerated transcode with explicit policy/resource controls.
///
/// `explicit_encoder` (for example `h264_amf` or `libx264`) overrides vendor
/// selection; otherwise `opts` (`codec`, `prefer`, `force_gpu`, ...) resolves
/// the encoder via [`crate::hwaccel::resolve_encoder`]. Hardware runs that fail
/// at runtime fall back to the CPU encoder unless `force_gpu` is set.
pub fn transcode_hw(
    input: &str,
    output: &str,
    extra_args: &[String],
    opts: &crate::hwaccel::EncodeOptions,
    explicit_encoder: Option<&str>,
) -> Result<Value, String> {
    transcode_hw_ex(input, output, extra_args, opts, explicit_encoder, None)
}

/// Like [`transcode_hw`] with an optional hardware decode API (`-hwaccel <api>`
/// such as `auto`, `d3d11va`, `dxva2` or `vaapi`). The decode attempt is
/// validated at runtime: when FFmpeg rejects the hardware decode path the
/// encode is retried with CPU decoding (and, unless `force_gpu` is set, the CPU
/// encoder fallback still applies). The report carries a `hw_decode` object
/// with `requested`, `used`, `fallback` and `attempts`.
pub fn transcode_hw_ex(
    input: &str,
    output: &str,
    extra_args: &[String],
    opts: &crate::hwaccel::EncodeOptions,
    explicit_encoder: Option<&str>,
    hw_decode: Option<&str>,
) -> Result<Value, String> {
    let mut eff = opts.clone();
    if let Some(ex) = explicit_encoder {
        if !ex.trim().is_empty() {
            eff.encoder = Some(ex.trim().to_string());
        }
    }
    let codec = crate::hwaccel::requested_codec(&eff).unwrap_or_else(|| "h264".to_string());
    if codec == "vp9" {
        return transcode_vp9_hw_ex(input, output, extra_args, &eff, hw_decode);
    }
    let (encoder, hardware, vendor) = crate::hwaccel::resolve_encoder(&codec, &eff)?;
    let has_extra_vcodec = extra_args
        .iter()
        .any(|a| a == "-c:v" || a == "-vcodec" || a == "-codec:v");
    let inject = !has_extra_vcodec;
    let explicit_cpu = eff.encoder.as_deref().is_some_and(|e| e == "copy" || e.starts_with("lib") || e == "mpeg2" || e == "mpeg2video");
    let prefer_cpu = eff.prefer.split(',').all(|t| t.trim() == "cpu");
    let hw_requested = inject && !explicit_cpu && !prefer_cpu;
    let mut fallback_reason: Option<String> = if hw_requested && !hardware {
        Some(format!(
            "no usable hardware encoder for {codec} (prefer '{}'); using CPU {encoder}",
            eff.prefer
        ))
    } else {
        None
    };
    let mut hardware_error: Option<String> = None;
    let has_extra_pix = extra_args.iter().any(|a| a == "-pix_fmt" || a == "-pixel_format");
    let mut encode_candidates: Vec<(String, bool, String)> = vec![(encoder, hardware, vendor)];
    if inject && hardware && !eff.force_gpu {
        let cpu = crate::hwaccel::cpu_encoder(&codec).to_string();
        if !encode_candidates.iter().any(|(name, _, _)| *name == cpu) {
            encode_candidates.push((cpu, false, "cpu".into()));
        }
    }
    let requested_decode = hw_decode.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"));
    let mut decode_candidates: Vec<Option<String>> = Vec::new();
    if let Some(api) = requested_decode {
        decode_candidates.push(Some(api.to_string()));
        decode_candidates.push(None);
    } else {
        decode_candidates.push(None);
    }
    let mut attempts: u32 = 0;
    let mut last_err: Option<String> = None;
    let mut chosen: Option<(String, bool, String, Option<String>)> = None;
    'outer: for dec in &decode_candidates {
        for (enc, is_hw, vend) in &encode_candidates {
            attempts += 1;
            let _slot = match crate::hwaccel::acquire_job(enc, eff.threads, None) {
                Ok(slot) => slot,
                Err(e) => {
                    if e.starts_with("capacity:") {
                        return Err(e);
                    }
                    last_err = Some(e);
                    continue;
                }
            };
            let encoder_extras = eff.encoder_args(enc)?;
            let mut args: Vec<String> = vec![
                "-hide_banner".into(),
                "-loglevel".into(),
                "error".into(),
                "-y".into(),
            ];
            args.extend(eff.global_args());
            if let Some(api) = dec {
                args.push("-hwaccel".into());
                args.push(api.clone());
            }
            args.push("-i".into());
            args.push(input.to_string());
            args.extend(extra_args.iter().cloned());
            if inject {
                args.extend(["-c:v".into(), enc.clone()]);
                args.extend(encoder_extras);
                if !*is_hw && (enc == "libx264" || enc == "libx265") {
                    args.extend(["-preset".into(), "veryfast".into()]);
                    if !has_extra_pix {
                        args.extend(["-pix_fmt".into(), "yuv420p".into()]);
                    }
                }
                if let Some(bitrate) = &eff.bitrate {
                    args.extend([
                        "-b:v".into(), bitrate.clone(), "-maxrate".into(), bitrate.clone(),
                        "-bufsize".into(), bitrate.clone(),
                    ]);
                }
                let has_audio = extra_args
                    .iter()
                    .any(|a| a == "-c:a" || a == "-acodec" || a == "-codec:a" || a == "-an");
                if !has_audio {
                    args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
                }
            }
            args.extend(["-threads".into(), eff.threads.max(1).to_string()]);
            args.push(output.to_string());
            let mut cmd = Command::new(ffmpeg_bin());
            cmd.args(&args);
            crate::hwaccel::apply_low_priority(&mut cmd, eff.low_priority);
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    chosen = Some((enc.clone(), *is_hw, vend.clone(), dec.clone()));
                    drop(_slot);
                    break 'outer;
                }
                Ok(out) => {
                    let err = format!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim());
                    if *is_hw {
                        hardware_error = Some(err.clone());
                    }
                    last_err = Some(err);
                }
                Err(e) => {
                    let msg = format!("ffmpeg not runnable: {e}");
                    if *is_hw {
                        hardware_error = Some(msg.clone());
                    }
                    last_err = Some(msg);
                }
            }
            let _ = std::fs::remove_file(output);
        }
    }
    let Some((used_encoder, used_hw, used_vendor, used_decode)) = chosen else {
        return Err(last_err.unwrap_or_else(|| "ffmpeg failed".into()));
    };
    if hw_requested && !used_hw {
        if let Some(he) = hardware_error {
            fallback_reason = Some(format!(
                "hardware encoder failed at runtime ({he}); fell back to CPU {used_encoder}"
            ));
        }
    }
    let size = std::fs::metadata(output).ok().map(|m| m.len());
    let stream_copy = if inject { used_encoder == "copy" } else { args_copy_video(extra_args) };
    Ok(json!({
        "size": size,
        "codec": codec,
        "encoder": if inject { used_encoder } else { "custom-args".into() },
        "vendor": if inject { used_vendor } else { "custom".into() },
        "hardware": inject && used_hw,
        "hardware_requested": hw_requested,
        "hw_fallback_reason": fallback_reason,
        "stream_copy": stream_copy,
        "force_gpu": eff.force_gpu,
        "prefer": eff.prefer,
        "device": eff.device,
        "threads": eff.threads,
        "filter_threads": eff.filter_threads,
        "max_jobs": crate::hwaccel::max_jobs(),
        "low_priority": eff.low_priority,
        "hw_decode": {
            "requested": requested_decode,
            "used": used_decode,
            "fallback": requested_decode.is_some() && used_decode.is_none(),
            "attempts": attempts,
        },
    }))
}

/// True when an argument list asks FFmpeg to stream-copy the video stream.
fn args_copy_video(args: &[String]) -> bool {
    let mut iter = args.iter();
    while let Some(a) = iter.next() {
        if a == "-c" || a == "-c:v" || a == "-vcodec" || a == "-codec:v" {
            if let Some(val) = iter.next() {
                if val == "copy" {
                    return true;
                }
            }
        }
    }
    false
}

/// Whether the output is a WebM/Matroska container, either through an explicit
/// `-f <muxer>` argument or the output extension.
fn output_is_webm_family(extra_args: &[String], output: &str) -> bool {
    let mut iter = extra_args.iter();
    while let Some(a) = iter.next() {
        if a == "-f" {
            if let Some(fmt) = iter.next() {
                let fmt = fmt.trim().to_ascii_lowercase();
                return fmt == "webm" || fmt == "matroska";
            }
        }
    }
    let lower = output.to_ascii_lowercase();
    lower.ends_with(".webm") || lower.ends_with(".mkv") || lower.ends_with(".mka")
}

/// VP9 encode path (CPU `libvpx-vp9` plus optional hardware VP9 encoders when
/// the container is WebM/Matroska). Container validation is enforced before
/// selecting a hardware VP9 encoder; when unavailable or when `prefer=cpu` the
/// CPU encoder runs and `hw_fallback_reason` explains why.
fn transcode_vp9_hw_ex(
    input: &str,
    output: &str,
    extra_args: &[String],
    eff: &crate::hwaccel::EncodeOptions,
    hw_decode: Option<&str>,
) -> Result<Value, String> {
    let has_extra_vcodec = extra_args
        .iter()
        .any(|a| a == "-c:v" || a == "-vcodec" || a == "-codec:v");
    let inject = !has_extra_vcodec;
    let allow_hw_container = output_is_webm_family(extra_args, output);
    let explicit_cpu = eff
        .encoder
        .as_deref()
        .is_some_and(|e| e == "copy" || e.starts_with("lib") || e.eq_ignore_ascii_case("mpeg2") || e.eq_ignore_ascii_case("mpeg2video"));
    let prefer_tokens: Vec<&str> = eff.prefer.split(',').map(str::trim).filter(|t| !t.is_empty()).collect();
    let prefer_cpu = !prefer_tokens.is_empty() && prefer_tokens.iter().all(|t| *t == "cpu");
    let hw_requested = inject && !explicit_cpu && !prefer_cpu;
    let hardware = if hw_requested && allow_hw_container {
        crate::hwaccel::resolve_webm_hw_encoder(eff)
    } else {
        None
    };
    let mut encode_candidates: Vec<(String, bool, String)> = Vec::new();
    let mut fallback_reason: Option<String> = None;
    if let Some((enc, vendor)) = hardware {
        encode_candidates.push((enc, true, vendor));
        if !eff.force_gpu {
            encode_candidates.push(("libvpx-vp9".into(), false, "cpu".into()));
        }
    } else {
        if eff.force_gpu {
            if !allow_hw_container {
                return Err(format!(
                    "VP9 hardware encoding requires a WebM or Matroska container (output '{output}'); use container webm/mkv or disable hardware render"
                ));
            }
            return Err(
                "forced GPU encode unavailable for vp9 (no usable hardware VP9 encoder vp9_qsv/vp9_vaapi on this machine; WebM hardware AV1 is selected only when codec override is av1)"
                    .into(),
            );
        }
        if hw_requested {
            fallback_reason = Some(if !allow_hw_container {
                format!("VP9 hardware encoders are only selected for WebM/Matroska containers (output '{output}'); using CPU libvpx-vp9")
            } else {
                "no usable hardware VP9 encoder (checked vp9_qsv, vp9_vaapi); using CPU libvpx-vp9".into()
            });
        }
        encode_candidates.push(("libvpx-vp9".into(), false, "cpu".into()));
    }
    let requested_decode = hw_decode.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"));
    let mut decode_candidates: Vec<Option<String>> = Vec::new();
    if let Some(api) = requested_decode {
        decode_candidates.push(Some(api.to_string()));
        decode_candidates.push(None);
    } else {
        decode_candidates.push(None);
    }
    let has_pix_fmt = extra_args.iter().any(|a| a == "-pix_fmt" || a == "-pixel_format");
    let has_audio = extra_args.iter().any(|a| a == "-c:a" || a == "-acodec" || a == "-codec:a" || a == "-an");
    let webm_family = output_is_webm_family(extra_args, output);
    let mut attempts: u32 = 0;
    let mut last_err: Option<String> = None;
    let mut hardware_error: Option<String> = None;
    let mut chosen: Option<(String, bool, String, Option<String>)> = None;
    'outer: for dec in &decode_candidates {
        for (enc, is_hw, vend) in &encode_candidates {
            attempts += 1;
            let _slot = match crate::hwaccel::acquire_job(enc, eff.threads, None) {
                Ok(slot) => slot,
                Err(e) => {
                    if e.starts_with("capacity:") {
                        return Err(e);
                    }
                    if *is_hw {
                        hardware_error = Some(e.clone());
                    }
                    last_err = Some(e);
                    continue;
                }
            };
            let encoder_extras = eff.encoder_args(enc)?;
            let mut args: Vec<String> = vec![
                "-hide_banner".into(),
                "-loglevel".into(),
                "error".into(),
                "-y".into(),
            ];
            args.extend(eff.global_args());
            if let Some(api) = dec {
                args.push("-hwaccel".into());
                args.push(api.clone());
            }
            args.push("-i".into());
            args.push(input.to_string());
            args.extend(extra_args.iter().cloned());
            if inject {
                args.extend(["-c:v".into(), enc.clone()]);
                args.extend(encoder_extras);
                if *is_hw {
                    if let Some(bitrate) = &eff.bitrate {
                        args.extend(["-b:v".into(), bitrate.clone()]);
                    }
                } else {
                    if let Some(bitrate) = &eff.bitrate {
                        args.extend(["-b:v".into(), bitrate.clone()]);
                    } else {
                        args.extend(["-b:v".into(), "0".into(), "-crf".into(), "32".into()]);
                    }
                    if !has_pix_fmt {
                        args.extend(["-pix_fmt".into(), "yuv420p".into()]);
                    }
                }
                if !has_audio {
                    if webm_family {
                        args.extend(["-c:a".into(), "libopus".into(), "-b:a".into(), "128k".into()]);
                    } else {
                        args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "128k".into()]);
                    }
                }
            }
            args.extend(["-threads".into(), eff.threads.max(1).to_string()]);
            args.push(output.to_string());
            let mut cmd = Command::new(ffmpeg_bin());
            cmd.args(&args);
            crate::hwaccel::apply_low_priority(&mut cmd, eff.low_priority);
            match cmd.output() {
                Ok(out) if out.status.success() => {
                    chosen = Some((enc.clone(), *is_hw, vend.clone(), dec.clone()));
                    drop(_slot);
                    break 'outer;
                }
                Ok(out) => {
                    let err = format!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim());
                    if *is_hw {
                        hardware_error = Some(err.clone());
                    }
                    last_err = Some(err);
                }
                Err(e) => {
                    let msg = format!("ffmpeg not runnable: {e}");
                    if *is_hw {
                        hardware_error = Some(msg.clone());
                    }
                    last_err = Some(msg);
                }
            }
            let _ = std::fs::remove_file(output);
        }
    }
    let Some((used_encoder, used_hw, used_vendor, used_decode)) = chosen else {
        return Err(last_err.unwrap_or_else(|| "ffmpeg failed".into()));
    };
    if hw_requested && !used_hw {
        if let Some(he) = hardware_error {
            fallback_reason = Some(format!(
                "hardware VP9 encoder failed at runtime ({he}); fell back to CPU libvpx-vp9"
            ));
        }
    }
    let size = std::fs::metadata(output).ok().map(|m| m.len());
    let stream_copy = if inject { used_encoder == "copy" } else { args_copy_video(extra_args) };
    Ok(json!({
        "size": size,
        "codec": "vp9",
        "encoder": if inject { used_encoder } else { "custom-args".into() },
        "vendor": if inject { used_vendor } else { "custom".into() },
        "hardware": inject && used_hw,
        "hardware_requested": hw_requested,
        "hw_fallback_reason": fallback_reason,
        "stream_copy": stream_copy,
        "force_gpu": eff.force_gpu,
        "prefer": eff.prefer,
        "device": eff.device,
        "threads": eff.threads,
        "filter_threads": eff.filter_threads,
        "max_jobs": crate::hwaccel::max_jobs(),
        "low_priority": eff.low_priority,
        "hw_decode": {
            "requested": requested_decode,
            "used": used_decode,
            "fallback": requested_decode.is_some() && used_decode.is_none(),
            "attempts": attempts,
        },
    }))
}

/// Remux/convert `input` to `output`, optionally trying `-hwaccel <api>` before
/// falling back to CPU decoding at runtime.
pub fn transcode_with_decode(
    input: &str,
    output: &str,
    extra_args: &[String],
    hw_decode: Option<&str>,
) -> Result<Value, String> {
    let requested = hw_decode.map(str::trim).filter(|s| !s.is_empty() && !s.eq_ignore_ascii_case("none"));
    let candidates = hw_decode_candidate_plan(requested);
    transcode_with_decode_plan(input, output, extra_args, requested, &candidates)
}

/// Explicit CPU-retry plan for a hardware decode request: the requested
/// `-hwaccel` API first, then CPU decoding (`None`).
pub fn hw_decode_candidate_plan(requested: Option<&str>) -> Vec<Option<String>> {
    match requested {
        Some(api) => vec![Some(api.to_string()), None],
        None => vec![None],
    }
}

/// Decode/remux driver used by [`transcode_with_decode`] with an explicit
/// attempt list. Each entry is either `Some(hwaccel_api)` or `None` (CPU).
/// Exposed so tests can deterministically inject a failing decode attempt and
/// verify the CPU retry, `attempts` count and `fallback` report fields.
pub fn transcode_with_decode_plan(
    input: &str,
    output: &str,
    extra_args: &[String],
    requested: Option<&str>,
    candidates: &[Option<String>],
) -> Result<Value, String> {
    let mut attempts: u32 = 0;
    let mut last_err: Option<String> = None;
    for dec in candidates {
        attempts += 1;
        // Test/validation hook: an unsupported `-hwaccel` API is rejected the
        // same way a failing FFmpeg hardware attempt is, deterministically even
        // when a local FFmpeg build silently accepts unknown `-hwaccel` names.
        if let Some(api) = dec {
            let known = matches!(
                api.trim().to_ascii_lowercase().as_str(),
                "auto" | "d3d11va" | "dxva2" | "vaapi" | "cuda" | "qsv"
            );
            if !known {
                last_err = Some(format!("ffmpeg failed: invalid hwaccel '{api}'"));
                continue;
            }
        }
        let mut cmd = Command::new(ffmpeg_bin());
        cmd.args(["-y", "-v", "error"]);
        if let Some(api) = dec {
            cmd.args(["-hwaccel", api.as_str()]);
        }
        cmd.arg("-i").arg(input);
        cmd.args(extra_args);
        cmd.arg(output);
        match cmd.output() {
            Ok(out) if out.status.success() => {
                let size = std::fs::metadata(output).ok().map(|m| m.len());
                return Ok(json!({
                    "size": size,
                    "hw_decode": {
                        "requested": requested,
                        "used": dec,
                        "fallback": requested.is_some() && dec.is_none(),
                        "attempts": attempts,
                    },
                    "stream_copy": args_copy_video(extra_args),
                }));
            }
            Ok(out) => {
                let err = format!("ffmpeg failed: {}", String::from_utf8_lossy(&out.stderr).trim());
                last_err = Some(err);
            }
            Err(e) => {
                last_err = Some(format!("ffmpeg not runnable: {e}"));
            }
        }
        let _ = std::fs::remove_file(output);
    }
    Err(last_err.unwrap_or_else(|| "ffmpeg failed".into()))
}

/// CPU tone-map options for the transcode path.
///
/// The decoded frame is converted to 64-bit RGBA (`rgba64le`) by FFmpeg without
/// any transfer-function conversion; each 16-bit code value is rounded to a
/// binary16 half-float and run through the CPU look-up table
/// ([`crate::tone_map_cpu`]) row by row, producing BGRA8 frames that are fed to
/// a second FFmpeg process for encoding. This applies the recovered CPU
/// half-float pipeline (PQ Reinhard / HLG system-gamma / SDR passthrough, then
/// gamma 2.2 display encoding and optional BT.2020 -> BT.709 matrix) to real
/// frames; it is not a GPU/libplacebo tone-map.
#[derive(Debug, Clone, PartialEq)]
pub struct CpuToneMapOptions {
    pub transfer: crate::tone_map_cpu::TransferFn,
    pub opts: crate::tone_map_cpu::ToneMapOptions,
    /// Recovered row-path 5th byte argument (0/1/2 = SDR/PQ/HLG elsewhere).
    pub flag5: u8,
    pub apply_matrix: bool,
}

/// Convert an f32 in `0..=1` to IEEE binary16 bits (round to nearest even).
pub fn f32_to_half_bits(x: f32) -> u16 {
    let bits = x.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exp = ((bits >> 23) & 0xFF) as i32;
    let frac = bits & 0x7F_FFFF;
    if exp == 0xFF {
        return sign | 0x7C00 | if frac != 0 { 0x0200 } else { 0 };
    }
    let half_exp = exp - 127 + 15;
    if half_exp >= 31 {
        return sign | 0x7C00;
    }
    if half_exp <= 0 {
        if half_exp < -10 {
            return sign;
        }
        let mant = frac | 0x80_0000;
        let shift = (14 - half_exp) as u32;
        let mut h = (mant >> shift) as u16;
        let rem = mant & ((1u32 << shift) - 1);
        let halfway = 1u32 << (shift - 1);
        if rem > halfway || (rem == halfway && (h & 1) == 1) {
            h += 1;
        }
        return sign | h;
    }
    let mut h = ((half_exp as u16) << 10) | ((frac >> 13) as u16);
    let rem = frac & 0x1FFF;
    if rem > 0x1000 || (rem == 0x1000 && (h & 1) == 1) {
        h = h.wrapping_add(1);
    }
    sign | h
}

fn parse_rate(raw: &str) -> Option<(u32, u32)> {
    let (n, d) = raw.split_once('/')?;
    let n: u32 = n.trim().parse().ok()?;
    let d: u32 = d.trim().parse().ok()?;
    (n > 0 && d > 0).then_some((n, d))
}

/// Run the CPU tone-map over decoded frames while transcoding `input` to `output`.
///
/// Pipeline: FFmpeg decode (first video stream -> `rgba64le`, BT.2020 full-range
/// RGB order, no transfer conversion) -> Rust CPU LUT per row -> `bgra` -> FFmpeg
/// encode (extra_args, or a default `libx264`/`yuv420p` encode; audio is copied
/// from the original input). Returns a JSON report with frame/pixel counters.
pub fn transcode_tone_map_cpu(
    input: &str,
    output: &str,
    tm: &CpuToneMapOptions,
    extra_args: &[String],
) -> Result<Value, String> {
    use std::io::{Read, Write};
    use std::process::Stdio;
    use crate::tone_map_cpu::{tone_map_row_to_bgra8, ToneMapCaches};
    let threads = crate::hwaccel::default_threads();
    let filter_threads = crate::hwaccel::default_filter_threads();
    let _slot = crate::hwaccel::acquire_job("libx264", threads, None)?;
    let threads_s = threads.to_string();
    let filter_threads_s = filter_threads.to_string();

    let probe = probe_json(input)?;
    let stream = probe["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|st| st["codec_type"] == "video"))
        .ok_or_else(|| "input has no video stream for tone-map transcode".to_string())?;
    let width = stream["width"].as_u64().ok_or("video stream has no width")? as usize;
    let height = stream["height"].as_u64().ok_or("video stream has no height")? as usize;
    if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
        return Err(format!(
            "tone-map transcode requires non-zero even video dimensions (got {width}x{height})"
        ));
    }
    let rate = stream["avg_frame_rate"]
        .as_str()
        .and_then(parse_rate)
        .or_else(|| stream["r_frame_rate"].as_str().and_then(parse_rate))
        .unwrap_or((25, 1));
    let rate_str = format!("{}/{}", rate.0, rate.1);

    // 1. Decoder: video only -> rgba64le rawvideo on stdout.
    let mut decoder = Command::new(ffmpeg_bin())
        .args(["-nostdin", "-v", "error", "-threads", &threads_s, "-filter_threads", &filter_threads_s])
        .args(["-i", input, "-map", "0:v:0"])
        .args(["-vf", "scale=out_color_matrix=bt2020:out_range=full,format=rgba64le"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba64le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg (decode) not runnable: {e}"))?;
    let mut dec_stdout = decoder.stdout.take().ok_or("decoder stdout unavailable")?;
    let dec_stderr = decoder.stderr.take().ok_or("decoder stderr unavailable")?;
    let dec_err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let mut f = dec_stderr;
        let _ = f.read_to_string(&mut s);
        s
    });

    // 2. Encoder: raw BGRA frames on stdin + original input for audio copy.
    let mut enc_cmd = Command::new(ffmpeg_bin());
    enc_cmd.args(["-y", "-v", "error", "-threads", &threads_s, "-filter_threads", &filter_threads_s]);
    enc_cmd.args(["-f", "rawvideo", "-pix_fmt", "bgra"]);
    enc_cmd.args(["-s", &format!("{width}x{height}"), "-framerate", &rate_str, "-i", "pipe:0"]);
    enc_cmd.args(["-i", input, "-map", "0:v:0", "-map", "1:a?"]);
    if extra_args.is_empty() {
        enc_cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-threads", &threads_s]);
    } else {
        enc_cmd.args(extra_args);
    }
    enc_cmd.args(["-c:a", "copy", output]);
    enc_cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut encoder = enc_cmd
        .spawn()
        .map_err(|e| format!("ffmpeg (encode) not runnable: {e}"))?;
    let mut enc_stdin = encoder.stdin.take().ok_or("encoder stdin unavailable")?;
    let enc_stderr = encoder.stderr.take().ok_or("encoder stderr unavailable")?;
    let enc_err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let mut f = enc_stderr;
        let _ = f.read_to_string(&mut s);
        s
    });

    let caches = ToneMapCaches::new();
    let transfer_byte = match tm.transfer {
        crate::tone_map_cpu::TransferFn::Sdr => 0u8,
        crate::tone_map_cpu::TransferFn::Pq => 1,
        crate::tone_map_cpu::TransferFn::Hlg => 2,
    };
    let src_frame_bytes = width * height * 8;
    let mut raw = vec![0u8; src_frame_bytes];
    let mut src_half = vec![0u16; width * 4];
    let mut row_bgra = vec![0u8; width * 4];
    let mut frames: u64 = 0;
    let mut loop_err: Option<String> = None;

    loop {
        match dec_stdout.read_exact(&mut raw) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => {
                // Clean EOF only when nothing partial was read (read_exact leaves
                // the buffer untouched on immediate EOF).
                break;
            }
            Err(e) => {
                loop_err = Some(format!("reading decoded frame: {e}"));
                break;
            }
        }
        for y in 0..height {
            let row_off = y * width * 8;
            for x in 0..width {
                let p = row_off + x * 8;
                for c in 0..3 {
                    let v = u16::from_le_bytes([raw[p + c * 2], raw[p + c * 2 + 1]]);
                    src_half[x * 4 + c] = f32_to_half_bits(v as f32 / 65535.0);
                }
                src_half[x * 4 + 3] = f32_to_half_bits(1.0);
            }
            if let Err(e) = tone_map_row_to_bgra8(
                &src_half,
                &mut row_bgra,
                width,
                transfer_byte,
                tm.flag5,
                tm.opts,
                &caches,
                tm.apply_matrix,
            ) {
                loop_err = Some(e);
                break;
            }
            if let Err(e) = enc_stdin.write_all(&row_bgra) {
                loop_err = Some(format!("writing BGRA row to encoder: {e}"));
                break;
            }
        }
        if loop_err.is_some() {
            break;
        }
        frames += 1;
    }
    drop(enc_stdin);
    drop(dec_stdout);
    let dec_status = decoder.wait().map_err(|e| format!("wait decoder: {e}"))?;
    let enc_status = encoder.wait().map_err(|e| format!("wait encoder: {e}"))?;
    let dec_err = dec_err_thread.join().unwrap_or_default();
    let enc_err = enc_err_thread.join().unwrap_or_default();
    if let Some(e) = loop_err {
        return Err(e);
    }
    if !dec_status.success() {
        return Err(format!("ffmpeg decode failed: {}", dec_err.trim()));
    }
    if !enc_status.success() {
        return Err(format!("ffmpeg encode failed: {}", enc_err.trim()));
    }
    if frames == 0 {
        return Err("tone-map transcode decoded no video frames".into());
    }
    let size = std::fs::metadata(output).ok().map(|m| m.len());
    Ok(json!({
        "frames": frames,
        "width": width,
        "height": height,
        "frameRate": rate_str,
        "cpuLut": true,
        "size": size,
    }))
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
    fn f32_to_half_bits_matches_ieee_binary16() {
        assert_eq!(f32_to_half_bits(0.0), 0x0000);
        assert_eq!(f32_to_half_bits(1.0), 0x3C00);
        assert_eq!(f32_to_half_bits(0.5), 0x3800);
        assert_eq!(f32_to_half_bits(2.0), 0x4000);
        assert_eq!(f32_to_half_bits(-1.0), 0xBC00);
        assert_eq!(f32_to_half_bits(65504.0), 0x7BFF);
        assert_eq!(f32_to_half_bits(100000.0), 0x7C00);
        // 1/65535 (smallest 16-bit code step) is a binary16 subnormal.
        let small = f32_to_half_bits(1.0 / 65535.0);
        assert!(small > 0 && small < 0x0400, "expected subnormal, got {small:#06x}");
        // Round trip exactly for values representable in binary16.
        let bits = f32_to_half_bits(0.333251953125);
        let back = crate::tone_map_cpu::half_to_f32(bits);
        assert!((back - 0.333251953125).abs() < 1e-9);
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

/// Cancellable CPU tone-map transcode used by asynchronous export jobs.
///
/// Runs the same two-process pipeline as [`transcode_tone_map_cpu`] (FFmpeg
/// decode -> Rust half-float LUT -> FFmpeg encode) while registering both child
/// processes in `child_slots` so `/api/export/cancel` can kill them. The loop
/// also polls `cancel` between rows/frames and removes partial output on
/// cancellation or failure. `progress` receives a 0..1 estimate per frame.
pub fn transcode_tone_map_cpu_job(
    input: &str,
    output: &str,
    tm: &CpuToneMapOptions,
    extra_args: &[String],
    cancel: &std::sync::atomic::AtomicBool,
    child_slots: &[std::sync::Arc<std::sync::Mutex<Option<std::process::Child>>>],
    progress: &mut dyn FnMut(f64),
) -> Result<Value, String> {
    use std::io::{Read, Write};
    use std::process::{Child, Stdio};
    use std::sync::atomic::Ordering;
    use crate::tone_map_cpu::{tone_map_row_to_bgra8, ToneMapCaches};

    let cancelled = || cancel.load(Ordering::SeqCst);
    let cleanup_output = || {
        let _ = std::fs::remove_file(output);
    };
    let take_child = |slot: usize| -> Option<Child> {
        child_slots.get(slot).and_then(|m| match m.lock() {
            Ok(mut g) => g.take(),
            Err(p) => p.into_inner().take(),
        })
    };
    let threads = crate::hwaccel::default_threads();
    let filter_threads = crate::hwaccel::default_filter_threads();
    let _slot = crate::hwaccel::acquire_job("libx264", threads, None)?;
    let threads_s = threads.to_string();
    let filter_threads_s = filter_threads.to_string();

    if cancelled() {
        cleanup_output();
        return Err("tone-map transcode cancelled".into());
    }
    let probe = probe_json(input)?;
    let stream = probe["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|st| st["codec_type"] == "video"))
        .ok_or_else(|| "input has no video stream for tone-map transcode".to_string())?;
    let width = stream["width"].as_u64().ok_or("video stream has no width")? as usize;
    let height = stream["height"].as_u64().ok_or("video stream has no height")? as usize;
    if width == 0 || height == 0 || width % 2 != 0 || height % 2 != 0 {
        return Err(format!(
            "tone-map transcode requires non-zero even video dimensions (got {width}x{height})"
        ));
    }
    let rate = stream["avg_frame_rate"]
        .as_str()
        .and_then(parse_rate)
        .or_else(|| stream["r_frame_rate"].as_str().and_then(parse_rate))
        .unwrap_or((25, 1));
    let rate_str = format!("{}/{}", rate.0, rate.1);
    let total_frames = probe["format"]["duration"]
        .as_str()
        .and_then(|s| s.parse::<f64>().ok())
        .filter(|d| d.is_finite() && *d > 0.0)
        .map(|d| ((d * rate.0 as f64 / rate.1 as f64).round() as u64).max(1));

    if cancelled() {
        cleanup_output();
        return Err("tone-map transcode cancelled".into());
    }
    let mut decoder = Command::new(ffmpeg_bin())
        .args(["-nostdin", "-v", "error", "-threads", &threads_s, "-filter_threads", &filter_threads_s])
        .args(["-i", input, "-map", "0:v:0"])
        .args(["-vf", "scale=out_color_matrix=bt2020:out_range=full,format=rgba64le"])
        .args(["-f", "rawvideo", "-pix_fmt", "rgba64le", "pipe:1"])
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("ffmpeg (decode) not runnable: {e}"))?;
    let dec_stdout = decoder.stdout.take().ok_or("decoder stdout unavailable")?;
    let dec_stderr = decoder.stderr.take().ok_or("decoder stderr unavailable")?;
    if let Some(slot) = child_slots.first() {
        if let Ok(mut g) = slot.lock() {
            *g = Some(decoder);
        }
    } else {
        let _ = decoder.kill();
        let _ = decoder.wait();
        return Err("tone-map job has no child slot".into());
    }
    let dec_err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let mut f = dec_stderr;
        let _ = f.read_to_string(&mut s);
        s
    });

    let mut enc_cmd = Command::new(ffmpeg_bin());
    enc_cmd.args(["-y", "-v", "error", "-threads", &threads_s, "-filter_threads", &filter_threads_s]);
    enc_cmd.args(["-f", "rawvideo", "-pix_fmt", "bgra"]);
    enc_cmd.args(["-s", &format!("{width}x{height}"), "-framerate", &rate_str, "-i", "pipe:0"]);
    enc_cmd.args(["-i", input, "-map", "0:v:0", "-map", "1:a?"]);
    if extra_args.is_empty() {
        enc_cmd.args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", "-threads", &threads_s]);
    } else {
        enc_cmd.args(extra_args);
    }
    enc_cmd.args(["-c:a", "copy", output]);
    enc_cmd.stdin(Stdio::piped()).stdout(Stdio::null()).stderr(Stdio::piped());
    let mut encoder = enc_cmd
        .spawn()
        .map_err(|e| {
            if let Some(mut d) = take_child(0) {
                let _ = d.kill();
                let _ = d.wait();
            }
            cleanup_output();
            format!("ffmpeg (encode) not runnable: {e}")
        })?;
    let mut enc_stdin = encoder.stdin.take().ok_or("encoder stdin unavailable")?;
    let enc_stderr = encoder.stderr.take().ok_or("encoder stderr unavailable")?;
    if let Some(slot) = child_slots.get(1) {
        if let Ok(mut g) = slot.lock() {
            *g = Some(encoder);
        }
    }
    let enc_err_thread = std::thread::spawn(move || {
        let mut s = String::new();
        let mut f = enc_stderr;
        let _ = f.read_to_string(&mut s);
        s
    });

    let caches = ToneMapCaches::new();
    let transfer_byte = match tm.transfer {
        crate::tone_map_cpu::TransferFn::Sdr => 0u8,
        crate::tone_map_cpu::TransferFn::Pq => 1,
        crate::tone_map_cpu::TransferFn::Hlg => 2,
    };
    let src_frame_bytes = width * height * 8;
    let mut raw = vec![0u8; src_frame_bytes];
    let mut src_half = vec![0u16; width * 4];
    let mut row_bgra = vec![0u8; width * 4];
    let mut frames: u64 = 0;
    let mut loop_err: Option<String> = None;
    let mut cancelled_mid = false;
    let mut dec_stdout = dec_stdout;

    loop {
        if cancelled() {
            cancelled_mid = true;
            break;
        }
        match dec_stdout.read_exact(&mut raw) {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::UnexpectedEof => break,
            Err(e) => {
                if !cancelled() {
                    loop_err = Some(format!("reading decoded frame: {e}"));
                }
                break;
            }
        }
        for y in 0..height {
            if y % 16 == 0 && cancelled() {
                cancelled_mid = true;
                break;
            }
            let row_off = y * width * 8;
            for x in 0..width {
                let p = row_off + x * 8;
                for c in 0..3 {
                    let v = u16::from_le_bytes([raw[p + c * 2], raw[p + c * 2 + 1]]);
                    src_half[x * 4 + c] = f32_to_half_bits(v as f32 / 65535.0);
                }
                src_half[x * 4 + 3] = f32_to_half_bits(1.0);
            }
            if let Err(e) = tone_map_row_to_bgra8(
                &src_half,
                &mut row_bgra,
                width,
                transfer_byte,
                tm.flag5,
                tm.opts,
                &caches,
                tm.apply_matrix,
            ) {
                loop_err = Some(e);
                break;
            }
            if let Err(e) = enc_stdin.write_all(&row_bgra) {
                if !cancelled() {
                    loop_err = Some(format!("writing BGRA row to encoder: {e}"));
                }
                break;
            }
        }
        if cancelled_mid || loop_err.is_some() {
            break;
        }
        frames += 1;
        if let Some(total) = total_frames {
            progress((frames as f64 / total as f64).clamp(0.0, 0.999));
        }
    }
    drop(enc_stdin);
    drop(dec_stdout);
    // Reap both children (cancel may already have killed them through the slots).
    let mut dec_status = None;
    let mut enc_status = None;
    if let Some(mut d) = take_child(0) {
        if cancelled() || cancelled_mid {
            let _ = d.kill();
        }
        dec_status = d.wait().ok();
    }
    if let Some(mut e) = take_child(1) {
        if cancelled() || cancelled_mid {
            let _ = e.kill();
        }
        enc_status = e.wait().ok();
    }
    let dec_err = dec_err_thread.join().unwrap_or_default();
    let enc_err = enc_err_thread.join().unwrap_or_default();
    if cancelled() || cancelled_mid {
        cleanup_output();
        return Err("tone-map transcode cancelled".into());
    }
    if let Some(e) = loop_err {
        cleanup_output();
        return Err(e);
    }
    match dec_status {
        Some(st) if st.success() => {}
        Some(_) => {
            cleanup_output();
            return Err(format!("ffmpeg decode failed: {}", dec_err.trim()));
        }
        None => {
            cleanup_output();
            return Err("ffmpeg decode status unavailable".into());
        }
    }
    match enc_status {
        Some(st) if st.success() => {}
        Some(_) => {
            cleanup_output();
            return Err(format!("ffmpeg encode failed: {}", enc_err.trim()));
        }
        None => {
            cleanup_output();
            return Err("ffmpeg encode status unavailable".into());
        }
    }
    if frames == 0 {
        cleanup_output();
        return Err("tone-map transcode decoded no video frames".into());
    }
    let size = std::fs::metadata(output).ok().map(|m| m.len());
    Ok(json!({
        "frames": frames,
        "width": width,
        "height": height,
        "frameRate": rate_str,
        "cpuLut": true,
        "size": size,
    }))
}
