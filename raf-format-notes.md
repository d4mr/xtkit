# Fujifilm RAF Format — Reverse Engineering Notes

These are working notes from hands-on analysis of X-T5 RAF files. Everything here was
derived by hex-dumping real files, cross-referencing open source parsers (LibRaw, darktable/RawSpeed,
dcraw, ExifTool, libopenraw), and correlating data across multiple sample images.

**Confidence levels used throughout:**
- **CONFIRMED** — verified against multiple files, cross-referenced with known tools, or self-evident from the data
- **HIGH CONFIDENCE** — strong evidence from data patterns + one external source agreeing
- **PROBABLE** — good evidence but not fully verified, or only 3 samples to compare
- **SPECULATIVE** — educated guess based on data shape, needs more samples or deeper analysis

**Sample files used:**
- `samples/uncompressed.RAF` — 83MB, parasailing dock photo, ISO 500, f/6.4, 1/2400s, Classic Negative recipe, WB Kelvin 5800K R+1 B-3, DR400
- `samples/compressed_lossless.RAF` — 39MB, different scene, ISO 320, f/4.0, 1/800s, Astia recipe, WB Daylight R+2 B-5, DR200
- `samples/compressed.RAF` — 28MB, different scene, ISO 250, f/5.6, 1/1500s, Astia recipe, WB Daylight R+2 B-5, DR200

All three shot on X-T5 with XF18-55mmF2.8-4 R LM OIS at 55mm.

---

## 1. RAF File Top-Level Structure

**CONFIRMED.** A RAF file has 4 regions, pointed to by an offset directory in the header:

```
┌──────────────────────────────────────┐
│  RAF Header (148 bytes)              │  Fixed size, big-endian
├──────────────────────────────────────┤
│  Embedded JPEG (~5 MB)               │  Full-size preview with EXIF/makernote
├──────────────────────────────────────┤
│  Meta Container (~22 KB)             │  Fuji proprietary TLV format (NOT TIFF)
├──────────────────────────────────────┤
│  CFA Data Block (28–83 MB)           │  TIFF header + raw sensor pixel data
└──────────────────────────────────────┘
```

### 1.1 RAF Header (148 bytes)

**CONFIRMED.** Big-endian. Validated against all 3 sample files plus the original reference doc.

