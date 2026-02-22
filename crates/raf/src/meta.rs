/// Meta container parser for the Fuji RAF format.
///
/// The meta container is NOT TIFF. It uses a simple TLV (Tag-Length-Value) format,
/// all big-endian:
///
/// ```text
/// Bytes 0–3:   u32 BE = record count
/// Per record:
///   Tag:       u16 BE
///   Length:    u16 BE
///   Data:      [u8; Length]
/// ```
///
/// On X-T5, there are exactly 16 records with the same tags in the same order
/// across all sample files. The data differs per shot.
///
/// See raf-format-notes.md §3 for full details.

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

#[derive(thiserror::Error, Debug)]
pub enum MetaParseError {
    #[error("Meta container too short: need {need} bytes, have {have}")]
    TooShort { need: usize, have: usize },

    #[error("Record {index} truncated: tag 0x{tag:04X} declares {declared} bytes, but only {available} remain")]
    RecordTruncated {
        index: usize,
        tag: u16,
        declared: usize,
        available: usize,
    },

    #[error("Record {index} (tag 0x{tag:04X}): {source}")]
    RecordParse {
        index: usize,
        tag: u16,
        source: RecordParseError,
    },

    #[error("Required tag 0x{tag:04X} ({name}) not found in meta container")]
    MissingTag { tag: u16, name: &'static str },
}

#[derive(thiserror::Error, Debug)]
pub enum RecordParseError {
    #[error("Expected {expected} bytes, got {got}")]
    WrongLength { expected: usize, got: usize },
}

// ---------------------------------------------------------------------------
// Payload types
// ---------------------------------------------------------------------------

/// A width/height pair. Used for sensor dimensions, effective dimensions,
/// output dimensions, crop sizes, and aspect ratios.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Dimensions {
    pub height: u16,
    pub width: u16,
}

/// A top/left position. Used for crop origin and digital zoom origin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub top: u16,
    pub left: u16,
}

/// Bit depth info from tag 0x0141. Contains the actual bit depth (14 on X-T5)
/// and a second value whose meaning is unclear (42 on X-T5, possibly 14×3=42
/// for bits-per-pixel × 3 channels).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BitDepthInfo {
    pub bit_depth: u16,
    /// Unknown. 42 on X-T5. Possibly bits_per_pixel × 3?
    pub unknown: u16,
}

/// Raw exposure bias from tags 0x9650/0x9651. Stored as two BE u16 values.
/// Interpretation is uncertain — possibly a signed rational where the first
/// value is the numerator (as i16) and the second is the denominator.
/// On our X-T5 samples: (0xFEF0, 0x0064) → (-272, 100) → -2.72 stops.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RawExposureBias {
    /// Numerator, likely signed (i16 reinterpretation of u16).
    pub numerator: u16,
    /// Denominator. 100 in our samples.
    pub denominator: u16,
}

/// FujiLayout flag from tag 0x0130. On old SuperCCD sensors, this controls
/// 45-degree rotation. On X-Trans sensors, all 4 bytes are 0x0C (12), meaning
/// "no rotation." The per-byte meaning is not fully understood.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FujiLayout(pub [u8; 4]);

// ---------------------------------------------------------------------------
// MetaParseable trait — implemented by each payload type
// ---------------------------------------------------------------------------

/// Trait for types that can be parsed from (and serialized to) a meta container
/// record's raw data bytes.
pub trait MetaParseable<'a>: Sized {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError>;
    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()>;
}

/// A raw borrowed byte slice, for records we don't interpret yet.
/// Zero-copy: borrows from the input buffer.
#[derive(Clone, Copy)]
pub struct RawBytes<'a>(pub &'a [u8]);

impl<'a> std::fmt::Debug for RawBytes<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Try to show as ASCII if it starts with printable bytes
        let ascii_prefix: String = self
            .0
            .iter()
            .take(40)
            .take_while(|&&b| b >= 0x20 && b < 0x7F)
            .map(|&b| b as char)
            .collect();

        if ascii_prefix.len() >= 4 {
            write!(
                f,
                "RawBytes({} bytes, \"{}\"...)",
                self.0.len(),
                ascii_prefix
            )
        } else {
            write!(f, "RawBytes({} bytes)", self.0.len())
        }
    }
}

impl<'a> MetaParseable<'a> for RawBytes<'a> {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        Ok(RawBytes(data))
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(self.0)
    }
}

