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
use crate::export_jobs::{ExportRegistry, ExportRequest};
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

/// Empty session-edit document returned by `/api/state` as `"edits"`.
pub fn default_edits() -> Value {
    json!({
        "clean_aperture": Value::Null,
        "pixel_aspect_ratio": Value::Null,
        "color": {},
        "video_language": Value::Null,
        "audio": {},
        "subtitle": {},
        "trim": {},
        "chapters": [],
        "flags": [],
        "metadata": [],
        "export_overrides": {},
    })
}

struct Loaded {
    path: String,
    inspect: Value,
    analysis: Value,
}

/// State behind the GUI: the Engine console instance plus the currently inspected file.
pub struct UiState {
    engine: Engine,
    loaded: Option<Loaded>,
    edits: Value,
    export_jobs: ExportRegistry,
}

impl Default for UiState {
    fn default() -> Self {
        Self::new()
    }
}

impl UiState {
    pub fn new() -> Self {
        Self {
            engine: Engine::new(),
            loaded: None,
            edits: default_edits(),
            export_jobs: ExportRegistry::new(),
        }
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
        self.edits = default_edits();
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
                "edits": self.edits.clone(),
            }),
            None => json!({
                "product": PRODUCT,
                "version": VERSION,
                "document_open": false,
                "document": Value::Null,
                "analysis": Value::Null,
                "engine": engine,
                "edits": self.edits.clone(),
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
            "/api/itunes/rules" => match method.as_str() {
                "GET" => Response::json(200, crate::itunes::rules_catalog()),
                _ => method_not_allowed("GET"),
            },
            "/api/export/start" => match method.as_str() {
                "POST" => self.api_export_start(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/export/jobs" => match method.as_str() {
                "GET" => Response::json(200, json!({ "kind": "export jobs", "jobs": self.export_jobs.list_json() })),
                _ => method_not_allowed("GET"),
            },
            "/api/export/status" => match method.as_str() {
                "GET" => {
                    let params = parse_query(query);
                    let Some((_, raw)) = params.iter().find(|(k, _)| k == "id") else {
                        return Response::error(400, "missing \"id\" query parameter");
                    };
                    let Ok(id) = raw.trim().parse::<u64>() else {
                        return Response::error(400, "\"id\" must be a positive whole number");
                    };
                    match self.export_jobs.status_json(id) {
                        Some(job) => Response::json(200, json!({ "kind": "export status", "job": job })),
                        None => Response::error(404, format!("export job {id} not found")),
                    }
                }
                _ => method_not_allowed("GET"),
            },
            "/api/export/cancel" => match method.as_str() {
                "POST" => {
                    let result = (|| -> Result<Value, ApiError> {
                        let v = parse_json_object(&req.body)?;
                        let id = v
                            .get("id")
                            .and_then(Value::as_u64)
                            .ok_or_else(|| ApiError::bad_request("missing or non-numeric \"id\""))?;
                        self.export_jobs
                            .cancel(id)
                            .map(|job| json!({ "kind": "export cancel", "id": id, "job": job }))
                            .map_err(|(status, message)| ApiError::new(status, message))
                    })();
                    api_result(result)
                }
                _ => method_not_allowed("POST"),
            },
            "/api/export/clear" => match method.as_str() {
                "POST" => {
                    let removed = self.export_jobs.clear_finished();
                    Response::json(200, json!({ "kind": "export clear", "removed": removed, "jobs": self.export_jobs.list_json() }))
                }
                _ => method_not_allowed("POST"),
            },
            "/api/test-signal" => match method.as_str() {
                "POST" => Self::api_test_signal(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/document/edit" => match method.as_str() {
                "POST" => self.api_document_edit(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/reveal" => match method.as_str() {
                "POST" => Self::api_reveal(&req.body),
                _ => method_not_allowed("POST"),
            },
            "/api/watch" => match method.as_str() {
                "GET" => Self::api_watch(query),
                _ => method_not_allowed("GET"),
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
        let total_orig = meta.len();
        if total_orig > MAX_MEDIA_BYTES {
            return Response::error(413, format!("media file exceeds {MAX_MEDIA_BYTES} bytes"));
        }
        let original_type = media_content_type(path);
        // Optional decode-scale preview proxy: `/api/media?path=...&scale=1/4`
        // transcodes/caches a smaller H.264/AAC MP4 via FFmpeg; audio-only files
        // are served unchanged (scale has no effect on audio).
        let mut proxy_scale: Option<f64> = None;
        if let Some((_, raw_scale)) = params.iter().find(|(k, _)| k == "scale") {
            let factor = match parse_frame_scale(raw_scale) {
                Ok(f) => f,
                Err(e) => return Response::error(e.status, e.message),
            };
            if factor < 1.0 {
                match media_proxy_resolve(path, factor) {
                    Ok(Some(proxy_path)) => {
                        proxy_scale = Some(factor);
                        let ctype = "video/mp4";
                        let total = match std::fs::metadata(&proxy_path) {
                            Ok(m) => m.len(),
                            Err(e) => return Response::error(500, format!("cannot stat media proxy: {e}")),
                        };
                        if total > MAX_MEDIA_BYTES {
                            return Response::error(413, format!("media proxy exceeds {MAX_MEDIA_BYTES} bytes"));
                        }
                        return serve_media_file(&proxy_path.to_string_lossy(), ctype, total, range, proxy_scale);
                    }
                    Ok(None) => {
                        // Audio-only media: serve the original bytes unchanged.
                    }
                    Err((status, message)) => return Response::error(status, message),
                }
            } else {
                proxy_scale = Some(factor);
            }
        }
        serve_media_file(path, original_type, total_orig, range, proxy_scale)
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
            let scale = match params.iter().find(|(k, _)| k == "scale") {
                None => None,
                Some((_, raw)) => Some(parse_frame_scale(raw)?),
            };
            if !std::path::Path::new(path).is_file() {
                return Err(ApiError::new(404, format!("input file not found: {path}")));
            }
            let png = if scale.is_some() {
                crate::ffmpeg::extract_frame_png_scaled(path, t, scale)
                    .map_err(|e| ApiError::new(422, e))?
            } else {
                crate::ffmpeg::extract_frame_png(path, t).map_err(|e| ApiError::new(422, e))?
            };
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

    /// `POST /api/transcode` `{"input","output","args"?:["..."], ...}` — remux/convert via
    /// the optional FFmpeg bridge (external process; never linked). Accepts the
    /// existing hardware-encode policy fields plus `hw_decode` (bool or
    /// `auto|d3d11va|dxva2|vaapi|cuda|qsv|none`) and an optional `overrides`
    /// object (`container`, `codec`, `bitrate`, `frame_rate`, `pixel_format`,
    /// `bit_depth`, `chroma_subsampling`, `alpha_channel`, `duration_ms`).
    fn api_transcode(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let req = parse_transcode_request(&v)?;
            let input = req.input.clone();
            let output = req.output.clone();
            let mut args = req.args.clone();
            if let Some(ov) = &req.overrides {
                apply_overrides_to_args(&mut args, ov, req.encode_opts.is_none());
                preflight_export_overrides(ov, &args).map_err(|e| ApiError::new(422, e))?;
            }
            if let Some(tm) = v.get("tone_map").filter(|tm| !tm.is_null()) {
                let cfg = parse_tone_map_option(tm)?;
                let report = crate::ffmpeg::transcode_tone_map_cpu(&input, &output, &cfg, &args)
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
            if let Some(opts) = req.encode_opts.clone() {
                let report = crate::ffmpeg::transcode_hw_ex(
                    &input,
                    &output,
                    &args,
                    &opts,
                    req.explicit_encoder.as_deref(),
                    req.hw_decode.as_deref(),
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
            if req.hw_decode.is_some() {
                let report = crate::ffmpeg::transcode_with_decode(&input, &output, &args, req.hw_decode.as_deref())
                    .map_err(|e| ApiError::new(422, e))?;
                return Ok(json!({
                    "kind": "transcoded",
                    "input": input,
                    "output": output,
                    "args": args,
                    "size": report["size"],
                    "hw_decode": report["hw_decode"],
                    "stream_copy": args_copy_video(&args),
                }));
            }
            crate::ffmpeg::transcode(&input, &output, &args)
                .map_err(|e| ApiError::new(422, e))?;
            let size = std::fs::metadata(&output).ok().map(|m| m.len());
            Ok(json!({
                "kind": "transcoded", "input": input, "output": output, "args": args, "size": size,
                "stream_copy": args_copy_video(&args)
            }))
        })();
        api_result(result)
    }

    /// `POST /api/export/start` — start an asynchronous export job (same request
    /// fields as `/api/transcode`, excluding `tone_map`). Returns immediately with
    /// the job id; poll `/api/export/status?id=N` or `/api/export/jobs`.
    fn api_export_start(&self, body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let req = parse_transcode_request(&v)?;
            let tone_map = match v.get("tone_map").filter(|tm| !tm.is_null()) {
                Some(tm) => Some(parse_tone_map_option(tm)?),
                None => None,
            };
            let mut args = req.args.clone();
            if let Some(ov) = &req.overrides {
                apply_overrides_to_args(&mut args, ov, req.encode_opts.is_none());
                preflight_export_overrides(ov, &args).map_err(|e| ApiError::new(422, e))?;
            }
            let request = ExportRequest {
                input: req.input.clone(),
                output: req.output.clone(),
                args,
                encode_opts: req.encode_opts.clone(),
                explicit_encoder: req.explicit_encoder.clone(),
                hw_decode: req.hw_decode.clone(),
                tone_map,
            };
            let job = self.export_jobs.start(request);
            Ok(json!({
                "kind": "export job",
                "id": job["id"],
                "status": job["status"],
                "job": job,
            }))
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

    /// `POST /api/test-signal` — validate a test-signal spec, render frames/audio and
    /// write an MP4/MOV, MPEG-TS or PCM WAV output file.
    fn api_test_signal(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            crate::signal::generate(&v).map_err(|e| ApiError::new(e.status(), e.message().to_string()))
        })();
        api_result(result)
    }

    /// `GET /api/watch?path=<file>` — cheap stat probe used by the growing-file
    /// watch preference; returns size and modification time without reading media.
    fn api_watch(query: &str) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let params = parse_query(query);
            let path = params
                .iter()
                .find(|(k, _)| k == "path")
                .map(|(_, v)| v.trim())
                .ok_or_else(|| ApiError::bad_request("missing \"path\" query parameter"))?;
            if path.is_empty() {
                return Err(ApiError::bad_request("path must not be empty"));
            }
            if path.contains('\0') {
                return Err(ApiError::bad_request("path must not contain NUL bytes"));
            }
            let meta = std::fs::metadata(path)
                .map_err(|e| ApiError::new(404, format!("cannot read {path}: {e}")))?;
            if !meta.is_file() {
                return Err(ApiError::new(404, format!("not a file: {path}")));
            }
            let modified_unix = meta
                .modified()
                .ok()
                .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs());
            Ok(json!({
                "kind": "file watch",
                "path": path,
                "exists": true,
                "size": meta.len(),
                "modified_unix": modified_unix,
            }))
        })();
        api_result(result)
    }

    /// `POST /api/reveal` `{"path": "...", "dry_run"?: true}` — reveal a finished
    /// export in the OS file manager (`explorer /select`, `open -R`, `xdg-open`).
    fn api_reveal(body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let path = v
                .get("path")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::bad_request("missing or empty \"path\""))?;
            if path.contains('\0') {
                return Err(ApiError::bad_request("path must not contain NUL bytes"));
            }
            let dry_run = v.get("dry_run").and_then(Value::as_bool).unwrap_or(false);
            let meta = std::fs::metadata(path)
                .map_err(|e| ApiError::new(404, format!("cannot read {path}: {e}")))?;
            if !meta.is_file() {
                return Err(ApiError::new(404, format!("not a file: {path}")));
            }
            let parent = Path::new(path)
                .parent()
                .filter(|p| !p.as_os_str().is_empty())
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| ".".to_string());
            let (program, args): (&str, Vec<String>) = if cfg!(target_os = "windows") {
                ("explorer.exe", vec![format!("/select,\"{path}\"")])
            } else if cfg!(target_os = "macos") {
                ("open", vec!["-R".to_string(), path.to_string()])
            } else {
                ("xdg-open", vec![parent.clone()])
            };
            if dry_run {
                return Ok(json!({
                    "kind": "reveal",
                    "path": path,
                    "directory": parent,
                    "dry_run": true,
                    "program": program,
                    "args": args,
                    "revealed": false,
                }));
            }
            let mut cmd = std::process::Command::new(program);
            cmd.args(&args)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null());
            cmd.spawn()
                .map_err(|e| ApiError::new(422, format!("cannot launch {program}: {e}")))?;
            Ok(json!({
                "kind": "reveal",
                "path": path,
                "directory": parent,
                "dry_run": false,
                "program": program,
                "args": args,
                "revealed": true,
            }))
        })();
        api_result(result)
    }

    /// `POST /api/document/edit` — validate and apply one session document edit
    /// (crop/resize through the Engine, plus clean aperture, PAR, colour values,
    /// audio mute/solo/language, subtitle fields, trim, chapters, flags and
    /// user metadata kept in the GUI session state).
    fn api_document_edit(&mut self, body: &[u8]) -> Response {
        let result = (|| -> Result<Value, ApiError> {
            let v = parse_json_object(body)?;
            let field = v
                .get("field")
                .and_then(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| ApiError::bad_request("missing or non-string \"field\""))?
                .to_string();
            if self.loaded.is_none() {
                return Err(ApiError::bad_request("no document open"));
            }
            let mut edits = self.edits.clone();
            match field.as_str() {
                "reset" => {
                    edits = default_edits();
                }
                "crop" => {
                    let obj = v.get("value").and_then(Value::as_object);
                    let arr = v.get("value").and_then(Value::as_array);
                    let nums: Vec<u64> = if let Some(o) = obj {
                        ["left", "top", "right", "bottom"]
                            .iter()
                            .map(|k| edit_u32(o.get(*k)).ok_or_else(|| ApiError::bad_request(format!("crop.{k} must be a whole number"))))
                            .collect::<Result<Vec<_>, _>>()?
                            .into_iter()
                            .map(|n| n as u64)
                            .collect()
                    } else if let Some(a) = arr {
                        if a.len() != 4 {
                            return Err(ApiError::bad_request("crop array must contain [left, top, right, bottom]"));
                        }
                        a.iter()
                            .map(|x| x.as_u64().ok_or_else(|| ApiError::bad_request("crop values must be whole numbers")))
                            .collect::<Result<Vec<_>, _>>()?
                    } else {
                        return Err(ApiError::bad_request("crop value must be {left, top, right, bottom}"));
                    };
                    if nums.iter().any(|n| *n > 65_535) {
                        return Err(ApiError::bad_request("crop values must be 65535 or less"));
                    }
                    let (enc_w, enc_h) = self
                        .engine
                        .document()
                        .map(|d| (d.video.encoded_width, d.video.encoded_height))
                        .unwrap_or((1920, 1080));
                    if nums[0] + nums[2] >= enc_w as u64 || nums[1] + nums[3] >= enc_h as u64 {
                        return Err(ApiError::bad_request(format!(
                            "crop must leave a positive area inside {enc_w}x{enc_h}"
                        )));
                    }
                    self.engine.handle_text(&format!("video crop {} {} {} {}", nums[0], nums[1], nums[2], nums[3]));
                }
                "resize" => {
                    let value = v
                        .get("value")
                        .and_then(Value::as_object)
                        .ok_or_else(|| ApiError::bad_request("resize value must be {width, height}"))?;
                    let w = edit_u32(value.get("width")).ok_or_else(|| ApiError::bad_request("resize.width must be a whole number"))?;
                    let h = edit_u32(value.get("height")).ok_or_else(|| ApiError::bad_request("resize.height must be a whole number"))?;
                    if w == 0 || h == 0 || w > 16_384 || h > 16_384 {
                        return Err(ApiError::bad_request("resize width and height must be between 1 and 16384"));
                    }
                    self.engine.handle_text(&format!("video size {w} {h}"));
                }
                "clean_aperture" => {
                    if v.get("value").map_or(true, Value::is_null) {
                        edits["clean_aperture"] = Value::Null;
                    } else {
                        let o = v
                            .get("value")
                            .and_then(Value::as_object)
                            .ok_or_else(|| ApiError::bad_request("clean_aperture value must be {left, top, right, bottom} or null"))?;
                        let mut out = serde_json::Map::new();
                        for k in ["left", "top", "right", "bottom"] {
                            let n = edit_u32(o.get(k)).filter(|n| *n <= 16_384).ok_or_else(|| {
                                ApiError::bad_request(format!("clean_aperture.{k} must be a whole number between 0 and 16384"))
                            })?;
                            out.insert(k.to_string(), json!(n));
                        }
                        let (l, t, r, b) = (
                            out["left"].as_u64().unwrap_or(0),
                            out["top"].as_u64().unwrap_or(0),
                            out["right"].as_u64().unwrap_or(0),
                            out["bottom"].as_u64().unwrap_or(0),
                        );
                        if l + r >= 16_384 || t + b >= 16_384 {
                            return Err(ApiError::bad_request("clean aperture must leave a positive area"));
                        }
                        edits["clean_aperture"] = Value::Object(out);
                    }
                }
                "pixel_aspect_ratio" => {
                    let value = v.get("value");
                    if value.map_or(true, Value::is_null) {
                        edits["pixel_aspect_ratio"] = Value::Null;
                    } else {
                        let (h, vv) = match value {
                            Some(Value::Object(o)) => {
                                let h = edit_u32(o.get("h")).filter(|n| (1..=1000).contains(n));
                                let vv = edit_u32(o.get("v")).filter(|n| (1..=1000).contains(n));
                                match (h, vv) {
                                    (Some(h), Some(vv)) => (h, vv),
                                    _ => return Err(ApiError::bad_request("pixel_aspect_ratio h and v must be whole numbers between 1 and 1000")),
                                }
                            }
                            Some(Value::String(s)) => {
                                let (a, b) = s
                                    .split_once(':')
                                    .or_else(|| s.split_once('/'))
                                    .ok_or_else(|| ApiError::bad_request("pixel_aspect_ratio must look like \"16:11\""))?;
                                let h: u32 = a.trim().parse().ok().filter(|n| (1..=1000).contains(n))
                                    .ok_or_else(|| ApiError::bad_request("pixel_aspect_ratio numerator must be 1..1000"))?;
                                let vv: u32 = b.trim().parse().ok().filter(|n| (1..=1000).contains(n))
                                    .ok_or_else(|| ApiError::bad_request("pixel_aspect_ratio denominator must be 1..1000"))?;
                                (h, vv)
                            }
                            _ => return Err(ApiError::bad_request("pixel_aspect_ratio value must be {h, v}, \"h:v\" or null")),
                        };
                        edits["pixel_aspect_ratio"] = json!({"h": h, "v": vv, "label": format!("{h}:{vv}")});
                    }
                }
                "color" => {
                    let o = v
                        .get("value")
                        .and_then(Value::as_object)
                        .ok_or_else(|| ApiError::bad_request("color value must be an object"))?;
                    if !edits["color"].is_object() {
                        edits["color"] = json!({});
                    }
                    let color = edits["color"].as_object_mut().unwrap();
                    for (key, allowed) in [
                        ("primaries", &["bt709", "bt601", "bt2020", "smpte240m", "generic_film", "dci_p3"][..]),
                        ("matrix", &["bt709", "bt601", "bt2020nc", "bt2020c", "rgb", "smpte240m"][..]),
                        ("transfer", &["bt709", "srgb", "smpte2084", "arib-std-b67", "smpte170m"][..]),
                        ("range", &["limited", "full"][..]),
                    ] {
                        let Some(raw) = o.get(key) else { continue };
                        if raw.is_null() || raw.as_str().map(str::trim) == Some("") {
                            color.remove(key);
                            continue;
                        }
                        let val = raw
                            .as_str()
                            .map(str::trim)
                            .filter(|s| allowed.contains(s))
                            .ok_or_else(|| {
                                ApiError::bad_request(format!("color.{key} must be one of {}", allowed.join(", ")))
                            })?;
                        color.insert(key.to_string(), json!(val));
                    }
                }
                "video_language" => {
                    edits["video_language"] = edit_optional_text(v.get("value"), 32, "video_language")?;
                }
                "audio" => {
                    let index = v
                        .get("index")
                        .and_then(Value::as_u64)
                        .ok_or_else(|| ApiError::bad_request("audio index is required"))?;
                    let count = self.engine.document().map(|d| d.audio.len()).unwrap_or(0);
                    if index as usize >= count {
                        return Err(ApiError::bad_request(format!(
                            "audio index {index} is out of range ({count} audio track(s) available)"
                        )));
                    }
                    let o = v
                        .get("value")
                        .and_then(Value::as_object)
                        .ok_or_else(|| ApiError::bad_request("audio value must be an object"))?;
                    let key = index.to_string();
                    if !edits["audio"].is_object() {
                        edits["audio"] = json!({});
                    }
                    let slots = edits["audio"].as_object_mut().unwrap();
                    let entry = slots.entry(key).or_insert_with(|| json!({"mute": false, "solo": false, "language": null}));
                    if let Some(b) = o.get("mute") {
                        let m = b.as_bool().ok_or_else(|| ApiError::bad_request("audio.mute must be a boolean"))?;
                        entry["mute"] = json!(m);
                    }
                    if let Some(b) = o.get("solo") {
                        let s = b.as_bool().ok_or_else(|| ApiError::bad_request("audio.solo must be a boolean"))?;
                        entry["solo"] = json!(s);
                    }
                    if let Some(lang) = o.get("language") {
                        if lang.is_null() || lang.as_str() == Some("") {
                            entry["language"] = Value::Null;
                        } else {
                            let s = edit_text(lang, 32, "audio.language")?;
                            entry["language"] = json!(s);
                        }
                    }
                }
                "subtitle" => {
                    let o = v
                        .get("value")
                        .and_then(Value::as_object)
                        .ok_or_else(|| ApiError::bad_request("subtitle value must be an object"))?;
                    if !edits["subtitle"].is_object() {
                        edits["subtitle"] = json!({});
                    }
                    let sub = edits["subtitle"].as_object_mut().unwrap();
                    for (key, max) in [("language", 32usize), ("encoding", 32), ("timecode_format", 32)] {
                        if let Some(raw) = o.get(key) {
                            if raw.is_null() || raw.as_str() == Some("") {
                                sub.remove(key);
                            } else {
                                let s = edit_text(raw, max, &format!("subtitle.{key}"))?;
                                sub.insert(key.to_string(), json!(s));
                            }
                        }
                    }
                    if let Some(raw) = o.get("start_timecode") {
                        if raw.is_null() || raw.as_str() == Some("") {
                            sub.remove("start_timecode");
                        } else {
                            let s = raw
                                .as_str()
                                .map(str::trim)
                                .ok_or_else(|| ApiError::bad_request("subtitle.start_timecode must be a string"))?;
                            if !valid_timecode_text(s) {
                                return Err(ApiError::bad_request(
                                    "subtitle.start_timecode must look like HH:MM:SS:FF (or MM:SS:FF)",
                                ));
                            }
                            sub.insert("start_timecode".to_string(), json!(s));
                        }
                    }
                }
                "trim" => {
                    if v.get("value").map_or(false, Value::is_null) {
                        edits["trim"] = json!({});
                    } else {
                        let o = v
                            .get("value")
                            .and_then(Value::as_object)
                            .ok_or_else(|| ApiError::bad_request("trim value must be an object"))?;
                        let trim = edits["trim"].as_object_mut().ok_or_else(|| ApiError::bad_request("trim state is corrupt"))?;
                        for (key, raw) in [("in_ms", o.get("in_ms")), ("out_ms", o.get("out_ms"))] {
                            let Some(raw) = raw else { continue };
                            if raw.is_null() || raw.as_str() == Some("") {
                                trim.remove(key);
                            } else {
                                let n = edit_u64(Some(raw))
                                    .filter(|n| *n <= 86_400_000)
                                    .ok_or_else(|| ApiError::bad_request(format!("trim.{key} must be milliseconds between 0 and 86400000")))?;
                                trim.insert(key.to_string(), json!(n));
                            }
                        }
                        if let (Some(a), Some(b)) = (trim.get("in_ms").and_then(Value::as_u64), trim.get("out_ms").and_then(Value::as_u64)) {
                            if a >= b {
                                return Err(ApiError::bad_request("trim.in_ms must be less than trim.out_ms"));
                            }
                        }
                    }
                }
                "chapter" => {
                    let action = v.get("action").and_then(Value::as_str).unwrap_or("");
                    let list = edits["chapters"].as_array_mut().ok_or_else(|| ApiError::bad_request("chapter state is corrupt"))?;
                    match action {
                        "add" => {
                            let o = v
                                .get("value")
                                .and_then(Value::as_object)
                                .ok_or_else(|| ApiError::bad_request("chapter value must be an object"))?;
                            let title = edit_text(o.get("title").unwrap_or(&Value::Null), 120, "chapter.title")?;
                            let start_ms = edit_u64(Some(o.get("start_ms").unwrap_or(&Value::Null)))
                                .filter(|n| *n <= 86_400_000)
                                .ok_or_else(|| ApiError::bad_request("chapter.start_ms must be milliseconds between 0 and 86400000"))?;
                            list.push(json!({"id": list.len() + 1, "title": title, "start_ms": start_ms}));
                        }
                        "update" => {
                            let index = v.get("index").and_then(Value::as_u64).map(|n| n as usize)
                                .ok_or_else(|| ApiError::bad_request("chapter update needs an index"))?;
                            let item = list.get_mut(index).ok_or_else(|| ApiError::bad_request(format!("chapter index {index} is out of range")))?;
                            let o = v.get("value").and_then(Value::as_object)
                                .ok_or_else(|| ApiError::bad_request("chapter value must be an object"))?;
                            if let Some(t) = o.get("title") {
                                item["title"] = json!(edit_text(t, 120, "chapter.title")?);
                            }
                            if let Some(s) = o.get("start_ms") {
                                let ms = edit_u64(Some(s)).filter(|n| *n <= 86_400_000)
                                    .ok_or_else(|| ApiError::bad_request("chapter.start_ms must be milliseconds between 0 and 86400000"))?;
                                item["start_ms"] = json!(ms);
                            }
                        }
                        "remove" => {
                            let index = v.get("index").and_then(Value::as_u64).map(|n| n as usize)
                                .ok_or_else(|| ApiError::bad_request("chapter remove needs an index"))?;
                            if index >= list.len() {
                                return Err(ApiError::bad_request(format!("chapter index {index} is out of range")));
                            }
                            list.remove(index);
                        }
                        _ => return Err(ApiError::bad_request("chapter action must be add, update or remove")),
                    }
                }
                "flag" => {
                    let action = v.get("action").and_then(Value::as_str).unwrap_or("");
                    let list = edits["flags"].as_array_mut().ok_or_else(|| ApiError::bad_request("flag state is corrupt"))?;
                    let parse_flag = |o: &serde_json::Map<String, Value>, existing: Option<&Value>| -> Result<Value, ApiError> {
                        let existing_title = existing.and_then(|e| e.get("title")).and_then(Value::as_str);
                        let existing_details = existing.and_then(|e| e.get("details")).and_then(Value::as_str);
                        let existing_start = existing.and_then(|e| e.get("start_ms")).and_then(Value::as_u64);
                        let existing_end = existing.and_then(|e| e.get("end_ms")).and_then(Value::as_u64);
                        let existing_level = existing.and_then(|e| e.get("level")).and_then(Value::as_str);
                        let title = match o.get("title") {
                            Some(t) => edit_text(t, 120, "flag.title")?,
                            None => existing_title
                                .ok_or_else(|| ApiError::bad_request("flag.title is required"))?
                                .to_string(),
                        };
                        let details = match o.get("details") {
                            Some(Value::Null) => String::new(),
                            Some(Value::String(s)) => {
                                if s.chars().count() > 240 || s.chars().any(|c| c.is_control()) {
                                    return Err(ApiError::bad_request("flag.details must be 240 characters or fewer"));
                                }
                                s.trim().to_string()
                            }
                            Some(_) => return Err(ApiError::bad_request("flag.details must be a string")),
                            None => existing_details.unwrap_or("").to_string(),
                        };
                        let start_ms = match o.get("start_ms") {
                            Some(s) => edit_u64(Some(s)).filter(|n| *n <= 86_400_000)
                                .ok_or_else(|| ApiError::bad_request("flag.start_ms must be milliseconds between 0 and 86400000"))?,
                            None => existing_start.ok_or_else(|| ApiError::bad_request("flag.start_ms is required"))?,
                        };
                        let end_ms = match o.get("end_ms") {
                            Some(s) => edit_u64(Some(s)).filter(|n| *n <= 86_400_000)
                                .ok_or_else(|| ApiError::bad_request("flag.end_ms must be milliseconds between 0 and 86400000"))?,
                            None => existing_end.ok_or_else(|| ApiError::bad_request("flag.end_ms is required"))?,
                        };
                        if end_ms < start_ms {
                            return Err(ApiError::bad_request("flag.end_ms must be greater than or equal to flag.start_ms"));
                        }
                        let level = match o.get("level") {
                            Some(Value::Null) => "info".to_string(),
                            Some(Value::String(s)) => {
                                let s = s.trim();
                                if !["info", "warning", "error"].contains(&s) {
                                    return Err(ApiError::bad_request("flag.level must be info, warning or error"));
                                }
                                s.to_string()
                            }
                            Some(_) => return Err(ApiError::bad_request("flag.level must be a string")),
                            None => existing_level.unwrap_or("info").to_string(),
                        };
                        Ok(json!({"title": title, "details": details, "start_ms": start_ms, "end_ms": end_ms, "level": level}))
                    };
                    match action {
                        "add" => {
                            let o = v.get("value").and_then(Value::as_object)
                                .ok_or_else(|| ApiError::bad_request("flag value must be an object"))?;
                            let flag = parse_flag(o, None)?;
                            list.push(flag);
                        }
                        "update" => {
                            let index = v.get("index").and_then(Value::as_u64).map(|n| n as usize)
                                .ok_or_else(|| ApiError::bad_request("flag update needs an index"))?;
                            let existing = list.get(index).cloned().ok_or_else(|| ApiError::bad_request(format!("flag index {index} is out of range")))?;
                            let o = v.get("value").and_then(Value::as_object)
                                .ok_or_else(|| ApiError::bad_request("flag value must be an object"))?;
                            let flag = parse_flag(o, Some(&existing))?;
                            list[index] = flag;
                        }
                        "remove" => {
                            let index = v.get("index").and_then(Value::as_u64).map(|n| n as usize)
                                .ok_or_else(|| ApiError::bad_request("flag remove needs an index"))?;
                            if index >= list.len() {
                                return Err(ApiError::bad_request(format!("flag index {index} is out of range")));
                            }
                            list.remove(index);
                        }
                        _ => return Err(ApiError::bad_request("flag action must be add, update or remove")),
                    }
                }
                "metadata" => {
                    let action = v.get("action").and_then(Value::as_str).unwrap_or("add");
                    let list = edits["metadata"].as_array_mut().ok_or_else(|| ApiError::bad_request("metadata state is corrupt"))?;
                    match action {
                        "add" => {
                            let o = v
                                .get("value")
                                .and_then(Value::as_object)
                                .ok_or_else(|| ApiError::bad_request("metadata value must be an object"))?;
                            let name = edit_text(o.get("name").unwrap_or(&Value::Null), 80, "metadata.name")?;
                            let key = match o.get("key") {
                                None | Some(Value::Null) => slug_key(&name),
                                Some(Value::String(s)) if s.trim().is_empty() => slug_key(&name),
                                Some(Value::String(s)) => {
                                    let s = s.trim();
                                    if s.chars().count() > 120 || s.chars().any(|c| c.is_control()) {
                                        return Err(ApiError::bad_request("metadata.key must be 120 characters or fewer"));
                                    }
                                    s.to_string()
                                }
                                Some(_) => return Err(ApiError::bad_request("metadata.key must be a string")),
                            };
                            let value = match o.get("value") {
                                None | Some(Value::Null) => String::new(),
                                Some(Value::String(s)) => {
                                    if s.chars().count() > 500 || s.chars().any(|c| c.is_control() && c != '\n' && c != '\t') {
                                        return Err(ApiError::bad_request("metadata.value must be 500 characters or fewer"));
                                    }
                                    s.trim().to_string()
                                }
                                Some(_) => return Err(ApiError::bad_request("metadata.value must be a string")),
                            };
                            list.push(json!({"name": name, "key": key, "value": value}));
                        }
                        "remove" => {
                            let index = if let Some(i) = v.get("index").and_then(Value::as_u64) {
                                i as usize
                            } else if let Some(name) = v.get("name").and_then(Value::as_str) {
                                list.iter()
                                    .position(|m| m.get("name").and_then(Value::as_str) == Some(name))
                                    .ok_or_else(|| ApiError::bad_request(format!("metadata entry {name:?} not found")))?
                            } else {
                                return Err(ApiError::bad_request("metadata remove needs an index or name"));
                            };
                            if index >= list.len() {
                                return Err(ApiError::bad_request(format!("metadata index {index} is out of range")));
                            }
                            list.remove(index);
                        }
                        _ => return Err(ApiError::bad_request("metadata action must be add or remove")),
                    }
                }
                "export_overrides" => {
                    let value = v.get("value");
                    if value.map_or(false, Value::is_null) {
                        edits["export_overrides"] = json!({});
                    } else {
                        let o = value
                            .and_then(Value::as_object)
                            .ok_or_else(|| ApiError::bad_request("export_overrides value must be an object or null"))?;
                        if !edits["export_overrides"].is_object() {
                            edits["export_overrides"] = json!({});
                        }
                        let store = edits["export_overrides"].as_object_mut().unwrap();
                        for (key, raw) in o {
                            let canonical = alias_override_key(key);
                            let parsed = parse_override_field(canonical, raw).map_err(ApiError::bad_request)?;
                            if parsed.is_null() {
                                store.remove(canonical);
                            } else {
                                store.insert(canonical.to_string(), parsed);
                            }
                        }
                    }
                }
                _ => {
                    return Err(ApiError::bad_request(format!(
                        "unknown field {field:?}; use crop, resize, clean_aperture, pixel_aspect_ratio, color, video_language, audio, subtitle, trim, chapter, flag, metadata, export_overrides or reset"
                    )))
                }
            }
            self.edits = edits;
            Ok(json!({"kind": "document edit", "field": field, "edits": self.edits}))
        })();
        api_result(result)
    }

    /// Keep the inspected-file view aligned with the Engine document: a console
    /// `close window` clears it, and `start server <port> <file>` loads the new file.
    fn sync_after_command(&mut self) {
        match self.engine.document().map(|d| d.path.clone()) {
            None => {
                if self.loaded.is_some() {
                    self.loaded = None;
                    self.edits = default_edits();
                }
            }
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

static MEDIA_PROXY_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for b in bytes {
        h ^= *b as u64;
        h = h.wrapping_mul(0x0000_0100_0000_01b3);
    }
    h
}

/// Keep the scaled preview proxy cache bounded: at most 16 files / ~384 MiB,
/// evicting the oldest cached proxy first.
fn prune_proxy_cache(dir: &Path, keep: &Path) {
    const MAX_FILES: usize = 16;
    const MAX_TOTAL: u64 = 384 * 1024 * 1024;
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    let mut entries: Vec<(std::time::SystemTime, u64, std::path::PathBuf)> = Vec::new();
    for entry in rd.flatten() {
        let p = entry.path();
        if p == keep {
            continue;
        }
        let Some(name) = p.file_name().and_then(|n| n.to_str()) else { continue };
        if !name.starts_with("proxy_") || name.ends_with(".tmp.mp4") {
            continue;
        }
        if let Ok(m) = entry.metadata() {
            if m.is_file() {
                let modified = m.modified().unwrap_or(std::time::UNIX_EPOCH);
                entries.push((modified, m.len(), p));
            }
        }
    }
    let keep_len = std::fs::metadata(keep).map(|m| m.len()).unwrap_or(0);
    let mut total: u64 = keep_len + entries.iter().map(|(_, len, _)| *len).sum::<u64>();
    let mut count = entries.len() + 1;
    entries.sort_by_key(|(modified, _, _)| *modified);
    for (_, len, p) in entries {
        if count <= MAX_FILES && total <= MAX_TOTAL {
            break;
        }
        if std::fs::remove_file(&p).is_ok() {
            total = total.saturating_sub(len);
            count = count.saturating_sub(1);
        }
    }
}

/// Resolve (generating on first use) the cached scaled preview MP4 for `path`.
/// Returns `Ok(None)` when the input has no video stream (audio is served as-is).
fn media_proxy_resolve(path: &str, factor: f64) -> Result<Option<std::path::PathBuf>, (u16, String)> {
    let probe = crate::ffmpeg::probe_json(path)
        .map_err(|e| (422, format!("scaled media proxy requires ffprobe: {e}")))?;
    let Some(video) = probe["streams"]
        .as_array()
        .and_then(|s| s.iter().find(|st| st["codec_type"] == "video"))
    else {
        return Ok(None);
    };
    let src_w = video["width"].as_u64().filter(|w| *w > 0).ok_or((422, "video stream has no width for scaled media proxy".to_string()))?;
    let src_h = video["height"].as_u64().filter(|h| *h > 0).ok_or((422, "video stream has no height for scaled media proxy".to_string()))?;
    let target_w = (((src_w as f64 * factor) / 2.0).floor() * 2.0).max(2.0) as u64;
    let target_h = (((src_h as f64 * factor) / 2.0).floor() * 2.0).max(2.0) as u64;
    let meta = std::fs::metadata(path).map_err(|e| (404, format!("cannot read {path}: {e}")))?;
    let modified = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as u64)
        .unwrap_or(0);
    let key = format!("{path}|{}|{modified}|{factor:.9}", meta.len());
    let hash = fnv1a64(key.as_bytes());
    let dir = std::env::temp_dir().join("opensight_media_proxy");
    std::fs::create_dir_all(&dir).map_err(|e| (500, format!("cannot create proxy cache: {e}")))?;
    let out = dir.join(format!("proxy_{hash:016x}.mp4"));
    let guard = match MEDIA_PROXY_LOCK.lock() {
        Ok(g) => g,
        Err(p) => p.into_inner(),
    };
    if let Ok(m) = std::fs::metadata(&out) {
        if m.is_file() && m.len() > 0 && m.len() <= MAX_MEDIA_BYTES {
            prune_proxy_cache(&dir, &out);
            drop(guard);
            return Ok(Some(out));
        }
    }
    let tmp = dir.join(format!("proxy_{hash:016x}_{}.tmp.mp4", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    let mut cmd = std::process::Command::new(crate::ffmpeg::ffmpeg_bin());
    cmd.args(["-y", "-hide_banner", "-loglevel", "error", "-nostdin", "-i", path])
        .args(["-map", "0:v:0", "-map", "0:a:0?"])
        .args(["-vf", &format!("scale={target_w}:{target_h}")])
        .args(["-c:v", "libx264", "-preset", "veryfast", "-crf", "28", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "aac", "-b:a", "96k", "-sn", "-dn", "-movflags", "+faststart"])
        .arg(&tmp);
    match cmd.output() {
        Ok(o) if o.status.success() => {}
        Ok(o) => {
            let _ = std::fs::remove_file(&tmp);
            return Err((422, format!("scaled media proxy failed: {}", String::from_utf8_lossy(&o.stderr).trim())));
        }
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            return Err((422, format!("ffmpeg not runnable for scaled media proxy: {e}")));
        }
    }
    let size = std::fs::metadata(&tmp).map(|m| m.len()).unwrap_or(0);
    if size == 0 {
        let _ = std::fs::remove_file(&tmp);
        return Err((422, "scaled media proxy produced an empty file".into()));
    }
    if size > MAX_MEDIA_BYTES {
        let _ = std::fs::remove_file(&tmp);
        return Err((413, format!("scaled media proxy exceeds {MAX_MEDIA_BYTES} bytes")));
    }
    let _ = std::fs::remove_file(&out);
    if let Err(e) = std::fs::rename(&tmp, &out) {
        let _ = std::fs::remove_file(&tmp);
        return Err((500, format!("cannot store scaled media proxy: {e}")));
    }
    prune_proxy_cache(&dir, &out);
    drop(guard);
    Ok(Some(out))
}

fn serve_media_file(
    path: &str,
    content_type: &'static str,
    total: u64,
    range: Option<&str>,
    proxy_scale: Option<f64>,
) -> Response {
    let add_headers = |mut resp: Response| -> Response {
        if let Some(factor) = proxy_scale {
            resp = resp.with_header("X-Media-Scale", format!("{factor:.3}"));
            if factor < 1.0 {
                resp = resp.with_header("X-Media-Proxy", "scaled");
            }
        }
        resp
    };
    let Some(range_spec) = range.map(str::trim).filter(|r| !r.is_empty()) else {
        return match std::fs::read(path) {
            Ok(body) => add_headers(Response::new(200, content_type, body).with_header("Accept-Ranges", "bytes")),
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
    add_headers(
        Response::new(206, content_type, body)
            .with_header("Accept-Ranges", "bytes")
            .with_header("Content-Range", format!("bytes {start}-{end}/{total}")),
    )
}

fn api_result(result: Result<Value, ApiError>) -> Response {
    match result {
        Ok(v) => Response::json(200, v),
        Err(e) => Response::error(e.status, e.message),
    }
}

fn edit_u32(v: Option<&Value>) -> Option<u32> {
    match v? {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64))
            .and_then(|n| u32::try_from(n).ok()),
        Value::String(s) => s.trim().parse::<u32>().ok(),
        _ => None,
    }
}

fn edit_u64(v: Option<&Value>) -> Option<u64> {
    match v? {
        Value::Number(n) => n
            .as_u64()
            .or_else(|| n.as_f64().filter(|f| f.is_finite() && *f >= 0.0 && f.fract() == 0.0).map(|f| f as u64)),
        Value::String(s) => s.trim().parse::<u64>().ok(),
        _ => None,
    }
}

fn edit_text(v: &Value, max: usize, what: &str) -> Result<String, ApiError> {
    let s = v
        .as_str()
        .ok_or_else(|| ApiError::bad_request(format!("{what} must be a string")))?;
    let s = s.trim();
    if s.is_empty() {
        return Err(ApiError::bad_request(format!("{what} must not be empty")));
    }
    if s.chars().count() > max {
        return Err(ApiError::bad_request(format!("{what} must be {max} characters or fewer")));
    }
    if s.chars().any(|c| c.is_control()) {
        return Err(ApiError::bad_request(format!("{what} must not contain control characters")));
    }
    Ok(s.to_string())
}

fn edit_optional_text(v: Option<&Value>, max: usize, what: &str) -> Result<Value, ApiError> {
    match v {
        None | Some(Value::Null) => Ok(Value::Null),
        Some(Value::String(s)) if s.trim().is_empty() => Ok(Value::Null),
        Some(other) => Ok(json!(edit_text(other, max, what)?)),
    }
}

fn valid_timecode_text(s: &str) -> bool {
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() != 3 && parts.len() != 4 {
        return false;
    }
    if parts.iter().any(|p| p.is_empty() || !p.bytes().all(|b| b.is_ascii_digit())) {
        return false;
    }
    let nums: Vec<u32> = parts.iter().filter_map(|p| p.parse::<u32>().ok()).collect();
    if nums.len() != parts.len() {
        return false;
    }
    let frames = nums[nums.len() - 1];
    if frames > 99 {
        return false;
    }
    // Minutes/seconds fields (all but the last) must not exceed 59.
    nums[..nums.len() - 1].iter().all(|n| *n <= 59)
}

fn slug_key(name: &str) -> String {
    let mut out = String::new();
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches('_').to_string();
    if trimmed.is_empty() { "metadata".to_string() } else { trimmed.chars().take(64).collect() }
}

/* ------------------------------------------------ transcode request helpers */

#[derive(Debug, Clone, Default)]
struct ExportOverrides {
    container: Option<String>,
    codec: Option<String>,
    bitrate: Option<String>,
    frame_rate: Option<f64>,
    pixel_format: Option<String>,
    bit_depth: Option<u32>,
    chroma_subsampling: Option<String>,
    alpha_channel: Option<bool>,
    duration_ms: Option<u64>,
    scale: Option<String>,
    audio_codec: Option<String>,
    audio_bitrate: Option<String>,
}

struct ParsedTranscode {
    input: String,
    output: String,
    args: Vec<String>,
    encode_opts: Option<crate::hwaccel::EncodeOptions>,
    explicit_encoder: Option<String>,
    hw_decode: Option<String>,
    overrides: Option<ExportOverrides>,
}

const OVERRIDE_PIXEL_FORMATS: [&str; 15] = [
    "yuv420p", "yuv422p", "yuv444p", "yuv420p10le", "yuv422p10le", "yuv444p10le",
    "yuva420p", "yuva422p", "yuva444p", "nv12", "p010le", "rgb24", "rgba", "bgr24", "gray",
];

fn alias_override_key(key: &str) -> &str {
    match key.trim() {
        "format" | "container_type" => "container",
        "video_codec" => "codec",
        "video_bitrate" => "bitrate",
        "fps" | "framerate" | "video_frame_rate" => "frame_rate",
        "pix_fmt" | "video_pixel_format" => "pixel_format",
        "video_bit_depth" => "bit_depth",
        "chroma" | "chroma_format" | "video_chroma_subsampling" => "chroma_subsampling",
        "alpha" | "video_alpha_channel" => "alpha_channel",
        "duration" | "video_duration_ms" => "duration_ms",
        "scale" | "video_scale" | "resize_scale" => "scale",
        "audio_encoder" | "audio_codec" => "audio_codec",
        "audio_rate" | "audio_bitrate" | "audio_bit_rate" => "audio_bitrate",
        other => other,
    }
}

/// Parse a decimal/percentage/fraction scale into a reduced rational (num, den)
/// with `0 < num <= den`.
fn parse_scale_fraction(raw: &str) -> Option<(u64, u64)> {
    fn parse_decimal(s: &str) -> Option<(u64, u64)> {
        let s = s.trim();
        if s.is_empty() || s.starts_with('-') || s.starts_with('+') {
            return None;
        }
        let (int_part, frac_part) = match s.split_once('.') {
            Some((a, b)) => (a, b),
            None => (s, ""),
        };
        if int_part.is_empty() && frac_part.is_empty() {
            return None;
        }
        if !int_part.bytes().all(|b| b.is_ascii_digit()) || !frac_part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        if frac_part.len() > 9 {
            return None;
        }
        let int_v: u64 = if int_part.is_empty() { 0 } else { int_part.parse().ok()? };
        let frac_v: u64 = if frac_part.is_empty() { 0 } else { frac_part.parse().ok()? };
        let den = 10u64.checked_pow(frac_part.len() as u32)?;
        let num = int_v.checked_mul(den)?.checked_add(frac_v)?;
        Some((num, den))
    }
    fn reduce(a: u64, b: u64) -> Option<(u64, u64)> {
        if a == 0 || b == 0 {
            return None;
        }
        let (mut x, mut y) = (a, b);
        while y != 0 {
            let r = x % y;
            x = y;
            y = r;
        }
        let g = x.max(1);
        Some((a / g, b / g))
    }
    let s = raw.trim();
    if s.is_empty() {
        return None;
    }
    if let Some((a, b)) = s.split_once('/') {
        let (a, b) = (a.trim(), b.trim());
        if a.is_empty() || b.is_empty() {
            return None;
        }
        let (num, den) = if a.contains('.') || b.contains('.') {
            let (x, xd) = parse_decimal(a)?;
            let (y, yd) = parse_decimal(b)?;
            if y == 0 {
                return None;
            }
            (x.checked_mul(yd)?, xd.checked_mul(y)?)
        } else {
            (a.parse::<u64>().ok()?, b.parse::<u64>().ok()?)
        };
        let (n, d) = reduce(num, den)?;
        if n > d {
            return None;
        }
        return Some((n, d));
    }
    if let Some(p) = s.strip_suffix('%') {
        let (num, den) = parse_decimal(p)?;
        let (n, d) = reduce(num, den.checked_mul(100)?)?;
        if n > d {
            return None;
        }
        return Some((n, d));
    }
    let (num, den) = parse_decimal(s)?;
    let (n, d) = reduce(num, den)?;
    if n > d * 100 {
        return None;
    }
    if n > d {
        // Plain numbers above 1 are percentages, matching `/api/frame?scale=25`.
        let (n2, d2) = reduce(n, d.checked_mul(100)?)?;
        if n2 > d2 {
            return None;
        }
        return Some((n2, d2));
    }
    Some((n, d))
}

fn validate_overrides_for_export(ov: &ExportOverrides) -> Result<(), String> {
    if ov.container.as_deref() == Some("webm") {
        if let Some(codec) = ov.codec.as_deref() {
            if codec == "h264" || codec == "hevc" {
                return Err(format!(
                    "codec override '{codec}' cannot be muxed into WebM; choose codec vp9 or av1, or use container mp4/mkv/ts"
                ));
            }
        }
    }
    if ov.audio_codec.as_deref() == Some("copy") && ov.audio_bitrate.is_some() {
        return Err("audio_bitrate override cannot be used with audio_codec=copy; choose an audio encoder (aac, opus, mp3, flac, pcm_s16le, ac3) or remove audio_bitrate".into());
    }
    let derived = override_pixel_format(ov);
    if ov.codec.as_deref() == Some("copy") {
        if derived.is_some() || ov.bit_depth.is_some() || ov.chroma_subsampling.is_some() || ov.alpha_channel.is_some() {
            return Err("pixel format, bit depth, chroma and alpha overrides cannot be applied with codec=copy; choose codec h264, hevc, av1 or vp9".into());
        }
    }
    if let (Some(codec), Some(pix)) = (ov.codec.as_deref(), derived.as_deref()) {
        let ten_bit = pix.contains("10le") || pix.contains("12le");
        let alpha = pix.starts_with("yuva");
        match codec {
            "h264" if ten_bit || alpha => {
                return Err(format!(
                    "H.264 (libx264) cannot encode pixel format '{pix}': libx264 is 8-bit without alpha. For 10-bit choose codec hevc (libx265) or av1; for alpha choose codec vp9 with container webm; or set bit_depth to 8 / alpha_channel to false / use a supported chroma (4:2:0, 4:2:2, 4:4:4 8-bit)"
                ));
            }
            "hevc" if alpha => {
                return Err(format!(
                    "HEVC (libx265) does not support pixel format '{pix}' with alpha; choose codec vp9 with container webm for alpha, or set alpha_channel to false"
                ));
            }
            "av1" if alpha => {
                return Err(format!(
                    "AV1 (libsvtav1) does not support pixel format '{pix}' with alpha; choose codec vp9 with container webm for alpha, or set alpha_channel to false"
                ));
            }
            "vp9" if ten_bit => {
                return Err(format!(
                    "VP9 10-bit pixel format '{pix}' requires a libvpx-vp9 high-bit-depth profile; choose codec hevc or av1 for 10-bit, or set bit_depth to 8"
                ));
            }
            "vp9" if alpha && ov.container.as_deref().is_some_and(|c| c != "webm" && c != "mkv") => {
                return Err("alpha VP9 (yuva420p) requires container webm or mkv; change the container override or disable alpha".into());
            }
            _ => {}
        }
    }
    Ok(())
}

fn valid_bitrate_text(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s.len() > 16 {
        return false;
    }
    let bytes = s.as_bytes();
    let mut i = 0;
    let mut digits = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        digits += 1;
        i += 1;
    }
    if digits == 0 {
        return false;
    }
    if i < bytes.len() && bytes[i] == b'.' {
        i += 1;
        let mut frac = 0;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            frac += 1;
            i += 1;
        }
        if frac == 0 {
            return false;
        }
    }
    if i == bytes.len() - 1 {
        // trailing unit suffix (k/K/m/M/g/G) is optional; nothing else allowed
        if !matches!(bytes[i], b'k' | b'K' | b'm' | b'M' | b'g' | b'G') {
            return false;
        }
        i += 1;
    }
    i == bytes.len()
}

