//! Embedded OpenSight Web GUI and its std-only local HTTP server.
//!
//! The single-page UI lives in `ui/` at the repository root and is compiled into the
//! binary with `include_str!`. The server binds loopback only (the CLI decides the
//! address), answers one request per connection and closes it, and keeps the GUI state
//! (Engine console instance + currently inspected file) behind a mutex.
//!
//! Routes:
//! * `GET /`, `GET /ui/app.js`, `GET /ui/style.css` — embedded assets.
//! * `GET /api/state` — product/version, open-document summary, analysis findings and
//!   the Engine session summary (`engine`: video props, tracks, captions, flags, port).
//! * `POST /api/inspect` `{"path": "..."}` — probe + analyse a local file.
//! * `POST /api/command` `{"command": "..."}` — `Engine::handle_text` replies.
//! * `POST /api/hdr` `{"transfer": "pq|hlg", "rgb": [r, g, b]}` — tone-map report.
//! * `GET /api/media?path=...` — stream local media bytes with Content-Type and
//!   single-range `Range: bytes=...` support (200 full / 206 partial).
//! * `GET /api/frame?path=...&t=<secs>` — extract one PNG frame via FFmpeg (422 when
//!   FFmpeg is unavailable or fails).
//! * `POST /api/transcode` `{"input","output","args"?}` — run the optional FFmpeg bridge.
//! * `POST /api/loudness` `{"path": "..."}` — ITU-R BS.1770-4 loudness report for a WAV file.
//! * `POST /api/itunes/validate` `{"package": {...}, "media"?: {...}}` — iTunes Store
//!   Package metadata/profile validation report.
//! * `GET /api/conflicts/schema` — the 20 documented container-vs-essence conflict IDs.
//! * `POST /api/properties/editability` — DProperty editability bits per property.
//! * `POST /api/transcode` also accepts a `tone_map` option that runs the CPU LUT
//!   tone-map over decoded frames (FFmpeg rawvideo pipes).
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{json, Value};

use crate::engine::{Engine, VERSION};
use crate::inspect::{analysis_report, hdr_report, inspect_json};

/// Embedded GUI assets (root `ui/`).
pub const INDEX_HTML: &str = include_str!("../ui/index.html");
pub const APP_JS: &str = include_str!("../ui/app.js");
pub const STYLE_CSS: &str = include_str!("../ui/style.css");

/// Product name reported by the API and shown in the GUI.
pub const PRODUCT: &str = "OpenSight";

/// Maximum accepted HTTP request body (all API payloads are small).
pub const MAX_BODY_BYTES: usize = 64 * 1024;
/// Maximum accepted HTTP request head (request line + headers).
pub const MAX_HEAD_BYTES: usize = 16 * 1024;
/// Largest local media file `/api/media` will read/stream (512 MiB).
pub const MAX_MEDIA_BYTES: u64 = 512 * 1024 * 1024;

const CT_HTML: &str = "text/html; charset=utf-8";
const CT_JS: &str = "application/javascript; charset=utf-8";
const CT_CSS: &str = "text/css; charset=utf-8";
const CT_JSON: &str = "application/json; charset=utf-8";
const CT_PNG: &str = "image/png";

const SECURITY_HEADERS: &str = "X-Content-Type-Options: nosniff\r\n\
Referrer-Policy: no-referrer\r\n\
Content-Security-Policy: default-src 'none'; script-src 'self'; style-src 'self'; img-src 'self' data:; media-src 'self'; connect-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'\r\n";

/// One parsed HTTP request. `path` is the request target after the method
/// (path plus optional `?query`; routes split the query themselves).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    pub path: String,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

impl Request {
    /// Build a request with no body and no extra headers.
    pub fn new(method: &str, path: &str) -> Self {
        Self { method: method.to_string(), path: path.to_string(), body: Vec::new(), headers: Vec::new() }
    }

    /// Case-insensitive header lookup (first matching value wins).
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(k, _)| k.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }
}

/// One HTTP response ready to be written on the wire.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Response {
    pub status: u16,
    pub content_type: &'static str,
    pub body: Vec<u8>,
    pub headers: Vec<(String, String)>,
}

impl Response {
    fn new(status: u16, content_type: &'static str, body: Vec<u8>) -> Self {
        Self { status, content_type, body, headers: Vec::new() }
    }

    fn with_header(mut self, name: &str, value: impl Into<String>) -> Self {
        self.headers.push((name.to_string(), value.into()));
        self
    }

    fn json(status: u16, value: Value) -> Self {
        let body = serde_json::to_vec(&value)
            .unwrap_or_else(|_| br#"{"error":"response serialization failed"}"#.to_vec());
        Self::new(status, CT_JSON, body)
    }

    fn error(status: u16, message: impl Into<String>) -> Self {
        Self::json(status, json!({ "error": message.into() }))
    }
}

/// API failure with the HTTP status the GUI should receive.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ApiError {
    pub status: u16,
    pub message: String,
}

impl ApiError {
    pub fn new(status: u16, message: impl Into<String>) -> Self {
        Self { status, message: message.into() }
    }

    fn bad_request(message: impl Into<String>) -> Self {
        Self::new(400, message)
    }
}

impl std::fmt::Display for ApiError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ApiError {}

struct Loaded {
    path: String,
    inspect: Value,
    analysis: Value,
}

