//! GPU device and queue setup.
//!
//! [`GpuContext`] owns the wgpu instance, adapter, device, and queue.
//! Everything else (pipelines, buffers) borrows from it.

use crate::error::PipelineError;

/// Owns the wgpu device and queue. Entry point for all GPU work.
pub struct GpuContext {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
}

impl GpuContext {
    /// Request a GPU device with default limits.
    ///
    /// Async to stay WASM-compatible — on native, wrap with `pollster::block_on`.
    pub async fn new() -> Result<Self, PipelineError> {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor {
            backends: wgpu::Backends::all(),
            ..Default::default()
        });

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: None,
                force_fallback_adapter: false,
            })
            .await?;

        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("xtkit"),
                ..Default::default()
            })
            .await?;

        Ok(Self { device, queue })
    }
}
