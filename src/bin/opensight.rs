//! OpenSight CLI — inspect, analyze, URI dispatch, Engine REPL, and WebSocket server.
use std::io::{self, BufRead, Write};
use std::net::TcpListener;
use std::process::ExitCode;

use opensight_engine::engine::VERSION;
use opensight_engine::{
    analysis::{AnalysisContext, AnalysisEngine}, avi, ebml, ffmpeg, hdr, image, mpegts, mp4, uri,
    wav, ws, Engine,
};
use serde_json::{json, Value};

fn inspect_json(path: &str, bytes: &[u8]) -> Result<Value, String> {
    if let Ok(info) = mp4::probe_mp4(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "ISO-BMFF",
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(),
            "major brand": info.major_brand,
            "compatible brands": info.compatible_brands,
            "timescale": info.timescale,
            "duration": info.duration,
            "estimated duration": info.duration_millis,
            "video track count": info.video_tracks,
            "audio track count": info.audio_tracks,
            "subtitle track count": info.subtitle_tracks,
            "video codecs": info.video_codecs,
            "audio codecs": info.audio_codecs,
        }));
    }
    if let Ok(info) = wav::probe_wav(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "WAV",
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(),
            "format tag": info.format_tag, "channels": info.channels,
            "sample rate": info.sample_rate, "bits per sample": info.bits_per_sample,
            "data bytes": info.data_bytes, "estimated duration": info.duration_millis,
            "video track count": 0, "audio track count": 1, "subtitle track count": 0,
        }));
    }
    if let Ok(info) = mpegts::probe_ts(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "MPEG-TS",
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(),
            "packets": info.packets, "programs": info.programs,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams, "subtitle track count": 0,
        }));
    }
    if let Ok(info) = avi::probe_avi(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "AVI",
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(),
            "width": info.width, "height": info.height,
            "microseconds per frame": info.microseconds_per_frame,
            "total frames": info.total_frames,
            "estimated duration": info.duration_millis,
            "video track count": info.video_streams,
            "audio track count": info.audio_streams,
            "subtitle track count": info.text_streams,
        }));
    }
    if let Ok(info) = ebml::probe_ebml(bytes) {
        return Ok(json!({
            "kind": "container properties", "format": "Matroska",
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(),
            "doc type": info.doc_type, "timecode scale": info.timecode_scale,
            "duration": info.duration_units, "estimated duration": info.duration_millis,
            "video track count": info.video_tracks,
            "audio track count": info.audio_tracks,
            "subtitle track count": info.subtitle_tracks,
        }));
    }
    if let Ok(img) = image::probe_image(bytes) {
        return Ok(json!({
            "kind": "image properties", "format": img.format,
            "path": path,
            "file name": std::path::Path::new(path).file_name().and_then(|s| s.to_str()).unwrap_or(path),
            "size": bytes.len(), "width": img.width, "height": img.height,
        }));
    }
    Err("unrecognised or malformed media".into())
}

fn cmd_inspect(path: &str) -> ExitCode {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    match inspect_json(path, &bytes) {
        Ok(v) => {
            println!("{}", serde_json::to_string_pretty(&v).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e} ({path})");
            ExitCode::from(3)
        }
    }
}

