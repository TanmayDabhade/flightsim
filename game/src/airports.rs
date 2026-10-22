//! Real airports: runways from OurAirports and taxiways, aprons and buildings from OpenStreetMap, as written to
//! `tiles/airports.json` by tools/airports/airports.py. This module loads them, flattens the terrain under and
//! around the pavement (tile meshes and ground queries both go through `AirportSet::flatten`), answers "what
//! pavement is under this point", and builds the 3-D meshes: asphalt, concrete, paint and extruded buildings.
//! The pavement looks used: generated textures add grain, cracks, patches, stains and slab joints, runways carry
//! rubber from touchdowns and taxiways a worn track down the middle, and the paint is scuffed.
//!
//! Each airport works in its own flat metric frame around its reference point (x east, y north, metres).
//! Meshes are converted back through latitude/longitude onto the ellipsoid, so long runways follow the curve.

use std::path::Path;
use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::math::{Affine2, DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use serde::Deserialize;

use crate::geo;
use crate::origin::EcefAnchor;

/// Pavement surfaces sit this far above the airport elevation (terrain under them is flattened to it).
const APRON_H: f64 = 0.20;
const TAXIWAY_H: f64 = 0.25;
const RUNWAY_H: f64 = 0.30;
const PAINT_UP: f64 = 0.05;
/// What the wheels roll on, wherever there's pavement.
pub const PAVE_H: f64 = RUNWAY_H;
/// Terrain within `PAD` of pavement or buildings is exactly at field elevation; beyond that it blends back to
/// the real heights over `CUT_BLEND` where the field is cut into higher ground, and over the shorter
/// `RAISE_BLEND` where it sits on an embankment (so the Bay isn't lifted far around SFO and Oakland).
const PAD: f64 = 20.0;
const CUT_BLEND: f64 = 200.0;
const RAISE_BLEND: f64 = 45.0;
const REACH: f64 = PAD + CUT_BLEND;
const CELL: f64 = 64.0;
/// Long edges are split so flat pieces follow the Earth's curve (a 3.6 km chord sags 25 cm).
const MAX_PIECE: f64 = 100.0;
/// The width tools/airports/airports.py writes for a taxiway OpenStreetMap gives none for (nearly all of them).
/// That's a wide-body taxiway, wider than the runway at a small field, so untagged taxiways are sized from the
/// airport's widest runway instead: taxiways are about half the runway width in the FAA's design groups.
const UNTAGGED_TAXIWAY_W: f64 = 23.0;
const TAXIWAY_PER_RUNWAY_W: f64 = 0.5;
const MIN_TAXIWAY_W: f64 = 7.5;
/// Repeat lengths (metres) of the wear textures.
const ASPHALT_TILE: f32 = 48.0;
const CONCRETE_TILE: f32 = 40.0;
const RUNWAY_TILE: f32 = 64.0;
const PAINT_TILE: f32 = 6.0;

/* ---------- file format ---------- */

#[derive(Deserialize)]
struct FileJson {
    format: u32,
    airports: Vec<AirportJson>,
}

#[derive(Deserialize)]
struct AirportJson {
    ident: String,
    name: String,
    lat: f64,
    lon: f64,
    elev: f64,
    runways: Vec<RunwayJson>,
    #[serde(default)]
    taxiways: Vec<TaxiwayJson>,
    #[serde(default)]
    aprons: Vec<PolyJson>,
    #[serde(default)]
    buildings: Vec<BuildingJson>,
    #[serde(default)]
    stands: Vec<StandJson>,
}

#[derive(Deserialize)]
struct StandJson {
    #[serde(rename = "ref", default)]
    id: String,
    lat: f64,
    lon: f64,
}

#[derive(Deserialize)]
struct RunwayJson {
    width: f64,
    ends: [EndJson; 2],
}

#[derive(Deserialize)]
struct EndJson {
    ident: String,
    lat: f64,
    lon: f64,
    #[serde(default)]
    disp: f64,
}

#[derive(Deserialize)]
struct TaxiwayJson {
    width: f64,
    pts: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
struct PolyJson {
    pts: Vec<[f64; 2]>,
    tris: Vec<u32>,
}

#[derive(Deserialize)]
struct BuildingJson {
    kind: String,
    height: f64,
    pts: Vec<[f64; 2]>,
    tris: Vec<u32>,
}

/* ---------- runtime model ---------- */

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Pave {
    Apron,
    Taxiway,
    Runway,
}

#[derive(Clone, Debug)]
pub struct RunwayEnd {
    pub ident: String,
    /// Threshold in the airport frame, and how far the landing threshold is displaced from it (metres).
    pub pos: DVec2,
    pub disp: f64,
}

#[derive(Clone, Debug)]
pub struct Runway {
    pub ends: [RunwayEnd; 2],
    pub width: f64,
    pub length: f64,
}

impl Runway {
    /// Unit direction you roll in after landing on end `i` (towards the other end).
    pub fn dir(&self, i: usize) -> DVec2 {
        (self.ends[1 - i].pos - self.ends[i].pos) / self.length.max(1e-6)
    }

    /// Where landings on end `i` start: the threshold, moved along by any displacement.
    pub fn threshold(&self, i: usize) -> DVec2 {
        self.ends[i].pos + self.dir(i) * self.ends[i].disp
    }

    /// Magnetic-free true heading (degrees) of a landing or take-off on end `i`.
    pub fn heading_deg(&self, i: usize) -> f64 {
        let d = self.dir(i);
        (d.x.atan2(d.y).to_degrees() + 360.0) % 360.0
    }

    /// (along from end 0, offset right of the centreline) for a point in the airport frame.
    pub fn frame(&self, p: DVec2) -> (f64, f64) {
        let d = self.dir(0);
        let q = p - self.ends[0].pos;
        (q.dot(d), cross(q, d))
    }

    pub fn contains(&self, p: DVec2) -> bool {
        let (s, t) = self.frame(p);
        s >= 0.0 && s <= self.length && t.abs() <= self.width * 0.5
    }

    /// Both idents, "10L/28R".
    pub fn name(&self) -> String {
        format!("{}/{}", self.ends[0].ident, self.ends[1].ident)
    }
}

/// A parking stand or gate.
#[derive(Clone, Debug)]
pub struct Stand {
    pub id: String,
    pub pos: DVec2,
}

#[derive(Clone, Debug)]
pub struct Poly {
    pub ring: Vec<DVec2>,
    pub tris: Vec<u32>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Terminal,
    Hangar,
    Tower,
    Other,
}

#[derive(Clone, Debug)]
pub struct Building {
    pub kind: Kind,
    pub height: f64,
    pub poly: Poly,
}

#[derive(Clone, Debug)]
pub struct Taxiway {
    pub width: f64,
    pub pts: Vec<DVec2>,
}

/// Something that flattens the ground: pavement (which wheels can roll on) or a building footprint.
#[derive(Clone, Debug)]
enum Shape {
    Rect { a: DVec2, dir: DVec2, len: f64, hw: f64 },
    Seg { a: DVec2, b: DVec2, hw: f64 },
    Poly { ring: Vec<DVec2> },
}

#[derive(Clone, Debug)]
struct Prim {
    shape: Shape,
    pave: Option<Pave>,
    /// Buildings: roof height above field elevation.
    height: f64,
}

#[derive(Clone, Debug)]
pub struct Airport {
    pub ident: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub elev: f64,
    m_lon: f64,
    m_lat: f64,
    pub runways: Vec<Runway>,
    pub taxiways: Vec<Taxiway>,
    pub aprons: Vec<Poly>,
    pub buildings: Vec<Building>,
    pub stands: Vec<Stand>,
    prims: Vec<Prim>,
    /// Uniform grid over the airport (expanded by `REACH`): the prims that matter in each cell.
    grid_min: DVec2,
    grid_n: (usize, usize),
    cells: Vec<Vec<u32>>,
    /// Geographic box (s, w, n, e) beyond which the airport has no effect.
    geo_box: [f64; 4],
}

#[derive(Default)]
pub struct AirportSet {
    pub list: Vec<Airport>,
}

#[derive(Resource, Clone, Default)]
pub struct Airports(pub Arc<AirportSet>);

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn cross(a: DVec2, b: DVec2) -> f64 {
    a.x * b.y - a.y * b.x
}

fn seg_dist(p: DVec2, a: DVec2, b: DVec2) -> f64 {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn point_in(p: DVec2, ring: &[DVec2]) -> bool {
    let mut c = false;
    let n = ring.len();
    for i in 0..n {
        let (a, b) = (ring[i], ring[(i + n - 1) % n]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
    }
    c
}

impl Shape {
    /// Distance from `p` to the shape (0 inside).
    fn dist(&self, p: DVec2) -> f64 {
        match self {
            Shape::Rect { a, dir, len, hw } => {
                let d = p - *a;
                let along = d.dot(*dir);
                let across = cross(*dir, d).abs();
                let dx = (-along).max(along - len).max(0.0);
                let dy = (across - hw).max(0.0);
                dx.hypot(dy)
            }
            Shape::Seg { a, b, hw } => (seg_dist(p, *a, *b) - hw).max(0.0),
            Shape::Poly { ring } => {
                if point_in(p, ring) {
                    return 0.0;
                }
                let n = ring.len();
                (0..n).map(|i| seg_dist(p, ring[i], ring[(i + 1) % n])).fold(f64::MAX, f64::min)
            }
        }
    }

    fn bounds(&self) -> (DVec2, DVec2) {
        match self {
            Shape::Rect { a, dir, len, hw } => {
                let b = *a + *dir * *len;
                let r = DVec2::splat(*hw);
                (a.min(b) - r, a.max(b) + r)
            }
            Shape::Seg { a, b, hw } => {
                let r = DVec2::splat(*hw);
                (a.min(*b) - r, a.max(*b) + r)
            }
            Shape::Poly { ring } => ring.iter().fold((DVec2::MAX, DVec2::MIN), |(lo, hi), p| (lo.min(*p), hi.max(*p))),
        }
    }
}

impl Airport {
    fn from_json(j: AirportJson) -> Self {
        let (m_lon, m_lat) = geo::metres_per_deg(j.lat);
        let local = |lon: f64, lat: f64| DVec2::new((lon - j.lon) * m_lon, (lat - j.lat) * m_lat);
        let ring = |pts: &[[f64; 2]]| pts.iter().map(|p| local(p[0], p[1])).collect::<Vec<_>>();

        let runways: Vec<Runway> = j
            .runways
            .iter()
            .map(|r| {
                let ends = [0, 1].map(|i| RunwayEnd {
                    ident: r.ends[i].ident.clone(),
                    pos: local(r.ends[i].lon, r.ends[i].lat),
                    disp: r.ends[i].disp.max(0.0),
                });
                let length = ends[0].pos.distance(ends[1].pos);
                Runway { ends, width: r.width, length }
            })
            .filter(|r| r.length > 100.0)
            .collect();
        let widest = runways.iter().map(|r| r.width).fold(0.0, f64::max);
        let taxi_w = (widest * TAXIWAY_PER_RUNWAY_W).clamp(MIN_TAXIWAY_W, UNTAGGED_TAXIWAY_W);
        let taxiways: Vec<Taxiway> = j
            .taxiways
            .iter()
            .map(|t| Taxiway { width: if (t.width - UNTAGGED_TAXIWAY_W).abs() < 0.05 { taxi_w } else { t.width }, pts: ring(&t.pts) })
            .filter(|t| t.pts.len() >= 2)
            .collect();
        let valid = |p: &Poly| p.ring.len() >= 3 && !p.tris.is_empty() && p.tris.iter().all(|&i| (i as usize) < p.ring.len());
        let aprons: Vec<Poly> = j.aprons.iter().map(|a| Poly { ring: ring(&a.pts), tris: a.tris.clone() }).filter(valid).collect();
        let buildings: Vec<Building> = j
            .buildings
            .iter()
            .map(|b| Building {
                kind: match b.kind.as_str() {
                    "terminal" => Kind::Terminal,
                    "hangar" => Kind::Hangar,
                    "tower" => Kind::Tower,
                    _ => Kind::Other,
                },
                height: b.height.clamp(2.0, 150.0),
                poly: Poly { ring: ring(&b.pts), tris: b.tris.clone() },
            })
            .filter(|b| valid(&b.poly))
            .collect();
        let mut stands: Vec<Stand> = j
            .stands
            .iter()
            .enumerate()
            .map(|(i, st)| Stand {
                id: if st.id.trim().is_empty() { format!("S{}", i + 1) } else { st.id.trim().to_string() },
                pos: local(st.lon, st.lat),
            })
            .collect();
        if stands.is_empty() {
            // no stands mapped: park in the middle of each sizeable apron instead
            for a in &aprons {
                let area = a.ring.iter().zip(a.ring.iter().cycle().skip(1)).map(|(p, q)| cross(*p, *q)).sum::<f64>() * 0.5;
                let c = a.ring.iter().fold(DVec2::ZERO, |s, p| s + *p) / a.ring.len() as f64;
                if area > 2000.0 && point_in(c, &a.ring) {
                    stands.push(Stand { id: format!("R{}", stands.len() + 1), pos: c });
                }
            }
        }

        let mut prims = vec![];
        for r in &runways {
            let dir = r.dir(0);
            prims.push(Prim { shape: Shape::Rect { a: r.ends[0].pos, dir, len: r.length, hw: r.width * 0.5 }, pave: Some(Pave::Runway), height: 0.0 });
        }
        for t in &taxiways {
            for w in t.pts.windows(2) {
                prims.push(Prim { shape: Shape::Seg { a: w[0], b: w[1], hw: t.width * 0.5 }, pave: Some(Pave::Taxiway), height: 0.0 });
            }
        }
        for a in &aprons {
            prims.push(Prim { shape: Shape::Poly { ring: a.ring.clone() }, pave: Some(Pave::Apron), height: 0.0 });
        }
        for b in &buildings {
            prims.push(Prim { shape: Shape::Poly { ring: b.poly.ring.clone() }, pave: None, height: b.height });
        }

        let (mut lo, mut hi) = (DVec2::splat(-1.0), DVec2::splat(1.0));
        let boxes: Vec<(DVec2, DVec2)> = prims.iter().map(|p| p.shape.bounds()).collect();
        for (a, b) in &boxes {
            lo = lo.min(*a);
            hi = hi.max(*b);
        }
        lo -= DVec2::splat(REACH);
        hi += DVec2::splat(REACH);
        let nx = (((hi.x - lo.x) / CELL).ceil() as usize).clamp(1, 4096);
        let ny = (((hi.y - lo.y) / CELL).ceil() as usize).clamp(1, 4096);
        let mut cells = vec![Vec::new(); nx * ny];
        for (i, (a, b)) in boxes.iter().enumerate() {
            let c0 = ((*a - DVec2::splat(REACH) - lo) / CELL).floor();
            let c1 = ((*b + DVec2::splat(REACH) - lo) / CELL).floor();
            for cy in (c0.y.max(0.0) as usize)..=(c1.y.max(0.0) as usize).min(ny - 1) {
                for cx in (c0.x.max(0.0) as usize)..=(c1.x.max(0.0) as usize).min(nx - 1) {
                    cells[cy * nx + cx].push(i as u32);
                }
            }
        }
        let geo_box = [j.lat + lo.y / m_lat, j.lon + lo.x / m_lon, j.lat + hi.y / m_lat, j.lon + hi.x / m_lon];
        Self {
            ident: j.ident,
            name: j.name,
            lat: j.lat,
            lon: j.lon,
            elev: j.elev,
            m_lon,
            m_lat,
            runways,
            taxiways,
            aprons,
            buildings,
            stands,
            prims,
            grid_min: lo,
            grid_n: (nx, ny),
            cells,
            geo_box,
        }
    }

    pub fn local(&self, lat: f64, lon: f64) -> DVec2 {
        DVec2::new((lon - self.lon) * self.m_lon, (lat - self.lat) * self.m_lat)
    }

    pub fn geo_of(&self, p: DVec2) -> (f64, f64) {
        (self.lat + p.y / self.m_lat, self.lon + p.x / self.m_lon)
    }

    pub fn ecef(&self, p: DVec2, h: f64) -> DVec3 {
        let (lat, lon) = self.geo_of(p);
        geo::to_ecef(lat, lon, h)
    }

    fn covers(&self, lat: f64, lon: f64) -> bool {
        let [s, w, n, e] = self.geo_box;
        lat >= s && lat <= n && lon >= w && lon <= e
    }

    fn cell(&self, p: DVec2) -> Option<&[u32]> {
        let c = ((p - self.grid_min) / CELL).floor();
        if c.x < 0.0 || c.y < 0.0 {
            return None;
        }
        let (cx, cy) = (c.x as usize, c.y as usize);
        if cx >= self.grid_n.0 || cy >= self.grid_n.1 {
            return None;
        }
        Some(self.cells[cy * self.grid_n.0 + cx].as_slice())
    }

    /// Distance to the nearest pavement or building (0 inside one), and the best pavement under the point.
    fn probe(&self, p: DVec2) -> (f64, Option<Pave>) {
        let Some(ids) = self.cell(p) else { return (f64::MAX, None) };
        let mut d = f64::MAX;
        let mut pave = None;
        for &i in ids {
            let prim = &self.prims[i as usize];
            let di = prim.shape.dist(p);
            d = d.min(di);
            if di == 0.0 && prim.pave > pave {
                pave = prim.pave;
            }
        }
        (d, pave)
    }

    /// Roof height (MSL) of a building under the point, if any.
    fn building_top(&self, p: DVec2) -> Option<f64> {
        let ids = self.cell(p)?;
        ids.iter()
            .map(|&i| &self.prims[i as usize])
            .filter(|prim| prim.pave.is_none() && prim.shape.dist(p) == 0.0)
            .map(|prim| self.elev + prim.height)
            .reduce(f64::max)
    }

    /// Whether an aircraft-sized rectangle (centre `c`, nose along the unit vector `fwd`) sits on pavement and
    /// clear of every building. Sampled every metre and a half or so.
    pub fn footprint_clear(&self, c: DVec2, fwd: DVec2, half_len: f64, half_span: f64) -> bool {
        if self.probe(c).1.is_none() {
            return false;
        }
        let right = DVec2::new(fwd.y, -fwd.x);
        let (nl, ns) = ((half_len / 1.5).ceil().max(1.0) as i32, (half_span / 1.5).ceil().max(1.0) as i32);
        for i in -nl..=nl {
            for j in -ns..=ns {
                let p = c + fwd * (half_len * i as f64 / nl as f64) + right * (half_span * j as f64 / ns as f64);
                if self.building_top(p).is_some() {
                    return false;
                }
            }
        }
        true
    }

    /// The runway containing a point: (runway index).
    pub fn runway_at(&self, p: DVec2) -> Option<usize> {
        self.runways.iter().position(|r| r.contains(p))
    }

    /// The default departure: the longest runway, from the end that takes off most nearly into the Bay
    /// Area's prevailing westerly wind.
    pub fn departure_end(&self) -> Option<(usize, usize)> {
        let ri = (0..self.runways.len()).max_by(|&a, &b| self.runways[a].length.total_cmp(&self.runways[b].length))?;
        let r = &self.runways[ri];
        let into_wind = |e: usize| -r.dir(e).x + 0.3 * r.dir(e).y; // toward the west, a little north
        Some((ri, if into_wind(0) >= into_wind(1) { 0 } else { 1 }))
    }

    /// Bounds of everything drawn, in the airport frame (min, max).
    pub fn extent(&self) -> (DVec2, DVec2) {
        let (mut lo, mut hi) = (DVec2::splat(-200.0), DVec2::splat(200.0));
        for p in &self.prims {
            let (a, b) = p.shape.bounds();
            lo = lo.min(a);
            hi = hi.max(b);
        }
        (lo, hi)
    }

    pub fn nearest_end(&self, p: DVec2, heading_deg: f64) -> Option<(usize, usize)> {
        // the runway end whose landing direction best matches the heading, nearer ones breaking ties
        let hd = DVec2::new(heading_deg.to_radians().sin(), heading_deg.to_radians().cos());
        let mut best = None;
        let mut score = f64::MIN;
        for (ri, r) in self.runways.iter().enumerate() {
            for e in 0..2 {
                let s = r.dir(e).dot(hd) * 1000.0 - r.ends[e].pos.distance(p) * 0.01 + r.length * 0.05;
                if s > score {
                    score = s;
                    best = Some((ri, e));
                }
            }
        }
        best
    }
}

impl AirportSet {
    pub fn load(path: &Path) -> Result<Self, String> {
        let bytes = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Self::parse(&bytes)
    }

    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let f: FileJson = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if f.format != 1 {
            return Err(format!("airports file is format {}, expected 1", f.format));
        }
        Ok(Self { list: f.airports.into_iter().map(Airport::from_json).filter(|a| !a.runways.is_empty()).collect() })
    }

    /// Terrain height `h` at a point, levelled to field elevation under and around airports.
    pub fn flatten(&self, lat: f64, lon: f64, h: f64) -> f64 {
        for ap in &self.list {
            if !ap.covers(lat, lon) {
                continue;
            }
            let (d, _) = ap.probe(ap.local(lat, lon));
            let blend = if h < ap.elev { RAISE_BLEND } else { CUT_BLEND };
            if d < PAD + blend {
                let w = 1.0 - smoothstep(PAD, PAD + blend, d);
                return h + (ap.elev - h) * w;
            }
        }
        h
    }

    /// The pavement under a point, if any: (airport index, kind).
    pub fn pavement(&self, lat: f64, lon: f64) -> Option<(usize, Pave)> {
        for (i, ap) in self.list.iter().enumerate() {
            if !ap.covers(lat, lon) {
                continue;
            }
            if let (_, Some(p)) = ap.probe(ap.local(lat, lon)) {
                return Some((i, p));
            }
        }
        None
    }

    /// Roof height (MSL) of any airport building under a point.
    pub fn building_top(&self, lat: f64, lon: f64) -> Option<f64> {
        self.list.iter().filter(|ap| ap.covers(lat, lon)).find_map(|ap| ap.building_top(ap.local(lat, lon)))
    }

    /// The closest airport to a point (by reference point) and its distance in metres.
    pub fn nearest(&self, lat: f64, lon: f64) -> Option<(usize, f64)> {
        self.list
            .iter()
            .enumerate()
            .map(|(i, a)| (i, a.local(lat, lon).length()))
            .min_by(|a, b| a.1.total_cmp(&b.1))
    }
}

/* ---------- meshes ---------- */

#[derive(Default)]
struct Buf {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    /// Texture coordinates in metres (the material scales them to its texture's repeat length).
    uv: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

/// sRGB colour to the linear RGBA a vertex colour attribute wants.
fn rgb(r: f32, g: f32, b: f32) -> [f32; 4] {
    let l = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    [l(r), l(g), l(b), 1.0]
}

fn shade(c: [f32; 4], k: f32) -> [f32; 4] {
    [c[0] * k, c[1] * k, c[2] * k, 1.0]
}

/// Places points of one airport's frame into a mesh centred on `center` (ECEF axes).
struct Put<'a> {
    ap: &'a Airport,
    center: DVec3,
}

impl Put<'_> {
    fn up(&self, p: DVec2) -> DVec3 {
        let (lat, lon) = self.ap.geo_of(p);
        geo::enu(lat, lon).2
    }

    /// A vertex textured in the airport frame (metres east and north).
    fn vert(&self, b: &mut Buf, p: DVec2, h: f64, n: DVec3, c: [f32; 4]) -> u32 {
        self.vert_uv(b, p, h, n, c, p)
    }

    fn vert_uv(&self, b: &mut Buf, p: DVec2, h: f64, n: DVec3, c: [f32; 4], uv: DVec2) -> u32 {
        b.pos.push((self.ap.ecef(p, self.ap.elev + h) - self.center).as_vec3().to_array());
        b.nrm.push(n.as_vec3().to_array());
        b.col.push(c);
        b.uv.push(uv.as_vec2().to_array());
        b.pos.len() as u32 - 1
    }

    /// A taxiway band: like `band`, but shaded across its width from sun-bleached edges to the dark track down
    /// the middle that nose wheels and dripping oil leave.
    fn worn_band(&self, b: &mut Buf, a: DVec2, z: DVec2, hw: f64, h: f64, c: [f32; 4]) {
        let len = a.distance(z);
        if len < 1e-3 {
            return;
        }
        let d = (z - a) / len;
        let right = DVec2::new(d.y, -d.x);
        let cols = [(-hw, 1.07), (-0.55 * hw, 1.0), (0.0, 0.8), (0.55 * hw, 1.0), (hw, 1.07)];
        let n = (len / MAX_PIECE).ceil().max(1.0) as usize;
        let base = b.pos.len() as u32;
        for k in 0..=n {
            let s = len * k as f64 / n as f64;
            for &(t, k_shade) in &cols {
                let p = a + d * s + right * t;
                self.vert(b, p, h, self.up(p), shade(c, k_shade));
            }
        }
        let w = cols.len() as u32;
        for k in 0..n as u32 {
            for j in 0..w - 1 {
                let i = base + k * w + j;
                // s grows along `d` and t to its right: i -> i+1 -> next row runs counter-clockwise from above
                b.idx.extend_from_slice(&[i, i + 1, i + w + 1, i, i + w + 1, i + w]);
            }
        }
    }

    /// A flat quad at height `h`, any winding (it's made counter-clockwise from above).
    fn quad(&self, b: &mut Buf, mut q: [DVec2; 4], h: f64, c: [f32; 4]) {
        if cross(q[2] - q[0], q[3] - q[1]) < 0.0 {
            q.reverse();
        }
        let i: Vec<u32> = q.iter().map(|p| self.vert(b, *p, h, self.up(*p), c)).collect();
        b.idx.extend_from_slice(&[i[0], i[1], i[2], i[0], i[2], i[3]]);
    }

    /// A band of width 2·hw from `a` to `b`, split so no piece is longer than `MAX_PIECE`.
    fn band(&self, b: &mut Buf, a: DVec2, z: DVec2, hw: f64, h: f64, c: [f32; 4]) {
        let len = a.distance(z);
        if len < 1e-3 {
            return;
        }
        let d = (z - a) / len;
        let r = DVec2::new(d.y, -d.x) * hw;
        let n = (len / MAX_PIECE).ceil().max(1.0) as usize;
        for k in 0..n {
            let p0 = a + d * (len * k as f64 / n as f64);
            let p1 = a + d * (len * (k + 1) as f64 / n as f64);
            self.quad(b, [p0 - r, p1 - r, p1 + r, p0 + r], h, c);
        }
    }

    /// A round joint between taxiway pieces, shaded like `worn_band`: dark in the middle, light at the rim.
    fn disc(&self, b: &mut Buf, p: DVec2, r: f64, h: f64, c: [f32; 4]) {
        let n = self.up(p);
        let mid = self.vert(b, p, h, n, shade(c, 0.8));
        let k = 10;
        let first = b.pos.len() as u32;
        for i in 0..k {
            let a = std::f64::consts::TAU * i as f64 / k as f64;
            self.vert(b, p + DVec2::new(a.cos(), a.sin()) * r, h, n, shade(c, 1.07));
        }
        for i in 0..k {
            b.idx.extend_from_slice(&[mid, first + i, first + (i + 1) % k]);
        }
    }

    fn poly(&self, b: &mut Buf, poly: &Poly, h: f64, c: [f32; 4]) {
        let base = b.pos.len() as u32;
        for p in &poly.ring {
            self.vert(b, *p, h, self.up(*p), c);
        }
        b.idx.extend(poly.tris.iter().map(|i| base + i));
    }

    fn walls(&self, b: &mut Buf, ring: &[DVec2], h0: f64, h1: f64, c: [f32; 4]) {
        let n = ring.len();
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            let e = q - p;
            if e.length() < 1e-3 {
                continue;
            }
            let out = DVec2::new(e.y, -e.x).normalize();
            let (lat, lon) = self.ap.geo_of((p + q) * 0.5);
            let (east, north, _) = geo::enu(lat, lon);
            let nn = east * out.x + north * out.y;
            let v = [self.vert(b, p, h0, nn, c), self.vert(b, q, h0, nn, c), self.vert(b, q, h1, nn, c), self.vert(b, p, h1, nn, c)];
            b.idx.extend_from_slice(&[v[0], v[1], v[2], v[0], v[2], v[3]]);
        }
    }
}

/// A runway end's marking frame: `s` metres from the threshold along the landing direction, `t` metres right.
struct Frame {
    o: DVec2,
    dir: DVec2,
    right: DVec2,
}

impl Frame {
    fn at(&self, s: f64, t: f64) -> DVec2 {
        self.o + self.dir * s + self.right * t
    }
}

/// Segment strokes of a 2 x 4 glyph cell (x right, y away from the threshold): 7-segment digits plus L, R, C.
fn glyph(ch: char) -> &'static [[f64; 4]] {
    const A: [f64; 4] = [0.0, 4.0, 2.0, 4.0];
    const B: [f64; 4] = [2.0, 4.0, 2.0, 2.0];
    const C: [f64; 4] = [2.0, 2.0, 2.0, 0.0];
    const D: [f64; 4] = [0.0, 0.0, 2.0, 0.0];
    const E: [f64; 4] = [0.0, 0.0, 0.0, 2.0];
    const F: [f64; 4] = [0.0, 2.0, 0.0, 4.0];
    const G: [f64; 4] = [0.0, 2.0, 2.0, 2.0];
    const K: [f64; 4] = [0.9, 2.0, 2.0, 0.0];
    const MID1: [f64; 4] = [1.0, 0.0, 1.0, 4.0];
    match ch {
        '0' => &[A, B, C, D, E, F],
        '1' => &[MID1],
        '2' => &[A, B, G, E, D],
        '3' => &[A, B, G, C, D],
        '4' => &[F, G, B, C],
        '5' => &[A, F, G, C, D],
        '6' => &[A, F, G, E, C, D],
        '7' => &[A, B, C],
        '8' => &[A, B, C, D, E, F, G],
        '9' => &[A, B, C, D, F, G],
        'L' => &[F, E, D],
        'C' => &[A, F, E, D],
        'R' => &[F, E, A, B, G, K],
        _ => &[],
    }
}