/// State behind the GUI: the Engine console instance plus the currently inspected file.
pub struct UiState {
    engine: Engine,
    loaded: Option<Loaded>,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub fn new() -> Self {
        Self { engine: Engine::new(), loaded: None }
    }

    pub fn engine(&self) -> &Engine {
        &self.engine
    }

    pub fn engine_mut(&mut self) -> &mut Engine {
        &mut self.engine
    }

    /// Path of the file currently shown in the inspector, if any.
    pub fn loaded_path(&self) -> Option<&str> {
        self.loaded.as_ref().map(|l| l.path.as_str())
    }

    /// Read, probe and analyse `path`, make it the Engine's open document, and return
    /// the combined payload (every `inspect_json` field plus `"analysis"`).
    pub fn inspect_path(&mut self, path: &str) -> Result<Value, ApiError> {
        if path.trim().is_empty() {
            return Err(ApiError::bad_request("path must not be empty"));
        }
        if path.contains('\0') {
            return Err(ApiError::bad_request("path must not contain NUL bytes"));
        }
        let bytes = std::fs::read(path)
            .map_err(|e| ApiError::new(404, format!("cannot read {path}: {e}")))?;
        let mut inspect =
            inspect_json(path, &bytes).map_err(|e| ApiError::new(422, format!("{e} ({path})")))?;
        // File timestamps back the Inspector ▸ Container ▸ File section (Created / Modified).
        if let Ok(meta) = std::fs::metadata(path) {
            if let Some(obj) = inspect.as_object_mut() {
                if let Ok(modified) = meta.modified() {
                    if let Ok(secs) = modified.duration_since(std::time::UNIX_EPOCH) {
                        obj.insert("file modified unix".into(), json!(secs.as_secs()));
                    }
                }
                if let Ok(created) = meta.created() {
                    if let Ok(secs) = created.duration_since(std::time::UNIX_EPOCH) {
                        obj.insert("file created unix".into(), json!(secs.as_secs()));
                    }
                }
            }
        }
        let analysis = analysis_report(path, &bytes);
        // The Engine console operates on the same document the inspector shows.
        self.engine.set_document(Engine::document_from_bytes(path, &bytes));
        let mut payload = inspect.clone();
        payload["analysis"] = analysis.clone();
        self.loaded = Some(Loaded { path: path.to_string(), inspect, analysis });
        Ok(payload)
    }

    /// `GET /api/state` body: product/version, open-document summary, analysis findings
    /// and the Engine session summary (`"engine"`).
    pub fn state_json(&self) -> Value {
        let engine = self.engine_json();
        match &self.loaded {
            Some(l) => json!({
                "product": PRODUCT,
                "version": VERSION,
                "document_open": true,
                "document": l.inspect.clone(),
                "analysis": l.analysis.clone(),
                "engine": engine,
            }),
            None => json!({
                "product": PRODUCT,
                "version": VERSION,
                "document_open": false,
                "document": Value::Null,
                "analysis": Value::Null,
                "engine": engine,
            }),
        }
    }

    /// Engine session summary for the GUI: document video props, track labels, caption
    /// state, stream/loop/gutter toggles and server port.
    fn engine_json(&self) -> Value {
        let document = self.engine.document().map(|d| {
            json!({
                "path": d.path,
                "duration_millis": d.duration_millis,
                "video": {
                    "encoded_width": d.video.encoded_width,
                    "encoded_height": d.video.encoded_height,
                    "display_width": d.video.display_width,
                    "display_height": d.video.display_height,
                    "crop_left": d.video.crop_left,
                    "crop_top": d.video.crop_top,
                    "crop_right": d.video.crop_right,
                    "crop_bottom": d.video.crop_bottom,
                    "frame_count": d.video.frame_count,
                    "duration_millis": d.video.duration_millis,
                    "time_scale": d.video.time_scale,
                },
                "audio": d.audio.iter().map(|t| t.label.clone()).collect::<Vec<_>>(),
                "subtitles": d.subtitles.iter().map(|t| t.label.clone()).collect::<Vec<_>>(),
            })
        });
        let document_open = document.is_some();
        json!({
            "document_open": document_open,
            "document": document,
            "captions": {
                "enabled": self.engine.captions.enabled,
                "kind": self.engine.captions.kind,
                "channel": self.engine.captions.channel,
            },
            "streaming_audio": self.engine.streaming_audio,
            "streaming_meters": self.engine.streaming_meters,
            "loop_on": self.engine.loop_on,
            "loop_trim": self.engine.loop_trim,
            "gutters": self.engine.gutters,
            "server_port": self.engine.server_port(),
        })
    }

