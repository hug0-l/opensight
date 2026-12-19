# 21 — Switch 6.0: workflow and option deep-dive (companion to `20-switch-6.0-spec.md`)

Status: evidence-driven addendum. Sources: complete XML UI descriptors under `xml\` (now parsed
control-by-control), `localization\en.xml` key set, and catalogues. Tags **[O]** observed,
**[I]** inferred. Machine-readable evidence: `evidence/switch-catalog.tsv` (205 files),
`switch-xml-controls.tsv` (every element with text/command/binding/flags across all 24 XML
files), `switch-inspector-rows.tsv` (298 rows in document order), `switch-preferences-controls.tsv`,
`switch-signal-options.tsv`, `switch-localization-keys.txt` (1,192 keys, names only),
`switch-menu-commands.tsv`, `switch-file-associations.tsv`.

---

## 1. How the XML UI layer works (needed to reproduce behaviour faithfully)

- Every window is a `<gui><Window Name…>` (or `<PreferencesWindow>`) tree of views (`View`,
  `ScrollView`, `SplitBarView`, `TableView` with `Column`s, `AnimView`, `VideoView`) and controls
  (`Button`, `Popup` + `Menu`/`MenuItem`, `Checkbox`, `RadioButton`/`RadioButtonBehavior`,
  `TextField`, `TimeCodeField`, `Stepper`, `Slider`, `ComboBox`, `StaticText`, `Label`,
  `LabelBG`, custom rows: `InspectorRow`, `VideoInspectorRow`, `ChannelInspectorRow`,
  `SectionHeader`, `SectionSeparator`, `AnimateDisclosure`, `ConflictView`, `ConflictButton`,
  `UpsellStaticText`, `GearButton`, `ActionMenu`, `MinusButton`/`PlusButton`, `EditButton`,
  `InspectorRow`…). **[O]**
- **Bindings**: `Value="{/Some.Path}"` reads a model preference/state (e.g.
  `{/Preferences.DefaultExportDirectory}`, `{/License.SerialNumber}`, `{/Version}`,
  `{/AboutBoxVersion}`, `{/License.HasProLevel}`, `{/IsMacAppStoreVersion}`);
  `Text="{Presentation.Asset.Filename}"` etc. display model values; `{^ColumnKey}` is a
  table-column header/value binding; `{JumpController.Frame}` bound field. Implementers can map
  these identifiers to their own model properties, but SHOULD keep a comparable two-way binding
  layer (XML is the spec of what is bound where). **[O]**
- **Commands**: `Command="cmd_…"` in XML map 1:1 to the command IDs in
  `evidence/switch-menu-commands.tsv` and the `Bind` table of `menubar.xml`. New commands found
  in window XMLs beyond the menu list include: `cmd_add_flag`, `cmd_remove_flag`, `cmd_go`,
  `cmd_subtitle_refresh` (19 uses), `cmd_show_in_filesystem`, `cmd_copy_url_to_clipboard`,
  `cmd_add/remove_container_metadata`, `cmd_show_url|html|xml_filetabmetadata`,
  `cmd_add/remove_secondary_audio`, `cmd_show_secondary_audio_in_filesystem`,
  `cmd_copy_secondary_audio_url_to_clipboard`, `cmd_add/remove_secondary_subtitle`,
  `cmd_show_secondary_subtitle_in_filesystem`, `cmd_copy_secondary_subtitle_url_to_clipboard`,
  `cmd_video_revert`, `cmd_add_audio_track`, `cmd_remove_audio_track`, `cmd_audio_tab_revert`,
  `cmd_audio_tab_move_up`, `cmd_audio_tab_move_down`, `cmd_audio_tab_split`,
  `cmd_audio_tab_join`, `cmd_mute_track`, `cmd_solo_track`, `cmd_mute_channel`,
  `cmd_solo_channel`, `cmd_enable_subtitles`, `cmd_remove_timecode_source`,
  `cmd_timecode_clear_all`, `cmd_timecode_revert`, `cmd_add_timecode_source`, `cmd_add_trim`,
  `cmd_remove_trim`, `cmd_go_trim_in`, `cmd_go_trim_out`, `cmd_add_chapter`,
  `cmd_remove_chapter`, `cmd_go_chapter`, `cmd_go_flag_start`, `cmd_go_flag_end`,
  `cmd_cycle_flag_level`, `cmd_show_welcome_window`, `cmd_show_progress_window`,
  `cmd_gather_support_documents`, `cmd_open_documentation_url`, `cmd_open_url`,
  `cmd_report_problem_file`, `cmd_buy`, `cmd_about`, `cmd_prefs_check_now`, etc. **[O]**

## 2. New Test Signal — full option model (`switch-signal-options.tsv`) **[O]**

The generator (`signal.xml`) creates a synthetic clip that then behaves like any opened file.

**Video**: `VideoWidth` / `VideoHeight` text fields (tooltips: min 2; common values SD/HD/UHD;
even-size rules and conflict messages from §8 of the spec); popup `FrameRateKey` values
`23.976, 24, 25, 29.97, 30, 48, 50, 59.94, 60` (labels "23.976 fps (NTSC Cinema)" … "60 fps
(High Frame Rate)"); `PixelFormatKey` values `Planar422YUV, Planar420YUV, Planar422YUV_10L,
Planar422YUV_16L, PackedRGBA, PackedRGB_48, PackedRGBA_64`; `FieldOrderKey` values
`UpperFieldFirst, LowerFieldFirst, Progressive`; `PixelAspectRatioKey` values `1:1, 10:11, 12:11,
40:33, 16:11`; `ColorSpaceKey` values `BT709, BT2020, BT2100, sRGB`; `VideoRangeKey` values
`Studio, Full`; `TransferCharacteristicsKey` values `BT709Standard, PerceptualQuantizer,
HybridLogGamma, Linear, sRGBTransferCharacteristics`.

**Base picture & overlays**: `BasePatternKey` values `None` (None (Black)), `ColorBars`
(Color Bars (BT.1729)), `BT2111` (HDR Bars (BT.2111)), `SolidColor`; `MatteColorKey` values
`White, Black` (used when Base Pattern = Solid Color). Checkboxes (all bound `{^…}`):
`VideoContentFrameCounter` "Frame Counter" (burn frame number), `VideoContentMovingRectangle`
"Moving Rectangle" (motion test), `VideoContentNoise` "Noise", `VideoContentRandomRectangles`
"Random Rectangles" (changes every frame; lossless codec test), `VideoContentPictureProperties`
"Picture Properties" (burns format/fps/colorimetry summary), `VideoContentQRCode`
"QR Code (Timecode)" (QR of running timecode for post-transcode identification),
`VideoContentText` "Burn-in Text:" + `TextContent` field.

**Audio**: `IncludeAudio` checkbox "Include" (unchecked = video-only);
`SampleRateKey` values `44100, 48000, 96000`; `SampleFormatKey` values `Int16` (16-bit integer LE,
broadcast standard), `Float32` (32-bit float LE); `ChannelCount` values `1, 2, 4, 6, 8`
(Mono, Stereo, Quadraphonic, 5.1 Surround, 7.1 Surround); `AudioContentKey` values `Tone`
(sine wave), `Silence`, `ChannelIdentificationLabels` (spoken channel number per channel);
`ToneFrequency` (Hz, 1000 standard), `ToneAttenuationDecibels` (0–60 dBFS).

**Duration**: popups `DurationHours` (0–23), `DurationMinutes` (0–59), `DurationSeconds` (0–59),
`DurationFrames` (0 … fps−1).

## 3. Preferences — binding names and options (`switch-preferences-controls.tsv`) **[O]**

Tabs `General`, `Update`, `License` (two variants gated by store version), `Display`, `Audio`.
Bindings & allowed option values:

| Control | Binding / options |
|---|---|
| Default export directory popup | `/Preferences.DefaultExportDirectory` tags `src ` "Same as source" / `last` "Last used" |
| Watch for growing files | `/Preferences.WatchForGrowingFiles` (tooltip: poll EOF up to 30 s; no new data for 30 s ⇒ complete) |
| Update frequency | `/Preferences.CheckForUpdateFrequence` tags D/W/M/N |
| NVIDIA hardware decode | `/Preferences.NvidiaHardwareDecodeEnabled` |
| Hardware rendering | `/Preferences.HardwareRenderingEnabled` |
| Give up caption search early | `/Preferences.SkipExhaustiveCaptionSearch` (tooltip: perf. trade-off if captions not needed) |
| Faster (lower-quality) scaling | `VideoPreviewScalingMode` checkbox (`VideoPreviewScalingMode` name; binding not in file) |
| Decode at reduced scale | `/Preferences.ReducedDecodeScale` tags 1=1/4, 2=1/16, 3=1/64 |
| Apply camera transfer function to log footage | `/Preferences.ApplyLogTransferFunction` |
| Disable desktop display when external preview enabled | `DisableInternalPreviewCheckbox` |
| External playout division mode | `/Preferences.ExternalPlayoutDivisionMode` 0=Square division (quadrant), 1=Two-sample interleave (2SI); tooltip: how AJA devices split a signal across multiple outputs |
| Lock external audio to full volume | `/Preferences.LockExternalAudioToFullVolume` |
| Dynamic Range Compression | `/Preferences.DynamicRangeCompressionMode` 0=Custom, analog dialog normalization; 1=Custom, digital dialog normalization; 2=Line out; 3=RF; sliders `DynamicRangeCompression_Cut` → `/Preferences.DynamicRangeCompressionCut`, and `…Boost` (note: the XML's second slider is named `DynamicRangeCompression_Cut` too but bound to Boost) |
| Green border for preview / red for live | Signal window conflict hints only (see §2) |

## 4. Inspector window — control vocabulary and validation **[O]**

Top-level structure: `<gui><ViewTemplates>` (TabButton, EditMode toggle, GearButton) +
`<Window Name="Inspector" DefaultSize="400,700" MinSize="400,200" MaxSize.width="700"
DisableMaxButton="Yes" KeyBindings="MainBindings">`. Tags census: 44 `InspectorRow`, 33
`VideoInspectorRow`, 8 `ChannelInspectorRow`, 36 `SectionSeparator`, 13 `SectionHeader`,
38 `Popup`, 20 `Menu`, 155 `MenuItem`, 20 `TextField`, 7 `TimeCodeField`, 15 `TableView`,
36 `Column`, 14 `ConflictView` + 14 `ConflictButton` + 14 `ConflictButtonSpacer` (inline
validation conflicts), 17 `AnimateDisclosure` + 10 `DisclosureTop` + 10 `DisclosureArrow`
(collapsible sections), 9 `GearButton` + 9 `ActionMenu`, 8 `SectionButtons` + 8 `MinusButton` +
7 `PlusButton` + 8 `Stepper` (add/remove rows), 11 `UpsellStaticText`, 5 `NoSelection`,
4 `Checkbox`, 4 `RadioButtonBehavior`, 3 `ComboBox`, 2 `SplitBarView`, 3 `ScrollView`.

Tab buttons: the six tabs (Container, Video, Audio, Subtitles, Time, Flags) are `TabButton`
templates wired by `cmd_show_inspector_container|video|audio|subtitle|time|flag` (menu commands
Alt+1..6; note the Edit-allow toggle is Alt+7 in the menu but `cmd_inspector_toggle_edit` is
bound to Alt+6 in the `KeyBindings` table — a label/shortcut mismatch in the product; implement
per menu labels or spec-team answer). Edit mode = `EditMode` template toggle: view shows
StaticText, edit shows Popup/TextField/Checkbox/RadioButton/ComboBox controls in the same row
(`InspectorRow` contains both, visibility switched).

Row content (selected bindings from `switch-inspector-rows.tsv`):
- Container section rows include file metadata, `Metadata` table (`{^KeyDescription}`, `{^Value}`),
  `Secondary Audio` and `Secondary Subtitles` tables (`{^Filename}`, `{^ContainerFormatName}`,
  `{^DurationSeconds}`, `{^Filesize}`), table action buttons with commands listed in §1.
- Video rows: codec selector/rows per compressor (X264 groups `X264StandardGroup`,
  `X264CustomGroup` with `X264CustomSettingsTextField`; ProRes/MPEG-2/WMV/AV1 equivalents),
  `Quality`, `Standard`, `Encoding Speed`, then `Bit Rate`, `Bit Depth`, `Chroma Subsampling`,
  `Color Space`, `Color Primaries`, `Matrix Coefficients`, `Transfer Characteristics`, `Range`,
  `Exposure Index`, `Dynamic Range`, `Mastering Display` (`Primaries`, `Red Primary`,
  `Green Primary`, `Blue Primary`, `White Point`, `Luminance`), `Max Light Levels` (`Content`,
  `Picture`), `Alpha Channel`, `Language`, duration/rate/original rate/`Conversion`
  (None/Deinterlace), `Encoded Size`, `Clean Aperture`, `Aspect Ratio`, `Display Size`,
  plus crop/resize/clean-aperture numeric fields and `Revert` (`cmd_video_revert`).
- Audio tab: track table + channel rows (per `ChannelInspectorRow`; inspect/mute/solo commands),
  add/remove/move/split/join buttons, `LPCM_FormatPopup`, `LPCM_EndianPopup`, `WMA_FormatPopup`,
  `AudioFormatDisclosureButton`, `MixSourceChannelDisplay`/`SingleSourceChannelDisplay`,
  track limit warnings ("You must remove an audio track before you can add another.",
  "Audio Track Limit Reached"), per-tab revert (`cmd_audio_tab_revert`).
- Subtitles tab: subtitle/caption source table, `cmd_enable_subtitles`, `cmd_subtitle_refresh`
  (19 occurrences = refresh buttons per track/state), channel selectors, timecode-format
  pickers (`Document.DocumentModel.SubtitleTrackController.Selection.TimeCodeFormat`).
- Time tab: timecode tracks table with `cmd_add_timecode_source`, `cmd_timecode_clear_all`,
  `cmd_remove_timecode_source`, `cmd_timecode_revert`, `TimecodeMinusButton`/`TimecodePlusButton`,
  per-row `TimeCodeField`s.
- Flags tab: flags table (`cmd_add_flag`, `cmd_flag_out`, `cmd_remove_flag`,
  `cmd_cycle_flag_level`, `cmd_go_flag_start`, `cmd_go_flag_end`).
- `Presentations`/conflict handling: any row with a `ConflictView` shows inline error text and a
  `ConflictButton` (e.g. validation: crop > video size, clean aperture > video size, revert
  messages; from strings: "Crop cannot be larger than video size", "Reverting crop left/right/
  top/bottom to valid value.", "Clean Aperture cannot be larger than video size").
- Read-only gating: rows/elements with `Visible`/`Enabled` attrs and model properties
  (`Document.EditMode`, `Document.InspectPresentation`, `Presentation.VideoExportMode`,
  `Presentation.AudioExportMode`, `Document.DocumentModel.SecondaryAudio/SubtitleTracks`,
  `Presentation.Asset.*`) — implementers should map each to state.

## 5. Player window — transport/statistics surfaces (`player.xml` + `player_texts.txt`) **[O]**

- Templates: `TimecodeButton` (white, big font), `StatDisplay` (4 on-screen stat readouts),
  `JumpTabButton` (toggle radio group, width 160), `JumpTimeCodePicker`.
- Menus: codec/frame-type statistics selectors with entries `GOP`, `Datarate`, `Flags`,
  `Audio Waveforms`; audio meter mode options `Stereo Output`, `Original Input`, `Peak + RMS`,
  `Peak`, `RMS`; zoom label.
- Frame composition stats fields: `IFramePercentageValue` ("I: 0%"), `PFramePercentageValue`,
  `BFramePercentageValue`; jump-to tabs `TimeOfDay_Button` (Time), `FrameCount_Button`
  (Frame Count), `Timecode_Button` (Timecode) with `TextField {JumpController.Frame}`;
  `cmd_go` button "Go" for time entry; timeline index placeholder "Indexing...".
- Buttons: `cmd_add_flag` (Add a new flag at the current frame), `cmd_flag_out` (Extend the
  selected flag to the current frame), MinusButton `cmd_remove_flag` (Remove the selected flag),
  `ReportProblemButton` "Report Problem..." (opens support/problem report flow).
- Transport row contains the transport buttons bound to §4 of the spec commands (play, stop,
  ffwd, fbwd, step, skip, slow, mark in/out, loop, etc.); the exact button set is in the XML.

## 6. Other windows (from the XML text digests) **[O]**

- **Splash / Welcome** (`splash.xml`): "Welcome to Switch"; SplashButtons "Watch Video",
  "View User Guide" (`cmd_show_user_guide`), "Visit Website" (`cmd_show_website`); checkbox
  `ReturnToWelcomeScreen` "Show welcome screen when all media is closed"; Recent Media table
  (columns Name `{^Name}`, Path `{^Path}`), "Clear" (`cmd_clear_recent`), "Open Other..."
  (`cmd_open_other`), "Cancel", "Open" (`cmd_open_recent`).
- **Add metadata** (`addmetadata.xml`): table columns `Name` (`{^KeyDescription}` → key
  description) and `Raw Key` (`{^Key}`); buttons `Cancel_Button`, `Add_Button`.
- **Support Information** (`supportdocuments.xml`): window `SupportDocumentsWindow`; "Case
  Number:" field `{^CaseNumber}`; status text "Gathering support documents..."; button
  `cmd_archive_support_documents` "Reveal".
- **Watermark upsell** (`watermarkupsell.xml`): `{^Message}`, `{^DetailedExplanation}`,
  checkbox `DontShowAgain` "Do not show this message again.", `CancelButton`, `BuySwitchButton`
  "Buy".
- **Analysis window** (`analysis.xml`): `{^Description}` / `{^Summary}` static texts + table
  view (the table columns are supplied by the analysis provider at runtime — exact detectors
  remain `[U]`, SW-Q-04).
- **Export details** (`exportdetails.xml`): "Export with the following parameters?"; ExportLabel/
  ExportSettings rows Container (`{^ContainerDetails}`), Video (`{^VideoDetails}`), Audio
  (`{^AudioDetails}`), Timecode (`{^TimecodeDetails}`), Restrictions (`{^LicenseDetails}`);
  EditButtons `Edit_Container_Button`, `Edit_Video_Button`, `Edit_Audio_Button`,
  `Edit_Timecode_Button`, `Purchase_Button`; `{^Description}`, `{^Summary}`; Cancel/Export.
- **Export progress** (`exportprogress.xml`): TableView of jobs + `ProgressBar`; buttons
  including clear-finished (`cmd_export_progress_clear`); "Exports Active"; quit-cancel warning.
- **iTunes package/validation** (`itunespackages.xml`, `itunesvalidation.xml`): combo boxes,
  radio buttons, a validation table (`MenuItem` ×11) — Apple-specific; substitute allowed (§13
  of main spec).
- **Codec panels** (`*Compressor_Panel` static texts in `localization`): ProRes, H.262 (MPEG-2),
  x264, WMV, AV1 each expose quality/standard/bitrate/encoding-speed mixes; the six common
  names are in `switch-preferences-controls`-like style groups in `inspector.xml`.

## 7. Localization key families (vocabulary reference) **[O]**

English table has 1,192 keys. Largest key prefixes (counts): `frame` 22, `b` 17, `max` 15,
`splice` 12, `time` 11, `video` 11, `channel` 11, `bit` 10, `display` 9, `color` 9, `audio` 9,
`general` 9, `profile` 8, `data` 8, `sample` 8, `vps` 8, `picture` 7, `line` 7, `segmentation` 7,
`num` 6, `sps` 6, `component` 6, `horizontal` 6, `vertical` 6, `maximum` 6, `alpha` 6, `cc` 6,
`dv` 6, `field` 6, `mastering` 6. The complete key list (names only) is
`evidence/switch-localization-keys.txt`; it is the authoritative list of inspector metadata
concept names (H.264 SPS/VPS/profile/level fields, MXF AS-03/AS-10/AS-11/AS-12 shims, DASH/HLS
segmentation and caption descriptors, loudness terms, timecode, Closed Caption fields, color
primaries/matrix/transfer, etc.). Example keys: `frame_rate`, `splice_insert`,
`segmentation_upid_type`, `caption_service_descriptor`, `integrated_loudness_gating`,
`max_momentary_loudness`, `vps_timing_info_present_flag` (exact names per file).

## 8. Window / asset inventory from the catalogue **[O]**

`evidence/switch-catalog.tsv`: 205 files. Kinds: 72 PE (1 exe + 71 dll), 59 PNG, 38 XAML,
68 XML-shaped (24 ui xml + 6 localization + xaml counted separately etc.), 2 manifest, 2 cat,
1 wav, 1 msi copy, 2 binary. `images.xml`: 63 `ImageSet`s (Up/Down/Disabled/Over/Hover PNG
mappings for controls); `fonts.xml`: 26 fonts. `xaml` files are the vector-drawing resources for
the WPF controls (tab icons etc.). No additional executable tooling is installed.

## 9. New open questions
- SW-Q-04: analysis detector set and table columns (provider not present in the payload).
- SW-Q-05: editable-field matrix per container/codec (which inspector rows actually accept
  writes for each format) — define by black-box experiments on the original.
- SW-Q-06: exact two-way semantics of the `{/Preferences.*}` bindings in Inspector edit mode
  (Change events, validation timing).

## 10. Addendum — 2026-12-18 XML/export gap pass

- Inspector rows now 338 (was 298); controls 1,976; preferences controls 69; 14 commands not
  previously listed (cmd_cancel, cmd_change_license, cmd_deactivate_license, cmd_manage_account,
  cmd_new_signal_cancel/ok, cmd_purchase_license, cmd_renew_support, cmd_restore_license,
  cmd_show_intro_video, cmd_splash_cancel, cmd_toggle_extmon_audio, cmd_toggle_time_remain,
  cmd_view_privacy_policy).
- Editable candidates per inspector tab (crop/resize/clean-aperture, color/primaries/matrix/
  transfer/range, exposure index 320-6400 for camera raw, audio channels/sample rate/language,
  subtitle encoding/timecode/language, flags fields) — full table in switch-xml-summary.md section 5.
- Export: codec lists H.264/MPEG-2/ProRes/AV1/WMV and LPCM/AAC-LC/MP2/WMA9; iTunes validation rules
  and package fields; no numeric defaults/option panels in XML (runtime-computed).
- HDR HLSL formulas observed (ST.2084, ARIB HLG, Reinhard, BT.2020->709, gamma 2.2) replace the
  earlier "BT.2390/2408" assumption; loudness BS1770-3/-1, scopes Luma/Vector/Component Parade.
- Hidden controls: External Preview Output Port (SWITCHWIN-5090), Preferred External Playout
  Division Mode (SWITCHWIN-4872); hidden AFD options; external preview AJA/BMD handshake inferred.

## 11. Addendum 2 — 2026-12-19 Switch CLR metadata pass (G5)

Evidence: `evidence/switch-managed-types.tsv` (5,139 types), `switch-managed-inspector.md`.

- CLR metadata parsed cleanly (5,139 TypeDefs; 10,106 methods; 15,864 fields; 25 properties;
  7,731 custom attributes; 443 TypeRefs). The CLR layer is a WPF host for the native DAK view
  toolkit, not an Inspector view-model: 72 managed classes wrap TextBox/ComboBox/CheckBox/
  Popup/ListView/Slider/etc. and hold a `DAK.DManagedWPtr<NativeType> mOwner` forwarding events to
  native DAK objects. Only 25 CLR properties exist (22 on DAK.DSysButton, 2 on ShimCanvas, 1 CRT)
  — no inspector field is a CLR property.
- Editability is native `DAK.DProperty` (208 B, 67 attributed methods): IsReadOnly,
  CanWriteReadOnly, IsCorrectType, Populated, MultipleValues, SetMultipleValues, typed Get/Set,
  SetSubValueByType, AddObserver, Key; containers DPropertyT<T>, DPropertyEnumT/ FourEnumT,
  DPropertyVectorT/VectorBaseT, DPropertyObjectT, DPropertyFn.
- Inspector wrappers identified (tag mapping inferred by name/base): DAK.DSysTextField,
  Switch.DUpsellTextField (text validators), Switch.DSysTimeCodeEntryField, DAK.DSysText/
  DSysPopup/DSysComboBox/DSysCheckbox/DSysRadioButton/DStepperPanel/DSysButton/DStepperPanel/
  DSysListView/ShimCanvas (TableView cells), DOSDisclosure, DSysSplitBarView, DSysPathPopup,
  DSliderPanel; edit host DAK.DEditorCanvasWpf, DEditor, DWindow (ShowEditorOverlay, EndEditing,
  EditorRedrawGuidelines), DWpfWin, DWpfCmdRouter, DRelayCommand, DWpfApp.
- Conflicts/analysis: no managed Inspector/Analysis/AnalysisDataController/ViewModel/ConflictButton
  types. `Switch.Conflict` is a 1,048 B native opaque record with 0 metadata methods, carried by
  DPropertyVectorT<Switch::Conflict> with four-valued MediaType enum property — confirms the
  analysis layer is fully native (SW-Q-04 decision unchanged).
- Preferences/Recent: DAK.DPreferencesWindow (5,768 B, Init/CreateContentView/
  Deserialize(DXml*)/Show/DidChangeProperty), DPreferences/DPreferencesXp, SAppPreferences
  (30,264 B); no key names in CLR metadata; Recent = DApplication.RecentList/ClearRecentList/
  RemoveItemFromRecentList. No format/export option lists or iTunes data in managed metadata.
- Next bounded decompilation targets: DAK.DProperty editability predicates (native callees),
  DSysTextField/DTextFieldXp validators, DPreferencesWindow::Deserialize, DDataController.
