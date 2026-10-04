#!/usr/bin/env python3
"""Build Circuit's airport file: real runways from OurAirports, plus taxiways, aprons and buildings from
OpenStreetMap, for every sizeable airport inside the terrain areas in tiles/manifest.json.

    python3 tools/airports/airports.py              # writes tiles/airports.json (standard library only)
    python3 tools/airports/airports.py --no-osm     # runways only, no Overpass queries

Output (format 1). Positions are [lon, lat] in degrees; elevations and sizes are metres; polygon rings are
counter-clockwise (seen from above) and come with a triangulation (`tris`, indices into `pts`):

    {"format": 1, "airports": [{
        "ident", "name", "lat", "lon", "elev",
        "runways":   [{"width", "ends": [{"ident", "lon", "lat", "disp"}, {...}]}],
        "taxiways":  [{"width", "pts": [[lon, lat], ...]}],
        "aprons":    [{"pts": [...], "tris": [...]}],
        "buildings": [{"kind": "terminal|hangar|tower|other", "height", "pts": [...], "tris": [...]}],
        "stands":    [{"ref", "lon", "lat"}]}]}
"""

import argparse
import csv
import io
import json
import math
import re
import ssl
import sys
import time
import urllib.parse
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
CACHE = Path(__file__).resolve().parent / "cache"
OURAIRPORTS = "https://davidmegginson.github.io/ourairports-data/"
OVERPASS = "https://overpass-api.de/api/interpreter"
UA = "circuit-flightsim-airports/1 (+https://github.com/TanmayDabhade)"

FT = 0.3048
PAVED = re.compile(r"^(ASP|CON|PEM|BIT|TAR|PAV|ASPH|CONC|MAC|BRI)", re.I)
MIN_RUNWAY_FT = 2500
TAXIWAY_WIDTH = 23.0


def ssl_context():
    # python.org builds on macOS ship without a CA bundle; use certifi or the system one when available
    try:
        import certifi
        return ssl.create_default_context(cafile=certifi.where())
    except ImportError:
        pass
    if Path("/etc/ssl/cert.pem").exists():
        return ssl.create_default_context(cafile="/etc/ssl/cert.pem")
    return ssl.create_default_context()


def fetch(url, data=None, cache_name=None):
    if cache_name and (CACHE / cache_name).exists():
        return (CACHE / cache_name).read_bytes()
    req = urllib.request.Request(url, data=data, headers={"User-Agent": UA, "Accept": "*/*"})
    for attempt in range(4):
        try:
            with urllib.request.urlopen(req, timeout=180, context=ssl_context()) as r:
                body = r.read()
            break
        except Exception as e:  # Overpass rate-limits with 429/504; back off and retry
            if attempt == 3:
                raise
            print(f"  retrying after {e}", file=sys.stderr)
            time.sleep(10 * (attempt + 1))
    if cache_name:
        CACHE.mkdir(parents=True, exist_ok=True)
        (CACHE / cache_name).write_bytes(body)
    return body


def read_csv(name):
    return list(csv.DictReader(io.StringIO(fetch(OURAIRPORTS + name, cache_name=name).decode("utf-8"))))


def num(s, default=None):
    try:
        return float(s)
    except (TypeError, ValueError):
        return default


# ---------- geometry (local metres around a reference point) ----------

class Local:
    def __init__(self, lat, lon):
        self.lat0, self.lon0 = lat, lon
        self.mx = 111_320.0 * math.cos(math.radians(lat))
        self.my = 110_574.0

    def xy(self, lon, lat):
        return ((lon - self.lon0) * self.mx, (lat - self.lat0) * self.my)


def area2(ring):
    return sum(ring[i][0] * ring[(i + 1) % len(ring)][1] - ring[(i + 1) % len(ring)][0] * ring[i][1] for i in range(len(ring)))


