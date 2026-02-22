"""Examine RAF file structure — ad hoc exploration script."""

import struct
import sys
from pathlib import Path

TIFF_TYPES = {
    1: ("BYTE", 1),
    2: ("ASCII", 1),
    3: ("SHORT", 2),
    4: ("LONG", 4),
    5: ("RATIONAL", 8),
    7: ("UNDEFINED", 1),
    9: ("SLONG", 4),
    10: ("SRATIONAL", 8),
    13: ("IFD", 4),
}


def read_u16(data, offset, le=True):
    fmt = "<H" if le else ">H"
    return struct.unpack_from(fmt, data, offset)[0]


def read_u32(data, offset, le=True):
    fmt = "<I" if le else ">I"
    return struct.unpack_from(fmt, data, offset)[0]


def read_i32(data, offset, le=True):
    fmt = "<i" if le else ">i"
    return struct.unpack_from(fmt, data, offset)[0]


def parse_raf_header(data):
    magic = data[0:16]
    version = data[16:20]
    camera_id = data[20:28]
    model = data[28:60].split(b"\x00")[0]
    dir_version = data[60:64]

    jpeg_off = read_u32(data, 0x54, le=False)
    jpeg_len = read_u32(data, 0x58, le=False)
    meta_off = read_u32(data, 0x5C, le=False)
    meta_len = read_u32(data, 0x60, le=False)
    cfa_off = read_u32(data, 0x64, le=False)
    cfa_len = read_u32(data, 0x68, le=False)

    # check bytes after cfa_length
    extra = data[0x6C:0x78]

    print(f"  Magic:        {magic}")
    print(f"  Version:      {version}")
    print(f"  Camera ID:    {camera_id}")
    print(f"  Model:        {model}")
    print(f"  Dir Version:  {dir_version}")
    print(
        f"  JPEG:         offset={jpeg_off} (0x{jpeg_off:08X}), len={jpeg_len} ({jpeg_len / 1024 / 1024:.1f} MB)"
    )
    print(
        f"  Meta:         offset={meta_off} (0x{meta_off:08X}), len={meta_len} ({meta_len / 1024:.1f} KB)"
    )
    print(
        f"  CFA:          offset={cfa_off} (0x{cfa_off:08X}), len={cfa_len} ({cfa_len / 1024 / 1024:.1f} MB)"
    )
    print(f"  Extra @0x6C:  {extra.hex(' ')}")
    print(f"  Compression flag @0x6F: {data[0x6F]}")
    print()

    return {
        "jpeg_off": jpeg_off,
        "jpeg_len": jpeg_len,
        "meta_off": meta_off,
        "meta_len": meta_len,
        "cfa_off": cfa_off,
        "cfa_len": cfa_len,
    }


