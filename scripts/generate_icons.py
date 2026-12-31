#!/usr/bin/env python3
"""Generate Farhop app and tray icons as valid PNG, ICO, and ICNS files.

The renderer is deterministic and uses only the Python standard library.
"""

from __future__ import annotations

import math
import struct
import zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
ICON_DIR = ROOT / "src-tauri" / "icons"

NAVY = (15, 23, 42, 255)
TEAL = (45, 212, 191, 255)
TEAL_SOFT = (94, 234, 212, 255)
WHITE = (248, 250, 252, 255)
BLACK = (0, 0, 0, 255)
TRANSPARENT = (0, 0, 0, 0)

HOP_CURVE = [
    (
        (1.0 - t) * (1.0 - t) * 0.30 + 2.0 * (1.0 - t) * t * 0.50 + t * t * 0.66,
        (1.0 - t) * (1.0 - t) * 0.62 + 2.0 * (1.0 - t) * t * 0.22 + t * t * 0.40,
    )
    for t in (i / 24.0 for i in range(25))
]


def png_chunk(tag: bytes, data: bytes) -> bytes:
    return (
        struct.pack(">I", len(data))
        + tag
        + data
        + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)
    )


def clamp(value: float, low: float, high: float) -> float:
    return low if value < low else high if value > high else value


def over(
    dst: tuple[int, int, int, int], src: tuple[int, int, int, int]
) -> tuple[int, int, int, int]:
    src_a = src[3] / 255.0
    dst_a = dst[3] / 255.0
    out_a = src_a + dst_a * (1.0 - src_a)
    if out_a <= 0.0:
        return TRANSPARENT
    rgb = []
    for i in range(3):
        value = (src[i] * src_a + dst[i] * dst_a * (1.0 - src_a)) / out_a
        rgb.append(int(round(value)))
    return (rgb[0], rgb[1], rgb[2], int(round(out_a * 255.0)))


def with_alpha(color: tuple[int, int, int, int], alpha: float) -> tuple[int, int, int, int]:
    return (color[0], color[1], color[2], int(round(clamp(alpha, 0.0, 1.0) * color[3])))


def sd_circle(px: float, py: float, cx: float, cy: float, radius: float) -> float:
    return math.hypot(px - cx, py - cy) - radius


def sd_rounded_box(
    px: float, py: float, cx: float, cy: float, half_w: float, half_h: float, radius: float
) -> float:
    dx = abs(px - cx) - (half_w - radius)
    dy = abs(py - cy) - (half_h - radius)
    ox = max(dx, 0.0)
    oy = max(dy, 0.0)
    return math.hypot(ox, oy) + min(max(dx, dy), 0.0) - radius


def sd_segment(px: float, py: float, ax: float, ay: float, bx: float, by: float) -> float:
    abx = bx - ax
    aby = by - ay
    apx = px - ax
    apy = py - ay
    denom = abx * abx + aby * aby
    t = 0.0 if denom == 0.0 else clamp((apx * abx + apy * aby) / denom, 0.0, 1.0)
    return math.hypot(apx - abx * t, apy - aby * t)


def sd_triangle(
    px: float,
    py: float,
    ax: float,
    ay: float,
    bx: float,
    by: float,
    cx: float,
    cy: float,
) -> float:
    def edge(x1: float, y1: float, x2: float, y2: float) -> tuple[float, float]:
        ex = x2 - x1
        ey = y2 - y1
        wx = px - x1
        wy = py - y1
        denom = ex * ex + ey * ey
        t = 0.0 if denom == 0.0 else clamp((wx * ex + wy * ey) / denom, 0.0, 1.0)
        dx = wx - ex * t
        dy = wy - ey * t
        return dx * dx + dy * dy, ex * wy - ey * wx

    d1, s1 = edge(ax, ay, bx, by)
    d2, s2 = edge(bx, by, cx, cy)
    d3, s3 = edge(cx, cy, ax, ay)
    dist = math.sqrt(min(d1, d2, d3))
    inside = (s1 >= 0.0 and s2 >= 0.0 and s3 >= 0.0) or (
        s1 <= 0.0 and s2 <= 0.0 and s3 <= 0.0
    )
    return -dist if inside else dist


def sd_polyline(px: float, py: float, points: list[tuple[float, float]]) -> float:
    dist = 1e9
    for index in range(len(points) - 1):
        ax, ay = points[index]
        bx, by = points[index + 1]
        dist = min(dist, sd_segment(px, py, ax, ay, bx, by))
    return dist


def coverage(distance: float) -> float:
    return clamp(0.5 - distance, 0.0, 1.0)


