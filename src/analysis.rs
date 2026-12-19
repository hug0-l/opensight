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
    Mxf(crate::mxf::MxfInfo),
    Gxf(crate::gxf::GxfInfo),
    MpegPs(crate::mpegps::MpegPsInfo),
    Asf(crate::asf::AsfInfo),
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
            MediaProbe::Mxf(_) => "MXF",
            MediaProbe::Gxf(_) => "GXF",
            MediaProbe::MpegPs(_) => "MPEG-PS",
            MediaProbe::Asf(_) => "ASF",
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
            MediaProbe::Mxf(_) | MediaProbe::Gxf(_) => Some(0),
            MediaProbe::MpegPs(_) | MediaProbe::Asf(_) => Some(0),
        }
    }

    /// Number of audio streams declared by the container, when known. Images: `None`.
    pub fn audio_count(&self) -> Option<usize> {
        match self {
            MediaProbe::IsoBmff(i) => Some(i.audio_tracks),
            MediaProbe::Wav(_) => Some(1),
            MediaProbe::MpegTs(t) => Some(t.audio_streams),
            MediaProbe::Avi(a) => Some(a.audio_streams),
            MediaProbe::Ebml(e) => Some(e.audio_tracks),
            MediaProbe::Image(_) => None,
            MediaProbe::Mxf(m) => Some(m.audio_track_count()),
            MediaProbe::Gxf(g) => Some(g.audio_tracks),
            MediaProbe::MpegPs(p) => Some(p.audio_streams),
            MediaProbe::Asf(a) => Some(a.audio_streams),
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
    if let Ok(info) = crate::mpegps::probe_mpegps(bytes) {
        return Some(MediaProbe::MpegPs(info));
    }
    if let Ok(info) = crate::asf::probe_asf(bytes) {
        return Some(MediaProbe::Asf(info));
    }
    if let Ok(info) = crate::mxf::probe_mxf(bytes) {
        return Some(MediaProbe::Mxf(info));
    }
    if let Ok(info) = crate::gxf::probe_gxf(bytes) {
        return Some(MediaProbe::Gxf(info));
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

    /// The v1 provider set: container sanity + conflict detectors + missing-subtitle.
    pub fn v1() -> Self {
        let mut engine = Self::empty();
        engine.register(Box::new(ContainerSanityProvider));
        engine.register(Box::new(ConflictProvider));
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
                        "MPEG-TS: {} packet(s), {} program(s), {} video / {} audio / {} subtitle stream(s), {} PES packet(s), {} PCR sample(s)",
                        t.packets,
                        t.programs,
                        t.video_streams,
                        t.audio_streams,
                        t.subtitle_streams,
                        t.pes_packets,
                        t.pcr_samples
                    ),
                ));
                if t.programs == 0 {
                    out.push(Finding::warning(
                        "ts-no-programs",
                        "MPEG-TS: no programs found in PAT",
                    ));
                }
                if t.video_streams + t.audio_streams + t.subtitle_streams == 0 {
                    out.push(Finding::warning(
                        "ts-no-elementary-streams",
                        "MPEG-TS: PMT declares no audio/video elementary streams",
                    ));
                }
                if t.pes_packets > 0 && t.pcr_samples == 0 {
                    out.push(Finding::warning(
                        "ts-no-pcr",
                        "MPEG-TS: elementary PES packets are present but no PCR samples were found in adaptation fields",
                    ));
                }
                let unknown: Vec<u16> = t
                    .streams
                    .iter()
                    .filter(|s| s.kind == "unknown")
                    .map(|s| s.pid)
                    .collect();
                if !unknown.is_empty() {
                    out.push(Finding::warning(
                        "ts-unknown-stream-type",
                        format!(
                            "MPEG-TS: PMT declares unrecognised stream type(s) on PID(s) {}",
                            unknown.iter().map(|p| format!("0x{p:04X}")).collect::<Vec<_>>().join(", ")
                        ),
                    ));
                }
                for s in &t.streams {
                    if !s.languages.is_empty() {
                        out.push(Finding::info(
                            "ts-stream-language",
                            format!(
                                "MPEG-TS: PID 0x{:04X} ({}) language {}",
                                s.pid,
                                s.codec,
                                s.languages.join(", ")
                            ),
                        ));
                    }
                }
                if t.scte35_packets > 0 || t.streams.iter().any(|s| s.kind == "scte35") {
                    out.push(Finding::info(
                        "ts-scte35",
                        format!(
                            "MPEG-TS: SCTE-35 present: {} section packet(s), {} splice event(s)",
                            t.scte35_packets, t.scte35_events
                        ),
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
            MediaProbe::Mxf(m) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "MXF: {} ({}), {} video / {} audio essence descriptor(s), {} KLV packet(s)",
                        m.operational_pattern_name,
                        m.operational_pattern,
                        m.video_track_count(),
                        m.audio_track_count(),
                        m.klv_packets
                    ),
                ));
                if m.video_track_count() + m.audio_track_count() == 0 {
                    out.push(Finding::warning(
                        "mxf-no-essence-descriptors",
                        "MXF: no CDCI/RGBA/MPEG-2/AVC video or PCM/Wave audio descriptors found in header metadata",
                    ));
                }
                if m.essence_containers.is_empty() {
                    out.push(Finding::warning(
                        "mxf-no-essence-containers",
                        "MXF: partition pack declares no essence containers",
                    ));
                }
                if m.footer_partition == 0 {
                    out.push(Finding::warning(
                        "mxf-no-footer-partition",
                        "MXF: partition pack footer partition offset is zero (possibly incomplete file)",
                    ));
                }
            }
            MediaProbe::Gxf(g) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "GXF: {} video / {} audio / {} data track(s), {} media packet(s), {}/{} fps",
                        g.video_tracks, g.audio_tracks, g.data_tracks, g.media_packets, g.fps_num, g.fps_den
                    ),
                ));
                if g.video_tracks + g.audio_tracks == 0 {
                    out.push(Finding::warning("gxf-no-tracks", "GXF: MAP packet declares no video or audio tracks"));
                }
                if !g.has_eos {
                    out.push(Finding::warning("gxf-no-eos", "GXF: no EOS packet found (possibly truncated stream)"));
                }
            }
            MediaProbe::MpegPs(p) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "MPEG-PS: {} pack header(s), {} PES packet(s), {} video / {} audio stream(s), {} payload byte(s)",
                        p.pack_headers, p.pes_packets, p.video_streams, p.audio_streams, p.stream_payload_bytes
                    ),
                ));
                if p.video_streams + p.audio_streams == 0 {
                    out.push(Finding::warning("ps-no-streams", "MPEG-PS: no audio or video PES streams found"));
                }
                if p.pack_headers > 0 && p.pes_packets == 0 {
                    out.push(Finding::warning("ps-no-pes", "MPEG-PS: pack headers present but no PES packets"));
                }
            }
            MediaProbe::Asf(a) => {
                out.push(Finding::info(
                    "container-ok",
                    format!(
                        "ASF: {} video / {} audio stream(s), {} ms, max bitrate {} bit/s",
                        a.video_streams, a.audio_streams, a.duration_millis, a.max_bitrate
                    ),
                ));
                if a.video_streams + a.audio_streams == 0 {
                    out.push(Finding::warning("asf-no-streams", "ASF: header declares no audio or video streams"));
                }
                if a.data_object_offset.is_none() {
                    out.push(Finding::warning("asf-no-data-object", "ASF: no Data Object found after Header Object"));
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

// ---------------------------------------------------------------------------
// SW-04 container-vs-essence conflict detectors
// ---------------------------------------------------------------------------

/// One of the 20 documented `…Conflict` identifiers (evidence §4.3).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ConflictSpec {
    /// Conflict identifier exactly as named by the executable (`…Conflict`).
    pub id: &'static str,
    /// True when `inspector.xml` surfaces this conflict inline (14 of 20); the six
    /// others exist only in the executable.
    pub inline: bool,
    /// Description template (or documented fragment) from `the original executable`.
    pub template: &'static str,
    /// `literal` = full sentence documented; `fragment` = shared template family whose
    /// exact full wording was not extracted; `inferred` = mapping inferred from a
    /// shared template family.
    pub template_status: &'static str,
    /// `the original executable` string offset listed in the evidence (0 = not listed).
    pub evidence_offset: u32,
    /// Compared property label (derived).
    pub property: &'static str,
}

impl ConflictSpec {
    pub fn to_json(&self) -> Value {
        json!({
            "id": self.id,
            "inline": self.inline,
            "template": self.template,
            "template_status": self.template_status,
            "evidence_offset": self.evidence_offset,
            "property": self.property,
        })
    }
}

/// The shared duration/ratio template fragment at `the original executable` 7473312.
const TEMPLATE_RATIO_FAMILY: &str = "…the %s is %d:%d, but the essence says it is %ld:%ld.";
/// The shared `%s is %s` template fragment at `the original executable` 7479312.
const TEMPLATE_SHARED_IS: &str = "%s is %s";
/// The documented frame-rate template at `the original executable` 7473808.
const TEMPLATE_FRAME_RATE: &str =
    "Conflict detected. The container says the frame rate is %d:%d, but the essence says it is %d:%d.";

/// The 20 documented conflict identifiers in evidence order (§4.3).
pub const CONFLICTS: [ConflictSpec; 20] = [
    ConflictSpec {
        id: "VideoSizeConflict",
        inline: false,
        template: "Conflict detected. The container says the dimensions are %dx%d, but the essence says the dimensions are %dx%d.",
        template_status: "literal",
        evidence_offset: 7473456,
        property: "dimensions",
    },
    ConflictSpec {
        id: "DurationConflict",
        inline: true,
        template: TEMPLATE_RATIO_FAMILY,
        template_status: "fragment",
        evidence_offset: 7473312,
        property: "duration",
    },
    ConflictSpec {
        id: "FrameCountConflict",
        inline: false,
        template: TEMPLATE_RATIO_FAMILY,
        template_status: "inferred",
        evidence_offset: 7473312,
        property: "frame count",
    },
    ConflictSpec {
        id: "TimeScaleConflict",
        inline: false,
        template: "Conflict detected. The container says the time scale is %lld, but the essence says it is %lld.",
        template_status: "literal",
        evidence_offset: 7474064,
        property: "time scale",
    },
    ConflictSpec {
        id: "FormatConflict",
        inline: false,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "format",
    },
    ConflictSpec {
        id: "BitRateConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "bit rate",
    },
    ConflictSpec {
        id: "BitDepthConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "bit depth",
    },
    ConflictSpec {
        id: "SubsamplingConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "subsampling",
    },
    ConflictSpec {
        id: "ColorSpaceConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "color space",
    },
    ConflictSpec {
        id: "ColorPrimariesConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "color primaries",
    },
    ConflictSpec {
        id: "ColorMatrixCoefficientsConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "color matrix coefficients",
    },
    ConflictSpec {
        id: "ColorTransferCharacteristicsConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "color transfer characteristics",
    },
    ConflictSpec {
        id: "RangeConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "range",
    },
    ConflictSpec {
        id: "AlphaChannelConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "alpha channel",
    },
    ConflictSpec {
        id: "LanguageConflict",
        inline: true,
        template: "Conflict detected. The container says the language is %s, but the essence says it is %s.",
        template_status: "literal",
        evidence_offset: 7473968,
        property: "language",
    },
    ConflictSpec {
        id: "FrameRateAndFieldOrderConflict",
        inline: true,
        template: TEMPLATE_FRAME_RATE,
        template_status: "literal",
        evidence_offset: 7473808,
        property: "frame rate and field order",
    },
    ConflictSpec {
        id: "FramerateConflict",
        inline: false,
        template: TEMPLATE_FRAME_RATE,
        template_status: "inferred",
        evidence_offset: 7473808,
        property: "frame rate",
    },
    ConflictSpec {
        id: "FieldOrderConflict",
        inline: false,
        template: "shared %s is %s / frame-rate template family",
        template_status: "inferred",
        evidence_offset: 0,
        property: "field order",
    },
    ConflictSpec {
        id: "PixelAspectRatioConflict",
        inline: true,
        template: TEMPLATE_SHARED_IS,
        template_status: "inferred",
        evidence_offset: 7479312,
        property: "pixel aspect ratio",
    },
    ConflictSpec {
        id: "CleanApertureConflict",
        inline: true,
        template: "Conflict detected. The container says the clean aperture is L:%d,T:%d,R:%d,B:%d, but the essence says it is L:%d,T:%d,R:%d,B:%d.",
        template_status: "literal",
        evidence_offset: 7473664,
        property: "clean aperture",
    },
];

/// Look up one of the 20 documented conflict specs by id.
pub fn conflict_spec(id: &str) -> Option<&'static ConflictSpec> {
    CONFLICTS.iter().find(|c| c.id == id)
}

