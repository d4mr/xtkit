# xtkit

Rust toolkit for Fujifilm X-Trans raw image processing. Parses RAF files from scratch, processes them on the GPU with wgpu, and targets both native and browser (WebGPU) from a single codebase.

Early stage — the RAF parser is complete and tested, the GPU pipeline is scaffolded. Working toward a fused compute shader that takes a raw sensor dump all the way to a viewable image in a single GPU dispatch.

## Why

Every open-source raw processor (RawTherapee, darktable, dcraw) handles X-Trans as an afterthought. Fuji's 6x6 color filter array is harder to demosaic than Bayer and the tooling reflects that — white balance is read from the wrong metadata field, film simulation recipes are ignored, and the demosaic algorithms are ports of Bayer methods with minimal adaptation.

xtkit is built specifically for X-Trans sensors. The RAF parser was reverse-engineered against real X-T5 files and documented in detail. The processing pipeline is designed around the 6x6 pattern from the start.

Long-term, the goal is a neural demosaic trained on pixel-shift ground truth from the X-T5 with real sensor data (using the native pixel shift feature on the XT-5, instead of simulated mosaics).

## Quick start

```bash
git clone https://github.com/d4mr/xtkit
cd xtkit
git lfs pull  # ~150MB of sample RAF files

# dump a grayscale image from a raw file
cargo run -p xtkit-raf --example dump_pgm -- samples/uncompressed.RAF output.pgm

# verify GPU compute works on your machine
cargo run -p xtkit-pipeline --example hello_compute

# run tests
cargo test
```

Requires Rust 1.85+ and a GPU. The pipeline uses wgpu, which targets Metal (macOS), Vulkan (Linux/Windows), and DX12 (Windows).

## Crates

### `xtkit-raf`

RAF file parser. Zero-copy, round-trippable, zero camera-specific dependencies (only `thiserror`).

- Full 148-byte header parsing with validation
- Generic TIFF parser/writer supporting IFD chains, sub-IFDs, LE/BE
- Fuji meta container (proprietary TLV, 16 known record types) with a declarative macro as single source of truth for parse/write/debug
- Typed `CfaInfo` struct from the CFA TIFF sub-IFD — dimensions, bit depth, black levels, white balance, lens corrections — with write-back support via `IfdWritable` trait
- 5 tests including a full CFA round-trip (parse → serialize → re-parse → assert equal)

### `xtkit-pipeline`

GPU processing pipeline. Depends on wgpu, has no knowledge of the RAF format. Takes a `RawImage` struct (pixels + metadata) and processes it on the GPU.

Currently scaffolded with device/queue setup and a hello-world compute shader that verifies the full CPU-GPU-CPU roundtrip. The real processing stages are next.

## Format reference

[`raf-format-notes.md`](raf-format-notes.md) is a 742-line reference document covering everything discovered about the RAF format:

- File structure (header, JPEG preview, meta container, CFA data block)
- CFA TIFF with 20 Fuji proprietary tags
- Meta container records (sensor dims, crop, CFA pattern, RAFData blob)
- The 22KB 0xC000 RAFData blob (ISP state, WB calibration tables, camera recipe)
- EXIF makernote tags for reconstructing film simulation recipes
- Analysis of how RawTherapee parses X-T5 files and where it gets things wrong

Notable findings:
- X-T5 does not have meta container tags 0x2000-0x2FF0 (WB presets), which breaks RawTherapee's WB path. Correct as-shot WB comes from CFA TIFF tag 0xF00E.
- Film simulation recipe is fully reconstructable from EXIF makernote tags. No open-source raw engine currently reads it for processing.
- The CFA pattern bytes in the meta container must be read in reverse order.

## Roadmap

**Next up**
- Fuji lossless decompression codec (block-based, gradient prediction + Golomb-Rice)
- Fused GPU kernel: black subtraction, white balance, demosaic, color matrix, tone curve — single dispatch, tiled with shared memory
- EXIF/makernote parser for film simulation recipe extraction

**Later**
- Web and native viewer app with pan/zoom and adjustment controls
- Neural joint demosaic-denoise trained on X-T5 pixel-shift multi-shot ground truth
- Open-source pixel-shift combiner (DNG output from 20 RAFs)

## License

TBD
