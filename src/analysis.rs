//! Pluggable media analysis providers and v1 sanity checks (SW-04).
//!
//! Clean-room decision: findings are plain `(severity, id, message)` rows; there is no
//! XML task schema. v1 ships container/stream sanity checks (built on the existing format
//! probes), a missing-subtitle check, and timecode discontinuity helpers.
use serde_json::{json, Value};

use crate::engine::Document;
use crate::{avi, ebml, image, mpegts, mp4, timecode, wav};

/// Severity of an analysis finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    Info,
    Warning,
    Error,
}

impl Severity {
    pub fn as_str(self) -> &'static str {
        match self {
            Severity::Info => "info",
            Severity::Warning => "warning",
            Severity::Error => "error",
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One analysis table row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finding {
    pub severity: Severity,
    pub id: String,
    pub message: String,
}

impl Finding {
    pub fn new(severity: Severity, id: impl Into<String>, message: impl Into<String>) -> Self {
        Self { severity, id: id.into(), message: message.into() }
    }
    pub fn info(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Info, id, message)
    }
    pub fn warning(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Warning, id, message)
    }
    pub fn error(id: impl Into<String>, message: impl Into<String>) -> Self {
        Self::new(Severity::Error, id, message)
    }
    /// JSON row shape: `{ "severity": ..., "id": ..., "message": ... }`.
    pub fn to_json(&self) -> Value {
        json!({
            "severity": self.severity.as_str(),
            "id": self.id,
            "message": self.message,
        })
    }
}

/// Result of running the existing format probes over a byte buffer.
#[derive(Debug, Clone, PartialEq)]
pub enum MediaProbe {
    IsoBmff(mp4::Mp4Info),
    Wav(wav::WavInfo),
    MpegTs(mpegts::TsInfo),
    Avi(avi::AviInfo),
    Ebml(ebml::MkvInfo),
    Image(image::ImageInfo),
}

impl MediaProbe {
    pub fn format_name(&self) -> &'static str {
        match self {
            MediaProbe::IsoBmff(_) => "ISO-BMFF",
            MediaProbe::Wav(_) => "WAV",
            MediaProbe::MpegTs(_) => "MPEG-TS",
            MediaProbe::Avi(_) => "AVI",
            MediaProbe::Ebml(_) => "Matroska",
            MediaProbe::Image(img) => img.format,
        }
    }

    /// Number of subtitle/text tracks declared by the container, when the format
    /// exposes such a count. Images have no track table (`None`).
    pub fn subtitle_count(&self) -> Option<usize> {
        match self {
            MediaProbe::IsoBmff(i) => Some(i.subtitle_tracks),
            MediaProbe::Wav(_) => Some(0),
            MediaProbe::MpegTs(_) => Some(0),
            MediaProbe::Avi(a) => Some(a.text_streams),
            MediaProbe::Ebml(e) => Some(e.subtitle_tracks),
            MediaProbe::Image(_) => None,
        }
    }
}

/// Try the existing format probes in the same order as the CLI inspector.
pub fn probe_media(bytes: &[u8]) -> Option<MediaProbe> {
    if let Ok(info) = mp4::probe_mp4(bytes) {
        return Some(MediaProbe::IsoBmff(info));
    }
    if let Ok(info) = wav::probe_wav(bytes) {
        return Some(MediaProbe::Wav(info));
    }
    if let Ok(info) = mpegts::probe_ts(bytes) {
        return Some(MediaProbe::MpegTs(info));
    }
    if let Ok(info) = avi::probe_avi(bytes) {
        return Some(MediaProbe::Avi(info));
    }
    if let Ok(info) = ebml::probe_ebml(bytes) {
        return Some(MediaProbe::Ebml(info));
    }
    if let Ok(info) = image::probe_image(bytes) {
        return Some(MediaProbe::Image(info));
    }
    None
}

/// Input handed to every analysis provider.
pub struct AnalysisContext<'a> {
    pub path: &'a str,
    pub bytes: &'a [u8],
    pub document: Option<&'a Document>,
    /// Subtitle tracks the caller/task expects the media to contain (0 = no expectation).
    pub expected_subtitles: usize,
}

