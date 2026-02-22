//! GPU-accelerated raw image processing pipeline.
//!
//! This crate has no knowledge of the RAF file format. It takes raw sensor
//! data + metadata and processes it on the GPU via wgpu compute shaders.
//!
//! Dependency chain: `app → pipeline`, `app → raf`. No dependency between
//! `pipeline` and `raf` — the app layer converts parsed RAF data into
//! [`RawImage`] before handing it to the processor.

pub mod context;
pub mod error;
pub mod raw_image;

pub use context::GpuContext;
pub use error::PipelineError;
pub use raw_image::RawImage;
