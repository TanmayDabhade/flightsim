"""python3 -m pytest tools/tilegen  (also writes the fixture the Rust tests read)"""
import pathlib

import numpy as np

import tilekey as tk

FIXTURES = pathlib.Path(__file__).parent / "fixtures"


def test_roots_and_bounds():
    assert tk.bounds(0, 0, 0) == (-180.0, -90.0, 0.0, 90.0)
    assert tk.bounds(0, 1, 0) == (0.0, -90.0, 180.0, 90.0)
    w, s, e, n = tk.bounds(15, *[0, 0])
    assert (w, n) == (-180.0, 90.0) and abs((e - w) - 180 / 2**15) < 1e-12


def test_intersecting_covers_point():
    b = (-122.4, 37.6, -122.39, 37.61)
    tiles = list(tk.tiles_intersecting(b, 15))
    assert tiles and all(tk.intersects(tk.bounds(*t), b) for t in tiles)


def test_existence_rule_matches_rust():
    m = tk.Manifest(5, 13, [{"name": "bay", "bounds": [-123.2, 37.0, -121.6, 38.3], "min_level": 6, "max_level": 15}])
    sfo = next(tk.tiles_intersecting((-122.38, 37.62, -122.38, 37.62), 15))
    assert m.exists(*sfo) and not m.has_children(*sfo)
    far = next(tk.tiles_intersecting((10.0, 10.0, 10.0, 10.0), 6))
    assert not m.exists(*far)
    for c in tk.children(*tk.parent(*sfo)):
        assert m.exists(*c)
    assert set(m.area_tiles(7)) == {t for t in m.area_tiles(7) if m.exists(*t)}


def test_dem_round_trip_and_fixture():
    h = np.zeros((5, 5))
    h[0, 0] = -10.0
    h[4, 4] = 1234.5
    w = np.zeros((4, 4), np.uint8)
    w[0, 0] = 255
    b = tk.encode_dem(h, w)
    h2, w2 = tk.decode_dem(b)
    assert np.allclose(h, h2) and (w == w2).all()
    FIXTURES.mkdir(exist_ok=True)
    (FIXTURES / "fixture.bin").write_bytes(b)


def test_grid_sampling_and_pyramid():
    import tilegen as tg

    # 4x4 grid, 1 degree pixels from (0, 4): value = column index
    g = tg.Grid(np.tile(np.arange(4, dtype=np.float32), (4, 1)), 0.0, 4.0, 1.0, 1.0)
    assert np.isclose(g.sample(np.array(3.5), np.array(0.5)), 0.0)
    assert np.isclose(g.sample(np.array(2.0), np.array(2.0)), 1.5)
    assert np.isnan(g.sample(np.array(2.0), np.array(9.0)))
    p = tg.Pyramid(g)
    assert len(p.levels) >= 2 and np.isclose(p.levels[1].data[0, 0], 0.5)
    assert np.isclose(p.sample(np.array(2.0), np.array(2.0), 2.0), 1.5)
