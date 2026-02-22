#[derive(Clone, Copy, Debug)]
pub enum ByteOrdering {
    LE,
    BE,
}

// --- Error hierarchy: ReadValue -> IfdValue / IfdParse -> TiffParse ---

#[derive(thiserror::Error, Debug)]
#[error("Not enough data: need {need} bytes at offset {offset}, have {have}")]
pub struct ReadValueError {
    pub offset: usize,
    pub need: usize,
    pub have: usize,
}

#[derive(thiserror::Error, Debug)]
pub enum IfdValueError {
    #[error(transparent)]
    Read(#[from] ReadValueError),

    #[error("Expected type {expected:?}, got {got:?}")]
    TypeMismatch {
        expected: IfdEntryType,
        got: IfdEntryType,
    },

    #[error("Expected count {expected}, got {got}")]
    CountMismatch { expected: u32, got: u32 },
}

#[derive(thiserror::Error, Debug)]
pub enum IfdParseError {
    #[error(transparent)]
    ReadValue(#[from] ReadValueError),

    #[error("Invalid IFD type code: {0}")]
    InvalidTypeCode(u16),
}

#[derive(thiserror::Error, Debug)]
pub enum TiffParseError {
    #[error("Invalid byte order")]
    InvalidByteOrder,

    #[error("Invalid TIFF magic (expected 42)")]
    InvalidMagic,

    #[error("IFD parse error")]
    Ifd(#[from] IfdParseError),

    #[error(transparent)]
    ReadValue(#[from] ReadValueError),
}

// --- Primitive readers with bounds checking ---

fn read_u16(data: &[u8], offset: usize, bo: ByteOrdering) -> Result<u16, ReadValueError> {
    let bytes = data.get(offset..offset + 2).ok_or(ReadValueError {
        offset,
        need: 2,
        have: data.len(),
    })?;
    Ok(match bo {
        ByteOrdering::LE => u16::from_le_bytes(bytes.try_into().unwrap()),
        ByteOrdering::BE => u16::from_be_bytes(bytes.try_into().unwrap()),
    })
}

fn read_u32(data: &[u8], offset: usize, bo: ByteOrdering) -> Result<u32, ReadValueError> {
    let bytes = data.get(offset..offset + 4).ok_or(ReadValueError {
        offset,
        need: 4,
        have: data.len(),
    })?;
    Ok(match bo {
        ByteOrdering::LE => u32::from_le_bytes(bytes.try_into().unwrap()),
        ByteOrdering::BE => u32::from_be_bytes(bytes.try_into().unwrap()),
    })
}

fn read_i32(data: &[u8], offset: usize, bo: ByteOrdering) -> Result<i32, ReadValueError> {
    let bytes = data.get(offset..offset + 4).ok_or(ReadValueError {
        offset,
        need: 4,
        have: data.len(),
    })?;
    Ok(match bo {
        ByteOrdering::LE => i32::from_le_bytes(bytes.try_into().unwrap()),
        ByteOrdering::BE => i32::from_be_bytes(bytes.try_into().unwrap()),
    })
}

fn read_slice(data: &[u8], offset: usize, len: usize) -> Result<&[u8], ReadValueError> {
    data.get(offset..offset + len).ok_or(ReadValueError {
        offset,
        need: len,
        have: data.len(),
    })
}

// --- TIFF types ---

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum IfdEntryType {
    Byte,
    Ascii,
    Short,
    Long,
    Rational,
    SByte,
    Undefined,
    SShort,
    SLong,
    SRational,
    Float,
    Double,
    Ifd,
}

impl IfdEntryType {
    pub fn from_code(code: u16) -> Option<Self> {
        match code {
            1 => Some(Self::Byte),
            2 => Some(Self::Ascii),
            3 => Some(Self::Short),
            4 => Some(Self::Long),
            5 => Some(Self::Rational),
            6 => Some(Self::SByte),
            7 => Some(Self::Undefined),
            8 => Some(Self::SShort),
            9 => Some(Self::SLong),
            10 => Some(Self::SRational),
            11 => Some(Self::Float),
            12 => Some(Self::Double),
            13 => Some(Self::Ifd),
            _ => None,
        }
    }

    pub fn size(&self) -> u32 {
        match self {
            Self::Byte | Self::Ascii | Self::SByte | Self::Undefined => 1,
            Self::Short | Self::SShort => 2,
            Self::Long | Self::SLong | Self::Float | Self::Ifd => 4,
            Self::Rational | Self::SRational | Self::Double => 8,
        }
    }
}

// --- IFD structures ---

pub struct IfdEntry<'a> {
    pub tag: u16,
    pub entry_type: IfdEntryType,
    pub count: u32,
    /// Raw bytes of the value data. Length = count * entry_type.size().
    /// Points into the original TIFF data — either the inline 4 bytes
    /// or the offset-referenced data elsewhere in the buffer.
    pub data: &'a [u8],
}

impl<'a> std::fmt::Debug for IfdEntry<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let data_preview = if self.data.len() <= 16 {
            self.data
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ")
        } else {
            let head: String = self.data[..8]
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<Vec<_>>()
                .join(" ");
            format!("{head} ... ({} bytes)", self.data.len())
        };