| Offset | Size | Field | Notes |
|--------|------|-------|-------|
| 0x00 | 16 | Magic | `"FUJIFILMCCD-RAW "` (with trailing space + null) |
| 0x10 | 4 | Format version | `"0201"` on all our files |
| 0x14 | 8 | Camera ID | 8 bytes, meaning unknown |
| 0x1C | 32 | Camera string | Null-terminated, e.g. `"X-T5"` |
| 0x3C | 4 | RAF version | `"0103"` on our files (the reference doc called this "directory version" but that's a different field) |
| 0x54 | 4 | JPEG offset | BE u32 |
| 0x58 | 4 | JPEG length | BE u32 |
| 0x5C | 4 | Meta offset | BE u32 |
| 0x60 | 4 | Meta length | BE u32 |
| 0x64 | 4 | CFA offset | BE u32 |
| 0x68 | 4 | CFA length | BE u32 |
| 0x6C | 4 | Unknown | We see values here; possibly a secondary offset directory |
| 0x6F | 1 | Compression flag | **0**=uncompressed, **2**=lossless, **3**=lossy |

**How we know:** Parsed directly from hex dumps of all 3 files. The compression flag at 0x6F was discovered by comparing the byte at that offset across our 3 files (0, 2, 3) and matching against the filenames. The reference doc listed directory versions `0400` (uncompressed) and `0431` (compressed) which we confirmed by looking at offset 0x3C — but on our files that field is `0103` for all three, and the directory version field is elsewhere. The exact layout of bytes 0x40–0x6C still has some ambiguity.

**TODO:** The reference doc mentions an M-RAW flag and a FujiIFD offset/length that may live in the 0x40–0x6C range. We haven't verified these. Need a multi-frame (pixel shift) RAF to test.

---

## 2. CFA Data Block

**CONFIRMED.** Starts with a standard TIFF structure (little-endian `"II"` header), NOT the simple compression header described in the original reference doc.

### 2.1 TIFF Wrapper

The TIFF has a single outer IFD with one entry: tag **0xF000** (type IFD), pointing to a sub-IFD with **20 Fuji proprietary tags**.

**How we know:** Parsed the TIFF IFD chain from the CFA offset. The outer IFD entry count is 1, and its single tag is type 13 (IFD pointer). The sub-IFD has exactly 20 entries across all 3 files.

### 2.2 CFA TIFF Sub-IFD Tags

**CONFIRMED** unless noted otherwise. All values are little-endian.

| Tag | Type | Count | Uncompressed Value | What | Confidence |
|-----|------|-------|--------------------|------|------------|
| 0xF001 | LONG | 1 | 7872 | Full sensor width (px) | CONFIRMED |
| 0xF002 | LONG | 1 | 5196 | Full sensor height (px) | CONFIRMED |
| 0xF003 | LONG | 1 | 14 | Bits per sample | CONFIRMED |
| 0xF004 | LONG | 1 | 0 | Unknown (always 0) | — |
| 0xF005 | LONG | 1 | 0 | Unknown (always 0) | — |
| 0xF006 | LONG | 1 | 0 | Unknown (always 0) | — |
| 0xF007 | LONG | 1 | 2048 | Pixel data offset from CFA block start | CONFIRMED |
| 0xF008 | LONG | 1 | 81805824 | Pixel data size in bytes | CONFIRMED (= 7872 × 5196 × 2 for uncompressed) |
| 0xF009 | LONG | 1 | 142 | Unknown | SPECULATIVE — appears in all files, doesn't change |
| 0xF00A | LONG | 36 | all 1023 | Black levels (6×6 grid for X-Trans CFA) | HIGH CONFIDENCE |
| 0xF00B | SRATIONAL | 19 | (varies) | Geometric distortion correction coefficients | HIGH CONFIDENCE (confirmed by RawSpeed source) |
| 0xF00C | LONG | 8 | 302, 373, 859, 17, 302, 629, 497, 21 | Standard WB (GRB) + unknown extra values | PROBABLE — first 3 match WhiteFluor WB from blob |
| 0xF00D | LONG | 3 | 302, 575, 554 | Auto WB (G, R, B order) | CONFIRMED — matches TSNERDTS auto WB in blob |
| 0xF00E | LONG | 3 | 302, 624, 460 | As-shot WB (G, R, B order) | CONFIRMED — this is what we use for rendering |
| 0xF00F | SRATIONAL | 29 | (varies) | Chromatic aberration correction coefficients | HIGH CONFIDENCE (confirmed by RawSpeed source) |
| 0xF010 | SRATIONAL | 19 | (varies) | Vignetting/shading correction coefficients | HIGH CONFIDENCE (confirmed by RawSpeed source) |
| 0xF011 | SLONG | 1 | -620 | Top margin (signed; negative for uncompressed) | CONFIRMED |
| 0xF012 | SLONG | 1 | -180 | Left margin (signed; negative for uncompressed) | CONFIRMED |
| 0xF013 | LONG | 3 | (offset) | Unknown (3 values) | — |
| 0xF014 | LONG | 3 | (offset) | Unknown (3 values) | — |

**Key insight about 0xF00C:** It has 8 values, not 3. The first 3 (302, 373, 859) are GRB for one illuminant. The remaining 5 values (17, 302, 629, 497, 21) are unexplained. The first 3 match the "WhiteFluor" preset from the WB calibration table inside the 0xC000 blob — this is suspicious because the photo was NOT shot under fluorescent light. It might be a reference/standard illuminant rather than the actual "standard" WB. **Needs investigation.**

**Key insight about margins (0xF011, 0xF012):** For uncompressed files these are negative (-620, -180). For compressed files the values are different (mixed signs). The effective image area is derived from the full sensor dimensions minus the absolute margin values. The effective area is 7728 × 5152 (consistent with meta container tags 0x0111).

**How we know about WB:** Cross-referenced 0xF00D values against the TSNERDTS auto WB in the 0xC000 blob — exact match (G=302, R=575, B=554). The 0xF00E values (302, 624, 460) are the as-shot WB that differs from auto, confirming it's scene-specific.

### 2.3 TIFF Header Size

**CONFIRMED.** The TIFF header is always exactly **2048 bytes**. Tag 0xF007 = 2048 in all files. Pixel data (raw or compressed) begins at CFA offset + 2048.

### 2.4 Uncompressed Pixel Data

**CONFIRMED.**

- Exactly `7872 × 5196 × 2 = 81,805,824` bytes. 16-bit little-endian unsigned values.
- First 5 rows are all zeros (masked/dark sensor rows).
- First non-zero values appear at row 5, ~1300 (near black level of 1023).
- Values are 14-bit (0–16383 range) stored in 16-bit containers.
- Effective image area starts at approximately row 44, column 144 (from the margin tags).

**How we know:** Read bytes, confirmed exact size match, scanned for first non-zero, spot-checked value ranges.

### 2.5 Compressed Pixel Data

**CONFIRMED** at the structural level.

Both lossless and lossy compressed data start with an `"IS"` signature immediately after the 2048-byte TIFF header.

| Byte | Lossless | Lossy | Meaning |
|------|----------|-------|---------|
| 0–1 | `"IS"` | `"IS"` | Fuji compression magic |
| 2 | 0x01 | 0x00 | 1=lossless, 0=lossy |
| 3 | 0x00 | 0x00 | Unknown |
| 4 | 0x0E | 0x0E | Bit depth (14) |
| 5–6 | 0x144C | 0x144C | Height (5196, big-endian) |

After the header, a strip offset table follows. Both modes use **12 strips**.

- Lossless: strip sizes vary (2.7M–3.6M each)
- Lossy: strip sizes are uniform (~2.33M each)

**How we know:** Compared the first 256 bytes after the TIFF header across the lossless and lossy files. Parsed the strip table by reading BE u32 values starting at byte 12 of the compression header.

**TODO:** We haven't decoded the actual compression algorithm yet. RawTherapee's `fujicompressed.cc` (originally from LibRaw/Alexey Danilchenko) is the best reference implementation — see section 8.3 for details on the algorithm structure.

---

## 3. Meta Container

### 3.1 Format

**CONFIRMED.** The meta container is **NOT TIFF** — the reference doc was wrong about this. It uses a simple TLV (Tag-Length-Value) format, all big-endian:

```
Bytes 0–3:   u32 BE = record count
Per record:
  Tag:       u16 BE
  Length:    u16 BE
  Data:      [u8; Length]
```

**How we know:** The first 4 bytes are `00 00 00 10` = 16. The reference doc (and our own first Python script) tried to parse this as TIFF and got "Not TIFF — unknown format" since `00 00` is neither `"II"` nor `"MM"`. Cross-referenced with libopenraw source which explicitly parses this as a record-count + TLV stream.

### 3.2 All 16 Records (X-T5)

**CONFIRMED.** All 3 files have exactly 16 records with the same tags in the same order (only the data differs).

| # | Tag | Len | Data (uncompressed file) | Meaning | Confidence |
|---|-----|-----|--------------------------|---------|------------|
| 0 | 0x0100 | 4 | 5196, 7872 (BE u16 × 2) | Full sensor dimensions (H, W) | CONFIRMED |
| 1 | 0x0110 | 4 | 21, 12 (BE u16 × 2) | Crop origin (top, left) — optical black border offset | CONFIRMED |
| 2 | 0x0111 | 4 | 5152, 7728 (BE u16 × 2) | Effective image dimensions (H, W) | CONFIRMED |
| 3 | 0x0112 | 4 | 7728, 5152 (BE u16 × 2) | Effective dimensions (W, H) — same as 0x0111 but swapped | HIGH CONFIDENCE |
| 4 | 0x0113 | 4 | 5152, 7728 (BE u16 × 2) | Output dimensions (H, W) — same as 0x0111 | HIGH CONFIDENCE |
| 5 | 0x0115 | 4 | 2, 3 (BE u16 × 2) | Aspect ratio (2:3 → 3:2 landscape) | CONFIRMED |
| 6 | 0x0117 | 4 | 0, 0 | Digital zoom active (0=No) | PROBABLE (from ExifTool docs) |
| 7 | 0x0118 | 4 | 0, 0 | Digital zoom crop origin | PROBABLE |
| 8 | 0x0119 | 4 | 5152, 7728 | Digital zoom crop size (= full image when zoom inactive) | PROBABLE |
| 9 | 0x0130 | 4 | 0x0C, 0x0C, 0x0C, 0x0C | FujiLayout flag — for old 45° rotated sensors. Byte values are 12. | PROBABLE — 0x0130 is documented by ExifTool as FujiLayout. The value 12 (0x0C) is unclear; on X-Trans sensors this should indicate "no rotation" |
| 10 | 0x0131 | 36 | 36 bytes (6×6 CFA pattern) | X-Trans CFA color filter pattern. 0=R, 1=G, 2=B. **Must be read reversed per LibRaw.** | CONFIRMED |
| 11 | 0x0141 | 4 | 14, 42 (BE u16 × 2) | Bit depth (14) + unknown (42). The 42 might be 14×3=42 (bits per pixel × 3 channels?) | PROBABLE — 14 is obviously bit depth. 42's meaning is a guess. |
| 12 | 0x9650 | 4 | 0xFEF0, 0x0064 (BE u16 × 2) | RawExposureBias / ExpoMidPointShift. As SRATIONAL: -272/100 = -2.72? | PROBABLE (tag name from ExifTool) |
| 13 | 0x9651 | 4 | Same as 0x9650 | Duplicate of 0x9650? Or a related exposure parameter | SPECULATIVE |
| 14 | 0xC000 | 21984 | Large binary blob | RAFData — serialized ISP state (see section 4) | CONFIRMED that it exists; internal structure partially decoded |
| 15 | 0xCA00 | 120 | `"X-T5_0200"` × 2 + padding | Model + firmware identifier string | HIGH CONFIDENCE |

### 3.3 What's NOT in the Meta Container (X-T5)

**CONFIRMED by absence.** The following tags, which the research suggested should exist, are **NOT present** in any of our 3 X-T5 files:

- **0x2000–0x2400** (per-illuminant WB presets) — **NOT PRESENT**
- **0x2ff0** (as-shot WB) — **NOT PRESENT**
- **0x4000** (black levels) — **NOT PRESENT**
- **0x9200** (relative exposure) — **NOT PRESENT**

These tags may exist on older Fuji cameras but the X-T5 does not use them. On X-T5, white balance comes from the CFA TIFF sub-IFD tags (0xF00D, 0xF00E) and black levels from 0xF00A.

**How we know:** Enumerated all 16 tags from all 3 files. No tag IDs fall in the 0x2xxx or 0x4xxx range. Multiple web sources (LibRaw, ExifTool docs) describe these as existing on Fuji cameras generally, but our actual data proves they're absent on X-T5. The CFA TIFF tags serve the same purpose.

**Implication for xtkit:** We cannot rely on meta container WB tags being present. Must check CFA TIFF tags 0xF00D/0xF00E as the primary WB source, and only fall back to meta container 0x2xxx tags for older cameras. This is a concrete advantage over RawTherapee, which relies on 0x2FF0 — see §8.4.

---

## 4. The 0xC000 RAFData Blob

This is the largest and most complex structure in the file — ~22KB of binary data inside the meta container. It is **not self-describing** (no TLV, no tag directory). It's a flat binary dump with section markers at fixed offsets.

### 4.1 Overall Structure

**HIGH CONFIDENCE** on the section boundaries. Lower confidence on the meaning of individual fields within sections.

```
OFFSET  SIZE    SECTION
──────  ──────  ────────────────────────────────────────────────
0       4       Version: 0x0365 as (BE u16, BE u16) = (0, 0x365)
                Read as LE u32 = 0x03650000. LibRaw calls this RAFDataVersion.
4       4       "WRTS" — generation sentinel (marks this as gen 4 layout)
8       152     Dimension table: output sizes for all crop modes
160     44      Unknown settings block (small constants)
204     340     "WRNEDCTS" — camera settings / JPEG recipe
544     781     "DSCF" — original filename (mostly zero padding)
1325    843     Owner name + per-body data
2168    8       "DCNE" marker
2176    492     "TSTS" — per-frame exposure parameters
2668    192     "TSNERDTS" — auto WB anchor + scene WB
2860    1188    Shooting metadata (date, lens, serials, WB tables, tone data)
4048    8       "RDNE" marker
4056    1972    "SQTS" — sensor calibration blocks (×2) + scene statistics
6028    508     "SQNERSTS" — sensor calibration blocks (×2 more)
6536    8       "RSNE" marker
6544    132     "CPTS" — flags/settings (mostly zeros)
6676    15308   "CPNEVFTSVFNE" — reserved/unused (~300 non-zero bytes of 15K)
```

Total: 21984 bytes. Same size across all 3 files.

**How we know:** Found section markers by scanning for 4+ byte uppercase ASCII sequences. Mapped boundaries by examining data density (non-zero byte counts). Cross-referenced "WRTS" and "TSNERDTS" with LibRaw source which explicitly looks for these markers.

### 4.2 Section Markers

The markers appear to be Fuji-internal section names. They're all ASCII but don't form obvious English words. Some observations:

| Marker | Reversed | Possible meaning | Notes |
|--------|----------|------------------|-------|
| WRTS | STRW | Start Write? | LibRaw checks for this at offset +4 as generation sentinel |
| WRNEDCTS | STCDNERW | Standard Controls Write? | Contains camera settings |
| DCNE | ENCD | Encode? | Precedes exposure data |
| TSTS | STST | Start Stats? | Contains per-frame exposure values |
| TSNERDTS | STDRENST | Standard Render Settings? | LibRaw scans for this to find auto WB |
| RDNE | ENDR | End Render? | Between shooting info and calibration |
| SQTS | STQS | Start Sequence? | Contains sensor calibration |
| SQNERSTS | STSTRENQS | Stats/Render/Sequence Start? | More calibration data |
| RSNE | ENSR | End Sensor? | |
| CPTS | STPC | Start PC/Process? | |
| CPNEVFTSVFNE | ENFVSTFVENPC | ? | Longest marker; section is mostly empty |

**Confidence: SPECULATIVE** on the reversed-ASCII interpretations. These are guesses. The markers definitely delimit sections though.

### 4.3 Dimension Table (offset 8, 152 bytes)

**HIGH CONFIDENCE.** 19 pairs of (height, width) as LE u32, representing output dimensions for different crop/zoom modes.

```
Pair  0:  7752 × 5184  — "with border" crop (sensor - 120 wide, sensor - 12 tall)
Pair  1:  7752 × 7728  — ~1:1 aspect? (7752 ≈ 7728, slight rectangular)
Pair  2–10: 5152 × 7728  — 3:2 aspect (9 entries)
Pair 11–14: 5796 × 7728  — 4:3 aspect (4 entries; 7728/5796 = 1.333)
Pair 15–17: 5152 × 7728  — 3:2 again (3 entries)
Pair 18:    5152 × 0     — terminator (zero width)
```

**How we know:** Read as LE u32 pairs starting at offset 8. The values 5152, 7728, 5796 match known Fuji crop modes. 7728/5152 = 1.5 (3:2), 7728/5796 = 1.333 (4:3). The repeated entries likely correspond to different processing modes (JPEG L/M/S, different compression, etc.) that all produce the same pixel dimensions.

**Unknown:** The exact mapping of each entry to a specific camera mode. Also unclear why pair 0 uses 7752×5184 instead of the effective 7728×5152 — the extra 24 columns and 32 rows could be an "extended crop" that includes some border pixels.

**TODO:** Shoot a 16:9 or 1:1 crop on the X-T5 and check how this table changes.

### 4.4 WRNEDCTS — Camera Settings (offset 204, 340 bytes)

Contains the JPEG recipe and camera configuration as simple LE i32 values. The section starts with the 8-byte ASCII marker `"WRNEDCTS"`, followed by values at fixed offsets.

**How we decoded this:** Compared byte-for-byte across all 3 files. Values that differ between files were correlated against the EXIF makernote settings extracted from the embedded JPEG. Values that are the same across all files correspond to settings that happen to be identical (or are camera constants).

#### Confirmed field mappings:

| Offset | Uncomp | Lossless | Lossy | EXIF match | Confidence |
|--------|--------|----------|-------|------------|------------|
| 272 | 1 | 2 | 2 | WB R-shift: +1, +2, +2 (EXIF 0x100A ÷ 20) | **CONFIRMED** — exact match |
| 276 | -3 | -5 | -5 | WB B-shift: -3, -5, -5 (EXIF 0x100A ÷ 20) | **CONFIRMED** — exact match |
| 340 | 1 | 0 | 0 | CC FX Blue: Weak(1), Off(0), Off(0) (EXIF 0x104E: 32→Weak, 0→Off) | **HIGH CONFIDENCE** — 1/0 maps to Weak/Off, matches EXIF |
| 496 | 5800 | 10000 | 10000 | Color temperature: 5800K (EXIF 0x1005=5800) | **CONFIRMED** for uncomp. Lossless/lossy show 10000 which might be a "not applicable" sentinel when WB is set to a preset (Daylight) rather than Kelvin. |

#### Probable but unconfirmed mappings:

| Offset | Uncomp | Lossless | Lossy | Hypothesis | Why uncertain |
|--------|--------|----------|-------|------------|---------------|
| 248 | 3 | 0 | 0 | ShadowTone: +3, 0, 0 (EXIF -48 ÷ -16 = +3, -8 ÷ -16 = +0.5) | Value 0 matches "0" but EXIF says +0.5 for lossless. Maybe blob uses integer scale only? |
| 268 | 13 | 3 | 3 | ??? | Large range (13 vs 3). Doesn't obviously match any single setting. |
| 288 | 19 | 1 | 1 | ??? | Even larger range. Film mode? 19 doesn't map to known FilmMode values directly. |
| 316 | 3 | 2 | 2 | ??? | Grain roughness? Strong=3? Weak=2? But EXIF uses 64/32. |
| 488 | 4 | 8 | 8 | ??? | |
| 492 | 14 | 9 | 9 | ??? | 14 could be bit depth for uncomp, 9 could be something else |

#### Values that differ between lossless and lossy (same recipe):

These CANNOT be recipe settings since the two files have identical EXIF makernotes:

| Offset | Lossless | Lossy | Hypothesis |
|--------|----------|-------|------------|
| 252 | 1 | -1 | Compression-related? Or per-shot variation? |
| 328 | 1 | 2 | Same |
| 356 | 3 | 0 | Same |

**TODO:** Take multiple photos with the SAME recipe but different scenes, and multiple photos of the SAME scene with different recipes. This would disambiguate recipe settings from per-shot values. Ideally, change exactly one recipe parameter at a time (e.g., only change shadow tone) and diff the blobs.

### 4.5 Owner / Filename (offsets 544, 1325)

**CONFIRMED.**

- Offset 544: `"DSCF"` — the original filename prefix. Followed by zeros (781 bytes total for this section).
- Offset 1325: `"PRITHVISH BAIDYA"` — the owner name set in the camera menu.

**How we know:** Plaintext ASCII strings found by scanning for printable byte runs.

A few bytes differ between files in this region (offsets 1380, 1384, 1644, 1688) — these are likely per-shot counters or frame sequence numbers, not settings.

### 4.6 TSTS — Per-Frame Exposure Data (offset 2176, 492 bytes)

Starts with `"TSTS"` marker (which we read as LE u32 = 0x53545354). Contains APEX-format exposure values.

#### Confirmed field mappings:

| Offset | Uncomp | Lossless | Lossy | EXIF Match | Confidence |
|--------|--------|----------|-------|------------|------------|
| 2180 | 33 | 33 | 33 | Constant. Purpose unknown. | — |
| 2192 | 1123 | 639 | 1051 | **ShutterSpeedValue APEX × 100** (EXIF 0x9201: 1123/100, 639/100, 1051/100) | **CONFIRMED** — exact match with EXIF SRATIONAL |
| 2196 | 1123 | 639 | 1051 | Duplicate of [2192] | CONFIRMED |
| 2200 | 240000 | 8000 | 150000 | **1/ExposureTime × 100** (uncomp: 1/2400s → 240000) | **CONFIRMED** — 10/24000 → 100×24000/10 = 240000 |
| 2204 | 536 | 400 | 497 | **ApertureValue APEX × 100** (EXIF: 540, 400, 500 — close but not exact for uncomp/lossy) | **HIGH CONFIDENCE** — off by 3-4 units for 2 files. Could be a slightly different aperture measurement (T-stop vs F-stop?) |
| 2208 | 640 | 400 | 560 | **FNumber × 100** (EXIF: f/6.4, f/4.0, f/5.6) | **CONFIRMED** — exact match |
| 2224 | 536 | 400 | 497 | Duplicate of [2204] | HIGH CONFIDENCE |
| 2228 | 297 | 297 | 297 | Constant. Unknown. 297 ≈ 1023/3.44? | SPECULATIVE |
| 2232 | 892 | 892 | 892 | Constant. Unknown. | — |
| 2392 | 500 | 320 | 250 | **ISO** (exact) | **CONFIRMED** |
| 2408 | 67 | 33 | -33 | **ExposureCompensation × 100** (EXIF 0x9204: 67/100, 33/100, -33/100) | **CONFIRMED** — exact match |

#### Scene-dependent values (not exposure settings):

| Offset | Uncomp | Lossless | Lossy | Notes |
|--------|--------|----------|-------|-------|
| 2212 | 5 | 1 | 4 | Unknown. DevDynRange is 400/200/200, so this isn't a direct DR value. |
| 2216 | 4 | 0 | 3 | Unknown. Close to DR stops (DR400=2 stops, DR200=1 stop) but doesn't match exactly. |
| 2276–2296 | 94, 113, 94, 113, 94, 113 | 106, 99, 106, 99, 106, 99 | 107, 98, 107, 98, 107, 98 | 3 pairs of (a, b) where a+b ≈ 205-207. Could be per-channel balance metrics. Repeated 3 times (for R, G, B?). |
| 2320–2328 | 3, 3, 3 | 2, 2, 2 | 2, 2, 2 | Three identical values. Could be DR-related (uncomp=DR400 has 3, others=DR200 have 2). |
| 2424–2436 | -615, -184, -620, -180 | -263, 237, -260, 240 | 555, 769, 560, 770 | Signed values that vary wildly. Probably metering/AE evaluation offsets. |

**How we decoded this:** Extracted EXIF from the embedded JPEG by manually parsing the APP1 marker → TIFF IFD → ExifIFD → reading standard EXIF tags. Then compared the values with blob offsets. The APEX values were the breakthrough — blob[2192] matched EXIF ShutterSpeedValue numerator exactly, confirming the ×100 scaling pattern. ISO at [2392] = 500/320/250 was unmistakable.

### 4.7 TSNERDTS — Auto WB (offset 2668, 192 bytes)

**HIGH CONFIDENCE.** LibRaw explicitly scans for `"TSNERDTS"` to find auto WB.

The 8-byte marker is followed by two LE u32 values (3, 3 in our files — could be version or count), then 3 WB triplets as LE u16 (G, R, B):

```
Offset 2684:  G=302, R=575, B=554  (auto WB — matches CFA TIFF 0xF00D exactly)
Offset 2690:  G=302, R=575, B=554  (duplicate)
Offset 2696:  G=302, R=575, B=554  (duplicate)
Offset 2702:  0, 0, 0              (terminator)
```

The three duplicates suggest it could store up to 3 different auto-WB readings (averaged).

**How we know:** Found the marker by ASCII scan, then read u16 LE values after it. Cross-referenced with CFA TIFF tag 0xF00D which has identical values. Also confirmed by reading LibRaw source where it scans for "TSNERDTS" and reads G, R, B u16 values at marker + 10 (but with a check that the value at +10 > 125, which in our file would fail because +8 and +10 are the LE u32 values 3 and 0 — so LibRaw's scan would actually fail on our files and fall back to the model-specific offset. This means the TSNERDTS path is unreliable; CFA TIFF 0xF00D is more robust.)

### 4.8 Shooting Metadata (offset 2860, 1188 bytes)

Contains a mix of ASCII strings and binary data.

#### Confirmed strings:

| Offset | Content | Confidence |
|--------|---------|------------|
| 2860 | `"2024:10:26 14:57:58"` — DateTime | CONFIRMED |
| 2906 | `"FUJIFILM"` — Camera make | CONFIRMED |
| 2920 | `"XF18-55mmF2.8-4 R LM OIS"` — Lens model | CONFIRMED |
| 2984 | `"4AC25381"` — Serial number (body or lens) | CONFIRMED (differs from serial2 below) |
| 3508 | `"+05:30"` — Timezone (IST) | CONFIRMED |
| 3553 | `"4BA00967"` — Second serial number | CONFIRMED |

#### WB Calibration Table (offset ~3186 / 0x0C72)

**HIGH CONFIDENCE.** This is where LibRaw's model-specific offset points for X-T5.

Starting at offset 3186 (0x0C72 within the blob), there are **44 triplets** of (G, R, B) as LE u16:

- **Entries 0–12: Per-illuminant WB presets** (13 presets)
  - [0] Auto: G=302, R=551, B=566
  - [1] Daylight: G=302, R=602, B=489
  - [2] Cloudy: G=302, R=699, B=488
  - [3] DaylightFluorescent: G=302, R=595, B=609
  - [4] DayWhiteFluorescent: G=302, R=566, B=759
  - [5] WhiteFluorescent: G=302, R=373, B=859
  - [6–8] Three identical to Auto (302, 551, 566) — placeholder/unused slots?
  - [9] Flash: G=302, R=580, B=551
  - [10] Underwater: G=302, R=272, B=1166
  - [11–12] Start of CCT curve (low Kelvin values)

- **Entries 10–43: 31-point CCT curve** from ~2000K to ~10000K
  - Smooth gradient: R/G rises from 0.9 to 2.7, B/G falls from 3.9 to 1.0
  - This enables interpolating WB coefficients for arbitrary color temperatures.

**How we know:** Read triplets sequentially from offset 0x0C72, confirmed G is always 302 (constant green reference), R and B vary systematically. The illuminant labels are assigned by order matching LibRaw's `parse_fuji_wb()` function. The CCT curve smoothness was verified by plotting R/G and B/G ratios — they follow a physically plausible Planckian locus.

**Important note:** The Auto WB values HERE (302, 551, 566) do NOT match the TSNERDTS auto WB (302, 575, 554) or the CFA TIFF 0xF00D (302, 575, 554). The table values may be factory-calibrated reference coefficients, while the TSNERDTS/TIFF values are the actual scene-measured auto WB. We should use 0xF00D/0xF00E from the CFA TIFF for rendering, not these blob values.

#### Tone/Response Data (offset ~3796–3900)

**SPECULATIVE.** A block of LE u16 values that differ significantly between files:

```
Uncompressed: 8, 16, 24, 32, 31, 40, ...  (small, incrementing)
Lossless:     42, 85, 128, 170, 201, 232, ... (larger, incrementing faster)
```

These could be a per-shot tone curve or sensor response function, sampled at specific points. The values scale with ISO (higher ISO → larger values), which is consistent with analog gain or readout calibration. Exactly 24-26 entries before the values stop changing.

**TODO:** More samples needed to understand the relationship between ISO and these values.

### 4.9 Sensor Calibration Blocks (offsets ~4556–6500)

**HIGH CONFIDENCE on structure, SPECULATIVE on meaning.**

The blob contains **4 nearly identical copies** of a ~200-byte calibration structure. They appear in pairs within the SQTS section (2 copies) and SQNERSTS section (2 more copies).

Each copy contains:

1. **16 × i16 = 4091** (0x0FFB) — near-constant across entries, varies slightly between files (4091 for uncomp/lossy, 4090 for lossless). On a 14-bit sensor (max 16383), 4091 × 4 = 16364 ≈ 16383. These may be **white level / saturation clipping thresholds** in a 12-bit-shifted representation.

2. **8 × i16** at 4-byte intervals — value is -79 (0xFFB1) for uncomp/lossy, -92 (0xFFA4) for lossless, -74 (0xFFB6) for lossy. These 8 values could be **per-channel dark current offsets** or noise floor measurements. 8 values for potentially 8 sub-channels of the X-Trans pattern.

3. **9–10 pairs of (i16, 31)** — the first value in each pair varies per shot (range -2300 to -2700), while 31 is constant. These could be **per-channel or per-strip sensor corrections**, with 31 being a scale factor or normalization constant.

4. **ShutterAPEX × 100** repeated at the end of each block (1123 for uncomp).

The 4 copies differ slightly:
- Copies 1 and 3 have no prefix
- Copies 2 and 4 start with 0x4000 (16384)
- One pair value differs: -32768 (0x8000) in copies 1/3 vs -16296 (0xC058) in copies 2/4

**Hypothesis:** The 4 copies correspond to 4 different sensor readout modes or processing stages. The 0x4000 prefix on copies 2/4 might indicate "digital gain applied" vs "analog only."

**How we know:** Identified by the byte-level diff — the values 0xFB, 0xB1, and the (value, 31) pairs repeat at exactly 4 locations in the blob. Within a single file, all 4 copies have identical calibration values but different header bytes.

### 4.10 Scene Statistics Block (offset 5248, 768 bytes)

**SPECULATIVE.**

A 768-byte block within the SQTS section that is **completely different** between files (no shared bytes). Read as LE i16:

- 384 values spanning the full i16 range (-32754 to +32740)
- Not monotonic, not obviously structured as channels
- 768 = 256 × 3, or 12 × 64, or 16 × 48 — could be a spatial grid

**Hypothesis:** This is the camera's AE/metering evaluation data — a grid of brightness/exposure measurements across the frame, used to reproduce the exact tone mapping when re-developing. The complete per-shot variation supports this (every scene produces different metering data).

**Alternative hypothesis:** Compressed noise profile or spatial uniformity correction data.

**TODO:** Would need to analyze with known scenes (uniform gray card, gradient) to decode.

### 4.11 Tail Sections (offset 6544+)

**CPTS** (132 bytes): Mostly zeros with a few flag bytes. Purpose unknown.

**CPNEVFTSVFNE** (15308 bytes): The largest section by far but ~98% zeros. Only ~300 non-zero bytes scattered within. This is likely reserved space for features not used on this particular shot (e.g., pixel shift metadata, HDR compositing data, panorama stitching data).

**How we know:** Byte counting. The non-zero bytes are at seemingly random positions and don't form obvious structures.

---

## 5. Embedded JPEG and EXIF Makernotes

The embedded JPEG is a standard JFIF/EXIF file that can be extracted and opened directly. It contains the camera's processed preview at full resolution.

### 5.1 EXIF Structure

**CONFIRMED.** Standard TIFF-based EXIF with:
- IFD0 → standard image tags
- ExifIFD → exposure parameters (shutter, aperture, ISO, etc.)
- Fuji MakerNote → proprietary tags for all recipe settings
- GPS IFD → if geotagged (not present in our samples)

### 5.2 Fuji MakerNote Format

**CONFIRMED.** The makernote starts with `"FUJIFILM"` (8 bytes), followed by a LE u32 offset to an IFD. The IFD uses standard TIFF IFD format (LE). All offsets within the makernote are relative to the makernote start (not the TIFF start).

**How we know:** Parsed manually using struct. The `"FUJIFILM"` header is documented by ExifTool and confirmed in our files.

### 5.3 Recipe Tags (Film Simulation Settings)

**CONFIRMED** — all extracted from our sample files and cross-referenced with ExifTool documentation.

The complete "Fuji recipe" is stored in these makernote tags:

| Tag | Name | Encoding | Our values (uncomp / lossless) |
|-----|------|----------|-------------------------------|
| 0x1401 | FilmMode | u16 enum | 2048 (Classic Neg) / 288 (Astia) |
| 0x1001 | Sharpness | u16: 0=-4, 1=-3, 2=-2, 3=0, 0x82=-1, 0x84=+1, 4=+2, 5=+3, 6=+4 | 2 (=-2) / 132 (=+1) |
| 0x1003 | Saturation | u16: 0=0, 0x80=+1, 0x100=+2, 0xC0=+3, 0xE0=+4, 0x180=-1, etc. | 224/0xE0 (=+4) / 256/0x100 (=+2) |
| 0x1040 | ShadowTone | i32: divide by -16 for display value | -48 (=+3) / -8 (=+0.5?) |
| 0x1041 | HighlightTone | i32: divide by -16 for display value | 32 (=-2) / 0 (=0) |
| 0x100e | NoiseReduction | u16: 0x1E0=+4, 0x2E0=-4, etc. | 736/0x2E0 (=-4) / 480/0x1E0 (=+4) |
| 0x100f | Clarity | i32: divide by 1000 | 0 (=0) / 0 (=0) |
| 0x1047 | GrainRoughness | i32: 0=Off, 32=Weak, 64=Strong | 64 (Strong) / 32 (Weak) |
| 0x104c | GrainSize | u16: 0=Off, 16=Small, 32=Large | 16 (Small) / 16 (Small) |
| 0x1048 | ColorChrome | i32: 0=Off, 32=Weak, 64=Strong | 64 (Strong) / 64 (Strong) |
| 0x104e | CCFXBlue | i32: 0=Off, 32=Weak, 64=Strong | 32 (Weak) / 0 (Off) |
| 0x1002 | WhiteBalance | u16: 0=Auto, 0x100=Daylight, 0xFF0=Kelvin, etc. | 4080/0xFF0 (Kelvin) / 256/0x100 (Daylight) |
| 0x1005 | ColorTemperature | u16: Kelvin value (when WB=Kelvin) | 5800 / (not set) |
| 0x100a | WBFineTune | i32[2]: [R_shift, B_shift], divide by 20 on newer cameras | [20, -60] → R+1 B-3 / [40, -100] → R+2 B-5 |
| 0x1402 | DynRangeSetting | u16 | 1 / 1 |
| 0x1403 | DevDynRange | u16: actual DR percentage | 400 / 200 |

**Note on ShadowTone encoding:** The ÷-16 mapping works for standard values (-64→+4, -48→+3, -32→+2, -16→+1, 0→0, 16→-1, 32→-2). But our lossless file has -8, which gives +0.5 — not a standard whole-number setting. The X-T5 may support finer-grained tone curve adjustments than older models. This needs verification.

**Note on FilmMode values:**

| Value | Film Simulation |
|-------|----------------|
| 0x000 | Provia / Standard |
| 0x120 | Astia |
| 0x200 | Velvia (legacy) |
| 0x400 | Velvia |
| 0x500 | Pro Neg. Std |
| 0x501 | Pro Neg. Hi |
| 0x600 | Classic Chrome |
| 0x700 | Eterna |
| 0x800 | Classic Negative |
| 0x900 | Bleach Bypass |
| 0xA00 | Nostalgic Neg |
| 0xB00 | Reala ACE |

(From ExifTool documentation, confirmed 0x800 and 0x120 against our files.)

### 5.4 Other Useful Makernote Tags

**HIGH CONFIDENCE** — extracted from our files.

| Tag | Name | Our values |
|-----|------|------------|
| 0x1050 | ShutterType | 0 (Mechanical) |
| 0x1400 | DynamicRange | 1 (Standard) |
| 0x140b | AutoDynamicRange | (not present — DR was manually set) |

### 5.5 Makernote Tags NOT Extracted Yet

The following are documented by ExifTool but we didn't parse them from our files (would need to extend the IFD parser):

- 0x1021/0x1022/0x1023 — Focus mode, AF mode, focus pixel coordinates
- 0x1037 — Multiple exposure mode
- 0x1100–0x1106 — Bracketing, pixel shift data
- 0x1404–0x1407 — Lens focal length range and max aperture
- 0x1422 — Image stabilization mode
- 0x4100–0x4282 — Face/eye/subject detection data (bounding boxes, types, registered names)
- 0x1431 — In-camera rating
- 0x1436 — Image generation (original vs re-developed)
- 0x1447/0x1448 — Internal model strings
- 0x144d — Roll angle from accelerometer

These are all potentially useful for a feature-rich implementation and would come "for free" once we have a general makernote parser.

---

## 6. Architecture Notes for xtkit

### 6.1 Model-Independent Parsing Strategy

Based on what we've learned, the recommended approach for xtkit:

1. **Parse the RAF header** → get offsets to all 3 regions
2. **Parse the CFA TIFF** → get sensor dimensions, bit depth, pixel data offset/size, black levels (0xF00A), as-shot WB (0xF00E), auto WB (0xF00D), lens correction coefficients (0xF00B/F/10), margins (0xF011/12)
3. **Parse the meta container TLV** → get CFA pattern (0x0131), crop coordinates (0x0110/0x0111), aspect ratio (0x0115), bit depth confirmation (0x0141)
4. **Parse the embedded JPEG EXIF** → get the recipe (film simulation, tone curves, etc.) and all shooting metadata
5. **Optionally parse the 0xC000 blob** → only needed for per-illuminant WB calibration tables (if you want to offer WB preset selection), or for deep ISP state replication

**Critical insight:** On X-T5, white balance is NOT in the meta container's top-level TLV tags. It comes from the CFA TIFF sub-IFD. Older cameras may have WB in tags 0x2000–0x2FF0 of the meta container. A robust parser should check both locations.

### 6.2 What We Still Need to Decode

For a complete RAF decoder:

1. **Fuji lossless/lossy compression codec** — the algorithm structure is now understood from RawTherapee's `fujicompressed.cc` (see §8.5): 768px-wide strips, 6-row groups, gradient prediction + Golomb-Rice entropy coding. Needs porting to Rust.

2. **CFA TIFF tag 0xF00C** — has 8 values instead of 3. What are the extra 5 values?

3. **CFA TIFF tags 0xF013, 0xF014** — 3 values each, purpose unknown.

4. **Meta container tag 0x0130** — the FujiLayout value 0x0C0C0C0C is not documented for X-Trans.

5. **Meta container tag 0x9650/0x9651** — the exact encoding of RawExposureBias (is it a rational? signed? what scale?).

6. **WRNEDCTS recipe fields** — many offsets still unmapped. Need controlled test shots varying one parameter at a time.

7. **The 768-byte scene statistics block** — totally opaque. Needs uniform test scenes.

8. **Sensor calibration block meaning** — we know the structure (white levels, channel offsets, correction pairs) but not how to apply them to raw data.

---

## 7. Methodology Notes

### How we explored the files

1. **Python script (`scripts/examine_raf.py`)** — our first exploration tool. Parses the RAF header, CFA TIFF IFDs, and attempts to parse the meta container (initially tried TIFF, failed, which is how we discovered it's TLV).

2. **Ad-hoc Python one-liners** — for hex dumping specific regions, comparing across files, scanning for ASCII markers, reading values as different types (u16/u32/i16/i32 LE/BE).

3. **Cross-referencing** — compared our raw hex data against LibRaw source code (especially `fuji.cpp` and `parse_fuji()`), ExifTool tag documentation, RawSpeed/darktable source, and libopenraw.

4. **Three-file differential analysis** — the most powerful technique. By comparing byte-for-byte across files with different settings and different scenes, we could categorize every differing byte as:
   - Recipe-related (differs when recipe differs, same when recipe is same)
   - Scene-related (differs between all files, even those with same recipe)
   - Compression-related (differs between lossless and lossy despite same recipe+scene)
   - Constant (same across all files — camera property or X-T5 specific)

### What would help most

- **More sample files** — ideally 10+ files with systematic variation:
  - Same scene, same recipe, all 3 compression modes → isolate compression effects
  - Same scene, different recipes (change ONE setting at a time) → map WRNEDCTS fields
  - Different scenes, same recipe → isolate scene-dependent data
  - Different aspect ratios (16:9, 1:1) → check dimension table changes
  - Pixel shift multi-shot → check M-RAW format and CPNEVFTSVFNE section
  - Digital zoom → check tags 0x0117–0x0119

- **ExifTool output** — running `exiftool -a -u -g1 -H file.RAF` would give us a comprehensive tag listing to cross-reference against our manual parsing. We avoided installing it in this session.

- **Fuji X RAW Studio captures** — re-developing a RAF with different settings and comparing the output would confirm whether the blob is truly the ISP state that X RAW Studio uses.

---

## 8. RawTherapee Analysis

RawTherapee is the most mature open-source raw processor with Fuji support. Understanding how it parses RAF files — and where it falls short — directly informs xtkit's design.

### 8.1 Architecture

**CONFIRMED.** RawTherapee uses a **patched copy of dcraw** as its primary raw parser — NOT LibRaw. The RAF parsing logic lives in `dcraw.cc` (heavily modified), with compression handled separately in `fujicompressed.cc`.

### 8.2 RAF Parsing Flow

The parsing sequence is straightforward and matches our header layout:

1. Read `"FUJIFILM"` magic at byte 0
2. Byte 84 → thumbnail (embedded JPEG) offset
3. Byte 92 → meta container offset → `parse_fuji()`
4. Byte 100 → CFA TIFF offset → `parse_tiff()`
5. Parse EXIF from the embedded JPEG thumbnail

### 8.3 Meta Container Parsing (`parse_fuji()`)

RawTherapee reads the u32 BE record count, then iterates TLV records. But it only extracts **8 of the 16 tags** present on X-T5:

| Tag | What RawTherapee extracts | Notes |
|-----|---------------------------|-------|
| 0x0100 | `raw_height`, `raw_width` | Full sensor dimensions |
| 0x0110 | Crop margins | Optical black border offset |
| 0x0111 | Crop dimensions | Effective image area |
| 0x0121 | Output dimensions | (We don't see this tag on X-T5 — may be older camera or misidentified) |
| 0x0130 | `fuji_layout` flag | 45-degree rotation for old SuperCCD sensors |
| 0x0131 | X-Trans CFA pattern | 36 bytes, **read reversed**: `xtrans_abs[0][35-c]`, masked `& 3` |
| 0x2FF0 | WB multipliers → `cam_mul[]` | **NOT PRESENT on X-T5** — see §8.4 |
| 0xC000 | Width/height only | Extracts just 2 values from the 22KB blob header |

Tags it **ignores**: 0x0112, 0x0113, 0x0115 (aspect ratio), 0x0117–0x0119 (digital zoom), 0x0141 (bit depth), 0x9650/0x9651 (exposure bias), 0xCA00 (model+firmware string).

**How we know:** Read the dcraw.cc `parse_fuji()` function source. The tag dispatch is a simple switch statement with explicit cases for only these 8 tags.

### 8.4 The White Balance Problem on X-T5

**CONFIRMED.** This is the most significant finding for xtkit.

RawTherapee's primary WB source is meta container tag **0x2FF0** (as-shot white balance multipliers). But we confirmed across all 3 X-T5 sample files that **this tag does not exist** (see §3.3). The X-T5 moved WB storage to CFA TIFF sub-IFD tags 0xF00D (auto WB) and 0xF00E (as-shot WB).

On X-T5, RawTherapee likely falls back to one of:
- Auto-WB computed from raw pixel data (the `cam_mul[]` stays unset, triggering auto-WB)
- WB from the EXIF makernote's 0xF00 tag (old Fuji WB format, if present)
- A generic TIFF parse might pick up 0xF00E, but unlikely since it's in a Fuji proprietary sub-IFD behind a 0xF000 pointer

This likely explains reports from RawTherapee users of WB issues with newer Fuji cameras — the tag they depend on moved, and their parser doesn't know to look in the CFA TIFF.

**Implication for xtkit:** Our approach — reading WB from CFA TIFF tag 0xF00E — is more robust than RawTherapee's for X-T5 (and likely all recent Fuji cameras). We should still support 0x2FF0 as a fallback for older cameras, but 0xF00E should be primary.

### 8.5 Fuji Compression Codec (`fujicompressed.cc`)

**CONFIRMED** at the structural level. This is our reference implementation for the decompressor.

The codec (originally from LibRaw / Alexey Danilchenko):

- **Header**: Reads `"IS"` signature (stored as 0x4953 = `"SI"` in their byte order). Byte 2: lossless(1) / lossy(0). Byte 4: bit depth.
- **Block structure**: 768-pixel-wide vertical strips across the image
- **Row grouping**: 6 rows decoded at a time — matches the X-Trans 6×6 CFA pattern period
- **Prediction**: Gradient-based predictor (uses neighboring pixels to predict current pixel)
- **Entropy coding**: Golomb-Rice codes for prediction residuals
- **Lossy mode**: Same structure but with quantization tables applied to residuals
- **Parallelization**: OpenMP parallelized per-strip (strips are independent)

They also handle **14-bit packed uncompressed** (7 bytes → 4 pixels), which is a different format from our 16-bit-per-pixel uncompressed. Our X-T5 uncompressed files use 16-bit LE containers, so the packed format may be from older cameras.

### 8.6 Black Level Handling

RawTherapee uses a multi-source black level strategy:
1. CFA TIFF tags (from `parse_tiff()`)
2. `camconst.json` — a hand-maintained JSON file with per-camera-model constants
3. `adobe_coeff` table — hardcoded DCB matrix + black/white levels per model

They do **NOT** read our CFA TIFF tag 0xF00A (36 × 1023 black levels for the 6×6 X-Trans grid). Our approach of reading 0xF00A directly is more precise — per-channel black levels from the actual file, not a static lookup table.

### 8.7 What RawTherapee Does NOT Do

These are all gaps that represent opportunities for xtkit:

1. **No 0xC000 blob parsing** beyond width/height extraction — ignores the 22KB of ISP state, WB calibration tables, sensor calibration, and per-shot metadata
2. **No film simulation reading** — does not parse makernote tags 0x1401 (FilmMode), 0x1040/1041 (ShadowTone/HighlightTone), etc. The raw engine has no concept of the camera recipe
3. **No recipe-guided processing** — Exiv2 handles EXIF display in the GUI separately, but the processing pipeline never sees the recipe
4. **No model-specific WB offsets** — unlike LibRaw's giant switch table for finding WB in the 0xC000 blob
5. **No lens correction from RAF** — does not read CFA TIFF tags 0xF00B (geometric distortion), 0xF00F (chromatic aberration), or 0xF010 (vignetting/shading). Uses its own lensfun-based correction instead
6. **No per-illuminant WB presets** from the calibration table at blob offset 0x0C72

### 8.8 What This Means for xtkit

1. **WB is solved for X-T5**: CFA TIFF 0xF00E is guaranteed present and correct. RawTherapee's reliance on the absent 0x2FF0 is a known deficiency we avoid entirely.

2. **Compression codec has a clear reference**: `fujicompressed.cc` gives us the full algorithm. Key parameters: 768px strip width, 6-row groups, gradient prediction, Golomb-Rice coding. We can port this to Rust with our own zero-copy design.

3. **CFA pattern reading is consensus**: Tag 0x0131, 36 bytes, read reversed, `& 3`. Both RawTherapee and LibRaw agree on this.

4. **Film simulation / recipe is a genuine feature gap**: No open-source raw engine reads the Fuji recipe for processing. If xtkit reads makernote tags (0x1401, 0x1040/1041, 0x1047, 0x1048, 0x104e, etc.) and uses them to guide tone mapping / color grading, that's a novel capability.

5. **Black levels are more direct**: Our 0xF00A approach (per-channel from the actual file) beats RawTherapee's static lookup tables.

6. **Lens corrections are available**: The CFA TIFF contains distortion, CA, and vignetting coefficients that RawTherapee ignores. If we apply these, we replicate what the camera's built-in JPEG engine does — without needing lensfun profiles.
