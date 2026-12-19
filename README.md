# OpenSight

Rust clean-room reimplementation of a Telestream Switch-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `../cleanroom-spec/20-switch-6.0-spec.md`, `21-switch-options-workflows-deepdive.md`
- Mechanism / native-verified Engine protocol: `../cleanroom-spec/evidence/switch-engine-native-findings.md`
- Clean-room rules: `../cleanroom-spec/01-methodology.md`; decisions: `../cleanroom-spec/96-unknowns-register.md`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1), WebSocket server (text + binary frames), URI dispatch and URL→XML task conversion/dispatch (SW-03), analysis providers (SW-04), HDR tone-map module, WAV trim + tests
- [x] optional runtime FFmpeg/FFprobe bridge (`ffprobe` / `frame` CLI; env overrides `OPENSIGHT_FFMPEG`, `OPENSIGHT_FFPROBE`; never a static GPL link)
- [x] embedded Web GUI (`opensight ui <port> [file]`): layout-aligned shell — 9-menu top bar, Welcome/Recent Media screen, centre player stage with real `<video controls>` / `<audio controls>` media from `GET /api/media` (HTTP Range 206), `<img>` previews and FFmpeg `/api/frame` fallback thumbnails, transport/scrubber/jump/loop wired to the media element, live WebAudio `AnalyserNode` meters and scopes (oscilloscope while playing; frame-derived Luma/Vector/Parade when paused), right Inspector with `Container · Video · Audio · Subtitles · Time · Flags` tabs and an `Inspect | Edit` toggle, bottom dock with `Analysis` (Conflicts + `N issue(s) found`), `Scopes`, `Meters`, `Time`, `Export` (`copy` / `mp4-h264-aac` / `webm-vp9-opus` form → `POST /api/transcode` with job list), `HDR Calculator` and `Engine Console`, and a `localStorage` Preferences dialog for playback/overlay/export defaults. Assets in `ui/` compiled into the binary, loopback-only std HTTP server, no external requests
- [ ] native demux/decode for additional open containers; MP4 `colr` colour metadata (primaries/transfer/matrix/range), AVI video fourcc + audio stream formats and MP4 audio/subtitle sample entries are parsed, while bit depth/chroma from bitstream headers, GOP structure, chapters, timecode tracks and per-frame flags are not parsed by the native probes yet
- [ ] full editable-field matrix beyond the Engine session crop/display size (Video ▸ `Engine Session Edit`); native reverse playback/decode parity and conformance S-01..S-34, W-31..W-33

## URI tasks and binary WebSocket frames

- **URL → XML task (SW-03)** — `opensight_engine::uri::to_xml_task(uri)` converts
  `switch://open?...`, `switch://close?...`, `switch://server?...` and
  `switch://license?...` / `switch-license://<payload>` into the native task schema
  `<open file="..." jumptotime="..." jumptotimecode="..." timecodesource="..." jumptoframe="..."/>`,
  `<close file="..."/>`, `<server port="..." file="..."/>` and `<license serialNumber="..."/>`.
  Scheme and verb are case-insensitive (a `/` suffix on the verb is dropped), query keys are
  lowercased, values are percent-decoded, known attributes are emitted in canonical order with
  XML-escaped values, and unknown schemes/verbs or invalid/missing required attributes return
  `None`. `switch-license://<payload>` uses the payload as `serialNumber` when no query is
  present; with a query, `serialNumber` comes from the `serialNumber` parameter.
- **Task dispatch** — `opensight_engine::uri::dispatch_task(&mut engine, uri)` maps tasks onto
  existing Engine behaviour: `open` opens the document in the Engine (`Engine::open_document`;
  jump attributes are carried in the XML but the Engine has no seek state), `close` sends
  `close window`, `server` sends `start server <port> <file>`, and `license` sends
  `license set <serialNumber>` (the Engine replies with its deprecated-license error when a
  document is open and is silent otherwise). Invalid URIs return `Err`.
- **CLI** — `opensight uri <uri>` adds an `"xml"` field when the URI maps to a task;
  `opensight task <uri>` converts and dispatches on a fresh Engine and prints
  `{"xml": "...", "replies": ["<Engine JSON reply>", ...]}` (exit `3` for invalid tasks).
