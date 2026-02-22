//! Format-agnostic raw image input for the GPU pipeline.
//!
//! The app layer constructs this from parsed RAF (or any other raw format)
//! data before handing it to the processor.

/// Raw sensor data + metadata needed by the GPU processing pipeline.
///
/// All format-specific details (TIFF parsing, meta containers, etc.) are
/// resolved before constructing this struct. The pipeline only sees pixels
/// and numbers.
pub struct RawImage {
    /// Sensor width in pixels.
    pub width: u32,
    /// Sensor height in pixels.
    pub height: u32,
    /// Bits per sample (e.g. 14 for X-T5). Determines white point: 2^bit_depth - 1.
    pub bit_depth: u32,
    /// Raw pixel data. For uncompressed 14-bit: width × height × 2 bytes,
    /// each pixel a little-endian u16 with the top 2 bits zero.
    pub pixels: Vec<u8>,
    /// Black level per 6×6 X-Trans CFA grid position.
    /// Subtract before any processing. X-T5: all 1023.
    pub black_levels: [f32; 36],
    /// White balance multipliers as [R, G, B], normalized so green = 1.0.
    /// Applied per-channel after black subtraction.
    pub white_balance: [f32; 3],
}

impl RawImage {
    /// Maximum representable raw value for this bit depth.
    pub fn white_point(&self) -> f32 {
        ((1u32 << self.bit_depth) - 1) as f32
    }
}