/// Per-ID detector status: `(implementation_status, source, formats)`.
///
/// * `implemented` — direct container-vs-essence pair parsed by the native probes.
/// * `implemented_derived` — the executable has no isolated helper for this ID
///   (or it is an aggregate); OpenSight derives it from parsed metadata.
/// * `gap` — no detector.
pub fn conflict_implementation(id: &str) -> (&'static str, &'static str, &'static str) {
    match id {
        "VideoSizeConflict" => (
            "implemented",
            "ISO-BMFF tkhd display size vs visual sample entry width/height; AVI avih vs strf BITMAPINFOHEADER",
            "ISO-BMFF, AVI",
        ),
        "DurationConflict" => (
            "implemented",
            "AVI avih duration (frames x microseconds) vs strh length x scale/rate; ISO-BMFF tkhd duration (movie timescale) vs mdhd duration (media timescale)",
            "AVI, ISO-BMFF",
        ),
        "FrameCountConflict" => (
            "implemented_derived",
            "AVI avih total frames vs strh dwLength; ISO-BMFF stts sample count vs stsz sample count (derived: no direct helper isolated in the aggregator)",
            "AVI, ISO-BMFF",
        ),
        "TimeScaleConflict" => (
            "implemented",
            "ISO-BMFF audio mdhd media timescale vs audio sample-entry sample rate",
            "ISO-BMFF",
        ),
        "FormatConflict" => (
            "implemented",
            "AVI strh fccHandler vs strf biCompression; ISO-BMFF sample-entry fourcc vs codec configuration box family (avcC/hvcC/vpcC/av1C)",
            "AVI, ISO-BMFF",
        ),
        "BitRateConflict" => (
            "implemented",
            "AVI audio strh dwRate/dwScale vs WAVEFORMATEX nAvgBytesPerSec; ISO-BMFF btrt avgBitrate vs stsz-derived average bitrate",
            "AVI, ISO-BMFF",
        ),
        "BitDepthConflict" => (
            "implemented",
            "ISO-BMFF audio sample-entry samplesize vs PCM codec fourcc (sowt/twos/in24/in32/fl32/fl64); ISO-BMFF cross-track codec bit depth from avcC SPS / hvcC / vpcC / av1C; AVI PCM block align vs WAVEFORMATEX wBitsPerSample",
            "ISO-BMFF, AVI",
        ),
        "SubsamplingConflict" => (
            "implemented",
            "ISO-BMFF cross-track chroma_format from codec configuration (avcC SPS / hvcC / vpcC / av1C)",
            "ISO-BMFF",
        ),
        "ColorSpaceConflict" => (
            "implemented_derived",
            "ISO-BMFF opaque ICC colr (prof/rICC) and cross-track colour_type mismatch (derived: no ColorspaceContext exists in the executable)",
            "ISO-BMFF",
        ),
        "ColorPrimariesConflict" => (
            "implemented",
            "ISO-BMFF colr primaries unspecified/reserved/unknown and cross-track nclx/nclc mismatch (value 2 compared normally per helper rule)",
            "ISO-BMFF",
        ),
        "ColorMatrixCoefficientsConflict" => (
            "implemented",
            "ISO-BMFF colr matrix unspecified/reserved/unknown and cross-track nclx/nclc mismatch (value 2 compared normally per helper rule)",
            "ISO-BMFF",
        ),
        "ColorTransferCharacteristicsConflict" => (
            "implemented",
            "ISO-BMFF colr transfer unspecified/reserved/unknown and cross-track nclx/nclc mismatch (value 2 compared normally per helper rule)",
            "ISO-BMFF",
        ),
        "RangeConflict" => (
            "implemented",
            "ISO-BMFF colr nclx full_range_flag vs AVC SPS VUI video_full_range_flag, and cross-track full_range mismatch",
            "ISO-BMFF",
        ),
        "AlphaChannelConflict" => (
            "implemented",
            "ISO-BMFF visual sample-entry depth 32 vs non-alpha codec fourcc; AVI 32-bit strf biBitCount vs non-alpha compressed video codec (heuristic around HasAlphaChannel + object type check)",
            "ISO-BMFF, AVI",
        ),
        "LanguageConflict" => (
            "implemented",
            "ISO-BMFF mdhd 3-letter language vs elng extended language tag on video and audio tracks (und/backtick skipped)",
            "ISO-BMFF",
        ),
        "FrameRateAndFieldOrderConflict" => (
            "implemented_derived",
            "AVI avih microseconds-per-frame vs strh dwRate/dwScale (composite frame-rate/field-order detector)",
            "AVI",
        ),
        "FramerateConflict" => (
            "implemented",
            "ISO-BMFF stts-derived frame rate (samples x timescale / duration) vs AVC SPS VUI timing info; GXF video track fps vs material fps",
            "ISO-BMFF, GXF",
        ),
        "FieldOrderConflict" => (
            "implemented",
            "ISO-BMFF fiel box field count (interlaced/progressive) vs AVC SPS frame_mbs_only_flag",
            "ISO-BMFF",
        ),
        "PixelAspectRatioConflict" => (
            "implemented",
            "ISO-BMFF pasp hSpacing:vSpacing vs PAR implied by tkhd display dimensions and visual sample-entry dimensions",
            "ISO-BMFF",
        ),
        "CleanApertureConflict" => (
            "implemented",
            "ISO-BMFF clap clean aperture size vs tkhd display dimensions, with the clap rectangle computed inside the sample-entry dimensions",
            "ISO-BMFF",
        ),
        _ => ("gap", "unknown conflict id", ""),
    }
}