impl<'a> MetaParseable<'a> for Dimensions {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        if data.len() != 4 {
            return Err(RecordParseError::WrongLength {
                expected: 4,
                got: data.len(),
            });
        }
        Ok(Dimensions {
            height: u16::from_be_bytes([data[0], data[1]]),
            width: u16::from_be_bytes([data[2], data[3]]),
        })
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.height.to_be_bytes())?;
        writer.write_all(&self.width.to_be_bytes())
    }
}

impl<'a> MetaParseable<'a> for Position {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        if data.len() != 4 {
            return Err(RecordParseError::WrongLength {
                expected: 4,
                got: data.len(),
            });
        }
        Ok(Position {
            top: u16::from_be_bytes([data[0], data[1]]),
            left: u16::from_be_bytes([data[2], data[3]]),
        })
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.top.to_be_bytes())?;
        writer.write_all(&self.left.to_be_bytes())
    }
}

impl<'a> MetaParseable<'a> for BitDepthInfo {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        if data.len() != 4 {
            return Err(RecordParseError::WrongLength {
                expected: 4,
                got: data.len(),
            });
        }
        Ok(BitDepthInfo {
            bit_depth: u16::from_be_bytes([data[0], data[1]]),
            unknown: u16::from_be_bytes([data[2], data[3]]),
        })
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.bit_depth.to_be_bytes())?;
        writer.write_all(&self.unknown.to_be_bytes())
    }
}

impl<'a> MetaParseable<'a> for RawExposureBias {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        if data.len() != 4 {
            return Err(RecordParseError::WrongLength {
                expected: 4,
                got: data.len(),
            });
        }
        Ok(RawExposureBias {
            numerator: u16::from_be_bytes([data[0], data[1]]),
            denominator: u16::from_be_bytes([data[2], data[3]]),
        })
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.numerator.to_be_bytes())?;
        writer.write_all(&self.denominator.to_be_bytes())
    }
}

impl<'a> MetaParseable<'a> for FujiLayout {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        if data.len() != 4 {
            return Err(RecordParseError::WrongLength {
                expected: 4,
                got: data.len(),
            });
        }
        Ok(FujiLayout([data[0], data[1], data[2], data[3]]))
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(&self.0)
    }
}

/// The 6×6 X-Trans CFA color filter pattern (36 bytes).
/// Values: 0=Red, 1=Green, 2=Blue.
///
/// IMPORTANT: Per LibRaw and RawTherapee, this must be read **reversed** —
/// `xtrans[row][col] = data[35 - (row * 6 + col)] & 3`.
///
/// Borrows from the input buffer (zero-copy).
#[derive(Clone, Copy)]
pub struct CfaPattern<'a>(pub &'a [u8; 36]);

impl<'a> std::fmt::Debug for CfaPattern<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        const COLORS: [char; 3] = ['R', 'G', 'B'];
        writeln!(f, "CfaPattern 6×6 (reversed):")?;
        for row in 0..6 {
            write!(f, "    ")?;
            for col in 0..6 {
                let c = self.color_at(row, col);
                let ch = COLORS.get(c as usize).copied().unwrap_or('?');
                write!(f, "{ch} ")?;
            }
            writeln!(f)?;
        }
        Ok(())
    }
}

impl<'a> MetaParseable<'a> for CfaPattern<'a> {
    fn parse_meta(data: &'a [u8]) -> Result<Self, RecordParseError> {
        let arr: &[u8; 36] = data.try_into().map_err(|_| RecordParseError::WrongLength {
            expected: 36,
            got: data.len(),
        })?;
        Ok(CfaPattern(arr))
    }

    fn write_meta(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        writer.write_all(self.0)
    }
}

impl<'a> CfaPattern<'a> {
    /// Get the color at (row, col) in the 6×6 pattern, applying the
    /// reversal and masking that LibRaw/RawTherapee require.
    /// Returns 0=Red, 1=Green, 2=Blue.
    pub fn color_at(&self, row: usize, col: usize) -> u8 {
        self.0[35 - (row * 6 + col)] & 3
    }
}

// ---------------------------------------------------------------------------
// The macro: single source of truth for (field, tag code, type)
// ---------------------------------------------------------------------------

/// An unrecognized record preserved for round-tripping.
#[derive(Clone, Debug)]
pub struct UnknownRecord<'a> {
    pub tag: u16,
    pub data: &'a [u8],
}