    /// Route one parsed request to an embedded asset, the API, or the Engine.
    pub fn handle(&mut self, req: &Request) -> Response {
        let method = req.method.to_ascii_uppercase();
        let (route, query) = match req.path.split_once('?') {
            Some((p, q)) => (p, q),
            None => (req.path.as_str(), ""),
        };
        match route {
            "/" => match method.as_str() {
                "GET" => Response::new(200, CT_HTML, INDEX_HTML.as_bytes().to_vec()),
                _ => method_not_allowed("GET"),
            },
            "/ui/app.js" => match method.as_str() {
                "GET" => Response::new(200, CT_JS, APP_JS.as_bytes().to_vec()),
                _ => method_not_allowed("GET"),
            },
            "/ui/style.css" => match method.as_str() {
                "GET" => Response::new(200, CT_CSS, STYLE_CSS.as_bytes().to_vec()),
                _ => method_not_allowed("GET"),
            },
            "/api/state" => match method.as_str() {
                "GET" => Response::json(200, self.state_json()),
                _ => method_not_allowed("GET"),
            },
            "/api/inspect" => match method.as_str() {
                "POST" => self.api_inspect(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/command" => match method.as_str() {
                "POST" => self.api_command(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/hdr" => match method.as_str() {
                "POST" => Self::api_hdr(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/tone-map" => match method.as_str() {
                "POST" => Self::api_tone_map(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/transcode" => match method.as_str() {
                "POST" => Self::api_transcode(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/hwaccel" => match method.as_str() {
                "GET" => {
                    let params = parse_query(query);
                    let probe = params
                        .iter()
                        .any(|(k, v)| k == "probe" && (v == "1" || v.eq_ignore_ascii_case("true")));
                    Response::json(200, crate::hwaccel::capabilities_json(probe))
                }
                _ => method_not_allowed("GET"),
            },
            "/api/loudness" => match method.as_str() {
                "POST" => Self::api_loudness(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/itunes/validate" => match method.as_str() {
                "POST" => Self::api_itunes_validate(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/itunes/build" => match method.as_str() {
                "POST" => Self::api_itunes_build(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/conflicts/schema" => match method.as_str() {
                "GET" => Response::json(200, crate::analysis::conflict_schema_json()),
                _ => method_not_allowed("GET"),
            },
            "/api/properties/editability" => match method.as_str() {
                "POST" => Self::api_properties_editability(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/media" => match method.as_str() {
                "GET" => Self::api_media(query, req.header("range")),
                _ => method_not_allowed("GET"),
            },
            "/api/frame" => match method.as_str() {
                "GET" => Self::api_frame(query),
                _ => method_not_allowed("GET"),
            },
            other => Response::error(404, format!("not found: {other}")),
        }
    }

    /// `GET /api/media?path=<file>` — serve local media bytes with Content-Type and
    /// single-range `Range: bytes=start-end` support (200 full, 206 partial).
    fn api_media(query: &str, range: Option<&str>) -> Response {
        let params = parse_query(query);
        let Some((_, raw_path)) = params.iter().find(|(k, _)| k == "path") else {
            return Response::error(400, "missing \"path\" query parameter");
        };
        let path = raw_path.trim();
        if path.is_empty() {
            return Response::error(400, "path must not be empty");
        }
        if path.contains('\0') {
            return Response::error(400, "path must not contain NUL bytes");
        }
        let meta = match std::fs::metadata(path) {
            Ok(m) => m,
            Err(e) => return Response::error(404, format!("cannot read {path}: {e}")),
        };
        if !meta.is_file() {
            return Response::error(404, format!("not a file: {path}"));
        }
        let total = meta.len();
        if total > MAX_MEDIA_BYTES {
            return Response::error(413, format!("media file exceeds {MAX_MEDIA_BYTES} bytes"));
        }
        let content_type = media_content_type(path);
        let Some(range_spec) = range.map(str::trim).filter(|r| !r.is_empty()) else {
            return match std::fs::read(path) {
                Ok(body) => Response::new(200, content_type, body).with_header("Accept-Ranges", "bytes"),
                Err(e) => Response::error(404, format!("cannot read {path}: {e}")),
            };
        };
        let Some((start, end)) = parse_range(range_spec, total) else {
            return Response::error(416, format!("range not satisfiable: {range_spec}"))
                .with_header("Content-Range", format!("bytes */{total}"));
        };
        let len = (end - start + 1) as usize;
        let mut file = match std::fs::File::open(path) {
            Ok(f) => f,
            Err(e) => return Response::error(404, format!("cannot read {path}: {e}")),
        };
        if let Err(e) = file.seek(SeekFrom::Start(start)) {
            return Response::error(500, format!("cannot seek {path}: {e}"));
        }
        let mut body = vec![0u8; len];
        if let Err(e) = file.read_exact(&mut body) {
            return Response::error(500, format!("cannot read range from {path}: {e}"));
        }
        Response::new(206, content_type, body)
            .with_header("Accept-Ranges", "bytes")
            .with_header("Content-Range", format!("bytes {start}-{end}/{total}"))
    }

    /// `GET /api/frame?path=<file>&t=<secs>` — extract one PNG frame via FFmpeg.
    fn api_frame(query: &str) -> Response {
        let result = (|| -> Result<Response, ApiError> {
            let params = parse_query(query);
            let path = params
                .iter()
                .find(|(k, _)| k == "path")
                .map(|(_, v)| v.as_str())
                .ok_or_else(|| ApiError::bad_request("missing \"path\" query parameter"))?
                .trim();
            if path.is_empty() {
                return Err(ApiError::bad_request("path must not be empty"));
            }
            if path.contains('\0') {
                return Err(ApiError::bad_request("path must not contain NUL bytes"));
            }
            let t = match params.iter().find(|(k, _)| k == "t") {
                None => 0.0,
                Some((_, raw)) => {
                    let raw = raw.trim();
                    let v: f64 = raw
                        .parse()
                        .map_err(|_| ApiError::bad_request("\"t\" must be a number of seconds"))?;
                    if !v.is_finite() || v < 0.0 {
                        return Err(ApiError::bad_request("\"t\" must be a finite non-negative number"));
                    }
                    v
                }
            };
            if !std::path::Path::new(path).is_file() {
                return Err(ApiError::new(404, format!("input file not found: {path}")));
            }
            let png = crate::ffmpeg::extract_frame_png(path, t)
                .map_err(|e| ApiError::new(422, e))?;
            Ok(Response::new(200, CT_PNG, png).with_header("Content-Disposition", "inline"))
        })();
        match result {
            Ok(resp) => resp,
            Err(e) => Response::error(e.status, e.message),
        }
    }

    fn api_inspect(&mut self, body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let path = v
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"path\""))?;
            self.inspect_path(path)
        })();
        api_result(result)
    }

    fn api_command(&mut self, body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let command = v
                .get("command")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"command\""))?;
            let replies: Vec<Value> = self
                .engine
                .handle_text(command)
                .iter()
                .map(|r| serde_json::from_str::<Value>(r).unwrap_or_else(|_| Value::String(r.clone())))
                .collect();
            self.sync_after_command();
            Ok(json!({ "kind": "engine replies", "command": command, "replies": replies }))
        })();
        api_result(result)
    }

    fn api_hdr(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let transfer = v
                .get("transfer")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"transfer\""))?;
            let arr = v
                .get("rgb")
                .and_then(Value::as_array)
                .ok_or_else(|| ApiError::bad_request("missing \"rgb\" array of 3 numbers"))?;
            if arr.len() != 3 {
                return Err(ApiError::bad_request("\"rgb\" must contain exactly 3 numbers"));
            }
            let mut rgb = [0f32; 3];
            for (i, item) in arr.iter().enumerate() {
                let n = item
                    .as_f64()
                    .filter(|n| n.is_finite())
                    .ok_or_else(|| ApiError::bad_request(format!("\"rgb[{i}]\" must be a finite number")))?;
                let f = n as f32;
                if !f.is_finite() {
                    return Err(ApiError::bad_request(format!("\"rgb[{i}]\" is out of range")));
                }
                rgb[i] = f;
            }
            hdr_report(transfer, rgb).map_err(ApiError::bad_request)
        })();
        api_result(result)
    }

    /// `POST /api/transcode` `{"input","output","args"?:["..."]}` — remux/convert via the
    /// optional FFmpeg bridge (external process; never linked).
    fn api_transcode(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let input = v
                .get("input")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"input\""))?;
            let output = v
                .get("output")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"output\""))?;
            if input.trim().is_empty() || output.trim().is_empty() {
                return Err(ApiError::bad_request("\"input\" and \"output\" must be non-empty"));
            }
            let args: Vec<String> = match v.get("args") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(items)) => {
                    let mut out = Vec::with_capacity(items.len());
                    for (i, item) in items.iter().enumerate() {
                        let s = item
                            .as_str()
                            .ok_or_else(|| ApiError::bad_request(format!("\"args[{i}]\" must be a string")))?;
                        out.push(s.to_string());
                    }
                    out
                }
                _ => return Err(ApiError::bad_request("\"args\" must be an array of strings")),
            };
            if !std::path::Path::new(input).is_file() {
                return Err(ApiError::new(404, format!("input file not found: {input}")));
            }
            // Optional hardware-acceleration / resource policy for the encode.
            let encode_keys = [
                "codec", "prefer", "force_gpu", "threads", "filter_threads", "bitrate",
                "low_priority", "hwaccel", "encoder", "device", "gpu",
            ];
            let encode_requested = encode_keys
                .iter()
                .any(|k| v.get(*k).is_some_and(|x| !x.is_null()));
            let mut encode_opts: Option<crate::hwaccel::EncodeOptions> = None;
            let mut explicit_encoder: Option<String> = None;
            if encode_requested {
                let obj = v
                    .as_object()
                    .ok_or_else(|| ApiError::bad_request("request body must be a JSON object"))?;
                let mut opts = crate::hwaccel::EncodeOptions::from_json(obj)
                    .map_err(ApiError::bad_request)?;
                if let Some(h) = v.get("hwaccel").filter(|h| !h.is_null()) {
                    let h = h
                        .as_str()
                        .ok_or_else(|| ApiError::bad_request("\"hwaccel\" must be a string"))?
                        .trim()
                        .to_ascii_lowercase();
                    match h.as_str() {
                        "auto" => {}
                        "force" | "force_gpu" => opts.force_gpu = true,
                        "cpu" | "none" => opts.prefer = "cpu".into(),
                        "nvidia" | "amd" | "intel" | "microsoft" | "vaapi" => opts.prefer = h,
                        _ => {
                            return Err(ApiError::bad_request(
                                "\"hwaccel\" must be auto, force, cpu, nvidia, amd, intel, microsoft or vaapi",
                            ))
                        }
                    }
                }
                if let Some(e) = v.get("encoder").filter(|e| !e.is_null()) {
                    let e = e
                        .as_str()
                        .ok_or_else(|| ApiError::bad_request("\"encoder\" must be a string"))?;
                    if !e.trim().is_empty() {
                        explicit_encoder = Some(e.trim().to_string());
                    }
                }
                if opts.codec.is_none() {
                    opts.codec = Some("h264".into());
                }
                encode_opts = Some(opts);
            }
            if let Some(tm) = v.get("tone_map").filter(|tm| !tm.is_null()) {
                let cfg = parse_tone_map_option(tm)?;
                let report = crate::ffmpeg::transcode_tone_map_cpu(input, output, &cfg, &args)
                    .map_err(|e| {
                        if e.starts_with("capacity:") {
                            ApiError::new(429, e)
                        } else {
                            ApiError::new(422, e)
                        }
                    })?;
                let size = report.get("size").cloned().unwrap_or(Value::Null);
                let transfer_name = match cfg.transfer {
                    crate::tone_map_cpu::TransferFn::Sdr => "sdr",
                    crate::tone_map_cpu::TransferFn::Pq => "pq",
                    crate::tone_map_cpu::TransferFn::Hlg => "hlg",
                };
                return Ok(json!({
                    "kind": "transcoded",
                    "input": input,
                    "output": output,
                    "args": args,
                    "size": size,
                    "toneMap": {
                        "applied": true,
                        "path": "cpu-lut",
                        "transfer": transfer_name,
                        "maxDisplayLuminance": cfg.opts.max_display_luminance,
                        "hlgGamma": cfg.opts.hlg_gamma,
                        "flag5": cfg.flag5,
                        "applyMatrix": cfg.apply_matrix,
                        "frames": report["frames"],
                        "width": report["width"],
                        "height": report["height"],
                        "frameRate": report["frameRate"],
                    },
                }));
            }
            if let Some(opts) = encode_opts {
                let report = crate::ffmpeg::transcode_hw(
                    input,
                    output,
                    &args,
                    &opts,
                    explicit_encoder.as_deref(),
                )
                .map_err(|e| {
                    if e.starts_with("capacity:") {
                        ApiError::new(429, e)
                    } else {
                        ApiError::new(422, e)
                    }
                })?;
                let mut resp = json!({
                    "kind": "transcoded",
                    "input": input,
                    "output": output,
                    "args": args,
                });
                if let (Some(obj), Some(rep)) = (resp.as_object_mut(), report.as_object()) {
                    for (k, val) in rep {
                        obj.insert(k.clone(), val.clone());
                    }
                }
                return Ok(resp);
            }
            crate::ffmpeg::transcode(input, output, &args)
                .map_err(|e| ApiError::new(422, e))?;
            let size = std::fs::metadata(output).ok().map(|m| m.len());
            Ok(json!({"kind": "transcoded", "input": input, "output": output, "args": args, "size": size}))
        })();
        api_result(result)
    }

    /// `POST /api/loudness` `{"path": "..."}` — decode a PCM WAV file and return its
    /// ITU-R BS.1770-4 loudness report (integrated, momentary max, short-term max).
    fn api_loudness(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let path = v
                .get("path")
                .and_then(Value::as_str)
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"path\""))?;
            let path = path.trim();
            if path.is_empty() {
                return Err(ApiError::bad_request("path must not be empty"));
            }
            if path.contains('\0') {
                return Err(ApiError::bad_request("path must not contain NUL bytes"));
            }
            let bytes = std::fs::read(path)
                .map_err(|e| ApiError::new(404, format!("cannot read {path}: {e}")))?;
            let report = crate::loudness::analyze_wav(&bytes)
                .map_err(|e| ApiError::new(422, format!("{e} ({path})")))?;
            let mut out = report.to_json();
            if let Some(obj) = out.as_object_mut() {
                obj.insert("path".into(), json!(path));
            }
            Ok(out)
        })();
        api_result(result)
    }

    /// `POST /api/tone-map` — run the CPU half-float tone-map row path on RGBA half
    /// pixels (`src` array of u16 values or `src_hex`) and return BGRA8 bytes.
    fn api_tone_map(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let obj = v.as_object().ok_or_else(|| ApiError::bad_request("body must be an object"))?;
            let transfer: u8 = match obj.get("transfer") {
                None => 0,
                Some(Value::Number(n)) => n.as_u64().filter(|x| *x <= 255).ok_or_else(|| ApiError::bad_request("transfer must be 0, 1 or 2"))? as u8,
                Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
                    "sdr" => 0,
                    "pq" => 1,
                    "hlg" => 2,
                    _ => return Err(ApiError::bad_request("transfer must be sdr, pq or hlg")),
                },
                _ => return Err(ApiError::bad_request("transfer must be a number or string")),
            };
            if transfer > 2 {
                return Err(ApiError::bad_request("transfer must be 0, 1 or 2"));
            }
            let src: Vec<u16> = if let Some(arr) = obj.get("src").and_then(Value::as_array) {
                arr.iter()
                    .map(|x| x.as_u64().filter(|n| *n <= 0xFFFF).map(|n| n as u16))
                    .collect::<Option<Vec<u16>>>()
                    .ok_or_else(|| ApiError::bad_request("src must be u16 values"))?
            } else if let Some(hex) = obj.get("src_hex").and_then(Value::as_str) {
                let clean: Vec<u8> = hex.bytes().filter(|b| !b.is_ascii_whitespace()).collect();
                if clean.len() % 4 != 0 {
                    return Err(ApiError::bad_request("src_hex must contain whole 16-bit little-endian values"));
                }
                let mut out = Vec::with_capacity(clean.len() / 4);
                for chunk in clean.chunks_exact(4) {
                    let hi = hex_val(chunk[0]).zip(hex_val(chunk[1])).ok_or_else(|| ApiError::bad_request("invalid hex"))?;
                    let lo = hex_val(chunk[2]).zip(hex_val(chunk[3])).ok_or_else(|| ApiError::bad_request("invalid hex"))?;
                    out.push(u16::from_le_bytes([(hi.0 << 4) | hi.1, (lo.0 << 4) | lo.1]));
                }
                out
            } else {
                return Err(ApiError::bad_request("src or src_hex is required"));
            };
            if src.len() % 4 != 0 {
                return Err(ApiError::bad_request("src length must be a multiple of 4 (RGBA half per pixel)"));
            }
            let width = match obj.get("width").and_then(Value::as_u64) {
                Some(w) if w as usize == src.len() / 4 => w as usize,
                Some(_) => return Err(ApiError::bad_request("width must equal src.len()/4")),
                None => src.len() / 4,
            };
            if width == 0 {
                return Err(ApiError::bad_request("at least one pixel is required"));
            }
            let opts = crate::tone_map_cpu::ToneMapOptions {
                max_display_luminance: obj.get("max_display_luminance").and_then(Value::as_f64).unwrap_or(1000.0) as f32,
                hlg_gamma: obj.get("hlg_gamma").and_then(Value::as_f64).unwrap_or(1.2) as f32,
            };
            let flag5 = obj.get("flag5").and_then(Value::as_u64).unwrap_or(0).min(255) as u8;
            let matrix = obj.get("apply_matrix").and_then(Value::as_bool).unwrap_or(false);
            let caches = crate::tone_map_cpu::ToneMapCaches::new();
            let mut dst = vec![0u8; width * 4];
            crate::tone_map_cpu::tone_map_row_to_bgra8(&src, &mut dst, width, transfer, flag5, opts, &caches, matrix)
                .map_err(ApiError::bad_request)?;
            let hex_string: String = dst.iter().map(|b| format!("{b:02x}")).collect();
            Ok(json!({
                "width": width,
                "transfer": transfer,
                "bytesPerPixel": 4,
                "bgra": dst,
                "bgra_hex": hex_string,
                "bytes": dst.len(),
            }))
        })();
        api_result(result)
    }

    /// `POST /api/properties/editability` — apply the recovered DProperty
    /// editability bits (`flags` at +0xc4 bit 0 = read-only, `populated` byte at
    /// +0xc0, `aux_c2` at +0xc2) to one property or a `properties` array.
    fn api_properties_editability(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            crate::dproperty::parse_editability_request(&v).map_err(ApiError::bad_request)
        })();
        api_result(result)
    }

    /// `POST /api/itunes/validate` — validate a package object (and optional media
    /// summary) against the clean-room iTunes Store Package profiles/rules.
    fn api_itunes_validate(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            crate::itunes::validation_report(&v).map_err(ApiError::bad_request)
        })();
        api_result(result)
    }

    /// `POST /api/itunes/build` — write an `.itmsp` package folder (`metadata.xml` +
    /// copied assets with MD5 checksums) from a JSON package spec.
    fn api_itunes_build(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            crate::itunes_build::build_package(&v, Path::new("itunes"))
                .map_err(ApiError::bad_request)
        })();
        api_result(result)
    }

    /// Keep the inspected-file view aligned with the Engine document: a console
    /// `close window` clears it, and `start server <port> <file>` loads the new file.
    fn sync_after_command(&mut self) {
        match self.engine.document().map(|d| d.path.clone()) {
            None => self.loaded = None,
            Some(path) => {
                let same = self.loaded.as_ref().is_some_and(|l| l.path == path);
                if !same {
                    let _ = self.inspect_path(&path);
                }
            }
        }
    }
}

