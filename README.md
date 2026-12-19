# OpenSight

Rust clean-room reimplementation of a reference-class media player, inspector and
converter (Windows x64 first, portable core).

- Specification: `local design notes`, `local design notes`
- Mechanism / native-verified Engine protocol: `local design notes`
- Clean-room rules: `local design notes`; decisions: `local design notes`

## Status
- [x] `opensight-engine` crate: Engine plain-text command dispatcher (spec 20 §9.1), WebSocket server (text + binary frames), URI dispatch and URL→XML task conversion/dispatch (SW-03; open/close/server tasks only — no product licensing), analysis providers (SW-04: container sanity, container-vs-essence conflict detectors, missing subtitle/missing audio), ITU-R BS.1770-4 loudness (`loudness` module, CLI + HTTP), clean-room iTunes Store Package validator (SW-06: 9 profiles, 69 documented rules, CLI + HTTP), HDR tone-map module, WAV trim + tests
- [x] optional runtime FFmpeg/FFprobe bridge (`ffprobe` / `frame` CLI; env overrides `OPENSIGHT_FFMPEG`, `OPENSIGHT_FFPROBE`; never a static GPL link)
- [x] embedded Web GUI (`opensight ui <port> [file]`): layout-aligned shell — 9-menu top bar, Welcome/Recent Media screen, centre player stage with real `<video controls>` / `<audio controls>` media from `GET /api/media` (HTTP Range 206), `<img>` previews and FFmpeg `/api/frame` fallback thumbnails, transport/scrubber/jump/loop wired to the media element, live WebAudio `AnalyserNode` meters and scopes (oscilloscope while playing; frame-derived Luma/Vector/Parade when paused), right Inspector with `Container · Video · Audio · Subtitles · Time · Flags` tabs and an `Inspect | Edit` toggle, bottom dock with `Analysis` (Conflicts + `N issue(s) found`), `Scopes`, `Meters`, `Time`, `Export` (`copy` / `mp4-h264-aac` / `webm-vp9-opus` form → `POST /api/transcode` with job list), `HDR Calculator` and `Engine Console`, and a `localStorage` Preferences dialog for playback/overlay/export defaults. Assets in `ui/` compiled into the binary, loopback-only std HTTP server, no external requests
- [ ] native demux/decode for additional open containers; MP4 `colr` colour metadata (primaries/transfer/matrix/range), AVI video fourcc + audio stream formats and MP4 audio/subtitle sample entries are parsed, while bit depth/chroma from bitstream headers, GOP structure, chapters, timecode tracks and per-frame flags are not parsed by the native probes yet
- [ ] full editable-field matrix beyond the Engine session crop/display size (Video ▸ `Engine Session Edit`); native reverse playback/decode parity and conformance S-01..S-34, W-31..W-33

## URI tasks and binary WebSocket frames

- **URL → XML task (SW-03)** — `opensight_engine::uri::to_xml_task(uri)` converts
  `legacy-scheme://open?...`, `legacy-scheme://close?...` and `legacy-scheme://server?...` into the native task schema
  `<open file="..." jumptotime="..." jumptotimecode="..." timecodesource="..." jumptoframe="..."/>`,
  `<close file="..."/>` and `<server port="..." file="..."/>`.
  Scheme and verb are case-insensitive (a `/` suffix on the verb is dropped), query keys are
  lowercased, values are percent-decoded, known attributes are emitted in canonical order with
  XML-escaped values, and unknown schemes/verbs or invalid/missing required attributes return
  `None`. Product licensing is not part of this Apache-2.0 build: `legacy-scheme://license...` and
  `legacy-license-scheme://...` URIs are treated as unknown and return `Unknown` / `None` / `Err`, and
  the Engine has no licensing state, `LicenseInfo` type or `license ...` commands
  (`license level` / `license set ...` are unknown commands with no reply, exactly like any
  other unrecognised command). The Engine's inspect replies still carry the documented
  protocol key `"license required": false`, which is a constant schema key and never a gate.
- **Task dispatch** — `opensight_engine::uri::dispatch_task(&mut engine, uri)` maps tasks onto
  existing Engine behaviour: `open` opens the document in the Engine (`Engine::open_document`;
  jump attributes are carried in the XML but the Engine has no seek state), `close` sends
  `close window`, and `server` sends `start server <port> <file>`. Invalid URIs (including
  licence URIs) return `Err`.