/// `GET /api/conflicts/schema` payload: the 20 documented conflict IDs with
/// inspector-inline flag, documented template/draft status and offset,
/// per-ID implementation status/source, plus honest notes on remaining gaps.
pub fn conflict_schema_json() -> Value {
    let conflicts: Vec<Value> = CONFLICTS
        .iter()
        .map(|c| {
            let (status, source, formats) = conflict_implementation(c.id);
            let mut v = c.to_json();
            if let Some(obj) = v.as_object_mut() {
                obj.insert("implemented".into(), json!(status != "gap"));
                obj.insert("implementation_status".into(), json!(status));
                obj.insert("detector_source".into(), json!(source));
                obj.insert("detector_formats".into(), json!(formats));
            }
            v
        })
        .collect();
    let implemented_checks: Vec<Value> = CONFLICTS
        .iter()
        .map(|c| {
            let (status, source, formats) = conflict_implementation(c.id);
            json!({"id": c.id, "status": status, "source": source, "formats": formats})
        })
        .chain([
            json!({"id": "missing-audio", "status": "own", "source": "declared audio tracks vs probe audio count (not one of the 20 documented IDs)", "formats": "all"}),
            json!({"id": "missing-subtitle", "status": "own", "source": "declared/expected subtitles vs probe count (existing provider, not a documented ID)", "formats": "all"}),
        ])
        .collect();
    json!({
        "kind": "conflicts schema",
        "source": "cleanroom-spec/evidence/switch-export-analysis-gaps.md §4.3 (SW-04) + impl-study-switch.md §5",
        "count": CONFLICTS.len(),
        "inline_count": CONFLICTS.iter().filter(|c| c.inline).count(),
        "implemented_count": CONFLICTS.iter().filter(|c| conflict_implementation(c.id).0 != "gap").count(),
        "gap_count": CONFLICTS.iter().filter(|c| conflict_implementation(c.id).0 == "gap").count(),
        "executable_only": CONFLICTS.iter().filter(|c| !c.inline).map(|c| c.id).collect::<Vec<_>>(),
        "conflicts": conflicts,
        "implemented_checks": implemented_checks,
        "gaps": [
            {"scope": "formats", "detail": "No independent container and essence values are parsed for WAV, Matroska, images, MPEG-PS, ASF, MXF or MPEG-TS yet; detectors for those containers emit nothing rather than guessing."},
            {"scope": "MP4 video bit depth", "detail": "Container-side video bit depth is not compared within a single track because VisualSampleEntry.depth carries pixel-layout depth (24/32), not codec bit depth; bit depth is compared across video tracks via codec configuration boxes, and audio within-track via samplesize vs PCM fourcc."},
            {"scope": "Audio/AVI sub-properties", "detail": "AVI sub-sampling, field order and language have no second parsed source; those detectors are MP4-only."},
            {"scope": "direction", "detail": "The executable's PropertyContext 1 vs 2 side mapping is not labeled; OpenSight labels track/header-derived values 'container' and codec/bitstream/sample-entry values 'essence'."}
        ],
        "notes": [
            "The executable names 20 .Conflict identifiers; inspector.xml surfaces 14 inline and six exist only in the binary.",
            "Five full description templates are literal in the evidence (VideoSize, TimeScale, Language, FrameRateAndFieldOrder, CleanAperture); DurationConflict is documented only as the shared duration/ratio fragment and the remaining properties map to the shared '%s is %s' fragment family. Wording used for those findings is derived from the documented 'container says X, essence says Y' description.",
            "The payload carries no tolerance, unit, comparison rule or per-container table (evidence gap 18); the concrete checks are clean-room heuristics over what the native probes parse (bitrate 10%/5%, duration 1%/50 ms/20 ms, framerate 1%, PAR 2%).",
            "Implemented detectors parse: ISO-BMFF tkhd/mvhd/mdhd/elng/stts/stsz/stsd/colr/pasp/clap/btrt/fiel and codec config (avcC SPS, hvcC, vpcC, av1C); AVI avih/strh/strf video and audio; GXF material/track fps.",
            "FrameCountConflict, ColorSpaceConflict and FrameRateAndFieldOrderConflict are marked implemented_derived: the executable has no isolated comparison helper for them in the recovered aggregator.",
            "No literal missing-subtitle or timecode-discontinuity detector was found in the payload (evidence gap 17); those findings are OpenSight's own and are not among the 20 IDs."
        ]
    })
}

