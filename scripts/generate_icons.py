#!/usr/bin/env python3
"""Generate placeholder Farhop app icons as valid PNG, ICO, and ICNS files."""

from __future__ import annotations

import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ICON_DIR = ROOT / "src-tauri" / "icons"


def png_chunk(tag: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def rgba_at(x: int, y: int, size: int) -> tuple[int, int, int, int]:
    # Simple rounded square mark: deep navy field with a teal hop bar.
    margin = max(1, size // 16)
    radius = max(2, size // 6)
    inside = margin <= x < size - margin and margin <= y < size - margin
    if not inside:
        return (0, 0, 0, 0)

    cx = min(x - margin, size - margin - 1 - x)
    cy = min(y - margin, size - margin - 1 - y)
    if cx < radius and cy < radius:
        dx = radius - cx
        dy = radius - cy
        if dx * dx + dy * dy > radius * radius:
            return (0, 0, 0, 0)

    bar_top = int(size * 0.42)
    bar_bottom = int(size * 0.58)
    bar_left = int(size * 0.28)
    bar_right = int(size * 0.72)
    if bar_left <= x < bar_right and bar_top <= y < bar_bottom:
        return (45, 212, 191, 255)
    return (15, 23, 42, 255)


def write_png(path: Path, size: int) -> bytes:
    raw = bytearray()
    for y in range(size):
        raw.append(0)
        for x in range(size):
            raw.extend(rgba_at(x, y, size))
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    png = (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", ihdr)
        + png_chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + png_chunk(b"IEND", b"")
    )
    path.write_bytes(png)
    return png


def write_ico(path: Path, images: list[tuple[int, bytes]]) -> None:
    count = len(images)
    offset = 6 + 16 * count
    entries = bytearray()
    payload = bytearray()
    for size, png in images:
        width = 0 if size >= 256 else size
        height = 0 if size >= 256 else size
        entries.extend(
            struct.pack(
                "<BBBBHHII",
                width,
                height,
                0,
                0,
                1,
                32,
                len(png),
                offset,
            )
        )
        payload.extend(png)
        offset += len(png)
    header = struct.pack("<HHH", 0, 1, count)
    path.write_bytes(header + entries + payload)


def write_icns(path: Path, chunks: list[tuple[bytes, bytes]]) -> None:
    body = bytearray()
    for ostype, data in chunks:
        body.extend(ostype)
        body.extend(struct.pack(">I", 8 + len(data)))
        body.extend(data)
    path.write_bytes(b"icns" + struct.pack(">I", 8 + len(body)) + body)


def main() -> None:
    ICON_DIR.mkdir(parents=True, exist_ok=True)
    png_sizes = {
        "32x32.png": 32,
        "128x128.png": 128,
        "128x128@2x.png": 256,
        "icon.png": 512,
    }
    pngs: dict[int, bytes] = {}
    for name, size in png_sizes.items():
        pngs[size] = write_png(ICON_DIR / name, size)

    ico_pngs = []
    for size in (16, 32, 48, 64, 128, 256):
        if size not in pngs:
            tmp = ICON_DIR / f"_tmp_{size}.png"
            pngs[size] = write_png(tmp, size)
            tmp.unlink()
        ico_pngs.append((size, pngs[size]))
    write_ico(ICON_DIR / "icon.ico", ico_pngs)

    write_icns(
        ICON_DIR / "icon.icns",
        [
            (b"ic11", pngs[32]),
            (b"ic12", pngs[64]),
            (b"ic07", pngs[128]),
            (b"ic08", pngs[256]),
            (b"ic09", pngs[512]),
        ],
    )


if __name__ == "__main__":
    main()
