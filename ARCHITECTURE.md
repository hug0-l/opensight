# OpenSight architecture (draft)

- `src/engine.rs` — transport-agnostic `Engine::handle_text(&str) -> Vec<String>`: lowercased
  plain-text matching, JSON replies, state (document/captions/server port); no product
  licensing state or commands in the OSS build.
  `Engine::document_from_bytes` builds a document from already-loaded bytes.
- `src/inspect.rs` — shared JSON report builders (`inspect_json`, `analysis_report`,
  `hdr_report`) used by both the CLI and the Web GUI API so both stay on one code path.
- `src/loudness.rs` — ITU-R BS.1770-4 loudness (`analyze_pcm`, `analyze_wav`): 48 kHz
  K-weighting, 400 ms/75 % blocks, 3 s short-term, -70 LUFS absolute + -10 LU relative gates.
- `src/itunes.rs` — clean-room iTunes Store Package validator: 9 profiles, 69 documented
  validation strings, territory catalog, package-field checks, `validate_package`.
- `src/analysis.rs` — analysis providers (`container-sanity`, `conflicts`, `missing-subtitle`),
  the 20 documented conflict specs and `conflict_schema_json`.
- `src/qr.rs` — pure-Rust QR Code (Model 2, byte mode) encoder supporting all four
  ECC levels (L/M/Q/H), versions 1–40 (auto-selected up to 2953 bytes), UTF-8 ECI 26
  headers for non-ASCII payloads, all eight masks and ISO penalty scoring. Used by the
  test-signal QR overlay (per-frame payload with timecode and frame counter, selectable ECC).
- `src/signal.rs` — native test-signal renderer (base patterns, frame counter, moving
  rectangle, noise, random rectangles, picture-properties panel, timecode/burn-in text,
  QR code of the per-frame timecode/frame-number payload) with PCM WAV writer and FFmpeg
  `libx264`/`aac` encode to MP4/MOV or MPEG-TS; exposed as `POST /api/test-signal`
  (New Test Signal dialog, `video.qr_ecc` = l/m/q/h).
- `src/export_jobs.rs` — asynchronous FFmpeg export job registry behind
  `POST /api/export/start`, `GET /api/export/jobs`, `GET /api/export/status?id=`,
  `POST /api/export/cancel` (kills the FFmpeg child/children and removes partial output) and
  `POST /api/export/clear`; `-progress pipe:1` timestamps drive job progress. Supports the
  CPU tone-map pipeline (decoder + encoder child processes are both registered for cancel),
  hardware-encode/hardware-decode attempts with CPU fallback, `stream_copy` reporting for real
  stream copies, and `hw_fallback_reason` when hardware encoding is unavailable/unsupported.
- `src/ui.rs` + `ui/` — embedded Web GUI (`index.html`, `app.js`, `style.css` via
  `include_str!`) and a std-only loopback HTTP server: `GET /`, `/ui/app.js`, `/ui/style.css`,
  `/api/state`, `/api/conflicts/schema`, `/api/itunes/rules`, `/api/watch?path=...`,
  `/api/export/jobs`, `/api/export/status?id=...`;
  `POST /api/inspect`, `/api/command`, `/api/hdr`, `/api/loudness`,
  `/api/itunes/validate`, `/api/itunes/build`, `/api/properties/editability`,
  `/api/test-signal`, `/api/document/edit` (session edits: crop/resize via Engine plus
  clean aperture, PAR, colour values, video language, audio mute/solo/language, subtitle
  fields, trim, chapters, flags, user metadata and `export_overrides` for codec/bitrate/
  bit depth/chroma/alpha/duration/fps/container/audio codec/audio bitrate/scale), `/api/reveal` (OS file-manager reveal,
  `dry_run` supported), `/api/export/start`, `/api/export/cancel`, `/api/export/clear`,
  `/api/transcode` (sync contract preserved; optional `tone_map` CPU LUT path, `hw_decode`
  hardware decode with CPU fallback, hardware-encode policy fields including VP9/WebM and
  an `overrides` object applied to FFmpeg arguments with 422 guidance for incompatible
  codec/pixel-format/container/alpha combinations).
  `/api/frame` accepts an optional `scale` (`1/4`, `0.5`, `50%`, ...) for reduced-size
  frame extraction; `/api/media` accepts the same `scale` and serves a cached, bounded
  FFmpeg H.264/AAC playback proxy (audio-only inputs are served unchanged).
  `/api/state` also carries `"edits"` (session document edits, reset on
  new inspection).
  Request bodies are capped,
  one thread per connection, `Connection: close`, CSP `default-src 'none'` (self-only assets).
  `/api/state` also carries an `engine` session summary (document video props, track labels,
  captions, stream/loop/gutter flags, server port); `/api/inspect` adds file timestamps.
  The UI shell follows the the original product outline's functional partitioning: 9-menu top bar, centre
  player stage + transport/Jump-to/timeline strip, right Inspector (`Container`, `Video`,
  `Audio`, `Subtitles`, `Time`, `Flags` + `Inspect | Edit`), and a bottom dock (`Analysis`,
  `Scopes`, `Meters`, `Time`, `Export`, plus the Tools/Diagnostics `HDR Calculator` and
  `Engine Console`). Unbuilt controls are visibly disabled/planned; implemented Engine
  session edits (`video crop`, `video size`, `video revert`) live in Inspector ▸ Video ▸ Edit.
- `src/bin/opensight.rs` — CLI (`inspect`, `analyze`, `uri`, `task`, `hdr`, `loudness`,
  `itunes-validate`, `ffprobe`, `frame`, `transcode`, `engine`, `trim-audio`, `serve`, `ui`).
- next: `model` (document, tracks), `media` (containers/codecs), `export`; native player UI.
- Codec policy: native for open formats; patent-encumbered codecs through an optional runtime
  FFmpeg bridge (separate dynamic library / process).