/// Parse the `tone_map` option of `POST /api/transcode`:
/// `{"transfer": "pq"|"hlg"|"sdr"|1|2|0, "max_display_luminance"?: 1000.0,
///   "hlg_gamma"?: 1.2, "flag5"?: 0, "apply_matrix"?: true}`.
fn parse_tone_map_option(tm: &Value) -> Result<crate::ffmpeg::CpuToneMapOptions, ApiError> {
    let obj = tm
        .as_object()
        .ok_or_else(|| ApiError::bad_request("\"tone_map\" must be an object"))?;
    use crate::tone_map_cpu::{ToneMapOptions, TransferFn};
    let transfer = match obj.get("transfer") {
        Some(Value::String(s)) => match s.trim().to_ascii_lowercase().as_str() {
            "sdr" => TransferFn::Sdr,
            "pq" => TransferFn::Pq,
            "hlg" => TransferFn::Hlg,
            _ => return Err(ApiError::bad_request("tone_map.transfer must be sdr, pq or hlg")),
        },
        Some(Value::Number(n)) => match n.as_u64() {
            Some(0) => TransferFn::Sdr,
            Some(1) => TransferFn::Pq,
            Some(2) => TransferFn::Hlg,
            _ => return Err(ApiError::bad_request("tone_map.transfer must be 0, 1 or 2")),
        },
        _ => return Err(ApiError::bad_request("tone_map.transfer is required (sdr, pq or hlg)")),
    };
    let max_display_luminance = match obj.get("max_display_luminance") {
        None | Some(Value::Null) => 1000.0f32,
        Some(Value::Number(n)) => {
            let f = n.as_f64().filter(|f| f.is_finite()).ok_or_else(|| ApiError::bad_request("tone_map.max_display_luminance must be a finite number"))? as f32;
            if !(f.is_finite() && f > 0.0) {
                return Err(ApiError::bad_request("tone_map.max_display_luminance must be positive"));
            }
            f
        }
        _ => return Err(ApiError::bad_request("tone_map.max_display_luminance must be a number")),
    };
    let hlg_gamma = match obj.get("hlg_gamma") {
        None | Some(Value::Null) => 1.2f32,
        Some(Value::Number(n)) => {
            let f = n.as_f64().filter(|f| f.is_finite()).ok_or_else(|| ApiError::bad_request("tone_map.hlg_gamma must be a finite number"))? as f32;
            if !(f.is_finite() && f > 0.0) {
                return Err(ApiError::bad_request("tone_map.hlg_gamma must be positive"));
            }
            f
        }
        _ => return Err(ApiError::bad_request("tone_map.hlg_gamma must be a number")),
    };
    let flag5 = match obj.get("flag5") {
        None | Some(Value::Null) => 0u8,
        Some(Value::Number(n)) => n.as_u64().filter(|v| *v <= 255).ok_or_else(|| ApiError::bad_request("tone_map.flag5 must be 0..255"))? as u8,
        _ => return Err(ApiError::bad_request("tone_map.flag5 must be a number")),
    };
    let apply_matrix = match obj.get("apply_matrix") {
        None | Some(Value::Null) => transfer != TransferFn::Sdr,
        Some(Value::Bool(b)) => *b,
        _ => return Err(ApiError::bad_request("tone_map.apply_matrix must be a boolean")),
    };
    Ok(crate::ffmpeg::CpuToneMapOptions {
        transfer,
        opts: ToneMapOptions { max_display_luminance, hlg_gamma },
        flag5,
        apply_matrix,
    })
}