#[allow(clippy::too_many_arguments)]
fn text(put: &Put, b: &mut Buf, f: &Frame, s0: f64, chars: &str, u: f64, h: f64, c: [f32; 4]) {
    let n = chars.chars().count() as f64;
    let total = n * 2.0 * u + (n - 1.0).max(0.0) * u;
    let hw = 0.22 * u;
    for (i, ch) in chars.chars().enumerate() {
        let x0 = -total * 0.5 + i as f64 * 3.0 * u;
        for st in glyph(ch) {
            let p = f.at(s0 + st[1] * u, x0 + st[0] * u);
            let q = f.at(s0 + st[3] * u, x0 + st[2] * u);
            let d = (q - p).normalize_or_zero() * hw;
            put.band(b, p - d, q + d, hw, h, c);
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn rect(put: &Put, b: &mut Buf, f: &Frame, s0: f64, s1: f64, t0: f64, t1: f64, h: f64, c: [f32; 4]) {
    let tm = (t0 + t1) * 0.5;
    put.band(b, f.at(s0, tm), f.at(s1, tm), (t1 - t0).abs() * 0.5, h, c);
}

struct Meshes {
    asphalt: Buf,
    runway: Buf,
    concrete: Buf,
    white: Buf,
    yellow: Buf,
    buildings: Buf,
    center: DVec3,
}

fn build(ap: &Airport) -> Meshes {
    let center = ap.ecef(DVec2::ZERO, ap.elev);
    let put = Put { ap, center };
    let mut m = Meshes {
        asphalt: Buf::default(),
        runway: Buf::default(),
        concrete: Buf::default(),
        white: Buf::default(),
        yellow: Buf::default(),
        buildings: Buf::default(),
        center,
    };
    let asphalt = rgb(0.23, 0.23, 0.24);
    let taxi = rgb(0.27, 0.27, 0.27);
    let white = rgb(0.86, 0.86, 0.84);
    let yellow = rgb(0.85, 0.66, 0.12);

    for a in &ap.aprons {
        put.poly(&mut m.concrete, a, APRON_H, rgb(0.50, 0.50, 0.48));
    }
    for t in &ap.taxiways {
        let hw = t.width * 0.5;
        for w in t.pts.windows(2) {
            put.worn_band(&mut m.asphalt, w[0], w[1], hw, TAXIWAY_H, taxi);
            put.band(&mut m.yellow, w[0], w[1], 0.2, TAXIWAY_H + PAINT_UP - 0.01, yellow);
        }
        for p in &t.pts {
            put.disc(&mut m.asphalt, *p, hw, TAXIWAY_H, taxi);
        }
    }

    for r in &ap.runways {
        let hw = r.width * 0.5;
        let f = Frame { o: r.ends[0].pos, dir: r.dir(0), right: DVec2::new(r.dir(0).y, -r.dir(0).x) };
        // surface as a grid: rubber from touchdowns darkens the middle of each end's touchdown zone, every
        // roll-out leaves a fainter track down the centre, and resurfacing left the odd strip a shade different.
        // It's textured in the runway's own frame so the rubber streaks in the texture run along it.
        let rubber = |s: f64| {
            let near = |x: f64| smoothstep(60.0, 250.0, x) * (1.0 - smoothstep(600.0, 1100.0, x));
            near(s - r.ends[0].disp).max(near(r.length - s - r.ends[1].disp))
        };
        let ts = [-hw, -0.35 * hw, 0.0, 0.35 * hw, hw];
        let n = (r.length / MAX_PIECE).ceil().max(1.0) as usize;
        let base = m.runway.pos.len() as u32;
        for k in 0..=n {
            let s = r.length * k as f64 / n as f64;
            let strip = 0.97 + 0.06 * (((k as u32 ^ 0x5bd1).wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0);
            for (j, &t) in ts.iter().enumerate() {
                let track = match j {
                    2 => 0.1,
                    1 | 3 => 0.05,
                    _ => -0.04, // the edges see little traffic and bleach in the sun
                };
                let dark = if (1..=3).contains(&j) { rubber(s) as f32 * if j == 2 { 0.45 } else { 0.3 } } else { 0.0 };
                let p = f.at(s, t);
                put.vert_uv(&mut m.runway, p, RUNWAY_H, put.up(p), shade(asphalt, strip * (1.0 - dark - track)), DVec2::new(t, s));
            }
        }
        let cols = ts.len() as u32;
        for k in 0..n as u32 {
            for j in 0..cols - 1 {
                let a = base + k * cols + j;
                let (b2, c, d) = (a + cols, a + 1, a + cols + 1);
                // s grows along `dir` and t to its right, so a -> c -> d -> b2 runs counter-clockwise from above
                m.runway.idx.extend_from_slice(&[a, c, d, a, d, b2]);
            }
        }

        let ph = RUNWAY_H + PAINT_UP;
        let u = 4.5 * (r.width / 40.0).min(1.0);
        let mut text_end = [0.0; 2];
        for e in 0..2 {
            let fe = Frame { o: r.ends[e].pos, dir: r.dir(e), right: DVec2::new(r.dir(e).y, -r.dir(e).x) };
            let thr = r.ends[e].disp;
            rect(&put, &mut m.white, &fe, thr, thr + 3.0, -hw, hw, ph, white);
            // threshold "piano keys"
            let keys = if r.width >= 55.0 { 16 } else if r.width >= 40.0 { 12 } else if r.width >= 28.0 { 8 } else if r.width >= 20.0 { 6 } else { 4 };
            let side = keys / 2;
            let span = hw - 3.0;
            let kw = (span / side as f64 * 0.55).min(1.8);
            for i in 0..side {
                let tc = 3.0 + span * (i as f64 + 0.5) / side as f64;
                for sgn in [-1.0, 1.0] {
                    rect(&put, &mut m.white, &fe, thr + 6.0, thr + 51.0, sgn * tc - kw * 0.5, sgn * tc + kw * 0.5, ph, white);
                }
            }
            // designator: number, then the L/R/C letter beyond it
            let id = r.ends[e].ident.trim();
            let digits: String = id.chars().filter(|c| c.is_ascii_digit()).collect();
            let letter: String = id.chars().filter(|c| matches!(c, 'L' | 'R' | 'C')).collect();
            let s_num = thr + 60.0;
            text(&put, &mut m.white, &fe, s_num, &digits, u, ph, white);
            let mut s_end = s_num + 4.0 * u;
            if !letter.is_empty() {
                let s_let = s_end + 1.5 * u;
                text(&put, &mut m.white, &fe, s_let, &letter, u, ph, white);
                s_end = s_let + 4.0 * u;
            }
            text_end[e] = s_end + 20.0;
            // touchdown zone and aiming point on long, wide runways
            if r.length >= 1800.0 && r.width >= 30.0 {
                let t_in = (hw * 0.32).max(4.0);
                let aim_w = if r.width >= 45.0 { 9.0 } else { 6.0 };
                rect(&put, &mut m.white, &fe, thr + 305.0, thr + 350.0, t_in, t_in + aim_w, ph, white);
                rect(&put, &mut m.white, &fe, thr + 305.0, thr + 350.0, -t_in - aim_w, -t_in, ph, white);
                for (s, bars) in [(150.0, 3), (450.0, 2), (600.0, 2), (750.0, 1), (900.0, 1)] {
                    if thr + s + 22.5 > r.length * 0.5 {
                        continue;
                    }
                    for i in 0..bars {
                        let t0 = t_in + i as f64 * 3.3;
                        rect(&put, &mut m.white, &fe, thr + s, thr + s + 22.5, t0, t0 + 1.8, ph, white);
                        rect(&put, &mut m.white, &fe, thr + s, thr + s + 22.5, -t0 - 1.8, -t0, ph, white);
                    }
                }
            }
        }
        // centreline dashes between the designators, and edge stripes
        let (s0, s1) = (text_end[0], r.length - text_end[1]);
        let mut s = s0;
        while s + 36.0 <= s1 {
            rect(&put, &mut m.white, &f, s, s + 36.0, -0.5, 0.5, ph, white);
            s += 60.0;
        }
        if r.width >= 30.0 {
            rect(&put, &mut m.white, &f, 0.0, r.length, hw - 1.4, hw - 0.5, ph, white);
            rect(&put, &mut m.white, &f, 0.0, r.length, -hw + 0.5, -hw + 1.4, ph, white);
        }
    }

    for (i, bd) in ap.buildings.iter().enumerate() {
        // a little variety between neighbours
        let v = 0.92 + 0.12 * (((i as u32).wrapping_mul(2_654_435_761) >> 24) as f32 / 255.0);
        let (wall, roof) = match bd.kind {
            Kind::Terminal => (rgb(0.80, 0.81, 0.82), rgb(0.62, 0.63, 0.64)),
            Kind::Hangar => (rgb(0.72, 0.74, 0.76), rgb(0.58, 0.60, 0.62)),
            Kind::Tower => (rgb(0.86, 0.86, 0.84), rgb(0.30, 0.34, 0.38)),
            Kind::Other => (rgb(0.70, 0.66, 0.60), rgb(0.42, 0.42, 0.42)),
        };
        put.walls(&mut m.buildings, &bd.poly.ring, -1.5, bd.height, shade(wall, v));
        put.poly(&mut m.buildings, &bd.poly, bd.height, shade(roof, v));
    }
    m
}

impl Buf {
    fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.col);
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, self.uv);
        mesh.insert_indices(Indices::U32(self.idx));
        mesh
    }
}

/* ---------- wear textures ---------- */

/// A square, seamlessly repeating greyscale texture in linear light, used to multiply the pavement's colour.
struct Wear {
    n: usize,
    v: Vec<f32>,
}

fn hash(x: u32, y: u32, seed: u32) -> f32 {
    let mut h = x.wrapping_mul(0x8da6_b343) ^ y.wrapping_mul(0xd816_3841) ^ seed.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 13;
    h = h.wrapping_mul(0x5bd1_e995);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_216.0
}

/// A little random number generator for placing features.
struct Rng(u32);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 = self.0.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (self.0 >> 8) as f32 / 16_777_216.0
    }
}

