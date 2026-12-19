//! OpenSight CLI — inspect, analyze, URI dispatch, Engine REPL, WebSocket server, Web GUI.
use std::io::{self, BufRead, Write};
use std::net::TcpListener;
use std::process::ExitCode;

use opensight_engine::engine::VERSION;
use opensight_engine::{ffmpeg, inspect, itunes, itunes_build, loudness, ui, uri, wav, ws, Engine};
use serde_json::json;

fn cmd_inspect(path: &str) -> ExitCode {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    match inspect::inspect_json(path, &bytes) {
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
    let report = inspect::analysis_report(path, &bytes);
    println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
    ExitCode::SUCCESS
}

fn cmd_uri(uri: &str) -> ExitCode {
    let action = uri::dispatch(uri);
    let mut out = action.to_json();
    if let Some(xml) = uri::to_xml_task(uri) {
        if let Some(obj) = out.as_object_mut() {
            obj.insert("xml".to_string(), json!(xml));
        }
    }
    println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
    ExitCode::SUCCESS
}

fn cmd_task(uri: &str) -> ExitCode {
    let Some(xml) = uri::to_xml_task(uri) else {
        eprintln!("opensight: unsupported URI or invalid task: {uri}");
        return ExitCode::from(3);
    };
    let mut eng = Engine::new();
    match uri::dispatch_task(&mut eng, uri) {
        Ok(replies) => {
            let out = json!({ "xml": xml, "replies": replies });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(3)
        }
    }
}

fn cmd_loudness(path: &str) -> ExitCode {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    match loudness::analyze_wav(&bytes) {
        Ok(report) => {
            let mut out = report.to_json();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("path".into(), json!(path));
            }
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e} ({path})");
            ExitCode::from(3)
        }
    }
}

fn cmd_itunes_validate(path: &str) -> ExitCode {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let doc: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("opensight: invalid JSON in {path}: {e}");
            return ExitCode::from(3);
        }
    };
    match itunes::validation_report(&doc) {
        Ok(report) => {
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(3)
        }
    }
}

fn cmd_itunes_build(path: &str, out_dir: Option<&str>) -> ExitCode {
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    let doc: serde_json::Value = match serde_json::from_str(&text) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("opensight: invalid JSON in {path}: {e}");
            return ExitCode::from(3);
        }
    };
    let default_out = std::path::PathBuf::from(out_dir.unwrap_or("itunes"));
    match itunes_build::build_package(&doc, &default_out) {
        Ok(report) => {
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(3)
        }
    }
}

fn cmd_hdr(mode: &str, r: &str, g: &str, b: &str) -> ExitCode {
    let (Ok(r), Ok(g), Ok(b)) = (r.parse::<f32>(), g.parse::<f32>(), b.parse::<f32>()) else {
        eprintln!("opensight: r, g, b must be numbers");
        return ExitCode::from(64);
    };
    let input = [r, g, b];
    match inspect::hdr_report(mode, input) {
        Ok(report) => {
            println!("{}", serde_json::to_string_pretty(&report).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: {e}");
            ExitCode::from(64)
        }
    }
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

fn cmd_transcode(input: &str, output: &str, extra: &[String]) -> ExitCode {
    match ffmpeg::transcode(input, output, extra) {
        Ok(()) => {
            println!(
                "{}",
                json!({"kind": "transcoded", "input": input, "output": output, "args": extra})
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

fn cmd_ui(port: &str, path: Option<&str>) -> ExitCode {
    let port_num: u16 = match port.parse() {
        Ok(p) if p > 1023 => p,
        _ => {
            eprintln!("opensight: port must be an integer > 1023");
            return ExitCode::from(64);
        }
    };
    let mut state = ui::UiState::new();
    if let Some(p) = path {
        if let Err(e) = state.inspect_path(p) {
            eprintln!("opensight: {e}");
            return ExitCode::from(match e.status {
                404 => 2, // cannot read (matches `inspect`)
                422 => 3, // unrecognised or malformed media
                _ => 64,
            });
        }
    }
    let listener = match TcpListener::bind(("127.0.0.1", port_num)) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("opensight: cannot bind 127.0.0.1:{port_num}: {e}");
            return ExitCode::from(6);
        }
    };
    eprintln!("opensight: Web GUI listening on http://127.0.0.1:{port_num} (Ctrl+C to stop)");
    let shared = std::sync::Arc::new(std::sync::Mutex::new(state));
    let _ = ui::serve(listener, shared);
    ExitCode::SUCCESS
}

fn usage() {
    eprintln!("opensight {VERSION}");
    eprintln!("usage:");
    eprintln!("  opensight inspect <file>                 probe MP4/MOV, WAV or MPEG-TS as JSON");
    eprintln!("  opensight analyze <file>                 run analysis providers and print findings JSON");
    eprintln!("  opensight uri <uri>                      parse switch:// URI as JSON (with task xml)");
    eprintln!("  opensight task <uri>                     convert URI to XML task and dispatch onto a fresh Engine as JSON");
    eprintln!("  opensight hdr <pq|hlg> <r> <g> <b>       tone-map encoded RGB (0..1) to SDR BT.709 as JSON");
    eprintln!("  opensight loudness <file.wav>            ITU-R BS.1770-4 loudness report for a PCM WAV as JSON");
    eprintln!("  opensight itunes-validate <json-file>    validate an iTunes Store Package JSON (package + optional media) as JSON");
    eprintln!("  opensight itunes-build <json-file> [out_dir] build an .itmsp folder + metadata.xml as JSON");
    eprintln!("  opensight ffprobe <file>                 ffprobe JSON bridge (optional FFmpeg install)");
    eprintln!("  opensight frame <in> <out.png> [at_secs] extract one frame via the FFmpeg bridge");
    eprintln!("  opensight transcode <in> <out> [ffmpeg args...] convert/remux via the FFmpeg bridge");
    eprintln!("  opensight engine [--open <file>]         line-oriented Engine protocol REPL (stdin)");
    eprintln!("  opensight trim-audio <in> <out> <ms> <ms> trim a PCM WAV to [start,end) (end 0 = EOF)");
    eprintln!("  opensight serve <port> <file>            WebSocket Engine server on 127.0.0.1:<port>");
    eprintln!("  opensight ui <port> [file]               Web GUI on http://127.0.0.1:<port> (optional file opened)");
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
        Some("task") => match args.get(1) {
            Some(u) => cmd_task(u),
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
        Some("loudness") => match args.get(1) {
            Some(p) => cmd_loudness(p),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("itunes-validate") => match args.get(1) {
            Some(p) => cmd_itunes_validate(p),
            None => {
                usage();
                ExitCode::from(64)
            }
        },
        Some("itunes-build") => match args.get(1) {
            Some(p) => cmd_itunes_build(p, args.get(2).map(String::as_str)),
            None => {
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
        Some("transcode") => match (args.get(1), args.get(2)) {
            (Some(i), Some(o)) => {
                let extra: Vec<String> = args.iter().skip(3).cloned().collect();
                cmd_transcode(i, o, &extra)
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
        Some("ui") => match args.get(1) {
            Some(port) => cmd_ui(port, args.get(2).map(String::as_str)),
            None => {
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