- **Binary WebSocket (SW-01)** — incoming binary frames (opcode `0x2`) are accepted and ignored
  (connection stays open, no reply). Outgoing video frame payloads use
  `ws::encode_video_frame(frame_number, image_bytes)` → `[0x01][BE32 frame_number][00 00 00][image bytes]`
  and `ws::write_binary_frame(stream, payload)` sends them as an unmasked binary frame.

## Web GUI

    cargo run --bin opensight -- ui 8765 [file]

Serves the GUI on `http://127.0.0.1:8765` (loopback only; optional `file` is opened and
inspected at startup). `ui/index.html`, `ui/app.js` and `ui/style.css` are embedded with
`include_str!`; the page loads no external fonts, scripts or CDNs and makes no external requests.

### Layout (aligned with `switch-ui-layout-outline.md` §3–§7, own visuals and copy)

- **Top menu bar** — 9 menus: `File · Edit · View · Playback · Audio · Subtitles · Window · Help · Tools`.
  Runnable items call `/api/command` and show the Engine reply in the bottom **status strip**
  (and the Engine Console transcript); client actions (Preferences, timecode/frame-URL/report
  copy, marks, stop, mute/volume, shortcuts) execute locally. Every menu item is implemented —
  there are no disabled `PLANNED` entries. Mapping vs the outline: the outline's `Inspect` group
  lives at the top of `View` (`Container · Video · Audio · Subtitles · Time · Flags · Allow Editing`,
  chords `Alt+1..7`), `Control` is surfaced as `Playback`, `Export` lives in the Inspector footer
  `Export ▾` and the Export dock panel, and `Tools` adds the `Diagnostics` group (Engine Console,
  HDR Calculator, …). Menus are keyboard-navigable (`↓` opens, `←/→` switch menus, `Esc` closes).
- **Welcome / empty state** — logo + title, open-path input, `Recent Media` list stored in browser
  `localStorage` (`opensight.recentFiles`, max 8, click to inspect, remove, Clear), and shortcuts
  to the **HDR Calculator** and **Engine Console**. Shown at startup when no document is open,
  from `Window ▸ Show Welcome Screen`, or after `close window`.
- **Player stage** (centre) — format/file bar, real media surface: `<video controls>` for video
  containers and `<audio controls>` for audio via `GET /api/media?path=…` (with HTTP `Range`
  seeking), `<img>` for images, and an FFmpeg `/api/frame` thumbnail when the browser cannot
  decode the container (or FFmpeg is unavailable). Overlay badges (`View ▸ Overlay Badges`, persisted
  in preferences) show format/duration/size/current time, source/display/rate and state/speed/
  volume/loop/gutters. Transport row drives the media element (Play/Pause, Step ±1 frame using the
  probe fps or 1/25, Skip ±1/±10 s, Jump to Start/End, Loop toggle sets `element.loop`, scrubber,
  Mute/Volume) while still sending the matching Engine command; `Jump to…` fields seek the player
  and send `jump to <value>`; the timeline strip ruler/zoom/display mode is selectable and its
  playhead follows the player, clicking it seeks.