impl<'a> AnalysisContext<'a> {
    pub fn new(path: &'a str, bytes: &'a [u8]) -> Self {
        Self { path, bytes, document: None, expected_subtitles: 0 }
    }
    pub fn with_document(mut self, document: &'a Document) -> Self {
        self.document = Some(document);
        self
    }
    pub fn with_expected_subtitles(mut self, expected: usize) -> Self {
        self.expected_subtitles = expected;
        self
    }
}

/// Pluggable analysis detector.
pub trait AnalysisProvider: Send + Sync {
    /// Stable provider identifier (shown in the analysis table / report).
    fn name(&self) -> &str;
    /// Inspect the context and return zero or more findings.
    fn analyze(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding>;
}

/// Runs a list of registered providers in registration order.
pub struct AnalysisEngine {
    providers: Vec<Box<dyn AnalysisProvider>>,
}

impl Default for AnalysisEngine {
    fn default() -> Self {
        Self::v1()
    }
}

impl AnalysisEngine {
    /// An engine with no providers (for custom/pluggable configurations).
    pub fn empty() -> Self {
        Self { providers: Vec::new() }
    }

    /// The v1 provider set: container sanity + missing-subtitle.
    pub fn v1() -> Self {
        let mut engine = Self::empty();
        engine.register(Box::new(ContainerSanityProvider));
        engine.register(Box::new(MissingSubtitleProvider));
        engine
    }

    pub fn register(&mut self, provider: Box<dyn AnalysisProvider>) -> &mut Self {
        self.providers.push(provider);
        self
    }

    pub fn provider_names(&self) -> Vec<&str> {
        self.providers.iter().map(|p| p.name()).collect()
    }

    pub fn run(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding> {
        self.providers.iter().flat_map(|p| p.analyze(ctx)).collect()
    }
}

/// v1 container/stream sanity checks over the existing probes.
pub struct ContainerSanityProvider;

impl AnalysisProvider for ContainerSanityProvider {
    fn name(&self) -> &str {
        "container-sanity"
    }

    fn analyze(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding> {
        let Some(media) = probe_media(ctx.bytes) else {
            return vec![Finding::error(
                "unrecognised-media",
                format!("{}: unrecognised or malformed media", ctx.path),
            )];
        };
        let mut out = Vec::new();
        match &media {
            MediaProbe::IsoBmff(i) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "ISO-BMFF: {} video, {} audio, {} subtitle track(s)",
                        i.video_tracks, i.audio_tracks, i.subtitle_tracks
                    ),
                ));
                if i.timescale == 0 && i.duration > 0 {
                    out.push(Finding::warning(
                        "mp4-missing-timescale",
                        "ISO-BMFF: duration is non-zero but movie timescale is 0",
                    ));
                }
                if i.video_tracks + i.audio_tracks + i.subtitle_tracks == 0 {
                    out.push(Finding::warning(
                        "no-tracks",
                        "ISO-BMFF: no tracks declared (missing or empty moov)",
                    ));
                }
            }
            MediaProbe::Wav(w) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "WAV: {} Hz, {} channel(s), {} bit, {} data byte(s)",
                        w.sample_rate, w.channels, w.bits_per_sample, w.data_bytes
                    ),
                ));
                if w.channels == 0 || w.sample_rate == 0 || w.bits_per_sample == 0 {
                    out.push(Finding::error(
                        "wav-invalid-format",
                        format!(
                            "WAV: invalid format (channels={}, sample rate={}, bits={})",
                            w.channels, w.sample_rate, w.bits_per_sample
                        ),
                    ));
                }
                if w.data_bytes == 0 {
                    out.push(Finding::warning("wav-empty-data", "WAV: data chunk is empty"));
                }
                if !matches!(w.format_tag, 1 | 3 | 0xFFFE) {
                    out.push(Finding::warning(
                        "wav-non-pcm",
                        format!("WAV: format tag {} is not PCM/float/extensible", w.format_tag),
                    ));
                }
            }
            MediaProbe::MpegTs(t) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "MPEG-TS: {} packet(s), {} program(s), {} video / {} audio stream(s)",
                        t.packets, t.programs, t.video_streams, t.audio_streams
                    ),
                ));
                if t.programs == 0 {
                    out.push(Finding::warning(
                        "ts-no-programs",
                        "MPEG-TS: no programs found in PAT",
                    ));
                }
                if t.video_streams + t.audio_streams == 0 {
                    out.push(Finding::warning(
                        "ts-no-elementary-streams",
                        "MPEG-TS: PMT declares no audio/video elementary streams",
                    ));
                }
            }
            MediaProbe::Avi(a) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "AVI: {}x{}, {} video / {} audio / {} text stream(s)",
                        a.width, a.height, a.video_streams, a.audio_streams, a.text_streams
                    ),
                ));
                let found = a.video_streams + a.audio_streams + a.text_streams;
                if a.declared_streams > 0 && a.declared_streams as usize != found {
                    out.push(Finding::warning(
                        "avi-stream-count-mismatch",
                        format!(
                            "AVI: main header declares {} stream(s) but {} stream header(s) were found",
                            a.declared_streams, found
                        ),
                    ));
                }
                if a.width == 0 || a.height == 0 {
                    out.push(Finding::warning(
                        "avi-zero-dimensions",
                        format!("AVI: main header has zero dimensions ({}x{})", a.width, a.height),
                    ));
                }
            }
            MediaProbe::Ebml(e) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "Matroska/WebM ({}): {} video, {} audio, {} subtitle track(s)",
                        e.doc_type, e.video_tracks, e.audio_tracks, e.subtitle_tracks
                    ),
                ));
                if e.track_entries == 0 {
                    out.push(Finding::warning(
                        "ebml-no-tracks",
                        "Matroska: no TrackEntry elements found",
                    ));
                } else if e.video_tracks + e.audio_tracks + e.subtitle_tracks == 0 {
                    out.push(Finding::warning(
                        "ebml-unknown-track-types",
                        format!(
                            "Matroska: {} track entry/entries but none are video, audio or subtitle",
                            e.track_entries
                        ),
                    ));
                }
            }
            MediaProbe::Image(img) => {
                out.push(Finding::info(
                    "image-ok",
                    format!("{} image: {}x{}", img.format, img.width, img.height),
                ));
                if img.width == 0 || img.height == 0 {
                    out.push(Finding::error(
                        "image-zero-dimensions",
                        format!("{}: image has zero dimensions ({}x{})", img.format, img.width, img.height),
                    ));
                }
            }
        }
        out
    }
}

