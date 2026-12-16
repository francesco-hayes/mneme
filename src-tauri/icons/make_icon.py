"""Draws the Mneme app icon (1024x1024 RGBA PNG) with no third-party modules.

A terracotta rounded square in the macOS icon grid (824px body inside a
1024px canvas) with one black meander line: a Greek key drawn as a square
wave. The steps mirror around the centre and both ends come back to the
centre line, so the two tall steps around the wide middle dip outline a Μ.
Two thin bands above and below frame it, as on painted pottery.
Anti-aliased by 3x3 supersampling.

Run from this folder: python3 make_icon.py app-icon.png
Then make the bundle sizes from the repo root: pnpm tauri icon src-tauri/icons/app-icon.png
"""
import struct, sys, zlib

SIZE = 1024
SS = 3
BODY = 824
MARGIN = (SIZE - BODY) / 2
RADIUS = 185.0
TOP = (188, 90, 48)      # terracotta
BOTTOM = (164, 72, 36)   # darker terracotta
INK = (30, 26, 23)       # black glaze

C = SIZE / 2
STEP = 64.0              # width of one step of the meander
LINE = 32.0              # line thickness
# Height of each step from the centre line, left to right (negative is up).
# Mirror-symmetric; the two middle steps make the wide dip.
LEVELS = [0, -64, 96, -176, 176, 176, -176, 96, -64, 0]
BAND_Y = 285.0           # distance of the bands from the centre
BAND_HALF_W = 270.0
BAND_LINE = 16.0


def meander_points(levels, step, cx, cy):
    """Corner points of the square wave, from the left tail to the right tail."""
    x = cx - step * len(levels) / 2
    pts = [(x, cy + levels[0])]
    for i, level in enumerate(levels):
        if i and level != levels[i - 1]:
            pts.append((x, cy + level))
        x += step
        pts.append((x, cy + level))
    return pts


def stroke_rects(pts, half):
    """Axis-aligned segments as rectangles, padded by half the line on every
    side, which gives square caps and mitred right-angle joins."""
    rects = []
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        rects.append((min(x0, x1) - half, min(y0, y1) - half, max(x0, x1) + half, max(y0, y1) + half))
    return rects


def in_round_rect(x, y, x0, y0, x1, y1, r):
    if x < x0 or x > x1 or y < y0 or y > y1:
        return False
    cx = min(max(x, x0 + r), x1 - r)
    cy = min(max(y, y0 + r), y1 - r)
    dx, dy = x - cx, y - cy
    return dx * dx + dy * dy <= r * r


INK_RECTS = stroke_rects(meander_points(LEVELS, STEP, C, C), LINE / 2)
for sign in (-1, 1):
    y = C + sign * BAND_Y
    INK_RECTS.append((C - BAND_HALF_W, y - BAND_LINE / 2, C + BAND_HALF_W, y + BAND_LINE / 2))


def in_ink(x, y):
    return any(x0 <= x <= x1 and y0 <= y <= y1 for x0, y0, x1, y1 in INK_RECTS)


rows = []
for py in range(SIZE):
    row = bytearray([0])
    t = min(max((py - MARGIN) / BODY, 0.0), 1.0)
    bg = [TOP[c] + (BOTTOM[c] - TOP[c]) * t for c in range(3)]
    for px in range(SIZE):
        body = 0
        ink = 0
        for sy in range(SS):
            y = py + (sy + 0.5) / SS
            for sx in range(SS):
                x = px + (sx + 0.5) / SS
                if in_round_rect(x, y, MARGIN, MARGIN, SIZE - MARGIN, SIZE - MARGIN, RADIUS):
                    body += 1
                    if in_ink(x, y):
                        ink += 1
        n = SS * SS
        if body == 0:
            row += b"\x00\x00\x00\x00"
            continue
        f = ink / body
        rgb = [round(bg[c] * (1 - f) + INK[c] * f) for c in range(3)]
        row += bytes(rgb + [round(255 * body / n)])
    rows.append(bytes(row))


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


png = b"\x89PNG\r\n\x1a\n"
png += chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
png += chunk(b"IEND", b"")
open(sys.argv[1], "wb").write(png)