/// Validate one canonical override field and return its normalised JSON value
/// (`Value::Null` means "clear this override").
fn parse_override_field(key: &str, value: &Value) -> Result<Value, String> {
    if value.is_null() {
        return Ok(Value::Null);
    }
    match key {
        "container" => {
            let s = value.as_str().ok_or("container override must be a string")?.trim().to_ascii_lowercase();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !["mp4", "mov", "m4v", "mkv", "ts", "m2ts", "webm"].contains(&s.as_str()) {
                return Err("container override must be mp4, mov, m4v, mkv, ts, m2ts or webm".into());
            }
            Ok(json!(s))
        }
        "codec" => {
            let s = value.as_str().ok_or("codec override must be a string")?.trim().to_ascii_lowercase();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !["h264", "hevc", "av1", "vp9", "copy"].contains(&s.as_str()) {
                return Err("codec override must be h264, hevc, av1, vp9 or copy".into());
            }
            Ok(json!(s))
        }
        "bitrate" => {
            let s = value.as_str().ok_or("bitrate override must be a string")?.trim();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !valid_bitrate_text(s) {
                return Err("bitrate override must look like 800000, 5000k or 8M".into());
            }
            Ok(json!(s))
        }
        "frame_rate" => {
            let n = match value {
                Value::Number(n) => n.as_f64(),
                Value::String(s) if s.trim().is_empty() => return Ok(Value::Null),
                Value::String(s) => s.trim().parse::<f64>().ok(),
                _ => None,
            };
            let n = n.filter(|n| n.is_finite() && *n > 0.0 && *n <= 240.0)
                .ok_or("frame_rate override must be a number between 0 and 240")?;
            Ok(json!(n))
        }
        "pixel_format" => {
            let s = value.as_str().ok_or("pixel_format override must be a string")?.trim().to_ascii_lowercase();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !OVERRIDE_PIXEL_FORMATS.contains(&s.as_str()) {
                return Err(format!("pixel_format override must be one of {}", OVERRIDE_PIXEL_FORMATS.join(", ")));
            }
            Ok(json!(s))
        }
        "bit_depth" => {
            if value.as_str() == Some("") {
                return Ok(Value::Null);
            }
            let n = edit_u64(Some(value)).filter(|n| *n == 8 || *n == 10)
                .ok_or("bit_depth override must be 8 or 10")?;
            Ok(json!(n))
        }
        "chroma_subsampling" => {
            let s = value.as_str().ok_or("chroma_subsampling override must be a string")?.trim();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !["4:2:0", "4:2:2", "4:4:4"].contains(&s) {
                return Err("chroma_subsampling override must be 4:2:0, 4:2:2 or 4:4:4".into());
            }
            Ok(json!(s))
        }
        "alpha_channel" => {
            if value.as_str() == Some("") {
                return Ok(Value::Null);
            }
            match value.as_bool() {
                Some(b) => Ok(json!(b)),
                None => Err("alpha_channel override must be a boolean".into()),
            }
        }
        "duration_ms" => {
            if value.as_str() == Some("") {
                return Ok(Value::Null);
            }
            let n = edit_u64(Some(value))
                .filter(|n| *n >= 1 && *n <= 86_400_000)
                .ok_or("duration_ms override must be milliseconds between 1 and 86400000")?;
            Ok(json!(n))
        }
        "scale" => {
            if value.is_null() || value.as_str() == Some("") {
                return Ok(Value::Null);
            }
            let parsed = match value {
                Value::Number(n) => n.as_f64().filter(|f| f.is_finite()).and_then(|f| {
                    let s = format!("{f}");
                    parse_scale_fraction(&s)
                }),
                Value::String(s) => parse_scale_fraction(s),
                _ => None,
            };
            let (num, den) = parsed.ok_or(
                "scale override must be a fraction like 1/2, a decimal factor in (0, 1], or a percentage like 50%",
            )?;
            Ok(json!(format!("{num}/{den}")))
        }
        "audio_codec" => {
            let s = value.as_str().ok_or("audio_codec override must be a string")?.trim().to_ascii_lowercase();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !["aac", "opus", "mp3", "flac", "pcm_s16le", "pcm_s24le", "ac3", "copy"].contains(&s.as_str()) {
                return Err("audio_codec override must be aac, opus, mp3, flac, pcm_s16le, pcm_s24le, ac3 or copy".into());
            }
            Ok(json!(s))
        }
        "audio_bitrate" => {
            let s = value.as_str().ok_or("audio_bitrate override must be a string")?.trim();
            if s.is_empty() {
                return Ok(Value::Null);
            }
            if !valid_bitrate_text(s) {
                return Err("audio_bitrate override must look like 128000, 128k or 1M".into());
            }
            Ok(json!(s))
        }
        other => Err(format!("unknown export override field '{other}'")),
    }
}