impl Wear {
    fn new(n: usize, v: f32) -> Self {
        Self { n, v: vec![v; n * n] }
    }

    /// Smooth value noise that repeats every `cells` lattice cells across the texture (0..1).
    fn noise(n: usize, cells: u32, seed: u32, x: usize, y: usize) -> f32 {
        Self::noise2(n, cells, cells, seed, x, y)
    }

    /// Value noise with `cx` cells across and `cy` down (stretched features when they differ); still repeats.
    fn noise2(n: usize, cx: u32, cy: u32, seed: u32, x: usize, y: usize) -> f32 {
        let (fx, fy) = (x as f32 * cx as f32 / n as f32, y as f32 * cy as f32 / n as f32);
        let (x0, y0) = (fx.floor() as u32, fy.floor() as u32);
        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
        let (sx, sy) = (tx * tx * (3.0 - 2.0 * tx), ty * ty * (3.0 - 2.0 * ty));
        let at = |i: u32, j: u32| hash(i % cx, j % cy, seed);
        let top = at(x0, y0) + (at(x0 + 1, y0) - at(x0, y0)) * sx;
        let bot = at(x0, y0 + 1) + (at(x0 + 1, y0 + 1) - at(x0, y0 + 1)) * sx;
        top + (bot - top) * sy
    }

