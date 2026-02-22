//! Pipeline error types.

#[derive(thiserror::Error, Debug)]
pub enum PipelineError {
    #[error("No suitable GPU adapter found: {0}")]
    NoAdapter(#[from] wgpu::RequestAdapterError),

    #[error("Failed to request GPU device: {0}")]
    DeviceRequest(#[from] wgpu::RequestDeviceError),

    #[error("Failed to create shader module: {message}")]
    ShaderCompilation { message: String },

    #[error("Buffer map failed: {0}")]
    BufferMap(#[from] wgpu::BufferAsyncError),
}