/// Recovered equality policy for metric/enum/format conflict helpers: equal values or
/// either value 0 never conflict. Value `2` means "unknown" and is ignored, except for
/// the three color-description properties where the literal code 2 is meaningful.
pub fn conflict_value_differs(a: u32, b: u32, color_property: bool) -> bool {
    if a == b || a == 0 || b == 0 {
        return false;
    }
    if !color_property && (a == 2 || b == 2) {
        return false;
    }
    true
}

/// Rational helper: cross-multiplies; zero numerators/denominators never conflict.
pub fn conflict_ratio_differs(an: i64, ad: i64, bn: i64, bd: i64) -> bool {
    if ad == 0 || bd == 0 || an == 0 || bn == 0 {
        return false;
    }
    an.saturating_mul(bd) != bn.saturating_mul(ad)
}

/// Language helper: conflicts only when 3-character codes differ and neither is
/// `und` nor the backtick placeholder.
pub fn conflict_language_differs(a: &str, b: &str) -> bool {
    let norm = |s: &str| s.trim().to_ascii_lowercase();
    let (a, b) = (norm(a), norm(b));
    if a == b || a.len() != 3 || b.len() != 3 {
        return false;
    }
    if a == "und" || b == "und" || a == "```" || b == "```" {
        return false;
    }
    true
}

fn conflict_finding(out: &mut Vec<Finding>, id: &str, message: String) {
    // Every documented conflict detector is a warning-row detector (yellow warning icon).
    debug_assert!(conflict_spec(id).is_some(), "unknown conflict id {id}");
    out.push(Finding::warning(id, message));
}

fn reduce_ratio(mut a: u64, mut b: u64) -> (u64, u64) {
    if a == 0 || b == 0 {
        return (a, b);
    }
    let mut x = a;
    let mut y = b;
    while y != 0 {
        let t = x % y;
        x = y;
        y = t;
    }
    a /= x;
    b /= x;
    (a, b)
}

fn relative_diff(a: f64, b: f64) -> f64 {
    let max = a.abs().max(b.abs());
    if max <= 0.0 {
        0.0
    } else {
        (a - b).abs() / max
    }
}

/// Compare a 3-letter `mdhd` language code against an `elng` extended tag
/// (`en-US`, `eng`, ...). Conflicts only when the primary subtag disagrees.
fn language_tag_differs(mdhd: &str, elng: &str) -> bool {
    let short = mdhd.trim().to_ascii_lowercase();
    let long = elng.trim().to_ascii_lowercase();
    if short.len() != 3 || long.is_empty() {
        return false;
    }
    if short == "und" || short == "```" {
        return false;
    }
    let primary = long.split('-').next().unwrap_or("");
    if primary.is_empty() || primary == "und" || primary == "```" {
        return false;
    }
    if primary.len() >= 3 {
        primary[..3] != short
    } else {
        // ISO 639-1 two-letter tag: compare against the first two letters of the
        // ISO 639-2/T three-letter code (en <-> eng, fr <-> fra, de <-> deu).
        !short.starts_with(primary)
    }
}

fn config_family(config_box: &str) -> Option<(&'static str, &'static [&'static str])> {
    match config_box {
        "avcC" => Some(("avc1", &["avc1", "avc3", "avc2", "avc4"])),
        "hvcC" => Some(("hvc1", &["hvc1", "hev1"])),
        "vpcC" => Some(("vp09", &["vp09"])),
        "av1C" => Some(("av01", &["av01"])),
        _ => None,
    }
}

fn range_name(full: bool) -> &'static str {
    if full {
        "Full"
    } else {
        "Limited"
    }
}