    /// Fractal noise: `octaves` layers from `cells` across, each twice as fine and half as strong (about 0..1).
    fn fbm(n: usize, cells: u32, octaves: u32, seed: u32, x: usize, y: usize) -> f32 {
        let (mut sum, mut amp, mut total) = (0.0, 1.0, 0.0);
        for o in 0..octaves {
            sum += Self::noise(n, cells << o, seed.wrapping_add(o * 977), x, y) * amp;
            total += amp;
            amp *= 0.5;
        }
        sum / total
    }

    /// Mottling at several scales plus a fine aggregate grain.
    fn mottle(&mut self, cells: u32, amount: f32, grain: f32, seed: u32) {
        let n = self.n;
        for y in 0..n {
            for x in 0..n {
                let m = Self::fbm(n, cells, 5, seed, x, y) - 0.5;
                let g = hash(x as u32, y as u32, seed ^ 0x9e37) - 0.5;
                self.v[y * n + x] *= 1.0 + m * amount + g * grain;
            }
        }
    }

    /// Multiplies a soft round spot (wrapping round the edges) by up to `k` at its centre.
    fn spot(&mut self, cx: f32, cy: f32, r: f32, k: f32) {
        let n = self.n as i32;
        let ri = r.ceil() as i32;
        for dy in -ri..=ri {
            for dx in -ri..=ri {
                let d = ((dx * dx + dy * dy) as f32).sqrt() / r;
                if d >= 1.0 {
                    continue;
                }
                let x = (cx as i32 + dx).rem_euclid(n) as usize;
                let y = (cy as i32 + dy).rem_euclid(n) as usize;
                let w = 1.0 - d * d;
                self.v[y * self.n + x] *= 1.0 + (k - 1.0) * w * w;
            }
        }
    }