        write!(
            f,
            "Tag(0x{:04X}, {:?} ×{}, [{}])",
            self.tag, self.entry_type, self.count, data_preview
        )
    }
}

pub struct Ifd<'a> {
    pub entries: Vec<IfdEntry<'a>>,
    pub next_ifd_offset: Option<u32>,
}

impl<'a> std::fmt::Debug for Ifd<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        writeln!(f, "IFD ({} entries):", self.entries.len())?;
        for entry in &self.entries {
            writeln!(f, "  {entry:?}")?;
        }
        if let Some(next) = self.next_ifd_offset {
            writeln!(f, "  → next IFD at offset {next}")?;
        }
        Ok(())
    }
}

impl<'a> Ifd<'a> {
    pub fn find_tag(&self, tag: u16) -> Option<&IfdEntry<'a>> {
        self.entries.iter().find(|e| e.tag == tag)
    }
}

/// Parsed TIFF container. Holds a reference to the underlying data.
#[derive(Debug)]
pub struct Tiff<'a> {
    data: &'a [u8],
    pub byte_ordering: ByteOrdering,
    pub ifds: Vec<Ifd<'a>>,
}

// --- Parsing ---

impl<'a> Tiff<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, TiffParseError> {
        let byte_ordering = match data.get(0..2) {
            Some(b"II") => ByteOrdering::LE,
            Some(b"MM") => ByteOrdering::BE,
            _ => return Err(TiffParseError::InvalidByteOrder),
        };

        let magic = read_u16(data, 2, byte_ordering)?;
        if magic != 42 {
            return Err(TiffParseError::InvalidMagic);
        }

        let first_ifd_offset = read_u32(data, 4, byte_ordering)?;

        // Walk the linked list of IFDs
        let mut ifds = Vec::new();
        let mut ifd_offset = first_ifd_offset;

        while ifd_offset != 0 {
            let ifd = parse_ifd(data, ifd_offset as usize, byte_ordering)?;
            let next = ifd.next_ifd_offset;
            ifds.push(ifd);

            ifd_offset = next.unwrap_or(0);
        }

        Ok(Tiff {
            data,
            byte_ordering,
            ifds,
        })
    }

    /// Parse a sub-IFD at the given offset (e.g. from a tag of type IFD).
    pub fn parse_sub_ifd(&self, offset: u32) -> Result<Ifd<'a>, IfdParseError> {
        parse_ifd(self.data, offset as usize, self.byte_ordering)
    }
}

fn parse_ifd<'a>(
    data: &'a [u8],
    offset: usize,
    bo: ByteOrdering,
) -> Result<Ifd<'a>, IfdParseError> {
    let count = read_u16(data, offset, bo)? as usize;
    let mut entries = Vec::with_capacity(count);
    let entries_start = offset + 2;

    for i in 0..count {
        let entry_offset = entries_start + i * 12;

        let tag = read_u16(data, entry_offset, bo)?;
        let type_code = read_u16(data, entry_offset + 2, bo)?;
        let entry_type =
            IfdEntryType::from_code(type_code).ok_or(IfdParseError::InvalidTypeCode(type_code))?;
        let count = read_u32(data, entry_offset + 4, bo)?;
        let total_bytes = (entry_type.size() * count) as usize;

        let value_data = if total_bytes <= 4 {
            // Value is inline in the entry's last 4 bytes
            read_slice(data, entry_offset + 8, total_bytes)?
        } else {
            // Value is at an offset from the TIFF start
            let value_offset = read_u32(data, entry_offset + 8, bo)? as usize;
            read_slice(data, value_offset, total_bytes)?
        };

        entries.push(IfdEntry {
            tag,
            entry_type,
            count,
            data: value_data,
        });
    }

    let next_ifd_ptr_offset = entries_start + count * 12;
    let next_ifd = read_u32(data, next_ifd_ptr_offset, bo)?;
    let next_ifd_offset = if next_ifd != 0 { Some(next_ifd) } else { None };

    Ok(Ifd {
        entries,
        next_ifd_offset,
    })
}