def clean_ring(pts):
    """Drop the closing point and repeated points; None if fewer than three remain."""
    out = []
    for p in pts:
        if not out or abs(p[0] - out[-1][0]) > 1e-9 or abs(p[1] - out[-1][1]) > 1e-9:
            out.append(p)
    if len(out) > 1 and abs(out[0][0] - out[-1][0]) < 1e-9 and abs(out[0][1] - out[-1][1]) < 1e-9:
        out.pop()
    return out if len(out) >= 3 else None


def triangulate(xy):
    """Ear clipping for a simple counter-clockwise polygon; returns a flat index list."""
    idx = list(range(len(xy)))
    tris = []

    def cross(o, a, b):
        return (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0])

    def inside(p, a, b, c):
        return cross(a, b, p) >= 0 and cross(b, c, p) >= 0 and cross(c, a, p) >= 0

    guard = 0
    while len(idx) > 3 and guard < 10_000:
        guard += 1
        n = len(idx)
        found = False
        for k in range(n):
            i0, i1, i2 = idx[(k - 1) % n], idx[k], idx[(k + 1) % n]
            a, b, c = xy[i0], xy[i1], xy[i2]
            if cross(a, b, c) <= 1e-9:
                continue
            if any(inside(xy[j], a, b, c) for j in idx if j not in (i0, i1, i2)):
                continue
            tris += [i0, i1, i2]
            idx.pop(k)
            found = True
            break
        if not found:  # self-touching or degenerate ring: drop the flattest vertex and carry on
            k = min(range(n), key=lambda k: abs(cross(xy[idx[(k - 1) % n]], xy[idx[k]], xy[idx[(k + 1) % n]])))
            idx.pop(k)
    if len(idx) == 3 and cross(xy[idx[0]], xy[idx[1]], xy[idx[2]]) > 1e-9:
        tris += idx
    return tris


def polygon(geom, loc):
    """OSM way geometry -> (pts as [lon, lat], tris) with a counter-clockwise ring, or None."""
    ring = clean_ring([(g["lon"], g["lat"]) for g in geom])
    if not ring:
        return None
    xy = [loc.xy(*p) for p in ring]
    a = area2(xy)
    if abs(a) < 2 * 20.0:  # under 20 m²
        return None
    if a < 0:
        ring.reverse()
        xy.reverse()
    tris = triangulate(xy)
    if not tris:
        return None
    return [[round(p[0], 7), round(p[1], 7)] for p in ring], tris


def point_in(p, ring):
    x, y = p
    c = False
    for i in range(len(ring)):
        (x1, y1), (x2, y2) = ring[i], ring[i - 1]
        if (y1 > y) != (y2 > y) and x < (x2 - x1) * (y - y1) / (y2 - y1) + x1:
            c = not c
    return c


# ---------- OSM ----------

def length_m(s):
    """'20', '20 m', '65 ft', "65'" -> metres."""
    if not s:
        return None
    m = re.match(r"^\s*([\d.]+)\s*(m|ft|'|)?\s*$", str(s))
    if not m:
        return None
    v = float(m.group(1))
    return v * FT if m.group(2) in ("ft", "'") else v


def outer_rings(el):
    if el["type"] == "way":
        return [el.get("geometry", [])]
    rings = []
    for mem in el.get("members", []):
        if mem.get("role") == "outer" and mem.get("geometry"):
            g = mem["geometry"]
            if len(g) > 3 and g[0] == g[-1]:
                rings.append(g)
    return rings


