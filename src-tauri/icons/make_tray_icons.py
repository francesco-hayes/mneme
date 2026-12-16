"""Draws the menu bar icons (36x36 RGBA PNG, shown at 18pt) with no third-party modules.

Both are macOS template images: black with an alpha channel, so the system
tints them for light and dark menu bars. They differ in shape, not color:

  tray-idle.png       the meander line from the app icon
  tray-recording.png  the same line with the middle dip filled solid

Run from this folder: python3 make_tray_icons.py
"""
import os, struct, zlib

SIZE = 36
SS = 4  # supersamples per axis
HERE = os.path.dirname(os.path.abspath(__file__))

C = SIZE / 2
LINE = 2.0
# (width, height from the centre line) of each run of the meander, left to
# right, in whole pixels so the 2px line sits on the pixel grid. Negative is
# up. It mirrors around the centre like the app icon's line.
RUNS = [(3, 0), (4, -4), (4, 6), (4, -10), (4, 10), (4, -10), (4, 6), (4, -4), (3, 0)]


def meander_points(runs, cx, cy):
    x = cx - sum(w for w, _ in runs) / 2
    pts = [(x, cy + runs[0][1])]
    for i, (w, level) in enumerate(runs):
        if i and level != runs[i - 1][1]:
            pts.append((x, cy + level))
        x += w
        pts.append((x, cy + level))
    return pts


def stroke_rects(pts, half):
    rects = []
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        rects.append((min(x0, x1) - half, min(y0, y1) - half, max(x0, x1) + half, max(y0, y1) + half))
    return rects


LINE_RECTS = stroke_rects(meander_points(RUNS, C, C), LINE / 2)
# The middle dip: between the two tall steps, from their tops down to the floor.
_mid = len(RUNS) // 2
_half = RUNS[_mid][0] / 2
DIP = (C - _half, C + RUNS[_mid - 1][1] - LINE / 2, C + _half, C + RUNS[_mid][1])


def in_rects(x, y, rects):
    return any(x0 <= x <= x1 and y0 <= y <= y1 for x0, y0, x1, y1 in rects)


def idle(x, y):
    return in_rects(x, y, LINE_RECTS)


def recording(x, y):
    return in_rects(x, y, LINE_RECTS) or in_rects(x, y, [DIP])


def chunk(kind, data):
    return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data) & 0xFFFFFFFF)


def write(name, inside):
    rows = []
    for py in range(SIZE):
        row = bytearray([0])
        for px in range(SIZE):
            hits = sum(
                inside(px + (sx + 0.5) / SS, py + (sy + 0.5) / SS)
                for sy in range(SS)
                for sx in range(SS)
            )
            row += bytes([0, 0, 0, round(255 * hits / (SS * SS))])
        rows.append(bytes(row))
    png = b"\x89PNG\r\n\x1a\n"
    png += chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0))
    png += chunk(b"IDAT", zlib.compress(b"".join(rows), 9))
    png += chunk(b"IEND", b"")
    with open(os.path.join(HERE, name), "wb") as f:
        f.write(png)


write("tray-idle.png", idle)
write("tray-recording.png", recording)