// --- Convenience methods for reading typed values from IfdEntry ---

impl<'a> IfdEntry<'a> {
    pub fn as_u32(&self, bo: ByteOrdering) -> Result<u32, IfdValueError> {
        if self.count != 1 {
            return Err(IfdValueError::CountMismatch {
                expected: 1,
                got: self.count,
            });
        }
        match self.entry_type {
            IfdEntryType::Long | IfdEntryType::Ifd => Ok(read_u32(self.data, 0, bo)?),
            IfdEntryType::Short => Ok(read_u16(self.data, 0, bo)? as u32),
            _ => Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::Long,
                got: self.entry_type,
            }),
        }
    }

    pub fn as_i32(&self, bo: ByteOrdering) -> Result<i32, IfdValueError> {
        if self.count != 1 {
            return Err(IfdValueError::CountMismatch {
                expected: 1,
                got: self.count,
            });
        }
        if self.entry_type != IfdEntryType::SLong {
            return Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::SLong,
                got: self.entry_type,
            });
        }
        Ok(read_i32(self.data, 0, bo)?)
    }

    pub fn as_u32_vec(&self, bo: ByteOrdering) -> Result<Vec<u32>, IfdValueError> {
        if self.entry_type != IfdEntryType::Long {
            return Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::Long,
                got: self.entry_type,
            });
        }
        let mut values = Vec::with_capacity(self.count as usize);
        for i in 0..self.count as usize {
            values.push(read_u32(self.data, i * 4, bo)?);
        }
        Ok(values)
    }

    pub fn as_i32_vec(&self, bo: ByteOrdering) -> Result<Vec<i32>, IfdValueError> {
        if self.entry_type != IfdEntryType::SLong {
            return Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::SLong,
                got: self.entry_type,
            });
        }
        let mut values = Vec::with_capacity(self.count as usize);
        for i in 0..self.count as usize {
            values.push(read_i32(self.data, i * 4, bo)?);
        }
        Ok(values)
    }

    pub fn as_rational(&self, bo: ByteOrdering) -> Result<(i32, i32), IfdValueError> {
        if self.count != 1 {
            return Err(IfdValueError::CountMismatch {
                expected: 1,
                got: self.count,
            });
        }
        if self.entry_type != IfdEntryType::SRational {
            return Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::SRational,
                got: self.entry_type,
            });
        }
        let num = read_i32(self.data, 0, bo)?;
        let den = read_i32(self.data, 4, bo)?;
        Ok((num, den))
    }

    pub fn as_rational_vec(&self, bo: ByteOrdering) -> Result<Vec<(i32, i32)>, IfdValueError> {
        if self.entry_type != IfdEntryType::SRational {
            return Err(IfdValueError::TypeMismatch {
                expected: IfdEntryType::SRational,
                got: self.entry_type,
            });
        }
        let mut values = Vec::with_capacity(self.count as usize);
        for i in 0..self.count as usize {
            let num = read_i32(self.data, i * 8, bo)?;
            let den = read_i32(self.data, i * 8 + 4, bo)?;
            values.push((num, den));
        }
        Ok(values)
    }
}

// ===========================================================================
// TIFF Writer — builder API for producing TIFF byte streams
// ===========================================================================

impl IfdEntryType {
    /// Return the TIFF type code for this entry type.
    pub fn to_code(&self) -> u16 {
        match self {
            Self::Byte => 1,
            Self::Ascii => 2,
            Self::Short => 3,
            Self::Long => 4,
            Self::Rational => 5,
            Self::SByte => 6,
            Self::Undefined => 7,
            Self::SShort => 8,
            Self::SLong => 9,
            Self::SRational => 10,
            Self::Float => 11,
            Self::Double => 12,
            Self::Ifd => 13,
        }
    }
}

/// A single IFD entry to be written. Owns its data.
struct IfdWriterEntry {
    tag: u16,
    entry_type: IfdEntryType,
    count: u32,
    /// Raw value bytes in the target byte ordering.
    data: Vec<u8>,
}

/// Builder for a single IFD within a TIFF.
///
/// Entries are written in the order they are added. TIFF spec says entries
/// should be sorted by tag — the builder sorts them at write time.
pub struct IfdBuilder {
    entries: Vec<IfdWriterEntry>,
    /// If set, this IFD links to the next IFD at this offset.
    /// Typically 0 (no next IFD).
    pub next_ifd_offset: u32,
}