    /// A hard-edged rectangle (wrapping) multiplied by `k`: a repair patch.
    fn patch(&mut self, x0: usize, y0: usize, w: usize, h: usize, k: f32) {
        for y in y0..y0 + h {
            for x in x0..x0 + w {
                let i = (y % self.n) * self.n + x % self.n;
                self.v[i] *= k;
            }
        }
    }

    /// A wandering crack, two pixels wide, darkened by `k`.
    fn crack(&mut self, rng: &mut Rng, steps: usize, k: f32) {
        let n = self.n as f32;
        let (mut x, mut y) = (rng.next() * n, rng.next() * n);
        let mut a = rng.next() * std::f32::consts::TAU;
        for _ in 0..steps {
            a += (rng.next() - 0.5) * 0.9;
            x += a.cos();
            y += a.sin();
            for (ox, oy) in [(0, 0), (1, 0), (0, 1)] {
                let i = ((y as i32 + oy).rem_euclid(self.n as i32) as usize) * self.n + (x as i32 + ox).rem_euclid(self.n as i32) as usize;
                self.v[i] = self.v[i].min(k);
            }
        }
    }

    /// The texture as sRGB pixels, and its mean (linear) so the material can scale it back to an average of 1.
    fn finish(self) -> (Vec<u8>, f32) {
        let enc = |v: f32| {
            let v = v.clamp(0.0, 1.0);
            let s = if v <= 0.003_130_8 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 };
            (s * 255.0).round() as u8
        };
        let mean = self.v.iter().map(|v| v.clamp(0.0, 1.0)).sum::<f32>() / self.v.len() as f32;
        let mut px = Vec::with_capacity(self.v.len() * 4);
        for v in &self.v {
            let c = enc(*v);
            px.extend_from_slice(&[c, c, c, 255]);
        }
        (px, mean.max(1e-3))
    }
}