fn parse_overrides_map(o: &serde_json::Map<String, Value>) -> Result<ExportOverrides, String> {
    let mut ov = ExportOverrides::default();
    for (key, raw) in o {
        let canonical = alias_override_key(key);
        let parsed = parse_override_field(canonical, raw)?;
        if parsed.is_null() {
            continue;
        }
        match canonical {
            "container" => ov.container = parsed.as_str().map(str::to_string),
            "codec" => ov.codec = parsed.as_str().map(str::to_string),
            "bitrate" => ov.bitrate = parsed.as_str().map(str::to_string),
            "frame_rate" => ov.frame_rate = parsed.as_f64(),
            "pixel_format" => ov.pixel_format = parsed.as_str().map(str::to_string),
            "bit_depth" => ov.bit_depth = parsed.as_u64().map(|n| n as u32),
            "chroma_subsampling" => ov.chroma_subsampling = parsed.as_str().map(str::to_string),
            "alpha_channel" => ov.alpha_channel = parsed.as_bool(),
            "duration_ms" => ov.duration_ms = parsed.as_u64(),
            "scale" => ov.scale = parsed.as_str().map(str::to_string),
            "audio_codec" => ov.audio_codec = parsed.as_str().map(str::to_string),
            "audio_bitrate" => ov.audio_bitrate = parsed.as_str().map(str::to_string),
            _ => {}
        }
    }
    Ok(ov)
}