impl IfdBuilder {
    pub fn new() -> Self {
        IfdBuilder {
            entries: Vec::new(),
            next_ifd_offset: 0,
        }
    }

    // --- Scalar writers ---

    /// Add a Long (u32) entry.
    pub fn long(&mut self, tag: u16, value: u32) -> &mut Self {
        self.entries.push(IfdWriterEntry {
            tag,
            entry_type: IfdEntryType::Long,
            count: 1,
            data: Vec::new(), // filled at write time based on byte ordering
        });
        // Store value as native bytes temporarily; will be rewritten in write()
        self.entries.last_mut().unwrap().data = value.to_le_bytes().to_vec();
        self
    }

    /// Add an SLong (i32) entry.
    pub fn slong(&mut self, tag: u16, value: i32) -> &mut Self {
        self.entries.push(IfdWriterEntry {
            tag,
            entry_type: IfdEntryType::SLong,
            count: 1,
            data: value.to_le_bytes().to_vec(),
        });
        self
    }

    /// Add an IFD pointer entry (u32 offset to a sub-IFD).
    pub fn ifd(&mut self, tag: u16, offset: u32) -> &mut Self {
        self.entries.push(IfdWriterEntry {
            tag,
            entry_type: IfdEntryType::Ifd,
            count: 1,
            data: offset.to_le_bytes().to_vec(),
        });
        self
    }

    // --- Array writers ---

    /// Add a Long array (u32 × count) entry.
    pub fn long_array(&mut self, tag: u16, values: &[u32]) -> &mut Self {
        let mut data = Vec::with_capacity(values.len() * 4);
        for &v in values {
            data.extend_from_slice(&v.to_le_bytes());
        }
        self.entries.push(IfdWriterEntry {
            tag,
            entry_type: IfdEntryType::Long,
            count: values.len() as u32,
            data,
        });
        self
    }

    /// Add an SRational array ((i32, i32) × count) entry.
    pub fn srational_array(&mut self, tag: u16, values: &[(i32, i32)]) -> &mut Self {
        let mut data = Vec::with_capacity(values.len() * 8);
        for &(num, den) in values {
            data.extend_from_slice(&num.to_le_bytes());
            data.extend_from_slice(&den.to_le_bytes());
        }
        self.entries.push(IfdWriterEntry {
            tag,
            entry_type: IfdEntryType::SRational,
            count: values.len() as u32,
            data,
        });
        self
    }
}

/// Writer that produces a complete TIFF byte stream.
///
/// Layout:
/// ```text
/// [TIFF header: 8 bytes]
///   byte order (2) + magic 42 (2) + offset to first IFD (4)
/// [IFD 0]
///   entry count (2) + entries (12 each) + next IFD offset (4)
/// [IFD 0 overflow data]
///   values too large to fit inline (>4 bytes)
/// [IFD 1] (if any)
///   ...
/// ```
pub struct TiffWriter {
    bo: ByteOrdering,
    ifds: Vec<IfdBuilder>,
}

impl TiffWriter {
    pub fn new(bo: ByteOrdering) -> Self {
        TiffWriter {
            bo,
            ifds: Vec::new(),
        }
    }

    /// Add a new IFD and return a mutable reference to its builder.
    pub fn add_ifd(&mut self) -> &mut IfdBuilder {
        self.ifds.push(IfdBuilder::new());
        self.ifds.last_mut().unwrap()
    }

    /// Write the complete TIFF to a writer.
    ///
    /// All IFDs are linked in sequence (IFD 0 → IFD 1 → ... → 0).
    pub fn write(&self, writer: &mut dyn std::io::Write) -> std::io::Result<()> {
        // We build the entire output in a buffer first, because IFD entries
        // contain offsets to overflow data that we don't know until layout.
        let buf = self.to_bytes();
        writer.write_all(&buf)
    }

    /// Produce the complete TIFF as a byte vector.
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut buf = Vec::new();

        // TIFF header: byte order + magic + first IFD offset
        match self.bo {
            ByteOrdering::LE => buf.extend_from_slice(b"II"),
            ByteOrdering::BE => buf.extend_from_slice(b"MM"),
        }
        self.write_u16(&mut buf, 42);
        // First IFD starts right after the header (offset 8)
        self.write_u32(&mut buf, 8);