fn api_result(result: Result<Value, ApiError>) -> Response {
    match result {
        Ok(v) => Response::json(200, v),
        Err(e) => Response::error(e.status, e.message),
    }
}

fn method_not_allowed(allow: &str) -> Response {
    Response::error(405, format!("method not allowed; use {allow}"))
}

fn hex_val(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// Decode a `application/x-www-form-urlencoded` component (`%XX` and `+`).
fn percent_decode(input: &str) -> String {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'%' if i + 2 < bytes.len() => match (hex_val(bytes[i + 1]), hex_val(bytes[i + 2])) {
                (Some(hi), Some(lo)) => {
                    out.push(hi * 16 + lo);
                    i += 3;
                }
                _ => {
                    out.push(b'%');
                    i += 1;
                }
            },
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn parse_query(query: &str) -> Vec<(String, String)> {
    query
        .split('&')
        .filter(|pair| !pair.is_empty())
        .map(|pair| match pair.split_once('=') {
            Some((k, v)) => (percent_decode(k), percent_decode(v)),
            None => (percent_decode(pair), String::new()),
        })
        .collect()
}

/// Content-Type for a local media path, by extension (octet-stream fallback).
fn media_content_type(path: &str) -> &'static str {
    let ext = std::path::Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mp4" | "m4v" => "video/mp4",
        "webm" => "video/webm",
        "mov" => "video/quicktime",
        "mkv" => "video/x-matroska",
        "avi" => "video/x-msvideo",
        "ts" | "m2ts" | "mts" => "video/mp2t",
        "ogv" => "video/ogg",
        "mpg" | "mpeg" => "video/mpeg",
        "mp3" => "audio/mpeg",
        "wav" => "audio/wav",
        "flac" => "audio/flac",
        "ogg" | "oga" | "opus" => "audio/ogg",
        "m4a" => "audio/mp4",
        "aac" => "audio/aac",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "bmp" => "image/bmp",
        "webp" => "image/webp",
        "avif" => "image/avif",
        _ => "application/octet-stream",
    }
}

