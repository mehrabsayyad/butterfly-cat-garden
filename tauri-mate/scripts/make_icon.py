#!/usr/bin/env python3
"""Generate src-tauri/icons/icon.ico (PNG-compressed icon, Vista+) with stdlib only."""
import struct, zlib, binascii
from pathlib import Path

S = 256
px = bytearray(S * S * 4)  # transparent RGBA

def set_px(x, y, r, g, b):
    if 0 <= x < S and 0 <= y < S:
        o = (y * S + x) * 4
        px[o], px[o + 1], px[o + 2], px[o + 3] = r, g, b, 255

def ellipse(x, y, cx, cy, rx, ry):
    dx = (x - cx) / rx
    dy = (y - cy) / ry
    return dx * dx + dy * dy

WINGS = [(86, 104, 72, 58), (94, 168, 60, 46), (170, 104, 72, 58), (162, 168, 60, 46)]
SPOTS = [(262 - 176, 96), (70, 150), (186, 96), (176, 168), (80, 168)]

for y in range(S):
    for x in range(S):
        best = None
        for (cx, cy, rx, ry) in WINGS:
            v = ellipse(x, y, cx, cy, rx, ry)
            if v < 1.0 and (best is None or v < best):
                best = v
        if best is not None:
            # orange gradient: lighter near centre, deeper at the edge
            t = best ** 0.5
            r = int(252 - 40 * t)
            g = int(178 - 58 * t)
            b = int(88 - 34 * t)
            set_px(x, y, r, g, b)
        # cream spots on the wings
        for (sx, sy) in SPOTS:
            if (x - sx) ** 2 + (y - sy) ** 2 <= 9 * 9:
                set_px(x, y, 255, 244, 214)

# body + head
for y in range(S):
    for x in range(S):
        if ellipse(x, y, 128, 134, 11, 62) < 1.0:
            set_px(x, y, 45, 35, 50)
        if (x - 128) ** 2 + (y - 66) ** 2 <= 15 * 15:
            set_px(x, y, 45, 35, 50)

# antennae (quadratic curves sampled as dots)
def antenna(sign):
    for i in range(61):
        t = i / 60.0
        x = (1 - t) ** 2 * 128 + 2 * (1 - t) * t * (128 + sign * 26) + t * t * (128 + sign * 48)
        y = (1 - t) ** 2 * 58 + 2 * (1 - t) * t * (58 - 26) + t * t * (58 - 34)
        for d in (-1, 0, 1):
            set_px(round(x) + d, round(y), 45, 35, 50)
antenna(-1)
antenna(1)

# --- PNG encode ---
def chunk(typ, data):
    c = struct.pack(">I", len(data)) + typ + data
    c += struct.pack(">I", binascii.crc32(typ + data) & 0xFFFFFFFF)
    return c

raw = bytearray()
for y in range(S):
    raw.append(0)
    raw += px[y * S * 4:(y + 1) * S * 4]
png = b"\x89PNG\r\n\x1a\n"
png += chunk(b"IHDR", struct.pack(">IIBBBBB", S, S, 8, 6, 0, 0, 0))
png += chunk(b"IDAT", zlib.compress(bytes(raw), 9))
png += chunk(b"IEND", b"")

ico = struct.pack("<HHH", 0, 1, 1)
ico += struct.pack("<BBBBHHII", 0, 0, 0, 0, 1, 32, len(png), 22)
ico += png

out = Path(__file__).resolve().parent.parent / "src-tauri" / "icons" / "icon.ico"
out.parent.mkdir(parents=True, exist_ok=True)
out.write_bytes(ico)
print(f"wrote {out} ({len(ico)} bytes)")