def parse_tiff_ifd(data, base, ifd_offset, depth=0):
    """Parse a TIFF IFD at `base + ifd_offset`. data is the full file."""
    indent = "  " * (depth + 1)
    abs_off = base + ifd_offset
    count = read_u16(data, abs_off)
    print(f"{indent}IFD at offset {ifd_offset} (abs 0x{abs_off:08X}): {count} entries")

    entries = []
    for i in range(count):
        entry_off = abs_off + 2 + i * 12
        tag = read_u16(data, entry_off)
        typ = read_u16(data, entry_off + 2)
        cnt = read_u32(data, entry_off + 4)
        val_raw = data[entry_off + 8 : entry_off + 12]

        type_name, type_size = TIFF_TYPES.get(typ, ("UNKNOWN", 1))
        total_bytes = cnt * type_size

        # If data fits in 4 bytes, value is inline; otherwise it's an offset
        if total_bytes <= 4:
            if typ == 4:  # LONG
                val = read_u32(data, entry_off + 8)
                val_str = f"{val} (0x{val:08X})"
            elif typ == 3:  # SHORT
                val = read_u16(data, entry_off + 8)
                val_str = f"{val}"
            elif typ == 9:  # SLONG
                val = read_i32(data, entry_off + 8)
                val_str = f"{val}"
            elif typ == 13:  # IFD
                val = read_u32(data, entry_off + 8)
                val_str = f"→ sub-IFD at offset {val}"
            else:
                val = val_raw.hex()
                val_str = f"0x{val}"
        else:
            offset = read_u32(data, entry_off + 8)
            val_str = f"[{cnt} values at offset {offset} (abs 0x{base + offset:08X})]"

            # Read and display the actual values
            val_abs = base + offset
            values = []
            if typ == 4:  # LONG
                for j in range(min(cnt, 40)):
                    values.append(read_u32(data, val_abs + j * 4))
            elif typ == 9:  # SLONG
                for j in range(min(cnt, 40)):
                    values.append(read_i32(data, val_abs + j * 4))
            elif typ == 10:  # SRATIONAL
                for j in range(min(cnt, 40)):
                    num = read_i32(data, val_abs + j * 8)
                    den = read_i32(data, val_abs + j * 8 + 4)
                    if den != 0:
                        values.append(f"{num}/{den}={num / den:.4f}")
                    else:
                        values.append(f"{num}/0")
            elif typ == 5:  # RATIONAL
                for j in range(min(cnt, 40)):
                    num = read_u32(data, val_abs + j * 8)
                    den = read_u32(data, val_abs + j * 8 + 4)
                    if den != 0:
                        values.append(f"{num}/{den}={num / den:.4f}")
                    else:
                        values.append(f"{num}/0")

            if values:
                val_str += f"\n{indent}    → {values}"

        print(f"{indent}  Tag 0x{tag:04X} ({type_name:10s} ×{cnt:3d}) = {val_str}")

        entry = {"tag": tag, "type": typ, "count": cnt}

        # Recurse into sub-IFDs
        if typ == 13 and total_bytes <= 4:
            sub_offset = read_u32(data, entry_off + 8)
            parse_tiff_ifd(data, base, sub_offset, depth + 1)

        entries.append(entry)

    # Next IFD pointer
    next_ifd_off = abs_off + 2 + count * 12
    next_ifd = read_u32(data, next_ifd_off)
    if next_ifd != 0:
        print(f"{indent}  → Next IFD at offset {next_ifd}")
        parse_tiff_ifd(data, base, next_ifd, depth)

    return entries


def examine_compression_header(data, cfa_off, cfa_len):
    """Look at the pixel data area (after 2048-byte TIFF header)."""
    pixel_start = cfa_off + 2048
    header = data[pixel_start : pixel_start + 256]

    if header[0:2] == b"IS":
        print(f"  Compression header: 'IS' signature found")
        print(
            f"    Byte 2 (type):     0x{header[2]:02X} ({'lossless' if header[2] == 1 else 'lossy' if header[2] == 0 else 'unknown'})"
        )
        print(f"    Byte 3:            0x{header[3]:02X} ({header[3]})")
        print(f"    Byte 4:            0x{header[4]:02X} ({header[4]})")

        # Try various interpretations of remaining bytes
        print(f"\n    Raw bytes 0-31:")
        for i in range(0, 32, 4):
            b = header[i : i + 4]
            u32_be = struct.unpack_from(">I", b)[0]
            u32_le = struct.unpack_from("<I", b)[0]
            u16s_be = struct.unpack_from(">HH", b)
            print(
                f"      [{i:3d}] {b.hex(' '):12s}  BE_u32={u32_be:10d}  LE_u32={u32_le:10d}  BE_u16=({u16s_be[0]:6d}, {u16s_be[1]:6d})"
            )

        # After initial header, look for strip table
        # Try to find pattern — read as BE u32s
        print(f"\n    Possible strip table (BE u32, starting at byte 12):")
        strip_values = []
        for i in range(50):
            off = 12 + i * 4
            if off + 4 > len(header):
                break
            val = struct.unpack_from(">I", header, off)[0]
            strip_values.append(val)
            if val == 0 and i > 0:
                print(f"      [{i:2d}] offset {off:3d}: {val} ← END")
                break
            print(f"      [{i:2d}] offset {off:3d}: {val:12d} (0x{val:08X})")

        non_zero = [v for v in strip_values if v != 0]
        if non_zero:
            print(f"\n    Strip count (non-zero): {len(non_zero)}")
            print(f"    Sum: {sum(non_zero):,} bytes")
            print(f"    CFA pixel data size: {cfa_len - 2048:,} bytes")
            print(
                f"    Min: {min(non_zero):,}  Max: {max(non_zero):,}  Avg: {sum(non_zero) // len(non_zero):,}"
            )
    else:
        # Uncompressed — find first non-zero data
        print(f"  No compression header (uncompressed)")
        # Scan for first non-zero byte
        for i in range(0, min(cfa_len, 1_000_000), 2):
            val = read_u16(data, pixel_start + i, le=True)
            if val != 0:
                print(
                    f"    First non-zero at pixel offset {i} (byte {i}): value={val} (0x{val:04X})"
                )
                print(f"    That's row {i // (7872 * 2)}, col {(i % (7872 * 2)) // 2}")
                # Dump a few values around it
                print(f"    Context (16-bit LE values):")
                start = max(0, i - 20)
                for j in range(start, min(start + 40, cfa_len), 2):
                    v = read_u16(data, pixel_start + j, le=True)
                    marker = " ← first non-zero" if j == i else ""
                    print(f"      offset {j:8d}: {v:5d} (0x{v:04X}){marker}")
                break

        # Also try big-endian
        print(f"\n    Trying big-endian u16:")
        for i in range(0, min(cfa_len, 1_000_000), 2):
            val = read_u16(data, pixel_start + i, le=False)
            if val != 0:
                print(
                    f"    First non-zero BE at pixel offset {i}: value={val} (0x{val:04X})"
                )
                print(f"    Context (16-bit BE values):")
                start = max(0, i - 20)
                for j in range(start, min(start + 40, cfa_len), 2):
                    v = read_u16(data, pixel_start + j, le=False)
                    marker = " ← first" if j == i else ""
                    print(f"      offset {j:8d}: {v:5d} (0x{v:04X}){marker}")
                break

        # Check expected uncompressed size
        expected = 7872 * 5196 * 2
        actual = cfa_len - 2048
        print(f"\n    Expected uncompressed: {expected:,} bytes ({7872}×{5196}×2)")
        print(f"    Actual pixel data:     {actual:,} bytes")
        print(f"    Difference:            {actual - expected:,} bytes")
        if actual == expected:
            print(f"    ✓ EXACT MATCH — confirmed uncompressed 16-bit per pixel")
        elif actual % 7872 == 0:
            rows = actual // 7872
            print(f"    Rows if 1 byte/pixel:  {rows}")
            bpp = actual / (7872 * 5196)
            print(f"    Bytes per pixel:       {bpp:.4f}")


