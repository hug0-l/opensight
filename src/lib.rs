//! OpenSight engine crate: clean-room reimplementation of the Switch-class media engine.
pub mod analysis;
pub mod avi;
pub mod ebml;
pub mod engine;
pub mod ffmpeg;
pub mod hdr;
pub mod image;
pub mod inspect;
pub mod mpegts;
pub mod mp4;
pub mod timecode;
pub mod ui;
pub mod uri;
pub mod wav;
pub mod ws;
pub use analysis::{
    AnalysisContext, AnalysisEngine, AnalysisProvider, ContainerSanityProvider, Finding,
    MediaProbe, MissingSubtitleProvider, Severity,
};
pub use ebml::{probe_ebml, MkvInfo};
pub use engine::{Captions, Document, Engine, LicenseInfo, Track, VideoProps};
pub use image::{probe_image, ImageInfo};
pub use mp4::{probe_mp4, Mp4Info};
pub use uri::{dispatch, dispatch_task, parse_uri, percent_decode, to_xml_task, UriAction};
