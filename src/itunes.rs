//! Clean-room iTunes Store Package metadata + profile validator (SW-06).
//!
//! # Evidence basis
//!
//! Everything marked *documented* comes verbatim from
//! `cleanroom-spec/evidence/switch-export-analysis-gaps.md` §2 (SW-06):
//!
//! * **Profiles (§2.1)** — nine entries, tag 0..8: Music Video (NTSC) 0, Music Video (PAL) 1,
//!   Music Video (HD) 2, Television (NTSC) 3, Television (PAL) 4, Television (HD) 5,
//!   Film (NTSC) 6, Film (PAL) 7, Film (HD) 8.
//! * **Package fields (§2.1)** — Asset Type (`Feature` / `Preview`), Provider Name,
//!   Preview Territory, Metadata Language, Primary Asset Locale, Primary Asset Name.
//! * **Package name (§2.2)** — at least six characters, allowed literal
//!   `a-zA-Z0-9_`; the documented error text says "alphanumeric characters" while the
//!   allowed-character literal includes `_` (payload inconsistency kept as-is).
//! * **Territories (§2.3)** — `Worldwide (WW)` followed by ~245 ISO-style entries from
//!   `Andorra (AD)` to `Zimbabwe (ZW)`. The payload order is alpha-2 code order; the
//!   evidence does not reproduce the full payload list, so [`TERRITORIES`] is rebuilt from
//!   the public ISO 3166-1 alpha-2 set (249 codes + `WW`).
//! * **Validation messages (§2.4)** — all 69 quoted strings (2 summary strings +
//!   67 messages). Four messages are abbreviated with a leading `…:` in the evidence
//!   (the shared prefix is the preceding full sentence); [`RuleSpec::evidence_text`] keeps
//!   the evidence form and [`RuleSpec::message`] holds the expanded text. Two separate
//!   HD frame-rate list literals exist — "…or 29.97 fps (interlaced)." (7731264) and
//!   "…or 29.97 fps (interlaced or progressive)." (7732368) — and both are kept as
//!   distinct rules (`hd-fps-options`, `hd-fps-options-2`).
//!
//! # Derived (inferred) parts
//!
//! The payload stores the rule strings only; the **rule -> profile binding is code** and
//! is listed as unknown in the evidence (§6 item 7). This module encodes a transparent,
//! inferred binding in [`PROFILE_RULES`]:
//!
//! | Profile | Inferred binding |
//! |---|---|
//! | Music Video (NTSC/PAL) 0,1 | MPEG-2 PS, 4:2:0, BT.601, 640 wide, height <= 480, PAR 1:1, 23.976/24 progressive, 29.97 any, 16/24-bit audio, MPEG-1 Layer II stereo in the primary file, LPCM or MPEG-1 Layer II, no ProRes |
//! | Music Video (HD) 2 | 1920x1080, 25 progressive, 29.97 interlaced, 23.976/24/25 progressive + 29.97 interlaced, LPCM or MPEG-1 Layer II |
//! | Television (NTSC) 3 | 720 wide, 480/486 high, crop sum >= 6 when 486, DAR 4:3 or 16:9, MOV or MPEG-2 PS, MPEG-1 Layer II |
//! | Television (PAL) 4 | 720 wide*, 576 high, MOV 23.976/24/25 (25 interlaced or progressive), MPEG-2 PS 25 progressive and 23.976/24/25 progressive, MOV or MPEG-2 PS, MPEG-1 Layer II |
//! | Television (HD) 5 | 1920x1080 or 1280x720, BT.709, 23.976/24/25 progressive + 29.97 interlaced or progressive, MOV, MPEG-1 Layer II |
//! | Film (NTSC) 6 | 720 wide, 480/486 high, crop sum >= 6 when 486, DAR 4:3 or 16:9, MOV or MPEG-2 PS, Linear PCM |
//! | Film (PAL) 7 | 720 wide*, 576 high, MOV 23.976/24/25 (25 interlaced or progressive), MOV, Linear PCM |
//! | Film (HD) 8 | 1920x1080, BT.709, MOV, MOV 23.976/24/25 progressive, Linear PCM, video codec must be `%1$s` |
//!
//! \* The payload literal at 7731840 reads "The encoded video width must be **740**."
//! The constraint implemented for PAL SD is the standard PAL width **720** (paired with
//! the documented 576 height rule) so a real 720x576 PAL asset validates; the message text
//! is kept verbatim because it is documented. This is recorded as an observed payload
//! inconsistency, not a silent reinterpretation.
//!
//! Other derived choices (not literal payload text): severity levels, the exact wording of
//! package-field presence/format errors, the speaker-label order table for 6-channel tracks
//! (taken from the four orders in the documented message), the generic speaker-label
//! expectation for the first six mono tracks of 7/8-track layouts (`L, R, C, LFE, Lb, Rb`),
//! and treating "MPEG-1 Layer II stereo audio must be in the primary media file" as a
//! requirement that the primary file carries an MPEG-1 Layer II stereo track.
use serde_json::{json, Value};

use crate::analysis::Severity;

/// Documented allowed package-name character literal (§2.2), including `_`.
pub const PACKAGE_NAME_CHARSET: &str = "abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ1234567890_";
/// Minimum package-name length (§2.2).
pub const PACKAGE_NAME_MIN_LEN: usize = 6;
/// Documented package-name error text (§2.2, verbatim).
pub const PACKAGE_NAME_MESSAGE: &str =
    "Please choose a name that is at least six characters long and only contains alphanumeric characters.";
/// Default expected video codec for the Film (HD) `%1$s` rule (derived; package key
/// `required_video_codec` overrides it).
pub const DEFAULT_HD_FILM_VIDEO_CODEC: &str = "ProRes 422 HQ";
/// Source document for profiles, fields, name rules and validation strings.
pub const EVIDENCE_SOURCE: &str = "cleanroom-spec/evidence/switch-export-analysis-gaps.md §2 (SW-06)";

// ---------------------------------------------------------------------------
// Profiles
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFamily {
    MusicVideo,
    Television,
    Film,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Standard {
    Ntsc,
    Pal,
    Hd,
}

/// One of the nine documented validation profiles (§2.1).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ProfileSpec {
    pub tag: u8,
    pub name: &'static str,
    pub family: MediaFamily,
    pub standard: Standard,
}

/// Nine profiles, tags 0..8, names verbatim from `itunesvalidation.xml` (§2.1).
pub const PROFILES: [ProfileSpec; 9] = [
    ProfileSpec { tag: 0, name: "Music Video (NTSC)", family: MediaFamily::MusicVideo, standard: Standard::Ntsc },
    ProfileSpec { tag: 1, name: "Music Video (PAL)", family: MediaFamily::MusicVideo, standard: Standard::Pal },
    ProfileSpec { tag: 2, name: "Music Video (HD)", family: MediaFamily::MusicVideo, standard: Standard::Hd },
    ProfileSpec { tag: 3, name: "Television (NTSC)", family: MediaFamily::Television, standard: Standard::Ntsc },
    ProfileSpec { tag: 4, name: "Television (PAL)", family: MediaFamily::Television, standard: Standard::Pal },
    ProfileSpec { tag: 5, name: "Television (HD)", family: MediaFamily::Television, standard: Standard::Hd },
    ProfileSpec { tag: 6, name: "Film (NTSC)", family: MediaFamily::Film, standard: Standard::Ntsc },
    ProfileSpec { tag: 7, name: "Film (PAL)", family: MediaFamily::Film, standard: Standard::Pal },
    ProfileSpec { tag: 8, name: "Film (HD)", family: MediaFamily::Film, standard: Standard::Hd },
];

impl ProfileSpec {
    pub fn to_json(&self) -> Value {
        json!({ "tag": self.tag, "name": self.name })
    }
}

// ---------------------------------------------------------------------------
// Rule catalog (69 documented strings, §2.4)
// ---------------------------------------------------------------------------

/// One documented validation string with its stable rule id and provenance.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RuleSpec {
    /// Stable rule id used as [`Violation::id`] and in [`PROFILE_RULES`].
    pub id: &'static str,
    /// Message emitted by this validator (`%1$s`/`%1$d`/`%2$s` filled at runtime).
    /// Equals `evidence_text` except for the four `…:`-abbreviated payload strings,
    /// which are expanded with the documented shared prefix.
    pub message: &'static str,
    /// Literal text exactly as printed in the evidence file.
    pub evidence_text: &'static str,
    /// String offset in `the original executable` as listed in the evidence.
    pub offset: u32,
    /// Evidence group (`summary`, `presence`, `audio-basic`, `audio-skip`,
    /// `audio-limits`, `audio-layout`, `chapter-subtitle`, `music-video`, `hd-tv-film`).
    pub group: &'static str,
    /// Severity assigned by this validator (derived; all payload rows use a yellow
    /// warning icon in the validation view).
    pub severity: Severity,
    /// True when `message` expands an abbreviated `…:` evidence literal.
    pub expanded: bool,
}

