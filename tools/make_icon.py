"""Draws Mogambo's application icon: a cube in three tones on a rounded
square, written as a 1024-pixel PNG with nothing but the standard library.

Usage: python3 tools/make_icon.py [OUTPUT.png]
(default crates/mogambo-app/icon/mogambo.png)

Each shape is drawn from its signed distance, so edges are smooth without
supersampling. The macOS build turns the PNG into the app's icon set.
"""

import math
import struct
import sys
import zlib
from pathlib import Path

SIZE = 1024


def rounded_square(x, y, half, radius):
    """Signed distance from (x, y) to a square of half-width `half` about
    the origin with corners rounded to `radius`."""
    qx, qy = abs(x) - half + radius, abs(y) - half + radius
    outside = math.hypot(max(qx, 0.0), max(qy, 0.0))
    return outside + min(max(qx, qy), 0.0) - radius


def convex(x, y, points):
    """Signed distance, exact near the edges, to a convex polygon whose
    points run clockwise on screen (y down)."""
    d = -math.inf
    n = len(points)
    for i in range(n):
        (ax, ay), (bx, by) = points[i], points[(i + 1) % n]
        ex, ey = bx - ax, by - ay
        length = math.hypot(ex, ey)
        # Outward normal of a clockwise polygon on a y-down screen.
        nx, ny = ey / length, -ex / length
        d = max(d, (x - ax) * nx + (y - ay) * ny)
    return d


def coverage(distance):
    return min(max(0.5 - distance, 0.0), 1.0)


def mix(under, over, alpha):
    return tuple(u + (o - u) * alpha for u, o in zip(under, over))


def hex_colour(text):
    return tuple(int(text[i : i + 2], 16) / 255.0 for i in (1, 3, 5))


def draw():
    s = SIZE
    half = s * 0.44
    radius = s * 0.20
    top_colour, bottom_colour = hex_colour("#22324a"), hex_colour("#0e1622")
    # The cube, seen from above a corner: its outline is a regular hexagon.
    cx, cy, a = s * 0.5, s * 0.53, s * 0.27
    c30 = math.cos(math.pi / 6)
    top = (cx, cy - a)
    upper_right = (cx + a * c30, cy - a / 2)
    lower_right = (cx + a * c30, cy + a / 2)
    bottom = (cx, cy + a)
    lower_left = (cx - a * c30, cy + a / 2)
    upper_left = (cx - a * c30, cy - a / 2)
    centre = (cx, cy)
    faces = [
        ([top, upper_right, centre, upper_left], hex_colour("#8fe3d6")),
        ([upper_left, centre, bottom, lower_left], hex_colour("#33a596")),
        ([centre, upper_right, lower_right, bottom], hex_colour("#1d6c63")),
    ]
    boxes = [
        (
            min(p[0] for p in pts) - 2,
            max(p[0] for p in pts) + 2,
            min(p[1] for p in pts) - 2,
            max(p[1] for p in pts) + 2,
        )
        for pts, _ in faces
    ]
    rows = []
    for j in range(s):
        y = j + 0.5
        row = bytearray()
        shade = mix(top_colour, bottom_colour, j / (s - 1))
        for i in range(s):
            x = i + 0.5
            alpha = coverage(rounded_square(x - s / 2, y - s / 2, half, radius))
            colour = shade
            for (pts, face), (x0, x1, y0, y1) in zip(faces, boxes):
                if x0 <= x <= x1 and y0 <= y <= y1:
                    c = coverage(convex(x, y, pts))
                    if c > 0.0:
                        colour = mix(colour, face, c)
            row += bytes(
                [round(255 * colour[0]), round(255 * colour[1]), round(255 * colour[2]), round(255 * alpha)]
            )
        rows.append(bytes(row))
    return rows


def png(rows):
    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body) & 0xFFFFFFFF)

    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
    raw = b"".join(b"\x00" + r for r in rows)
    return (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )


def main():
    out = Path(sys.argv[1] if len(sys.argv) > 1 else "crates/mogambo-app/icon/mogambo.png")
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_bytes(png(draw()))
    print(out)


if __name__ == "__main__":
    main()