fn override_muxer(container: &str) -> Option<&'static str> {
    match container {
        "mp4" | "m4v" => Some("mp4"),
        "mov" => Some("mov"),
        "mkv" => Some("matroska"),
        "ts" | "m2ts" => Some("mpegts"),
        "webm" => Some("webm"),
        _ => None,
    }
}

fn override_pixel_format(ov: &ExportOverrides) -> Option<String> {
    if let Some(p) = &ov.pixel_format {
        return Some(p.clone());
    }
    if ov.chroma_subsampling.is_none() && ov.bit_depth.is_none() && ov.alpha_channel.is_none() {
        return None;
    }
    let base = match ov.chroma_subsampling.as_deref().unwrap_or("4:2:0") {
        "4:2:2" => "yuv422p",
        "4:4:4" => "yuv444p",
        _ => "yuv420p",
    };
    if ov.alpha_channel == Some(true) {
        Some(base.replace("yuv", "yuva"))
    } else if ov.bit_depth == Some(10) {
        Some(format!("{base}10le"))
    } else {
        Some(base.to_string())
    }
}

fn format_fps_value(fps: f64) -> String {
    if (fps - fps.round()).abs() < 1e-9 {
        format!("{}", fps.round() as i64)
    } else {
        let mut s = format!("{fps:.6}");
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
        s
    }
}

