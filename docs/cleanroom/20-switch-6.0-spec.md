# 20 — Switch 6.0 clean-room reimplementation specification

Status: draft 1. Derived from `Switch-6.0.msi` (admin-extracted tree, all MSI tables) and static
inspection of `Switch.exe` strings/resources. Confidence tags: **[O]** observed, **[D]** from
shipped XML UI descriptors / resource text, **[I]** inferred, **[U]** unknown.
Requirement IDs `SW-*` map to `90-conformance-test-plan.md`.

---

## 1. Product identity and scope

- Name: **Switch 6.0** (media player, inspector and converter for professional video/audio).
  ProductVersion `6.0.0.3930`; `Switch.exe` x64, FileVersion `6.0.0.3930`, FileDescription
  `Switch 6.0`, 15,143,424 B **[O]**.
- Scope: Windows x64 WPF desktop application (XML-driven GUI definitions, `*.xaml` assets,
  `GriControls.dll`, `Dib.dll` Telestream media framework) providing:
  1. **Player**: frame-accurate playback, scrubbing, slow/fast/step/skip transport, chapters,
     flags, trim in/out, timeline, timecode displays, loop modes, external SDI/HDMI preview,
     still/image export of current frame, alternate-media compare (full/split/difference),
     scopes (luma/vector/component parade), audio meters (momentary/short-term/integrated
     loudness; 4 s or infinite peak hold), subtitles/captions display (CEA-608/708, teletext,
     subtitle tracks) and V-chip/XDS data.
  2. **Inspector**: deep container/video/audio/subtitle/time/flags metadata views, edit mode
     for supported fields (`Allow Editing`), metadata export (XML/HTML views, copy URL),
     `Inspector Info…` export.
  3. **Converter/exporter**: `Export → Movie…`, iTunes Store package, current frame image,
     flags, inspector info; trim, audio track add/remove/join/split, timecode remap, chapter
     and metadata editing, container/video/audio options, progress window.
  4. **Test-signal generator** (`New Test Signal…`) producing synthetic media for testing
     (video/audio parameters in §8).
  5. **Switch Engine**: a per-document **WebSocket JSON control API** that lets external programs
     open a file, control transport, inspect metadata, receive audio meters/frames, etc. (§9).
  6. **Licence/trial UX**: demo mode with watermarks and a 30-second export limit (§11).
- Out of scope: licence cryptography, Apple/iTunes store validation service internals, update
  server operation. Localisation: `localization\{de,en,es,fr,ja,zh}.xml` with an `<s k="…"
  v="…"/>` string table (`en.xml` = 1,192 entries) **[O]**; a reimplementation may ship its own
  languages but MUST keep resource externalisation (UI strings loaded from a file).

## 2. Packaging, requirements, integration (`SW-PKG`)

### 2.1 MSI identity **[O]**
| Property | Value |
|---|---|
| ProductName / ProductVersion | `Switch 6.0` / `6.0.0.3930` |
| Manufacturer | `Telestream` |
| ProductCode | `{91AC542F-6367-447B-A5AD-D1711E7090F1}` |
| UpgradeCode | `{F7CB88DC-A94E-4AF3-8CD0-8781FD06678F}` |
| ProductLanguage | `1033` |
| Features | `DefaultFeature`, `VCRedist` |
| UI | `WixUI_Mode=InstallDir`, `WIXUI_INSTALLDIR=INSTALLDIR`, ARPNOMODIFY=1, ARPPRODUCTICON=`APP.ICO` |
| INSTALLDIR | `[ProgramFiles64Folder]Telestream\Switch 6.0` (Folders: `xml`, `images`, `localization`, `audio` beneath) |
| Shortcuts | Start Menu folder `Switch` → `Switch.exe`; Desktop → `Switch.exe` (`shortcut.StartMenu.Switch.exe`, `shortcut.Desktop.Switch.exe`) |

- Launch conditions **[O]**: not a downgrade (same UpgradeCode, VersionMax `6.0.0.3930` →
  `WIX_DOWNGRADE_DETECTED`; Upgrade row with empty min → `WIX_UPGRADE_DETECTED`);
  Windows 7 SP1 (`VersionNT=601, ServicePackLevel=1`) or `VersionNT>=602`;
  `.NET Framework 4.0` full (`NETFRAMEWORK40FULL`);
  **64-bit OS** (`VersionNT64`); Windows Media Foundation (`Installed OR MFPLATEXISTS`).
  Message strings are in the `LaunchCondition` table.
- VC90 CRT x64 SxS payloads embedded via WiX merge modules (`ModuleComponents`,
  `MsiAssembly`), `VCRedist` feature.
