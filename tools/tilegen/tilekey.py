"""Tile scheme and file format shared with game/src/tiles (keep the two in step).

Geographic quadtree: level z has 2^(z+1) columns over longitude -180..180 and 2^z rows over latitude 90..-90;
row 0 is the north edge. A tile exists if z <= global_max_level, or its parent overlaps an area whose level
range covers z (so the four children of a tile always exist together).
"""
import struct

import numpy as np

HEIGHT_SCALE = 0.25
HEIGHT_OFFSET = -1000.0
GRID = 65      # height samples per side, on the corners/edges
WATER = 128    # water mask pixels per side, pixel-is-area
IMG = 512      # imagery pixels per side


def size_deg(z):
    return 180.0 / (1 << z)


def bounds(z, x, y):
    """(west, south, east, north) in degrees."""
    s = size_deg(z)
    w = -180.0 + x * s
    n = 90.0 - y * s
    return (w, n - s, w + s, n)


def children(z, x, y):
    return [(z + 1, 2 * x, 2 * y), (z + 1, 2 * x + 1, 2 * y), (z + 1, 2 * x, 2 * y + 1), (z + 1, 2 * x + 1, 2 * y + 1)]


def parent(z, x, y):
    return (z - 1, x // 2, y // 2) if z > 0 else None


def intersects(a, b):
    return a[0] < b[2] and a[2] > b[0] and a[1] < b[3] and a[3] > b[1]


def tiles_intersecting(b, z):
    """All level-z tiles whose rectangle overlaps bounds b."""
    s = size_deg(z)
    cols, rows = 1 << (z + 1), 1 << z
    x0 = max(0, int((b[0] + 180.0) // s))
    x1 = min(cols - 1, int((b[2] + 180.0) // s))
    y0 = max(0, int((90.0 - b[3]) // s))
    y1 = min(rows - 1, int((90.0 - b[1]) // s))
    for y in range(y0, y1 + 1):
        for x in range(x0, x1 + 1):
            if intersects(bounds(z, x, y), b):
                yield (z, x, y)


class Manifest:
    def __init__(self, global_max_level=5, height_max_level=13, areas=()):
        self.global_max_level = global_max_level
        self.height_max_level = height_max_level
        self.areas = list(areas)  # dicts: name, bounds [w, s, e, n], min_level, max_level

    def to_json(self):
        return {
            "format": 1,
            "height_max_level": self.height_max_level,
            "global_max_level": self.global_max_level,
            "areas": self.areas,
        }

    def exists(self, z, x, y):
        if z <= self.global_max_level:
            return True
        p = parent(z, x, y)
        pb = bounds(*p)
        return any(a["min_level"] <= z <= a["max_level"] and intersects(pb, a["bounds"]) for a in self.areas)

    def has_children(self, z, x, y):
        return self.exists(*children(z, x, y)[0])

    def area_tiles(self, z):
        """Tiles at level z (> global max) that exist because of an area."""
        out = set()
        for a in self.areas:
            if a["min_level"] <= z <= a["max_level"]:
                for p in tiles_intersecting(a["bounds"], z - 1):
                    out.update(children(*p))
        return sorted(out, key=lambda k: (k[2], k[1]))


def encode_dem(heights, water):
    """heights: GRID x GRID metres (row 0 north), water: WATER x WATER uint8. Returns CTD1 bytes."""
    h = np.asarray(heights, dtype=np.float64)
    w = np.asarray(water, dtype=np.uint8)
    n, m = h.shape[0], w.shape[0]
    assert h.shape == (n, n) and w.shape == (m, m)
    v = np.clip(np.round((h - HEIGHT_OFFSET) / HEIGHT_SCALE), 0, 65535).astype("<u2")
    return b"CTD1" + struct.pack("<HH", n, m) + v.tobytes() + w.tobytes()


def decode_dem(b):
    assert b[:4] == b"CTD1"
    n, m = struct.unpack("<HH", b[4:8])
    h = np.frombuffer(b[8:8 + 2 * n * n], dtype="<u2").astype(np.float64).reshape(n, n) * HEIGHT_SCALE + HEIGHT_OFFSET
    w = np.frombuffer(b[8 + 2 * n * n:], dtype=np.uint8).reshape(m, m)
    return h, w