/// ISO-BMFF: container-declared track/display/colour/sample-entry fields compared
/// against essence codec configuration (SPS/hvcC/vpcC/av1C), sample tables,
/// `pasp`/`clap`/`btrt`/`fiel` boxes, and cross-track comparisons.
fn iso_bmff_conflicts(info: &mp4::Mp4Info, out: &mut Vec<Finding>) {
    if let (Some(dw), Some(dh), Some(vw), Some(vh)) =
        (info.display_width, info.display_height, info.video_width, info.video_height)
    {
        if dw != vw || dh != vh {
            conflict_finding(
                out,
                "VideoSizeConflict",
                format!(
                    "Conflict detected. The container says the dimensions are {dw}x{dh}, but the essence says the dimensions are {vw}x{vh}."
                ),
            );
        }
    }
    for colour in &info.video_colour {
        if matches!(colour.colour_type.as_str(), "prof" | "rICC") {
            conflict_finding(
                out,
                "ColorSpaceConflict",
                format!(
                    "Conflict detected. The container carries an opaque ICC colour profile ('{}'), so the essence colour space cannot be verified against the container metadata.",
                    colour.colour_type
                ),
            );
            continue;
        }
        if !matches!(colour.colour_type.as_str(), "nclx" | "nclc") {
            continue;
        }
        if let Some(p) = colour.primaries {
            let name = mp4::colour_primaries_name(p);
            let unknown = matches!(p, 0 | 2 | 3) || p > 22 || matches!(name, "Reserved" | "Unknown");
            if unknown {
                conflict_finding(
                    out,
                    "ColorPrimariesConflict",
                    format!(
                        "Conflict detected. The container says the color primaries is {name} ({p}), but the essence colour metadata is unknown."
                    ),
                );
            }
        }
        if let Some(t) = colour.transfer {
            let name = mp4::transfer_characteristics_name(t);
            let unknown = matches!(t, 0 | 2 | 3) || t > 18 || matches!(name, "Reserved" | "Unknown");
            if unknown {
                conflict_finding(
                    out,
                    "ColorTransferCharacteristicsConflict",
                    format!(
                        "Conflict detected. The container says the color transfer characteristics is {name} ({t}), but the essence colour metadata is unknown."
                    ),
                );
            }
        }
        if let Some(m) = colour.matrix {
            let name = mp4::matrix_coefficients_name(m);
            let unknown = matches!(m, 2 | 3) || m > 14 || matches!(name, "Reserved" | "Unknown");
            if unknown {
                conflict_finding(
                    out,
                    "ColorMatrixCoefficientsConflict",
                    format!(
                        "Conflict detected. The container says the color matrix coefficients is {name} ({m}), but the essence colour metadata is unknown."
                    ),
                );
            }
        }
    }

    // Cross-track colour mismatch: when multiple video tracks carry explicit
    // colour boxes, differing values between tracks are container-level conflicts.
    if info.video_colour.len() > 1 {
        let first = &info.video_colour[0];
        for other in &info.video_colour[1..] {
            if !first.colour_type.is_empty() && !other.colour_type.is_empty() && first.colour_type != other.colour_type {
                conflict_finding(
                    out,
                    "ColorSpaceConflict",
                    format!(
                        "Conflict detected. Video track 1 says the color space is {}, but another video track says {}.",
                        first.colour_type, other.colour_type
                    ),
                );
            }
            if matches!(first.colour_type.as_str(), "nclx" | "nclc") && matches!(other.colour_type.as_str(), "nclx" | "nclc") {
                if let (Some(a), Some(b)) = (first.primaries, other.primaries) {
                    if conflict_value_differs(a as u32, b as u32, true) {
                        conflict_finding(
                            out,
                            "ColorPrimariesConflict",
                            format!(
                                "Conflict detected. Video track 1 says the color primaries is {} ({a}), but another video track says {} ({b}).",
                                mp4::colour_primaries_name(a),
                                mp4::colour_primaries_name(b)
                            ),
                        );
                    }
                }
                if let (Some(a), Some(b)) = (first.transfer, other.transfer) {
                    if conflict_value_differs(a as u32, b as u32, true) {
                        conflict_finding(
                            out,
                            "ColorTransferCharacteristicsConflict",
                            format!(
                                "Conflict detected. Video track 1 says the transfer characteristics is {} ({a}), but another video track says {} ({b}).",
                                mp4::transfer_characteristics_name(a),
                                mp4::transfer_characteristics_name(b)
                            ),
                        );
                    }
                }
                if let (Some(a), Some(b)) = (first.matrix, other.matrix) {
                    if conflict_value_differs(a as u32, b as u32, true) {
                        conflict_finding(
                            out,
                            "ColorMatrixCoefficientsConflict",
                            format!(
                                "Conflict detected. Video track 1 says the matrix coefficients is {} ({a}), but another video track says {} ({b}).",
                                mp4::matrix_coefficients_name(a),
                                mp4::matrix_coefficients_name(b)
                            ),
                        );
                    }
                }
            }
            if let (Some(a), Some(b)) = (first.full_range, other.full_range) {
                if a != b {
                    conflict_finding(
                        out,
                        "RangeConflict",
                        format!(
                            "Conflict detected. Video track 1 says the range is {}, but another video track says {}.",
                            range_name(a),
                            range_name(b)
                        ),
                    );
                }
            }
        }
    }

    // Per-video-track container vs essence checks.
    for (idx, vt) in info.video_track_info.iter().enumerate() {
        let colour = info.video_colour.get(idx);
        // Duration: tkhd (movie timescale) vs mdhd (media timescale).
        if info.timescale > 0 {
            if let (Some(td), Some(md), Some(mts)) = (vt.tkhd_duration, vt.media_duration, vt.media_timescale) {
                if td > 0 && md > 0 && mts > 0 {
                    let container_ms = td as f64 * 1000.0 / info.timescale as f64;
                    let essence_ms = md as f64 * 1000.0 / mts as f64;
                    let tolerance = (container_ms.max(essence_ms) * 0.01).max(50.0);
                    if (container_ms - essence_ms).abs() > tolerance {
                        conflict_finding(
                            out,
                            "DurationConflict",
                            format!(
                                "Conflict detected. The container says the duration is {:.0} ms, but the essence says it is {:.0} ms.",
                                container_ms, essence_ms
                            ),
                        );
                    }
                }
            }
        }
        // Frame count: stts sample count vs stsz sample count.
        if let (Some(stts_samples), Some(stsz_samples)) = (vt.stts_samples, vt.stsz_samples) {
            if stts_samples > 0 && stsz_samples > 0 && stts_samples != stsz_samples {
                conflict_finding(
                    out,
                    "FrameCountConflict",
                    format!(
                        "Conflict detected. The container says the frame count is {stts_samples}, but the essence says it is {stsz_samples}."
                    ),
                );
            }
        }
        // Format: sample-entry fourcc vs codec configuration box family.
        if let Some(cfg) = &vt.codec_config {
            if let Some((essence_fourcc, family)) = config_family(&cfg.config_box) {
                if !family.contains(&vt.codec.as_str()) {
                    conflict_finding(
                        out,
                        "FormatConflict",
                        format!(
                            "Conflict detected. The container says the format is {}, but the essence says it is {essence_fourcc}.",
                            vt.codec
                        ),
                    );
                }
            }
        }
        // Bit rate: sample-table-derived average vs btrt average bitrate.
        if let (Some(br), Some(computed)) = (&vt.bitrate, vt.sample_table_bitrate()) {
            if br.avg_bitrate > 0 && computed > 0 {
                let essence = br.avg_bitrate as f64;
                let container = computed as f64;
                if relative_diff(container, essence) > 0.10 {
                    conflict_finding(
                        out,
                        "BitRateConflict",
                        format!(
                            "Conflict detected. The container says the bit rate is {computed} bit/s, but the essence says it is {} bit/s.",
                            br.avg_bitrate
                        ),
                    );
                }
            }
        }
        // Range: colr nclx full_range vs AVC SPS VUI video_full_range_flag.
        if let (Some(c), Some(cfg)) = (colour, &vt.codec_config) {
            if let (Some(container_full), Some(essence_full)) = (c.full_range, cfg.video_full_range) {
                if container_full != essence_full {
                    conflict_finding(
                        out,
                        "RangeConflict",
                        format!(
                            "Conflict detected. The container says the range is {}, but the essence says it is {}.",
                            range_name(container_full),
                            range_name(essence_full)
                        ),
                    );
                }
            }
        }
        // Alpha: 32-bit sample-entry depth vs non-alpha codec fourcc.
        if vt.depth == Some(32) && !mp4::codec_alpha_capable(&vt.codec) {
            conflict_finding(
                out,
                "AlphaChannelConflict",
                format!(
                    "Conflict detected. The container says the alpha channel is present, but the essence says it is absent ({} has no alpha plane).",
                    vt.codec
                ),
            );
        }
        // Language: mdhd 3-letter code vs elng extended tag.
        if let (Some(lang), Some(elng)) = (vt.language.as_deref(), vt.extended_language.as_deref()) {
            if language_tag_differs(lang, elng) {
                conflict_finding(
                    out,
                    "LanguageConflict",
                    format!(
                        "Conflict detected. The container says the language is {lang}, but the essence says it is {elng}."
                    ),
                );
            }
        }
        // Framerate: sample-table fps vs bitstream timing info fps.
        if let (Some((sn, sd)), Some((tn, td))) = (vt.stts_fps(), vt.timing_fps()) {
            if tn > 0 && td > 0 {
                let container = sn as f64 / sd as f64;
                let essence = tn as f64 / td as f64;
                if relative_diff(container, essence) > 0.01 {
                    let (cn, cd) = reduce_ratio(sn, sd);
                    let (en, ed) = reduce_ratio(tn as u64, td as u64);
                    conflict_finding(
                        out,
                        "FramerateConflict",
                        format!(
                            "Conflict detected. The container says the frame rate is {cn}:{cd}, but the essence says it is {en}:{ed}."
                        ),
                    );
                }
            }
        }
        // Field order: fiel box vs AVC SPS frame_mbs_only_flag.
        if let (Some((fields, _order)), Some(cfg)) = (vt.field, &vt.codec_config) {
            if let Some(progressive_only) = cfg.frame_mbs_only {
                let container_interlaced = fields >= 2;
                let essence_interlaced = !progressive_only;
                if fields >= 1 && container_interlaced != essence_interlaced {
                    conflict_finding(
                        out,
                        "FieldOrderConflict",
                        format!(
                            "Conflict detected. The container says the field order is {}, but the essence says it is {}.",
                            if container_interlaced { "Interlaced" } else { "Progressive" },
                            if essence_interlaced { "Interlaced" } else { "Progressive" }
                        ),
                    );
                }
            }
        }
        // Pixel aspect ratio: pasp vs display/sample-entry implied PAR.
        if let (Some((h, v)), Some(tw), Some(th), Some(sw), Some(sh)) =
            (vt.pixel_aspect, vt.tkhd_width, vt.tkhd_height, vt.width, vt.height)
        {
            if h > 0 && v > 0 && tw > 0 && th > 0 && sw > 0 && sh > 0 {
                let implied_num = tw as f64 * sh as f64;
                let implied_den = th as f64 * sw as f64;
                let implied = implied_num / implied_den;
                let essence = h as f64 / v as f64;
                if relative_diff(implied, essence) > 0.02 {
                    let (in_, id_) = reduce_ratio((tw as u64) * (sh as u64), (th as u64) * (sw as u64));
                    let (eh, ev) = reduce_ratio(h as u64, v as u64);
                    conflict_finding(
                        out,
                        "PixelAspectRatioConflict",
                        format!(
                            "Conflict detected. The container says the pixel aspect ratio is {in_}:{id_}, but the essence says it is {eh}:{ev}."
                        ),
                    );
                }
            }
        }
        // Clean aperture: clap aperture size vs tkhd display dimensions.
        if let (Some(clap), Some(tw), Some(th)) = (&vt.clean_aperture, vt.tkhd_width, vt.tkhd_height) {
            let (cw, ch) = clap.size();
            if tw > 0 && th > 0 && cw > 0 && ch > 0 && ((tw as i64 - cw).abs() > 1 || (th as i64 - ch).abs() > 1) {
                let sw = vt.width.unwrap_or(tw) as i64;
                let sh = vt.height.unwrap_or(th) as i64;
                let [l, t, r, b] = clap.rect(sw, sh);
                conflict_finding(
                    out,
                    "CleanApertureConflict",
                    format!(
                        "Conflict detected. The container says the clean aperture is L:0,T:0,R:{tw},B:{th}, but the essence says it is L:{l},T:{t},R:{r},B:{b}."
                    ),
                );
            }
        }
    }

    // Cross-track bit depth / chroma subsampling from codec configuration boxes.
    if info.video_track_info.len() > 1 {
        let first = &info.video_track_info[0];
        if let Some(first_cfg) = &first.codec_config {
            for other in &info.video_track_info[1..] {
                let Some(cfg) = &other.codec_config else { continue };
                if let (Some(a), Some(b)) = (first_cfg.bit_depth_luma, cfg.bit_depth_luma) {
                    if a != b {
                        conflict_finding(
                            out,
                            "BitDepthConflict",
                            format!(
                                "Conflict detected. Video track 1 says the bit depth is {a} bit, but another video track says it is {b} bit."
                            ),
                        );
                    }
                }
                if let (Some(a), Some(b)) = (first_cfg.chroma_format, cfg.chroma_format) {
                    if a != b {
                        let name = |c: u8| match c {
                            0 => "4:0:0 (monochrome)",
                            1 => "4:2:0",
                            2 => "4:2:2",
                            3 => "4:4:4",
                            _ => "unknown",
                        };
                        conflict_finding(
                            out,
                            "SubsamplingConflict",
                            format!(
                                "Conflict detected. Video track 1 says the chroma subsampling is {}, but another video track says it is {}.",
                                name(a),
                                name(b)
                            ),
                        );
                    }
                }
            }
        }
    }

    // Audio tracks: media timescale vs sample rate, language, PCM bit depth.
    for audio in &info.audio_track_info {
        if let (Some(ts), Some(rate)) = (audio.media_timescale, audio.sample_rate) {
            if ts > 0 && rate > 0 && ts != rate {
                conflict_finding(
                    out,
                    "TimeScaleConflict",
                    format!(
                        "Conflict detected. The container says the time scale is {ts}, but the essence says it is {rate}."
                    ),
                );
            }
        }
        if let (Some(lang), Some(elng)) = (audio.language.as_deref(), audio.extended_language.as_deref()) {
            if language_tag_differs(lang, elng) {
                conflict_finding(
                    out,
                    "LanguageConflict",
                    format!(
                        "Conflict detected. The container says the language is {lang}, but the essence says it is {elng}."
                    ),
                );
            }
        }
        let implied = match audio.codec.as_str() {
            "sowt" | "twos" | "in16" | "raw " | "NONE" => Some(16u16),
            "in24" => Some(24),
            "in32" | "fl32" => Some(32),
            "fl64" => Some(64),
            _ => None,
        };
        if let (Some(sample_size), Some(essence)) = (audio.sample_size, implied) {
            if sample_size > 0 && sample_size != essence {
                conflict_finding(
                    out,
                    "BitDepthConflict",
                    format!(
                        "Conflict detected. The sample entry says the bit depth is {sample_size} bit, but the {} essence says it is {essence} bit.",
                        audio.codec
                    ),
                );
            }
        }
    }
}