/// All 69 validation strings documented in §2.4, ordered by `the original executable` offset.
pub const RULES: [RuleSpec; 69] = [
    RuleSpec { id: "summary-one-problem", message: "1 problem found.", evidence_text: "1 problem found.", offset: 7727392, group: "summary", severity: Severity::Info, expanded: false },
    RuleSpec { id: "summary-n-problems", message: "%1$d problems found.", evidence_text: "%1$d problems found.", offset: 7727416, group: "summary", severity: Severity::Info, expanded: false },
    RuleSpec { id: "must-have-video", message: "There must be video.", evidence_text: "There must be video.", offset: 7727440, group: "presence", severity: Severity::Error, expanded: false },
    RuleSpec { id: "must-have-audio", message: "There must be audio.", evidence_text: "There must be audio.", offset: 7727464, group: "presence", severity: Severity::Error, expanded: false },
    RuleSpec { id: "audio-min-48khz", message: "The audio in track %1$s must be at least 48kHz.", evidence_text: "The audio in track %1$s must be at least 48kHz.", offset: 7727488, group: "audio-basic", severity: Severity::Error, expanded: false },
    RuleSpec { id: "secondary-audio-skipped", message: "Some of the audio in track %1$s comes from a secondary file. The track will be skipped.", evidence_text: "Some of the audio in track %1$s comes from a secondary file. The track will be skipped.", offset: 7727536, group: "audio-skip", severity: Severity::Warning, expanded: false },
    RuleSpec { id: "multiple-files-audio-skipped", message: "The audio in track %1$s comes from multiple files. The track will be skipped.", evidence_text: "The audio in track %1$s comes from multiple files. The track will be skipped.", offset: 7727632, group: "audio-skip", severity: Severity::Warning, expanded: false },
    RuleSpec { id: "secondary-audio-not-processed", message: "Secondary audio files are copied, not processed. Track %1$s will not be changed.", evidence_text: "Secondary audio files are copied, not processed. Track %1$s will not be changed.", offset: 7727712, group: "audio-skip", severity: Severity::Warning, expanded: false },
    RuleSpec { id: "primary-must-contain-audio", message: "The primary media file must contain audio.", evidence_text: "The primary media file must contain audio.", offset: 7727800, group: "presence", severity: Severity::Error, expanded: false },
    RuleSpec { id: "max-8-audio-tracks", message: "There are %1$d audio tracks in the primary file. The maximum allowed per file is 8.", evidence_text: "There are %1$d audio tracks in the primary file. The maximum allowed per file is 8.", offset: 7727856, group: "audio-limits", severity: Severity::Error, expanded: false },
    RuleSpec { id: "max-8-audio-channels", message: "There are %1$d audio channels in the primary file. The maximum allowed per file is 8.", evidence_text: "There are %1$d audio channels in the primary file. The maximum allowed per file is 8.", offset: 7727952, group: "audio-limits", severity: Severity::Error, expanded: false },
    RuleSpec { id: "stereo-arrangement-lr", message: "In track %1$s, the audio channel arrangement for stereo should be L, R.", evidence_text: "In track %1$s, the audio channel arrangement for stereo should be L, R.", offset: 7728048, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "one-track-two-channels", message: "For a file with one audio track, that track must contain exactly 2 channels (L, R).", evidence_text: "For a file with one audio track, that track must contain exactly 2 channels (L, R).", offset: 7728128, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "no-first-audio-track", message: "Unable to get first audio track for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted.", evidence_text: "Unable to get first audio track for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted.", offset: 7728224, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "speaker-label-left", message: "The speaker label for the audio channel in track '%1$s' should be: Left.", evidence_text: "The speaker label for the audio channel in track '%1$s' should be: Left.", offset: 7728368, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "speaker-label-right", message: "The speaker label for the audio channel in track '%1$s' should be: Right.", evidence_text: "…: Right.", offset: 7728448, group: "audio-layout", severity: Severity::Error, expanded: true },
    RuleSpec { id: "speaker-labels-51", message: "The speaker labels for the audio channels in track '%1$s' should be: L, R, C, LFE, Lb, Rb.", evidence_text: "The speaker labels for the audio channels in track '%1$s' should be: L, R, C, LFE, Lb, Rb.", offset: 7728528, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "speaker-labels-lt-rt", message: "The speaker labels for the audio channels in track '%1$s' should be: Lt, Rt.", evidence_text: "…: Lt, Rt.", offset: 7728624, group: "audio-layout", severity: Severity::Error, expanded: true },
    RuleSpec { id: "two-track-config", message: "For a two-track audio configuration, there should be either 1 channel per track, or 6 channels in the first track and 2 channels in the second.", evidence_text: "For a two-track audio configuration, there should be either 1 channel per track, or 6 channels in the first track and 2 channels in the second.", offset: 7728704, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "no-audio-tracks", message: "Unable to get audio tracks for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted.", evidence_text: "Unable to get audio tracks for iTunes Store Package validation. Audio track, channel, and speaker arrangement test aborted.", offset: 7728848, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "three-track-config", message: "For a three-track audio configuration, there should be 6 channels in the first track, and 1 channel in each of the second and third tracks.", evidence_text: "For a three-track audio configuration, there should be 6 channels in the first track, and 1 channel in each of the second and third tracks.", offset: 7728976, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "speaker-label-left-total", message: "The speaker label for the audio channel in track '%1$s' should be: Left Total.", evidence_text: "…: Left Total.", offset: 7729120, group: "audio-layout", severity: Severity::Error, expanded: true },
    RuleSpec { id: "speaker-label-right-total", message: "The speaker label for the audio channel in track '%1$s' should be: Right Total.", evidence_text: "…: Right Total.", offset: 7729200, group: "audio-layout", severity: Severity::Error, expanded: true },
    RuleSpec { id: "speaker-labels-51-orders", message: "The speaker labels for the audio channels in track '%1$s' should be one of the following: L, R, C, LFE, Lb, Rb; L, R, Lb, Rb, C, LFE; L, C, R, Lb, Rb, LFE; C, L, R, Lb, Rb, LFE.", evidence_text: "The speaker labels for the audio channels in track '%1$s' should be one of the following: L, R, C, LFE, Lb, Rb; L, R, Lb, Rb, C, LFE; L, C, R, Lb, Rb, LFE; C, L, R, Lb, Rb, LFE.", offset: 7729280, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "seven-track-config", message: "For a seven-track audio configuration, the first 6 tracks should have 1 channel, and the last track should have 2 channels.", evidence_text: "For a seven-track audio configuration, the first 6 tracks should have 1 channel, and the last track should have 2 channels.", offset: 7729472, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "speaker-label-generic", message: "The speaker label for the audio channel in track '%1$s' should be: %2$s.", evidence_text: "The speaker label for the audio channel in track '%1$s' should be: %2$s.", offset: 7729600, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "seven-track-last-two-channels", message: "The last track of a seven-track audio configuration should have 2 channels.", evidence_text: "The last track of a seven-track audio configuration should have 2 channels.", offset: 7729680, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "eight-track-first-six", message: "For an eight-track audio configuration, the first 6 tracks should have 1 channel.", evidence_text: "For an eight-track audio configuration, the first 6 tracks should have 1 channel.", offset: 7729760, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "eight-track-last-two", message: "The last 2 tracks of an eight-track audio configuration should have 1 channel each.", evidence_text: "The last 2 tracks of an eight-track audio configuration should have 1 channel each.", offset: 7729856, group: "audio-layout", severity: Severity::Error, expanded: false },
    RuleSpec { id: "audio-track-count-options", message: "The number of audio tracks does not match one of the six supported options (1, 2, 3, 7, 8).", evidence_text: "The number of audio tracks does not match one of the six supported options (1, 2, 3, 7, 8).", offset: 7729952, group: "audio-limits", severity: Severity::Error, expanded: false },
    RuleSpec { id: "trimmed-chapter", message: "The chapter titled '%1$s' starts at a frame (%2$s) that has been trimmed off.", evidence_text: "The chapter titled '%1$s' starts at a frame (%2$s) that has been trimmed off.", offset: 7730048, group: "chapter-subtitle", severity: Severity::Warning, expanded: false },
    RuleSpec { id: "subtitle-format-scc-itt", message: "The %1$s subtitle format is not supported. Use SCC or ITT instead.", evidence_text: "The %1$s subtitle format is not supported. Use SCC or ITT instead.", offset: 7730128, group: "chapter-subtitle", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-container-mpeg2-ps", message: "The container type must be MPEG-2 Program Stream.", evidence_text: "The container type must be MPEG-2 Program Stream.", offset: 7730200, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-chroma-420", message: "The chroma subsampling must be 4:2:0.", evidence_text: "The chroma subsampling must be 4:2:0.", offset: 7730256, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-colorspace-bt601", message: "The colorspace must be BT.601.", evidence_text: "The colorspace must be BT.601.", offset: 7730296, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-width-640", message: "The encoded video width must be 640.", evidence_text: "The encoded video width must be 640.", offset: 7730328, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-height-max-480", message: "The encoded video height must not exceed 480.", evidence_text: "The encoded video height must not exceed 480.", offset: 7730368, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-par-1-1", message: "The pixel aspect ratio (PAR) must be 1:1 (square pixels).", evidence_text: "The pixel aspect ratio (PAR) must be 1:1 (square pixels).", offset: 7730416, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "fps-23976-progressive", message: "Video with a frame rate of 23.976 fps must be progressive.", evidence_text: "Video with a frame rate of 23.976 fps must be progressive.", offset: 7730480, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "fps-24-progressive", message: "Video with a frame rate of 24 fps must be progressive.", evidence_text: "Video with a frame rate of 24 fps must be progressive.", offset: 7730544, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-fps-options", message: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), or 29.97 fps (interlaced or progressive).", evidence_text: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), or 29.97 fps (interlaced or progressive).", offset: 7730608, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "audio-bit-depth-16-24", message: "The audio in track %1$s must be either 16-bit or 24-bit.", evidence_text: "The audio in track %1$s must be either 16-bit or 24-bit.", offset: 7730736, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-mp2-stereo-primary", message: "MPEG-1 Layer II stereo audio must be in the primary media file.", evidence_text: "MPEG-1 Layer II stereo audio must be in the primary media file.", offset: 7730800, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-audio-codec-lpcm-or-mp2", message: "The audio codec for track %1$s must be either Linear PCM or MPEG-1 Layer II.", evidence_text: "The audio codec for track %1$s must be either Linear PCM or MPEG-1 Layer II.", offset: 7730864, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mv-no-prores", message: "Switch does not currently support ProRes in an MPEG-2 Program Stream, which is required for this profile.", evidence_text: "Switch does not currently support ProRes in an MPEG-2 Program Stream, which is required for this profile.", offset: 7730944, group: "music-video", severity: Severity::Error, expanded: false },
    RuleSpec { id: "width-1920", message: "The encoded video width must be 1920.", evidence_text: "The encoded video width must be 1920.", offset: 7731056, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "height-1080", message: "The encoded video height must be 1080.", evidence_text: "The encoded video height must be 1080.", offset: 7731096, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "fps-25-progressive", message: "Video with a frame rate of 25 fps must be progressive.", evidence_text: "Video with a frame rate of 25 fps must be progressive.", offset: 7731136, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "fps-2997-interlaced", message: "Video with a frame rate of 29.97 fps must be interlaced.", evidence_text: "Video with a frame rate of 29.97 fps must be interlaced.", offset: 7731192, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "hd-fps-options", message: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced).", evidence_text: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced).", offset: 7731264, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "width-720", message: "The encoded video width must be 720.", evidence_text: "The encoded video width must be 720.", offset: 7731400, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "ntsc-486-crop", message: "The sum of the crop top and bottom for a video with height 486 must be at least 6.", evidence_text: "The sum of the crop top and bottom for a video with height 486 must be at least 6.", offset: 7731440, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "height-480-486", message: "The encoded video height must be 480 or 486.", evidence_text: "The encoded video height must be 480 or 486.", offset: 7731528, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "dar-4-3-16-9", message: "The display aspect ratio (DAR) must be either 4:3 or 16:9.", evidence_text: "The display aspect ratio (DAR) must be either 4:3 or 16:9.", offset: 7731576, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "audio-codec-lpcm", message: "The audio codec for track %1$s must be Linear PCM.", evidence_text: "The audio codec for track %1$s must be Linear PCM.", offset: 7731640, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "audio-codec-mp2", message: "The audio codec for track %1$s must be MPEG-1 Layer II.", evidence_text: "The audio codec for track %1$s must be MPEG-1 Layer II.", offset: 7731696, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "container-mov-or-mpeg2ps", message: "The container type must be either QuickTime MOV or MPEG-2 Program Stream.", evidence_text: "The container type must be either QuickTime MOV or MPEG-2 Program Stream.", offset: 7731760, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "pal-width-740", message: "The encoded video width must be 740.", evidence_text: "The encoded video width must be 740.", offset: 7731840, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "pal-height-576", message: "The encoded video height must be 576.", evidence_text: "The encoded video height must be 576.", offset: 7731880, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mov-fps-sd-options", message: "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (interlaced or progressive).", evidence_text: "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (interlaced or progressive).", offset: 7731920, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "ps-25-progressive", message: "Video with a frame rate of 25 fps in MPEG-2 PS must be progressive.", evidence_text: "Video with a frame rate of 25 fps in MPEG-2 PS must be progressive.", offset: 7732064, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "ps-fps-sd-options", message: "The video frame rate in MPEG-2 PS must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive).", evidence_text: "The video frame rate in MPEG-2 PS must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive).", offset: 7732144, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "dims-1920-720", message: "The encoded video dimensions must be 1920 x 1080 or 1280 x 720.", evidence_text: "The encoded video dimensions must be 1920 x 1080 or 1280 x 720.", offset: 7732272, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "colorspace-bt709", message: "The colorspace must be BT.709.", evidence_text: "The colorspace must be BT.709.", offset: 7732336, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "hd-fps-options-2", message: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced or progressive).", evidence_text: "The video frame rate must be either 23.976 fps (progressive), 24 fps (progressive), 25 fps (progressive), or 29.97 fps (interlaced or progressive).", offset: 7732368, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "container-mov", message: "The container type must be MOV.", evidence_text: "The container type must be MOV.", offset: 7732520, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "mov-fps-hd-options", message: "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive).", evidence_text: "The video frame rate in MOV must be either 23.976 fps (progressive), 24 fps (progressive), or 25 fps (progressive).", offset: 7732560, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "dims-1920-1080", message: "The encoded video dimensions must be 1920 x 1080.", evidence_text: "The encoded video dimensions must be 1920 x 1080.", offset: 7732680, group: "hd-tv-film", severity: Severity::Error, expanded: false },
    RuleSpec { id: "video-codec-must-be", message: "The video codec must be %1$s.", evidence_text: "The video codec must be %1$s.", offset: 7732736, group: "hd-tv-film", severity: Severity::Error, expanded: false },
];

