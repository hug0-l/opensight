//! OpenSight CLI — MVP: `inspect <file>`, `engine [--open <file>]`, `version`.
use std::io::{self, BufRead, Write};
use std::process::ExitCode;

use opensight_engine::engine::VERSION;
use opensight_engine::{probe_mp4, Engine};
use serde_json::json;

fn cmd_inspect(path: &str) -> ExitCode {
    let bytes = match std::fs::read(path) {
        Ok(b) => b,
        Err(e) => {
            eprintln!("opensight: cannot read {path}: {e}");
            return ExitCode::from(2);
        }
    };
    match probe_mp4(&bytes) {
        Ok(info) => {
            let out = json!({
                "kind": "container properties",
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
            });
            println!("{}", serde_json::to_string_pretty(&out).unwrap_or_default());
            ExitCode::SUCCESS
        }
        Err(e) => {
            eprintln!("opensight: unsupported or malformed media ({path}): {e}");
            ExitCode::from(3)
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

fn usage() {
    eprintln!("opensight {VERSION}");
    eprintln!("usage:");
    eprintln!("  opensight inspect <file.mp4|mov>        probe container/stream info as JSON");
    eprintln!("  opensight engine [--open <file>]        line-oriented Engine protocol REPL (stdin)");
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
        _ => {
            usage();
            ExitCode::from(64)
        }
    }
}
