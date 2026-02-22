/// Typed Fuji CFA TIFF sub-IFD data.
///
/// The CFA data block starts with a TIFF structure. The outer IFD has one entry
/// (tag 0xF000, type IFD) pointing to a sub-IFD with 20 Fuji proprietary tags.
/// This struct extracts the known tags into typed fields.
///
/// See raf-format-notes.md §2.2 for full tag documentation.
use crate::tiff::{ByteOrdering, Ifd, IfdBuilder, IfdEntry, IfdValueError, Tiff, TiffWriter};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(thiserror::Error, Debug)]
pub enum CfaParseError {
    #[error("Missing outer IFD")]
    MissingOuterIfd,

    #[error("Missing 0xF000 sub-IFD pointer in outer IFD")]
    MissingSubIfdPointer,

    #[error("Failed to read 0xF000 sub-IFD pointer: {0}")]
    BadSubIfdPointer(#[source] IfdValueError),

    #[error("Failed to parse sub-IFD: {0}")]
    SubIfdParse(#[source] crate::tiff::IfdParseError),

    #[error("Missing required tag 0x{tag:04X} ({name})")]
    MissingTag { tag: u16, name: &'static str },

    #[error("Bad value for tag 0x{tag:04X} ({name}): {source}")]
    BadValue {
        tag: u16,
        name: &'static str,
        source: IfdValueError,
    },
}

// ---------------------------------------------------------------------------
// White balance triplet (G, R, B)
// ---------------------------------------------------------------------------

/// White balance multipliers in Fuji's GRB order.
/// To apply: normalize by dividing each by `green` (green is the reference),
/// then multiply each raw pixel by the corresponding channel's coefficient.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct WhiteBalance {
    pub green: u32,
    pub red: u32,
    pub blue: u32,
}

// ---------------------------------------------------------------------------
// Tag constants — single source of truth for tag codes
// ---------------------------------------------------------------------------

/// Tag code constants for the Fuji CFA TIFF sub-IFD.
/// Used by both parse and write to prevent desync.
pub mod tags {
    /// Sub-IFD pointer in the outer IFD. Type: IFD × 1.
    pub const SUB_IFD_POINTER: u16 = 0xF000;
    /// Full sensor width in pixels. Type: Long × 1.
    pub const WIDTH: u16 = 0xF001;
    /// Full sensor height in pixels. Type: Long × 1.
    pub const HEIGHT: u16 = 0xF002;
    /// Bits per sample. Type: Long × 1.
    pub const BIT_DEPTH: u16 = 0xF003;
    // 0xF004, 0xF005, 0xF006 — always 0, purpose unknown
    /// Pixel data offset from CFA block start in bytes. Type: Long × 1.
    pub const PIXEL_DATA_OFFSET: u16 = 0xF007;
    /// Pixel data size in bytes. Type: Long × 1.
    pub const PIXEL_DATA_SIZE: u16 = 0xF008;
    /// Unknown (142 on all samples). Type: Long × 1.
    pub const UNKNOWN_F009: u16 = 0xF009;
    /// Black levels: 36 values (6×6 X-Trans grid). Type: Long × 36.
    pub const BLACK_LEVELS: u16 = 0xF00A;
    /// Geometric distortion correction coefficients. Type: SRational × 19.
    pub const GEOMETRIC_DISTORTION: u16 = 0xF00B;
    /// Standard/reference WB (8 values: 3 GRB + 5 unknown). Type: Long × 8.
    pub const STANDARD_WB: u16 = 0xF00C;
    /// Auto white balance (G, R, B). Type: Long × 3.
    pub const AUTO_WB: u16 = 0xF00D;
    /// As-shot white balance (G, R, B). Type: Long × 3.
    pub const AS_SHOT_WB: u16 = 0xF00E;
    /// Chromatic aberration correction coefficients. Type: SRational × 29.
    pub const CHROMATIC_ABERRATION: u16 = 0xF00F;
    /// Vignetting/shading correction coefficients. Type: SRational × 19.
    pub const VIGNETTING: u16 = 0xF010;
    /// Top margin (signed, negative for uncompressed). Type: SLong × 1.
    pub const TOP_MARGIN: u16 = 0xF011;
    /// Left margin (signed, negative for uncompressed). Type: SLong × 1.
    pub const LEFT_MARGIN: u16 = 0xF012;
    // 0xF013, 0xF014 — 3 values each, purpose unknown
}

// ---------------------------------------------------------------------------
// CfaInfo struct
// ---------------------------------------------------------------------------

/// Parsed and typed CFA TIFF sub-IFD data from a Fuji RAF file.
///
/// All fields are extracted from the 20-entry Fuji proprietary sub-IFD
/// that lives inside the CFA data block's TIFF wrapper.
#[derive(Debug)]
pub struct CfaInfo {
    /// Full sensor width in pixels. X-T5: 7872.
    pub width: u32,
    /// Full sensor height in pixels. X-T5: 5196.
    pub height: u32,
    /// Bits per sample. X-T5: 14.
    pub bit_depth: u32,

    /// Offset from CFA block start to raw pixel data, in bytes. X-T5: 2048.
    pub pixel_data_offset: u32,
    /// Size of raw pixel data in bytes.
    /// For uncompressed: width × height × 2. For compressed: varies.
    pub pixel_data_size: u32,

    /// Black levels for each position in the 6×6 X-Trans CFA pattern.
    /// Subtract these from raw pixel values before processing.
    /// X-T5: all 1023.
    pub black_levels: [u32; 36],

    /// Auto white balance multipliers (scene-measured by camera AWB algorithm).
    /// Matches the TSNERDTS auto WB in the 0xC000 blob.
    pub auto_wb: WhiteBalance,
    /// As-shot white balance multipliers (what the user selected or AWB decided).
    /// This is the primary WB source for rendering.
    pub as_shot_wb: WhiteBalance,

    /// Top margin — offset from sensor top to effective area.
    /// Negative for uncompressed files. X-T5 uncompressed: -620.
    pub top_margin: i32,
    /// Left margin — offset from sensor left to effective area.
    /// Negative for uncompressed files. X-T5 uncompressed: -180.
    pub left_margin: i32,

    /// Geometric distortion correction coefficients. 19 signed rationals.
    pub geometric_distortion: Vec<(i32, i32)>,
    /// Chromatic aberration correction coefficients. 29 signed rationals.
    pub chromatic_aberration: Vec<(i32, i32)>,
    /// Vignetting/shading correction coefficients. 19 signed rationals.
    pub vignetting: Vec<(i32, i32)>,
}

// ---------------------------------------------------------------------------
// Helpers for extracting typed values from IFD entries
// ---------------------------------------------------------------------------

/// Extract a required tag from the IFD, returning a CfaParseError if missing.
fn require_tag<'a>(
    ifd: &'a Ifd<'a>,
    tag: u16,
    name: &'static str,
) -> Result<&'a IfdEntry<'a>, CfaParseError> {
    ifd.find_tag(tag)
        .ok_or(CfaParseError::MissingTag { tag, name })
}

/// Extract a single u32 from a required tag.
fn require_u32(
    ifd: &Ifd,
    bo: ByteOrdering,
    tag: u16,
    name: &'static str,
) -> Result<u32, CfaParseError> {
    require_tag(ifd, tag, name)?
        .as_u32(bo)
        .map_err(|e| CfaParseError::BadValue {
            tag,
            name,
            source: e,
        })
}

/// Extract a single i32 from a required tag.
fn require_i32(
    ifd: &Ifd,
    bo: ByteOrdering,
    tag: u16,
    name: &'static str,
) -> Result<i32, CfaParseError> {
    require_tag(ifd, tag, name)?
        .as_i32(bo)
        .map_err(|e| CfaParseError::BadValue {
            tag,
            name,
            source: e,
        })
}

/// Extract a u32 vec from a required tag.
fn require_u32_vec(
    ifd: &Ifd,
    bo: ByteOrdering,
    tag: u16,
    name: &'static str,
) -> Result<Vec<u32>, CfaParseError> {
    require_tag(ifd, tag, name)?
        .as_u32_vec(bo)
        .map_err(|e| CfaParseError::BadValue {
            tag,
            name,
            source: e,
        })
}

/// Extract a rational vec from a required tag.
fn require_rational_vec(
    ifd: &Ifd,
    bo: ByteOrdering,
    tag: u16,
    name: &'static str,
) -> Result<Vec<(i32, i32)>, CfaParseError> {
    require_tag(ifd, tag, name)?
        .as_rational_vec(bo)
        .map_err(|e| CfaParseError::BadValue {
            tag,
            name,
            source: e,
        })
}

/// Parse 3 consecutive u32 values as a WhiteBalance (G, R, B).
fn parse_wb(vals: &[u32]) -> WhiteBalance {
    WhiteBalance {
        green: vals[0],
        red: vals[1],
        blue: vals[2],
    }
}

// ---------------------------------------------------------------------------
// Parsing
// ---------------------------------------------------------------------------

impl CfaInfo {
    /// Parse CfaInfo from a parsed TIFF container (the CFA data block).
    ///
    /// Navigates: outer IFD → 0xF000 pointer → sub-IFD → extract typed fields.
    pub fn parse(tiff: &Tiff) -> Result<Self, CfaParseError> {
        let bo = tiff.byte_ordering;

        // Navigate to the Fuji sub-IFD
        let outer_ifd = tiff.ifds.first().ok_or(CfaParseError::MissingOuterIfd)?;
        let sub_ifd_entry = outer_ifd
            .find_tag(tags::SUB_IFD_POINTER)
            .ok_or(CfaParseError::MissingSubIfdPointer)?;
        let sub_ifd_offset = sub_ifd_entry
            .as_u32(bo)
            .map_err(CfaParseError::BadSubIfdPointer)?;
        let sub_ifd = tiff
            .parse_sub_ifd(sub_ifd_offset)
            .map_err(CfaParseError::SubIfdParse)?;

        // Extract scalar fields
        let width = require_u32(&sub_ifd, bo, tags::WIDTH, "width")?;
        let height = require_u32(&sub_ifd, bo, tags::HEIGHT, "height")?;
        let bit_depth = require_u32(&sub_ifd, bo, tags::BIT_DEPTH, "bit_depth")?;
        let pixel_data_offset =
            require_u32(&sub_ifd, bo, tags::PIXEL_DATA_OFFSET, "pixel_data_offset")?;
        let pixel_data_size = require_u32(&sub_ifd, bo, tags::PIXEL_DATA_SIZE, "pixel_data_size")?;
        let top_margin = require_i32(&sub_ifd, bo, tags::TOP_MARGIN, "top_margin")?;
        let left_margin = require_i32(&sub_ifd, bo, tags::LEFT_MARGIN, "left_margin")?;

        // Black levels (36 values, 6×6 X-Trans grid)
        let black_levels_vec = require_u32_vec(&sub_ifd, bo, tags::BLACK_LEVELS, "black_levels")?;
        let black_levels: [u32; 36] =
            black_levels_vec
                .try_into()
                .map_err(|v: Vec<u32>| CfaParseError::BadValue {
                    tag: tags::BLACK_LEVELS,
                    name: "black_levels",
                    source: crate::tiff::IfdValueError::CountMismatch {
                        expected: 36,
                        got: v.len() as u32,
                    },
                })?;

        // White balance triplets (G, R, B)
        let auto_wb_vec = require_u32_vec(&sub_ifd, bo, tags::AUTO_WB, "auto_wb")?;
        let as_shot_wb_vec = require_u32_vec(&sub_ifd, bo, tags::AS_SHOT_WB, "as_shot_wb")?;
        let auto_wb = parse_wb(&auto_wb_vec);
        let as_shot_wb = parse_wb(&as_shot_wb_vec);

        // Lens correction coefficients
        let geometric_distortion = require_rational_vec(
            &sub_ifd,
            bo,
            tags::GEOMETRIC_DISTORTION,
            "geometric_distortion",
        )?;
        let chromatic_aberration = require_rational_vec(
            &sub_ifd,
            bo,
            tags::CHROMATIC_ABERRATION,
            "chromatic_aberration",
        )?;
        let vignetting = require_rational_vec(&sub_ifd, bo, tags::VIGNETTING, "vignetting")?;

        Ok(CfaInfo {
            width,
            height,
            bit_depth,
            pixel_data_offset,
            pixel_data_size,
            black_levels,
            auto_wb,
            as_shot_wb,
            top_margin,
            left_margin,
            geometric_distortion,
            chromatic_aberration,
            vignetting,
        })
    }

