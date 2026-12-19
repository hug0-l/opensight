# OpenSight architecture (draft)

- `src/engine.rs` — transport-agnostic `Engine::handle_text(&str) -> Vec<String>`: lowercased
  plain-text matching, JSON replies, state (document/captions/licence/server port).
  `Engine::document_from_bytes` builds a document from already-loaded bytes.
- `src/inspect.rs` — shared JSON report builders (`inspect_json`, `analysis_report`,
  `hdr_report`) used by both the CLI and the Web GUI API so both stay on one code path.
- `src/ui.rs` + `ui/` — embedded Web GUI (`index.html`, `app.js`, `style.css` via
  `include_str!`) and a std-only loopback HTTP server: `GET /`, `/ui/app.js`, `/ui/style.css`,
  `/api/state`; `POST /api/inspect`, `/api/command`, `/api/hdr`. Request bodies are capped,
  one thread per connection, `Connection: close`, CSP `default-src 'none'` (self-only assets).
  `/api/state` also carries an `engine` session summary (document video props, track labels,
  captions, stream/loop/gutter flags, server port); `/api/inspect` adds file timestamps.
  The UI shell follows the Switch outline's functional partitioning: 9-menu top bar, centre
  player stage + transport/Jump-to/timeline strip, right Inspector (`Container`, `Video`,
  `Audio`, `Subtitles`, `Time`, `Flags` + `Inspect | Edit`), and a bottom dock (`Analysis`,
  `Scopes`, `Meters`, `Time`, `Export`, plus the Tools/Diagnostics `HDR Calculator` and
  `Engine Console`). Unbuilt controls are visibly disabled/planned; implemented Engine
  session edits (`video crop`, `video size`, `video revert`) live in Inspector ▸ Video ▸ Edit.
- `src/bin/opensight.rs` — CLI (`inspect`, `analyze`, `uri`, `hdr`, `ffprobe`, `frame`,
  `engine`, `trim-audio`, `serve`, `ui`).
- next: `model` (document, tracks), `media` (containers/codecs), `export`; native player UI.
- Codec policy: native for open formats; patent-encumbered codecs through an optional runtime
  FFmpeg bridge (separate dynamic library / process).