/// Look up a documented rule by id.
pub fn rule(id: &str) -> Option<&'static RuleSpec> {
    RULES.iter().find(|r| r.id == id)
}

/// Inferred profile -> rule-id binding. Index = profile tag 0..8. The payload does not
/// encode this mapping (evidence §6 item 7); see the module docs for the reasoning.
pub const PROFILE_RULES: [&[&str]; 9] = [
    // 0 Music Video (NTSC) — music-video group (offsets 7730200-7730944)
    &[
        "mv-container-mpeg2-ps", "mv-chroma-420", "mv-colorspace-bt601", "mv-width-640",
        "mv-height-max-480", "mv-par-1-1", "fps-23976-progressive", "fps-24-progressive",
        "mv-fps-options", "audio-bit-depth-16-24", "mv-mp2-stereo-primary",
        "mv-audio-codec-lpcm-or-mp2", "mv-no-prores",
    ],
    // 1 Music Video (PAL) — evidence groups NTSC/PAL music video together; no separate
    // PAL music-video strings exist in the payload.
    &[
        "mv-container-mpeg2-ps", "mv-chroma-420", "mv-colorspace-bt601", "mv-width-640",
        "mv-height-max-480", "mv-par-1-1", "fps-23976-progressive", "fps-24-progressive",
        "mv-fps-options", "audio-bit-depth-16-24", "mv-mp2-stereo-primary",
        "mv-audio-codec-lpcm-or-mp2", "mv-no-prores",
    ],
    // 2 Music Video (HD) — 1920x1080 block at offsets 7731056-7731264. The original
    // unconditionally emits mv-no-prores once a primary video exists (so this profile can
    // never pass); kept for parity, see validate_profile_media.
    &[
        "width-1920", "height-1080", "fps-25-progressive", "fps-2997-interlaced",
        "hd-fps-options", "mv-audio-codec-lpcm-or-mp2", "mv-no-prores",
    ],
    // 3 Television (NTSC) — 720-line / 480-486 / DAR block + MOV-or-PS + MPEG-1 Layer II
    &[
        "width-720", "ntsc-486-crop", "height-480-486", "dar-4-3-16-9",
        "container-mov-or-mpeg2ps", "audio-codec-mp2",
    ],
    // 4 Television (PAL) — 740(literal)/576 + MOV/PS frame-rate rules + MOV-or-PS + MP2
    &[
        "pal-width-740", "pal-height-576", "mov-fps-sd-options", "ps-25-progressive",
        "ps-fps-sd-options", "container-mov-or-mpeg2ps", "audio-codec-mp2",
    ],
    // 5 Television (HD) — HD dimensions (1920x1080 or 1280x720), BT.709, MOV, MP2
    &[
        "dims-1920-720", "colorspace-bt709", "hd-fps-options-2", "container-mov",
        "audio-codec-mp2",
    ],
    // 6 Film (NTSC)
    &[
        "width-720", "ntsc-486-crop", "height-480-486", "dar-4-3-16-9",
        "container-mov-or-mpeg2ps", "audio-codec-lpcm",
    ],
    // 7 Film (PAL)
    &[
        "pal-width-740", "pal-height-576", "mov-fps-sd-options", "ps-25-progressive",
        "ps-fps-sd-options", "container-mov", "audio-codec-lpcm",
    ],
    // 8 Film (HD)
    &[
        "dims-1920-1080", "colorspace-bt709", "container-mov", "mov-fps-hd-options",
        "audio-codec-lpcm", "video-codec-must-be",
    ],
];

/// Rules bound to a profile tag (0..8), or `None` for an unknown tag.
pub fn rules_for_profile(tag: u8) -> Option<&'static [&'static str]> {
    PROFILE_RULES.get(tag as usize).copied()
}

// ---------------------------------------------------------------------------
// Territories
// ---------------------------------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Territory {
    pub code: &'static str,
    pub name: &'static str,
}

impl Territory {
    /// "Worldwide (WW)" style label used by the Preview Territory combo box.
    pub fn label(&self) -> String {
        format!("{} ({})", self.name, self.code)
    }
}