- **Inspector** (right dock) — tabs `Container · Video · Audio · Subtitles · Time · Flags` plus an
  `Inspect | Edit` toggle. Sections and tables follow the outline's row grammar (`label:` + value
  pill):
  - Container: `File` (Name, Directory, Size, Type, Duration, Created, Modified), `Metadata`
    (`FileTabMetadataTable`), `Secondary Audio`, `Secondary Subtitles`.
  - Video: `Format … Display Size` rows with the 14 **conflict badge** chips (Bit Rate, Bit Depth,
    Chroma Subsampling, Color Space, Color Primaries, Matrix Coefficients, Transfer
    Characteristics, Range, Alpha Channel, Language, Duration, Frame Rate & Field Order, Clean
    Aperture, Pixel Aspect Ratio) that jump to the Analysis tab. Colour Space, Colour Primaries,
    Matrix Coefficients, Transfer Characteristics, Range and Dynamic Range come from the MP4 video
    track `colr` box (`nclx`/`nclc`, readable names for BT.709/BT.2020/ST 2084 PQ/HLG etc.) with
    an `HDR` badge when transfer is PQ or HLG; Format also falls back to the AVI `videoCodec`
    fourcc. `Video Properties` (`VideoMetadataTable`) shows track count/codecs, colour details,
    source/display dimensions, Engine crop, frame-rate estimate (probe fps or 25 fps stepping
    default) and average bitrate derived from file size/duration; empty state `No Video`.
  - Audio: `AudioTrackTable` (Track, Name, File, Channels, Format, Language, Availability, Mute —
    the Mute checkbox controls the player) feeds per-track channels and codec/format from MP4 audio
    sample entries (`mp4a`/`alac`/`ac-3`, channels, sample rate) and AVI `strf` WAVEFORMATEX
    (format tag, channels, sample rate, bits); WAV keeps its global format fields. `AudioDetails`
    (`Program · Format · Channels · Bit Depth · Bit Rate · Sample Rate · Language · Duration ·
    Other`); empty state `No Audio`.
  - Subtitles: `MetadataTable` (Track, File, Format, Language) + `SubtitleDetails`, with per-track
    MP4 subtitle sample-entry codecs (`wvtt`/`stpp`/`sbtl`/`tx3g`, from `subtitleCodecs`); empty
    state `No Subtitles`; Engine caption state with `Captions On/Off/Settings` commands.
  - Time: `Timecode` (`TimecodeTable` with live player timecode), `Trim` (real Mark In/Out marks
    with Set In/Out/Clear and Go-to-mark), `Chapters` (`No chapters reported.`). Flags: `FlagsTable`
    renders the live Engine session state (Loop, Loop Trim, Captions, Audio Stream, Meters,
    Gutters) with Toggle commands; per-frame media flags are not reported by the probes.
  - Edit mode keeps fields as honest read-only pills (`—` only when the probes do not report the
    value) and exposes live Engine session edits (`video crop`, `video size`, `video revert`) under
    Video ▸ `Engine Session Edit`. Footer `Export ▾` opens real actions: **Export Movie /
    Transcode…**, **Export Current Frame…** (downloads `/api/frame` PNG) and **Export Inspector
    Report…** (downloads JSON).
- **Dock** (bottom) — `Analysis · Scopes · Meters · Time · Export` and the
  `Tools / Diagnostics` group `HDR Calculator · Engine Console`. Analysis shows a single
  `Description` Conflicts table (severity icon + message + id) fed by `/api/inspect` findings,
  a `N issue(s) found` summary and `No document to analyze.` when empty; selecting a row returns
  to Inspector ▸ Video. Scopes renders three `<canvas>` scopes from a WebAudio `AnalyserNode`
  graph while audio plays (waveform / L-R Lissajous / channel parade) and from the current
  video/image frame pixels when paused or silent (Luma plot / Cb-Cr vector / RGB parade). Meters
  renders a live L/R peak+RMS `<canvas>` with numeric dBFS readouts from the channel splitter.
  Time follows the player timecode, document start/duration/frame rate. Export is a working
  two-beat flow: Export Details (summary rows Container/Video/Audio/Timecode/Restrictions, output
  path, preset `copy` / `mp4-h264-aac` / `webm-vp9-opus`, optional start/end seconds, live FFmpeg
  args preview) posts to `/api/transcode`; Export Progress lists running → done (output path and
  size) or error jobs with a Clear button.
- **Preferences** (`File ▸ Preferences…`, browser `localStorage` key `opensight.preferences`) —
  playback defaults (loop, speed 0.25×–2×), overlay-badges default and export defaults (preset,
  output directory) applied to the stage/media element, overlay visibility and Export form.
- **Tools / Diagnostics** — the HDR Calculator (PQ/HLG RGB tone-map with swatches and numeric
  output) and Engine Console (transcript, quick chips, history) from the first GUI pass are kept
  with the same IDs and API calls.

### API

