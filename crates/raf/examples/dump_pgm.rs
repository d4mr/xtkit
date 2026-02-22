/// Dumps a grayscale PGM image from an uncompressed RAF file.
///
/// Usage: cargo run -p xtkit-raf --example dump_pgm -- <input.RAF> [output.pgm]
///
/// No demosaic, no WB, no color — just raw sensor values with black subtraction
/// and sRGB gamma, mapped to 8-bit grayscale.
use std::io::Write;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!("Usage: {} <input.RAF> [output.pgm]", args[0]);
        std::process::exit(1);
    }

    let input_path = &args[1];
    let output_path = if args.len() >= 3 {
        args[2].clone()
    } else {
        input_path.replace(".RAF", ".pgm").replace(".raf", ".pgm")
    };

    // Load and parse the RAF
    eprintln!("Loading {}...", input_path);
    let data = std::fs::read(input_path).expect("Failed to read input file");
    let raf = xtkit_raf::Raf::parse(&data).expect("Failed to parse RAF");

    let cfa = &raf.cfa;
    let meta = &raf.meta;

    eprintln!("Camera: {}", raf.header.camera_model_str().unwrap_or("?"));
    eprintln!(
        "Sensor: {}x{}, {}-bit",
        cfa.width, cfa.height, cfa.bit_depth
    );
    eprintln!(
        "Effective: {}x{}",
        meta.effective_dims.width, meta.effective_dims.height
    );
    eprintln!(
        "As-shot WB (GRB): {}, {}, {}",
        cfa.as_shot_wb.green, cfa.as_shot_wb.red, cfa.as_shot_wb.blue
    );
    eprintln!(
        "Black level: {} (uniform: {})",
        cfa.black_levels[0],
        cfa.black_levels.iter().all(|&v| v == cfa.black_levels[0])
    );

    // Verify this is uncompressed
    if !cfa.is_uncompressed() {
        eprintln!(
            "ERROR: pixel size {} != expected {} for uncompressed data.",
            cfa.pixel_data_size,
            cfa.width * cfa.height * 2
        );
        eprintln!("This file is compressed. This tool only handles uncompressed RAF.");
        std::process::exit(1);
    }

    // Access the raw pixel data from the CFA block
    let cfa_start = raf.header.cfa_data_offset as usize;
    let pixels_start = cfa_start + cfa.pixel_data_offset as usize;
    let pixels_end = pixels_start + cfa.pixel_data_size as usize;
    let pixel_bytes = &data[pixels_start..pixels_end];

    // Use effective area from meta container for the output crop
    let width = cfa.width as usize;
    let eff_w = meta.effective_dims.width as usize;
    let eff_h = meta.effective_dims.height as usize;
    let crop_top = meta.crop_origin.top as usize;
    let crop_left = meta.crop_origin.left as usize;

    eprintln!("Cropping to effective area: {eff_w}x{eff_h} (origin: {crop_top}, {crop_left})");

    // Write PGM (P5 = binary grayscale)
    let mut out = std::io::BufWriter::new(
        std::fs::File::create(&output_path).expect("Failed to create output file"),
    );
    write!(out, "P5\n{eff_w} {eff_h}\n255\n").expect("Failed to write PGM header");

    // Usable range after black subtraction
    let black = cfa.black_levels[0] as f32;
    let max_val = cfa.max_raw_value() as f32 - black;

    let mut row_buf = vec![0u8; eff_w];
    for row in 0..eff_h {
        let sensor_row = row + crop_top;
        for col in 0..eff_w {
            let sensor_col = col + crop_left;
            let byte_offset = (sensor_row * width + sensor_col) * 2;
            let raw = u16::from_le_bytes([pixel_bytes[byte_offset], pixel_bytes[byte_offset + 1]]);

            // Black subtraction → normalize to 0.0–1.0 → sRGB gamma
            let linear = ((raw as f32 - black).max(0.0) / max_val).min(1.0);
            let gamma = linear.powf(1.0 / 2.2);
            row_buf[col] = (gamma * 255.0) as u8;
        }
        out.write_all(&row_buf).expect("Failed to write pixel row");
    }

    out.flush().expect("Failed to flush output");
    eprintln!(
        "Wrote {output_path} ({eff_w}x{eff_h}, {:.1} MB)",
        (eff_w * eff_h) as f64 / 1_000_000.0
    );
}