def osm_features(ap, loc, bbox):
    s, w, n, e = bbox
    q = f"""[out:json][timeout:120];
(
  way["aeroway"~"^(taxiway|apron|terminal|hangar|control_tower|aerodrome)$"]({s},{w},{n},{e});
  relation["aeroway"~"^(apron|aerodrome|terminal)$"]({s},{w},{n},{e});
  way["building"]({s},{w},{n},{e});
  way["man_made"="tower"]["tower:type"="observation"]({s},{w},{n},{e});
  node["aeroway"~"^(parking_position|gate)$"]({s},{w},{n},{e});
);
out tags geom;"""
    body = fetch(OVERPASS, urllib.parse.urlencode({"data": q}).encode(), cache_name=f"osm2_{ap['ident']}.json")
    els = json.loads(body)["elements"]

    # the aerodrome outline nearest the airport's reference point decides which buildings belong to it
    fences = []
    for el in els:
        if el.get("tags", {}).get("aeroway") == "aerodrome":
            for g in outer_rings(el):
                ring = [loc.xy(p["lon"], p["lat"]) for p in g]
                if len(ring) >= 3:
                    fences.append(ring)
    near_fences = [f for f in fences if point_in((0.0, 0.0), f)] or fences

    def on_field(xy):
        cx = sum(p[0] for p in xy) / len(xy)
        cy = sum(p[1] for p in xy) / len(xy)
        if near_fences:
            return any(point_in((cx, cy), f) for f in near_fences)
        return math.hypot(cx, cy) < 2500

    taxiways, aprons, buildings, stands = [], [], [], []
    for el in els:
        t = el.get("tags", {})
        aw = t.get("aeroway")
        if el["type"] == "node":
            if aw in ("parking_position", "gate") and on_field([loc.xy(el["lon"], el["lat"])]):
                ref = t.get("ref") or t.get("name") or ""
                stands.append({"ref": ref[:8], "lon": round(el["lon"], 7), "lat": round(el["lat"], 7)})
            continue
        if el["type"] == "way" and aw == "taxiway":
            g = el.get("geometry") or []
            pts = [[round(p["lon"], 7), round(p["lat"], 7)] for p in g]
            if len(pts) >= 2 and on_field([loc.xy(*p) for p in pts]):
                width = length_m(t.get("width")) or TAXIWAY_WIDTH
                taxiways.append({"width": round(min(max(width, 8.0), 60.0), 1), "pts": pts})
        elif aw == "apron":
            for g in outer_rings(el):
                p = polygon(g, loc)
                if p and on_field([loc.xy(*q) for q in p[0]]):
                    aprons.append({"pts": p[0], "tris": p[1]})
        elif "building" in t or aw in ("terminal", "hangar", "control_tower") or t.get("man_made") == "tower":
            if t.get("building") in ("roof", "no") or t.get("location") == "underground":
                continue
            kind = (
                "tower" if aw == "control_tower" or t.get("man_made") == "tower" or t.get("building") == "control_tower"
                else "terminal" if aw == "terminal" or t.get("building") in ("terminal", "transportation")
                else "hangar" if aw == "hangar" or t.get("building") == "hangar"
                else "other"
            )
            h = length_m(t.get("height"))
            if h is None and num(t.get("building:levels")):
                h = num(t.get("building:levels")) * 3.6 + 1.0
            if h is None:
                h = {"terminal": 15.0, "hangar": 14.0, "tower": 38.0, "other": 7.0}[kind]
            for g in outer_rings(el):
                p = polygon(g, loc)
                if p and on_field([loc.xy(*q) for q in p[0]]):
                    buildings.append({"kind": kind, "height": round(min(h, 120.0), 1), "pts": p[0], "tris": p[1]})
    # a gate and its parking position are often both mapped a few metres apart: keep one
    kept = []
    for st in stands:
        p = loc.xy(st["lon"], st["lat"])
        if all(math.hypot(p[0] - q[0], p[1] - q[1]) > 15 for q in (loc.xy(k["lon"], k["lat"]) for k in kept)):
            kept.append(st)
    return taxiways, aprons, buildings, kept


# ---------- main ----------