/// Asphalt: mottled, grainy, with sealed cracks, repair patches and oil stains.
fn asphalt_wear(seed: u32) -> Wear {
    let mut w = Wear::new(512, 0.86);
    w.mottle(4, 0.22, 0.16, seed);
    let mut rng = Rng(seed);
    for _ in 0..5 {
        let (x, y) = ((rng.next() * 512.0) as usize, (rng.next() * 512.0) as usize);
        let (pw, ph) = (40 + (rng.next() * 110.0) as usize, 30 + (rng.next() * 90.0) as usize);
        w.patch(x, y, pw, ph, if rng.next() < 0.5 { 0.9 } else { 1.06 });
    }
    for _ in 0..7 {
        let steps = 120 + (rng.next() * 260.0) as usize;
        w.crack(&mut rng, steps, 0.42);
    }
    for _ in 0..14 {
        let r = 4.0 + rng.next() * 16.0;
        w.spot(rng.next() * 512.0, rng.next() * 512.0, r, 0.6 + rng.next() * 0.25);
    }
    w
}

/// Concrete: 5 m slabs (64 px of a 40 m repeat), each a slightly different shade, with dark joints, a few
/// cracked slabs, and drips of oil and hydraulic fluid where aircraft stand.
fn concrete_wear(seed: u32) -> Wear {
    let n = 512;
    let mut w = Wear::new(n, 0.9);
    for y in 0..n {
        for x in 0..n {
            let slab = hash((x / 64) as u32, (y / 64) as u32, seed);
            let joint = x % 64 < 2 || y % 64 < 2;
            w.v[y * n + x] *= (0.94 + 0.1 * slab) * if joint { 0.62 } else { 1.0 };
        }
    }
    w.mottle(8, 0.14, 0.1, seed ^ 0x51ed);
    let mut rng = Rng(seed);
    for _ in 0..5 {
        let steps = 40 + (rng.next() * 60.0) as usize;
        w.crack(&mut rng, steps, 0.5);
    }
    for _ in 0..22 {
        let r = 3.0 + rng.next() * 12.0;
        w.spot(rng.next() * n as f32, rng.next() * n as f32, r, 0.5 + rng.next() * 0.35);
    }
    w
}

