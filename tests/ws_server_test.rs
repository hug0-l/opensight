//! WebSocket Engine integration test: spawn `opensight serve <port> <mp4>`, do an RFC6455
//! handshake with std TcpStream, send masked text frames, parse server text frames.
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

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
    let mut ftyp_body = b"isom".to_vec();
    ftyp_body.extend_from_slice(&[0, 0, 2, 0]);
    ftyp_body.extend_from_slice(b"isommp42");
    let mut mvhd = vec![0u8; 20];
    mvhd[12..16].copy_from_slice(&1000u32.to_be_bytes());
    mvhd[16..20].copy_from_slice(&4000u32.to_be_bytes());
    let mut moov_body = bx("mvhd", &mvhd);
    moov_body.extend(trak("vide"));
    moov_body.extend(trak("soun"));
    [bx("ftyp", &ftyp_body), bx("moov", &moov_body), bx("mdat", &[0u8; 8])].concat()
}

fn recv_exact(s: &mut TcpStream, n: usize) -> Vec<u8> {
    let mut b = vec![0u8; n];
    s.read_exact(&mut b).unwrap();
    b
}

fn read_server_frame(s: &mut TcpStream) -> (u8, String) {
    let h = recv_exact(s, 2);
    let op = h[0] & 0x0F;
    let mut len = (h[1] & 0x7F) as usize;
    if len == 126 {
        let b = recv_exact(s, 2);
        len = u16::from_be_bytes([b[0], b[1]]) as usize;
    } else if len == 127 {
        let b = recv_exact(s, 8);
        len = u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]) as usize;
    }
    let payload = recv_exact(s, len);
    (op, String::from_utf8_lossy(&payload).into_owned())
}

fn send_client_frame(s: &mut TcpStream, opcode: u8, payload: &[u8]) {
    let mask = [0x12u8, 0x34, 0x56, 0x78];
    let mut frame = vec![0x80u8 | (opcode & 0x0F)]; // FIN + opcode
    let n = payload.len();
    if n < 126 {
        frame.push(0x80 | n as u8);
    } else if n <= u16::MAX as usize {
        frame.push(0x80 | 126);
        frame.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        frame.push(0x80 | 127);
        frame.extend_from_slice(&(n as u64).to_be_bytes());
    }
    frame.extend_from_slice(&mask);
    for (i, b) in payload.iter().enumerate() {
        frame.push(b ^ mask[i & 3]);
    }
    s.write_all(&frame).unwrap();
}

fn send_client_text(s: &mut TcpStream, text: &str) {
    send_client_frame(s, 0x1, text.as_bytes());
}

fn handshake(port: u16) -> TcpStream {
    let mut s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let req = "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    s.write_all(req.as_bytes()).unwrap();
    let mut resp = Vec::new();
    let mut buf = [0u8; 1];
    while !resp.ends_with(b"\r\n\r\n") {
        s.read_exact(&mut buf).unwrap();
        resp.push(buf[0]);
    }
    assert!(String::from_utf8_lossy(&resp).starts_with("HTTP/1.1 101"));
    s
}

fn spawn_server(port: u16, file: &std::path::Path) -> std::process::Child {
    let exe = env!("CARGO_BIN_EXE_opensight");
    let child = Command::new(exe)
        .args(["serve", &port.to_string(), file.to_str().unwrap()])
        .stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null())
        .spawn()
        .unwrap();
    let start = Instant::now();
    while TcpStream::connect(("127.0.0.1", port)).is_err() {
        assert!(start.elapsed() < Duration::from_secs(5), "server did not start");
        std::thread::sleep(Duration::from_millis(30));
    }
    child
}

fn free_port() -> u16 {
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    port
}

#[test]
fn websocket_supports_two_concurrent_clients() {
    let port = free_port();
    let mut file = std::env::temp_dir();
    file.push(format!("opensight_ws2_{}.mp4", std::process::id()));
    std::fs::write(&file, sample_mp4()).unwrap();
    let mut child = spawn_server(port, &file);
    let mut a = handshake(port);
    let mut b = handshake(port);
    send_client_text(&mut a, "version");
    send_client_text(&mut b, "inspect container");
    let (_, ta) = read_server_frame(&mut a);
    let (_, tb) = read_server_frame(&mut b);
    let va: serde_json::Value = serde_json::from_str(&ta).unwrap();
    let vb: serde_json::Value = serde_json::from_str(&tb).unwrap();
    assert_eq!(va["kind"], "version");
    assert_eq!(vb["kind"], "container properties");
    // interleaved requests on both connections still work
    send_client_text(&mut b, "version");
    send_client_text(&mut a, "inspect video");
    let (_, tb2) = read_server_frame(&mut b);
    let (_, ta2) = read_server_frame(&mut a);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&tb2).unwrap()["kind"], "version");
    assert_eq!(serde_json::from_str::<serde_json::Value>(&ta2).unwrap()["kind"], "video properties");
    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&file);
}