- **CLI** — `opensight uri <uri>` adds an `"xml"` field when the URI maps to a task;
  `opensight task <uri>` converts and dispatches on a fresh Engine and prints
  `{"xml": "...", "replies": ["<Engine JSON reply>", ...]}` (exit `3` for invalid tasks).
- **Binary WebSocket (SW-01)** — incoming binary frames (opcode `0x2`) are accepted and ignored
  (connection stays open, no reply). Outgoing video frame payloads use
  `ws::encode_video_frame(frame_number, image_bytes)` → `[0x01][BE32 frame_number][00 00 00][image bytes]`
  and `ws::write_binary_frame(stream, payload)` sends them as an unmasked binary frame.

## Loudness (ITU-R BS.1770-4)

`opensight_engine::loudness` implements BS.1770-4 programme loudness for PCM audio:

- **K-weighting** at 48 kHz: stage-1 high-shelf biquad + stage-2 RLB high-pass biquad with the
  BS.1770-4 48 kHz coefficient sets; final offset `-0.691`.
- **Blocks**: 400 ms momentary blocks with 75 % overlap (100 ms hop); 3 s short-term windows
  (100 ms hop, max reported); integrated loudness with absolute gate **-70 LUFS** and relative
  gate **-10 LU** below the absolute-gated mean.
- **Channel weights**: L = R = 1.0, mono = 1.0; 4/5-channel layouts weight surrounds 1.41;
  6-channel 5.1 is `L, R, C, LFE, Ls, Rs` (LFE 0, surrounds 1.41); other layouts 1.0.
- `analyze_pcm(interleaved: &[f32], channels, sample_rate) -> LoudnessReport` works on 48 kHz
  directly; other rates are linearly interpolated to 48 kHz first (`resampled: true`, noted in
  `notes`). Silence or buffers shorter than one 400 ms block yield `None` (JSON `null`) instead
  of `-inf`.
- `analyze_wav(bytes) -> Result<LoudnessReport, String>` decodes RIFF/WAVE PCM 8/16/24/32-bit
  and IEEE float 32/64-bit; other encodings return an error.
- **CLI** `opensight loudness <file.wav>` prints the `kind: "loudness"` JSON report (exit `2`
  unreadable, `3` invalid/unsupported WAV, `64` usage).
- **HTTP** `POST /api/loudness {"path": "..."}` returns the same report plus `path`
  (`400` bad body/path, `404` unreadable file, `422` unsupported WAV).

Data-source note: the the original product payload only exposes loudness *names* (`GatedLoudness70`,
`RelativeGateOffset`, `MaxLoudness400Ms`, `MaxLoudness3Sec`, `ShortTerm3sUngatedLoudness`,
`EbuR128Analyzer`, `%.2f LUFS`, …) and contains no threshold literal
(`local evidence notes` §3, gap G5). All numeric constants above therefore come
from the public ITU-R BS.1770-4 recommendation, not from the payload. Calibration check: a
stereo 1 kHz sine with peak amplitude 0.1 (-20 dBFS sine) reads ~ -20.0 LUFS; a mono copy reads
~ -23.0 LUFS.

## iTunes Store Package validator (SW-06)

`opensight_engine::itunes` is a clean-room validator for the documented iTunes Store Package
metadata and validation profiles (`local evidence notes` §2):

- **Profiles** — the nine documented profiles, tags 0..8: Music Video (NTSC/PAL/HD),
  Television (NTSC/PAL/HD), Film (NTSC/PAL/HD).
- **Package fields** — Asset Type (`Feature` / `Preview`), Provider Name, Preview Territory,
  Metadata Language, Primary Asset Locale, Primary Asset Name, `profile`, optional
  `package_name` (≥ 6 chars, `a-zA-Z0-9_`, documented error text kept verbatim including its
  "alphanumeric" wording quirk). Territories: `Worldwide (WW)` + 249 ISO 3166-1 alpha-2 entries
  (`Andorra (AD)` … `Zimbabwe (ZW)`); the evidence gives the count and first/last entries but not
  the full payload list, so the list is rebuilt from the public ISO set.
