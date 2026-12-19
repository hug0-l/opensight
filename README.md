# OpenSight

Rust clean-room reimplementation of a Telestream Switch-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `../cleanroom-spec/20-switch-6.0-spec.md`, `21-switch-options-workflows-deepdive.md`
- Mechanism / native-verified Engine protocol: `../cleanroom-spec/evidence/switch-engine-native-findings.md`
- Clean-room rules: `../cleanroom-spec/01-methodology.md`; decisions: `../cleanroom-spec/96-unknowns-register.md`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1), WebSocket server, URI dispatch (SW-03), analysis providers (SW-04), HDR tone-map module, WAV trim + tests
- [x] optional runtime FFmpeg/FFprobe bridge (`ffprobe` / `frame` CLI; env overrides `OPENSIGHT_FFMPEG`, `OPENSIGHT_FFPROBE`; never a static GPL link)
- [x] embedded Web GUI (`opensight ui <port> [file]`): layout-aligned shell — 9-menu top bar, Welcome/Recent Media screen, centre player stage with transport + Jump-to fields + timeline strip, right Inspector with `Container · Video · Audio · Subtitles · Time · Flags` tabs and an `Inspect | Edit` toggle, bottom dock with `Analysis` (Conflicts + `N issue(s) found`), `Scopes`, `Meters`, `Time`, `Export` (two-beat placeholder), `HDR Calculator` and `Engine Console`. Assets in `ui/` compiled into the binary, loopback-only std HTTP server, no external requests
- [ ] native demux/decode for additional open containers; export presets & full converter pipeline
- [ ] native player UI (decoded video/audio, real scrubber and timecode) and full editable-field matrix; the Web GUI currently edits only the Engine session crop/display size under Inspector ▸ Video ▸ Edit
- [ ] conformance S-01..S-34, W-31..W-33

## Web GUI

    cargo run --bin opensight -- ui 8765 [file]

Serves the GUI on `http://127.0.0.1:8765` (loopback only; optional `file` is opened and
inspected at startup). `ui/index.html`, `ui/app.js` and `ui/style.css` are embedded with
`include_str!`; the page loads no external fonts, scripts or CDNs and makes no external requests.

### Layout (aligned with `switch-ui-layout-outline.md` §3–§7, own visuals and copy)

- **Top menu bar** — 9 menus: `File · Edit · View · Playback · Audio · Subtitles · Window · Help · Tools`.
  Runnable items call `/api/command` and show the Engine reply in the bottom **status strip**
  (and the Engine Console transcript); items whose Engine feature does not exist are disabled and
  tagged `PLANNED`. Mapping vs the outline: the outline's `Inspect` group lives at the top of
  `View` (`Container · Video · Audio · Subtitles · Time · Flags · Allow Editing`, chords `Alt+1..7`),
  `Control` is surfaced as `Playback`, `Export` lives in the Inspector footer `Export ▾` and the
  Export dock panel, and `Tools` adds the `Diagnostics` group (Engine Console, HDR Calculator, …).
  `Edit` and the panel-settings/volume items are planned. Menus are keyboard-navigable
  (`↓` opens, `←/→` switch menus, `Esc` closes).
- **Welcome / empty state** — logo + title, open-path input, `Recent Media` list stored in browser
  `localStorage` (`opensight.recentFiles`, max 8, click to inspect, remove, Clear), and shortcuts
  to the **HDR Calculator** and **Engine Console**. Shown at startup when no document is open,
  from `Window ▸ Show Welcome Screen`, or after `close window`.
- **Player stage** (centre) — format/file bar, placeholder stage with hideable overlay badges
  (`View ▸ Overlay Badges`), transport row (Play, Pause, Step ±, Skip ±10 s, Jump to Start/End,
  Loop toggle, disabled scrubber/mute/volume), `Jump to…` fields with `Time · Frame Count · Timecode`
  tabs (`jump to <value>`), and a timeline strip (`GOP · Datarate · Flags · Audio Waveforms`
  selector, Zoom, I/P/B legend and `Indexing…` placeholder).
