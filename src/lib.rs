//! OpenSight engine crate: clean-room reimplementation of the Switch-class media engine.
pub mod engine;
pub mod mp4;
pub use engine::{Captions, Document, Engine, LicenseInfo, Track, VideoProps};
pub use mp4::{probe_mp4, Mp4Info};