/// AVI: `avih` (container main header) compared with the first video stream header
/// (`strh` rate/scale/length/handler), `strf` BITMAPINFOHEADER (essence), and
/// audio `strh`/WAVEFORMATEX pairs.
fn avi_conflicts(a: &avi::AviInfo, out: &mut Vec<Finding>) {
    if a.width > 0
        && a.height > 0
        && a.essence_width > 0
        && a.essence_height > 0
        && (a.width != a.essence_width || a.height != a.essence_height)
    {
        conflict_finding(
            out,
            "VideoSizeConflict",
            format!(
                "Conflict detected. The container says the dimensions are {}x{}, but the essence says the dimensions are {}x{}.",
                a.width, a.height, a.essence_width, a.essence_height
            ),
        );
    }
    if !a.video_handler.is_empty()
        && !a.video_compression.is_empty()
        && !a.video_handler.eq_ignore_ascii_case(&a.video_compression)
    {
        conflict_finding(
            out,
            "FormatConflict",
            format!(
                "Conflict detected. The container says the format is {}, but the essence says it is {}.",
                a.video_handler, a.video_compression
            ),
        );
    }
    if a.microseconds_per_frame > 0 && a.video_scale > 0 && a.video_rate > 0 {
        let container_fps = 1_000_000.0 / a.microseconds_per_frame as f64;
        let essence_fps = a.video_rate as f64 / a.video_scale as f64;
        if (container_fps - essence_fps).abs() > 0.01 * container_fps.max(essence_fps).max(1.0) {
            conflict_finding(
                out,
                "FrameRateAndFieldOrderConflict",
                format!(
                    "Conflict detected. The container says the frame rate is {}:{}, but the essence says it is {}:{}.",
                    1_000_000u64, a.microseconds_per_frame, a.video_rate, a.video_scale
                ),
            );
        }
    }
    if a.total_frames > 0 && a.video_length > 0 && a.total_frames != a.video_length {
        conflict_finding(
            out,
            "FrameCountConflict",
            format!(
                "Conflict detected. The container says the frame count is {}, but the essence says it is {}.",
                a.total_frames, a.video_length
            ),
        );
    }
    if a.total_frames > 0 && a.video_length > 0 && a.microseconds_per_frame > 0 && a.video_scale > 0 && a.video_rate > 0
    {
        let container_ms = a.total_frames as f64 * a.microseconds_per_frame as f64 / 1000.0;
        let essence_ms = a.video_length as f64 * a.video_scale as f64 / a.video_rate as f64 * 1000.0;
        let tolerance = (container_ms.max(essence_ms) * 0.01).max(20.0);
        if (container_ms - essence_ms).abs() > tolerance {
            conflict_finding(
                out,
                "DurationConflict",
                format!(
                    "Conflict detected. The container says the duration is {:.0} ms, but the essence says it is {:.0} ms.",
                    container_ms, essence_ms
                ),
            );
        }
    }
    for audio in &a.audio_track_info {
        // Bit rate: stream header dwRate/dwScale (bytes/s) vs WAVEFORMATEX nAvgBytesPerSec.
        if audio.strh_scale > 0 && audio.strh_rate > 0 && audio.avg_bytes_per_sec > 0 {
            let container_bps = audio.strh_rate as f64 / audio.strh_scale as f64 * 8.0;
            let essence_bps = audio.avg_bytes_per_sec as f64 * 8.0;
            if relative_diff(container_bps, essence_bps) > 0.05 {
                conflict_finding(
                    out,
                    "BitRateConflict",
                    format!(
                        "Conflict detected. The container says the bit rate is {:.0} bit/s, but the essence says it is {:.0} bit/s.",
                        container_bps, essence_bps
                    ),
                );
            }
        }
        // Bit depth: PCM block align vs WAVEFORMATEX wBitsPerSample.
        if audio.format_tag == 1 && audio.channels > 0 && audio.bits_per_sample > 0 && audio.block_align > 0 {
            let expected = (audio.channels as u32 * audio.bits_per_sample as u32 + 7) / 8;
            if audio.block_align as u32 != expected {
                let implied = (audio.block_align as u32 * 8) / audio.channels as u32;
                conflict_finding(
                    out,
                    "BitDepthConflict",
                    format!(
                        "Conflict detected. The container says the bit depth is {implied} bit, but the essence says it is {} bit.",
                        audio.bits_per_sample
                    ),
                );
            }
        }
    }
    // Uncompressed 32-bit video frames (container biBitCount) handled by a
    // non-alpha compressed codec: the depth implies alpha, the codec has none.
    if a.essence_bit_count == 32
        && !a.video_compression.is_empty()
        && !mp4::codec_alpha_capable(&a.video_compression)
    {
        conflict_finding(
            out,
            "AlphaChannelConflict",
            format!(
                "Conflict detected. The container says the alpha channel is present (32-bit frames), but the essence says it is absent ({} has no alpha plane).",
                a.video_compression
            ),
        );
    }
}