- SW-PKG-01: New installer MUST produce equivalent behaviour: per-machine install to the
  Telestream folder default, start-menu + desktop shortcut, upgrade/downgrade blocking, 64-bit
  and MF prerequisites, .NET-4-equivalent runtime bootstrapping (the runtime choice is the
  implementer's; WPF is not mandatory).

### 2.2 Shell / protocol registration (`SW-REG`)
All **[O]** (MSI `Registry` table; 306 rows). `evidence/switch-file-associations.tsv` lists all 64
extension→ProgID entries.

- ProgID `Telestream.Switch.6` (friendly `Switch 6.0`, `FriendlyTypeName=@…\Switch.exe,-100`);
  `shell\open\command` = `"…\Switch.exe" "%1"`; `shell\edit\command` same. Open and Edit verbs
  are registered for every file type via `OpenWithProgids` under `SOFTWARE\Classes\.<ext>`.
- URL protocols `switch` and `switch-license` (`URL Protocol`, `URL:Switch Protocol`,
  `URL:Switch-License Protocol`, DefaultIcon = Switch.exe, command `"…\Switch.exe" "%1"`;
  extra value `-`). Engine/url examples observed in strings: `switch://open?file=<path>`;
  `switch-license://…` (used for licence import/activation links).
- Per-program key `Software\[Manufacturer]\[ProductName]` (HKLM → `Telestream\Switch 6.0`):
  `StartMenuShortcutInstalled=#1`, `DesktopMenuShortcutInstalled=#1` markers.
- WER `LocalDumps\Switch.exe` key present.
- File types mirrored in `xml\filetypes.xml` (44 `FileType` elements, 64 `Extension` names,
  actions Open/Edit) — see §3.

### 2.3 Installed tree (summary)
205 files, 432,574,162 bytes **(includes one copy of the MSI at the extraction root; the real
app dir holds the rest)** **[O]**.
- `Switch.exe` (15.1 MB), 71 DLLs, WPF resource `images\*.png` (59 PNG + 38 `.xaml` drawings),
  `xml\*.xml` (24 GUI/definition files, §12), `localization\*.xml` (6 languages incl. `en.xml`),
  `audio\DemoExternalPreview.wav` (external preview test tone).
- Notable DLLs (role inferred from name): `Dib.dll` (174 MB Telestream media core),
  `Halide.dll` (115 MB, image pipelines), `cmpto_j2k_dec.dll` (Comprimato JPEG 2000 decode),
  `SvtAv1Enc.dll` (AV1 encode), `libx264-165.dll` (H.264 encode), `mc_dec_avc/hevc/mp2v/mp4v/
  dv100/aac/mpa`, `mc_enc_aac/mp2v/mpa`, `mc_config_mp2v`, `mp4decoder_dll.dll`,
  `ProResApi.dll`, `ProResRAW_OpenCL_DLL64.dll`, `BlackmagicRawAPI.dll` (BRAW decode),
  `CFHDDecoder.dll` (CineForm), `SonyRawDev.dll`, `DecoderCUDA.dll`, `DecoderOpenCL.dll`,
  `libajantv2dll.dll` (AJA), `libgvcodec.dll`, `csehq2/csehqa/cseuvec` (MainConcept JPEG2000 /
  AAC / HEVC?), `ddp_dec.dll` (Dolby Digital Plus decode), `libFLAC_dynamic.dll`,
  `wmav_decode/wma_decode/wma_encode/wmva_decode/wmv_decode/wmv_encode.dll` (WM family),
  `OpenCL.dll`, `libmmd.dll`, `libomp.dll`, `InstructionSetServicesAVX/AVX2.dll`,
  `iconv.dll`, `zlib1.dll`, `concrt140`/`msvcp140*`/`vcruntime140*` VC runtime, `libajantv2dll`.
- File-type coverage correlates with the `filetypes.xml` list below.

## 3. Supported file types (`SW-FMT`)

`xml\filetypes.xml` root `<root><FileAssociations><FileType Key Name><Extension Name/><Action
Name="Open|Edit"/>` (two entries use `<Verb Name>`). Full list **[O]**:

| Key → Name | Extensions |
|---|---|
| 3GP — 3GPP File | 3gp |
| 890 — 890 File | 890 |
| AAC — AAC Audio (ADTS) | aac |
| Abekas — Abekas Clip File Format | clip |
| AC3 — Dolby Digital | ac3, ec3 |
| AIF — Audio Interchange File Format | aiff, aif (mime audio/aiff) |
| ASF — Advanced Systems Format | asf |
| AVC — AVC | avc, h264 |
| AVI — Audio Video Interleaved | avi |
| CAP — Lambda CAP | cap |
| DV — Digital Interface Format (DV) | dv, dif |
| DVL — Seachange (DVL) | dvl |
| FLAC — Free Lossless Audio Codec | flac |
| FLAGS — Flags | flags |
| FLV — Flash Video | flv, f4v |
| GXF — General Exchange Format | gxf |
| LXF — Leitch Exchange Format | lxf |
| MCC — MacCaption | mcc |
| MOV — QuickTime Movie | mov |
| MP1 / MP2 / MP3 — MPEG Audio Layers | mp1,m1a / mp2,m2a / mp3 |
| HEVC — HEVC | h265, hevc |
| MKV — Matroska | mkv, mka |
| MP1S — MPEG-1 System Stream | mpg |
| M1V / M2V — MPEG-1/2 Video | m1v / m2v |
| MP2P — MPEG-2 Program Stream | m2p, ps, mpeg |
| MP2T — MPEG-2 Transport Stream | ts, m2ts, mts |
| MP4 — MPEG-4 File Format | mp4, m4v, m4a |
| MXF — Material Exchange Format | mxf |
| PAC — PAC | pac |
| SCC — Scenarist Closed Captions | scc |
| STL — EBU Subtitle Data Exchange | stl |
| TIFO — Telestream Intermediate Format | tifo |
| TTML — Timed Text Markup Language | ttml, itt, xml, dfxp |
| VOB — VOB File (DVD Video) | vob |
| VTT — Web Video Text Track | vtt |
| WAV — Windows Audio Format | wav |
| WEBM — WebM | webm |
| WMA — Windows Media Audio | wma |
| WMV — Windows Media Video | wmv, wmp, wm |
| Y4M — YUV4MPEG / YUV — Raw YUV | y4m / yuv |

- SW-FMT-01: Decode at least the containers/essence combinations implied by the list: 3GP/MP4/
  MOV (H.264, HEVC, MPEG-4 Visual, ProRes, DNx, MJPEG, AV1? — decode list per DLL inventory),
  AVI, ASF/WMV/WMA, FLV, MKV/WebM, MPEG-1/2 PS/TS/ES, MXF (OP-1a/OP-Atom; MPEG-2, AVC, DV,
  JPEG2000 via `cmpto_j2k_dec`, ProRes, raw), GXF, LXF, DV/DIF, VOB, WAV/AIFF/FLAC/AAC/MP3/AC3/
  EC3/DDP audio, raw YUV/Y4M, plus caption/subtitle sidecars (SCC, MCC, STL, TTML family, VTT,
  CAP, PAC, `flags`) and `.tifo` intermediate files. ProRes RAW, Blackmagic RAW, Sony RAW and
  CineForm CFHD are decode targets evidenced by `ProResRAW_OpenCL_DLL64`, `BlackmagicRawAPI`,
  `SonyRawDev`, `CFHDDecoder`.
- SW-FMT-02: `.xml` is claimed by TTML `FileType` (with ttml/itt/dfxp); opening an `.xml` that
  is not TTML must fail gracefully with a clear error.
- SW-FMT-03: `Open Secondary Audio File…`, `Open Secondary Subtitle File…`, `Open Flags File…`,
  `Compare Alternate Media…` add companion media/subtitle/flags/alternate files to the current
  document (see menu evidence).

## 4. Modes and main-window command surface (`SW-UI`)

`xml\menubar.xml`: 250 `<MenuItem>` nodes (several dynamic `*_menu` commands filled at runtime:
`cmd_dak_open_recent_menu`, `cmd_chapters_menu`, `cmd_flags_menu`, `cmd_timecode_source_menu`,
`cmd_subtitle_menu`, `cmd_subtitle_channel_menu`, `cmd_extmon_menu`, `cmd_alt_media_menu`,
`cmd_alt_media_mode_menu`, `cmd_mute_file_menu`, `cmd_mute_track_menu`,
`cmd_mute_channel_menu`, `cmd_solo_file_menu`, `cmd_solo_track_menu`,
`cmd_solo_channel_menu`) and 74 `<Bind>` entries in `KeyBindings Name="MainBindings"` with
`Keys-Win` / `Keys-Mac` chords. Full machine-readable map: `evidence/switch-menu-commands.tsv`
(172 commands). Normative highlights:

- **File**: New Test Signal… (Ctrl+N); Open File… (Ctrl+O); Open Secondary Audio File…
  (Ctrl+Alt+O); Open Secondary Subtitle File… (Ctrl+Shift+O); Open Flags File… (Alt+Shift+O);
  Compare Alternate Media… (Ctrl+Alt+Shift+C); Open Recent; Close Window (Ctrl+W);
  Preferences (Ctrl+,); Exit (Ctrl+Q).
- **Edit**: Undo (Ctrl+Z), Redo (Ctrl+Y), Cut/Copy/Paste/Select All; Copy Current Timecode
  (Ctrl+Shift+T); Copy Link to Current Frame (Ctrl+Alt+C) — produces a link to the frame for
  sharing (`cmd_copy_link_to_video_frame`); Set Mark In/Out; Add Flag; Set Flag Out.
- **Inspect**: Container (Alt+1), Video (Alt+2), Audio (Alt+3), Subtitles (Alt+4), Time (Alt+5),
  Flags (Alt+6), Allow Editing (Alt+7) → tab selection inside the inspector window.
- **Control** (transport): Play (Space / Alt+Space), Play All, Play Forward, Stop, Play Backward,
  Slow Motion Forward/Backward, Step Forward/Backward (1 frame), Skip ±1 s, Skip ±10 s,
  Next/Previous Chapter, Chapters menu, Jump to Mark In/Out, Next/Prev Flag, Flags menu,
  Jump to Start/End, Jump to… (Ctrl+Y, time-entry dialog), Loop {Entire Duration, Trimmed
  Segment}, Loop trim.
- **Audio**: volume up/down, Mute, Mute Inactive Windows, Mute/Solo by File/Track/Channel,
  Loudness Type {Gated (BS.1770-3), Ungated (BS.1770-1)}, Peak Hold {Infinite, 4 s},
  Destination {Internal Speakers, External Device, Client Application (hidden)}, Prefer External
  Device.
- **View**: full screen (Alt+Enter), sizing Half/Actual/Double/Fit/Inc/Dec; Exposure
  inc/dec/reset (Alt+ + / - / 0, HDR preview tone mapping); Playback Statistics; Frame Metadata;
  Timeline; Time Display {Time, Frame Count, Timecode} + Cycle Next + Timecode Source menu;
  Safe Areas {All, None, Action, Title, Caption}; Alternate Aspect Ratio AFD presets for 16:9
  frames (tags 3,9,13,10,14,15) and 4:3 frames (tags 3,2,14,15,10,13) with AFD descriptions;
  Safe-area colors {Light, Dark}; Subtitles/Closed Captions toggle; Subtitle Source and Channel
  menus; V-Chip & XDS toggle (Ctrl+Shift+X); Enable External Preview (Ctrl+R), External Preview
  Device menu, External Preview Dynamic Range {Automatic, SDR, HDR}, Output VANC Data;
  Alternate Media toggle + file list (cycle next/prev) + display {Full View, Split View,
  Difference View} + cycle; Video Scope {Luma, Vector, Component Parade, cycle, actual size};
  Interlacing {Weave Fields, Blend Fields, Split Fields, Field 1, Field 2, cycle};
  Gutters (show out-of-frame picture area); Pixel Aspect Ratio toggle; Alpha Channel toggle;
  Dynamic Range {SDR, HDR, Use Dynamic Range of File}.
- **Export**: Movie… (Ctrl+E), iTunes Store Package… (Ctrl+Alt+E), Current Video Frame… (Alt+E),
  Flags… (Alt+Shift+E), Inspector Info… (Ctrl+Shift+E).
- **Window**: Show Inspector (Ctrl+I), Show Video Scopes (Ctrl+K), Show Audio Meters (Ctrl+U),
  Show Timecode (Ctrl+Alt+T), Show Analysis (Ctrl+Alt+A), Show Progress Window, Show Welcome
  Screen. **Help**: Switch Help, Switch User Guide, Buy…, Report A Problem File…, Gather Support
  Information…, Contact Support…, View Switch Website, Acknowledgements, About.
- SW-UI-01: Every command above exists with the same Windows chord; commands needing a document
  disable when no document is open; dynamic menus are populated for the current document.
- SW-UI-02: Keyboard management is data-driven (`<Bind Command Keys-Win Keys-Mac>`), enabling
  user override; shortcuts use WPF key names (`Control+OemComma`, `Alt+Space`, `OemPeriod`…).

## 5. Window inventory (`SW-WIN`)

From `xml\*.xml` definitions **[O]** (all are XML UI descriptors; layout coordinates are not
normative, elements and bound semantics are):

| XML | Window / role |
|---|---|
| `about.xml` | About window: logo 64×64, product name, `{/AboutBoxVersion}` (bound to runtime version), copyright Telestream 2014–2026. |
| `activation.xml`, `watermarkupsell.xml`, `itunesvalidation.xml`, `itunespackages.xml`, `mailinglist.xml`, `supportdocuments.xml` | Licence activation (serial entry), upsell, iTunes package/validation dialogs, mailing list, support document bundle, "gather support documents" progress. |
| `splash.xml` | Welcome/splash with recent files TableView, buttons (`SplashButton`), checkboxes. |
| `player.xml` | Main player surface: transport buttons, StatDisplay ×4 (playback stats), time displays, JumpTimeCodePicker/JumpTabButton, FrameDotView, menus for loop, popup controls. |
| `inspector.xml` | Inspector (99 KB; 44 `InspectorRow`, 36 `SectionSeparator`, 20 `Menu`, 38 `Popup`, 155 `MenuItem`, 101 `StaticText`, 84 `Label`) — see §6. |
| `signal.xml` | **New Test Signal** generator dialog (258 menu items — codec/format matrices). |
| `analysis.xml` | **Show Analysis** window: TableView of detected analysis entries. |
| `exportdetails.xml` | Export confirmation ("Export with the following parameters?"): rows Container/Video/Audio/Timecode/Restrictions each with details and an Edit button (Restrictions row button is `Purchase_Button` → Buy), description/summary, Cancel/Export. |
| `exportprogress.xml` | Export queue/progress window: TableView of exports, progress bar, buttons (clear finished etc.; "There are files still being exported. If you quit, they will be cancelled." prompt). |
| `preferences.xml` | Preferences (see §7). |
| `addmetadata.xml` | Add-metadata key/value dialog (TableView). |
| `teletextpage.xml` | Teletext page number picker (TextField + Go). |
| `timecode.xml`, `scopes.xml`, `meters.xml` | Timecode window; video scopes window; audio meters window (`AnimView`s — rendered animation surfaces). |
| `fonts.xml`, `images.xml` | Image-set/font definitions for XAML controls (63 ImageSet). |

## 6. Inspector data model (`SW-INSPECT`)

`xml\inspector.xml` defines tabs and rows bound to runtime properties. Observed labels and
binding paths (full set in the XML; representative list) **[O]**:

- **File (container)**: `Name:/Directory:/Size:/Type:/Duration:/Created:/Modified:` bound to
  `Presentation.Asset.Filename`, `.Filesize`, `.ContainerFormatName`, `Presentation.DurationSeconds`,
  `.CreationDate`, `.ModificationDate`. Container format names listed: QuickTime Movie (MOV),
  MPEG-4 (MP4), MPEG-2 Transport Stream (TS), MPEG-2 Program Stream (MPG), Material Exchange
  Format OP-1a (MXF), Material Exchange Format OP-Atom (MXF), Telestream Intermediate Format
  (TIFO), Windows Media (WMV). `Secondary Audio` and `Secondary Subtitles` sections list
  companion files (`Filename`, `ContainerFormatName`, `DurationSeconds`, `Filesize`).
- **Metadata table**: `KeyDescription` / `Value` pairs from container and track metadata; header
  controls: "Open URL", "Show HTML Metadata Content", "Show XML Metadata Content" (export/inspect
  metadata as HTML/XML; `net.telestream.switch.metadata.xml|html`); copy URL.
- **Video**: Video is presented in one of four modes: **Video Pass-Through**, **Video Transcode**,
  **Omit Video**, **No Video** (inspect: display-only; edit: mode selector). Fields: Format,
  Quality/Standard (codec panels: `X264Compressor_Panel`, `ProResCompressor_Panel`,
  `MC262Compressor_Panel`, `WMVCompressor_Panel`, `AV1Compressor_Panel`), x264 Settings
  (`CompressorCommandLine`, free text of x264 options), Encoding Speed, Bit Rate, Bit Depth,
  Chroma Subsampling, Color Space, Color Primaries, Matrix Coefficients, Transfer
  Characteristics, Range {Studio, Full}, Exposure Index (camera RAW), Dynamic Range description,
  Mastering Display (Primaries name, Red/Green/Blue primary, White Point, Luminance),
  Max Light Levels (Content `MaxContentLightLevel`, Picture `MaxPictureLightLevel`),
  Alpha Channel, Language, Duration, Rate / Original Rate / Conversion {None, Deinterlace},
  Encoded Size, Clean Aperture, Aspect Ratio (pixel), Display Size; `Revert` restores original
  video settings (confirmation dialog).
  - Color-space names: sRGB, dXYZ, ITU-R BT.601 PAL, ITU-R BT.601 NTSC, BT.709, BT.2020, BT.2100,
    S-Gamut3, S-Gamut3.Cine, DCI-P3 D65, DCI-P3 Theater, Unknown.
  - Transfer characteristics names: BT.470-6 System B,G; BT.601-6; Linear; Logarithmic (100:1);
    Logarithmic (100*Sqrt(10):1); IEC 61966-2-4; BT.1361; IEC 61966-2-1; BT.2020 (10/12 bit);
    SMPTE ST2084; etc.
- **Audio**: track table with per-track channel layout, format, sample rate, bit depth, language,
  duration, loudness statistics (from localization keys: `integrated_loudness_gating`,
  `level_gated_loudness`, `loudness_range`, `loudness_value`, `max_momentary_loudness`,
  `max_short_term_loudness`, `momentary_loudness`, `momentary_loudness_peak`,
  `short_term_loudness`, `short_term_loudness_peak`, `speech_gated_loudness`, `ungated_loudness`),
  and DASH/HLS/timed-text metadata fields (caption service descriptor/number, segmentation
  descriptors, CEA-608/708, `mdpm_*`, MXF AS-03/AS-10/AS-11/AS-12 field names, `shim`, etc. — the
  1,192 localisation keys enumerate the published inspection vocabulary and SHOULD be used as
  the field-name reference; they are not to be copied as a language file).
- **Subtitles**: subtitle/caption track list with type (CEA-608 CC, CEA-708 service, teletext
  page, sidecar formats), language, timecodes, editable text cells where supported.
- **Time**: timecode tracks, start timecode, drop/non-drop, frame rate, timecode source list
  (add/remove/clear/revert commands: `cmd_add_timecode_source`, `cmd_remove_timecode_source`,
  `cmd_timecode_clear_all`, `cmd_timecode_revert`), symbol/format pickers.
- **Flags**: user flags (marker) list, flag in/out, levels/colors (cycle flag level), go-to
  flag start/end; flags export/import via `.flags`.
- **Edit mode**: `Allow Editing` toggles editability of rows; read-only fields show text,
  editable show popups/text fields/checkboxes. Edits mark the document dirty; "Revert" per tab;
  some pages are gated on licence (`{/License.HasProLevel}` binding observed; strings "Your
  license does not allow editing.", "Your license does not allow exports.", "Editing Disabled").
- SW-INSPECT-01: Implement the six inspector tabs with the field vocabulary above, correct
  read/write behaviour for editable fields supported by the format, revert semantics, and the
  XML/HTML metadata export views. Exact per-format editable field subsets are **[U]** (file maps
  — the UI XML only names the fields).

## 7. Preferences (`SW-PREF`)

Tabs (from `preferences.xml`): **General**, **Update**, **License** (two variants: direct
license vs store/AppStore variant), **Display**, **Audio**. Observed controls/keys:

| Tab | Control / binding | Semantics (tooltip/text) |
|---|---|---|
| General | Popup `{/Preferences.DefaultExportDirectory}` Tags `src ` (Same as source), `last` (Last used) | Default export directory. |
| General | Checkbox `/{Preferences.WatchForGrowingFiles}` "Watch for growing files" | Play files while being created: poll for more data at EOF up to 30 s; no new data for 30 s ⇒ file complete. |
| Update | Popup `{/Preferences.CheckForUpdateFrequence}` Tags `D`,`W`,`M`,`N`; buttons "Check Now" (`cmd_prefs_check_now`); labels Current Version `{/Version}`, Last Checked `{LastUpdateTimeString}` | Update checking frequency + manual check. Update feed URL observed: `https://www.telestream.net/updater/switch/update-win.xml` (replacement updater endpoint is implementer's choice). |
| License | status text; Serial Number `{/License.SerialNumber}`; buttons Renew Support, Manage Account, Buy, Change, Deactivate (+ store variant: Status `{/License.Status}`, Purchase, Restore, Order History `cmd_show_order_history`) | licence state and support-plan management (§11). |
| Display | Checkbox enable NVIDIA hardware decoding; Checkbox enable hardware rendering; Checkbox `Exhaustive Caption Search`; Checkbox `VideoPreviewScalingMode` faster/lower-quality scaling; Checkbox `DecodeAtReducedScaleIfPossible` with 1/4, 1/16, 1/64 scale menu items; Checkbox `ApplyLogTransferFunction` (camera log → transfer function); Checkbox `DisableInternalPreviewCheckbox` (desktop display off when external preview on); Popup "Preferred External Playout Division Mode": Square division (quadrant) / Two-sample interleave (2SI) | performance/display options. |
| Audio | Checkbox `LockExternalAudioToFullVolume`; Dynamic Range Compression mode menu {Custom, analog dialog normalization; Custom, digital dialog normalization; Line out; RF}; Cut/Boost displays `{/Preferences.DynamicRangeCompressionCut|Boost}` | audio output prefs. |

- SW-PREF-01: Persist these preferences keyed by the binding names above; defaults where not
  shown are free. SW-PREF-02: growing-file behaviour and caption-search/secondary options follow
  the tooltip semantics verbatim.
- SW-PREF-03: Where preferences are stored (registry vs `%APPDATA%` file) is **[U]** (SW-Q-02).

## 8. New Test Signal generator (`SW-SIGNAL`)

`xml\signal.xml` defines a synthetic clip generator dialog; generated media is then treated as a
normal document. Observed parameter model **[O]** (labels/choices):
- **Video**: Width/Height pixels (min 2 px; even constraints: YUV 4:2:2 requires even width;
  4:2:0 even width and height; interlaced requires even height); Frame Rate {23.976 (NTSC
  Cinema), 24, 25 (PAL), 29.97 (NTSC), 30, 48, 50, 59.94, 60 fps}; Pixel Format {YUV 4:2:2 8-bit
  I422, YUV 4:2:0 8-bit I420, YUV 4:2:2 10-bit I2AL, YUV 4:2:2 16-bit I2GL, RGBA 8-bit RGBA,
  RGB 16-bit L48R, RGBA 16-bit R64L}; Field Order {Interlaced Upper First, Interlaced Lower First,
  Progressive}; Pixel Aspect Ratio {Square 1:1, NTSC 4:3 10:11, PAL 4:3 12:11, NTSC 16:9 40:33,
  PAL 16:9 16:11}; Color Space {BT.709, BT.2020, BT.2100, sRGB}; Video Range {Studio
  (16–235 / 64–940), Full}; Transfer Characteristics {BT.709, PQ, HLG, Linear …} (tooltip text
  describes HDR use); conflict validation messages (`ConflictMessage`) block invalid combinations.
  Audio section and container/timecode options exist in the same dialog (258 menu items total);
  enumerate them from the XML when implementing.
- SW-SIGNAL-01: Selection widgets are mutually validating; conflicting combinations are flagged
  inline before generation; generated output encodes as a container/image sequence matching the
  chosen pixel format.

## 9. Switch Engine — WebSocket JSON API (`SW-ENGINE`)

Derived from `Switch.exe` string tables **[O]**; the full grammar is **[U]** (SW-Q-01).

- SW-ENGINE-01: Each document can host a **WebSocket server** (per-document, refused if one is
  already running "because a server is already running on this document"). Fixed ports
  restricted: "is in the standard port range (0?1023) and cannot be used" —
  **model: port must be ≥1024**; "is already in use by a Switch Engine server." The server
  accepts text and binary messages; handler names in binary tokens: `HandleServerTextMessage`,
  `StartServer`, `StartSendingAudio*`, `StopSendingAudio*`, `StartSendingAudioMeters`,
  `StopSendingAudioMeters`, binary frame sender for video.
- SW-ENGINE-02: CLI entry: the error message "Invalid parameters. Expected: start server
  <port> <filepath>" establishes the **CLI command grammar `start server <port> <filepath>`**
  (i.e. `Switch.exe start server 8765 C:\clip.mov`, inferred token sequence of
  `ConvertCommandLineToXmlTasks`). Server lifecycle also has in-band commands `start server`
  (with `port`, `message` handling and errors "Unable to create a WebSocket server on port",
  "Unable to start server on port", "Unable to stop server", "start server command: unable to
  start server. Make sure there is not one already running on this port.") and `stop server`.
- SW-ENGINE-03: Incoming commands are strings; observed command vocabulary (normalize
  whitespace; arguments follow the command where the strings imply them):
  - Transport: `play`, `pause`/`stop`(implied), `jump to`, `reverse`, `slow forward`,
    `slow backward`, `step forward`, `step backward`, `skip forward 1`, `skip backward 1`,
    `skip forward 10`, `skip backward 10`, `next chapter`, `previous chapter`, `next flag`,
    `previous flag`, `jump to start`, `jump to end`, `loop on`, `loop off`, `loop trim on`,
    `loop trim off`, `gutters on`, `gutters off`.
  - Playback/render: `video`, `image`, `image at index`, `image at time`, `image at timecode`,
    `captions`, `video size`, `video crop`, `video revert`, `video properties`, `display version`,
    `bugfix`, `version`.
  - Inspection: `inspect container`, `inspect video`, `inspect audio`, `inspect subtitle`,
    `container properties`, `audio properties`, `subtitle properties`, `track index`,
    `channels`, `dynamic range`, `mastering display primaries`, `mastering display red primary`,
    `mastering display green primary`, `mastering display blue primary`,
    `mastering display white point`, `mastering display luminance`, `max content light level`,
    `max picture light level`, `crop left|right|top|bottom`, `crop width`, `crop height`,
    `resize width`, `resize height`, `timecodes`.
  - Streams/subscriptions: `send audio`, `stop audio`, `send meters`, `stop meters`;
    responses use JSON messages ("Engine: Sending JSON: %s", "Engine: Sending Video Frame JSON:
    %s", "Engine: Sending Audio Meters JSON: %s", "Engine: Sending %s JSON: %s"). Observed JSON
    member names: `frame index`, `momentary`, `short term`, `integrated` (audio meters sum),
    `timecodes`; a JSON/encoded `HDR Image` response for HDR frames.
  - Media/subtitle companions: `add audio`, `add subtitles`, `add subtitle`, `add flags`,
    `remove audio`, `remove subtitles`, `remove subtitle`; error text: "Can't remove secondary
    audio at path because it can't be found. (", "Document has no inspect presentation.",
    "failed: no document is open.", "No document is open.", "failed: index out of range (",
    "<n> track(s) available.", "<n> audio track(s) available.", "<n> subtitle track(s) available.",
    "failed: audio track at index is null.", "failed: subtitle track at index is null.".
  - Licensing in API: `license`, `license set`, `license level`, response fields `level name`,
    `level number`, `effective level number`, `restricted`, `restriction reason`,
    `restriction url`, `support plan`, `support expiration date`, `support covers this release`,
    `support renewal url`. **`license set` / setting level via API is unsupported in 6.0**:
    "Setting the license level through the Switch Engine API is no longer supported. Switch 6.0
    and later must be purchased." Integer/double arguments parse errors: "Engine: Exception
    while converting from string to int/double." 
  - `captions settings` (`enabled`, `channel`, plus source kinds `cea-608 cc`, `cea-708 service`,
    `teletext page`).
- SW-ENGINE-04: Reply framing: text JSON for state/properties ("Engine: Received
  WebSocketServer Message:"), binary frames for video/image (`HDR Image` handled via encoded
  JSON-dependent path; "Failed to encode the High Dynamic Range image command response.").
  Every command returns either JSON or an error string; missing document/invalid index never
  crashes the server.
- SW-ENGINE-05: `version` reports `display version` and `bugfix` number.
- Not yet specified: message envelope keys, exact reply schemas, event subscription model,
  binary frame header (SW-Q-01). Implementers MUST NOT guess silently — stub behind an
  `IEngineProtocol` and fill from spec-team answers.

### 9.1 Native-verified Engine protocol (REA/Ghidra, Switch.exe native code; full report in `evidence/switch-engine-native-findings.md`)

> All addresses are VA (image base 0x140000000) of `Switch.exe` sha256 `99773dd7…`. Native symbols
> named `SEngine::…` come from RTTI/exception strings; other names are `FUN_*`. Findings are static
> (no live WS session run). This supersedes the speculative wording of SW-ENGINE-01…05 where they differ.

**Protocol shape.** SW-ENGINE-06: Requests are **plain WebSocket text commands** — no JSON request
envelope. The whole incoming text is copied and lowercased (bytewise `tolower`) before matching;
dispatch is a two-level explicit `if`/`memcmp` compare chain (no hash table, no function-pointer
table). Replies are JSON text built with nlohmann-style builders, serialized and sent through
`SEngine::ServeJSONMessage` (0x1402634e0) or directly via `CWebSocketSession::SendTextMessage`;
`ServeJSONMessage` needs the current session pointer at `engine+0x310`, logs
`Engine: Sending JSON: %s`, returns 1 on send / 0 when no session (callers log
`failed: ServeJSONMessage returned false (no server session?).`).

**Transport wiring.** `SEngine::StartServer` (0x14026a840) creates a `CWebSocketServer` stored
at `engine+0x308`, registers text and binary handlers at path `/` (`CWebSocketTextMessageHandler<
…lambda_1>` callback 0x140254d60 → `GetStringFromMessage` → 0x140259110 `SEngine::HandleServerTextMessage`,
and `CWebSocketBinaryMessageHandler<…lambda_2>` — binary frames not analysed). HSTM stores/refcounts
the current session at `engine+0x310` and logs `Engine: Received WebSocketServer Message: ` + text.

**Layer 1 — HSTM (0x140259110) exact/prefix dispatch** (case-insensitive because of lowercasing):

| Input (lowercased) | Match | Native target | Result |
|---|---|---|---|
| `version` | exact | 0x1402656f0 | JSON `kind:"version"` |
| `inspect container` | exact | 0x1402617d0 | JSON `kind:"container properties"` |
| `inspect video` | exact | 0x140267100 | JSON `kind:"video properties"` |
| `inspect audio <index>` | prefix + base-10 ushort | 0x14025ef10 | JSON `kind:"audio properties"` |
| `inspect subtitle <index>` | prefix + base-10 ushort | 0x1402636d0 | JSON `kind:"subtitle properties"` |
| `send audio` / `stop audio` | exact | posted lambdas | start/stop audio streaming (no immediate JSON) |
| `send meters` / `stop meters` | exact | posted lambdas | start/stop meter JSON stream (sender 0x14025df30) |
| `stop server` | exact | lambda 0x14026c530 → 0x14026b5d0 | stop & release server at `engine+0x308` (no-op if none), `ResultOK` |
| `start server <port> <filepath>` | prefix | lambda 0x14026c1e0 → 0x1402371b0 → 0x14026a840 | validate → async server creation |
| `close window` | exact | lambda 0x14026c600 → 0x1402518e0 | stop server, close window/document state |
| anything else | fallback | lambda 0x14026c610 → **0x140251d90** (generic dispatcher) | see Layer 2 |

**Layer 2 — generic dispatcher 0x140251d90** (receives `{Engine*, std::string command}`; obtains the
active document/player through 0x140253150(`engine+0x78`)). Exact commands:

| Command | Action |
|---|---|
| `play`, `reverse`, `slow forward`, `slow backward` | `FUN_140112030` with distinct mode constants |
| `pause` | `FUN_140111eb0` |
| `j`, `k`, `l` | `FUN_14011d210` with −1/0/+1 |
| `step forward` / `step backward` | `FUN_14011d8e0` with +1 / −1 |
| `skip forward 1`, `skip backward 1`, `skip forward 10`, `skip backward 10` | `FUN_14011cd40` with different jump constants (seconds) |
| `next chapter` / `previous chapter` | `FUN_1400f6c50` then `FUN_14011d940` |
| `next flag` / `previous flag` | `FUN_1400f6cd0` then `FUN_14011df00` |
| `jump to start` / `jump to end` | `FUN_14010a3a0` with 64-bit sentinels 0x8000000000000000 / 0x7fffffffffffffff |
| `loop on` / `loop off` | `FUN_140049a80` on object +0x5f0 value 1/0 |
| `loop trim on` / `loop trim off` | `FUN_140049a80` on +0x6c8 value 1/0 |
| `gutters on` / `gutters off` | `FUN_140049a80` on +0x1958 value 1/0 |

Prefixes (full lowercased message passed on): `jump to ` (inline: strips prefix, parses frame /
time / timecode via 0x140253f90, 0x140254950, 0x140253d90, seeks with CTimeScale/CTimeCode),
`captions ` → 0x140255560, `video ` → 0x14025aa30, `image ` → 0x140256980 (async sender 0x14025d230),
`license ` → 0x140257420, `add ` → 0x140254e10, `remove ` → 0x140258600.
Helpers: 0x14026b870 = starts_with; 0x140254710 = match "prefix + space" returning remainder;
0x1402542d0 = copy up to first space; 0x14025bc00 = base-10 `strtol`-style parse (FUN_1401be580).

**JSON payloads by handler (all keys in quotes are literal JSON member names):**

- `version` → `kind:"version"`, `version`, `display version`, `major`, `minor`, `bugfix`, `revision`.
- `inspect container` → `kind:"container properties"`: `path`, `directory`, `file name`, `size`,
  `type`, `creation date`, `modification date`, `estimated duration`, `video track count`,
  `audio track count`, `subtitle track count`, `license required`. (No document →
  `Dib::ResultNullPointer`, no JSON error literal.)
- `inspect video` → `kind:"video properties"`: `encoded width`, `encoded height`, `duration in scale`,
  `duration`, `frame count`, `time scale`, `format`, `subsampling`, `colorspace`, `color primaries`,
  `color matrix coefficients`, `color transfer characteristics`, `language`,
  `frame rate and field order`, `crop left`, `crop right`, `crop top`, `crop bottom`, `crop width`,
  `crop height`, `resize width`, `resize height`, `clean aperture`, `pixel aspect ratio`,
  `display width`, `display height`, `license required`, `dynamic range`,
  `mastering display primaries`, `mastering display red primary`, `mastering display green primary`,
  `mastering display blue primary`, `mastering display white point`, `mastering display luminance`,
  `max content light level`, `max picture light level` (flat keys), `metadata` (nested object, added last).
- `inspect audio <index>` → `kind:"audio properties"`: `index`, `label`, `duration in scale`,
  `file name`, `bitrate`, `sample rate`, `time scale`, `channel count`, `duration`, `language`,
  `availability`, `channel coding`, `format`, `program`, `license required`,
  `channels` (array of `{index,label}`), `metadata`.
  Errors → `kind:"error"`, `command:"inspect audio <index>"`, `message`: `No document is open.` /
  `Document has no inspect presentation.` / `Track index <n> is out of range. <count> audio track(s) available.` /
  `Audio track at index <n> is null (in-flight load?).`
- `inspect subtitle <index>` → `kind:"subtitle properties"`: `index`, `label`, `duration in scale`,
  `file name`, `time scale`, `duration`, `language`, `format`, `character set`, `timecode format`,
  `type`, `license required`, `metadata`. Errors same pattern (…subtitle track(s) available. /
  `Subtitle track at index <n> is null (in-flight load?).` / `Document has no model.`).
- `license level` → `kind:"license level"`, `level name`, `level number`, `effective level number`,
  `restricted`, `restriction reason`, `restriction url`, `support plan`, `support expiration date`,
  `support covers this release`, `support renewal url`. `license set…` → `kind:"error"`,
  `command:"license set"`, `message:"Setting the license level through the Switch Engine API is no
  longer supported. Switch 6.0 and later must be purchased."` No active document → silent return.
- `captions settings` → `kind:"captions settings"`, `enabled` (bool), `type` (`"CEA-608"`, `"CEA-708"`,
  `"Teletext"`), `channel` (int; CEA-608 1..4, CEA-708 1..7, Teletext page number by branch).
  Setters (no JSON response): `captions on|off`, `captions source <value>`,
  `captions cea-608 cc <n>` (index n−1), `captions cea-708 service <n>` (index n+9),
  `captions teletext page <n>` (index direct).
- `video size <w> <h>` (3-token requirement in source; two parsed ints applied to display size),
  `video crop <l> <t> <r> <b>` (4 ints), `video revert` — no JSON; posts the UI command
  `cmd_show_inspector_container` after applying to the inspect/document properties.
- `image at index <n>`, `image at time <t>`, `image at timecode <tc>` → queues a request in the
  engine's image-request vector (`engine+0x338..0x348`); the async sender 0x14025d230 emits
  `kind:"image"`, `width`, `height`, `index`, `time`, `timecodes` (log format
  `Engine: Sending %s JSON: %s`).
- `add audio <path>`, `add subtitles <path>` / `add subtitle <path>`, `add flags <flags>` → document
  mutations via FUN_14017d550 / FUN_14017dbc0 / FUN_14019acd0; no JSON.
- `remove audio <path>`, `remove subtitles|subtitle <path>`, `remove all flags` → document mutations;
  missing secondary audio logs `Engine: Can't remove secondary audio at path because it can't be found. (`.
- Async video-frame JSON (0x1402660a0): `kind:"video"`, `width`, `height`, `index` (frame number),
  `type` (`"I"|"P"|"B"` from picture type), `metadata`, `timecodes` (object keyed by timecode index);
  logs `Engine: Sending Video Frame JSON: %s`; missing buffer logs
  `Engine: Video transmission buffer is missing!`.
- Audio-meter JSON (0x14025df30): `kind:"audio meters"`, `frame index` (u32), channel labels, and
  `track` entries with `momentary`, `short term`, `integrated` objects each containing `peak` and
  `rms` values, plus `range`; logs `Engine: Sending Audio Meters JSON: %s`.

**Server lifecycle (verified):**
- `start server <port> <filepath>`: tokens split at spaces, port parsed base-10 into 16 bits;
  missing args → error JSON `kind:"error"`, `command:"start server"`,
  `message:"Invalid parameters. Expected: start server <port> <filepath>"`. Port compared against
  `0x3ff` (1023): any port ≤1023 is rejected with error JSON
  `message:"Port <port> is already in use by a Switch Engine server."` (quirk: "in use" text is used
  for the reserved-range rejection too). For ports >1023, the engine walks existing server entries'
  ports; a match yields the same error JSON. Otherwise an async lambda prechecks and calls
  `SEngine::StartServer` (0x14026a840); on false logs
  `Engine: start server command: unable to start server. Make sure there is not one already running on this port.`
- `SEngine::StartServer(port)`: if `engine+0x308` already holds a server → log
  `Engine: Refusing to start a server on port <port> because a server is already running on this document.`
  and return false. Else allocate `CWebSocketServer(port)` (0x68 bytes) at `engine+0x308` (failure:
  `Engine: Unable to create a WebSocket server on port <port>`), (re)allocate the video transmission
  buffer at `engine+0x368` sized by `*(uint32_t*)(engine+0x370)`, register `/` text/binary handlers
  (failures: `Unable to add text handler for server.` / `Unable to add binary handler for server.`),
  call `CWebSocketServer::Start()`; failure logs
  `Engine: Unable to start server on port <port>. <details>`.
- `stop server` → 0x14026b5d0: true if no server; otherwise player/document-side cleanup + `Stop`,
  release; failure log `Unable to stop server.` `close window` → 0x1402518e0: fetches active
  document, calls 0x14026b5d0, then closes/clears window & document state.
- Notes/limitations: incoming text is lowercased before dispatch, so path arguments in
  `start server` / `add` / `remove` come from the lowercased copy (case preservation not tested
  dynamically — matches the static code); the binary WS handler and audio-stream sender
  lambdas were not decompiled; playback method semantics are mapped by command name + constants.
  Full decompiled dumps: `%TEMP%\opencode\re\switch\ghidra\out\` (see report §5 Artifacts).

## 10. URL handling and task/XML pipeline (`SW-URL`)

- SW-URL-01: Registered protocol commands `"Switch.exe" "%1"` for `switch://…` and
  `switch-license://…`. Observed URL form `switch://open?file=<urlencoded path>` (string
  literal `switch://open?file=`). A URL event is converted to an XML task
  (`ConvertURLEventToXMLTask`; "Command: license", error strings about creating "license command
  XML" / "license command XML element") and dispatched internally; command-line arguments go
  through `ConvertCommandLineToXmlTasks` (attribute copying log string
  "ConvertCommandLineToXmlTasks: Copying attribute: "). Task XML schema is **[U]** (SW-Q-03).
- SW-URL-02: an unrecognised scheme/verb fails harmlessly; the app still starts. If another
  Switch instance owns the file the OS single-instance/DDE handoff applies (mechanism not
  inspected).
- SW-URL-03: Observed external URLs used by Help/About/Update/Licence actions (not required to
  be called by a reimplementation, informational): `https://www.telestream.net/switch/`,
  `…/switch/overview.htm`, `…/updater/switch/update-win.xml`, help base
  `https://www.telestream.net/application-content/switch/help/`, support
  `…/telestream-support/switch/support.htm`, `https://store.telestream.net/myaccount/`,
  in-app `https://inapp.telestream.net/switch/subscribe`.

## 11. Licence-visible behaviour (`SW-LIC`)

Model these **states and product-visible restrictions**; the cryptographic/licence-file scheme
is out of scope and MUST be replaced by an independent scheme.

Observed facts (strings, **[O]**):
- Demo/unlicensed: "This copy of Switch has no license, so it runs in demo mode."; "Watermarks
  will be applied to videos and exports will be limited to thirty seconds."; "Purchase a license
  to remove watermarks and export limits."; "Your license does not allow exports."; "Your
  license does not allow editing."; "Editing Disabled". The export-details window's
  Restrictions row has a `Purchase_Button` labelled Buy; `LicenseDetails` feeds `{^LicenseDetails}`.
- Licensed status fields exposed to UI/Engine: `License.Status`, `License.SerialNumber`,
  `HasProLevel` (UI binding `{/License.HasProLevel}`), and Engine fields in SW-ENGINE-03
  (`level name`, `level number`, `effective level number`, `restricted`, `restriction reason`,
  `restriction url`, support fields + `support renewal url`).
- Upgrade messaging for old licences: "Your Switch 1..5 license must be upgraded to continue
  using this feature.", "Purchase a License", "Renew Support", "Manage Account", "Deactivate",
  "Change" (serial), "Order History", "Restore".
- Support plan: if support ended before the release date, the licence falls back to demo mode
  ("The support plan for this license ended before this version was released, so the license
  has returned to demo mode."), with recovery messaging.
- `SWITCH_FORCE_LICENSE_LEVEL` env var token exists; it MUST NOT be implemented as a bypass.
- Offline activation errors ("Activation completed but either the response or the license was
  inaccessible!"), serial validation in preferences → activation dialog.

- SW-LIC-01: Three states: Demo (no/expired licence; watermarks rendered on player video and
  exports; export duration capped at 30 s; `restricted=true`, reason/url strings exposed to
  Engine), Licensed (Pro/level flags from own licence; no watermark, export/editing allowed per
  level), and Support-expired (falls back to Demo with renewal message). A legitimate
  self-contained trial/activation UX replaces Telestream servers.
- SW-LIC-02: Trial/demo watermark MUST be applied inside the video render/export pipeline so
  that frame images and exported files include it; limit is enforced as trim/cap at 30 s with a
  visible restriction detail.

## 12. External preview, capture hardware, acceleration (`SW-EXT`)

- External preview output: Enable External Preview, device menu, dynamic range
  (Auto/SDR/HDR), Output VANC Data; `audio\DemoExternalPreview.wav` demonstrates audio monitor
  routing; AjA `libajantv2dll.dll` present + preference "Preferred External Playout Division
  Mode" {Square division (quadrant), Two-sample interleave (2SI)}; **Prefer External Device**
  audio destination, `LockExternalAudioToFullVolume`; when external preview is enabled and
  `DisableInternalPreviewCheckbox` is set, the desktop preview is disabled.
- DeckLink/Blackmagic playout is implied by the preference string "The connected device does
  not report individual output ports. To use a specific port on a Blackmagic device, choose it
  under External Preview Device." and "Open a file with an external device connected to select
  an output port." — support selecting device output port for Blackmagic-class devices.
- Decode accelerators: NVIDIA hardware decoding preference; `DecoderCUDA.dll`,
  `DecoderOpenCL.dll`, `Halide.dll`, instruction-set services (AVX/AVX2 dispatch); OpenCL for
  ProResRAW. Frame processing must tolerate absence of GPU.
- SW-EXT-01: Implement external preview as a separate fullscreen video+audio sink with SDR/HDR
  selection and VANC passthrough toggle; device enumeration pluggable (AJA/Blackmagic class);
  preference to disable internal preview; automatic fallback to internal display.

## 13. Export pipeline (`SW-EXPORT`)

From `exportdetails.xml`/`exportprogress.xml` + inspector compressors + string tables **[O]/[D]**:

- SW-EXPORT-01: **Export → Movie…** opens Export Details: shows Container, Video, Audio,
  Timecode (+ Restrictions) summaries, each with an **Edit** button opening a format options
  panel; the user can also cancel; confirmation dialog title text "Export with the following
  parameters?"; Description/Summary lines; `Export` button starts a background job tracked in
  the Progress window (state strings "Starting", "Exporting…", "Packaging…", "Indexing…",
  "Complete", "Failed", "Cancelled"; "Export Completed"/"Export Complete"/"Export Failed").
  On quit with active exports: "There are files still being exported. If you quit, they will be
  cancelled. Are you sure you want to quit?".
- SW-EXPORT-02: Video mode per export: **Video Pass-Through** (copy), **Video Transcode**,
  **Omit Video**, **No Video**. Transcode codecs observed: **Apple ProRes** family
  (ProRes 422 Proxy, 422 LT, 422, 422 HQ, 4444; plus ProRes XQ/avc? not required beyond listed),
  **x264 H.264** (with free-text "x264 Settings" command-line field: e.g. errors mention
  `--profile high`, `--bitrate`, profile rules "Interlaced H.264 requires the High profile. Add
  `--profile high` to the x264 options."), **H.262 (MPEG-2)** (`MC262Compressor_Panel`),
  **Windows Media Video** (`WMVCompressor_Panel`), **AV1** (SvtAv1Enc; `AV1Compressor_Panel`).
  Common transcode controls: bit rate, encoding speed/quality, width/height resize, crop
  left/right/top/bottom (crop cannot exceed video size), deinterlace option, clean aperture
  edit, frame-rate keep, colour metadata edit, "Standard" (e.g. for MPEG-2/ProRes), alpha
  preservation where codec supports (ProRes 4444).
- SW-EXPORT-03: Audio export options per track: add track / remove track / move up / move down,
  **join** and **split** audio tracks (channel routing), compressor selection
  **Linear PCM (Uncompressed)**, **AAC-LC (MPEG-4)**, **MPEG Layer 2**, **Windows Media Audio 9**
  with per-codec panels (`LPCMCompressor_Panel`, `WMACompressor_Panel`; LPCM endianness popup,
  sample format popup, AAC bitrate, etc. from localization keys), channel layout and
  source-channel mapping (Max channels); at most one "add audio" when track limit reached
  ("You must remove an audio track before you can add another.", "Audio Track Limit Reached",
  "MixSourceChannelDisplay"/"SingleSourceChannelDisplay"). Audio-only sources export with video
  omitted.
- SW-EXPORT-04: Timecode export: timecode tracks list; add/remove timecode source; start
  timecode editing ("Unable to get starting time code for export track.", "Unable to set
  starting time code due to an inability to create a byte array."); multiple timecode formats/
  targets (GOP timecode, VBI timecode, container-level); revert.
- SW-EXPORT-05: Container metadata editing: add/remove container metadata pairs
  (`cmd_add_container_metadata`/`cmd_remove_container_metadata`, `addmetadata.xml`);
  chapters: add/remove/go (`cmd_add_chapter`, `cmd_remove_chapter`, `cmd_go_chapter`); flags
  export.
- SW-EXPORT-06: **Trim**: Mark In/Out define export range; Trim table add/remove/edit
  (`Presentation.TrimController`, `cmd_add_trim`, `cmd_remove_trim`, `TrimPlusButton`), trim is
  snapped to frame boundaries ("Requested trim: … Snapped trim to: …"), out point must be
  after in point ("Trimming canceled as the outpoint is not after the in point."); export
  respects trim or full duration.
- SW-EXPORT-07: Subtitles in export: subtitle writers inside the transcoder
  ("setting export subtitle bitmap width/height", "adding subtitle writer to transcoder",
  "setting export subtitle writer on asset writer") — caption/subtitle tracks are embedded or
  rendered per chosen container rules.
- SW-EXPORT-08: Additional export kinds: **iTunes Store Package…** (`itunespackages.xml`,
  `itunesvalidation.xml`; fields/combo boxes for package metadata; validation error table;
  may be replaced by a clear "unsupported" state if Apple tooling is not reimplemented — flag
  as substitute via own implementation), **Current Video Frame…** (image export: PNG/TIFF/
  JPEG-class still of current frame; exact format list in [U] — supported by `Dib.dll` codecs,
  e.g. turbojpeg/tiff strings; at least PNG), **Flags…** (`.flags` file), **Inspector Info…**
  (XML/HTML metadata document: `net.telestream.switch.metadata.xml|html`).
- SW-EXPORT-09: Exports run in worker threads; UI remains responsive; progress window shows
  each job; cancellation removes partial output (best-effort); after completion show file in
  folder commands exist for outputs (`cmd_show_in_filesystem`).

## 14. Playback/rendering behaviour (`SW-PLAY`)

- SW-PLAY-01: Frame-accurate transport: Play/Pause, forward/backward play, slow forward/back
  (fixed factor), step ±1 frame, skip ±1 s and ±10 s (relative to timecode/time), Jump to
  absolute time/timecode/frame, Jump to Start/End, Mark in/out jumps, chapter next/prev, flag
  next/prev; operations apply to the *active* document; after secondary files/alternate media
  are attached the active track is selectable.
- SW-PLAY-02: Time display modes: Time (HH:MM:SS:FF), Frame Count, Timecode; `Timecode Source`
  picks among container timecode / other tracks / computed; toggle with Alt+T; Copy Current
  Timecode copies formatted string.
- SW-PLAY-03: Video preview scaling modes: Half, Actual, Double, Fit, +/-, fullscreen
  (Alt+Enter); gutter display (pixel data outside clean aperture/aspect), PAR correction
  toggle, alpha-channel view mask toggle. Interlacing display: Weave, Blend, Split, Field 1,
  Field 2. Dynamic range pipeline: choose SDR or HDR processing or follow file; manual
  exposure offset for HDR→SDR preview (+/-/reset). Safe-area guides: Action/Title/Caption with
  toggle all/none, light/dark colors; AFD alternate aspect-ratio overlays for 16:9 and 4:3
  frames (AFD values 2,3,9,10,13,14,15).
- SW-PLAY-04: Loop modes: Entire Duration and Trimmed Segment (toggle on/off) as menu commands;
  loop state exposed in Engine (`loop on/off`, `loop trim on/off`).
- SW-PLAY-05: Audio meter window: per-channel bars for active file/track/channel; loudness
  measurements per BS.1770 gated/ungated type; peak-hold infinite or 4 s; meter computations
  streamed by Engine as JSON (`momentary`, `short term`, `integrated`).
- SW-PLAY-06: Video scope window: Luma waveform, Vector scope, Component Parade; cycle;
  actual-size; computed from displayed (post-HDR-tone-map) frame.
- SW-PLAY-07: Alternate media compare: attached alternate file(s); modes Full/Split/Difference,
  cycle next/prev alternate, cycle display mode; used for QC of versions.
- SW-PLAY-08: Subtitles/captions: enable/disable overlay; source selection; channel/service
  selection (CEA-608 CC channels, CEA-708 services, teletext page via `teletextpage.xml`);
  V-chip and XDS display toggle; subtitle rendering honours safe area, alpha, scaling; captions
  search can be exhaustive or limited (preference).
- SW-PLAY-09: Secondary audio/subtitle files: listed in inspector, used for playback and
  export; removing them clears references; missing file → graceful prompt.

## 15. Analysis window and support features (`SW-ANALYSIS`)

- `analysis.xml` (Show Analysis, Ctrl+Alt+A): TableView of analysis items with columns
  (name/value rows populated by an analysis engine; row text/column titles from runtime).
  Intended for file/stream anomaly or QA detection results; exact detectors are **[U]**.
- `supportdocuments.xml`: "Gather Support Information…" bundles diagnostic documents (progress
  + text field for destination, buttons). `mailinglist.xml`, `activation.xml` as in §5.
- SW-ANALYSIS-01: Provide a pluggable analysis table window with at least: open in table,
  refresh on document open, export/copy, nothing when no document. Support document bundle
  generation must not transmit without user action.

## 16. Compatibility deliverables checklist

1. MSI-equivalent install (§2): registry ProgIDs/protocols/open-with entries for all 64
   extensions, Start Menu + Desktop shortcuts, upgrade/downgrade blocking.
2. All 44 file types open/decode per §3 and inspect in the 6-tab inspector (§6), with edit
   mode, revert, XML/HTML metadata export.
3. Full menu/command surface + key bindings of §4/§5, preference tabs of §7, test-signal dialog
   of §8.
4. Export pipeline of §13: container/video/audio/timecode/metadata/chapter/trim editing,
   ProRes/x264/H.262/WMV/AV1 encodes, LPCM/AAC-LC/MP2/WMA9 audio, progress window, 30 s demo cap +
   watermark.
5. Playback features §14: transport, timecode modes, scaling, interlacing, DR/exposure,
   safe areas/AFD, scopes, meters, compare, captions, looping.
6. Engine WebSocket API §9 at least for transport/inspection/audio-meter commands (full
   grammar after SW-Q-01), CLI `start server <port> <filepath>`, URL schemes §10.
7. External preview §12 with device abstraction; graceful operation without GPU/SDI hardware.
8. Licence-state model §11 with own independent activation.

## 17. Substitutable components and external services

Decoders/encoders via any lawful libraries (FFmpeg or in-house; ProRes, JPEG2000, AVC, HEVC,
MPEG-2, WMV/WMA, AV1, FLAC, AAC, Dolby DD+/AC-3, CineForm, ProResRAW/BRAW/Sony RAW decode,
MXF/omf/OP-Atom/OP-1a, GXF/LXF/DVL etc.). AJA/Blackmagic SDKs optional via device abstraction.
iTunes Store package validation may be replaced by an equivalent local format validator.
Telestream update/lifecycle/account endpoints are external services of the original and MUST be
replaced by own endpoints (or disabled) — they are not part of the required behaviour.

## 18. Open questions specific to Switch
SW-Q-01 (Engine JSON envelope/grammar), SW-Q-02 (preferences storage), SW-Q-03 (URL→XML task
schema), plus per-format editable-field matrices.

## 19. Addendum — 2026-12-18 RE pass (S6/S7/S8/S9)

- MSI: 44 tables (`evidence/switch-msi/`, 45 TSVs); no ServiceInstall/ServiceControl/Extension/Verb/
  ProgId/MIME/Class tables. Registry 306 rows: 64 OpenWithProgids + 44 ProgIDs x5 + `switch` and
  `switch-license` protocol handlers + WER LocalDumps + SxS. File associations match
  `xml\filetypes.xml` (44 types / 64 extensions / 44 ProgIDs). ProductCode `{91AC542F-...}`,
  UpgradeCode `{F7CB88DC-...}`; features DefaultFeature + VCRedist; launch conditions Win7 SP1+,
  .NET 4.0, x64, Media Foundation.
- XML UI rebuilt: controls 1,976 (+107), inspector rows 338 (+43), prefs 69 (+10); 221 unique
  command IDs (+14 unseen in spec); `cmd_add_timecode_source`/`cmd_cycle_flag_level` absent in XML;
  Alt+6 key conflict noted (`evidence/switch-xml-summary.md`).
- Native (`evidence/switch-native-gaps.md`): incoming binary WS handler only stores session, payload
  ignored; outgoing binary frame = `[0x01][BE32 frame#][00 00 00][encoded image]`; audio meter JSON
  channel is array of `{peak,rms}`, track[] has momentary/short term/integrated/range; port <=1023
  message is 'standard port range', >1023 duplicate message separate; playback constants verified
  (Play +-1/+-0.5, Skip +-1/+-10, SpeedStep -1/0/+1, Step +-1, Jump INT64_MIN/MAX 10 MHz ticks);
  URL->XML task roots open/close/server/license with verified attribute sets.
- Export/analysis (`evidence/switch-export-analysis-gaps.md`): static codec lists; 9 iTunes profiles
  x 6 package fields + 69 validation messages; inspector editability flags + 20 conflict IDs;
  embedded HLSL HDR = ST.2084/HLG EOTF + Reinhard + BT.2020->709 + 2.2 gamma (not BT.2390/2408);
  BS.1770 gated/ungated loudness modes; teletext 100-899, CEA-608 CC1-4, CEA-708 S1-6, XDS rating
  vocab; growing-file 30 s tooltip + keys; AJA delay-import + BMD COM path (no BMD playout DLL).
  No literal `missing-subtitle` or `timecode discontinuity` detector exists in the payload.