/// `Worldwide (WW)` followed by 249 ISO 3166-1 alpha-2 entries in code order
/// (`Andorra (AD)` .. `Zimbabwe (ZW)`), matching the documented shape and count (~245).
pub const TERRITORIES: [Territory; 250] = [
    Territory { code: "WW", name: "Worldwide" },
    Territory { code: "AD", name: "Andorra" },
    Territory { code: "AE", name: "United Arab Emirates" },
    Territory { code: "AF", name: "Afghanistan" },
    Territory { code: "AG", name: "Antigua and Barbuda" },
    Territory { code: "AI", name: "Anguilla" },
    Territory { code: "AL", name: "Albania" },
    Territory { code: "AM", name: "Armenia" },
    Territory { code: "AO", name: "Angola" },
    Territory { code: "AQ", name: "Antarctica" },
    Territory { code: "AR", name: "Argentina" },
    Territory { code: "AS", name: "American Samoa" },
    Territory { code: "AT", name: "Austria" },
    Territory { code: "AU", name: "Australia" },
    Territory { code: "AW", name: "Aruba" },
    Territory { code: "AX", name: "Aland Islands" },
    Territory { code: "AZ", name: "Azerbaijan" },
    Territory { code: "BA", name: "Bosnia and Herzegovina" },
    Territory { code: "BB", name: "Barbados" },
    Territory { code: "BD", name: "Bangladesh" },
    Territory { code: "BE", name: "Belgium" },
    Territory { code: "BF", name: "Burkina Faso" },
    Territory { code: "BG", name: "Bulgaria" },
    Territory { code: "BH", name: "Bahrain" },
    Territory { code: "BI", name: "Burundi" },
    Territory { code: "BJ", name: "Benin" },
    Territory { code: "BL", name: "Saint Barthelemy" },
    Territory { code: "BM", name: "Bermuda" },
    Territory { code: "BN", name: "Brunei Darussalam" },
    Territory { code: "BO", name: "Bolivia" },
    Territory { code: "BQ", name: "Bonaire, Sint Eustatius and Saba" },
    Territory { code: "BR", name: "Brazil" },
    Territory { code: "BS", name: "Bahamas" },
    Territory { code: "BT", name: "Bhutan" },
    Territory { code: "BV", name: "Bouvet Island" },
    Territory { code: "BW", name: "Botswana" },
    Territory { code: "BY", name: "Belarus" },
    Territory { code: "BZ", name: "Belize" },
    Territory { code: "CA", name: "Canada" },
    Territory { code: "CC", name: "Cocos (Keeling) Islands" },
    Territory { code: "CD", name: "Congo, Democratic Republic of the" },
    Territory { code: "CF", name: "Central African Republic" },
    Territory { code: "CG", name: "Congo" },
    Territory { code: "CH", name: "Switzerland" },
    Territory { code: "CI", name: "Cote d'Ivoire" },
    Territory { code: "CK", name: "Cook Islands" },
    Territory { code: "CL", name: "Chile" },
    Territory { code: "CM", name: "Cameroon" },
    Territory { code: "CN", name: "China" },
    Territory { code: "CO", name: "Colombia" },
    Territory { code: "CR", name: "Costa Rica" },
    Territory { code: "CU", name: "Cuba" },
    Territory { code: "CV", name: "Cabo Verde" },
    Territory { code: "CW", name: "Curacao" },
    Territory { code: "CX", name: "Christmas Island" },
    Territory { code: "CY", name: "Cyprus" },
    Territory { code: "CZ", name: "Czech Republic" },
    Territory { code: "DE", name: "Germany" },
    Territory { code: "DJ", name: "Djibouti" },
    Territory { code: "DK", name: "Denmark" },
    Territory { code: "DM", name: "Dominica" },
    Territory { code: "DO", name: "Dominican Republic" },
    Territory { code: "DZ", name: "Algeria" },
    Territory { code: "EC", name: "Ecuador" },
    Territory { code: "EE", name: "Estonia" },
    Territory { code: "EG", name: "Egypt" },
    Territory { code: "EH", name: "Western Sahara" },
    Territory { code: "ER", name: "Eritrea" },
    Territory { code: "ES", name: "Spain" },
    Territory { code: "ET", name: "Ethiopia" },
    Territory { code: "FI", name: "Finland" },
    Territory { code: "FJ", name: "Fiji" },
    Territory { code: "FK", name: "Falkland Islands (Malvinas)" },
    Territory { code: "FM", name: "Micronesia, Federated States of" },
    Territory { code: "FO", name: "Faroe Islands" },
    Territory { code: "FR", name: "France" },
    Territory { code: "GA", name: "Gabon" },
    Territory { code: "GB", name: "United Kingdom" },
    Territory { code: "GD", name: "Grenada" },
    Territory { code: "GE", name: "Georgia" },
    Territory { code: "GF", name: "French Guiana" },
    Territory { code: "GG", name: "Guernsey" },
    Territory { code: "GH", name: "Ghana" },
    Territory { code: "GI", name: "Gibraltar" },
    Territory { code: "GL", name: "Greenland" },
    Territory { code: "GM", name: "Gambia" },
    Territory { code: "GN", name: "Guinea" },
    Territory { code: "GP", name: "Guadeloupe" },
    Territory { code: "GQ", name: "Equatorial Guinea" },
    Territory { code: "GR", name: "Greece" },
    Territory { code: "GS", name: "South Georgia and the South Sandwich Islands" },
    Territory { code: "GT", name: "Guatemala" },
    Territory { code: "GU", name: "Guam" },
    Territory { code: "GW", name: "Guinea-Bissau" },
    Territory { code: "GY", name: "Guyana" },
    Territory { code: "HK", name: "Hong Kong" },
    Territory { code: "HM", name: "Heard Island and McDonald Islands" },
    Territory { code: "HN", name: "Honduras" },
    Territory { code: "HR", name: "Croatia" },
    Territory { code: "HT", name: "Haiti" },
    Territory { code: "HU", name: "Hungary" },
    Territory { code: "ID", name: "Indonesia" },
    Territory { code: "IE", name: "Ireland" },
    Territory { code: "IL", name: "Israel" },
    Territory { code: "IM", name: "Isle of Man" },
    Territory { code: "IN", name: "India" },
    Territory { code: "IO", name: "British Indian Ocean Territory" },
    Territory { code: "IQ", name: "Iraq" },
    Territory { code: "IR", name: "Iran, Islamic Republic of" },
    Territory { code: "IS", name: "Iceland" },
    Territory { code: "IT", name: "Italy" },
    Territory { code: "JE", name: "Jersey" },
    Territory { code: "JM", name: "Jamaica" },
    Territory { code: "JO", name: "Jordan" },
    Territory { code: "JP", name: "Japan" },
    Territory { code: "KE", name: "Kenya" },
    Territory { code: "KG", name: "Kyrgyzstan" },
    Territory { code: "KH", name: "Cambodia" },
    Territory { code: "KI", name: "Kiribati" },
    Territory { code: "KM", name: "Comoros" },
    Territory { code: "KN", name: "Saint Kitts and Nevis" },
    Territory { code: "KP", name: "Korea, Democratic People's Republic of" },
    Territory { code: "KR", name: "Korea, Republic of" },
    Territory { code: "KW", name: "Kuwait" },
    Territory { code: "KY", name: "Cayman Islands" },
    Territory { code: "KZ", name: "Kazakhstan" },
    Territory { code: "LA", name: "Lao People's Democratic Republic" },
    Territory { code: "LB", name: "Lebanon" },
    Territory { code: "LC", name: "Saint Lucia" },
    Territory { code: "LI", name: "Liechtenstein" },
    Territory { code: "LK", name: "Sri Lanka" },
    Territory { code: "LR", name: "Liberia" },
    Territory { code: "LS", name: "Lesotho" },
    Territory { code: "LT", name: "Lithuania" },
    Territory { code: "LU", name: "Luxembourg" },
    Territory { code: "LV", name: "Latvia" },
    Territory { code: "LY", name: "Libya" },
    Territory { code: "MA", name: "Morocco" },
    Territory { code: "MC", name: "Monaco" },
    Territory { code: "MD", name: "Moldova, Republic of" },
    Territory { code: "ME", name: "Montenegro" },
    Territory { code: "MF", name: "Saint Martin (French part)" },
    Territory { code: "MG", name: "Madagascar" },
    Territory { code: "MH", name: "Marshall Islands" },
    Territory { code: "MK", name: "North Macedonia" },
    Territory { code: "ML", name: "Mali" },
    Territory { code: "MM", name: "Myanmar" },
    Territory { code: "MN", name: "Mongolia" },
    Territory { code: "MO", name: "Macao" },
    Territory { code: "MP", name: "Northern Mariana Islands" },
    Territory { code: "MQ", name: "Martinique" },
    Territory { code: "MR", name: "Mauritania" },
    Territory { code: "MS", name: "Montserrat" },
    Territory { code: "MT", name: "Malta" },
    Territory { code: "MU", name: "Mauritius" },
    Territory { code: "MV", name: "Maldives" },
    Territory { code: "MW", name: "Malawi" },
    Territory { code: "MX", name: "Mexico" },
    Territory { code: "MY", name: "Malaysia" },
    Territory { code: "MZ", name: "Mozambique" },
    Territory { code: "NA", name: "Namibia" },
    Territory { code: "NC", name: "New Caledonia" },
    Territory { code: "NE", name: "Niger" },
    Territory { code: "NF", name: "Norfolk Island" },
    Territory { code: "NG", name: "Nigeria" },
    Territory { code: "NI", name: "Nicaragua" },
    Territory { code: "NL", name: "Netherlands" },
    Territory { code: "NO", name: "Norway" },
    Territory { code: "NP", name: "Nepal" },
    Territory { code: "NR", name: "Nauru" },
    Territory { code: "NU", name: "Niue" },
    Territory { code: "NZ", name: "New Zealand" },
    Territory { code: "OM", name: "Oman" },
    Territory { code: "PA", name: "Panama" },
    Territory { code: "PE", name: "Peru" },
    Territory { code: "PF", name: "French Polynesia" },
    Territory { code: "PG", name: "Papua New Guinea" },
    Territory { code: "PH", name: "Philippines" },
    Territory { code: "PK", name: "Pakistan" },
    Territory { code: "PL", name: "Poland" },
    Territory { code: "PM", name: "Saint Pierre and Miquelon" },
    Territory { code: "PN", name: "Pitcairn" },
    Territory { code: "PR", name: "Puerto Rico" },
    Territory { code: "PS", name: "Palestine, State of" },
    Territory { code: "PT", name: "Portugal" },
    Territory { code: "PW", name: "Palau" },
    Territory { code: "PY", name: "Paraguay" },
    Territory { code: "QA", name: "Qatar" },
    Territory { code: "RE", name: "Reunion" },
    Territory { code: "RO", name: "Romania" },
    Territory { code: "RS", name: "Serbia" },
    Territory { code: "RU", name: "Russian Federation" },
    Territory { code: "RW", name: "Rwanda" },
    Territory { code: "SA", name: "Saudi Arabia" },
    Territory { code: "SB", name: "Solomon Islands" },
    Territory { code: "SC", name: "Seychelles" },
    Territory { code: "SD", name: "Sudan" },
    Territory { code: "SE", name: "Sweden" },
    Territory { code: "SG", name: "Singapore" },
    Territory { code: "SH", name: "Saint Helena, Ascension and Tristan da Cunha" },
    Territory { code: "SI", name: "Slovenia" },
    Territory { code: "SJ", name: "Svalbard and Jan Mayen" },
    Territory { code: "SK", name: "Slovakia" },
    Territory { code: "SL", name: "Sierra Leone" },
    Territory { code: "SM", name: "San Marino" },
    Territory { code: "SN", name: "Senegal" },
    Territory { code: "SO", name: "Somalia" },
    Territory { code: "SR", name: "Suriname" },
    Territory { code: "SS", name: "South Sudan" },
    Territory { code: "ST", name: "Sao Tome and Principe" },
    Territory { code: "SV", name: "El Salvador" },
    Territory { code: "SX", name: "Sint Maarten (Dutch part)" },
    Territory { code: "SY", name: "Syrian Arab Republic" },
    Territory { code: "SZ", name: "Eswatini" },
    Territory { code: "TC", name: "Turks and Caicos Islands" },
    Territory { code: "TD", name: "Chad" },
    Territory { code: "TF", name: "French Southern Territories" },
    Territory { code: "TG", name: "Togo" },
    Territory { code: "TH", name: "Thailand" },
    Territory { code: "TJ", name: "Tajikistan" },
    Territory { code: "TK", name: "Tokelau" },
    Territory { code: "TL", name: "Timor-Leste" },
    Territory { code: "TM", name: "Turkmenistan" },
    Territory { code: "TN", name: "Tunisia" },
    Territory { code: "TO", name: "Tonga" },
    Territory { code: "TR", name: "Turkiye" },
    Territory { code: "TT", name: "Trinidad and Tobago" },
    Territory { code: "TV", name: "Tuvalu" },
    Territory { code: "TW", name: "Taiwan" },
    Territory { code: "TZ", name: "Tanzania, United Republic of" },
    Territory { code: "UA", name: "Ukraine" },
    Territory { code: "UG", name: "Uganda" },
    Territory { code: "UM", name: "United States Minor Outlying Islands" },
    Territory { code: "US", name: "United States" },
    Territory { code: "UY", name: "Uruguay" },
    Territory { code: "UZ", name: "Uzbekistan" },
    Territory { code: "VA", name: "Holy See (Vatican City State)" },
    Territory { code: "VC", name: "Saint Vincent and the Grenadines" },
    Territory { code: "VE", name: "Venezuela" },
    Territory { code: "VG", name: "Virgin Islands, British" },
    Territory { code: "VI", name: "Virgin Islands, U.S." },
    Territory { code: "VN", name: "Viet Nam" },
    Territory { code: "VU", name: "Vanuatu" },
    Territory { code: "WF", name: "Wallis and Futuna" },
    Territory { code: "WS", name: "Samoa" },
    Territory { code: "YE", name: "Yemen" },
    Territory { code: "YT", name: "Mayotte" },
    Territory { code: "ZA", name: "South Africa" },
    Territory { code: "ZM", name: "Zambia" },
    Territory { code: "ZW", name: "Zimbabwe" },
];

/// True when `input` names a known territory: "Worldwide (WW)", a 2-letter alpha-2 code,
/// or a full name from [`TERRITORIES`] (case-insensitive).
pub fn resolve_territory(input: &str) -> Option<&'static Territory> {
    let s = input.trim();
    if s.is_empty() {
        return None;
    }
    if let Some(open) = s.rfind('(') {
        if s.ends_with(')') {
            let code = s[open + 1..s.len() - 1].trim().to_ascii_uppercase();
            if let Some(t) = TERRITORIES.iter().find(|t| t.code == code) {
                return Some(t);
            }
        }
    }
    if s.len() == 2 && s.bytes().all(|b| b.is_ascii_alphabetic()) {
        let code = s.to_ascii_uppercase();
        return TERRITORIES.iter().find(|t| t.code == code);
    }
    let lower = s.to_ascii_lowercase();
    TERRITORIES.iter().find(|t| t.name.to_ascii_lowercase() == lower)
}

// ---------------------------------------------------------------------------
// Inputs: package JSON + media summary
// ---------------------------------------------------------------------------

/// One finding from package validation. `severity` reuses the analysis severity enum.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Violation {
    pub id: &'static str,
    pub severity: Severity,
    pub message: String,
}

impl Violation {
    /// JSON row shape: `{ "id": ..., "severity": ..., "message": ... }`.
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "severity": self.severity.as_str(),
            "message": self.message,
        })
    }
}

/// Scan order of the video essence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScanOrder {
    Progressive,
    Interlaced,
}

/// Audio track summary used by the validator.
#[derive(Debug, Clone, PartialEq)]
pub struct AudioTrackSummary {
    /// Track label substituted for `%1$s` (1-based track number as text).
    pub label: String,
    /// Channel count; `None` = channel info unavailable (aborts layout tests).
    pub channels: Option<usize>,
    pub sample_rate: Option<u32>,
    pub bit_depth: Option<u16>,
    /// "Linear PCM", "MPEG-1 Layer II", "AAC", ...
    pub codec: Option<String>,
    /// Speaker labels in channel order: "L", "R", "C", "LFE", "Lb", "Rb", "Lt", "Rt"
    /// (full names such as "Left" / "Left Total" are accepted too).
    pub speaker_labels: Option<Vec<String>>,
    /// Track belongs to the primary media file (default `true`).
    pub in_primary_file: bool,
    /// "Some of the audio in track %1$s comes from a secondary file."
    pub source_secondary: bool,
    /// "The audio in track %1$s comes from multiple files."
    pub multiple_files: bool,
}

