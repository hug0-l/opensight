//! OpenSight engine crate: clean-room reimplementation of the Switch-class media engine.
pub mod avi;
pub mod ebml;
pub mod engine;
pub mod image;
pub mod mpegts;
pub mod mp4;
pub mod timecode;
pub mod wav;
pub mod ws;
pub use ebml::{probe_ebml, MkvInfo};
pub use engine::{Captions, Document, Engine, LicenseInfo, Track, VideoProps};
pub use image::{probe_image, ImageInfo};
pub use mp4::{probe_mp4, Mp4Info};