| Route | Purpose |
| --- | --- |
| `GET /`, `/ui/app.js`, `/ui/style.css` | embedded assets |
| `GET /api/state` | product/version, whether a document is open, `document`, `analysis`, and `engine` (Engine session summary: document video props, track labels, captions, stream/loop/gutter flags, server port) |
| `POST /api/inspect` `{"path":"..."}` | everything `inspect_json` returns + `"analysis"`, plus `file created unix` / `file modified unix` timestamps for the File section. ISO-BMFF adds `videoColour` (`track`, `colourType`, `primaries`/`primariesName`, `transfer`/`transferName`, `matrix`/`matrixName`, `fullRange`, `hdr`), `audioTracks` (`track`, `codec`, `channels`, `sampleRate`) and `subtitleCodecs`; AVI adds `videoCodec` and `audioTracks` (`formatTag`, `channels`, `sampleRate`, `bitsPerSample`) |
| `POST /api/command` `{"command":"..."}` | `{"kind":"engine replies","command":...,"replies":[...]}` |
| `POST /api/hdr` `{"transfer":"pq\|hlg","rgb":[r,g,b]}` | `{"kind":"hdr tone map","transfer","input","output","config"}` |
| `GET /api/media?path=...` | local media bytes with extension-based Content-Type, `Accept-Ranges: bytes`, single-range `Range: bytes=…` → `206` + `Content-Range` (`200` full, `416` unsatisfiable, 512 MiB cap) |
| `GET /api/frame?path=...&t=<secs>` | one PNG frame extracted via the optional FFmpeg bridge (`image/png`; `422` when FFmpeg is absent/fails, `404` missing file, `400` bad `t`) |
| `POST /api/transcode` `{"input","output","args":["..."]}` | runs the optional FFmpeg bridge and returns `{"kind":"transcoded","input","output","args","size"}` (`404` missing input, `422` ffmpeg failure) |

Request bodies are capped at 64 KiB (`413`); path/JSON/validation failures return
`{"error":"..."}` JSON with `400`/`404`/`416`/`422`. Exit codes for `opensight ui`: `64` bad
port/usage, `2` unreadable warm-up file, `3` malformed media, `6` port already bound.

### Known gaps

- Playback uses the browser's built-in media decoders through `/api/media`; containers the
  browser cannot decode fall back to an FFmpeg `/api/frame` preview. Reverse playback, slow
  forward/backward and chapter/flag navigation remain Engine protocol commands without a local
  frame-stepping implementation.
- Inspector tables stay honest: MP4 `colr` colour metadata, MP4 audio sample-entry channels/rate
  and subtitle codecs, and AVI video fourcc + audio channels/rate/bits are now real probe values
  (shown as `—` only when the box/chunk is absent). Still not reported by the native probes:
  MP4 bit depth/chroma subsampling derived from bitstream headers, HDR mastering display / MaxCLL,
  language tags, chapters, timecode tracks, per-frame flags, and colour/channel details for
  Matroska/MPEG-TS. Frame rate is only exact when the probe reports it (AVI); otherwise stepping
  assumes 25 fps and the UI says so.
- Timeline GOP / datarate / audio-waveform layers are not decoded; the strip provides the real
  ruler, zoom, display-mode readout, click-to-seek and live playhead. Scopes render live audio
  while playing and frame-pixel derived plots when paused/silent.
- Menu chord labels are displayed for reference; global shortcuts implemented are Space, ←/→,
  Shift+←/→, L, M, Alt+1…6, Esc and preferences/About actions. The outline's `Alt+6`
  Inspect/Flags chord conflict is left to a future product decision.

## Verify
    cargo test -q
    cargo run -p opensight-engine --bin opensight-engine    # stdin: one command per line
    cargo run --bin opensight -- ui 8765 [file]              # Web GUI at http://127.0.0.1:8765
    cargo run --bin opensight -- ffprobe <file>               # FFmpeg bridge JSON (optional install)
    cargo run --bin opensight -- frame <in> <out.png> [secs]  # extract one frame
    cargo run --bin opensight -- transcode <in> <out> [ffmpeg args...] # convert/remux via FFmpeg bridge
    cargo run --bin opensight -- uri "switch://open?file=clip.mp4"      # action JSON + task xml
    cargo run --bin opensight -- task "switch://server?port=8765&file=clip.mp4" # XML task + Engine replies
