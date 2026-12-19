//! Minimal std-only WebSocket server (RFC 6455, text + binary frames) for the OpenSight Engine.
//! Incoming binary frames are accepted and ignored (native semantics); outgoing video frames
//! use [`encode_video_frame`] + [`write_binary_frame`].
use std::io::{self, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::{Arc, Mutex};

use crate::Engine;

const WS_GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut msg = data.to_vec();
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, item) in w.iter_mut().take(16).enumerate() {
            *item = u32::from_be_bytes([chunk[i * 4], chunk[i * 4 + 1], chunk[i * 4 + 2], chunk[i * 4 + 3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let (mut a, mut b, mut c, mut d, mut e) = (h[0], h[1], h[2], h[3], h[4]);
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | ((!b) & d), 0x5A827999u32),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a.rotate_left(5).wrapping_add(f).wrapping_add(e).wrapping_add(k).wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn base64_encode(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = ((b[0] as u32) << 16) | ((b[1] as u32) << 8) | b[2] as u32;
        out.push(T[((n >> 18) & 63) as usize] as char);
        out.push(T[((n >> 12) & 63) as usize] as char);
        out.push(if chunk.len() > 1 { T[((n >> 6) & 63) as usize] as char } else { '=' });
        out.push(if chunk.len() > 2 { T[(n & 63) as usize] as char } else { '=' });
    }
    out
}

pub fn accept_key(client_key: &str) -> String {
    let mut input = client_key.trim().as_bytes().to_vec();
    input.extend_from_slice(WS_GUID.as_bytes());
    base64_encode(&sha1(&input))
}

pub fn read_http_request(stream: &mut TcpStream) -> io::Result<String> {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 512];
    loop {
        let n = stream.read(&mut tmp)?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&tmp[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") || buf.len() > 16 * 1024 {
            break;
        }
    }
    Ok(String::from_utf8_lossy(&buf).into_owned())
}

fn header_value(req: &str, name: &str) -> Option<String> {
    for line in req.lines() {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case(name) {
                return Some(v.trim().to_string());
            }
        }
    }
    None
}

pub fn read_exact_into(stream: &mut TcpStream, buf: &mut [u8]) -> io::Result<()> {
    stream.read_exact(buf)
}

/// Read one WS frame: returns (opcode, payload).
pub fn read_frame(stream: &mut TcpStream) -> io::Result<(u8, Vec<u8>)> {
    let mut h = [0u8; 2];
    stream.read_exact(&mut h)?;
    let opcode = h[0] & 0x0F;
    let masked = (h[1] & 0x80) != 0;
    let len7 = h[1] & 0x7F;
    let len: u64 = match len7 {
        126 => {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b)?;
            u16::from_be_bytes(b) as u64
        }
        127 => {
            let mut b = [0u8; 8];
            stream.read_exact(&mut b)?;
            u64::from_be_bytes(b)
        }
        n => n as u64,
    };
    if len > 16 * 1024 * 1024 {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "frame too large"));
    }
    let mut mask = [0u8; 4];
    if masked {
        stream.read_exact(&mut mask)?;
    }
    let mut payload = vec![0u8; len as usize];
    stream.read_exact(&mut payload)?;
    if masked {
        for (i, b) in payload.iter_mut().enumerate() {
            *b ^= mask[i & 3];
        }
    }
    Ok((opcode, payload))
}

/// Write one unmasked frame (server → client).
pub fn write_frame(stream: &mut TcpStream, opcode: u8, payload: &[u8]) -> io::Result<()> {
    let mut out = Vec::with_capacity(payload.len() + 10);
    out.push(0x80 | (opcode & 0x0F));
    let n = payload.len();
    if n < 126 {
        out.push(n as u8);
    } else if n <= u16::MAX as usize {
        out.push(126);
        out.extend_from_slice(&(n as u16).to_be_bytes());
    } else {
        out.push(127);
        out.extend_from_slice(&(n as u64).to_be_bytes());
    }
    out.extend_from_slice(payload);
    stream.write_all(&out)?;
    stream.flush()
}

/// Encode one outgoing video binary-frame payload (native SW-01 layout):
/// `[0x01][frame_number BE32][0x00, 0x00, 0x00][image bytes]` (total N+8 bytes).
pub fn encode_video_frame(frame_number: u32, image_bytes: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(image_bytes.len() + 8);
    out.push(0x01);
    out.extend_from_slice(&frame_number.to_be_bytes());
    out.extend_from_slice(&[0x00, 0x00, 0x00]);
    out.extend_from_slice(image_bytes);
    out
}

/// Send one binary WebSocket frame (opcode 0x2, server → client, unmasked).
pub fn write_binary_frame(stream: &mut TcpStream, payload: &[u8]) -> io::Result<()> {
    write_frame(stream, 0x2, payload)
}