/// Parse a single `bytes=` range against `total`; `None` when unsatisfiable or malformed.
fn parse_range(spec: &str, total: u64) -> Option<(u64, u64)> {
    if total == 0 {
        return None;
    }
    let rest = spec.strip_prefix("bytes=")?;
    if rest.contains(',') {
        return None;
    }
    let (a, b) = rest.split_once('-')?;
    let a = a.trim();
    let b = b.trim();
    if a.is_empty() {
        let suffix: u64 = b.parse().ok()?;
        if suffix == 0 {
            return None;
        }
        return Some((total.saturating_sub(suffix), total - 1));
    }
    let start: u64 = a.parse().ok()?;
    if start >= total {
        return None;
    }
    let end = if b.is_empty() {
        total - 1
    } else {
        b.parse::<u64>().ok()?.min(total - 1)
    };
    if end < start {
        return None;
    }
    Some((start, end))
}

fn parse_json_object(body: &[u8]) -> Result<Value, ApiError> {
    if body.is_empty() {
        return Err(ApiError::bad_request("request body must be a JSON object"));
    }
    let v: Value = serde_json::from_slice(body)
        .map_err(|e| ApiError::bad_request(format!("request body is not valid JSON: {e}")))?;
    if !v.is_object() {
        return Err(ApiError::bad_request("request body must be a JSON object"));
    }
    Ok(v)
}

