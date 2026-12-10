#!/usr/bin/env python3
"""Build Circuit's terrain tiles (see tilekey.py for the scheme and format).

    python3 -m pip install -r tools/tilegen/requirements.txt
    python3 tools/tilegen/tilegen.py download        # ~1 GB of source data into tools/tilegen/cache
    python3 tools/tilegen/tilegen.py global          # whole Earth, levels 0-5 (minutes)
    python3 tools/tilegen/tilegen.py bay             # SF Bay Area: NAIP imagery + 30 m elevation (hours)
    python3 tools/tilegen/tilegen.py bay --quick     # same, stopping at level 13: a fast first look

Everything lands in tiles/ at the repo root (override with --out). Runs are resumable: finished tiles are
skipped unless --force.

Sources (all free): NOAA ETOPO 2022 60" (global elevation), NASA Blue Marble NG July 2004 (global imagery),
Copernicus DEM GLO-30 + its water-body mask (Bay elevation / water), USDA NAIP via Microsoft Planetary
Computer (Bay imagery). See SOURCES.md.
"""
import argparse
import json
import math
import multiprocessing as mp
import os
import pathlib
import subprocess
import sys
import time

import numpy as np

import tilekey as tk

HERE = pathlib.Path(__file__).resolve().parent
REPO = HERE.parent.parent
CACHE = HERE / "cache"

ETOPO_URL = "https://www.ngdc.noaa.gov/thredds/fileServer/global/ETOPO2022/60s/60s_surface_elev_netcdf/ETOPO_2022_v1_60s_N90W180_surface.nc"
# NASA moved Visible Earth to science.nasa.gov; the old eoimages host is unreachable from some networks
BLUE_MARBLE_URLS = [
    "https://assets.science.nasa.gov/content/dam/science/esd/eo/images/bmng/bmng-base/july/world.200407.3x21600x10800.jpg",
    "https://eoimages.gsfc.nasa.gov/images/imagerecords/74000/74092/world.200407.3x21600x10800.jpg",
]
COP_URL = "https://copernicus-dem-30m.s3.amazonaws.com/{n}/{n}.tif"
COP_WBM_URL = "https://copernicus-dem-30m.s3.amazonaws.com/{n}/AUXFILES/{m}_WBM.tif"
STAC_URL = "https://planetarycomputer.microsoft.com/api/stac/v1"

GLOBAL_MAX = 5
HEIGHT_MAX = 13
# The Bay Area at ~2.4 m/px, and a core around SFO and San Francisco at ~1.2 m/px.
BAY = {"name": "bay", "bounds": [-123.2, 36.95, -121.55, 38.35], "min_level": 6, "max_level": 14}
CORE = {"name": "sf-core", "bounds": [-122.65, 37.45, -122.1, 37.85], "min_level": 15, "max_level": 15}


# ---------------------------------------------------------------------------------------------------------
# small helpers


def log(*a):
    print(time.strftime("%H:%M:%S"), *a, flush=True)


def fetch(url, dest):
    """Download with curl (python.org builds on macOS often lack CA certificates), resumable. `url` may be a list
    of mirrors, tried in order."""
    dest = pathlib.Path(dest)
    if dest.exists() and dest.stat().st_size > 0:
        return dest
    dest.parent.mkdir(parents=True, exist_ok=True)
    part = dest.with_suffix(dest.suffix + ".part")
    urls = [url] if isinstance(url, str) else list(url)
    for i, u in enumerate(urls):
        log("download", u)
        try:
            subprocess.run(["curl", "-fL", "--retry", "3", "--connect-timeout", "30", "-C", "-", "-o", str(part), u], check=True)
            break
        except subprocess.CalledProcessError:
            part.unlink(missing_ok=True)  # a partial file from one mirror must not be resumed from another
            if i == len(urls) - 1:
                raise
            log("failed; trying the next mirror")
    part.rename(dest)
    return dest