/// Append the canonical export override arguments to an FFmpeg argument list.
/// `include_codec` is false when the hardware encode path already consumed the
/// codec/bitrate override into `EncodeOptions`.
fn apply_overrides_to_args(args: &mut Vec<String>, ov: &ExportOverrides, include_codec: bool) {
    if include_codec {
        if let Some(codec) = &ov.codec {
            let enc = match codec.as_str() {
                "h264" => "libx264",
                "hevc" => "libx265",
                "av1" => "libsvtav1",
                "vp9" => "libvpx-vp9",
                _ => "copy",
            };
            args.push("-c:v".into());
            args.push(enc.into());
        }
    }
    if let Some(pix) = override_pixel_format(ov) {
        args.push("-pix_fmt".into());
        args.push(pix);
    }
    if let Some(bitrate) = &ov.bitrate {
        args.push("-b:v".into());
        args.push(bitrate.clone());
    }
    if let Some(fps) = ov.frame_rate {
        args.push("-r".into());
        args.push(format_fps_value(fps));
    }
    if let Some(ms) = ov.duration_ms {
        args.push("-t".into());
        args.push(format!("{:.3}", ms as f64 / 1000.0));
    }
    if let Some(container) = &ov.container {
        if let Some(muxer) = override_muxer(container) {
            args.push("-f".into());
            args.push(muxer.into());
        }
    }
    if let Some(scale) = &ov.scale {
        if let Some((num, den)) = parse_scale_fraction(scale) {
            let factor = num as f64 / den as f64;
            if factor < 1.0 {
                args.push("-vf".into());
                args.push(format!(
                    "scale=trunc(iw*{factor:.6}/2)*2:trunc(ih*{factor:.6}/2)*2"
                ));
            }
        }
    }
    if let Some(audio_codec) = &ov.audio_codec {
        let encoder = match audio_codec.as_str() {
            "opus" => "libopus",
            "mp3" => "libmp3lame",
            "aac" => "aac",
            "flac" => "flac",
            "pcm_s16le" => "pcm_s16le",
            "pcm_s24le" => "pcm_s24le",
            "ac3" => "ac3",
            _ => "copy",
        };
        args.push("-c:a".into());
        args.push(encoder.into());
    }
    if let Some(audio_bitrate) = &ov.audio_bitrate {
        args.push("-b:a".into());
        args.push(audio_bitrate.clone());
    }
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

fn preflight_export_overrides(ov: &ExportOverrides, args: &[String]) -> Result<(), String> {
    validate_overrides_for_export(ov)?;
    if args_copy_video(args) {
        if override_pixel_format(ov).is_some() && ov.codec.is_none() {
            return Err(
                "pixel format / bit depth / chroma / alpha overrides cannot be applied to a stream-copied video track; choose a codec override (h264, hevc, av1 or vp9) or remove the pixel override".into(),
            );
        }
        if ov.bitrate.is_some() && ov.codec.is_none() {
            return Err(
                "bitrate override needs a codec override when the video track is stream-copied; add codec h264/hevc/av1/vp9 or remove the bitrate".into(),
            );
        }
        if ov.frame_rate.is_some() && ov.codec.is_none() {
            return Err(
                "frame_rate override needs a codec override when the video track is stream-copied; add codec h264/hevc/av1/vp9 or remove the frame_rate".into(),
            );
        }
        if ov.scale.is_some() && ov.codec.is_none() {
            return Err(
                "scale override needs a codec override when the video track is stream-copied; add codec h264/hevc/av1/vp9 or remove the scale".into(),
            );
        }
        if ov.audio_bitrate.is_some() && ov.audio_codec.is_none() {
            return Err(
                "audio_bitrate override needs an audio_codec override when audio is stream-copied; add audio_codec aac/opus/mp3/flac or remove the audio_bitrate".into(),
            );
        }
    }
    Ok(())
}

fn parse_hw_decode(v: Option<&Value>) -> Result<Option<String>, ApiError> {
    match v {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(false)) => Ok(None),
        Some(Value::Bool(true)) => Ok(Some("auto".into())),
        Some(Value::String(s)) => {
            let t = s.trim().to_ascii_lowercase();
            if t.is_empty() || matches!(t.as_str(), "none" | "off" | "false" | "cpu") {
                Ok(None)
            } else if ["auto", "d3d11va", "dxva2", "vaapi", "cuda", "qsv"].contains(&t.as_str()) {
                Ok(Some(t))
            } else {
                Err(ApiError::bad_request(
                    "hw_decode must be a boolean or one of auto, d3d11va, dxva2, vaapi, cuda, qsv, none",
                ))
            }
        }
        Some(_) => Err(ApiError::bad_request("hw_decode must be a boolean or string")),
    }
}