enum HttpError {
    Io,
    BadRequest(String),
    HeadTooLarge,
    BodyTooLarge,
}

fn find_head_end(buf: &[u8]) -> Option<usize> {
    buf.windows(4).position(|w| w == b"\r\n\r\n")
}

/// Read one HTTP/1.x request (head + `Content-Length` body) from `stream`.
fn read_request(stream: &mut TcpStream) -> Result<Request, HttpError> {
    let mut buf: Vec<u8> = Vec::with_capacity(1024);
    let mut tmp = [0u8; 2048];
    let head_end = loop {
        if let Some(pos) = find_head_end(&buf) {
            break pos;
        }
        if buf.len() > MAX_HEAD_BYTES {
            return Err(HttpError::HeadTooLarge);
        }
        let n = stream.read(&mut tmp).map_err(|_| HttpError::Io)?;
        if n == 0 {
            return Err(HttpError::Io);
        }
        buf.extend_from_slice(&tmp[..n]);
    };
    if head_end > MAX_HEAD_BYTES {
        return Err(HttpError::HeadTooLarge);
    }
    let head = String::from_utf8_lossy(&buf[..head_end]);
    let mut lines = head.split("\r\n");
    let request_line = lines.next().unwrap_or("");
    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or("");
    let target = parts.next().unwrap_or("");
    if method.is_empty() || target.is_empty() {
        return Err(HttpError::BadRequest("malformed request line".into()));
    }
    let mut content_length: Option<usize> = None;
    let mut headers: Vec<(String, String)> = Vec::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        let value = value.trim();
        if name.is_empty() {
            continue;
        }
        headers.push((name.to_string(), value.to_string()));
        if name.eq_ignore_ascii_case("content-length") {
            let len: usize = value
                .parse()
                .map_err(|_| HttpError::BadRequest("invalid Content-Length".into()))?;
            if content_length.is_some_and(|prev| prev != len) {
                return Err(HttpError::BadRequest("conflicting Content-Length headers".into()));
            }
            content_length = Some(len);
        } else if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err(HttpError::BadRequest("Transfer-Encoding is not supported".into()));
        }
    }
    let content_length = content_length.unwrap_or(0);
    if content_length > MAX_BODY_BYTES {
        return Err(HttpError::BodyTooLarge);
    }
    let mut body = buf[(head_end + 4).min(buf.len())..].to_vec();
    if body.len() > content_length {
        body.truncate(content_length);
    }
    while body.len() < content_length {
        let want = (content_length - body.len()).min(tmp.len());
        let n = stream.read(&mut tmp[..want]).map_err(|_| HttpError::Io)?;
        if n == 0 {
            return Err(HttpError::BadRequest("incomplete request body".into()));
        }
        body.extend_from_slice(&tmp[..n]);
    }
    // Keep the target (path + optional query) intact; `handle` splits the query.
    Ok(Request {
        method: method.to_ascii_uppercase(),
        path: target.to_string(),
        body,
        headers,
    })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        413 => "Payload Too Large",
        416 => "Range Not Satisfiable",
        422 => "Unprocessable Entity",
        431 => "Request Header Fields Too Large",
        500 => "Internal Server Error",
        _ => "Error",
    }
}