def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--tiles", default=str(ROOT / "tiles"))
    ap.add_argument("--no-osm", action="store_true")
    args = ap.parse_args()
    tiles = Path(args.tiles)
    manifest = json.loads((tiles / "manifest.json").read_text())
    areas = [a["bounds"] for a in manifest.get("areas", [])]
    if not areas:
        sys.exit("manifest has no areas; airports are only built where there is detailed terrain")

    def in_areas(lat, lon):
        return any(w <= lon <= e and s <= lat <= n for w, s, e, n in areas)

    runways_by = {}
    for r in read_csv("runways.csv"):
        if r["closed"] == "1" or not PAVED.match(r["surface"] or ""):
            continue
        if num(r["length_ft"], 0) < MIN_RUNWAY_FT:
            continue
        lat1, lon1, lat2, lon2 = (num(r[k]) for k in ("le_latitude_deg", "le_longitude_deg", "he_latitude_deg", "he_longitude_deg"))
        if None in (lat1, lon1, lat2, lon2):
            continue
        runways_by.setdefault(r["airport_ident"], []).append(r)

    out = []
    for a in read_csv("airports.csv"):
        if a["type"] not in ("large_airport", "medium_airport", "small_airport"):
            continue
        lat, lon = num(a["latitude_deg"]), num(a["longitude_deg"])
        if lat is None or not in_areas(lat, lon) or a["ident"] not in runways_by:
            continue
        rws = runways_by[a["ident"]]
        elevs = [num(r[k]) for r in rws for k in ("le_elevation_ft", "he_elevation_ft") if num(r[k]) is not None]
        elev_ft = sum(elevs) / len(elevs) if elevs else num(a["elevation_ft"], 0.0)
        airport = {
            "ident": a["ident"],
            "name": a["name"],
            "lat": lat,
            "lon": lon,
            "elev": round(elev_ft * FT, 2),
            "runways": [],
            "taxiways": [],
            "aprons": [],
            "buildings": [],
            "stands": [],
        }
        for r in rws:
            ends = []
            for side in ("le", "he"):
                ends.append({
                    "ident": r[f"{side}_ident"],
                    "lat": num(r[f"{side}_latitude_deg"]),
                    "lon": num(r[f"{side}_longitude_deg"]),
                    "disp": round(num(r[f"{side}_displaced_threshold_ft"], 0.0) * FT, 1),
                })
            width = num(r["width_ft"], 100.0) * FT
            airport["runways"].append({"width": round(min(max(width, 15.0), 90.0), 1), "ends": ends})
        out.append(airport)

    if not args.no_osm:
        for i, airport in enumerate(out):
            loc = Local(airport["lat"], airport["lon"])
            lats = [e["lat"] for r in airport["runways"] for e in r["ends"]] + [airport["lat"]]
            lons = [e["lon"] for r in airport["runways"] for e in r["ends"]] + [airport["lon"]]
            pad_lat, pad_lon = 1200 / loc.my, 1200 / loc.mx
            bbox = (min(lats) - pad_lat, min(lons) - pad_lon, max(lats) + pad_lat, max(lons) + pad_lon)
            cached = (CACHE / f"osm2_{airport['ident']}.json").exists()
            print(f"[{i + 1}/{len(out)}] {airport['ident']} {airport['name']}", file=sys.stderr)
            try:
                tw, apr, bld, stands = osm_features(airport, loc, bbox)
            except Exception as e:
                print(f"  OSM failed ({e}); runways only", file=sys.stderr)
                continue
            airport["taxiways"], airport["aprons"], airport["buildings"], airport["stands"] = tw, apr, bld, stands
            print(f"  {len(tw)} taxiways, {len(apr)} aprons, {len(bld)} buildings, {len(stands)} stands", file=sys.stderr)
            if not cached:
                time.sleep(2)  # be polite to the public Overpass server

    dest = tiles / "airports.json"
    dest.write_text(json.dumps({"format": 1, "airports": out}, separators=(",", ":")))
    print(f"wrote {len(out)} airports to {dest} ({dest.stat().st_size / 1e6:.1f} MB)", file=sys.stderr)


if __name__ == "__main__":
    main()
