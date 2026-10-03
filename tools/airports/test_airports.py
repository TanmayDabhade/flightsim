"""python3 -m pytest tools/airports  (or: python3 tools/airports/test_airports.py)"""

import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
import airports as A  # noqa: E402


def tri_area(xy, tris):
    s = 0.0
    for k in range(0, len(tris), 3):
        (x0, y0), (x1, y1), (x2, y2) = (xy[i] for i in tris[k:k + 3])
        s += ((x1 - x0) * (y2 - y0) - (x2 - x0) * (y1 - y0)) / 2
    return s


class Geometry(unittest.TestCase):
    def test_triangulates_a_concave_ring(self):
        # an L shape, counter-clockwise
        xy = [(0, 0), (40, 0), (40, 10), (10, 10), (10, 30), (0, 30)]
        tris = A.triangulate(xy)
        self.assertEqual(len(tris), 3 * (len(xy) - 2))
        self.assertAlmostEqual(tri_area(xy, tris), A.area2(xy) / 2)

    def test_polygon_makes_rings_counter_clockwise(self):
        loc = A.Local(37.6, -122.3)
        cw = [{"lon": -122.3, "lat": 37.6}, {"lon": -122.3, "lat": 37.601}, {"lon": -122.299, "lat": 37.601},
              {"lon": -122.299, "lat": 37.6}, {"lon": -122.3, "lat": 37.6}]
        pts, tris = A.polygon(cw, loc)
        self.assertEqual(len(pts), 4)  # closing point dropped
        xy = [loc.xy(*p) for p in pts]
        self.assertGreater(A.area2(xy), 0)
        self.assertAlmostEqual(tri_area(xy, tris), A.area2(xy) / 2, places=3)

    def test_lengths(self):
        self.assertEqual(A.length_m("20"), 20.0)
        self.assertEqual(A.length_m("20 m"), 20.0)
        self.assertAlmostEqual(A.length_m("100 ft"), 30.48)
        self.assertIsNone(A.length_m("tall"))


if __name__ == "__main__":
    unittest.main()