- **Inspector** (right dock) — tabs `Container · Video · Audio · Subtitles · Time · Flags` plus an
  `Inspect | Edit` toggle. Sections and tables follow the outline's row grammar (`label:` + value
  pill):
  - Container: `File` (Name, Directory, Size, Type, Duration, Created, Modified), `Metadata`
    (`FileTabMetadataTable`), `Secondary Audio`, `Secondary Subtitles`.
  - Video: `Format … Display Size` rows with the 14 **conflict badge** chips (Bit Rate, Bit Depth,
    Chroma Subsampling, Color Space, Color Primaries, Matrix Coefficients, Transfer
    Characteristics, Range, Alpha Channel, Language, Duration, Frame Rate & Field Order, Clean
    Aperture, Pixel Aspect Ratio) that jump to the Analysis tab; `Video Properties`
    (`VideoMetadataTable`); empty state `No Video`.
  - Audio: `AudioTrackTable` (Track, Name, File, Channels, Format, Language, Availability, Mute,
    Solo) + `AudioDetails` (`Program · Format · Bit Depth · Bit Rate · Sample Rate · Language ·
    Duration · Other`); empty state `No Audio`.
  - Subtitles: `MetadataTable` (Track, File, Format, Language) + `SubtitleDetails`; empty state
    `No Subtitles`; Engine caption state with `Captions On/Off/Settings` commands.
  - Time: `Timecode` (`TimecodeTable`), `Trim`, `Chapters`. Flags: `FlagsTable`.
  - Edit mode renders editable rows as disabled inputs titled `edit not available in this build`;
    exceptions implemented against the Engine session (`video crop`, `video size`, `video revert`)
    live under Video ▸ `Engine Session Edit`. Footer `Export ▾` opens a planned-items popover.
- **Dock** (bottom) — `Analysis · Scopes · Meters · Time · Export` and the
  `Tools / Diagnostics` group `HDR Calculator · Engine Console`. Analysis shows a single
  `Description` Conflicts table (severity icon + message + id) fed by `/api/inspect` findings,
  a `N issue(s) found` summary and `No document to analyze.` when empty; selecting a row returns
  to Inspector ▸ Video. Scopes shows `Luma · Vector · Component Parade` placeholders; Meters
  shows a static L/R placeholder; Time shows the document-start timecode and duration; Export
  shows the two disabled beats `Export Details` (Container/Video/Audio/Timecode/Restrictions
  rows, `Export with the following parameters?`) → `Export Progress` (`No export jobs.`).
- **Tools / Diagnostics** — the HDR Calculator (PQ/HLG RGB tone-map with swatches and numeric
  output) and Engine Console (transcript, quick chips, history) from the first GUI pass are kept
  with the same IDs and API calls.

### API

| Route | Purpose |
| --- | --- |
| `GET /`, `/ui/app.js`, `/ui/style.css` | embedded assets |
| `GET /api/state` | product/version, whether a document is open, `document`, `analysis`, and `engine` (Engine session summary: document video props, track labels, captions, stream/loop/gutter flags, server port) |
| `POST /api/inspect` `{"path":"..."}` | everything `inspect_json` returns + `"analysis"`, plus `file created unix` / `file modified unix` timestamps for the File section |
| `POST /api/command` `{"command":"..."}` | `{"kind":"engine replies","command":...,"replies":[...]}` |
| `POST /api/hdr` `{"transfer":"pq\|hlg","rgb":[r,g,b]}` | `{"kind":"hdr tone map","transfer","input","output","config"}` |

Request bodies are capped at 64 KiB (`413`); path/JSON/validation failures return
`{"error":"..."}` JSON with `400`/`404`/`422`. Exit codes for `opensight ui`: `64` bad port/usage,
`2` unreadable warm-up file, `3` malformed media, `6` port already bound.

### Known gaps in the aligned UI

- No decoded video/audio playback: the stage, scrubber, timeline layers and live timecode are
  placeholders; transport buttons only send Engine commands (`play`, `step forward`, …).
- Inspector data comes from the probes: Container brand/timescale/duration, track counts, codecs,
  WAV/AVI dimensions and rate are real, while per-stream video properties (bit depth, subsampling,
  colour, range, …), audio channels/language, subtitle metadata, timecode sources, chapters and
  flags are shown as `—` / empty states because the probes do not report them yet.
- Scopes, Meters, Export, Preferences, Edit/clipboard commands and iTunes-style packaging are
  placeholders or disabled `planned` items (own wording only; no vendor assets or copy).
- Menu chord labels are displayed for reference; the only global shortcut handled by the page is
  `Esc` for closing menus. The outline's `Alt+6` Inspect/Flags chord conflict is left to a future
  product decision.

## Verify
    cargo test -q
    cargo run -p opensight-engine --bin opensight-engine    # stdin: one command per line
    cargo run --bin opensight -- ui 8765 [file]              # Web GUI at http://127.0.0.1:8765
    cargo run --bin opensight -- ffprobe <file>               # FFmpeg bridge JSON (optional install)
    cargo run --bin opensight -- frame <in> <out.png> [secs]  # extract one frame
    cargo run --bin opensight -- transcode <in> <out> [ffmpeg args...] # convert/remux via FFmpeg bridge