def examine_meta_container(data, meta_off, meta_len):
    """Parse the meta container TIFF structure."""
    print(f"  Meta container at 0x{meta_off:08X}, {meta_len} bytes")
    magic = data[meta_off : meta_off + 4]
    print(f"    First 4 bytes: {magic.hex(' ')} = {magic}")

    if magic[:2] == b"II":
        print(f"    TIFF little-endian")
        ifd_off = read_u32(data, meta_off + 4, le=True)
        print(f"    First IFD at offset {ifd_off}")
        parse_tiff_ifd(data, meta_off, ifd_off, depth=1)
    elif magic[:2] == b"MM":
        print(f"    TIFF big-endian")
        ifd_off = read_u32(data, meta_off + 4, le=False)
        print(f"    First IFD at offset {ifd_off}")
        # Would need BE parsing — skip for now
    else:
        print(f"    Not TIFF — unknown format")


def examine_file(path):
    print(f"\n{'=' * 70}")
    print(f"FILE: {path.name} ({path.stat().st_size / 1024 / 1024:.1f} MB)")
    print(f"{'=' * 70}\n")

    data = path.read_bytes()

    print("[RAF Header]")
    info = parse_raf_header(data)

    print("[CFA TIFF Structure]")
    cfa_base = info["cfa_off"]
    cfa_magic = data[cfa_base : cfa_base + 4]
    print(f"  CFA block starts with: {cfa_magic.hex(' ')} = {cfa_magic}")
    if cfa_magic[:2] == b"II":
        ifd_off = read_u32(data, cfa_base + 4, le=True)
        parse_tiff_ifd(data, cfa_base, ifd_off, depth=1)

    print(f"\n[Pixel Data]")
    examine_compression_header(data, info["cfa_off"], info["cfa_len"])

    print(f"\n[Meta Container]")
    examine_meta_container(data, info["meta_off"], info["meta_len"])


if __name__ == "__main__":
    resource_dir = Path("tmp_resources")
    files = sorted(resource_dir.glob("*.RAF"))
    if not files:
        print("No RAF files found in tmp_resources/")
        sys.exit(1)

    for f in files:
        examine_file(f)