/// Runway asphalt: like the taxiways', plus rubber streaks running along the runway (texture y).
fn runway_wear(seed: u32) -> Wear {
    let mut w = asphalt_wear(seed);
    let n = w.n;
    for y in 0..n {
        for x in 0..n {
            // thin streaks: fine across (x), long along (y)
            let across = Wear::noise2(n, 96, 3, seed ^ 0x77, x, y);
            let along = Wear::fbm(n, 2, 3, seed ^ 0x1234, x, y);
            let streak = ((across - 0.55) * 4.0).clamp(0.0, 1.0) * along;
            w.v[y * n + x] *= 1.0 - 0.28 * streak;
        }
    }
    w
}

/// Paint: mostly solid, scuffed through to the surface underneath in places, with grain.
fn paint_wear(seed: u32) -> Wear {
    let n = 256;
    let mut w = Wear::new(n, 1.0);
    for y in 0..n {
        for x in 0..n {
            let m = Wear::fbm(n, 6, 4, seed, x, y);
            let worn = ((m - 0.6) * 6.0).clamp(0.0, 1.0);
            let g = hash(x as u32, y as u32, seed ^ 0xabc) - 0.5;
            w.v[y * n + x] = (1.0 - 0.55 * worn) * (0.95 + g * 0.1);
        }
    }
    w
}

/* ---------- plugin ---------- */

pub struct AirportsPlugin;

impl Plugin for AirportsPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn);
    }
}

