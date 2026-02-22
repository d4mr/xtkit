pub struct Header<'a> {
    pub magic: &'a [u8; 16],
    pub format_version: &'a [u8; 4],
    pub camera_id: &'a [u8; 8],
    pub camera_model: &'a [u8; 32],
    pub directory_version: &'a [u8; 4],
    // unknown bytes: &[u8; 20],
    pub jpeg_preview_offset: u32,
    pub jpeg_preview_length: u32,
    pub meta_container_offset: u32,
    pub meta_container_length: u32,
    pub cfa_data_offset: u32,
    pub cfa_data_length: u32,
    // unknown/reserved: &[u8; 12],
}

impl<'a> std::fmt::Debug for Header<'a> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Headers")
            .field("magic", &std::str::from_utf8(self.magic).unwrap_or("???"))
            .field(
                "format_version",
                &std::str::from_utf8(self.format_version).unwrap_or("???"),
            )
            .field(
                "camera_id",
                &std::str::from_utf8(self.camera_id).unwrap_or("???"),
            )
            .field("camera_model", &self.camera_model_str().unwrap_or("???"))
            .field(
                "directory_version",
                &std::str::from_utf8(self.directory_version).unwrap_or("???"),
            )
            .field("jpeg_preview_offset", &self.jpeg_preview_offset)
            .field("jpeg_preview_length", &self.jpeg_preview_length)
            .field("meta_container_offset", &self.meta_container_offset)
            .field("meta_container_length", &self.meta_container_length)
            .field("cfa_data_offset", &self.cfa_data_offset)
            .field("cfa_data_length", &self.cfa_data_length)
            .finish()
    }
}

#[derive(thiserror::Error, Debug)]
pub enum HeaderParseError {
    #[error("Too short: need at least 148 bytes, got {len}")]
    TooShort { len: usize },

    #[error("Invalid magic number")]
    InvalidMagic,

    #[error("Invalid format version")]
    InvalidFormatVersion,
}

static MAGIC: &[u8] = b"FUJIFILMCCD-RAW ";
static FORMAT_VERSION: &[u8] = b"0201";

impl<'a> Header<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, HeaderParseError> {
        if data.len() < 148 {
            return Err(HeaderParseError::TooShort { len: data.len() });
        }

        let magic: &[u8; 16] = data[0..16].try_into().unwrap();
        if magic != MAGIC {
            return Err(HeaderParseError::InvalidMagic);
        }

        let format_version: &[u8; 4] = data[16..20].try_into().unwrap();
        if format_version != FORMAT_VERSION {
            return Err(HeaderParseError::InvalidFormatVersion);
        }

        let directory_version: &[u8; 4] = data[60..64].try_into().unwrap();

        let camera_id = data[20..28].try_into().unwrap();
        let camera_model = data[28..60].try_into().unwrap();

        let jpeg_preview_offset = u32::from_be_bytes(data[84..88].try_into().unwrap());
        let jpeg_preview_length = u32::from_be_bytes(data[88..92].try_into().unwrap());

        let meta_container_offset = u32::from_be_bytes(data[92..96].try_into().unwrap());
        let meta_container_length = u32::from_be_bytes(data[96..100].try_into().unwrap());

        let cfa_data_offset = u32::from_be_bytes(data[100..104].try_into().unwrap());
        let cfa_data_length = u32::from_be_bytes(data[104..108].try_into().unwrap());

        Ok(Self {
            magic,
            format_version,
            camera_id,
            camera_model,
            directory_version,
            jpeg_preview_offset,
            jpeg_preview_length,
            meta_container_offset,
            meta_container_length,
            cfa_data_offset,
            cfa_data_length,
        })
    }

    pub fn camera_model_str(&self) -> Result<&'a str, std::str::Utf8Error> {
        let end = self.camera_model.iter().position(|&b| b == 0).unwrap_or(32);
        std::str::from_utf8(&self.camera_model[..end])
    }

    pub fn camera_id_str(&self) -> Result<&'a str, std::str::Utf8Error> {
        std::str::from_utf8(&self.camera_id[..8])
    }

    pub fn directory_version_str(&self) -> Result<&'a str, std::str::Utf8Error> {
        std::str::from_utf8(&self.directory_version[..4])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// ground truth header bytes retrieved from a sample RAF file
    const HEADER_BYTES: [u8; 148] = [
        0x46, 0x55, 0x4a, 0x49, 0x46, 0x49, 0x4c, 0x4d, 0x43, 0x43, 0x44, 0x2d, 0x52, 0x41, 0x57,
        0x20, 0x30, 0x32, 0x30, 0x31, 0x46, 0x46, 0x31, 0x37, 0x39, 0x35, 0x30, 0x32, 0x58, 0x2d,
        0x54, 0x35, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x30, 0x34, 0x30, 0x30, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x94, 0x00, 0x55,
        0x29, 0x45, 0x00, 0x55, 0x2b, 0x0c, 0x00, 0x00, 0x56, 0xf4, 0x00, 0x55, 0x82, 0x00, 0x04,
        0xe0, 0x4a, 0x00, 0x00, 0x00, 0x00, 0x00, 0x04, 0xe0, 0x4a, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    ];

    #[test]
    fn parse_xt5_header() {
        let header = Header::parse(&HEADER_BYTES).unwrap();
        assert_eq!(header.jpeg_preview_offset, 0x94);
        assert_eq!(header.camera_model_str().unwrap(), "X-T5");
        dbg!(header);
    }
}