def tile_file(out, kind, z, x, y, ext):
    return out / kind / str(z) / str(x) / f"{y}.{ext}"


def corner_grid(b, n):
    """Latitudes / longitudes of an n x n grid on a tile's corners and edges (row 0 north)."""
    w, s, e, nn = b
    lats = np.linspace(nn, s, n)
    lons = np.linspace(w, e, n)
    return np.meshgrid(lats, lons, indexing="ij")


def centre_grid(b, n):
    """Pixel centres of an n x n pixel-is-area grid over a tile (row 0 north)."""
    w, s, e, nn = b
    d = (e - w) / n
    lats = nn - (np.arange(n) + 0.5) * d
    lons = w + (np.arange(n) + 0.5) * d
    return np.meshgrid(lats, lons, indexing="ij")


class Grid:
    """A north-up lat/lon raster with pixel-centre bilinear sampling. NaN marks no data."""

    def __init__(self, data, west, north, dx, dy):
        self.data = np.asarray(data, dtype=np.float32)
        self.west, self.north, self.dx, self.dy = west, north, dx, dy

    @property
    def bounds(self):
        h, w = self.data.shape
        return (self.west, self.north - h * self.dy, self.west + w * self.dx, self.north)

    def sample(self, lat, lon, nearest=False):
        h, w = self.data.shape
        c = (lon - self.west) / self.dx - 0.5
        r = (self.north - lat) / self.dy - 0.5
        inside = (c >= -0.5) & (c <= w - 0.5) & (r >= -0.5) & (r <= h - 0.5)
        c = np.clip(c, 0, w - 1)
        r = np.clip(r, 0, h - 1)
        if nearest:
            out = self.data[np.rint(r).astype(int), np.rint(c).astype(int)]
        else:
            c0 = np.minimum(np.floor(c).astype(int), w - 2)
            r0 = np.minimum(np.floor(r).astype(int), h - 2)
            fc, fr = c - c0, r - r0
            d = self.data
            top = d[r0, c0] * (1 - fc) + d[r0, c0 + 1] * fc
            bot = d[r0 + 1, c0] * (1 - fc) + d[r0 + 1, c0 + 1] * fc
            out = top * (1 - fr) + bot * fr
        return np.where(inside, out, np.nan)

    def halved(self):
        h, w = self.data.shape
        d = self.data[: h // 2 * 2, : w // 2 * 2]
        with np.errstate(invalid="ignore"), __import__("warnings").catch_warnings():
            __import__("warnings").simplefilter("ignore", RuntimeWarning)
            d = np.nanmean(d.reshape(h // 2, 2, w // 2, 2), axis=(1, 3))
        return Grid(d, self.west, self.north, self.dx * 2, self.dy * 2)


class Pyramid:
    """Box-filtered levels of a Grid, so coarse tiles sample an average rather than aliasing points."""

    def __init__(self, grid, levels=8):
        self.levels = [grid]
        for _ in range(levels):
            g = self.levels[-1]
            if min(g.data.shape) < 4:
                break
            self.levels.append(g.halved())

    def sample(self, lat, lon, spacing_deg, nearest=False):
        g = self.levels[0]
        for cand in self.levels:
            if cand.dx <= spacing_deg * 0.75:
                g = cand
        return g.sample(lat, lon, nearest)


# ---------------------------------------------------------------------------------------------------------
# sources


def etopo_grid():
    """ETOPO 2022 surface elevation at 2 arc-minutes (every other 60" sample), as a Grid."""
    import h5py

    p = fetch(ETOPO_URL, CACHE / "ETOPO_2022_v1_60s_N90W180_surface.nc")
    with h5py.File(p, "r") as f:
        lat = f["lat"][::2]
        lon = f["lon"][::2]
        z = f["z"][::2, ::2].astype(np.float32)
    if lat[0] < lat[-1]:  # south-up in the file: flip to north-up
        lat = lat[::-1]
        z = z[::-1]
    dx = float(lon[1] - lon[0])
    dy = float(lat[0] - lat[1])
    return Grid(z, float(lon[0]) - dx / 2, float(lat[0]) + dy / 2, dx, dy)


def blue_marble():
    from PIL import Image

    Image.MAX_IMAGE_PIXELS = None
    p = fetch(BLUE_MARBLE_URLS, CACHE / "world.200407.3x21600x10800.jpg")
    return Image.open(p).convert("RGB")


def bm_tile(bm, b, size=tk.IMG):
    """A tile's imagery cut from Blue Marble (pixel-is-area, plate carree)."""
    from PIL import Image

    W, H = bm.size
    w, s, e, n = b
    box = ((w + 180) / 360 * W, (90 - n) / 180 * H, (e + 180) / 360 * W, (90 - s) / 180 * H)
    return bm.resize((size, size), Image.LANCZOS, box=box)


def cop_names(b):
    """Copernicus GLO-30 1-degree tile names covering bounds b."""
    out = []
    for lat in range(math.floor(b[1]), math.ceil(b[3])):
        for lon in range(math.floor(b[0]), math.ceil(b[2])):
            ns = f"N{lat:02d}" if lat >= 0 else f"S{-lat:02d}"
            ew = f"E{lon:03d}" if lon >= 0 else f"W{-lon:03d}"
            out.append(f"Copernicus_DSM_COG_10_{ns}_00_{ew}_00")
    return out


def cop_paths(b):
    dem, wbm = [], []
    for m in cop_names(b):
        n = m + "_DEM"
        try:
            dem.append(fetch(COP_URL.format(n=n), CACHE / "cop" / f"{n}.tif"))
            wbm.append(fetch(COP_WBM_URL.format(n=n, m=m), CACHE / "cop" / f"{m}_WBM.tif"))
        except subprocess.CalledProcessError:
            log("no Copernicus tile", m, "(open ocean?)")
    return dem, wbm


def merged_grid(paths, b, nearest=False):
    import rasterio
    from rasterio.enums import Resampling
    from rasterio.merge import merge

    srcs = [rasterio.open(p) for p in paths]
    try:
        arr, tr = merge(srcs, bounds=b, nodata=np.nan if not nearest else 0, dtype="float32",
                        resampling=Resampling.nearest if nearest else Resampling.bilinear)
    finally:
        for s in srcs:
            s.close()
    return Grid(arr[0], tr.c, tr.f, tr.a, -tr.e)


# ---------------------------------------------------------------------------------------------------------
# heights and water


class Heights:
    def __init__(self, etopo, region=None, water=None):
        self.etopo = Pyramid(etopo, 4)
        self.region = Pyramid(region) if region is not None else None
        self.water = Pyramid(water) if water is not None else None  # fraction 0..1 from the WBM

    def tile(self, z, x, y):
        b = tk.bounds(z, x, y)
        spacing = tk.size_deg(z) / (tk.GRID - 1)
        lat, lon = corner_grid(b, tk.GRID)
        h = self.etopo.sample(lat, lon, spacing)
        glob_water = h < 0
        if self.region is not None and z > GLOBAL_MAX:
            r = self.region.sample(lat, lon, spacing)
            h = np.where(np.isnan(r), h, r)
        h = np.nan_to_num(h, nan=0.0)

        wl, wn = centre_grid(b, tk.WATER)
        wpx = tk.size_deg(z) / tk.WATER
        ocean_px = self.etopo.sample(wl, wn, wpx) < 0
        water = np.where(ocean_px, 1.0, 0.0)
        vert_water = glob_water
        if self.water is not None and z > GLOBAL_MAX:
            f = self.water.sample(wl, wn, wpx)
            water = np.where(np.isnan(f), water, f)
            fv = self.water.sample(lat, lon, spacing)
            vert_water = np.where(np.isnan(fv), glob_water, fv > 0.5)
        h = np.where(vert_water, np.maximum(h, 0.0), h)  # flat sea surface
        return h, np.clip(np.round(water * 255), 0, 255).astype(np.uint8)


def replace_atomically(p, write):
    """Write a tile under a temporary name, then swap it in whole: the game may be reading tiles while they are
    built, and must never see half a file."""
    p = pathlib.Path(p)
    p.parent.mkdir(parents=True, exist_ok=True)
    tmp = p.with_name(p.name + f".{os.getpid()}.tmp")
    try:
        write(tmp)
        os.replace(tmp, p)
    finally:
        tmp.unlink(missing_ok=True)


def write_dem(out, heights, z, x, y, force):
    p = tile_file(out, "dem", z, x, y, "bin")
    if p.exists() and not force:
        return
    h, w = heights.tile(z, x, y)
    data = tk.encode_dem(h, w)
    replace_atomically(p, lambda t: t.write_bytes(data))


def save_jpg(img, p):
    replace_atomically(p, lambda t: img.save(t, format="JPEG", quality=86))


# ---------------------------------------------------------------------------------------------------------
# NAIP imagery (worker processes)

_W = {}


def _naip_init(items, fill):
    import rasterio

    _W["items"] = items  # [(bbox, href)], newest first
    _W["fill"] = fill    # (Grid-like array, bounds) from Blue Marble for gaps
    _W["open"] = {}
    _W["env"] = rasterio.Env(
        GDAL_DISABLE_READDIR_ON_OPEN="EMPTY_DIR",
        GDAL_HTTP_MULTIRANGE="YES",
        GDAL_HTTP_MERGE_CONSECUTIVE_RANGES="YES",
        GDAL_HTTP_MAX_RETRY="4",
        GDAL_HTTP_RETRY_DELAY="2",
        VSI_CACHE="TRUE",
        GDAL_CACHEMAX=256,  # rasterio passes this to GDALSetCacheMax64, which needs an int
    )
    _W["env"].__enter__()


def _dataset(href, fresh=False):
    import planetary_computer
    import rasterio

    cache = _W["open"]
    if fresh and href in cache:
        cache.pop(href).close()
    if href not in cache:
        if len(cache) > 24:
            k = next(iter(cache))
            cache.pop(k).close()
        cache[href] = rasterio.open(planetary_computer.sign(href))
    return cache[href]


def _read_into(href, b, dst, dst_tr):
    import rasterio
    from rasterio.enums import Resampling
    from rasterio.warp import reproject, transform_bounds
    from rasterio.windows import Window, from_bounds

    src = _dataset(href)
    left, bottom, right, top = transform_bounds("EPSG:4326", src.crs, *b, densify_pts=21)
    win = from_bounds(left, bottom, right, top, src.transform)
    try:
        win = win.intersection(Window(0, 0, src.width, src.height))
    except rasterio.errors.WindowError:
        return
    if win.width < 1 or win.height < 1:
        return
    target_m = (b[3] - b[1]) * 111_132.0 / tk.IMG
    scale = max(1.0, target_m / src.res[0] / 1.5)
    ow, oh = max(1, int(math.ceil(win.width / scale))), max(1, int(math.ceil(win.height / scale)))
    data = src.read((1, 2, 3), window=win, out_shape=(3, oh, ow), resampling=Resampling.average)
    tr = src.window_transform(win) * rasterio.Affine.scale(win.width / ow, win.height / oh)
    tmp = np.zeros_like(dst)
    reproject(data, tmp, src_transform=tr, src_crs=src.crs, dst_transform=dst_tr, dst_crs="EPSG:4326",
              resampling=Resampling.bilinear, src_nodata=0, dst_nodata=0)
    empty = (dst == 0).all(axis=0)
    dst[:, empty] = tmp[:, empty]


def naip_tile(job):
    from PIL import Image
    from rasterio.transform import from_bounds as tr_from_bounds

    (z, x, y), path = job
    path = pathlib.Path(path)
    b = tk.bounds(z, x, y)
    dst = np.zeros((3, tk.IMG, tk.IMG), np.uint8)
    dst_tr = tr_from_bounds(*b, tk.IMG, tk.IMG)
    for bb, href in _W["items"]:
        if not tk.intersects(bb, b):
            continue
        for attempt in range(2):
            try:
                _read_into(href, b, dst, dst_tr)
                break
            except Exception as e:  # expired token or flaky network: reopen once
                if attempt:
                    return f"{z}/{x}/{y}: {e}"
                _dataset(href, fresh=True)
        if not (dst == 0).all(axis=0).any():
            break
    img = np.transpose(dst, (1, 2, 0))
    empty = (img == 0).all(axis=2)
    if empty.any():
        fill_img, fill_b = _W["fill"]
        fw, fs, fe, fn = fill_b
        fh, fwid = fill_img.shape[:2]
        lat, lon = centre_grid(b, tk.IMG)
        c = np.clip(((lon - fw) / (fe - fw) * fwid).astype(int), 0, fwid - 1)
        r = np.clip(((fn - lat) / (fn - fs) * fh).astype(int), 0, fh - 1)
        img[empty] = fill_img[r[empty], c[empty]]
    save_jpg(Image.fromarray(img), path)
    return None


def naip_items(b):
    import planetary_computer
    import pystac_client

    cat = pystac_client.Client.open(STAC_URL, modifier=planetary_computer.sign_inplace)
    items = list(cat.search(collections=["naip"], bbox=b).items())
    items.sort(key=lambda it: str(it.properties.get("naip:year", "")), reverse=True)
    years = sorted({str(it.properties.get("naip:year")) for it in items}, reverse=True)
    log(f"NAIP: {len(items)} images, years {', '.join(years)}")
    # unsigned hrefs; workers sign on open so long runs survive token expiry
    return [(tuple(it.bbox), planetary_computer.sign(it.assets["image"].href).split("?")[0]) for it in items]


# ---------------------------------------------------------------------------------------------------------
# commands


def write_manifest(out, areas):
    m = tk.Manifest(GLOBAL_MAX, HEIGHT_MAX, areas)
    out.mkdir(parents=True, exist_ok=True)
    (out / "manifest.json").write_text(json.dumps(m.to_json(), indent=2))
    return m


def read_areas(out):
    p = out / "manifest.json"
    return json.loads(p.read_text()).get("areas", []) if p.exists() else []


def cmd_download(args):
    etopo_grid()
    blue_marble()
    cop_paths(BAY["bounds"])
    log("sources ready in", CACHE)


def cmd_global(args):
    out = args.out
    write_manifest(out, read_areas(out))
    heights = Heights(etopo_grid())
    bm = blue_marble()
    n = 0
    for z in range(GLOBAL_MAX + 1):
        for y in range(1 << z):
            for x in range(1 << (z + 1)):
                write_dem(out, heights, z, x, y, args.force)
                p = tile_file(out, "img", z, x, y, "jpg")
                if args.force or not p.exists():
                    save_jpg(bm_tile(bm, tk.bounds(z, x, y)), p)
                n += 1
        log(f"level {z} done ({n} tiles)")


def cmd_bay(args):
    from PIL import Image

    out = args.out
    bay = dict(BAY)
    areas = [bay] if args.quick else [bay, dict(CORE)]
    if args.quick:
        bay["max_level"] = HEIGHT_MAX
    others = [a for a in read_areas(out) if a["name"] not in {a2["name"] for a2 in areas}]
    m = write_manifest(out, others + areas)
    top = max(a["max_level"] for a in areas)

    # heights and water, levels 6..13
    dem_paths, wbm_paths = cop_paths(bay["bounds"])
    region = merged_grid(dem_paths, bay["bounds"]) if dem_paths else None
    water = None
    if wbm_paths:
        w = merged_grid(wbm_paths, bay["bounds"], nearest=True)
        water = Grid((w.data > 0).astype(np.float32), w.west, w.north, w.dx, w.dy)
    heights = Heights(etopo_grid(), region, water)
    for z in range(GLOBAL_MAX + 1, HEIGHT_MAX + 1):
        tiles = m.area_tiles(z)
        for t in tiles:
            write_dem(out, heights, *t, args.force)
        log(f"heights level {z}: {len(tiles)} tiles")

    # imagery: NAIP at each area's deepest level, then downsampled parents up to level 6
    bm = blue_marble()
    fb = bay["bounds"]
    pad = 3.0
    fill_b = (fb[0] - pad, fb[1] - pad, fb[2] + pad, fb[3] + pad)
    fill = np.asarray(bm_tile(bm, fill_b, size=2048))
    items = naip_items(bay["bounds"])
    leaves, plain = [], 0
    for z in range(GLOBAL_MAX + 1, top + 1):
        for t in m.area_tiles(z):
            if m.has_children(*t):
                continue
            p = tile_file(out, "img", *t, "jpg")
            if not args.force and p.exists():
                continue
            b = tk.bounds(*t)
            if z >= 12 and any(tk.intersects(bb, b) for bb, _ in items):
                leaves.append((t, str(p)))
            else:  # outside the NAIP footprint (or too coarse to be worth reading it): Blue Marble
                save_jpg(bm_tile(bm, b), p)
                plain += 1
    log(f"Blue Marble leaf tiles: {plain}")
    log(f"NAIP leaf tiles to build: {len(leaves)} (workers: {args.workers})")
    t0, done, errors = time.time(), 0, 0
    with mp.get_context("spawn").Pool(args.workers, initializer=_naip_init, initargs=(items, (fill, fill_b))) as pool:
        for err in pool.imap_unordered(naip_tile, leaves, chunksize=16):
            done += 1
            if err:
                errors += 1
                log("  failed", err)
            if done % 200 == 0 or done == len(leaves):
                rate = done / max(1e-6, time.time() - t0)
                log(f"  {done}/{len(leaves)}  ({rate:.1f}/s, ~{(len(leaves) - done) / max(rate, 1e-6) / 60:.0f} min left)")
    if errors:
        log(f"{errors} tiles failed; run again to retry them")

    for z in range(top - 1, GLOBAL_MAX, -1):
        count = 0
        for t in m.area_tiles(z):
            if not m.has_children(*t):
                continue
            p = tile_file(out, "img", *t, "jpg")
            if p.exists() and not args.force:
                continue
            kids = [tile_file(out, "img", *c, "jpg") for c in tk.children(*t)]
            if not all(k.exists() for k in kids):
                continue
            canvas = Image.new("RGB", (2 * tk.IMG, 2 * tk.IMG))
            for i, k in enumerate(kids):
                canvas.paste(Image.open(k).convert("RGB"), ((i % 2) * tk.IMG, (i // 2) * tk.IMG))
            save_jpg(canvas.resize((tk.IMG, tk.IMG), Image.LANCZOS), p)
            count += 1
        log(f"imagery level {z}: {count} tiles")
    # area tiles with no children and no NAIP coverage were filled from Blue Marble above
    log("done:", out)


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("command", choices=["download", "global", "bay"])
    ap.add_argument("--out", type=pathlib.Path, default=REPO / "tiles")
    ap.add_argument("--force", action="store_true", help="rebuild tiles that already exist")
    ap.add_argument("--quick", action="store_true", help="bay: stop at level 13 (~4.8 m/px), no SF core")
    ap.add_argument("--workers", type=int, default=max(2, (os.cpu_count() or 4) - 2))
    args = ap.parse_args()
    {"download": cmd_download, "global": cmd_global, "bay": cmd_bay}[args.command](args)


if __name__ == "__main__":
    sys.path.insert(0, str(HERE))
    main()