macro_rules! meta_container {
    (
        $(
            $(#[doc = $doc:expr])*
            $field:ident: $tag:expr => $type:ty,
        )*
    ) => {
        /// Parsed meta container from a RAF file.
        ///
        /// All fields are required — we treat absence as a parse error until
        /// we encounter real files that omit tags. On X-T5, all 3 sample files
        /// contain all 16 tags.
        pub struct MetaContainer<'a> {
            $(
                $(#[doc = $doc])*
                pub $field: $type,
            )*
            /// Records with unrecognized tag codes, preserved for round-tripping.
            pub unknown: Vec<UnknownRecord<'a>>,
        }

        impl<'a> std::fmt::Debug for MetaContainer<'a> {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                let mut s = f.debug_struct("MetaContainer");
                $(
                    s.field(stringify!($field), &self.$field);
                )*
                if !self.unknown.is_empty() {
                    s.field("unknown", &self.unknown);
                }
                s.finish()
            }
        }

        impl<'a> MetaContainer<'a> {
            /// Number of known (non-unknown) tag fields.
            const KNOWN_TAG_COUNT: usize = { #[allow(unused_mut)] let mut n = 0u16; $( { let _ = $tag; n += 1; } )* n as usize };

            /// Parse the meta container from raw bytes (the slice pointed to by
            /// the RAF header's meta_container_offset/length).
            pub fn parse(data: &'a [u8]) -> Result<Self, MetaParseError> {
                if data.len() < 4 {
                    return Err(MetaParseError::TooShort {
                        need: 4,
                        have: data.len(),
                    });
                }

                let record_count = u32::from_be_bytes([data[0], data[1], data[2], data[3]]) as usize;

                // Temporary Option for each field — filled in as we encounter tags
                $( let mut $field: Option<$type> = None; )*
                let mut unknown = Vec::new();

                let mut offset = 4;
                for i in 0..record_count {
                    if offset + 4 > data.len() {
                        return Err(MetaParseError::TooShort {
                            need: offset + 4,
                            have: data.len(),
                        });
                    }

                    let tag = u16::from_be_bytes([data[offset], data[offset + 1]]);
                    let len = u16::from_be_bytes([data[offset + 2], data[offset + 3]]) as usize;
                    offset += 4;

                    if offset + len > data.len() {
                        return Err(MetaParseError::RecordTruncated {
                            index: i,
                            tag,
                            declared: len,
                            available: data.len() - offset,
                        });
                    }

                    let record_data = &data[offset..offset + len];
                    offset += len;

                    match tag {
                        $(
                            $tag => {
                                $field = Some(
                                    <$type>::parse_meta(record_data)
                                        .map_err(|e| MetaParseError::RecordParse {
                                            index: i,
                                            tag,
                                            source: e,
                                        })?
                                );
                            }
                        )*
                        _ => {
                            unknown.push(UnknownRecord { tag, data: record_data });
                        }
                    }
                }

                // All fields are required — error if any are missing
                Ok(MetaContainer {
                    $(
                        $field: $field.ok_or(MetaParseError::MissingTag {
                            tag: $tag,
                            name: stringify!($field),
                        })?,
                    )*
                    unknown,
                })
            }

            /// Serialize back to the binary TLV format, writing to any `std::io::Write`.
            ///
            /// Each record's payload is first written to a temporary buffer to
            /// determine its length for the TLV header. This is unavoidable since
            /// the length prefix must be written before the data.
            pub fn write(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
                // Count known + unknown records
                let record_count: u32 = Self::KNOWN_TAG_COUNT as u32 + self.unknown.len() as u32;
                writer.write_all(&record_count.to_be_bytes())?;

                // Write each known record: tag, length, payload
                // We need a scratch buffer to measure payload length before writing.
                let mut buf = Vec::new();
                $(
                    buf.clear();
                    self.$field.write_meta(&mut buf)?;
                    writer.write_all(&($tag as u16).to_be_bytes())?;
                    writer.write_all(&(buf.len() as u16).to_be_bytes())?;
                    writer.write_all(&buf)?;
                )*

                // Write unknown records verbatim
                for rec in &self.unknown {
                    writer.write_all(&rec.tag.to_be_bytes())?;
                    writer.write_all(&(rec.data.len() as u16).to_be_bytes())?;
                    writer.write_all(rec.data)?;
                }

                Ok(())
            }
        }
    };
}

// ---------------------------------------------------------------------------
// The actual container definition — single source of truth
// ---------------------------------------------------------------------------

meta_container! {
    /// Full sensor dimensions (H, W) including masked/dark pixels.
    /// X-T5: 5196 × 7872. Tag 0x0100. CONFIRMED.
    sensor_dims: 0x0100 => Dimensions,

    /// Crop origin (top, left) — offset from sensor edge to effective area.
    /// Represents the optical black border. X-T5: top=21, left=12.
    /// Tag 0x0110. CONFIRMED.
    crop_origin: 0x0110 => Position,

    /// Effective image dimensions (H, W) after cropping masked pixels.
    /// X-T5: 5152 × 7728. Tag 0x0111. CONFIRMED.
    effective_dims: 0x0111 => Dimensions,

    /// Effective dimensions with swapped axis order (W, H).
    /// Same values as effective_dims but width-first: 7728 × 5152.
    /// Purpose unclear — may serve a different consumer that expects W,H order.
    /// Tag 0x0112. HIGH CONFIDENCE.
    effective_dims_swapped: 0x0112 => Dimensions,

    /// Output dimensions (H, W). Same as effective_dims on our samples.
    /// May differ when in-camera processing changes output size.
    /// Tag 0x0113. HIGH CONFIDENCE.
    output_dims: 0x0113 => Dimensions,

    /// Aspect ratio as (H, W) — e.g. (2, 3) for 3:2 landscape.
    /// Tag 0x0115. CONFIRMED.
    aspect_ratio: 0x0115 => Dimensions,

    /// Digital zoom active flag. Stored as two u16: (flag, 0).
    /// 0 = inactive. When inactive, all digital zoom fields are zero/default.
    /// Tag 0x0117. PROBABLE.
    digital_zoom_flag: 0x0117 => Dimensions,

    /// Digital zoom crop origin (top, left). Zero when zoom is inactive.
    /// Tag 0x0118. PROBABLE.
    digital_zoom_origin: 0x0118 => Position,

    /// Digital zoom crop size (H, W). Equals effective_dims when zoom inactive.
    /// Tag 0x0119. PROBABLE.
    digital_zoom_size: 0x0119 => Dimensions,

    /// FujiLayout flag — controls 45° rotation on old SuperCCD sensors.
    /// On X-Trans sensors: all bytes are 0x0C (12), meaning "no rotation."
    /// The per-byte meaning is not fully understood.
    /// Tag 0x0130. PROBABLE.
    fuji_layout: 0x0130 => FujiLayout,

    /// X-Trans 6×6 CFA color filter pattern (36 bytes).
    /// Values: 0=Red, 1=Green, 2=Blue.
    /// Must be read reversed per LibRaw/RawTherapee: `pattern[35 - i] & 3`.
    /// Use `CfaPattern::color_at(row, col)` for correct access.
    /// Tag 0x0131. CONFIRMED.
    cfa_pattern: 0x0131 => CfaPattern<'a>,

    /// Bit depth and a secondary value. X-T5: (14, 42).
    /// 14 = bits per sample. 42 = unknown (possibly 14 × 3 channels?).
    /// Tag 0x0141. PROBABLE.
    bit_depth_info: 0x0141 => BitDepthInfo,

    /// Raw exposure bias / exposure midpoint shift.
    /// Stored as two BE u16. Interpretation uncertain — possibly signed rational
    /// where first value is i16 numerator, second is denominator.
    /// X-T5 uncompressed: (0xFEF0, 0x0064) → (-272, 100) → -2.72 stops.
    /// Tag 0x9650. PROBABLE.
    raw_exposure_bias: 0x9650 => RawExposureBias,

    /// Duplicate or companion to raw_exposure_bias. Same values in our samples.
    /// Tag 0x9651. SPECULATIVE.
    raw_exposure_bias_2: 0x9651 => RawExposureBias,

    /// RAFData blob — ~22KB serialized ISP state. Contains WB calibration tables,
    /// sensor calibration, camera recipe, exposure data, and more.
    /// See raf-format-notes.md §4 for internal structure.
    /// Tag 0xC000. CONFIRMED.
    raf_data: 0xC000 => RawBytes<'a>,

    /// Model and firmware identifier string. X-T5: "X-T5_0200" repeated twice
    /// with zero padding. 120 bytes total.
    /// Tag 0xCA00. HIGH CONFIDENCE.
    model_firmware: 0xCA00 => RawBytes<'a>,
}