impl Default for AudioTrackSummary {
    fn default() -> Self {
        Self {
            label: String::new(),
            channels: None,
            sample_rate: None,
            bit_depth: None,
            codec: None,
            speaker_labels: None,
            in_primary_file: true,
            source_secondary: false,
            multiple_files: false,
        }
    }
}

impl AudioTrackSummary {
    /// Primary-file track with a known channel count.
    pub fn new(label: &str, channels: usize) -> Self {
        Self { label: label.to_string(), channels: Some(channels), ..Default::default() }
    }
    /// 48 kHz Linear PCM track in the primary file.
    pub fn lpcm_48k(label: &str, channels: usize, bit_depth: u16) -> Self {
        Self::new(label, channels)
            .with_sample_rate(48_000)
            .with_codec("Linear PCM")
            .with_bit_depth(bit_depth)
    }
    /// 48 kHz MPEG-1 Layer II track in the primary file.
    pub fn mp2_48k(label: &str, channels: usize, bit_depth: u16) -> Self {
        Self::new(label, channels)
            .with_sample_rate(48_000)
            .with_codec("MPEG-1 Layer II")
            .with_bit_depth(bit_depth)
    }
    pub fn with_sample_rate(mut self, rate: u32) -> Self {
        self.sample_rate = Some(rate);
        self
    }
    pub fn with_codec(mut self, codec: &str) -> Self {
        self.codec = Some(codec.to_string());
        self
    }
    pub fn with_bit_depth(mut self, bits: u16) -> Self {
        self.bit_depth = Some(bits);
        self
    }
    pub fn with_labels(mut self, labels: &[&str]) -> Self {
        self.speaker_labels = Some(labels.iter().map(|s| s.to_string()).collect());
        self
    }
    pub fn without_channel_info(mut self) -> Self {
        self.channels = None;
        self
    }
    /// Place the track in a secondary audio file (copied, not processed).
    pub fn secondary(mut self) -> Self {
        self.in_primary_file = false;
        self
    }
    /// Mark the track as partly coming from a secondary file (track is skipped).
    pub fn with_source_secondary(mut self) -> Self {
        self.source_secondary = true;
        self
    }
    /// Mark the track as coming from multiple files (track is skipped).
    pub fn with_multiple_files(mut self) -> Self {
        self.multiple_files = true;
        self
    }
}

/// Subtitle summary: only the format matters for the SCC/ITT rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SubtitleSummary {
    pub format: String,
    pub title: Option<String>,
}

/// Chapter summary: `trimmed_off` chapters trigger the trimmed-chapter rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChapterSummary {
    pub title: String,
    pub start_frame: Option<u64>,
    pub trimmed_off: bool,
}

/// Container/essence facts the validator checks against the selected profile.
/// Every `Option` left `None` is treated as "not reported" and its rule is skipped.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct MediaSummary {
    /// "MPEG-2 Program Stream", "QuickTime MOV", "MOV", "MP4", ...
    pub container: Option<String>,
    /// `Some(false)` triggers "There must be video."
    pub has_video: Option<bool>,
    /// `Some(false)` triggers "There must be audio."; `Some(true)` with an empty track
    /// list triggers the "Unable to get ... audio track(s)" aborted-test messages;
    /// `None` with an empty track list means "not reported" and skips the audio rules.
    pub has_audio: Option<bool>,
    pub video_codec: Option<String>,
    pub width: Option<u32>,
    pub height: Option<u32>,
    pub crop_top: u32,
    pub crop_bottom: u32,
    /// "4:3", "16:9", "1.33", "1.78", ...
    pub display_aspect_ratio: Option<String>,
    /// "1:1", "1.0", ...
    pub pixel_aspect_ratio: Option<String>,
    /// "4:2:0", "4:2:2", "4:4:4" (4:2:2 / 4:4:4 do not match the 4:2:0 rule)
    pub chroma_subsampling: Option<String>,
    /// "BT.601", "BT.709", ...
    pub colorspace: Option<String>,
    /// 23.976, 24, 25, 29.97 (24000/1001 and 30000/1001 match within 0.01)
    pub frame_rate: Option<f64>,
    pub scan_order: Option<ScanOrder>,
    pub audio_tracks: Vec<AudioTrackSummary>,
    pub subtitles: Vec<SubtitleSummary>,
    pub chapters: Vec<ChapterSummary>,
}

// ---------------------------------------------------------------------------
// JSON parsing
// ---------------------------------------------------------------------------

fn norm_key(k: &str) -> String {
    k.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

fn norm_token(s: &str) -> String {
    s.chars().filter(|c| c.is_ascii_alphanumeric()).map(|c| c.to_ascii_lowercase()).collect()
}

/// Case/space/underscore-insensitive field lookup ("asset_type" == "Asset Type" == "assetType").
fn field<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a Value> {
    let obj = v.as_object()?;
    let wanted: Vec<String> = keys.iter().map(|k| norm_key(k)).collect();
    obj.iter().find(|(k, _)| wanted.contains(&norm_key(k))).map(|(_, val)| val)
}

fn opt_string(v: &Value, keys: &[&str]) -> Result<Option<String>, String> {
    match field(v, keys) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(s)) => Ok(Some(s.clone())),
        Some(_) => Err(format!("media field \"{}\" must be a string", keys[0])),
    }
}

fn opt_u32(v: &Value, keys: &[&str]) -> Result<Option<u32>, String> {
    match field(v, keys) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_u64()
            .and_then(|n| u32::try_from(n).ok())
            .map(Some)
            .ok_or_else(|| format!("media field \"{}\" must be a non-negative integer", keys[0])),
    }
}

fn opt_u64(v: &Value, keys: &[&str]) -> Result<Option<u64>, String> {
    match field(v, keys) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("media field \"{}\" must be a non-negative integer", keys[0])),
    }
}

fn opt_f64(v: &Value, keys: &[&str]) -> Result<Option<f64>, String> {
    match field(v, keys) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => x
            .as_f64()
            .filter(|f| f.is_finite())
            .map(Some)
            .ok_or_else(|| format!("media field \"{}\" must be a finite number", keys[0])),
    }
}

fn opt_bool(v: &Value, keys: &[&str]) -> Result<Option<bool>, String> {
    match field(v, keys) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(b)) => Ok(Some(*b)),
        Some(_) => Err(format!("media field \"{}\" must be a boolean", keys[0])),
    }
}

impl MediaSummary {
    /// Parse a media summary JSON object. Unknown keys are ignored; wrong types yield `Err`.
    pub fn from_json(v: &Value) -> Result<Self, String> {
        if !v.is_object() {
            return Err("media must be a JSON object".into());
        }
        let mut m = MediaSummary::default();
        m.container = opt_string(v, &["container", "container_type"])?;
        m.has_video = opt_bool(v, &["has_video", "video_present", "video"])?;
        // `has_audio: None` means "not reported" (audio rules are skipped). When the flag is
        // absent but an audio track array is supplied, an empty array declares no audio.
        m.has_audio = match opt_bool(v, &["has_audio", "audio_present"])? {
            Some(b) => Some(b),
            None => {
                if field(v, &["audio", "audio_tracks", "tracks"]).is_some_and(|a| a.is_array() || a.is_null()) {
                    Some(field(v, &["audio", "audio_tracks", "tracks"]).is_some_and(|a| a.as_array().is_some_and(|arr| !arr.is_empty())))
                } else {
                    None
                }
            }
        };
        m.video_codec = opt_string(v, &["video_codec", "codec"])?;
        m.width = opt_u32(v, &["width", "video_width", "encoded_width"])?;
        m.height = opt_u32(v, &["height", "video_height", "encoded_height"])?;
        m.crop_top = opt_u32(v, &["crop_top"])?.unwrap_or(0);
        m.crop_bottom = opt_u32(v, &["crop_bottom"])?.unwrap_or(0);
        m.display_aspect_ratio = opt_string(v, &["display_aspect_ratio", "dar"])?;
        m.pixel_aspect_ratio = opt_string(v, &["pixel_aspect_ratio", "par"])?;
        m.chroma_subsampling = opt_string(v, &["chroma_subsampling", "subsampling", "chroma"])?;
        m.colorspace = opt_string(v, &["colorspace", "color_space", "colour_space"])?;
        m.frame_rate = opt_f64(v, &["frame_rate", "fps", "framerate"])?;
        if let Some(scan) = opt_string(v, &["scan_order", "scan", "field_order"])? {
            let lower = scan.trim().to_ascii_lowercase();
            m.scan_order = Some(match lower.as_str() {
                "progressive" | "prog" | "p" => ScanOrder::Progressive,
                "interlaced" | "interlace" | "i" => ScanOrder::Interlaced,
                _ => {
                    return Err(format!(
                        "media field \"scan_order\" must be progressive or interlaced (got \"{scan}\")"
                    ))
                }
            });
        }
        if let Some(audio) = field(v, &["audio", "audio_tracks", "tracks"]) {
            if !audio.is_null() {
                let items = audio.as_array().ok_or("media field \"audio\" must be an array")?;
                for (idx, item) in items.iter().enumerate() {
                    if !item.is_object() {
                        return Err(format!("media audio[{idx}] must be an object"));
                    }
                    let mut t = AudioTrackSummary {
                        label: opt_string(item, &["label", "name", "track"])?
                            .unwrap_or_else(|| (idx + 1).to_string()),
                        ..Default::default()
                    };
                    match field(item, &["channels", "channel_count"]) {
                        None | Some(Value::Null) => {}
                        Some(Value::Array(labels)) => {
                            t.channels = Some(labels.len());
                            let mut names = Vec::with_capacity(labels.len());
                            for (i, l) in labels.iter().enumerate() {
                                let s = l.as_str().ok_or_else(|| {
                                    format!("media audio[{idx}].channels[{i}] must be a string")
                                })?;
                                names.push(s.to_string());
                            }
                            t.speaker_labels = Some(names);
                        }
                        Some(x) => {
                            let n = x.as_u64().and_then(|n| usize::try_from(n).ok()).ok_or_else(|| {
                                format!("media audio[{idx}].channels must be a non-negative integer or an array of labels")
                            })?;
                            t.channels = Some(n);
                        }
                    }
                    t.sample_rate = opt_u32(item, &["sample_rate", "sampleRate", "rate"])?;
                    t.bit_depth = opt_u32(item, &["bit_depth", "bits", "bits_per_sample"])?
                        .map(|b| b.min(u16::MAX as u32) as u16);
                    t.codec = opt_string(item, &["codec", "audio_codec", "format"])?;
                    if let Some(labels) = field(item, &["speaker_labels", "labels"]) {
                        if !labels.is_null() {
                            let arr = labels
                                .as_array()
                                .ok_or_else(|| format!("media audio[{idx}].speaker_labels must be an array of strings"))?;
                            let mut names = Vec::with_capacity(arr.len());
                            for (i, l) in arr.iter().enumerate() {
                                let s = l.as_str().ok_or_else(|| {
                                    format!("media audio[{idx}].speaker_labels[{i}] must be a string")
                                })?;
                                names.push(s.to_string());
                            }
                            t.speaker_labels = Some(names);
                        }
                    }
                    t.in_primary_file = opt_bool(item, &["in_primary_file", "primary"])?.unwrap_or(true);
                    t.source_secondary = opt_bool(item, &["source_secondary", "secondary_file"])?.unwrap_or(false);
                    t.multiple_files = opt_bool(item, &["multiple_files"])?.unwrap_or(false);
                    m.audio_tracks.push(t);
                }
            }
        }
        if let Some(subs) = field(v, &["subtitles"]) {
            if !subs.is_null() {
                let items = subs.as_array().ok_or("media field \"subtitles\" must be an array")?;
                for (idx, item) in items.iter().enumerate() {
                    if let Some(format) = item.as_str() {
                        m.subtitles.push(SubtitleSummary { format: format.to_string(), title: None });
                    } else if item.is_object() {
                        m.subtitles.push(SubtitleSummary {
                            format: opt_string(item, &["format", "subtitle_format"])?.unwrap_or_default(),
                            title: opt_string(item, &["title"])?,
                        });
                    } else {
                        return Err(format!("media subtitles[{idx}] must be a string or object"));
                    }
                }
            }
        }
        if let Some(chapters) = field(v, &["chapters"]) {
            if !chapters.is_null() {
                let items = chapters.as_array().ok_or("media field \"chapters\" must be an array")?;
                for (idx, item) in items.iter().enumerate() {
                    if !item.is_object() {
                        return Err(format!("media chapters[{idx}] must be an object"));
                    }
                    m.chapters.push(ChapterSummary {
                        title: opt_string(item, &["title", "name"])?.unwrap_or_default(),
                        start_frame: opt_u64(item, &["start_frame", "frame"])?,
                        trimmed_off: opt_bool(item, &["trimmed_off", "trimmed"])?.unwrap_or(false),
                    });
                }
            }
        }
        Ok(m)
    }
}