fn write_response(stream: &mut TcpStream, resp: &Response) -> io::Result<()> {
    let mut extra = String::new();
    for (name, value) in &resp.headers {
        extra.push_str(name);
        extra.push_str(": ");
        extra.push_str(value);
        extra.push_str("\r\n");
    }
    let head = format!(
        "HTTP/1.1 {} {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n{}{}",
        resp.status,
        reason_phrase(resp.status),
        resp.content_type,
        resp.body.len(),
        extra,
        SECURITY_HEADERS
    );
    let mut out = Vec::with_capacity(head.len() + 2 + resp.body.len());
    out.extend_from_slice(head.as_bytes());
    out.extend_from_slice(b"\r\n");
    out.extend_from_slice(&resp.body);
    stream.write_all(&out)?;
    stream.flush()
}

/// Handle exactly one HTTP request on a connected stream.
pub fn handle_stream(stream: &mut TcpStream, state: &Mutex<UiState>) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let resp = match read_request(stream) {
        Ok(req) => {
            let mut guard = match state.lock() {
                Ok(g) => g,
                Err(poisoned) => poisoned.into_inner(),
            };
            guard.handle(&req)
        }
        Err(HttpError::BodyTooLarge) => {
            Response::error(413, format!("request body exceeds {MAX_BODY_BYTES} bytes"))
        }
        Err(HttpError::HeadTooLarge) => {
            Response::error(431, format!("request headers exceed {MAX_HEAD_BYTES} bytes"))
        }
        Err(HttpError::BadRequest(msg)) => Response::error(400, msg),
        Err(HttpError::Io) => return,
    };
    let _ = write_response(stream, &resp);
}

/// Serve the GUI on an already-bound listener (one thread per connection).
pub fn serve(listener: TcpListener, state: Arc<Mutex<UiState>>) -> io::Result<()> {
    for incoming in listener.incoming() {
        match incoming {
            Ok(mut stream) => {
                let st = Arc::clone(&state);
                std::thread::spawn(move || handle_stream(&mut stream, &st));
            }
            Err(_) => continue,
        }
    }
    Ok(())
}