def sample_app(px: float, py: float, size: float) -> tuple[int, int, int, int]:
    u = px / size
    v = py / size
    pixel = 1.0 / size

    field = sd_rounded_box(u, v, 0.50, 0.50, 0.46, 0.46, 0.18) / pixel
    color = with_alpha(NAVY, coverage(field))

    inner = sd_rounded_box(u, v, 0.50, 0.50, 0.40, 0.40, 0.15) / pixel
    highlight = with_alpha((30, 41, 59, 255), coverage(inner) * 0.55)
    color = over(color, highlight)

    hop = (sd_polyline(u, v, HOP_CURVE) - 0.046) / pixel
    color = over(color, with_alpha(TEAL, coverage(hop)))

    left_node = sd_circle(u, v, 0.30, 0.62, 0.078) / pixel
    right_node = sd_circle(u, v, 0.66, 0.40, 0.078) / pixel
    color = over(color, with_alpha(TEAL, coverage(left_node)))
    color = over(color, with_alpha(TEAL, coverage(right_node)))

    left_core = sd_circle(u, v, 0.30, 0.62, 0.034) / pixel
    right_core = sd_circle(u, v, 0.66, 0.40, 0.034) / pixel
    color = over(color, with_alpha(NAVY, coverage(left_core)))
    color = over(color, with_alpha(NAVY, coverage(right_core)))

    arrow = sd_triangle(u, v, 0.70, 0.30, 0.86, 0.28, 0.74, 0.46) / pixel
    color = over(color, with_alpha(TEAL_SOFT, coverage(arrow)))
    return color


def sample_tray(
    px: float, py: float, size: float, fill: tuple[int, int, int, int]
) -> tuple[int, int, int, int]:
    u = px / size
    v = py / size
    pixel = 1.0 / size
    color = TRANSPARENT

    hop = (sd_polyline(u, v, HOP_CURVE) - 0.070) / pixel
    color = over(color, with_alpha(fill, coverage(hop)))

    left_node = sd_circle(u, v, 0.28, 0.64, 0.11) / pixel
    right_node = sd_circle(u, v, 0.64, 0.40, 0.11) / pixel
    color = over(color, with_alpha(fill, coverage(left_node)))
    color = over(color, with_alpha(fill, coverage(right_node)))

    arrow = sd_triangle(u, v, 0.68, 0.28, 0.90, 0.24, 0.74, 0.48) / pixel
    color = over(color, with_alpha(fill, coverage(arrow)))
    return color


def rasterize(size: int, sampler) -> list[tuple[int, int, int, int]]:
    pixels: list[tuple[int, int, int, int]] = []
    dim = float(size)
    for y in range(size):
        py = y + 0.5
        for x in range(size):
            pixels.append(sampler(x + 0.5, py, dim))
    return pixels


def encode_png(size: int, pixels: list[tuple[int, int, int, int]]) -> bytes:
    raw = bytearray()
    index = 0
    for _y in range(size):
        raw.append(0)
        for _x in range(size):
            raw.extend(pixels[index])
            index += 1
    ihdr = struct.pack(">IIBBBBB", size, size, 8, 6, 0, 0, 0)
    return (
        b"\x89PNG\r\n\x1a\n"
        + png_chunk(b"IHDR", ihdr)
        + png_chunk(b"IDAT", zlib.compress(bytes(raw), 9))
        + png_chunk(b"IEND", b"")
    )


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


def app_png(size: int) -> bytes:
    return encode_png(size, rasterize(size, sample_app))


def tray_png(size: int, fill: tuple[int, int, int, int]) -> bytes:
    def sampler(px: float, py: float, dim: float) -> tuple[int, int, int, int]:
        return sample_tray(px, py, dim, fill)

    return encode_png(size, rasterize(size, sampler))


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
        pngs[size] = app_png(size)
        (ICON_DIR / name).write_bytes(pngs[size])

    ico_pngs = []
    for size in (16, 32, 48, 64, 128, 256):
        if size not in pngs:
            pngs[size] = app_png(size)
        ico_pngs.append((size, pngs[size]))
    write_ico(ICON_DIR / "icon.ico", ico_pngs)

    if 1024 not in pngs:
        pngs[1024] = app_png(1024)

    write_icns(
        ICON_DIR / "icon.icns",
        [
            (b"icp4", pngs[16]),
            (b"icp5", pngs[32]),
            (b"ic11", pngs[32]),
            (b"ic12", pngs[64]),
            (b"ic07", pngs[128]),
            (b"ic08", pngs[256]),
            (b"ic09", pngs[512]),
            (b"ic10", pngs[1024]),
        ],
    )

    (ICON_DIR / "tray.png").write_bytes(tray_png(32, BLACK))
    (ICON_DIR / "tray@2x.png").write_bytes(tray_png(64, BLACK))
    (ICON_DIR / "tray-windows.png").write_bytes(tray_png(32, WHITE))
    (ICON_DIR / "tray-windows@2x.png").write_bytes(tray_png(64, WHITE))


if __name__ == "__main__":
    main()
