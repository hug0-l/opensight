//! OpenSight engine crate: clean-room reimplementation of the reference-class media engine.
pub mod analysis;
pub mod avi;
pub mod dproperty;
pub mod ebml;
pub mod engine;
pub mod export_jobs;
pub mod ffmpeg;
pub mod hdr;
pub mod hwaccel;
pub mod image;
pub mod inspect;
pub mod itunes;
pub mod itunes_build;
pub mod signal;
pub mod loudness;
pub mod asf;
pub mod mpegps;
pub mod mpegts;
pub mod mp4;
pub mod mxf;
pub mod qr;
pub mod gxf;
pub mod timecode;
pub mod tone_map_cpu;
pub mod ui;
pub mod uri;
pub mod wav;
pub mod ws;
pub use analysis::{
    AnalysisContext, AnalysisEngine, AnalysisProvider, ConflictSpec, ContainerSanityProvider,
    Finding, MediaProbe, MissingSubtitleProvider, Severity,
};
pub use ebml::{probe_ebml, MkvInfo};
pub use engine::{Captions, Document, Engine, Track, VideoProps};
pub use image::{probe_image, ImageInfo};
pub use itunes::{
    validate_package, AudioTrackSummary, MediaSummary, ProfileSpec, RuleSpec, Violation,
};
pub use loudness::{analyze_pcm, analyze_wav, LoudnessReport};
pub use mp4::{probe_mp4, Mp4Info};
pub use uri::{dispatch, dispatch_task, parse_uri, percent_decode, to_xml_task, UriAction};