fn cmd_analyze(path: &str) -> ExitCode {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let engine = AnalysisEngine::v1();
    let ctx = AnalysisContext::new(path, &bytes);
    let findings = engine.run(&ctx);
    let report = json!({
        "kind": "analysis",
        "path": path,
        "providers": engine.provider_names(),
        "finding count": findings.len(),
        "findings": findings.iter().map(|f| f.to_json()).collect::<Vec<_>>(),
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    ExitCode::SUCCESS
}

fn cmd_uri(uri: &str) -> ExitCode {
    let action = uri::dispatch(uri);
    println!("{}", serde_json::to_string_pretty(&action.to_json()).unwrap_or_default());
    ExitCode::SUCCESS
}

fn cmd_hdr(mode: &str, r: &str, g: &str, b: &str) -> ExitCode {
    let (Ok(r), Ok(g), Ok(b)) = (r.parse::<f32>(), g.parse::<f32>(), b.parse::<f32>()) else {
        eprintln!("opensight: r, g, b must be numbers");
        return ExitCode::from(64);
    };
    let cfg = hdr::ToneMapConfig::default();
    let input = [r, g, b];
    let (transfer, output) = match mode.to_ascii_lowercase().as_str() {
        "pq" => (
            "pq",
            hdr::tone_map_pq_to_sdr(input, &cfg),
        ),
        "hlg" => (
            "hlg",
            hdr::tone_map_hlg_to_sdr(input, &cfg),
        ),
        _ => {
            eprintln!("opensight: transfer must be pq or hlg");
            return ExitCode::from(64);
        }
    };
    let report = json!({
        "kind": "hdr tone map",
        "transfer": transfer,
        "input": input,
        "output": output,
        "config": {
            "max_display_luminance": cfg.max_display_luminance,
            "hlg_gamma": cfg.hlg_gamma,
            "view_exposure_gain": cfg.view_exposure_gain,
        },
    });
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    ExitCode::SUCCESS
}

fn cmd_ffprobe(path: &str) -> ExitCode {
    match ffmpeg::probe_json(path) {
        Ok(probe) => {
            let out = json!({ "kind": "ffprobe", "path": path, "probe": probe });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(6)
        }
    }
}

fn cmd_frame(input: &str, output: &str, at_secs: f64) -> ExitCode {
    match ffmpeg::extract_frame(input, output, at_secs) {
        Ok(()) => {
            println!(
                "{}",
                json!({"kind": "frame extracted", "input": input, "output": output, "at_secs": at_secs})
            );
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(6)
        }
    }
}

fn cmd_engine(open: Option<String>) -> ExitCode {
    let mut eng = Engine::new();
    if let Some(p) = open {
        let _ = eng.handle_text(&format!("start server 20000 {p}"));
    }
    let stdin = io::stdin();
    let mut out = io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        for reply in eng.handle_text(&line) {
            let _ = writeln!(out, "{reply}");
        }
    }
    ExitCode::SUCCESS
}

fn cmd_trim_audio(input: &str, output: &str, start_ms: u64, end_ms: u64) -> ExitCode {
    let bytes = match std::fs::read(input) {
        Ok(b) => b,
        Err(e) => { eprintln!("opensight: cannot read {input}: {e}"); return ExitCode::from(2); }
    };
    match wav::trim_wav(&bytes, start_ms, end_ms) {
        Ok(trimmed) => {
            if let Err(e) = std::fs::write(output, &trimmed) {
                eprintln!("opensight: cannot write {output}: {e}");
                return ExitCode::from(2);
            }
            // report what was written by re-probing
            match wav::probe_wav(&trimmed) {
                Ok(info) => println!("{}", serde_json::to_string_pretty(&json!({
                    "kind": "wav trim", "input": input, "output": output,
                    "start_ms": start_ms, "end_ms": end_ms,
                    "duration_millis": info.duration_millis,
                    "data_bytes": info.data_bytes, "channels": info.channels,
                    "sample rate": info.sample_rate, "bits per sample": info.bits_per_sample,
                })).unwrap_or_default()),
                Err(e) => eprintln!("opensight: wrote {output} but probe failed: {e}"),
            }
            ExitCode::SUCCESS
        }
        Err(e) => { eprintln!("opensight: trim failed: {e}"); ExitCode::from(3) }
    }
}

fn cmd_serve(port: &str, path: &str) -> ExitCode {
    let port_num: u16 = match port.parse() {
        Ok(p) if p > 1023 => p,
        _ => {
            eprintln!("opensight: port must be an integer > 1023");
            return ExitCode::from(64);
        }
    };
    let mut eng = Engine::new();
    let replies = eng.handle_text(&format!("start server {port_num} {path}"));
    if let Some(first) = replies.first() {
        eprintln!("opensight: {first}");
        return ExitCode::from(5);
    }
    let listener = match TcpListener::bind(("127.0.0.1", port_num)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("opensight: cannot bind 127.0.0.1:{port_num}: {e}");
            return ExitCode::from(6);
        }
    };
    eprintln!("opensight: WebSocket Engine listening on ws://127.0.0.1:{port_num} (Ctrl+C to stop)");
    let shared = std::sync::Arc::new(std::sync::Mutex::new(eng));
    let _ = ws::serve_shared(shared, listener);
    ExitCode::SUCCESS
}

fn usage() {
    eprintln!("opensight {VERSION}");
    eprintln!("usage:");
    eprintln!("  opensight inspect <file>                 probe MP4/MOV, WAV or MPEG-TS as JSON");
    eprintln!("  opensight analyze <file>                 run analysis providers and print findings JSON");
    eprintln!("  opensight uri <uri>                      parse switch:// / switch-license:// URI as JSON");
    eprintln!("  opensight hdr <pq|hlg> <r> <g> <b>       tone-map encoded RGB (0..1) to SDR BT.709 as JSON");
    eprintln!("  opensight ffprobe <file>                 ffprobe JSON bridge (optional FFmpeg install)");
    eprintln!("  opensight frame <in> <out.png> [at_secs] extract one frame via the FFmpeg bridge");
    eprintln!("  opensight engine [--open <file>]         line-oriented Engine protocol REPL (stdin)");
    eprintln!("  opensight trim-audio <in> <out> <ms> <ms> trim a PCM WAV to [start,end) (end 0 = EOF)");
    eprintln!("  opensight serve <port> <file>            WebSocket Engine server on 127.0.0.1:<port>");
    eprintln!("  opensight version");
}

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("version") | Some("--version") | Some("-V") => {
            println!("opensight {VERSION}");
            ExitCode::SUCCESS
        }
        Some("inspect") => match args.get(1) {
            Some(p) => cmd_inspect(p),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("analyze") => match args.get(1) {
            Some(p) => cmd_analyze(p),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("uri") => match args.get(1) {
            Some(u) => cmd_uri(u),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("hdr") => match (args.get(1), args.get(2), args.get(3), args.get(4)) {
            (Some(m), Some(r), Some(g), Some(b)) => cmd_hdr(m, r, g, b),
            _ => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("ffprobe") => match args.get(1) {
            Some(p) => cmd_ffprobe(p),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("frame") => match (args.get(1), args.get(2)) {
            (Some(i), Some(o)) => {
                let at = args.get(3).and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0);
                cmd_frame(i, o, at)
            }
            _ => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("engine") => {
            if args.get(1).map(String::as_str) == Some("--open") {
                match args.get(2) {
                    Some(p) => cmd_engine(Some(p.clone())),
                    None => {
                        usage();
                        ExitCode::from(64)
                    }
                }
            } else {
                cmd_engine(None)
            }
        }
        Some("trim-audio") => match (args.get(1), args.get(2), args.get(3), args.get(4)) {
            (Some(i), Some(o), Some(s), Some(e)) => match (s.parse::<u64>(), e.parse::<u64>()) {
                (Ok(start), Ok(end)) => cmd_trim_audio(i, o, start, end),
                _ => { usage(); ExitCode::from(64) }
            },
            _ => { usage(); ExitCode::from(64) }
        },
        Some("serve") => match (args.get(1), args.get(2)) {
            (Some(port), Some(p)) => cmd_serve(port, p),
            _ => {
                usage();
                ExitCode::from(64)
            }
        },
        _ => {
            usage();
            ExitCode::from(64)
        }
    }
}