/// Container-vs-essence conflict detectors over what the native probes expose:
/// ISO-BMFF `tkhd` vs sample-entry dimensions and unspecified colour codes, AVI
/// `avih`/`strh` vs `strf` BITMAPINFOHEADER, plus declared-audio vs probe audio.
/// Formats/properties without independent container and essence values emit nothing.
pub struct ConflictProvider;

impl AnalysisProvider for ConflictProvider {
    fn name(&self) -> &str {
        "conflicts"
    }

    fn analyze(&self, ctx: &AnalysisContext<'_>) -> Vec<Finding> {
        let mut out = Vec::new();
        let Some(media) = probe_media(ctx.bytes) else {
            return out;
        };
        match &media {
            MediaProbe::IsoBmff(info) => iso_bmff_conflicts(info, &mut out),
            MediaProbe::Avi(info) => avi_conflicts(info, &mut out),
            MediaProbe::Gxf(g) => {
                if g.fps_num > 0 && g.fps_den > 0 {
                    for t in g.tracks.iter().filter(|t| t.media == "video" && t.fps_num > 0 && t.fps_den > 0) {
                        let container = g.fps_num as f64 / g.fps_den as f64;
                        let essence = t.fps_num as f64 / t.fps_den as f64;
                        if relative_diff(container, essence) > 0.01 {
                            conflict_finding(
                                &mut out,
                                "FramerateConflict",
                                format!(
                                    "Conflict detected. The container says the frame rate is {}:{}, but the essence says it is {}:{}.",
                                    g.fps_num, g.fps_den, t.fps_num, t.fps_den
                                ),
                            );
                        }
                    }
                }
            }
            _ => {}
        }
        if let Some(doc) = ctx.document {
            let declared_audio = doc.audio.len();
            if declared_audio > 0 && media.audio_count() == Some(0) {
                out.push(Finding::warning(
                    "missing-audio",
                    format!("expected {declared_audio} audio track(s) but media probe found 0"),
                ));
            }
        }
        out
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
        assert_eq!(engine.provider_names(), vec!["container-sanity", "conflicts", "missing-subtitle"]);
        let default_engine = AnalysisEngine::default();
        assert_eq!(default_engine.provider_names(), engine.provider_names());
    }

