//! End-to-end tests: real MP4 bytes on disk -> Engine start_server/inspect -> CLI `inspect`.
use std::io::Write;
use std::process::{Command, Stdio};

use opensight_engine::Engine;

fn bx(typ: &str, body: &[u8]) -> Vec<u8> {
    let mut v = ((body.len() + 8) as u32).to_be_bytes().to_vec();
    v.extend_from_slice(typ.as_bytes());
    v.extend_from_slice(body);
    v
}

fn trak(handler: &str) -> Vec<u8> {
    let mut hdlr = vec![0u8; 8];
    hdlr.extend_from_slice(handler.as_bytes());
    hdlr.extend_from_slice(&[0u8; 12]);
    bx("trak", &bx("mdia", &bx("hdlr", &hdlr)))
}

fn sample_mp4() -> Vec<u8> {
    let mut ftyp_body = b"mp42".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 0, 0]);
    ftyp_body.extend_from_slice(b"mp42isom");
    let ftyp = bx("ftyp", &ftyp_body);
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&600u32.to_be_bytes()); // timescale
    mvhd[16..20].copy_from_slice(&1800u32.to_be_bytes()); // duration = 3 s
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(trak("vide"));
    moov_body.extend(trak("soun"));
    moov_body.extend(trak("text"));
    let moov = bx("moov", &moov_body);
    let mdat = bx("mdat", &[1u8; 32]);
    [ftyp, moov, mdat].concat()
}

fn temp_mp4(name: &str) -> std::path::PathBuf {
    let mut p = std::env::temp_dir();
    p.push(format!("opensight_test_{}_{}.mp4", name, std::process::id()));
    std::fs::write(&p, sample_mp4()).unwrap();
    p
}

#[test]
fn engine_start_server_populates_document_from_mp4() {
    let path = temp_mp4("engine");
    let mut e = Engine::new();
    assert!(e.handle_text(&format!("start server 4242 {}", path.display())).is_empty());
    let c: serde_json::Value = serde_json::from_str(&e.handle_text("inspect container")[0]).unwrap();
    assert_eq!(c["video track count"], 1);
    assert_eq!(c["audio track count"], 1);
    assert_eq!(c["subtitle track count"], 1);
    assert_eq!(c["estimated duration"], 3000);
    let v: serde_json::Value = serde_json::from_str(&e.handle_text("inspect video")[0]).unwrap();
    assert_eq!(v["time scale"], 600);
    assert_eq!(v["frame count"], 90000); // 1800 * 30000 / 600
    let a: serde_json::Value = serde_json::from_str(&e.handle_text("inspect audio 0")[0]).unwrap();
    assert_eq!(a["label"], "Audio 1");
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cli_inspect_prints_real_probe_json() {
    let path = temp_mp4("cli");
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("inspect").arg(&path).output().unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["kind"], "container properties");
    assert_eq!(v["major brand"], "mp42");
    assert_eq!(v["estimated duration"], 3000);
    assert_eq!(v["video track count"], 1);
    assert_eq!(v["audio track count"], 1);
    let _ = std::fs::remove_file(&path);
}

#[test]
fn cli_engine_repl_answers_version() {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let mut child = Command::new(exe)
        .arg("engine")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.as_mut().unwrap().write_all(b"version\nnonsense command\nloop on\n").unwrap();
    let out = child.wait_with_output().unwrap();
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(text.contains("\"kind\":\"version\""), "got: {text}");
}

#[test]
fn cli_hdr_prints_tone_mapped_json() {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe)
        .args(["hdr", "pq", "0.5", "0.5", "0.5"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["kind"], "hdr tone map");
    assert_eq!(v["transfer"], "pq");
    let rgb = v["output"].as_array().unwrap();
    assert_eq!(rgb.len(), 3);
    for c in rgb {
        let x = c.as_f64().unwrap();
        assert!(x.is_finite() && (0.0..=1.0).contains(&x), "channel {x}");
    }
    let out = Command::new(exe)
        .args(["hdr", "hlg", "0.5", "0.5", "0.5"])
        .output()
        .unwrap();
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["transfer"], "hlg");
    let out = Command::new(exe).args(["hdr", "srgb", "0.5", "0.5", "0.5"]).output().unwrap();
    assert!(!out.status.success());
}

#[test]
fn cli_inspect_rejects_non_media() {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let out = Command::new(exe).arg("inspect").arg("C:/definitely/not/here.bin").output().unwrap();
    assert!(!out.status.success());
}