        // Write each IFD
        for (i, ifd) in self.ifds.iter().enumerate() {
            self.write_ifd(&mut buf, ifd, i + 1 < self.ifds.len());
        }

        buf
    }

    /// Write a single IFD + its overflow data to the buffer.
    /// `has_next`: if true, the next IFD offset will be patched after writing.
    fn write_ifd(&self, buf: &mut Vec<u8>, ifd: &IfdBuilder, has_next: bool) {
        // Sort entries by tag (TIFF spec requirement)
        let mut entries: Vec<&IfdWriterEntry> = ifd.entries.iter().collect();
        entries.sort_by_key(|e| e.tag);

        let entry_count = entries.len();

        // Calculate where this IFD's overflow data starts:
        // current position + entry_count(2) + entries(12 each) + next_ifd_offset(4)
        let ifd_start = buf.len();
        let overflow_start = ifd_start + 2 + entry_count * 12 + 4;

        // First pass: collect overflow data and compute offsets
        let mut overflow = Vec::new();
        let mut entry_offsets: Vec<Option<u32>> = Vec::with_capacity(entry_count);

        for entry in &entries {
            let total_bytes = entry.data.len();
            if total_bytes <= 4 {
                entry_offsets.push(None); // inline
            } else {
                let offset = overflow_start + overflow.len();
                entry_offsets.push(Some(offset as u32));
                // Re-encode data in the correct byte ordering
                let encoded = self.encode_entry_data(entry);
                overflow.extend_from_slice(&encoded);
            }
        }

        // Write entry count
        self.write_u16(buf, entry_count as u16);

        // Write entries
        for (idx, entry) in entries.iter().enumerate() {
            self.write_u16(buf, entry.tag);
            self.write_u16(buf, entry.entry_type.to_code());
            self.write_u32(buf, entry.count);

            match entry_offsets[idx] {
                None => {
                    // Inline: write value left-aligned in 4 bytes
                    let encoded = self.encode_entry_data(entry);
                    buf.extend_from_slice(&encoded);
                    // Pad to 4 bytes
                    for _ in encoded.len()..4 {
                        buf.push(0);
                    }
                }
                Some(offset) => {
                    // Overflow: write offset to data
                    self.write_u32(buf, offset);
                }
            }
        }

        // Write next IFD offset
        if has_next {
            // Will be at the end of our overflow data
            let next_offset = overflow_start + overflow.len();
            self.write_u32(buf, next_offset as u32);
        } else {
            self.write_u32(buf, ifd.next_ifd_offset);
        }

        // Write overflow data
        buf.extend_from_slice(&overflow);
    }

    /// Re-encode an entry's data from native LE to the target byte ordering.
    /// The entry data is always stored as LE during building; this converts
    /// to the TIFF's byte ordering.
    fn encode_entry_data(&self, entry: &IfdWriterEntry) -> Vec<u8> {
        match self.bo {
            ByteOrdering::LE => entry.data.clone(),
            ByteOrdering::BE => {
                let elem_size = entry.entry_type.size() as usize;
                let mut out = Vec::with_capacity(entry.data.len());
                for chunk in entry.data.chunks_exact(elem_size) {
                    // Reverse each element for BE. For SRational (8 bytes),
                    // each 4-byte half is reversed independently.
                    match elem_size {
                        1 => out.push(chunk[0]),
                        2 => out.extend_from_slice(&[chunk[1], chunk[0]]),
                        4 => out.extend_from_slice(&[chunk[3], chunk[2], chunk[1], chunk[0]]),
                        8 => {
                            // Two 4-byte values (numerator, denominator)
                            out.extend_from_slice(&[chunk[3], chunk[2], chunk[1], chunk[0]]);
                            out.extend_from_slice(&[chunk[7], chunk[6], chunk[5], chunk[4]]);
                        }
                        _ => out.extend_from_slice(chunk),
                    }
                }
                out
            }
        }
    }

    fn write_u16(&self, buf: &mut Vec<u8>, value: u16) {
        match self.bo {
            ByteOrdering::LE => buf.extend_from_slice(&value.to_le_bytes()),
            ByteOrdering::BE => buf.extend_from_slice(&value.to_be_bytes()),
        }
    }

    fn write_u32(&self, buf: &mut Vec<u8>, value: u32) {
        match self.bo {
            ByteOrdering::LE => buf.extend_from_slice(&value.to_le_bytes()),
            ByteOrdering::BE => buf.extend_from_slice(&value.to_be_bytes()),
        }
    }
}