/// Reports `missing-subtitle` when subtitle track(s) are expected by the document/task
/// but the container probe shows zero subtitle tracks.
pub struct MissingSubtitleProvider;

impl AnalysisProvider for MissingSubtitleProvider {
    fn name(&self) -> &str {
        "missing-subtitle"
    }

    fn analyze(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding> {
        let declared = ctx
            .expected_subtitles
            .max(ctx.document.map(|d| d.subtitles.len()).unwrap_or(0));
        if declared == 0 {
            return Vec::new();
        }
        // Only judge when a container was recognised and exposes a subtitle count.
        let Some(found) = probe_media(ctx.bytes).and_then(|m| m.subtitle_count()) else {
            return Vec::new();
        };
        if found == 0 {
            vec![Finding::warning(
                "missing-subtitle",
                format!("expected {declared} subtitle track(s) but media probe found 0"),
            )]
        } else {
            Vec::new()
        }
    }
}

/// Scan a list of frame timecodes (`HH:MM:SS:FF` or `HH:MM:SS;FF`) at `fps`.
///
/// Reports:
/// - `invalid-timecode` (error) for unparseable entries;
/// - `timecode-discontinuity` (warning) where consecutive frame numbers do not differ by +1
///   (gap, duplicate, or backward jump).
pub fn timecode_discontinuities(timecodes: &[&str], fps: f64) -> Vec<Finding> {
    let mut out = Vec::new();
    let mut prev: Option<(u64, String)> = None;
    for (i, raw) in timecodes.iter().enumerate() {
        match timecode::Timecode::parse(raw) {
            Err(e) => out.push(Finding::error(
                "invalid-timecode",
                format!("timecode[{i}] '{raw}': {e}"),
            )),
            Ok(tc) => {
                let frame = tc.to_frame_number(fps);
                if let Some((prev_frame, prev_text)) = &prev {
                    let delta = frame as i128 - *prev_frame as i128;
                    if delta != 1 {
                        let kind = if delta <= 0 { "duplicate/backward" } else { "gap" };
                        out.push(Finding::warning(
                            "timecode-discontinuity",
                            format!(
                                "timecode discontinuity from index {} ('{prev_text}') to {i} ('{raw}'): {delta:+} frame(s), expected +1 ({kind})",
                                i.saturating_sub(1)
                            ),
                        ));
                    }
                }
                prev = Some((frame, (*raw).to_string()));
            }
        }
    }
    out
}

/// Scan a list of frame timestamps in milliseconds.
///
/// The expected step is one frame at `fps` (`1000 / fps` ms); integer-millisecond rounding
/// jitter up to 1.5 ms is tolerated. Non-monotonic or gapped timestamps produce
/// `timecode-discontinuity` warnings.
pub fn millis_discontinuities(frame_times_ms: &[u64], fps: f64) -> Vec<Finding> {
    const TOLERANCE_MS: f64 = 1.5;
    let mut out = Vec::new();
    if frame_times_ms.len() < 2 || !(fps > 0.0) || !fps.is_finite() {
        return out;
    }
    let expected = 1000.0 / fps;
    let expected_i = expected.round() as i128;
    for (i, pair) in frame_times_ms.windows(2).enumerate() {
        let (prev, cur) = (pair[0], pair[1]);
        let delta = cur as i128 - prev as i128;
        if delta <= 0 || (delta as f64 - expected).abs() > TOLERANCE_MS {
            let kind = if delta <= 0 { "duplicate/backward" } else { "gap" };
            out.push(Finding::warning(
                "timecode-discontinuity",
                format!(
                    "timecode discontinuity from index {i} ({prev} ms) to {} ({cur} ms): {delta:+} ms, expected +{expected_i} ms ({kind})",
                    i + 1
                ),
            ));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FixedProvider {
        name: &'static str,
        finding: Finding,
    }

    impl AnalysisProvider for FixedProvider {
        fn name(&self) -> &str {
            self.name
        }
        fn analyze(&self, _ctx: &AnalysisContext<'_>) -> Vec<Finding> {
            vec![self.finding.clone()]
        }
    }

    #[test]
    fn severity_and_finding_json() {
        assert_eq!(Severity::Info.to_string(), "info");
        assert_eq!(Severity::Warning.as_str(), "warning");
        assert_eq!(Severity::Error.as_str(), "error");
        let f = Finding::warning("missing-subtitle", "none found");
        assert_eq!(f.severity, Severity::Warning);
        assert_eq!(f.id, "missing-subtitle");
        assert_eq!(f.message, "none found");
        let v = f.to_json();
        assert_eq!(v["severity"], "warning");
        assert_eq!(v["id"], "missing-subtitle");
        assert_eq!(v["message"], "none found");
    }

    #[test]
    fn custom_providers_run_in_registration_order() {
        let mut engine = AnalysisEngine::empty();
        assert!(engine.provider_names().is_empty());
        engine.register(Box::new(FixedProvider {
            name: "first",
            finding: Finding::info("a", "one"),
        }));
        engine.register(Box::new(FixedProvider {
            name: "second",
            finding: Finding::error("b", "two"),
        }));
        assert_eq!(engine.provider_names(), vec!["first", "second"]);
        let findings = engine.run(&AnalysisContext::new("x.bin", b""));
        assert_eq!(findings.len(), 2);
        assert_eq!(findings[0].id, "a");
        assert_eq!(findings[1].id, "b");
    }

    #[test]
    fn v1_engine_has_expected_providers() {
        let engine = AnalysisEngine::v1();
        assert_eq!(engine.provider_names(), vec!["container-sanity", "missing-subtitle"]);
        let default_engine = AnalysisEngine::default();
        assert_eq!(default_engine.provider_names(), engine.provider_names());
    }

    #[test]
    fn short_lists_and_bad_fps_are_handled() {
        assert!(timecode_discontinuities(&[], 25.0).is_empty());
        assert!(timecode_discontinuities(&["00:00:00:00"], 25.0).is_empty());
        assert!(millis_discontinuities(&[], 25.0).is_empty());
        assert!(millis_discontinuities(&[0], 25.0).is_empty());
        assert!(millis_discontinuities(&[0, 0], 0.0).is_empty());
        assert!(millis_discontinuities(&[0, 0], f64::NAN).is_empty());
    }
}