fn parse_transcode_request(v: &Value) -> Result<ParsedTranscode, ApiError> {
    let obj = v.as_object().ok_or_else(|| ApiError::bad_request("request body must be a JSON object"))?;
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
    let hw_decode = parse_hw_decode(v.get("hw_decode"))?;
    let overrides = match v.get("overrides") {
        None | Some(Value::Null) => None,
        Some(Value::Object(o)) => Some(parse_overrides_map(o).map_err(ApiError::bad_request)?),
        Some(_) => return Err(ApiError::bad_request("\"overrides\" must be an object")),
    };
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
        if let Some(ov) = &overrides {
            if let Some(codec) = &ov.codec {
                if ["h264", "hevc", "av1"].contains(&codec.as_str()) {
                    opts.codec = Some(codec.clone());
                }
            }
            if let Some(bitrate) = &ov.bitrate {
                opts.bitrate = Some(bitrate.clone());
            }
        }
        encode_opts = Some(opts);
    }
    Ok(ParsedTranscode {
        input: input.to_string(),
        output: output.to_string(),
        args,
        encode_opts,
        explicit_encoder,
        hw_decode,
        overrides,
    })
}

/// Parse `/api/frame?scale=...`: `1/N`, a decimal factor in `(0, 1]`, a
/// percentage like `50%`, or a plain number interpreted as a percentage when
/// greater than 1.
fn parse_frame_scale(raw: &str) -> Result<f64, ApiError> {
    let s = raw.trim();
    if s.is_empty() {
        return Err(ApiError::bad_request("scale must not be empty"));
    }
    let parsed: Option<f64> = if let Some((a, b)) = s.split_once('/') {
        let (a, b) = (a.trim().parse::<f64>().ok(), b.trim().parse::<f64>().ok());
        match (a, b) {
            (Some(a), Some(b)) if a.is_finite() && b.is_finite() && a > 0.0 && b > 0.0 && a <= b => Some(a / b),
            _ => None,
        }
    } else if let Some(p) = s.strip_suffix('%') {
        p.trim().parse::<f64>().ok().filter(|n| n.is_finite() && *n > 0.0 && *n <= 100.0).map(|n| n / 100.0)
    } else {
        s.parse::<f64>().ok().and_then(|n| {
            if !n.is_finite() || n <= 0.0 {
                None
            } else if n <= 1.0 {
                Some(n)
            } else if n <= 100.0 {
                Some(n / 100.0)
            } else {
                None
            }
        })
    };
    match parsed {
        Some(f) if f.is_finite() && f > 0.0 && f <= 1.0 => Ok(f),
        _ => Err(ApiError::bad_request(
            "scale must be a fraction like 1/4, a factor in (0, 1], or a percentage like 50%",
        )),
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
