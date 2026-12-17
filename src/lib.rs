//! OpenSight engine crate: clean-room reimplementation of the Switch-class media engine.
pub mod engine;
pub mod mpegts;
pub mod mp4;
pub mod wav;
pub mod ws;
pub use engine::{Captions, Document, Engine, LicenseInfo, Track, VideoProps};
pub use mp4::{probe_mp4, Mp4Info};