- **Rules** — `RULES` embeds all 69 documented validation strings (2 summary + 67 messages) with
  their `the original executable` offsets, evidence group and verbatim evidence text; four `…:`-abbreviated
  payload strings are expanded in `message` and flagged `expanded: true`. `validate_package`
  implements every rule as a concrete check: video/audio presence, 48 kHz minimum, max 8
  tracks / 8 channels, track-count options `{1,2,3,7,8}`, one/two/three/seven/eight-track
  speaker-arrangement rules, secondary/multiple-file skips, missing-channel aborts, SCC/ITT
  subtitles, trimmed chapters, and the profile video/container/audio rules (MPEG-2 PS, 640 /
  4:2:0 / BT.601 / PAR 1:1 / 23.976-24-29.97 fps for music video; 720 / 480-486 / crop-486 /
  DAR 4:3-16:9 / MOV-or-PS / PAL 576 + MOV/PS fps rules for SD TV/Film; 1920x1080 or 1280x720 /
  BT.709 / MOV / HD fps lists; LPCM vs MPEG-1 Layer II audio codec by family; Film HD
  `video codec must be %1$s` defaulting to `ProRes 422 HQ`, overridable with
  `required_video_codec`).
- **Derived vs documented** — the rule strings and profile labels are literal evidence; the
  **rule → profile binding is inferred** (evidence §6 item 7) and documented as a table in the
  module docs and `PROFILE_RULES`. The PAL SD width rule keeps the literal message "…must be
  740." while the constraint checks the standard PAL width 720 (payload inconsistency, noted in
  the module docs). Package-field error wording and severities are OpenSight's own.
  `MediaSummary` fields left `None` mean "not reported" and skip their rules.
- **Input JSON** — `{"package": {...}, "media": {...}?}` (or a flat package object with an
  optional embedded `"media"`). `media` carries `container`, `has_video`, `has_audio`,
  `video_codec`, `width`, `height`, `crop_top/bottom`, `display_aspect_ratio`,
  `pixel_aspect_ratio`, `chroma_subsampling`, `colorspace`, `frame_rate`, `scan_order`
  (`progressive`/`interlaced`), `audio` (tracks with `label`, `channels`, `sample_rate`,
  `bit_depth`, `codec`, `speaker_labels`, `in_primary_file`, `source_secondary`,
  `multiple_files`), `subtitles` (`[{format}]`), `chapters` (`[{title, start_frame,
  trimmed_off}]`).
