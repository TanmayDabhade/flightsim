//! Airfields: runways, taxiways, aprons, stands and buildings, laid out by bases.rs. This module flattens the
//! terrain under and around the pavement (tile meshes and ground queries both go through `AirportSet::flatten`),
//! answers "what pavement is under this point", and builds the 3-D meshes: asphalt, concrete, paint and extruded
//! buildings.
//!
//! Each airport works in its own flat metric frame around its reference point (x east, y north, metres).
//! Meshes are converted back through latitude/longitude onto the ellipsoid, so long runways follow the curve.

use std::sync::Arc;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::light::NotShadowCaster;
use bevy::math::{DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use serde::Deserialize;

use crate::geo;
use crate::origin::EcefAnchor;
use crate::pavement::{self, Finish, PavementMaterial};

/// Pavement surfaces sit this far above the airport elevation (terrain under them is flattened to it).
const APRON_H: f64 = 0.20;
const TAXIWAY_H: f64 = 0.25;
const RUNWAY_H: f64 = 0.30;
const PAINT_UP: f64 = 0.05;
/// What the wheels roll on, wherever there's pavement.
pub const PAVE_H: f64 = RUNWAY_H;
/// Terrain within `PAD` of pavement or buildings is exactly at field elevation; beyond that it blends back to
/// the real heights over `CUT_BLEND` where the field is cut into higher ground, and over the shorter
/// `RAISE_BLEND` where it sits on an embankment (so the sea isn't lifted far around coastal fields).
const PAD: f64 = 20.0;
const CUT_BLEND: f64 = 200.0;
const RAISE_BLEND: f64 = 45.0;
const REACH: f64 = PAD + CUT_BLEND;
const CELL: f64 = 64.0;
/// Long edges are split so flat pieces follow the Earth's curve (a 3.6 km chord sags 25 cm).
const MAX_PIECE: f64 = 100.0;

/* ---------- layout ---------- */

#[cfg(test)]
#[derive(Deserialize)]
struct FileJson {
    format: u32,
    airports: Vec<AirportJson>,
}

#[derive(Deserialize)]
pub struct AirportJson {
    pub ident: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub elev: f64,
    pub runways: Vec<RunwayJson>,
    #[serde(default)]
    pub taxiways: Vec<TaxiwayJson>,
    #[serde(default)]
    pub aprons: Vec<PolyJson>,
    #[serde(default)]
    pub buildings: Vec<BuildingJson>,
    #[serde(default)]
    pub stands: Vec<StandJson>,
    /// Roads, car parks and forecourts.
    #[serde(default)]
    pub yards: Vec<PolyJson>,
    #[serde(default)]
    pub props: Vec<PropJson>,
}

/// A vehicle, floodlight or windsock; `dir` is the way it faces, metres east and north.
#[derive(Deserialize)]
pub struct PropJson {
    pub kind: String,
    pub lat: f64,
    pub lon: f64,
    pub dir: [f64; 2],
}

#[derive(Deserialize)]
pub struct StandJson {
    #[serde(rename = "ref", default)]
    pub id: String,
    pub lat: f64,
    pub lon: f64,
}

#[derive(Deserialize)]
pub struct RunwayJson {
    pub width: f64,
    pub ends: [EndJson; 2],
}

#[derive(Deserialize)]
pub struct EndJson {
    pub ident: String,
    pub lat: f64,
    pub lon: f64,
    #[serde(default)]
    pub disp: f64,
}

#[derive(Deserialize)]
pub struct TaxiwayJson {
    pub width: f64,
    pub pts: Vec<[f64; 2]>,
}

#[derive(Deserialize)]
pub struct PolyJson {
    pub pts: Vec<[f64; 2]>,
    pub tris: Vec<u32>,
}

#[derive(Deserialize)]
pub struct BuildingJson {
    pub kind: String,
    pub height: f64,
    pub pts: Vec<[f64; 2]>,
    pub tris: Vec<u32>,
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
    Shelter,
    Bunker,
    Depot,
    Barracks,
    Tank,
    Radar,
    Office,
    Garage,
    Other,
}

#[derive(Clone, Debug)]
pub struct Prop {
    pub kind: String,
    pub pos: DVec2,
    pub dir: DVec2,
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
    pub yards: Vec<Poly>,
    pub props: Vec<Prop>,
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
        let taxiways: Vec<Taxiway> = j
            .taxiways
            .iter()
            .map(|t| Taxiway { width: t.width, pts: ring(&t.pts) })
            .filter(|t| t.pts.len() >= 2)
            .collect();
        let valid = |p: &Poly| p.ring.len() >= 3 && !p.tris.is_empty() && p.tris.iter().all(|&i| (i as usize) < p.ring.len());
        let aprons: Vec<Poly> = j.aprons.iter().map(|a| Poly { ring: ring(&a.pts), tris: a.tris.clone() }).filter(valid).collect();
        let yards: Vec<Poly> = j.yards.iter().map(|a| Poly { ring: ring(&a.pts), tris: a.tris.clone() }).filter(valid).collect();
        let props: Vec<Prop> = j
            .props
            .iter()
            .map(|p| Prop { kind: p.kind.clone(), pos: local(p.lon, p.lat), dir: DVec2::from(p.dir).normalize_or(DVec2::Y) })
            .collect();
        let buildings: Vec<Building> = j
            .buildings
            .iter()
            .map(|b| Building {
                kind: match b.kind.as_str() {
                    "terminal" => Kind::Terminal,
                    "hangar" => Kind::Hangar,
                    "tower" => Kind::Tower,
                    "shelter" => Kind::Shelter,
                    "bunker" => Kind::Bunker,
                    "depot" => Kind::Depot,
                    "barracks" => Kind::Barracks,
                    "tank" => Kind::Tank,
                    "radar" => Kind::Radar,
                    "office" => Kind::Office,
                    "garage" => Kind::Garage,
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
        for a in aprons.iter().chain(&yards) {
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
            yards,
            props,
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

    /// The runway containing a point: (runway index).
    pub fn runway_at(&self, p: DVec2) -> Option<usize> {
        self.runways.iter().position(|r| r.contains(p))
    }

    /// The default departure: the longest runway, from the end that takes off most nearly into the
    /// prevailing westerly wind.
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
    pub fn from_json(airports: Vec<AirportJson>) -> Self {
        Self { list: airports.into_iter().map(Airport::from_json).filter(|a| !a.runways.is_empty()).collect() }
    }

    /// Small airfields written out by hand, for tests.
    #[cfg(test)]
    pub fn parse(bytes: &[u8]) -> Result<Self, String> {
        let f: FileJson = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
        if f.format != 1 {
            return Err(format!("airports file is format {}, expected 1", f.format));
        }
        Ok(Self::from_json(f.airports))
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
    /// Linear RGB; alpha carries how much tyre rubber lies there (0..1), which the pavement shader streaks.
    col: Vec<[f32; 4]>,
    /// Airport-frame metres (x east, y north): the pavement shader's texture coordinates.
    uv: Vec<[f32; 2]>,
    /// Lane coordinates for wear: x metres along the strip, y across it from -1 (left edge) to 1; `NO_LANE`
    /// off any strip.
    lane: Vec<[f32; 2]>,
    idx: Vec<u32>,
}

/// What a building face is made of, for the building finish in pavement.wgsl (the numbers are shared with it).
/// Those faces use the buffer differently: `uv` is metres along the face and up it, `lane` is this number and the
/// face's width, and the colour's alpha is the height its pattern fills.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Skin {
    Plain = 0,
    Sheet = 1,
    Office = 2,
    Brick = 3,
    HangarDoor = 4,
    SheetRoof = 5,
    Glass = 6,
    Concrete = 7,
    Earth = 8,
    Tiles = 9,
    FlatRoof = 10,
    Steel = 11,
    RollerDoors = 12,
    Cab = 13,
    Mouth = 14,
}

/// Colour, material and pattern height of a face.
type Look = ([f32; 4], Skin, f64);

/// `Buf::lane` for surfaces that are not a strip (aprons, roofs): far outside any lane.
const NO_LANE: [f32; 2] = [0.0, 9.0];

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

    fn vert(&self, b: &mut Buf, p: DVec2, h: f64, n: DVec3, c: [f32; 4]) -> u32 {
        self.vert_lane(b, p, h, n, c, NO_LANE)
    }

    fn vert_lane(&self, b: &mut Buf, p: DVec2, h: f64, n: DVec3, c: [f32; 4], lane: [f32; 2]) -> u32 {
        b.pos.push((self.ap.ecef(p, self.ap.elev + h) - self.center).as_vec3().to_array());
        b.nrm.push(n.as_vec3().to_array());
        b.col.push(c);
        b.uv.push([p.x as f32, p.y as f32]);
        b.lane.push(lane);
        b.pos.len() as u32 - 1
    }

    /// A corner of a building face, `uv` metres along and up it.
    fn vert_skin(&self, b: &mut Buf, (p, h): (DVec2, f64), n: DVec3, (c, skin, top): Look, uv: DVec2, width: f64) -> u32 {
        let i = self.vert_lane(b, p, h, n, [c[0], c[1], c[2], top as f32], [skin as u8 as f32, width as f32]);
        b.uv[i as usize] = uv.as_vec2().to_array();
        i
    }

    /// A flat quad at height `h`, any winding (it's made counter-clockwise from above); `lane` gives each
    /// corner's lane coordinates.
    fn quad(&self, b: &mut Buf, mut q: [DVec2; 4], h: f64, c: [f32; 4], lane: impl Fn(DVec2) -> [f32; 2]) {
        if cross(q[2] - q[0], q[3] - q[1]) < 0.0 {
            q.reverse();
        }
        let i: Vec<u32> = q.iter().map(|p| self.vert_lane(b, *p, h, self.up(*p), c, lane(*p))).collect();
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
        let rn = DVec2::new(d.y, -d.x);
        let lane = |p: DVec2| [(p - a).dot(d) as f32, ((p - a).dot(rn) / hw) as f32];
        for k in 0..n {
            let p0 = a + d * (len * k as f64 / n as f64);
            let p1 = a + d * (len * (k + 1) as f64 / n as f64);
            self.quad(b, [p0 - r, p1 - r, p1 + r, p0 + r], h, c, &lane);
        }
    }

    fn disc(&self, b: &mut Buf, p: DVec2, r: f64, h: f64, c: [f32; 4]) {
        let n = self.up(p);
        let mid = self.vert(b, p, h, n, c);
        let k = 10;
        let first = b.pos.len() as u32;
        for i in 0..k {
            let a = std::f64::consts::TAU * i as f64 / k as f64;
            self.vert(b, p + DVec2::new(a.cos(), a.sin()) * r, h, n, c);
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

    /// Upright walls round a counter-clockwise ring; `look` says what edge number `i` is made of.
    fn walls(&self, b: &mut Buf, ring: &[DVec2], h0: f64, h1: f64, look: impl Fn(usize) -> Look) {
        let n = ring.len();
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            let e = q - p;
            let len = e.length();
            if len < 1e-3 {
                continue;
            }
            self.facet(b, &[(p, h0), (q, h0), (q, h1), (p, h1)], DVec3::new(e.y, -e.x, 0.0), look(i), |at, h| DVec2::new((at - p).dot(e) / len, h), len);
        }
    }

    /// A flat convex face, its corners in either order: `n` is the way it faces, as metres east, north and up, and
    /// `uv` gives a corner's place in the face's pattern.
    fn facet(&self, b: &mut Buf, pts: &[(DVec2, f64)], n: DVec3, look: Look, uv: impl Fn(DVec2, f64) -> DVec2, width: f64) {
        let (lat, lon) = self.ap.geo_of(pts[0].0);
        let (east, north, up) = geo::enu(lat, lon);
        let n = (east * n.x + north * n.y + up * n.z).normalize();
        let mut i: Vec<u32> = pts.iter().map(|&(p, h)| self.vert_skin(b, (p, h), n, look, uv(p, h), width)).collect();
        // the lighting takes a face's front from its winding, so it has to agree with the normal
        let at = |i: u32| Vec3::from(b.pos[i as usize]);
        let area: Vec3 = (1..i.len() - 1).map(|k| (at(i[k]) - at(i[0])).cross(at(i[k + 1]) - at(i[0]))).sum();
        if area.dot(n.as_vec3()) < 0.0 {
            i.reverse();
        }
        for k in 1..i.len() - 1 {
            b.idx.extend_from_slice(&[i[0], i[k], i[k + 1]]);
        }
    }

    /// A flat roof over a convex ring.
    fn lid(&self, b: &mut Buf, ring: &[DVec2], h: f64, look: Look) {
        let pts: Vec<(DVec2, f64)> = ring.iter().map(|p| (*p, h)).collect();
        self.facet(b, &pts, DVec3::Z, look, |p, _| p - ring[0], ring[0].distance(ring[1]));
    }

    /// A rounded or ridged roof over a four-sided ring, from `h0` at the eaves to `h1` along the middle. Edge `front`
    /// of the ring and the one opposite are its closed ends.
    #[allow(clippy::too_many_arguments)]
    fn vault(&self, b: &mut Buf, ring: &[DVec2], front: usize, h0: f64, h1: f64, pieces: usize, ends: [Look; 2], roof: Look) {
        // o -> x is across the roof, o -> y along it
        let o = ring[front];
        let (x, y) = (ring[(front + 1) % 4] - o, ring[(front + 3) % 4] - o);
        let (across, along) = (x.normalize(), y.normalize());
        let edge: Vec<(DVec2, f64)> = (0..=pieces)
            .map(|k| {
                let a = std::f64::consts::PI * k as f64 / pieces as f64;
                (x * (0.5 - 0.5 * a.cos()), h0 + (h1 - h0) * a.sin())
            })
            .collect();
        let mut gone = 0.0; // metres round the curve so far
        for w in edge.windows(2) {
            let ((p, hp), (q, hq)) = (w[0], w[1]);
            let run = (q - p).length();
            let n = across * -(hq - hp);
            let piece = run.hypot(hq - hp);
            let uv = |at: DVec2, _: f64| DVec2::new((at - o).dot(along), gone + ((at - o - p).dot(across) / run).clamp(0.0, 1.0) * piece);
            self.facet(b, &[(o + p, hp), (o + q, hq), (o + q + y, hq), (o + p + y, hp)], DVec3::new(n.x, n.y, run), roof, uv, y.length());
            gone += piece;
        }
        for (i, (end, out)) in [(DVec2::ZERO, -along), (y, along)].into_iter().enumerate() {
            let pts: Vec<(DVec2, f64)> = edge.iter().map(|(p, h)| (o + *p + end, *h)).collect();
            self.facet(b, &pts, DVec3::new(out.x, out.y, 0.0), ends[i], |at, h| DVec2::new((at - o).dot(across), h), x.length());
        }
    }

    /// Half a ball over a round ring.
    fn dome(&self, b: &mut Buf, ring: &[DVec2], h0: f64, h1: f64, look: Look) {
        let mid = ring.iter().sum::<DVec2>() / ring.len() as f64;
        let n = ring.len();
        const STEPS: usize = 4;
        let at = |i: usize, k: usize| {
            let (sin, cos) = (std::f64::consts::FRAC_PI_2 * k as f64 / STEPS as f64).sin_cos();
            (mid + (ring[i % n] - mid) * cos, h0 + (h1 - h0) * sin)
        };
        for i in 0..n {
            for k in 0..STEPS {
                let q = [at(i, k), at(i + 1, k), at(i + 1, k + 1), at(i, k + 1)];
                let a = std::f64::consts::FRAC_PI_2 * (k as f64 + 0.5) / STEPS as f64;
                let out = ((q[0].0 + q[1].0) * 0.5 - mid).normalize() * a.cos();
                self.facet(b, &q, DVec3::new(out.x, out.y, a.sin()), look, |p, _| p - mid, 1.0);
            }
        }
    }

    /// A box standing at `f`: `s` along it, `t` to its right, `h` up.
    fn cuboid(&self, b: &mut Buf, f: &Frame, s: (f64, f64), t: (f64, f64), h: (f64, f64), look: Look) {
        let ring = [f.at(s.0, t.1), f.at(s.1, t.1), f.at(s.1, t.0), f.at(s.0, t.0)];
        self.walls(b, &ring, h.0, h.1, |_| look);
        self.lid(b, &ring, h.1, look);
    }
}

/// Which edge of a building's footprint faces the pavement: where its doors go.
fn front(ap: &Airport, ring: &[DVec2]) -> usize {
    let gap = |i: usize| {
        let mid = (ring[i] + ring[(i + 1) % ring.len()]) * 0.5;
        ap.aprons.iter().chain(&ap.yards).map(|a| if point_in(mid, &a.ring) { 0.0 } else { ring_gap(mid, &a.ring) }).fold(f64::MAX, f64::min)
    };
    (0..ring.len()).min_by(|a, b| gap(*a).total_cmp(&gap(*b))).unwrap_or(0)
}

fn ring_gap(p: DVec2, ring: &[DVec2]) -> f64 {
    (0..ring.len()).map(|i| seg_dist(p, ring[i], ring[(i + 1) % ring.len()])).fold(f64::MAX, f64::min)
}

/// One building: walls, doors, windows and roof to suit its kind. `v` varies its tone.
fn building(put: &Put, b: &mut Buf, bd: &Building, v: f32) {
    let (wall, roof) = match bd.kind {
        Kind::Terminal => (rgb(0.80, 0.81, 0.82), rgb(0.62, 0.63, 0.64)),
        Kind::Hangar => (rgb(0.70, 0.73, 0.75), rgb(0.55, 0.59, 0.62)),
        Kind::Tower => (rgb(0.80, 0.79, 0.75), rgb(0.32, 0.35, 0.38)),
        Kind::Shelter => (rgb(0.52, 0.52, 0.46), rgb(0.47, 0.49, 0.41)),
        Kind::Bunker => (rgb(0.55, 0.54, 0.49), rgb(0.33, 0.40, 0.22)), // earth and grass on top
        Kind::Depot => (rgb(0.68, 0.64, 0.55), rgb(0.45, 0.48, 0.47)),
        Kind::Barracks => (rgb(0.62, 0.42, 0.32), rgb(0.42, 0.27, 0.22)),
        Kind::Tank => (rgb(0.86, 0.86, 0.84), rgb(0.76, 0.77, 0.77)),
        Kind::Radar => (rgb(0.62, 0.62, 0.60), rgb(0.93, 0.93, 0.92)),
        Kind::Office => (rgb(0.80, 0.76, 0.68), rgb(0.48, 0.48, 0.47)),
        Kind::Garage => (rgb(0.66, 0.30, 0.25), rgb(0.48, 0.48, 0.47)),
        Kind::Other => (rgb(0.70, 0.66, 0.60), rgb(0.42, 0.42, 0.42)),
    };
    let (wall, roof) = (shade(wall, v), shade(roof, v));
    let (ring, h) = (&bd.poly.ring[..], bd.height);
    let (door, four) = (front(put.ap, ring), ring.len() == 4);
    // walls to `upright` of the height, then a roof curved in `pieces` (2 is a plain ridge) from the doors to the back
    let arched = |b: &mut Buf, upright: f64, pieces: usize, front: usize, face: Skin, side: Skin, top: Skin| {
        let of = |s: Skin| (wall, s, h);
        put.walls(b, ring, -1.5, h * upright, |i| of(if i == front { face } else { side }));
        put.vault(b, ring, front, h * upright, h, pieces, [of(face), of(side)], (roof, top, h));
    };
    let gable = if four && ring[0].distance(ring[1]) < ring[1].distance(ring[2]) { 0 } else { 1 };
    match bd.kind {
        Kind::Hangar if four => arched(b, 0.62, 10, door, Skin::HangarDoor, Skin::Sheet, Skin::SheetRoof),
        Kind::Shelter if four => arched(b, 0.25, 8, door, Skin::Mouth, Skin::Concrete, Skin::Concrete),
        Kind::Bunker if four => arched(b, 0.25, 8, door, Skin::Mouth, Skin::Concrete, Skin::Earth),
        Kind::Barracks if four => arched(b, 0.7, 2, gable, Skin::Brick, Skin::Brick, Skin::Tiles),
        Kind::Depot if four => {
            put.walls(b, ring, -1.5, h * 0.7, |i| (wall, if i % 2 == gable { Skin::Sheet } else { Skin::RollerDoors }, h * 0.7));
            put.vault(b, ring, gable, h * 0.7, h, 2, [(wall, Skin::Sheet, h); 2], (roof, Skin::SheetRoof, h));
        }
        Kind::Radar => {
            put.walls(b, ring, -1.5, h * 0.4, |_| (wall, Skin::Concrete, h));
            put.dome(b, ring, h * 0.4, h, (roof, Skin::Plain, h));
        }
        Kind::Tank => {
            put.walls(b, ring, -1.5, h, |_| (wall, Skin::Steel, h));
            put.lid(b, ring, h, (roof, Skin::Plain, h));
        }
        Kind::Tower => {
            // a shaft, a wider room of slanted glass on top, a flat hat and an aerial
            let mid = ring.iter().sum::<DVec2>() / ring.len() as f64;
            let grown = |k: f64| (0..8).map(|i| (i as f64 + 0.5) * std::f64::consts::TAU / 8.0).map(|a| mid + DVec2::new(a.cos(), a.sin()) * k).collect::<Vec<_>>();
            put.walls(b, ring, -1.5, h * 0.78, |_| (wall, Skin::Concrete, h));
            let deck = grown(9.0);
            put.walls(b, &deck, h * 0.76, h * 0.8, |_| (wall, Skin::Plain, h));
            put.lid(b, &deck, h * 0.8, (roof, Skin::Plain, h));
            put.walls(b, &grown(7.4), h * 0.8, h * 0.95, |_| (roof, Skin::Cab, h));
            let hat = grown(8.4);
            put.walls(b, &hat, h * 0.95, h, |_| (wall, Skin::Plain, h));
            put.lid(b, &hat, h, (roof, Skin::Plain, h));
            let f = Frame { o: mid, dir: DVec2::Y, right: DVec2::X };
            put.cuboid(b, &f, (-0.15, 0.15), (-0.15, 0.15), (h, h + 7.0), (roof, Skin::Plain, h));
        }
        _ => {
            let (face, side) = match bd.kind {
                Kind::Terminal => (Skin::Glass, Skin::Glass),
                Kind::Garage => (Skin::RollerDoors, Skin::Plain),
                _ => (Skin::Office, Skin::Office),
            };
            // the walls stand a little proud of the roof
            put.walls(b, ring, -1.5, h, |i| (wall, if i == door { face } else { side }, h));
            put.lid(b, ring, h - 0.6, (roof, Skin::FlatRoof, h));
            if four {
                // plant on the roof
                let (x, y) = (ring[1] - ring[0], ring[3] - ring[0]);
                let f = Frame { o: ring[0], dir: x.normalize(), right: y.normalize() };
                let (lx, ly) = (x.length(), y.length());
                let n = (lx.max(ly) / 25.0).ceil() as usize;
                for i in 0..n {
                    let k = (i as f64 + 0.4) / n as f64;
                    let (s, t) = if lx > ly { (lx * k, ly * 0.55) } else { (lx * 0.45, ly * k) };
                    put.cuboid(b, &f, (s - 2.0, s + 2.0), (t - 1.3, t + 1.3), (h - 0.6, h + 1.3), (shade(rgb(0.70, 0.71, 0.71), v), Skin::Sheet, 2.0));
                }
            }
        }
    }
}

/// One vehicle, floodlight or windsock, built from boxes. `i` picks its colour.
fn prop(put: &Put, b: &mut Buf, p: &Prop, i: usize) {
    let f = Frame { o: p.pos, dir: p.dir, right: DVec2::new(p.dir.y, -p.dir.x) };
    let g = PAVE_H - 0.1;
    let mut part = |s: (f64, f64), half: f64, h: (f64, f64), c: [f32; 4]| put.cuboid(b, &f, s, (-half, half), (g + h.0, g + h.1), (c, Skin::Plain, 1.0));
    // each side paints its lorries its own way
    let livery = match put.ap.ident.as_bytes().first() {
        Some(b'B') => rgb(0.42, 0.45, 0.36),
        Some(b'R') => rgb(0.27, 0.34, 0.22),
        _ => rgb(0.80, 0.80, 0.78),
    };
    let (yellow, dark, glass, steel) = (rgb(0.86, 0.66, 0.12), rgb(0.07, 0.07, 0.07), rgb(0.10, 0.14, 0.18), rgb(0.62, 0.63, 0.64));
    // axles: a dark block right across, seen as a wheel on each side
    let axles: &[f64] = match p.kind.as_str() {
        "fuel" => &[-3.8, -2.6, 3.4],
        "truck" | "fire" => &[-2.9, -1.7, 2.6],
        "bus" => &[-3.4, 3.4],
        "car" | "van" => &[-1.4, 1.4],
        "tug" | "loader" => &[-1.3, 1.3],
        "stairs" => &[-2.0, 2.0],
        "cart" | "power" => &[-0.8, 0.8],
        _ => &[],
    };
    let half = match p.kind.as_str() {
        "fuel" | "truck" | "fire" | "bus" => 1.25,
        "stairs" => 1.0,
        _ => 0.9,
    };
    for a in axles {
        let r = if half > 1.1 { 0.5 } else { 0.33 };
        part((a - r, a + r), half + 0.02, (0.0, r * 2.0), dark);
    }
    match p.kind.as_str() {
        "fuel" => {
            part((-5.0, 5.0), 1.1, (0.6, 0.95), dark);
            part((3.0, 5.0), 1.2, (0.7, 2.7), livery);
            part((3.6, 5.03), 1.1, (1.75, 2.45), glass);
            part((-5.0, 2.7), 1.2, (1.05, 2.5), livery);
            part((-4.9, 2.6), 0.8, (2.5, 2.85), livery);
            part((-5.02, 2.72), 1.22, (1.65, 1.85), yellow);
        }
        "truck" => {
            part((-4.0, 4.0), 1.1, (0.6, 0.95), dark);
            part((2.0, 4.0), 1.2, (0.7, 2.5), livery);
            part((2.6, 4.03), 1.1, (1.6, 2.25), glass);
            part((-4.0, 1.8), 1.25, (1.0, 3.0), shade(livery, 0.8));
        }
        "fire" => {
            let red = rgb(0.72, 0.09, 0.07);
            part((-4.2, 4.2), 1.25, (0.6, 2.4), red);
            part((2.4, 4.23), 1.15, (1.6, 2.3), glass);
            part((-4.22, 4.22), 1.27, (1.05, 1.25), rgb(0.92, 0.92, 0.90));
            part((-3.6, 1.8), 0.5, (2.4, 2.75), steel);
            part((2.6, 3.0), 0.8, (2.4, 2.6), rgb(0.15, 0.30, 0.85));
        }
        "bus" => {
            part((-5.5, 5.5), 1.25, (0.45, 2.9), rgb(0.88, 0.88, 0.86));
            part((-5.3, 5.53), 1.27, (1.5, 2.4), glass);
        }
        "car" | "van" => {
            const PAINT: [[f32; 3]; 6] = [[0.75, 0.76, 0.77], [0.12, 0.13, 0.15], [0.45, 0.08, 0.08], [0.13, 0.22, 0.42], [0.88, 0.88, 0.86], [0.38, 0.40, 0.41]];
            let c = PAINT[i * 7 % 6];
            let c = rgb(c[0], c[1], c[2]);
            if p.kind == "car" {
                part((-2.2, 2.2), 0.9, (0.3, 0.95), c);
                part((-1.5, 0.9), 0.78, (0.95, 1.4), glass);
                part((-1.2, 0.5), 0.76, (1.4, 1.45), c);
            } else {
                let c = if i % 2 == 0 { livery } else { rgb(0.88, 0.88, 0.86) };
                part((-2.5, 2.5), 0.95, (0.35, 1.2), c);
                part((-2.5, 1.7), 0.95, (1.2, 2.1), c);
                part((0.6, 1.75), 0.97, (1.25, 1.85), glass);
            }
        }
        "tug" => {
            part((-1.9, 1.9), 0.95, (0.35, 1.05), yellow);
            part((-0.9, 0.3), 0.7, (1.05, 1.2), dark);
            part((-1.6, -0.9), 0.8, (1.05, 1.75), yellow);
        }
        "loader" => {
            part((-2.1, 2.1), 0.85, (0.35, 0.95), livery);
            part((-2.0, -0.9), 0.8, (0.95, 1.8), livery);
            part((-0.6, 3.0), 0.35, (1.0, 1.2), steel);
            part((0.4, 3.0), 0.18, (1.2, 1.5), rgb(0.85, 0.86, 0.84));
        }
        "power" => {
            part((-1.3, 1.3), 0.85, (0.35, 1.55), yellow);
            part((-1.32, -0.4), 0.87, (0.7, 1.3), dark);
        }
        "cart" => {
            part((-1.6, 1.6), 0.8, (0.45, 0.6), steel);
            part((-1.4, 1.3), 0.7, (0.6, 1.2), shade(livery, 0.9));
        }
        "stairs" => {
            part((-2.8, 2.8), 0.95, (0.4, 0.7), yellow);
            for k in 0..6 {
                let s = -2.4 + k as f64 * 0.8;
                part((s, s + 0.8), 0.7, (0.7, 1.0 + k as f64 * 0.45), steel);
            }
        }
        "light" => {
            part((-0.18, 0.18), 0.18, (-1.0, 18.0), steel);
            part((-0.1, 0.5), 1.8, (17.4, 18.4), dark);
            part((0.5, 0.56), 1.7, (17.5, 18.3), rgb(0.97, 0.96, 0.90));
        }
        "sock" => {
            part((-0.08, 0.08), 0.08, (-1.0, 6.0), rgb(0.90, 0.90, 0.88));
            for k in 0..5 {
                let (s, r) = (0.1 + k as f64 * 0.7, 0.42 - k as f64 * 0.05);
                let c = if k % 2 == 0 { rgb(0.90, 0.35, 0.05) } else { rgb(0.92, 0.92, 0.90) };
                part((s, s + 0.7), r, (5.5 - r - k as f64 * 0.12, 5.5 + r - k as f64 * 0.12), c);
            }
        }
        _ => {}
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
    concrete: Buf,
    white: Buf,
    yellow: Buf,
    buildings: Buf,
    props: Buf,
    center: DVec3,
}

fn build(ap: &Airport) -> Meshes {
    let center = ap.ecef(DVec2::ZERO, ap.elev);
    let put = Put { ap, center };
    let mut m = Meshes { asphalt: Buf::default(), concrete: Buf::default(), white: Buf::default(), yellow: Buf::default(), buildings: Buf::default(), props: Buf::default(), center };
    let asphalt = rgb(0.23, 0.23, 0.24);
    let mut taxi = rgb(0.27, 0.27, 0.27);
    taxi[3] = 0.15; // a little rubber along taxiway centrelines (alpha is rubber to the pavement shader)
    let white = rgb(0.86, 0.86, 0.84);
    let yellow = rgb(0.85, 0.66, 0.12);

    for a in &ap.aprons {
        put.poly(&mut m.concrete, a, APRON_H, rgb(0.50, 0.50, 0.48));
    }
    for y in &ap.yards {
        put.poly(&mut m.asphalt, y, APRON_H - 0.03, rgb(0.30, 0.30, 0.30));
    }
    // the line that leads on to each stand from the taxiway, and a bar where the nose wheel stops
    for st in &ap.stands {
        let on = |w: &[DVec2]| {
            let ab = w[1] - w[0];
            w[0] + ab * ((st.pos - w[0]).dot(ab) / ab.length_squared().max(1e-9)).clamp(0.0, 1.0)
        };
        let from = ap.taxiways.iter().flat_map(|t| t.pts.windows(2)).map(on).min_by(|a, b| a.distance(st.pos).total_cmp(&b.distance(st.pos)));
        if let Some(from) = from.filter(|f| f.distance(st.pos) > 5.0) {
            let d = (st.pos - from).normalize();
            let r = DVec2::new(d.y, -d.x);
            let h = TAXIWAY_H + PAINT_UP - 0.015;
            put.band(&mut m.yellow, from, st.pos, 0.15, h, yellow);
            put.band(&mut m.yellow, st.pos - r * 2.0, st.pos + r * 2.0, 0.2, h, yellow);
        }
    }
    for (i, t) in ap.taxiways.iter().enumerate() {
        let hw = t.width * 0.5;
        // a few millimetres between taxiways, so where two cross one is plainly on top instead of both flickering
        let h = TAXIWAY_H + 0.004 * (i % 8) as f64;
        for w in t.pts.windows(2) {
            put.band(&mut m.asphalt, w[0], w[1], hw, h, taxi);
            put.band(&mut m.yellow, w[0], w[1], 0.3, TAXIWAY_H + PAINT_UP - 0.01, yellow);
        }
        for p in &t.pts {
            // under the strips: it only fills the corners between them
            put.disc(&mut m.asphalt, *p, hw, TAXIWAY_H - 0.01, taxi);
        }
    }

    for r in &ap.runways {
        let hw = r.width * 0.5;
        let f = Frame { o: r.ends[0].pos, dir: r.dir(0), right: DVec2::new(r.dir(0).y, -r.dir(0).x) };
        // surface as a grid: rubber from touchdowns darkens the middle of each end's touchdown zone
        let rubber = |s: f64| {
            let near = |x: f64| smoothstep(60.0, 250.0, x) * (1.0 - smoothstep(600.0, 1100.0, x));
            near(s - r.ends[0].disp).max(near(r.length - s - r.ends[1].disp))
        };
        let ts = [-hw, -0.35 * hw, 0.0, 0.35 * hw, hw];
        let n = (r.length / MAX_PIECE).ceil().max(1.0) as usize;
        let base = m.asphalt.pos.len() as u32;
        for k in 0..=n {
            let s = r.length * k as f64 / n as f64;
            for (j, &t) in ts.iter().enumerate() {
                let dark = if (1..=3).contains(&j) { rubber(s) as f32 * if j == 2 { 0.45 } else { 0.3 } } else { 0.0 };
                let p = f.at(s, t);
                let mut c = shade(asphalt, 1.0 - dark * 0.6); // the shader's streaks add the rest
                c[3] = (dark / 0.45).min(1.0);
                put.vert_lane(&mut m.asphalt, p, RUNWAY_H, put.up(p), c, [s as f32, (t / hw) as f32]);
            }
        }
        let cols = ts.len() as u32;
        for k in 0..n as u32 {
            for j in 0..cols - 1 {
                let a = base + k * cols + j;
                let (b2, c, d) = (a + cols, a + 1, a + cols + 1);
                // s grows along `dir` and t to its right, so a -> c -> d -> b2 runs counter-clockwise from above
                m.asphalt.idx.extend_from_slice(&[a, c, d, a, d, b2]);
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
        building(&put, &mut m.buildings, bd, v);
    }
    for (i, p) in ap.props.iter().enumerate() {
        prop(&put, &mut m.props, p, i);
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
        mesh.insert_attribute(Mesh::ATTRIBUTE_UV_1, self.lane);
        mesh.insert_indices(Indices::U32(self.idx));
        mesh
    }
}

/* ---------- plugin ---------- */

pub struct AirportsPlugin;

impl Plugin for AirportsPlugin {
    fn build(&self, app: &mut App) {
        // the models are made when the world loads (boot.rs), not at startup
        let _ = app;
    }
}

/// Build and place every airport's models. Run once, by the loader.
pub fn spawn(
    mut commands: Commands,
    airports: Res<Airports>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut paves: ResMut<Assets<PavementMaterial>>,
) {
    let surface = |rough: f32| StandardMaterial {
        base_color: Color::WHITE,
        perceptual_roughness: rough,
        reflectance: 0.3,
        cull_mode: None,
        ..default()
    };
    let asphalt = paves.add(pavement::material(surface(0.9), Finish::Asphalt));
    let concrete = paves.add(pavement::material(surface(0.85), Finish::Concrete));
    let paint = paves.add(pavement::material(surface(0.6), Finish::Paint));
    let walls = paves.add(pavement::material(StandardMaterial { double_sided: true, ..surface(0.8) }, Finish::Building));
    for ap in &airports.0.list {
        let m = build(ap);
        let center = m.center;
        piece(&mut commands, &mut meshes, m.concrete, &concrete, center, 90_000.0, false);
        piece(&mut commands, &mut meshes, m.asphalt, &asphalt, center, 90_000.0, false);
        piece(&mut commands, &mut meshes, m.white, &paint, center, 12_000.0, false);
        piece(&mut commands, &mut meshes, m.yellow, &paint, center, 4_000.0, false);
        piece(&mut commands, &mut meshes, m.buildings, &walls, center, 50_000.0, true);
        piece(&mut commands, &mut meshes, m.props, &walls, center, 5_000.0, true);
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

/// One of an airport's meshes, anchored at its centre and drawn out to `range` metres.
#[allow(clippy::too_many_arguments)]
fn piece<M: Material>(commands: &mut Commands, meshes: &mut Assets<Mesh>, buf: Buf, mat: &Handle<M>, center: DVec3, range: f32, shadows: bool) {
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
        for b in [&m.asphalt, &m.concrete, &m.white, &m.yellow, &m.buildings] {
            assert!(!b.idx.is_empty());
            assert_eq!(b.pos.len(), b.nrm.len());
            assert_eq!(b.pos.len(), b.col.len());
            assert_eq!(b.pos.len(), b.uv.len());
            assert_eq!(b.pos.len(), b.lane.len());
            assert!(b.idx.iter().all(|&i| (i as usize) < b.pos.len()));
            assert!(b.pos.iter().all(|p| p.iter().all(|v| v.is_finite() && v.abs() < 5000.0)));
        }
        // rubber (vertex alpha) stays in 0..1, and taxiways carry far less than a touchdown zone
        assert!(m.asphalt.col.iter().all(|c| (0.0..=1.0).contains(&c[3])));
        assert!(m.asphalt.col.iter().any(|c| c[3] > 0.9), "the touchdown zones carry rubber");
        assert!(m.asphalt.col.iter().any(|c| (c[3] - 0.15).abs() < 1e-6), "taxiways carry a little");
        // flat pieces face up: their normals point away from the Earth's centre like the centre's own up
        let up = geo::enu(37.6, -122.3).2.as_vec3();
        assert!(m.asphalt.nrm.iter().all(|n| Vec3::from(*n).dot(up) > 0.999));
        // and wind counter-clockwise seen from above, so they're front faces
        let a = &m.asphalt;
        for t in a.idx.chunks(3) {
            let [p0, p1, p2] = [t[0], t[1], t[2]].map(|i| Vec3::from(a.pos[i as usize]));
            let n = (p1 - p0).cross(p2 - p0);
            if n.length() > 1e-3 {
                assert!(n.dot(up) > 0.0);
            }
        }
    }

    #[test]
    fn every_building_is_right_side_out() {
        for ap in &crate::bases::airports().list {
            let b = build(ap).buildings;
            for t in b.idx.chunks(3) {
                let [p, q, r] = [t[0], t[1], t[2]].map(|i| Vec3::from(b.pos[i as usize]));
                let n = (q - p).cross(r - p);
                if n.length() > 1e-2 {
                    assert!(n.normalize().dot(Vec3::from(b.nrm[t[0] as usize])) > 0.9, "{}", ap.ident);
                }
            }
        }
    }
}