fn spawn(
    mut commands: Commands,
    airports: Res<Airports>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut images: ResMut<Assets<Image>>,
) {
    let surface = |rough: f32| StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: rough,
        reflectance: 0.3,
        cull_mode: None,
        ..default()
    };
    // a worn texture repeating every `tile` metres, its colour scaled so it averages out to the vertex colours
    let mut worn = |wear: Wear, tile: f32, rough: f32| {
        let n = wear.n as u32;
        let (px, mean) = wear.finish();
        let tex = images.add(crate::terrain::color_image(px, n, n, true));
        mats.add(StandardMaterial {
            base_color: Color::linear_rgb(1.0 / mean, 1.0 / mean, 1.0 / mean),
            base_color_texture: Some(tex),
            uv_transform: Affine2::from_scale(Vec2::splat(1.0 / tile)),
            ..surface(rough)
        })
    };
    let asphalt = worn(asphalt_wear(0x7a1e), ASPHALT_TILE, 0.93);
    let runway = worn(runway_wear(0x2b3c), RUNWAY_TILE, 0.93);
    let concrete = worn(concrete_wear(0x51ab), CONCRETE_TILE, 0.9);
    let paint = worn(paint_wear(0x0c4d), PAINT_TILE, 0.6);
    let walls = mats.add(StandardMaterial { double_sided: true, ..surface(0.75) });
    for ap in &airports.0.list {
        let m = build(ap);
        let center = m.center;
        let mut put = |buf: Buf, mat: &Handle<StandardMaterial>, range: f32, shadows: bool| {
            if buf.idx.is_empty() {
                return;
            }
            let mut e = commands.spawn((
                Mesh3d(meshes.add(buf.mesh())),
                MeshMaterial3d(mat.clone()),
                EcefAnchor(center),
                Transform::default(),
                Visibility::default(),
                VisibilityRange::abrupt(0.0, range),
            ));
            if !shadows {
                e.insert(NotShadowCaster);
            }
        };
        put(m.concrete, &concrete, 90_000.0, false);
        put(m.asphalt, &asphalt, 90_000.0, false);
        put(m.runway, &runway, 90_000.0, false);
        put(m.white, &paint, 12_000.0, false);
        put(m.yellow, &paint, 4_000.0, false);
        put(m.buildings, &walls, 50_000.0, true);
        info!(
            "airport {} ({}): {} runways, {} taxiways, {} aprons, {} buildings",
            ap.ident,
            ap.name,
            ap.runways.len(),
            ap.taxiways.len(),
            ap.aprons.len(),
            ap.buildings.len()
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"{"format":1,"airports":[{"ident":"KTST","name":"Test Field","lat":37.6,"lon":-122.3,"elev":5.0,
        "runways":[{"width":45.0,"ends":[{"ident":"09","lat":37.6,"lon":-122.31,"disp":0.0},
                                          {"ident":"27","lat":37.6,"lon":-122.29,"disp":100.0}]}],
        "taxiways":[{"width":20.0,"pts":[[-122.305,37.601],[-122.295,37.601]]}],
        "aprons":[{"pts":[[-122.302,37.602],[-122.298,37.602],[-122.298,37.603],[-122.302,37.603]],"tris":[0,1,2,0,2,3]}],
        "buildings":[{"kind":"terminal","height":15.0,"pts":[[-122.301,37.6035],[-122.299,37.6035],[-122.299,37.604],[-122.301,37.604]],"tris":[0,1,2,0,2,3]}]}]}"#;

    fn set() -> AirportSet {
        AirportSet::parse(SAMPLE.as_bytes()).unwrap()
    }

    #[test]
    fn parses_and_measures_runways() {
        let s = set();
        let ap = &s.list[0];
        assert_eq!(ap.ident, "KTST");
        let r = &ap.runways[0];
        // 0.02° of longitude at 37.6°N is about 1.76 km
        assert!((r.length - 1763.0).abs() < 10.0, "{}", r.length);
        assert!(r.dir(0).x > 0.99 && r.dir(1).x < -0.99);
    }

    #[test]
    fn pavement_and_flattening() {
        let s = set();
        assert_eq!(s.pavement(37.6, -122.30), Some((0, Pave::Runway)));
        assert_eq!(s.pavement(37.601, -122.297), Some((0, Pave::Taxiway)));
        assert_eq!(s.pavement(37.6025, -122.300), Some((0, Pave::Apron)));
        assert_eq!(s.pavement(37.6037, -122.300), None); // the terminal is not pavement
        assert_eq!(s.pavement(37.62, -122.30), None);
        // under pavement the ground is at field elevation, far away it's untouched
        assert!((s.flatten(37.6, -122.30, 40.0) - 5.0).abs() < 1e-9);
        assert_eq!(s.flatten(37.65, -122.30, 40.0), 40.0);
        // a cut blends back over a couple of hundred metres; an embankment much sooner
        let m_lat = geo::metres_per_deg(37.6).1;
        let lat_out = 37.6 - (22.5 + PAD + 60.0) / m_lat;
        let cut = s.flatten(lat_out, -122.30, 40.0);
        assert!(cut > 5.0 && cut < 40.0, "{cut}");
        assert_eq!(s.flatten(lat_out, -122.30, 0.0), 0.0);
    }

    #[test]
    fn nearest_end_follows_heading() {
        let s = set();
        let ap = &s.list[0];
        assert_eq!(ap.nearest_end(DVec2::ZERO, 90.0), Some((0, 0)));
        assert_eq!(ap.nearest_end(DVec2::ZERO, 270.0), Some((0, 1)));
    }

    #[test]
    fn meshes_are_well_formed() {
        let s = set();
        let m = build(&s.list[0]);
        for b in [&m.asphalt, &m.runway, &m.concrete, &m.white, &m.yellow, &m.buildings] {
            assert!(!b.idx.is_empty());
            assert_eq!(b.pos.len(), b.nrm.len());
            assert_eq!(b.pos.len(), b.col.len());
            assert_eq!(b.pos.len(), b.uv.len());
            assert!(b.idx.iter().all(|&i| (i as usize) < b.pos.len()));
            assert!(b.pos.iter().all(|p| p.iter().all(|v| v.is_finite() && v.abs() < 5000.0)));
        }
        // flat pieces face up: their normals point away from the Earth's centre like the centre's own up
        let up = geo::enu(37.6, -122.3).2.as_vec3();
        for a in [&m.asphalt, &m.runway] {
            assert!(a.nrm.iter().all(|n| Vec3::from(*n).dot(up) > 0.999));
            // and wind counter-clockwise seen from above, so they're front faces
            for t in a.idx.chunks(3) {
                let [p0, p1, p2] = [t[0], t[1], t[2]].map(|i| Vec3::from(a.pos[i as usize]));
                let n = (p1 - p0).cross(p2 - p0);
                if n.length() > 1e-3 {
                    assert!(n.dot(up) > 0.0);
                }
            }
        }
    }

    #[test]
    fn untagged_taxiways_follow_the_runway_width() {
        let json = |runway_w: f64, taxi_w: f64| {
            format!(
                r#"{{"format":1,"airports":[{{"ident":"KTST","name":"T","lat":37.6,"lon":-122.3,"elev":5.0,
                "runways":[{{"width":{runway_w},"ends":[{{"ident":"09","lat":37.6,"lon":-122.31}},{{"ident":"27","lat":37.6,"lon":-122.29}}]}}],
                "taxiways":[{{"width":{taxi_w},"pts":[[-122.305,37.601],[-122.295,37.601]]}}]}}]}}"#
            )
        };
        let w = |runway_w: f64, taxi_w: f64| AirportSet::parse(json(runway_w, taxi_w).as_bytes()).unwrap().list[0].taxiways[0].width;
        assert_eq!(w(61.0, UNTAGGED_TAXIWAY_W), 23.0, "an airline field keeps wide-body taxiways");
        assert_eq!(w(30.0, UNTAGGED_TAXIWAY_W), 15.0);
        assert_eq!(w(15.0, UNTAGGED_TAXIWAY_W), MIN_TAXIWAY_W, "a small field gets narrow ones");
        assert_eq!(w(15.0, 12.0), 12.0, "a mapped width is kept");
    }

    #[test]
    fn parking_footprint_avoids_buildings() {
        let s = set();
        let ap = &s.list[0];
        // the apron is between 37.602 and 37.603, the terminal just north of it from 37.6035
        let apron = ap.local(37.6025, -122.300);
        assert!(ap.footprint_clear(apron, DVec2::X, 9.0, 6.4));
        // a long aircraft facing north from the apron's edge reaches into the terminal (55 m away)
        let edge = ap.local(37.60295, -122.300);
        assert!(ap.footprint_clear(edge, DVec2::Y, 40.0, 6.4));
        assert!(!ap.footprint_clear(edge, DVec2::Y, 70.0, 6.4), "nose in the terminal");
        assert!(!ap.footprint_clear(ap.local(37.62, -122.30), DVec2::Y, 9.0, 6.4), "off the pavement");
    }

    #[test]
    fn wear_textures_tile_and_average_near_their_base() {
        for (w, lo, hi) in [(asphalt_wear(1), 0.6, 0.95), (concrete_wear(2), 0.6, 0.95), (runway_wear(3), 0.55, 0.95), (paint_wear(4), 0.7, 1.0)] {
            let n = w.n;
            assert!(w.v.iter().all(|v| v.is_finite()));
            let (px, mean) = w.finish();
            assert_eq!(px.len(), n * n * 4);
            assert!(mean > lo && mean < hi, "{mean}");
        }
        // the noise wraps: the column past the right edge matches the left edge
        let n = 64;
        for y in 0..n {
            assert!((Wear::noise(n, 4, 7, 0, y) - Wear::noise(n, 4, 7, n, y)).abs() < 1e-6);
            assert!((Wear::noise2(n, 16, 3, 7, y, 0) - Wear::noise2(n, 16, 3, 7, y, n)).abs() < 1e-6);
        }
    }
}