#[test]
fn websocket_accepts_and_ignores_incoming_binary_frames() {
    let port = free_port();
    let mut file = std::env::temp_dir();
    file.push(format!("opensight_wsbin_{}.mp4", std::process::id()));
    std::fs::write(&file, sample_mp4()).unwrap();
    let mut child = spawn_server(port, &file);
    let mut stream = handshake(port);

    // Native layout [0x01][BE32 frame][00 00 00][image bytes] as an incoming client frame.
    let payload = opensight_engine::ws::encode_video_frame(0x01020304, &[0xAA, 0xBB, 0xCC]);
    assert_eq!(
        payload,
        vec![0x01, 0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0xAA, 0xBB, 0xCC]
    );
    send_client_frame(&mut stream, 0x2, &payload);
    // Large binary frame (extended length) and empty binary frame are also ignored.
    send_client_frame(&mut stream, 0x2, &vec![0x5A; 300]);
    send_client_frame(&mut stream, 0x2, &[]);

    // No reply/close is produced for binary frames; the next frame is the text reply.
    send_client_text(&mut stream, "version");
    let (op, txt) = read_server_frame(&mut stream);
    assert_eq!(op, 0x1);
    assert_eq!(serde_json::from_str::<serde_json::Value>(&txt).unwrap()["kind"], "version");

    // Connection remains healthy for more commands.
    send_client_text(&mut stream, "inspect container");
    let (op, txt) = read_server_frame(&mut stream);
    assert_eq!(op, 0x1);
    assert_eq!(
        serde_json::from_str::<serde_json::Value>(&txt).unwrap()["kind"],
        "container properties"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&file);
}

#[test]
fn websocket_engine_serves_commands() {
    // find a free port
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);
    let mut file = std::env::temp_dir();
    file.push(format!("opensight_ws_{}.mp4", std::process::id()));
    std::fs::write(&file, sample_mp4()).unwrap();

    let exe = env!("CARGO_BIN_EXE_opensight");
    let mut child = Command::new(exe)
        .args(["serve", &port.to_string(), file.to_str().unwrap()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();

    // wait for listener
    let start = Instant::now();
    let mut stream = loop {
        match TcpStream::connect(("127.0.0.1", port)) {
            Ok(s) => break s,
            Err(_) if start.elapsed() < Duration::from_secs(5) => std::thread::sleep(Duration::from_millis(30)),
            Err(e) => {
                let _ = child.kill();
                panic!("server did not start: {e}");
            }
        }
    };
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

    // handshake
    let req = "GET / HTTP/1.1\r\nHost: 127.0.0.1\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Key: dGhlIHNhbXBsZSBub25jZQ==\r\nSec-WebSocket-Version: 13\r\n\r\n";
    stream.write_all(req.as_bytes()).unwrap();
    let mut resp = Vec::new();
    let mut buf = [0u8; 1];
    while !resp.ends_with(b"\r\n\r\n") {
        stream.read_exact(&mut buf).unwrap();
        resp.push(buf[0]);
    }
    let resp = String::from_utf8_lossy(&resp);
    assert!(resp.starts_with("HTTP/1.1 101"), "bad handshake: {resp}");
    // RFC 6455 example accept value for the sample key
    assert!(resp.contains("s3pPLMBiTxaQ9kYGzzhZRbK+xOo="), "accept mismatch: {resp}");

    // version
    send_client_text(&mut stream, "VeRsIoN");
    let (op, txt) = read_server_frame(&mut stream);
    assert_eq!(op, 1);
    let v: serde_json::Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(v["kind"], "version");

    // inspect container from the served file
    send_client_text(&mut stream, "inspect container");
    let (_, txt) = read_server_frame(&mut stream);
    let c: serde_json::Value = serde_json::from_str(&txt).unwrap();
    assert_eq!(c["kind"], "container properties");
    assert_eq!(c["audio track count"], 1);
    assert_eq!(c["video track count"], 1);
    assert_eq!(c["estimated duration"], 4000);

    // ping -> pong
    let mut ping = vec![0x89u8, 0x80 | 4, 0x01, 0x02, 0x03, 0x04];
    ping.extend_from_slice(&[b'a' ^ 1, b'b' ^ 2, b'c' ^ 3, b'd' ^ 4]);
    stream.write_all(&ping).unwrap();
    let (op, payload) = read_server_frame(&mut stream);
    assert_eq!(op, 0xA);
    assert_eq!(payload, "abcd");

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_file(&file);
}