    #[test]
    fn conflict_equality_policy_matches_recovered_helpers() {
        // equal / zero never conflict
        assert!(!conflict_value_differs(5, 5, false));
        assert!(!conflict_value_differs(0, 7, false));
        assert!(!conflict_value_differs(7, 0, false));
        // value 2 = unknown -> ignored except for color properties
        assert!(!conflict_value_differs(2, 7, false));
        assert!(!conflict_value_differs(7, 2, false));
        assert!(conflict_value_differs(2, 7, true));
        assert!(conflict_value_differs(1, 2, true));
        assert!(!conflict_value_differs(2, 2, true));
        assert!(conflict_value_differs(1, 6, false));
        // rationals cross-multiply; zero denominator/numerator skip
        assert!(!conflict_ratio_differs(1, 2, 2, 4));
        assert!(conflict_ratio_differs(1, 2, 1, 3));
        assert!(!conflict_ratio_differs(1, 0, 2, 1));
        assert!(!conflict_ratio_differs(0, 1, 2, 1));
        // language: und and ``` placeholders skip
        assert!(!conflict_language_differs("eng", "eng"));
        assert!(conflict_language_differs("eng", "fra"));
        assert!(!conflict_language_differs("eng", "und"));
        assert!(!conflict_language_differs("```", "eng"));
        assert!(!conflict_language_differs("en", "fr"));
    }

    #[test]
    fn iso_bmff_detects_icc_and_cross_track_colour_conflicts() {
        let mut info = mp4::Mp4Info::default();
        info.video_colour = vec![mp4::ColourInfo {
            colour_type: "prof".into(),
            ..Default::default()
        }];
        let mut out = Vec::new();
        iso_bmff_conflicts(&info, &mut out);
        assert_eq!(out.len(), 1);
        assert_eq!(out[0].id, "ColorSpaceConflict");

        let mut info = mp4::Mp4Info::default();
        info.video_colour = vec![
            mp4::ColourInfo { colour_type: "nclx".into(), primaries: Some(1), transfer: Some(1), matrix: Some(1), full_range: None },
            mp4::ColourInfo { colour_type: "nclx".into(), primaries: Some(9), transfer: Some(1), matrix: Some(9), full_range: None },
        ];
        let mut out = Vec::new();
        iso_bmff_conflicts(&info, &mut out);
        let ids: Vec<&str> = out.iter().map(|f| f.id.as_str()).collect();
        assert!(ids.contains(&"ColorPrimariesConflict"), "{ids:?}");
        assert!(ids.contains(&"ColorMatrixCoefficientsConflict"), "{ids:?}");
        assert!(!ids.contains(&"ColorTransferCharacteristicsConflict"), "{ids:?}");
        // Value 2 is meaningful for colour properties, so it conflicts with 9.
        let mut info = mp4::Mp4Info::default();
        info.video_colour = vec![
            mp4::ColourInfo { colour_type: "nclx".into(), primaries: Some(2), ..Default::default() },
            mp4::ColourInfo { colour_type: "nclx".into(), primaries: Some(9), ..Default::default() },
        ];
        let mut out = Vec::new();
        iso_bmff_conflicts(&info, &mut out);
        assert!(out.iter().any(|f| f.id == "ColorPrimariesConflict"));
    }

    #[test]
    fn conflict_schema_lists_twenty_documented_ids() {
        let ids: Vec<&str> = CONFLICTS.iter().map(|c| c.id).collect();
        assert_eq!(ids.len(), 20);
        let mut unique = ids.clone();
        unique.sort_unstable();
        unique.dedup();
        assert_eq!(unique.len(), 20);
        assert_eq!(CONFLICTS.iter().filter(|c| c.inline).count(), 14);
        for id in [
            "VideoSizeConflict", "DurationConflict", "FrameCountConflict", "TimeScaleConflict",
            "FormatConflict", "BitRateConflict", "BitDepthConflict", "SubsamplingConflict",
            "ColorSpaceConflict", "ColorPrimariesConflict", "ColorMatrixCoefficientsConflict",
            "ColorTransferCharacteristicsConflict", "RangeConflict", "AlphaChannelConflict",
            "LanguageConflict", "FrameRateAndFieldOrderConflict", "FramerateConflict",
            "FieldOrderConflict", "PixelAspectRatioConflict", "CleanApertureConflict",
        ] {
            assert!(conflict_spec(id).is_some(), "missing {id}");
            assert!(conflict_schema_json()["conflicts"].as_array().unwrap().iter().any(|c| c["id"] == id));
        }
        assert_eq!(conflict_schema_json()["count"], 20);
        assert_eq!(conflict_schema_json()["inline_count"], 14);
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