// ---------------------------------------------------------------------------
// Profile lookup
// ---------------------------------------------------------------------------

/// Parse a profile value: tag number 0..8, numeric string, or profile name
/// ("Music Video (NTSC)", case/punctuation-insensitive).
pub fn profile_from_value(v: &Value) -> Option<ProfileSpec> {
    if let Some(n) = v.as_u64() {
        return PROFILES.iter().copied().find(|p| p.tag as u64 == n);
    }
    if let Some(s) = v.as_str() {
        let t = s.trim();
        if let Ok(n) = t.parse::<u8>() {
            return PROFILES.iter().copied().find(|p| p.tag == n);
        }
        let key = norm_token(t);
        return PROFILES.iter().copied().find(|p| norm_token(p.name) == key);
    }
    None
}

/// Resolve the `profile` field of a package JSON object.
pub fn profile_for(package: &Value) -> Option<ProfileSpec> {
    profile_from_value(field(package, &["profile"])?)
}

// ---------------------------------------------------------------------------
// Validation
// ---------------------------------------------------------------------------

fn push(out: &mut Vec<Violation>, id: &'static str, severity: Severity, message: String) {
    out.push(Violation { id, severity, message });
}

/// Fill `%1$s`/`%1$d`/`%2$s` placeholders in a documented message template.
fn fill(template: &str, params: &[&str]) -> String {
    let mut s = template.to_string();
    for (i, p) in params.iter().enumerate() {
        let n = i + 1;
        s = s.replace(&format!("%{n}$s"), p).replace(&format!("%{n}$d"), p);
    }
    s
}

/// Emit the documented rule message with parameters filled in.
fn emit(out: &mut Vec<Violation>, rule_id: &str, params: &[&str]) {
    if let Some(spec) = rule(rule_id) {
        out.push(Violation { id: spec.id, severity: spec.severity, message: fill(spec.message, params) });
    }
}

fn valid_language_tag(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() {
        return false;
    }
    let mut parts = s.split('-');
    let Some(first) = parts.next() else { return false };
    if !(2..=3).contains(&first.len()) || !first.bytes().all(|b| b.is_ascii_alphabetic()) {
        return false;
    }
    parts.all(|p| {
        (1..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric())
    })
}

fn valid_asset_file_name(s: &str) -> bool {
    let s = s.trim();
    if s.is_empty() || s == "." || s == ".." {
        return false;
    }
    !s.chars().any(|c| {
        c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
    })
}

fn field_text<'a>(package: &'a Value, keys: &[&str]) -> Option<&'a str> {
    field(package, keys).and_then(Value::as_str).map(str::trim)
}

/// Validate the six documented package fields, the profile and (when present) the
/// package name. Returns the resolved profile so media checks can run.
fn validate_package_fields(package: &Value, out: &mut Vec<Violation>) -> Option<ProfileSpec> {
    if !package.is_object() {
        push(out, "package-invalid", Severity::Error, "package must be a JSON object.".into());
        return None;
    }

    // Asset Type: Feature / Preview
    match field_text(package, &["asset_type"]) {
        None => push(out, "package-asset-type", Severity::Error, "Asset Type is required.".into()),
        Some("") => push(out, "package-asset-type", Severity::Error, "Asset Type must be Feature or Preview.".into()),
        Some(v) => {
            if !v.eq_ignore_ascii_case("feature") && !v.eq_ignore_ascii_case("preview") {
                push(out, "package-asset-type", Severity::Error, "Asset Type must be Feature or Preview.".into());
            }
        }
    }

    // Provider Name
    match field_text(package, &["provider_name"]) {
        Some(v) if !v.is_empty() => {}
        _ => push(out, "package-provider-name", Severity::Error, "Provider Name is required.".into()),
    }

    // Preview Territory
    match field_text(package, &["preview_territory", "territory"]) {
        None | Some("") => push(out, "package-preview-territory", Severity::Error, "Preview Territory is required.".into()),
        Some(v) => {
            if resolve_territory(v).is_none() {
                push(
                    out,
                    "package-preview-territory",
                    Severity::Error,
                    "Preview Territory must be one of the available territories (for example Worldwide (WW) or United States (US)).".into(),
                );
            }
        }
    }

    // Metadata Language
    match field_text(package, &["metadata_language"]) {
        None | Some("") => push(out, "package-metadata-language", Severity::Error, "Metadata Language is required.".into()),
        Some(v) if !valid_language_tag(v) => push(
            out,
            "package-metadata-language",
            Severity::Error,
            "Metadata Language must be a language tag such as en-US.".into(),
        ),
        Some(_) => {}
    }

    // Primary Asset Locale
    match field_text(package, &["primary_asset_locale"]) {
        None | Some("") => push(out, "package-primary-asset-locale", Severity::Error, "Primary Asset Locale is required.".into()),
        Some(v) if !valid_language_tag(v) => push(
            out,
            "package-primary-asset-locale",
            Severity::Error,
            "Primary Asset Locale must be a language tag such as en-US.".into(),
        ),
        Some(_) => {}
    }

    // Primary Asset Name
    match field_text(package, &["primary_asset_name"]) {
        None | Some("") => push(out, "package-primary-asset-name", Severity::Error, "Primary Asset Name is required.".into()),
        Some(v) if !valid_asset_file_name(v) => push(
            out,
            "package-primary-asset-name",
            Severity::Error,
            "Primary Asset Name must be a plain file name without path separators or invalid characters.".into(),
        ),
        Some(_) => {}
    }

    // Profile (nine items, tags 0..8)
    let profile = match field(package, &["profile"]) {
        None | Some(Value::Null) => {
            push(out, "package-profile", Severity::Error, "Profile is required.".into());
            None
        }
        Some(v) => match profile_from_value(v) {
            Some(p) => Some(p),
            None => {
                push(
                    out,
                    "package-profile",
                    Severity::Error,
                    "Profile must be one of the nine iTunes Store Package profiles (tag 0-8 or a profile name such as Music Video (NTSC)).".into(),
                );
                None
            }
        },
    };

    // Package name (save dialog rule, §2.2) — checked only when the key is supplied.
    if let Some(v) = field(package, &["package_name", "name"]) {
        if !v.is_null() {
            let ok = v.as_str().is_some_and(|s| {
                s.chars().count() >= PACKAGE_NAME_MIN_LEN
                    && s.chars().all(|c| PACKAGE_NAME_CHARSET.contains(c))
            });
            if !ok {
                push(out, "package-name-invalid", Severity::Error, PACKAGE_NAME_MESSAGE.into());
            }
        }
    }

    profile
}

// ---- normalisation helpers -------------------------------------------------

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ContainerKind {
    Mpeg2Ps,
    Mov,
    Other,
}

fn container_kind(media: &MediaSummary) -> Option<ContainerKind> {
    let s = media.container.as_deref()?.trim();
    if s.is_empty() {
        return None;
    }
    let compact = norm_token(s);
    if compact.contains("programstream") || matches!(compact.as_str(), "mpeg2ps" | "m2ps" | "mpg" | "mpeg" | "mpg2" | "vob") {
        Some(ContainerKind::Mpeg2Ps)
    } else if compact.contains("quicktime") || matches!(compact.as_str(), "mov" | "qt") {
        Some(ContainerKind::Mov)
    } else {
        Some(ContainerKind::Other)
    }
}

fn colorspace_kind(s: &str) -> Option<&'static str> {
    match norm_token(s).as_str() {
        "bt601" | "rec601" | "601" | "smpte170m" | "iturbt601" | "bt601525" | "bt601625" | "n601" | "p601" => Some("bt601"),
        "bt709" | "rec709" | "709" | "iturbt709" | "r709" => Some("bt709"),
        _ => None,
    }
}

fn is_chroma_420(s: &str) -> bool {
    let compact = norm_token(s);
    compact.contains("420") && !compact.contains("422") && !compact.contains("444")
}

fn ratio_value(s: &str) -> Option<f64> {
    let t = s.trim();
    for sep in [':', '/'] {
        if let Some((a, b)) = t.split_once(sep) {
            let a: f64 = a.trim().parse().ok()?;
            let b: f64 = b.trim().parse().ok()?;
            if b != 0.0 && a.is_finite() && b.is_finite() {
                return Some(a / b);
            }
            return None;
        }
    }
    t.parse::<f64>().ok().filter(|v| v.is_finite())
}

fn is_par_1_1(s: &str) -> bool {
    let lower = s.to_ascii_lowercase();
    if lower.contains("square") {
        return true;
    }
    ratio_value(&lower).is_some_and(|r| (r - 1.0).abs() < 0.02)
}

fn dar_kind(s: &str) -> Option<&'static str> {
    let lower = s.trim().to_ascii_lowercase();
    let lower = lower.strip_suffix(":1").unwrap_or(&lower);
    let r = ratio_value(lower)?;
    if (r - 4.0 / 3.0).abs() < 0.03 {
        Some("4:3")
    } else if (r - 16.0 / 9.0).abs() < 0.03 {
        Some("16:9")
    } else {
        None
    }
}

/// Frame-rate comparison: 23.976, 24, 25 and 29.97 are matched within 0.01 fps so
/// exact rational forms (24000/1001 = 23.976023..., 30000/1001 = 29.970029...) match.
const FPS_23_976: f64 = 23.976;
const FPS_24: f64 = 24.0;
const FPS_25: f64 = 25.0;
const FPS_29_97: f64 = 29.97;