- **CLI** `opensight itunes-validate <json-file>` prints the `kind: "itunes validation"` report
  (`ok`, `profile`, `violation count`, `summary` using "1 problem found." / "%1$d problems
  found.", `violations: [{id, severity, message}]`); exit `2` unreadable, `3` invalid JSON,
  `64` usage. **HTTP** `POST /api/itunes/validate` returns the same report (`400` bad JSON).

## Conflict detectors (SW-04)

`opensight_engine::analysis` adds the 20 documented container-vs-essence conflict identifiers
(`CONFLICTS`, evidence §4.3) with their inspector-inline flag (14 inline, 6 executable-only),
documented template/fragment and `the original executable` offset. `ConflictProvider` (registered in
`AnalysisEngine::v1()` as `"conflicts"`, between `container-sanity` and `missing-subtitle`)
emits findings whose `id` is the documented conflict ID where the native probes expose two
independent values:

- `VideoSizeConflict` — ISO-BMFF `tkhd` display size vs visual sample-entry size; AVI `avih`
  vs `BITMAPINFOHEADER` dimensions.
- `DurationConflict` / `FrameCountConflict` — AVI `avih`/`strh` values; ISO-BMFF `tkhd` vs
  `mdhd` duration and `stts` vs `stsz` sample counts.
- `TimeScaleConflict` — ISO-BMFF audio `mdhd` media timescale vs sample-entry sample rate.
- `FormatConflict` — AVI `strh.fccHandler` vs `strf.biCompression`; ISO-BMFF sample-entry fourcc
  vs codec configuration box family (`avcC`/`hvcC`/`vpcC`/`av1C`).
- `BitRateConflict` — AVI audio `strh` rate vs WAVEFORMATEX `nAvgBytesPerSec`; ISO-BMFF `btrt`
  average bitrate vs `stsz`-derived bitrate.
- `BitDepthConflict` — ISO-BMFF audio `samplesize` vs PCM codec fourcc, cross-track codec bit
  depth from `avcC` SPS / `hvcC` / `vpcC` / `av1C`; AVI PCM block align vs `wBitsPerSample`.
- `SubsamplingConflict` — cross-track chroma format from ISO-BMFF codec configuration boxes.
- `ColorSpaceConflict` — opaque ICC `prof`/`rICC` colour boxes and cross-track `colr` type
  mismatch; `ColorPrimariesConflict`, `ColorTransferCharacteristicsConflict`,
  `ColorMatrixCoefficientsConflict` — ISO-BMFF `colr` codes that are unspecified, reserved or
  unknown plus cross-track mismatches.
- `RangeConflict` — ISO-BMFF `colr` nclx full-range flag vs AVC SPS VUI `video_full_range_flag`
  and cross-track range mismatch.
- `AlphaChannelConflict` — 32-bit sample-entry depth / AVI 32-bit frames vs a non-alpha codec.
- `LanguageConflict` — ISO-BMFF `mdhd` 3-letter language vs `elng` extended tag.
- `FramerateConflict` — ISO-BMFF `stts`-derived frame rate vs SPS VUI timing; GXF track fps vs
  material fps. `FrameRateAndFieldOrderConflict` — AVI `avih` vs `strh` rate/scale.
- `FieldOrderConflict` — ISO-BMFF `fiel` field count vs AVC SPS `frame_mbs_only_flag`.
- `PixelAspectRatioConflict` — ISO-BMFF `pasp` vs PAR implied by `tkhd` and sample-entry sizes.
- `CleanApertureConflict` — ISO-BMFF `clap` aperture vs `tkhd` display dimensions.
- `missing-audio` (OpenSight's own id, not one of the 20): declared audio tracks vs probe audio
  count; `missing-subtitle` stays in its existing provider.

The payload has no tolerance or per-container rule table (evidence gap 18); thresholds here
are clean-room heuristics (frame rate within 1 %, duration within max(1 %, 20–50 ms), bitrate
within 5–10 %, PAR within 2 %, exact dimensions/frame count). `GET /api/conflicts/schema`
returns the 20 IDs with per-ID `implemented`, `implementation_status`
(`implemented` / `implemented_derived`), detector source/formats, plus gap notes. Remaining
gaps: WAV/Matroska/images/MPEG-PS/ASF/MXF/MPEG-TS have no independent container/essence
pair detectors yet, and the container-vs-essence direction is a labeling convention.

## Native container probes

- **MPEG-TS** (`mpegts.rs`) parses PAT/PMT, stream types and descriptors (ISO 639 language,
  registration), PES packet starts per PID, PCR samples from adaptation fields, and SCTE-35
  `splice_info_section` presence/event counts. `inspect` exposes `streams`, `pesCounts`,
  `pcrSamples`/`pcrPid`, `scte35`; ContainerSanity adds `ts-no-pcr` (PES without PCR),
  `ts-stream-language`, `ts-scte35` and unknown-stream-type warnings.
- **ISO-BMFF** (`mp4.rs`) additionally parses `mdhd`/`elng`/`stts`/`stsz`/`pasp`/`clap`/
  `btrt`/`fiel` and codec configuration (`avcC` SPS, `hvcC`, `vpcC`, `av1C`), exposed under
  `videoTracks`/`audioTracks` in `inspect_json`.
- **AVI** (`avi.rs`) additionally reads audio `strh` timing/sample-size fields, WAVEFORMATEX
  `nAvgBytesPerSec`/`nBlockAlign`, and the video `biBitCount`.

## Web GUI

    cargo run --bin opensight -- ui 8765 [file]

Serves the GUI on `http://127.0.0.1:8765` (loopback only; optional `file` is opened and
inspected at startup). `ui/index.html`, `ui/app.js` and `ui/style.css` are embedded with
`include_str!`; the page loads no external fonts, scripts or CDNs and makes no external requests.

### Layout (aligned with `local UI layout notes` §3–§7, own visuals and copy)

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

### Follow-up feature notes

- **New Test Signal** (`File ▸ New Test Signal…`): Video/Audio/Duration sections with inline
  validation; native frame renderer plus FFmpeg encode to MP4/MOV, MPEG-TS or native PCM WAV.
  Overlays include frame counter, moving rectangle, noise, random rectangles, picture
  properties, burned-in timecode text and a standards-compliant QR Code (byte mode, ECC
  L/M/Q/H selectable, versions 1–40, UTF-8 ECI 26 for non-ASCII payloads) carrying
  `OPENSIGHT <timecode> F<frame>` so every frame gets a distinct payload/matrix.
- **Async export jobs** (`POST /api/export/start`, `GET /api/export/jobs`,
  `GET /api/export/status?id=`, `POST /api/export/cancel`, `POST /api/export/clear`):
  Export Progress polls real server-side job status/progress; Cancel kills the FFmpeg child
  process(es) and removes the partial output; Reveal opens the file location; Clear drops
  finished jobs. Jobs support the CPU tone-map LUT pipeline (decoder and encoder children
  both killed on cancel), hardware-encode/decode attempts with CPU fallback, and report
  `stream_copy` / `hw_fallback_reason` / `tone_map`. The synchronous `POST /api/transcode`
  contract is unchanged.
- **Hardware preferences**: Display ▸ hardware decode/render toggles are sent on export
  requests as `hw_decode` (`-hwaccel auto|d3d11va|dxva2|vaapi|cuda|qsv`) and hardware encoder
  selection (`hwaccel`/`codec`/`prefer`), validated at runtime with CPU decode/encode fallback.
  Hardware VP9 is selected only for WebM/Matroska containers when a usable VP9 encoder
  exists (otherwise CPU `libvpx-vp9` with an explicit fallback reason); hardware AV1 is
  selected for WebM/Matroska when the codec override is `av1`; copy/stream-copy requests
  never inject an encoder. Decode scale and reduced-scale playback add `scale=1/N` to
  `/api/frame` URLs/requests and to `/api/media` playback URLs, which serves a cached
  bounded H.264/AAC preview proxy (audio-only inputs unchanged).
- **Session export overrides** (Inspector ▸ Edit ▸ Export Overrides): video codec, bitrate,
  bit depth, chroma subsampling, alpha, duration, frame rate, container, audio codec,
  audio bitrate and video scale are stored in `edits.export_overrides` via
  `POST /api/document/edit` and applied to export/transcode arguments (`/api/transcode`
  and `/api/export/start` also accept an `overrides` object). Unsupported combinations
  (e.g. H.264 with 10-bit/alpha, WebM with H.264/HEVC, copy with pixel overrides, audio
  bitrate with audio copy) return HTTP 422 with guidance toward libx265/HEVC, AV1, VP9
  WebM or removing the override. Probe values stay read-only; overrides are session-only
  and do not modify the source media file.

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
| `POST /api/transcode` `{"input","output","args":["..."],"tone_map"?:{...}}` | runs the optional FFmpeg bridge and returns `{"kind":"transcoded","input","output","args","size"}` (`404` missing input, `422` ffmpeg failure). With `tone_map` (`transfer` `sdr`/`pq`/`hlg`, optional `max_display_luminance`, `hlg_gamma`, `flag5`, `apply_matrix`) decoded frames are piped as rawvideo through the CPU half-float LUT and re-encoded, returning `toneMap` (`applied`, `path: "cpu-lut"`, `frames`, …) |
| `POST /api/itunes/build` `{"name","provider","locale","assets":[...],"chapters"?:[...],"timecode_format"?,...}` | builds an `.itmsp` folder with `metadata.xml` (assets, crop/accessibility attributes, chapters/timecode format, artwork MD5s, comment/locale/provider/vendor) and returns `ok`, `metadata_path`, `metadata_xml`, `assets`, `chapters`, `warnings` |
| `POST /api/properties/editability` `{"flags","populated","aux_c2"?,"name"?}` or `{"properties":[...]}` | DProperty editability report per property (`isCorrectType`, `isReadOnly` = bit 0 of flags, `populated`, `editable`, `state`, `afterClear`) |
| `POST /api/loudness` `{"path":"..."}` | ITU-R BS.1770-4 report (`kind: "loudness"`, `integrated_lufs`, `momentary_max_lufs`, `short_term_max_lufs`, `ungated_lufs`, `relative_gate_lufs`, block counts, `gating`, `notes`, `path`; `404` unreadable, `422` unsupported WAV) |
| `POST /api/itunes/validate` `{"package":{...},"media":{...}?}` | iTunes Store Package validation report (`kind: "itunes validation"`, `ok`, `profile`, `violation count`, `summary`, `violations`; validation failures are still HTTP `200`, malformed bodies `400`) |
| `GET /api/conflicts/schema` | the 20 documented conflict IDs with `inline`, `template`, `template_status`, `evidence_offset`, plus `implemented_checks` and gap `notes` |

Request bodies are capped at 64 KiB (`413`); path/JSON/validation failures return
`{"error":"..."}` JSON with `400`/`404`/`416`/`422`. Exit codes for `opensight ui`: `64` bad
port/usage, `2` unreadable warm-up file, `3` malformed media, `6` port already bound.

### Known gaps

- Playback uses the browser's built-in media decoders through `/api/media`; containers the
  browser cannot decode fall back to an FFmpeg `/api/frame` preview. Reverse playback, slow
  forward/backward and chapter/flag navigation remain Engine protocol commands without a local
  frame-stepping implementation.
- Inspector tables stay honest: MP4 `colr` colour metadata, MP4 audio sample-entry channels/rate
  and subtitle codecs, MP4 `videoTracks` details (codec config bit depth/chroma/range, `pasp`,
  `clap`, `btrt`, `fiel`, `mdhd`/`elng` language, `stts` fps), AVI video fourcc + audio
  channels/rate/bits, and deep MPEG-TS stream/descriptor/PCR/PES/SCTE-35 fields are real probe
  values (shown as `—` only when the box/chunk is absent). Still not reported by the native
  probes: HDR mastering display / MaxCLL, chapters, timecode tracks, per-frame flags, Matroska
  colour/channel details. Frame rate is exact when the probe reports it (AVI/MP4); otherwise
  stepping assumes 25 fps and the UI says so.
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
    cargo run --bin opensight -- uri "legacy-scheme://open?file=clip.mp4"      # action JSON + task xml
    cargo run --bin opensight -- task "legacy-scheme://server?port=8765&file=clip.mp4" # XML task + Engine replies
    cargo run --bin opensight -- loudness <file.wav>            # BS.1770-4 loudness JSON
    cargo run --bin opensight -- itunes-validate package.json   # iTunes package validation JSON
    cargo run --bin opensight -- itunes-build spec.json [out_dir] # build .itmsp folder + metadata.xml

## Hardware acceleration

- `GET /api/hwaccel[?probe=1]` reports listed hardware encoders (Intel QSV, AMD AMF, NVIDIA
  NVENC, Microsoft MF, VAAPI) with active-probe usability, per-codec `choices` (CPU encoder plus
  usable hardware encoders with `device_selectable`), `selected`, and a live `capacity` object
  (active jobs/threads per encoder, policy limits, CPU load, memory headroom, optional NVIDIA GPU
  utilization when `nvidia-smi` is available).
- `POST /api/transcode` accepts optional `codec` (`h264`/`hevc`/`av1`), `prefer` (vendor or
  comma-separated/array preference order such as `nvidia,amd,intel,cpu`), `force_gpu`, explicit
  `encoder` (e.g. `h264_amf`, `h264_nvenc`, `libx264`), `device`/`gpu` (NVENC GPU index passed as
  `-gpu N`), `hwaccel` (`auto`/`force`/`cpu`/vendor), `threads`, `filter_threads`, `bitrate` and
  `low_priority`. `force_gpu: true` fails with HTTP 422 when no usable hardware encoder matches,
  instead of silently using the CPU; otherwise runtime hardware failures fall back to the CPU
  encoder. CPU/vendor choices are always explicit in the report.
- Capacity check: before a job starts, the request is admitted only when CPU load is within
  `max_cpu_percent` (default 70%), free memory is above the reserve (default 512 MB), optional GPU
  utilization is within `max_gpu_percent` (default 85%), total jobs are below `max_jobs` (default
  `clamp(logical_cpus/4, 1, 4)`), per-hardware-encoder sessions are below the limit (default 2),
  and the requested threads fit the CPU thread budget. Requests wait up to
  `OC_HWACCEL_QUEUE_WAIT_MS` (default 30000 ms) and then fail with HTTP 429 and a `capacity:` error;
  excessive thread requests are rejected immediately. Environment overrides:
  `OC_HWACCEL_MAX_JOBS`, `OC_HWACCEL_MAX_ENCODER_JOBS`, `OC_HWACCEL_MAX_CPU_PERCENT`,
  `OC_HWACCEL_MAX_GPU_PERCENT`, `OC_HWACCEL_MIN_FREE_MEMORY_MB`, `OC_HWACCEL_QUEUE_WAIT_MS`,
  `OC_ENCODE_THREADS`, `OC_FILTER_THREADS`. ffmpeg runs at Windows below-normal priority.
  `filter_threads` caps both `-filter_threads` and `-filter_complex_threads`; explicit `encoder` is
  strict (wrong codec family/unusable encoder errors instead of falling back); `device` accepts a
  numeric NVENC GPU index or `any`. On Windows the active job/thread table is shared across all
  product processes via a named mapping + mutex (`capacity.scope = "system-shared"`, dead-PID entries
  cleaned); other platforms use `process-local`.
- The CPU LUT `tone_map` transcode path remains a CPU frame pipeline; the non-tone-map transcode
  path uses the hardware policy above.

## License

OpenSight is licensed under the Apache License, Version 2.0 — see [`LICENSE`](LICENSE).
The clean-room specification documents under `docs/cleanroom/` are reference material and are
not part of the product licensing code (which was removed from this OSS build).