    /// Maximum representable value for the bit depth (e.g. 16383 for 14-bit).
    pub fn max_raw_value(&self) -> u32 {
        (1 << self.bit_depth) - 1
    }

    /// Whether this looks like uncompressed data (pixel size == width × height × 2).
    pub fn is_uncompressed(&self) -> bool {
        self.pixel_data_size == self.width * self.height * 2
    }

    /// Write the CFA TIFF structure (outer IFD + sub-IFD) to a writer.
    ///
    /// Produces a complete TIFF: header + outer IFD (with 0xF000 pointer) +
    /// sub-IFD with all Fuji tags. The sub-IFD offset is determined by the
    /// TiffWriter's layout engine.
    pub fn write(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        let mut tw = TiffWriter::new(ByteOrdering::LE);

        // We need to know the sub-IFD offset for the outer IFD's 0xF000 entry.
        // The outer IFD starts at offset 8 (right after TIFF header).
        // Outer IFD: 2 (count) + 1*12 (one entry) + 4 (next offset) = 18 bytes.
        // So sub-IFD starts at offset 8 + 18 = 26.
        let sub_ifd_offset = 26u32;

        // Outer IFD: single entry pointing to the sub-IFD
        let outer = tw.add_ifd();
        outer.ifd(tags::SUB_IFD_POINTER, sub_ifd_offset);

        // Sub-IFD: all the Fuji tags
        let sub = tw.add_ifd();
        self.width.write_to_ifd(tags::WIDTH, sub);
        self.height.write_to_ifd(tags::HEIGHT, sub);
        self.bit_depth.write_to_ifd(tags::BIT_DEPTH, sub);
        self.pixel_data_offset
            .write_to_ifd(tags::PIXEL_DATA_OFFSET, sub);
        self.pixel_data_size
            .write_to_ifd(tags::PIXEL_DATA_SIZE, sub);
        self.black_levels.write_to_ifd(tags::BLACK_LEVELS, sub);
        self.auto_wb.write_to_ifd(tags::AUTO_WB, sub);
        self.as_shot_wb.write_to_ifd(tags::AS_SHOT_WB, sub);
        self.top_margin.write_to_ifd(tags::TOP_MARGIN, sub);
        self.left_margin.write_to_ifd(tags::LEFT_MARGIN, sub);
        self.geometric_distortion
            .write_to_ifd(tags::GEOMETRIC_DISTORTION, sub);
        self.chromatic_aberration
            .write_to_ifd(tags::CHROMATIC_ABERRATION, sub);
        self.vignetting.write_to_ifd(tags::VIGNETTING, sub);

        tw.write(writer)
    }
}

// ---------------------------------------------------------------------------
// IfdWritable — trait for types that can write themselves into an IFD builder.
// The type determines the IFD entry type (Long, SLong, etc.) automatically.
// ---------------------------------------------------------------------------

/// Trait for Rust types that can be written as a TIFF IFD entry.
/// Each impl determines the correct IFD entry type and count.
pub trait IfdWritable {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder);
}

impl IfdWritable for u32 {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder) {
        ifd.long(tag, *self);
    }
}

impl IfdWritable for i32 {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder) {
        ifd.slong(tag, *self);
    }
}

impl IfdWritable for [u32; 36] {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder) {
        ifd.long_array(tag, self);
    }
}

impl IfdWritable for WhiteBalance {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder) {
        ifd.long_array(tag, &[self.green, self.red, self.blue]);
    }
}

impl IfdWritable for Vec<(i32, i32)> {
    fn write_to_ifd(&self, tag: u16, ifd: &mut IfdBuilder) {
        ifd.srational_array(tag, self);
    }
}