/// Handle one client connection: upgrade, then answer text frames via Engine::handle_text.
pub fn handle_connection(stream: &mut TcpStream, engine: &mut Engine) -> io::Result<()> {
    if !upgrade(stream)? {
        return Ok(());
    }
    loop {
        let (opcode, payload) = match read_frame(stream) {
            Ok(f) => f,
            Err(_) => break,
        };
        match opcode {
            0x1 => {
                let text = String::from_utf8_lossy(&payload).into_owned();
                for reply in engine.handle_text(&text) {
                    write_frame(stream, 0x1, reply.as_bytes())?;
                }
            }
            0x8 => {
                let _ = write_frame(stream, 0x8, &[]);
                break;
            }
            0x9 => {
                write_frame(stream, 0xA, &payload)?;
            }
            // Incoming binary frames are accepted and ignored (no reply, connection stays open).
            0x2 => {}
            _ => {}
        }
    }
    Ok(())
}

/// Serve Engine over WebSocket on an already-bound listener (single-threaded accept loop).
pub fn serve(engine: &mut Engine, listener: TcpListener) -> io::Result<()> {
    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                let _ = handle_connection(&mut stream, engine);
            }
            Err(_) => continue,
        }
    }
    Ok(())
}

fn upgrade(stream: &mut TcpStream) -> io::Result<bool> {
    let req = read_http_request(stream)?;
    let Some(key) = header_value(&req, "Sec-WebSocket-Key") else {
        let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nConnection: close\r\n\r\n");
        return Ok(false);
    };
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {}\r\n\r\n",
        accept_key(&key)
    );
    stream.write_all(resp.as_bytes())?;
    stream.flush()?;
    Ok(true)
}

/// Multi-client variant: the Engine is locked per message, each connection runs on its own thread.
pub fn handle_connection_locked(stream: &mut TcpStream, engine: &Mutex<Engine>) -> io::Result<()> {
    if !upgrade(stream)? {
        return Ok(());
    }
    loop {
        let (opcode, payload) = match read_frame(stream) {
            Ok(f) => f,
            Err(_) => break,
        };
        match opcode {
            0x1 => {
                let text = String::from_utf8_lossy(&payload).into_owned();
                let replies = engine.lock().map(|mut e| e.handle_text(&text)).unwrap_or_default();
                for reply in replies {
                    write_frame(stream, 0x1, reply.as_bytes())?;
                }
            }
            0x8 => {
                let _ = write_frame(stream, 0x8, &[]);
                break;
            }
            0x9 => {
                write_frame(stream, 0xA, &payload)?;
            }
            // Incoming binary frames are accepted and ignored (no reply, connection stays open).
            0x2 => {}
            _ => {}
        }
    }
    Ok(())
}

/// Serve Engine to many concurrent WebSocket clients (one thread per connection).
pub fn serve_shared(engine: Arc<Mutex<Engine>>, listener: TcpListener) -> io::Result<()> {
    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                let eng = Arc::clone(&engine);
                std::thread::spawn(move || {
                    let _ = handle_connection_locked(&mut stream, &eng);
                });
            }
            Err(_) => continue,
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encode_video_frame_exact_layout() {
        let out = encode_video_frame(0x01020304, &[0xAA, 0xBB, 0xCC]);
        assert_eq!(
            out,
            vec![0x01, 0x01, 0x02, 0x03, 0x04, 0x00, 0x00, 0x00, 0xAA, 0xBB, 0xCC]
        );
        assert_eq!(out.len(), 3 + 8);

        // zero frame number, empty image: just the 8-byte header
        assert_eq!(encode_video_frame(0, &[]), vec![0x01, 0, 0, 0, 0, 0, 0, 0]);

        // upper bound frame number is big-endian and truncated to 32 bits
        let max = encode_video_frame(u32::MAX, &[0x7F]);
        assert_eq!(&max[..8], &[0x01, 0xFF, 0xFF, 0xFF, 0xFF, 0x00, 0x00, 0x00]);
        assert_eq!(max[8], 0x7F);

        // 300-byte payload keeps the exact header and total length N+8
        let image = vec![0x5A; 300];
        let big = encode_video_frame(300, &image);
        assert_eq!(big.len(), 300 + 8);
        assert_eq!(&big[..8], &[0x01, 0x00, 0x00, 0x01, 0x2C, 0x00, 0x00, 0x00]);
        assert_eq!(&big[8..], &image[..]);
    }

    #[test]
    fn write_binary_frame_roundtrip_over_tcp() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = encode_video_frame(42, &[1, 2, 3, 4, 5]);
        let expected = payload.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            write_binary_frame(&mut stream, &expected).unwrap();
        });
        let mut client = TcpStream::connect(addr).unwrap();
        let (opcode, got) = read_frame(&mut client).unwrap();
        server.join().unwrap();
        assert_eq!(opcode, 0x2);
        assert_eq!(got, payload);
    }

    #[test]
    fn write_binary_frame_roundtrip_with_extended_length() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let payload = encode_video_frame(7, &vec![0x3C; 300]);
        let expected = payload.clone();
        let server = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            write_binary_frame(&mut stream, &expected).unwrap();
        });
        let mut client = TcpStream::connect(addr).unwrap();
        let (opcode, got) = read_frame(&mut client).unwrap();
        server.join().unwrap();
        assert_eq!(opcode, 0x2);
        assert_eq!(got.len(), 308);
        assert_eq!(got, payload);
    }
}
