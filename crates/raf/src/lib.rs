pub mod cfa;
pub mod header;
pub mod meta;
pub mod tiff;

use cfa::CfaInfo;
use header::Header;
use meta::MetaContainer;
use tiff::Tiff;

#[derive(thiserror::Error, Debug)]
pub enum RafParseError {
    #[error("Header parse error: {0}")]
    Header(#[from] header::HeaderParseError),

    #[error("TIFF parse error: {0}")]
    Tiff(#[from] tiff::TiffParseError),

    #[error("Meta container parse error: {0}")]
    Meta(#[from] meta::MetaParseError),

    #[error("CFA info parse error: {0}")]
    Cfa(#[from] cfa::CfaParseError),
}

pub struct Raf<'a> {
    pub header: Header<'a>,
    pub cfa_tiff: Tiff<'a>,
    pub cfa: CfaInfo,
    pub meta: MetaContainer<'a>,
}

impl<'a> Raf<'a> {
    pub fn parse(data: &'a [u8]) -> Result<Self, RafParseError> {
        let header = Header::parse(data)?;

        let cfa_start = header.cfa_data_offset as usize;
        let cfa_end = cfa_start + header.cfa_data_length as usize;
        let cfa_block = &data[cfa_start..cfa_end];
        let cfa_tiff = Tiff::parse(cfa_block)?;

        let cfa = CfaInfo::parse(&cfa_tiff)?;

        let meta_start = header.meta_container_offset as usize;
        let meta_end = meta_start + header.meta_container_length as usize;
        let meta_block = &data[meta_start..meta_end];
        let meta = MetaContainer::parse(meta_block)?;

        Ok(Raf {
            header,
            cfa_tiff,
            cfa,
            meta,
        })
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;

    #[test]
    fn test_uncompressed() {
        let data = std::fs::read("../../samples/uncompressed.RAF");
        if data.is_err() {
            eprintln!("Skipping test: no file found: {}", data.err().unwrap());
            return;
        };
        let data = data.unwrap();
        let raf = Raf::parse(&data).unwrap();

        eprintln!("=== Outer IFD ===");
        dbg!(&raf.cfa_tiff.ifds);

        // Follow 0xF000 into the sub-IFD
        let outer = &raf.cfa_tiff.ifds[0];
        let f000 = outer.find_tag(0xF000).expect("missing 0xF000 tag");
        let sub_ifd_offset = f000.as_u32(raf.cfa_tiff.byte_ordering).unwrap();
        let sub_ifd = raf.cfa_tiff.parse_sub_ifd(sub_ifd_offset).unwrap();

        eprintln!("=== Sub-IFD (Fuji tags) ===");
        dbg!(&sub_ifd);

        let bo = raf.cfa_tiff.byte_ordering;
        assert_eq!(sub_ifd.find_tag(0xF001).unwrap().as_u32(bo).unwrap(), 7872);
        assert_eq!(sub_ifd.find_tag(0xF002).unwrap().as_u32(bo).unwrap(), 5196);
        assert_eq!(sub_ifd.find_tag(0xF003).unwrap().as_u32(bo).unwrap(), 14);
        assert_eq!(sub_ifd.find_tag(0xF007).unwrap().as_u32(bo).unwrap(), 2048);
        assert_eq!(sub_ifd.find_tag(0xF009).unwrap().as_u32(bo).unwrap(), 142);
        assert_eq!(sub_ifd.find_tag(0xF011).unwrap().as_i32(bo).unwrap(), -620);
        assert_eq!(sub_ifd.find_tag(0xF012).unwrap().as_i32(bo).unwrap(), -180);

        // Black levels — 36 values, all 1023
        let black_levels = sub_ifd.find_tag(0xF00A).unwrap().as_u32_vec(bo).unwrap();
        assert_eq!(black_levels.len(), 36);
        assert!(black_levels.iter().all(|&v| v == 1023));
    }

    #[test]
    fn test_meta_container() {
        let data = std::fs::read("../../samples/uncompressed.RAF");
        if data.is_err() {
            eprintln!("Skipping test: no file found: {}", data.err().unwrap());
            return;
        };
        let data = data.unwrap();
        let raf = Raf::parse(&data).unwrap();
        let meta = &raf.meta;

        // Sensor dimensions: 5196 × 7872
        assert_eq!(meta.sensor_dims.height, 5196);
        assert_eq!(meta.sensor_dims.width, 7872);

        // Crop origin: top=21, left=12
        assert_eq!(meta.crop_origin.top, 21);
        assert_eq!(meta.crop_origin.left, 12);

        // Effective dimensions: 5152 × 7728
        assert_eq!(meta.effective_dims.height, 5152);
        assert_eq!(meta.effective_dims.width, 7728);

        // Swapped variant: width-first
        assert_eq!(meta.effective_dims_swapped.height, 7728);
        assert_eq!(meta.effective_dims_swapped.width, 5152);

        // Output dims match effective dims
        assert_eq!(meta.output_dims.height, 5152);
        assert_eq!(meta.output_dims.width, 7728);

        // Aspect ratio: 2:3 (landscape 3:2)
        assert_eq!(meta.aspect_ratio.height, 2);
        assert_eq!(meta.aspect_ratio.width, 3);

        // Digital zoom inactive
        assert_eq!(meta.digital_zoom_flag.height, 0);
        assert_eq!(meta.digital_zoom_flag.width, 0);
        assert_eq!(meta.digital_zoom_origin.top, 0);
        assert_eq!(meta.digital_zoom_origin.left, 0);
        assert_eq!(meta.digital_zoom_size.height, 5152);
        assert_eq!(meta.digital_zoom_size.width, 7728);

        // FujiLayout: all 0x0C on X-Trans
        assert_eq!(meta.fuji_layout.0, [0x0C, 0x0C, 0x0C, 0x0C]);

        // CFA pattern: 36 bytes, all values 0-2
        for row in 0..6 {
            for col in 0..6 {
                let c = meta.cfa_pattern.color_at(row, col);
                assert!(c <= 2, "CFA color out of range: {c} at ({row}, {col})");
            }
        }

        // Bit depth: 14
        assert_eq!(meta.bit_depth_info.bit_depth, 14);
        assert_eq!(meta.bit_depth_info.unknown, 42);

        // RAFData blob: should be 21984 bytes
        assert_eq!(meta.raf_data.0.len(), 21984);

        // Model firmware: 120 bytes, starts with "X-T5"
        assert_eq!(meta.model_firmware.0.len(), 120);
        assert!(meta.model_firmware.0.starts_with(b"X-T5"));

        // No unknown records — all 16 tags are recognized
        assert_eq!(meta.unknown.len(), 0);

        eprintln!("=== Meta Container ===");
        dbg!(&meta);
    }

    #[test]
    fn test_cfa_info() {
        let data = std::fs::read("../../samples/uncompressed.RAF");
        if data.is_err() {
            eprintln!("Skipping test: no file found: {}", data.err().unwrap());
            return;
        };
        let data = data.unwrap();
        let raf = Raf::parse(&data).unwrap();
        let cfa = &raf.cfa;

        assert_eq!(cfa.width, 7872);
        assert_eq!(cfa.height, 5196);
        assert_eq!(cfa.bit_depth, 14);
        assert_eq!(cfa.pixel_data_offset, 2048);
        assert_eq!(cfa.pixel_data_size, 7872 * 5196 * 2);
        assert_eq!(cfa.max_raw_value(), 16383);
        assert!(cfa.is_uncompressed());
        assert_eq!(cfa.top_margin, -620);
        assert_eq!(cfa.left_margin, -180);

        // Black levels: all 1023
        assert!(cfa.black_levels.iter().all(|&v| v == 1023));

        // As-shot WB: G=302, R=624, B=460
        assert_eq!(cfa.as_shot_wb.green, 302);
        assert_eq!(cfa.as_shot_wb.red, 624);
        assert_eq!(cfa.as_shot_wb.blue, 460);

        // Auto WB: G=302, R=575, B=554
        assert_eq!(cfa.auto_wb.green, 302);
        assert_eq!(cfa.auto_wb.red, 575);
        assert_eq!(cfa.auto_wb.blue, 554);

        // Lens corrections: known counts
        assert_eq!(cfa.geometric_distortion.len(), 19);
        assert_eq!(cfa.chromatic_aberration.len(), 29);
        assert_eq!(cfa.vignetting.len(), 19);
    }

    #[test]
    fn test_cfa_round_trip() {
        let data = std::fs::read("../../samples/uncompressed.RAF");
        if data.is_err() {
            eprintln!("Skipping test: no file found: {}", data.err().unwrap());
            return;
        };
        let data = data.unwrap();
        let raf = Raf::parse(&data).unwrap();
        let original = &raf.cfa;

        // Write CfaInfo to bytes
        let mut buf = Vec::new();
        original.write(&mut buf).expect("Failed to write CFA TIFF");

        // Parse the written bytes back
        let tiff2 = tiff::Tiff::parse(&buf).expect("Failed to re-parse written TIFF");
        let round_tripped =
            cfa::CfaInfo::parse(&tiff2).expect("Failed to parse CfaInfo from written TIFF");

        // Compare every field
        assert_eq!(original.width, round_tripped.width);
        assert_eq!(original.height, round_tripped.height);
        assert_eq!(original.bit_depth, round_tripped.bit_depth);
        assert_eq!(original.pixel_data_offset, round_tripped.pixel_data_offset);
        assert_eq!(original.pixel_data_size, round_tripped.pixel_data_size);
        assert_eq!(original.black_levels, round_tripped.black_levels);
        assert_eq!(original.auto_wb, round_tripped.auto_wb);
        assert_eq!(original.as_shot_wb, round_tripped.as_shot_wb);
        assert_eq!(original.top_margin, round_tripped.top_margin);
        assert_eq!(original.left_margin, round_tripped.left_margin);
        assert_eq!(
            original.geometric_distortion,
            round_tripped.geometric_distortion
        );
        assert_eq!(
            original.chromatic_aberration,
            round_tripped.chromatic_aberration
        );
        assert_eq!(original.vignetting, round_tripped.vignetting);

        eprintln!("Round-trip OK: {} bytes written", buf.len());
    }
}