fn fps_eq(fps: f64, target: f64) -> bool {
    fps.is_finite() && (fps - target).abs() <= 0.01
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum AudioCodec {
    Lpcm,
    Mpeg1Layer2,
    Other,
}

fn audio_codec_of(track: &AudioTrackSummary) -> Option<AudioCodec> {
    let raw = track.codec.as_deref()?.trim();
    let compact = norm_token(raw);
    if compact.is_empty() {
        return None;
    }
    if compact == "lpcm" || compact == "pcm" || compact.starts_with("pcm") || compact.contains("linearpcm") {
        Some(AudioCodec::Lpcm)
    } else if compact == "mp2"
        || compact == "mpa"
        || compact.contains("mpeg1layerii")
        || compact.contains("mpeg1layer2")
        || compact.contains("layerii")
        || compact.contains("layer2")
    {
        Some(AudioCodec::Mpeg1Layer2)
    } else {
        Some(AudioCodec::Other)
    }
}

fn norm_label(raw: &str) -> String {
    let compact: String = raw
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect();
    match compact.as_str() {
        "l" | "left" => "l",
        "r" | "right" => "r",
        "c" | "center" | "centre" => "c",
        "lfe" => "lfe",
        "lb" | "leftback" | "leftsurround" | "ls" => "lb",
        "rb" | "rightback" | "rightsurround" | "rs" => "rb",
        "lt" | "lefttotal" => "lt",
        "rt" | "righttotal" => "rt",
        _ => return compact,
    }
    .to_string()
}

fn matches_labels(labels: &[String], expected: &[&str]) -> bool {
    labels.len() == expected.len() && labels.iter().zip(expected).all(|(l, e)| norm_label(l) == *e)
}

const ORDERS_51: [[&str; 6]; 4] = [
    ["l", "r", "c", "lfe", "lb", "rb"],
    ["l", "r", "lb", "rb", "c", "lfe"],
    ["l", "c", "r", "lb", "rb", "lfe"],
    ["c", "l", "r", "lb", "rb", "lfe"],
];

fn labels_in_51_orders(labels: &[String]) -> bool {
    ORDERS_51.iter().any(|order| matches_labels(labels, order))
}

fn is_prores(codec: &str) -> bool {
    let compact = norm_token(codec);
    compact.contains("prores")
        || matches!(compact.as_str(), "apch" | "apcn" | "apcs" | "apco" | "ap4h" | "ap4x" | "aprh" | "aprs")
}

fn video_codec_matches(actual: &str, expected: &str) -> bool {
    let a = norm_token(actual);
    let e = norm_token(expected);
    if a.is_empty() || e.is_empty() || a == e {
        return true;
    }
    // A ProRes family expectation (e.g. "ProRes 422") accepts its variants ("ProRes 422 LT").
    if e.starts_with("prores") && a.starts_with(&e) {
        return true;
    }
    match e.as_str() {
        "prores422hq" => matches!(a.as_str(), "apch" | "prores" | "appleprores422hq"),
        "prores422" => matches!(a.as_str(), "apcn" | "prores" | "appleprores422"),
        "prores422lt" => matches!(a.as_str(), "apcs" | "prores" | "appleprores422lt"),
        "prores422proxy" => matches!(a.as_str(), "apco" | "prores" | "appleprores422proxy"),
        "prores4444" => matches!(a.as_str(), "ap4h" | "prores" | "appleprores4444"),
        "prores4444xq" => matches!(a.as_str(), "ap4x" | "prores" | "appleprores4444xq"),
        "prores" => is_prores(actual),
        _ => false,
    }
}

// ---- generic media checks (all profiles) ------------------------------------

fn validate_audio_generic(media: &MediaSummary, out: &mut Vec<Violation>) {
    let tracks = &media.audio_tracks;
    if media.has_audio == Some(false) {
        emit(out, "must-have-audio", &[]);
        return;
    }
    if tracks.is_empty() {
        if media.has_audio.is_none() {
            // Audio was not reported at all: skip audio rules instead of guessing.
            return;
        }
        // Audio is declared present but no track table was supplied -> the channel tests abort.
        emit(out, "no-first-audio-track", &[]);
        emit(out, "no-audio-tracks", &[]);
        return;
    }
    let primary: Vec<&AudioTrackSummary> = tracks.iter().filter(|t| t.in_primary_file).collect();
    let no_primary = primary.is_empty();
    if no_primary {
        emit(out, "primary-must-contain-audio", &[]);
    }
    // Tracks wholly in secondary files are copied, not processed.
    for t in tracks.iter().filter(|t| !t.in_primary_file) {
        emit(out, "secondary-audio-not-processed", &[&t.label]);
    }
    if no_primary {
        return;
    }

    // Skips inside the primary file.
    let mut active: Vec<&AudioTrackSummary> = Vec::new();
    for t in &primary {
        if t.source_secondary {
            emit(out, "secondary-audio-skipped", &[&t.label]);
        } else if t.multiple_files {
            emit(out, "multiple-files-audio-skipped", &[&t.label]);
        } else {
            active.push(t);
        }
    }

    // Max 8 tracks / 8 channels per primary file.
    let primary_count = primary.len();
    if primary_count > 8 {
        emit(out, "max-8-audio-tracks", &[&primary_count.to_string()]);
    }
    if primary.iter().all(|t| t.channels.is_some()) {
        let total: usize = primary.iter().filter_map(|t| t.channels).sum();
        if total > 8 {
            emit(out, "max-8-audio-channels", &[&total.to_string()]);
        }
    }
    if (1..=8).contains(&primary_count) && !matches!(primary_count, 1 | 2 | 3 | 7 | 8) {
        emit(out, "audio-track-count-options", &[]);
    }

    // 48 kHz minimum for every processed (non-skipped) primary-file track.
    for t in &active {
        if let Some(rate) = t.sample_rate {
            if rate < 48_000 {
                emit(out, "audio-min-48khz", &[&t.label]);
            }
        }
    }

    if active.is_empty() {
        return;
    }
    // Channel/speaker arrangement tests need channel info for every processed track.
    if active[0].channels.is_none() {
        emit(out, "no-first-audio-track", &[]);
        return;
    }
    if active.iter().any(|t| t.channels.is_none()) {
        emit(out, "no-audio-tracks", &[]);
        return;
    }

    let channels: Vec<usize> = active.iter().filter_map(|t| t.channels).collect();
    match channels.len() {
        1 => {
            let t = active[0];
            if channels[0] != 2 {
                emit(out, "one-track-two-channels", &[]);
            } else if let Some(labels) = &t.speaker_labels {
                if !matches_labels(labels, &["l", "r"]) {
                    emit(out, "stereo-arrangement-lr", &[&t.label]);
                }
            }
        }
        2 => {
            let (a, b) = (active[0], active[1]);
            let mono_pair = channels[0] == 1 && channels[1] == 1;
            let surround_pair = channels[0] == 6 && channels[1] == 2;
            if !(mono_pair || surround_pair) {
                emit(out, "two-track-config", &[]);
            } else if mono_pair {
                if let Some(labels) = &a.speaker_labels {
                    if labels.first().map(|l| norm_label(l)).as_deref() != Some("l") {
                        emit(out, "speaker-label-left", &[&a.label]);
                    }
                }
                if let Some(labels) = &b.speaker_labels {
                    if labels.first().map(|l| norm_label(l)).as_deref() != Some("r") {
                        emit(out, "speaker-label-right", &[&b.label]);
                    }
                }
            } else {
                if let Some(labels) = &a.speaker_labels {
                    if !matches_labels(labels, &["l", "r", "c", "lfe", "lb", "rb"]) {
                        emit(out, "speaker-labels-51", &[&a.label]);
                    }
                }
                if let Some(labels) = &b.speaker_labels {
                    if !matches_labels(labels, &["lt", "rt"]) {
                        emit(out, "speaker-labels-lt-rt", &[&b.label]);
                    }
                }
            }
        }
        3 => {
            if channels != [6, 1, 1] {
                emit(out, "three-track-config", &[]);
            } else {
                if let Some(labels) = &active[0].speaker_labels {
                    if !labels_in_51_orders(labels) {
                        emit(out, "speaker-labels-51-orders", &[&active[0].label]);
                    }
                }
                if let Some(labels) = &active[1].speaker_labels {
                    if labels.first().map(|l| norm_label(l)).as_deref() != Some("lt") {
                        emit(out, "speaker-label-left-total", &[&active[1].label]);
                    }
                }
                if let Some(labels) = &active[2].speaker_labels {
                    if labels.first().map(|l| norm_label(l)).as_deref() != Some("rt") {
                        emit(out, "speaker-label-right-total", &[&active[2].label]);
                    }
                }
            }
        }
        7 => {
            if channels[6] != 2 {
                emit(out, "seven-track-last-two-channels", &[]);
            } else if channels[..6].iter().any(|&c| c != 1) {
                emit(out, "seven-track-config", &[]);
            } else {
                const EXPECT: [(&str, &str); 6] =
                    [("l", "L"), ("r", "R"), ("c", "C"), ("lfe", "LFE"), ("lb", "Lb"), ("rb", "Rb")];
                for (i, (token, shown)) in EXPECT.iter().enumerate() {
                    if let Some(labels) = &active[i].speaker_labels {
                        if labels.first().map(|l| norm_label(l)).as_deref() != Some(*token) {
                            emit(out, "speaker-label-generic", &[&active[i].label, shown]);
                        }
                    }
                }
            }
        }
        8 => {
            if channels[..6].iter().any(|&c| c != 1) {
                emit(out, "eight-track-first-six", &[]);
            }
            if channels[6] != 1 || channels[7] != 1 {
                emit(out, "eight-track-last-two", &[]);
            }
            if channels.iter().all(|&c| c == 1) {
                const EXPECT: [(&str, &str); 6] =
                    [("l", "L"), ("r", "R"), ("c", "C"), ("lfe", "LFE"), ("lb", "Lb"), ("rb", "Rb")];
                for (i, (token, shown)) in EXPECT.iter().enumerate() {
                    if let Some(labels) = &active[i].speaker_labels {
                        if labels.first().map(|l| norm_label(l)).as_deref() != Some(*token) {
                            emit(out, "speaker-label-generic", &[&active[i].label, shown]);
                        }
                    }
                }
            }
        }
        _ => {}
    }
}

fn validate_subtitles_chapters(media: &MediaSummary, out: &mut Vec<Violation>) {
    for sub in &media.subtitles {
        let format = sub.format.trim();
        if !(format.eq_ignore_ascii_case("scc") || format.eq_ignore_ascii_case("itt")) {
            let shown = if format.is_empty() { "(empty)" } else { format };
            emit(out, "subtitle-format-scc-itt", &[shown]);
        }
    }
    for ch in &media.chapters {
        if ch.trimmed_off {
            let frame = ch.start_frame.map(|f| f.to_string()).unwrap_or_else(|| "unknown".to_string());
            emit(out, "trimmed-chapter", &[&ch.title, &frame]);
        }
    }
}

fn validate_generic_media(media: &MediaSummary, out: &mut Vec<Violation>) {
    if media.has_video == Some(false) {
        emit(out, "must-have-video", &[]);
    }
    validate_audio_generic(media, out);
    validate_subtitles_chapters(media, out);
}

// ---- profile-specific checks -------------------------------------------------

fn require_container(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, allowed: &[ContainerKind]) {
    if let Some(kind) = container_kind(media) {
        if !allowed.contains(&kind) {
            emit(out, id, &[]);
        }
    }
}

fn require_width(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, expected: u32) {
    if let Some(w) = media.width {
        if w != expected {
            emit(out, id, &[]);
        }
    }
}

fn require_height(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, expected: u32) {
    if let Some(h) = media.height {
        if h != expected {
            emit(out, id, &[]);
        }
    }
}

fn require_colorspace(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, want: &str) {
    if let Some(cs) = &media.colorspace {
        if colorspace_kind(cs) != Some(want) {
            emit(out, id, &[]);
        }
    }
}

fn require_fps_in(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, allowed: &[f64]) {
    if let Some(fps) = media.frame_rate {
        if !allowed.iter().any(|&a| fps_eq(fps, a)) {
            emit(out, id, &[]);
        }
    }
}

fn require_progressive(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, target: f64) {
    if let (Some(fps), Some(scan)) = (media.frame_rate, media.scan_order) {
        if fps_eq(fps, target) && scan == ScanOrder::Interlaced {
            emit(out, id, &[]);
        }
    }
}

fn require_interlaced(media: &MediaSummary, out: &mut Vec<Violation>, id: &str, target: f64) {
    if let (Some(fps), Some(scan)) = (media.frame_rate, media.scan_order) {
        if fps_eq(fps, target) && scan == ScanOrder::Progressive {
            emit(out, id, &[]);
        }
    }
}

fn validate_profile_audio(
    id: &str,
    active: &[&AudioTrackSummary],
    media: &MediaSummary,
    package: &Value,
    out: &mut Vec<Violation>,
) {
    match id {
        "audio-codec-lpcm" => {
            for t in active {
                if let Some(c) = audio_codec_of(t) {
                    if c != AudioCodec::Lpcm {
                        emit(out, id, &[&t.label]);
                    }
                }
            }
        }
        "audio-codec-mp2" => {
            for t in active {
                if let Some(c) = audio_codec_of(t) {
                    if c != AudioCodec::Mpeg1Layer2 {
                        emit(out, id, &[&t.label]);
                    }
                }
            }
        }
        "mv-audio-codec-lpcm-or-mp2" => {
            for t in active {
                if let Some(c) = audio_codec_of(t) {
                    if !matches!(c, AudioCodec::Lpcm | AudioCodec::Mpeg1Layer2) {
                        emit(out, id, &[&t.label]);
                    }
                }
            }
        }
        "audio-bit-depth-16-24" => {
            for t in active {
                if let Some(bits) = t.bit_depth {
                    if bits != 16 && bits != 24 {
                        emit(out, id, &[&t.label]);
                    }
                }
            }
        }
        "mv-mp2-stereo-primary" => {
            let any_codec_known = active.iter().any(|t| audio_codec_of(t).is_some());
            let has_mp2_stereo = active
                .iter()
                .any(|t| audio_codec_of(t) == Some(AudioCodec::Mpeg1Layer2) && t.channels == Some(2));
            if any_codec_known && !has_mp2_stereo {
                emit(out, id, &[]);
            }
        }
        "video-codec-must-be" => {
            let expected = field_text(package, &["required_video_codec", "video_codec"])
                .filter(|s| !s.is_empty())
                .unwrap_or(DEFAULT_HD_FILM_VIDEO_CODEC);
            if let Some(actual) = &media.video_codec {
                if !video_codec_matches(actual, expected) {
                    emit(out, id, &[expected]);
                }
            }
        }
        _ => {}
    }
}

fn validate_profile_media(profile: ProfileSpec, package: &Value, media: &MediaSummary, out: &mut Vec<Violation>) {
    let Some(rules) = rules_for_profile(profile.tag) else { return };
    let active: Vec<&AudioTrackSummary> = media
        .audio_tracks
        .iter()
        .filter(|t| t.in_primary_file && !t.source_secondary && !t.multiple_files)
        .collect();

    for &id in rules {
        match id {
            "mv-container-mpeg2-ps" => require_container(media, out, id, &[ContainerKind::Mpeg2Ps]),
            "container-mov-or-mpeg2ps" => {
                require_container(media, out, id, &[ContainerKind::Mov, ContainerKind::Mpeg2Ps])
            }
            "container-mov" => require_container(media, out, id, &[ContainerKind::Mov]),
            "mv-chroma-420" => {
                if let Some(chroma) = &media.chroma_subsampling {
                    if !is_chroma_420(chroma) {
                        emit(out, id, &[]);
                    }
                }
            }
            "mv-colorspace-bt601" => require_colorspace(media, out, id, "bt601"),
            "colorspace-bt709" => require_colorspace(media, out, id, "bt709"),
            "mv-width-640" => require_width(media, out, id, 640),
            "width-1920" => require_width(media, out, id, 1920),
            "width-720" => require_width(media, out, id, 720),
            // Literal message says "740" (payload typo); the PAL SD constraint is 720.
            "pal-width-740" => require_width(media, out, id, 720),
            "mv-height-max-480" => {
                if let Some(h) = media.height {
                    if h > 480 {
                        emit(out, id, &[]);
                    }
                }
            }
            "height-1080" => require_height(media, out, id, 1080),
            "pal-height-576" => require_height(media, out, id, 576),
            "height-480-486" => {
                if let Some(h) = media.height {
                    if h != 480 && h != 486 {
                        emit(out, id, &[]);
                    }
                }
            }
            "mv-par-1-1" => {
                if let Some(par) = &media.pixel_aspect_ratio {
                    if !is_par_1_1(par) {
                        emit(out, id, &[]);
                    }
                }
            }
            "dar-4-3-16-9" => {
                if let Some(dar) = &media.display_aspect_ratio {
                    if dar_kind(dar).is_none() {
                        emit(out, id, &[]);
                    }
                }
            }
            "ntsc-486-crop" => {
                if media.height == Some(486) && media.crop_top + media.crop_bottom < 6 {
                    emit(out, id, &[]);
                }
            }
            "dims-1920-720" => {
                if let (Some(w), Some(h)) = (media.width, media.height) {
                    if !((w == 1920 && h == 1080) || (w == 1280 && h == 720)) {
                        emit(out, id, &[]);
                    }
                }
            }
            "dims-1920-1080" => {
                if let (Some(w), Some(h)) = (media.width, media.height) {
                    if !(w == 1920 && h == 1080) {
                        emit(out, id, &[]);
                    }
                }
            }
            "mv-fps-options" => {
                if profile.tag == 1 {
                    // Music Video (PAL): tests 25.0 fps but reuses the 29.97 wording.
                    require_fps_in(media, out, id, &[FPS_25]);
                } else {
                    require_fps_in(media, out, id, &[FPS_23_976, FPS_24, FPS_29_97]);
                }
            }
            "mv-no-prores" => {
                // Quirk: Music Video (HD) emits this unconditionally; other music-video
                // profiles only when the primary video codec is ProRes.
                if profile.tag == 2
                    || media.video_codec.as_deref().map(is_prores).unwrap_or(false)
                {
                    emit(out, id, &[]);
                }
            }
            "hd-fps-options" | "hd-fps-options-2" => {
                require_fps_in(media, out, id, &[FPS_23_976, FPS_24, FPS_25, FPS_29_97])
            }
            "mov-fps-sd-options" | "mov-fps-hd-options" => {
                if container_kind(media) == Some(ContainerKind::Mov) {
                    require_fps_in(media, out, id, &[FPS_23_976, FPS_24, FPS_25]);
                }
            }
            "ps-fps-sd-options" => {
                if container_kind(media) == Some(ContainerKind::Mpeg2Ps) {
                    require_fps_in(media, out, id, &[FPS_23_976, FPS_24, FPS_25]);
                }
            }
            "fps-23976-progressive" => require_progressive(media, out, id, FPS_23_976),
            "fps-24-progressive" => require_progressive(media, out, id, FPS_24),
            "fps-25-progressive" => require_progressive(media, out, id, FPS_25),
            "fps-2997-interlaced" => require_interlaced(media, out, id, FPS_29_97),
            "ps-25-progressive" => {
                if container_kind(media) == Some(ContainerKind::Mpeg2Ps) {
                    require_progressive(media, out, id, FPS_25);
                }
            }
            other => validate_profile_audio(other, &active, media, package, out),
        }
    }
}

/// Validate an iTunes Store Package description and, when supplied, a media summary.
///
/// Package metadata checks always run. Media checks run only for the parts the summary
/// reports: a `None` field (unknown container, width, codec, ...) skips its rule instead
/// of guessing. See the module docs for the documented-vs-derived split.
pub fn validate_package(package: &Value, media: Option<&MediaSummary>) -> Vec<Violation> {
    let mut out = Vec::new();
    let profile = validate_package_fields(package, &mut out);
    if let Some(media) = media {
        validate_generic_media(media, &mut out);
        if let Some(profile) = profile {
            validate_profile_media(profile, package, media, &mut out);
        }
    }
    out
}

/// Summary line using the two documented summary strings ("1 problem found." /
/// "%1$d problems found.").
pub fn summary_line(count: usize) -> String {
    if count == 1 {
        fill(rule("summary-one-problem").map(|r| r.message).unwrap_or("1 problem found."), &[])
    } else {
        fill(rule("summary-n-problems").map(|r| r.message).unwrap_or("%1$d problems found."), &[&count.to_string()])
    }
}

/// Run validation over a JSON document. Accepted shapes:
/// * `{ "package": {...}, "media": {...}? }`
/// * a flat package object with an optional embedded `"media"` object
///
/// Returns the `kind: "itunes validation"` report.
pub fn validation_report(doc: &Value) -> Result<Value, String> {
    if !doc.is_object() {
        return Err("request body must be a JSON object".into());
    }
    let (package, media_value) = match doc.get("package") {
        Some(p) => (p, doc.get("media")),
        None => (doc, doc.get("media")),
    };
    if !package.is_object() {
        return Err("package must be a JSON object".into());
    }
    let media = match media_value {
        None | Some(Value::Null) => None,
        Some(v) => Some(MediaSummary::from_json(v)?),
    };
    let violations = validate_package(package, media.as_ref());
    let profile = profile_for(package);
    Ok(json!({
        "kind": "itunes validation",
        "evidence_source": EVIDENCE_SOURCE,
        "profile": profile.map(|p| p.to_json()),
        "media_checked": media.is_some(),
        "ok": violations.is_empty(),
        "violation count": violations.len(),
        "summary": summary_line(violations.len()),
        "violations": violations.iter().map(|v| v.to_json()).collect::<Vec<_>>(),
    }))
}

/// Catalog of the documented profiles and all 69 rule strings (for tooling/tests).
pub fn rules_catalog() -> Value {
    json!({
        "profiles": PROFILES.iter().map(|p| json!({
            "tag": p.tag,
            "name": p.name,
            "rules": rules_for_profile(p.tag).unwrap_or(&[]),
        })).collect::<Vec<_>>(),
        "rules": RULES.iter().map(|r| json!({
            "id": r.id,
            "message": r.message,
            "evidence_text": r.evidence_text,
            "offset": r.offset,
            "group": r.group,
            "severity": r.severity.as_str(),
            "expanded": r.expanded,
        })).collect::<Vec<_>>(),
        "territories": TERRITORIES.len(),
    })
}
