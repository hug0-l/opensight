# OpenSight

Rust clean-room reimplementation of a Telestream Switch-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `../cleanroom-spec/20-switch-6.0-spec.md`, `21-switch-options-workflows-deepdive.md`
- Mechanism / native-verified Engine protocol: `../cleanroom-spec/evidence/switch-engine-native-findings.md`
- Clean-room rules: `../cleanroom-spec/01-methodology.md`; decisions: `../cleanroom-spec/96-unknowns-register.md`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1), WebSocket server, URI dispatch (SW-03), analysis providers (SW-04), HDR tone-map module, WAV trim + tests
- [x] optional runtime FFmpeg/FFprobe bridge (`ffprobe` / `frame` CLI; env overrides `OPENSIGHT_FFMPEG`, `OPENSIGHT_FFPROBE`; never a static GPL link)
- [x] embedded Web GUI (`opensight ui <port> [file]`): self-contained dark SPA with Inspector (probe + analysis findings), Engine console and HDR tone-map calculator; assets in `ui/` compiled into the binary, loopback-only std HTTP server, no external requests
- [ ] native demux/decode for additional open containers; export presets & full converter pipeline
- [ ] native player UI / editable-field matrix (the Web GUI covers inspection, findings, Engine console and HDR; playback & per-field editing are still pending)
- [ ] conformance S-01..S-34, W-31..W-33

## Web GUI

    cargo run --bin opensight -- ui 8765 [file]

Serves the GUI on `http://127.0.0.1:8765` (loopback only; optional `file` is opened and
inspected at startup). `ui/index.html`, `ui/app.js` and `ui/style.css` are embedded with
`include_str!`; the page loads no external fonts, scripts or CDNs.

- **Inspector** — enter a local path, `POST /api/inspect` probes it (MP4/MOV, WAV, MPEG-TS,
  AVI, Matroska, images), runs the v1 analysis providers, shows stat tiles, every container
  property and severity-coloured findings. The inspected file also becomes the Engine document.
- **Engine console** — sends plain-text commands through `POST /api/command`
  (`Engine::handle_text` replies rendered as JSON).
- **HDR calculator** — PQ/HLG encoded RGB (0..1) through `POST /api/hdr`, showing input/output
  swatches, numeric output and the active `ToneMapConfig`.

| Route | Purpose |
| --- | --- |
| `GET /`, `/ui/app.js`, `/ui/style.css` | embedded assets |
| `GET /api/state` | product/version, whether a document is open, document summary, analysis findings |
| `POST /api/inspect` `{"path":"..."}` | everything `inspect_json` returns + `"analysis"` |
| `POST /api/command` `{"command":"..."}` | `{"kind":"engine replies","command":...,"replies":[...]}` |
| `POST /api/hdr` `{"transfer":"pq\|hlg","rgb":[r,g,b]}` | `{"kind":"hdr tone map","transfer","input","output","config"}` |

Request bodies are capped at 64 KiB (`413`); path/JSON/validation failures return
`{"error":"..."}` JSON with `400`/`404`/`422`. Exit codes for `opensight ui`: `64` bad port/usage,
`2` unreadable warm-up file, `3` malformed media, `6` port already bound.

## Verify
    cargo test -q
    cargo run -p opensight-engine --bin opensight-engine    # stdin: one command per line
    cargo run --bin opensight -- ui 8765 [file]              # Web GUI at http://127.0.0.1:8765
    cargo run --bin opensight -- ffprobe <file>               # FFmpeg bridge JSON (optional install)
    cargo run --bin opensight -- frame <in> <out.png> [secs]  # extract one frame
