//! A carrier strike group in the Bay east of SFO, for testing deck operations: a Nimitz-class carrier to launch
//! from (catapult 1 on the bow) and land on (four arresting wires across the angled deck), with a cruiser and
//! three destroyers around it. The ships hold still.
//!
//! Each ship is laid out in its own frame: x to starboard, y forward, z up from the waterline, metres. The
//! carrier's flight deck is a surface the wheels roll on, like a runway; everything else on the ships (hulls,
//! the island, superstructures, the jets parked on deck) is solid.

use std::sync::LazyLock;

use bevy::asset::RenderAssetUsages;
use bevy::camera::visibility::VisibilityRange;
use bevy::math::{DQuat, DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::craft::{Anim, Pose, HALF_LEN, HALF_SPAN};
use crate::geo;
use crate::jet::{spawn_jet, JetKit};
use crate::origin::EcefAnchor;

/// Flight deck height above the waterline.
pub const DECK_H: f64 = 18.5;
/// The flight deck is a slab this thick; the hull below it is solid.
const DECK_THICK: f64 = 2.5;
/// The angled deck's landing centreline starts on the stern here and runs this many degrees to port of the bow.
const LAND_FROM: DVec2 = DVec2::new(4.0, -160.0);
const LAND_ANGLE_DEG: f64 = 9.0;
const LAND_LEN: f64 = 195.0;
const LAND_HALF: f64 = 11.0;
/// Arresting wires 1 to 4, metres along the landing centreline from `LAND_FROM`.
pub const WIRES: [f64; 4] = [55.0, 67.0, 79.0, 91.0];
const WIRE_HALF: f64 = 14.0;
/// Catapult 1: its track runs forward along x = `CAT_X` from y = `CAT_Y`, `CAT_STROKE` metres long.
pub const CAT_X: f64 = 9.0;
pub const CAT_Y: f64 = 70.0;
pub const CAT_STROKE: f64 = 94.0;

/// Where the group sits: the carrier, and the way every ship points (into the Bay's westerly).
const CARRIER_LAT: f64 = 37.650;
const CARRIER_LON: f64 = -122.290;
const GROUP_HDG: f64 = 290.0;

/// Flight deck outline, counter-clockwise from above. It is star-shaped around the origin, so a fan from there
/// triangulates it: starboard edge with the island sponson, the bow, then the angled deck overhanging to port.
const DECK: [[f64; 2]; 16] = [
    [22.0, -160.0],
    [31.0, -140.0],
    [34.0, -60.0],
    [34.0, 40.0],
    [30.0, 100.0],
    [22.0, 145.0],
    [12.0, 168.0],
    [4.0, 172.0],
    [-8.0, 170.0],
    [-17.0, 150.0],
    [-20.0, 110.0],
    [-36.0, 55.0],
    [-41.0, 0.0],
    [-42.0, -70.0],
    [-38.0, -125.0],
    [-28.0, -160.0],
];

/// Jets parked along the carrier's starboard side, clear of catapult 1 and the landing area: (x, y).
const PARKED: [[f64; 2]; 5] = [[24.0, 28.0], [24.0, 50.0], [24.0, 72.0], [24.0, -60.0], [24.0, -82.0]];

/// Hull stations from stern to bow: y, half-beam at the waterline, half-beam at the top, top height.
type Station = [f64; 4];
/// A box on the ship: x0, x1, y0, y1, z0, z1, colour (0 haze grey, 1 dark grey, 2 window).
type Block = [f64; 7];

struct Design {
    hull: &'static [Station],
    keel: f64,
    blocks: &'static [Block],
    /// The carrier: a flight deck on top of the hull.
    deck: bool,
}

const D: f64 = DECK_H;

static CARRIER: Design = Design {
    hull: &[
        [-158.0, 15.0, 21.0, D - DECK_THICK],
        [-140.0, 18.5, 24.0, D - DECK_THICK],
        [-80.0, 20.4, 26.0, D - DECK_THICK],
        [0.0, 20.4, 26.0, D - DECK_THICK],
        [60.0, 19.0, 23.0, D - DECK_THICK],
        [110.0, 13.0, 18.5, D - DECK_THICK],
        [140.0, 7.0, 13.0, D - DECK_THICK],
        [160.0, 2.0, 8.0, D - DECK_THICK],
        [170.0, 0.4, 3.5, D - DECK_THICK],
    ],
    keel: -11.0,
    blocks: &[
        // the island: a base, the bridge levels with their windows, the mast and a radar
        [24.0, 33.0, -25.0, 5.0, D, D + 14.0, 0.0],
        [25.0, 32.0, -20.0, 0.0, D + 14.0, D + 22.0, 0.0],
        [24.9, 32.1, -20.1, 0.1, D + 18.5, D + 20.0, 2.0],
        [27.5, 29.5, -14.0, -9.0, D + 22.0, D + 38.0, 1.0],
        [26.0, 31.0, -12.5, -10.5, D + 30.0, D + 32.0, 1.0],
    ],
    deck: true,
};

static CRUISER: Design = Design {
    hull: &[
        [-86.0, 7.0, 8.0, 6.0],
        [-60.0, 8.2, 8.4, 6.2],
        [0.0, 8.4, 8.5, 6.6],
        [40.0, 7.6, 8.2, 7.4],
        [62.0, 5.0, 6.6, 8.4],
        [78.0, 2.2, 3.8, 9.2],
        [86.0, 0.3, 1.0, 9.6],
    ],
    keel: -7.0,
    blocks: &[
        [-6.5, 6.5, 0.0, 40.0, 6.6, 17.0, 0.0],
        [-6.0, 6.0, 30.0, 40.0, 17.0, 21.0, 0.0],
        [-6.1, 6.1, 29.9, 40.1, 18.5, 20.0, 2.0],
        [-1.0, 1.0, 20.0, 23.0, 17.0, 36.0, 1.0],
        [-6.5, 6.5, -45.0, -2.0, 6.6, 15.0, 0.0],
        [-1.0, 1.0, -20.0, -17.0, 15.0, 33.0, 1.0],
        [-2.2, 2.2, 8.0, 14.0, 17.0, 22.0, 0.0],
        [-2.2, 2.2, -12.0, -6.0, 15.0, 21.0, 0.0],
        [-1.6, 1.6, 55.0, 59.0, 7.4, 9.4, 0.0],
        [-0.15, 0.15, 59.0, 66.0, 8.3, 8.7, 1.0],
        [-1.6, 1.6, -70.0, -66.0, 6.2, 8.2, 0.0],
        [-0.15, 0.15, -77.0, -70.0, 7.1, 7.5, 1.0],
    ],
    deck: false,
};

static DESTROYER: Design = Design {
    hull: &[
        [-77.0, 8.0, 9.2, 6.5],
        [-50.0, 9.6, 10.0, 6.7],
        [0.0, 10.0, 10.1, 7.0],
        [35.0, 9.0, 9.6, 7.8],
        [55.0, 6.0, 7.6, 8.8],
        [70.0, 2.6, 4.6, 9.6],
        [78.0, 0.3, 1.2, 10.0],
    ],
    keel: -6.0,
    blocks: &[
        [-7.0, 7.0, 2.0, 30.0, 7.0, 17.0, 0.0],
        [-6.5, 6.5, 22.0, 30.0, 17.0, 21.0, 0.0],
        [-6.6, 6.6, 21.9, 30.1, 18.5, 20.0, 2.0],
        [-1.0, 1.0, 14.0, 17.0, 17.0, 36.0, 1.0],
        [-2.5, 2.5, 4.0, 10.0, 17.0, 22.0, 0.0],
        [-7.0, 7.0, -40.0, -8.0, 7.0, 15.0, 0.0],
        [-2.5, 2.5, -22.0, -15.0, 15.0, 21.0, 0.0],
        [-1.6, 1.6, 50.0, 54.0, 8.5, 10.5, 0.0],
        [-0.15, 0.15, 54.0, 61.0, 9.4, 9.8, 1.0],
    ],
    deck: false,
};

/// Something on a ship that aircraft and the camera stay out of: a footprint (ship frame) between two heights.
struct Solid {
    ring: Vec<DVec2>,
    bottom: f64,
    top: f64,
}

pub struct Ship {
    pub name: &'static str,
    pub lat: f64,
    pub lon: f64,
    pub hdg: f64,
    fwd: DVec2,
    right: DVec2,
    m_lon: f64,
    m_lat: f64,
    design: &'static Design,
    solids: Vec<Solid>,
    /// The flight deck's outline (empty on ships without one).
    deck: Vec<DVec2>,
    /// Anything within this distance of the centre might be on the ship.
    radius: f64,
}

pub struct Fleet {
    pub ships: Vec<Ship>,
}

/// The ships in the Bay; the carrier is the first.
pub static FLEET: LazyLock<Fleet> = LazyLock::new(Fleet::bay);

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

fn deck_ring() -> Vec<DVec2> {
    DECK.iter().map(|p| DVec2::new(p[0], p[1])).collect()
}

/// The hull's outline at its top: up the starboard side, back down the port side.
fn hull_ring(d: &Design) -> Vec<DVec2> {
    let stbd = d.hull.iter().map(|s| DVec2::new(s[2], s[0]));
    let port = d.hull.iter().rev().map(|s| DVec2::new(-s[2], s[0]));
    stbd.chain(port).collect()
}

fn block_ring(b: &Block) -> Vec<DVec2> {
    vec![DVec2::new(b[0], b[2]), DVec2::new(b[1], b[2]), DVec2::new(b[1], b[3]), DVec2::new(b[0], b[3])]
}

impl Ship {
    fn new(name: &'static str, design: &'static Design, lat: f64, lon: f64, hdg: f64) -> Self {
        let h = hdg.to_radians();
        let (m_lon, m_lat) = geo::metres_per_deg(lat);
        let mut solids = vec![];
        if design.deck {
            // the hull up to just under the flight deck; the deck itself is a surface (see `deck_at`)
            solids.push(Solid { ring: deck_ring(), bottom: design.keel, top: DECK_H - 1.0 });
            for p in PARKED {
                let c = DVec2::new(p[0], p[1]);
                let r = vec![
                    c + DVec2::new(-HALF_SPAN, -HALF_LEN),
                    c + DVec2::new(HALF_SPAN, -HALF_LEN),
                    c + DVec2::new(HALF_SPAN, HALF_LEN),
                    c + DVec2::new(-HALF_SPAN, HALF_LEN),
                ];
                solids.push(Solid { ring: r, bottom: DECK_H, top: DECK_H + 5.0 });
            }
        } else {
            let top = design.hull.iter().map(|s| s[3]).fold(0.0, f64::max);
            solids.push(Solid { ring: hull_ring(design), bottom: design.keel, top });
        }
        for b in design.blocks {
            solids.push(Solid { ring: block_ring(b), bottom: b[4], top: b[5] });
        }
        let radius = solids.iter().flat_map(|s| s.ring.iter()).map(|p| p.length()).fold(0.0, f64::max) + 5.0;
        Self {
            name,
            lat,
            lon,
            hdg,
            fwd: DVec2::new(h.sin(), h.cos()),
            right: DVec2::new(h.cos(), -h.sin()),
            m_lon,
            m_lat,
            design,
            solids,
            deck: if design.deck { deck_ring() } else { vec![] },
            radius,
        }
    }

    /// A point (lat, lon) in this ship's frame (x starboard, y forward).
    pub fn frame(&self, lat: f64, lon: f64) -> DVec2 {
        let en = DVec2::new((lon - self.lon) * self.m_lon, (lat - self.lat) * self.m_lat);
        DVec2::new(en.dot(self.right), en.dot(self.fwd))
    }

    pub fn geo_of(&self, p: DVec2) -> (f64, f64) {
        let en = self.right * p.x + self.fwd * p.y;
        (self.lat + en.y / self.m_lat, self.lon + en.x / self.m_lon)
    }

    /// The point on the flight deck under (lat, lon), in the ship frame, if there is one.
    fn on_deck(&self, lat: f64, lon: f64) -> Option<DVec2> {
        if self.deck.is_empty() {
            return None;
        }
        let p = self.frame(lat, lon);
        (p.length() < self.radius && point_in(p, &self.deck)).then_some(p)
    }

    fn inside(&self, lat: f64, lon: f64, h: f64) -> bool {
        let p = self.frame(lat, lon);
        p.length() < self.radius && self.solids.iter().any(|s| h > s.bottom && h < s.top && point_in(p, &s.ring))
    }

    /// The deck landing direction (degrees true): 9° to port of the ship's heading.
    pub fn landing_heading(&self) -> f64 {
        (self.hdg - LAND_ANGLE_DEG + 360.0) % 360.0
    }
}

/// Unit vector of the landing centreline in the ship frame (forward and to port).
fn land_dir() -> DVec2 {
    let a = LAND_ANGLE_DEG.to_radians();
    DVec2::new(-a.sin(), a.cos())
}

/// A ship-frame point in the landing area's frame: (metres along the centreline from the stern, metres right).
pub fn landing_frame(p: DVec2) -> (f64, f64) {
    let d = land_dir();
    let q = p - LAND_FROM;
    (q.dot(d), q.x * d.y - q.y * d.x)
}

/// How far the hook trails behind the aircraft's centre.
const HOOK_AFT: f64 = 7.5;

/// The wire picked up by the hook of an aircraft whose centre is at `p` (ship frame), 1 to 4, if the hook is in
/// the wires.
pub fn wire_at(p: DVec2) -> Option<u32> {
    let (t, off) = landing_frame(p);
    let t = t - HOOK_AFT;
    if off.abs() > WIRE_HALF || t < WIRES[0] - 6.0 || t > WIRES[3] + 6.0 {
        return None;
    }
    let i = (0..WIRES.len()).min_by(|&a, &b| (WIRES[a] - t).abs().total_cmp(&(WIRES[b] - t).abs()))?;
    Some(i as u32 + 1)
}

impl Fleet {
    fn bay() -> Self {
        let carrier = Ship::new("Carrier", &CARRIER, CARRIER_LAT, CARRIER_LON, GROUP_HDG);
        // escorts, (x, y) metres from the carrier in its frame
        let mut ships = vec![];
        for (name, design, x, y) in [
            ("Cruiser", &CRUISER, 300.0, 1800.0),
            ("Destroyer", &DESTROYER, -1200.0, 200.0),
            ("Destroyer", &DESTROYER, 1200.0, -300.0),
            ("Destroyer", &DESTROYER, -300.0, -1600.0),
        ] {
            let (lat, lon) = carrier.geo_of(DVec2::new(x, y));
            ships.push(Ship::new(name, design, lat, lon, GROUP_HDG));
        }
        ships.insert(0, carrier);
        Self { ships }
    }

    pub fn carrier(&self) -> &Ship {
        &self.ships[0]
    }

    /// The flight deck under a point: (ship index, the point in that ship's frame). The deck is at `DECK_H`.
    pub fn deck_at(&self, lat: f64, lon: f64) -> Option<(usize, DVec2)> {
        self.ships.iter().enumerate().find_map(|(i, s)| s.on_deck(lat, lon).map(|p| (i, p)))
    }

    /// Whether a point is inside any ship's hull, superstructure or parked aircraft.
    pub fn inside(&self, lat: f64, lon: f64, h: f64) -> bool {
        self.ships.iter().any(|s| s.inside(lat, lon, h))
    }
}

/* ---------- meshes ---------- */

#[derive(Default)]
struct Buf {
    pos: Vec<[f32; 3]>,
    nrm: Vec<[f32; 3]>,
    col: Vec<[f32; 4]>,
    idx: Vec<u32>,
}

impl Buf {
    fn mesh(self) -> Mesh {
        let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
        mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, self.pos);
        mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, self.nrm);
        mesh.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.col);
        mesh.insert_indices(Indices::U32(self.idx));
        mesh
    }
}

/// sRGB colour to linear RGBA for a vertex colour.
fn rgb(r: f32, g: f32, b: f32) -> [f32; 4] {
    let l = |c: f32| if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) };
    [l(r), l(g), l(b), 1.0]
}

/// Places ship-frame points into a mesh in ECEF axes around the ship's centre on the waterline.
struct Put {
    right: DVec3,
    fwd: DVec3,
    up: DVec3,
}

impl Put {
    fn new(s: &Ship) -> Self {
        let (e, n, u) = geo::enu(s.lat, s.lon);
        Self { right: e * s.right.x + n * s.right.y, fwd: e * s.fwd.x + n * s.fwd.y, up: u }
    }

    fn dir(&self, v: DVec3) -> DVec3 {
        self.right * v.x + self.fwd * v.y + self.up * v.z
    }

    /// A flat triangle; its normal follows the winding (the material is double-sided either way).
    fn tri(&self, b: &mut Buf, p: [DVec3; 3], c: [f32; 4]) {
        let n = (p[1] - p[0]).cross(p[2] - p[0]).normalize_or_zero();
        if n == DVec3::ZERO {
            return;
        }
        let n = self.dir(n).as_vec3().to_array();
        let base = b.pos.len() as u32;
        for q in p {
            b.pos.push(self.dir(q).as_vec3().to_array());
            b.nrm.push(n);
            b.col.push(c);
        }
        b.idx.extend_from_slice(&[base, base + 1, base + 2]);
    }

    fn quad(&self, b: &mut Buf, p: [DVec3; 4], c: [f32; 4]) {
        self.tri(b, [p[0], p[1], p[2]], c);
        self.tri(b, [p[0], p[2], p[3]], c);
    }

    /// A box's sides and top.
    fn block(&self, b: &mut Buf, k: &Block, c: [f32; 4]) {
        let [x0, x1, y0, y1, z0, z1, _] = *k;
        let v = |x: f64, y: f64, z: f64| DVec3::new(x, y, z);
        self.quad(b, [v(x0, y0, z1), v(x1, y0, z1), v(x1, y1, z1), v(x0, y1, z1)], c);
        self.quad(b, [v(x0, y0, z0), v(x1, y0, z0), v(x1, y0, z1), v(x0, y0, z1)], c);
        self.quad(b, [v(x1, y0, z0), v(x1, y1, z0), v(x1, y1, z1), v(x1, y0, z1)], c);
        self.quad(b, [v(x1, y1, z0), v(x0, y1, z0), v(x0, y1, z1), v(x1, y1, z1)], c);
        self.quad(b, [v(x0, y1, z0), v(x0, y0, z0), v(x0, y0, z1), v(x0, y1, z1)], c);
    }

    /// A flat strip of paint on the deck from `a` to `z` (ship frame), `hw` either side of the line.
    fn strip(&self, b: &mut Buf, a: DVec2, z: DVec2, hw: f64, h: f64, c: [f32; 4]) {
        let d = (z - a).normalize_or_zero();
        let r = DVec2::new(d.y, -d.x) * hw;
        let p = |q: DVec2| DVec3::new(q.x, q.y, h);
        self.quad(b, [p(a - r), p(a + r), p(z + r), p(z - r)], c);
    }
}

fn build(s: &Ship) -> Buf {
    let put = Put::new(s);
    let d = s.design;
    let mut b = Buf::default();
    let hull = rgb(0.47, 0.50, 0.53);
    let boot = rgb(0.16, 0.13, 0.13);
    let colours = [rgb(0.56, 0.59, 0.61), rgb(0.25, 0.27, 0.29), rgb(0.07, 0.09, 0.11)];

    // hull: each station's cross-section from the port deck edge, down round the keel, up to starboard
    let section = |st: &Station| -> [DVec3; 7] {
        let [y, w, t, z] = *st;
        [
            DVec3::new(-t, y, z),
            DVec3::new(-w, y, 0.0),
            DVec3::new(-w * 0.8, y, d.keel * 0.75),
            DVec3::new(0.0, y, d.keel),
            DVec3::new(w * 0.8, y, d.keel * 0.75),
            DVec3::new(w, y, 0.0),
            DVec3::new(t, y, z),
        ]
    };
    let secs: Vec<[DVec3; 7]> = d.hull.iter().map(section).collect();
    for w in secs.windows(2) {
        for k in 0..6 {
            let c = if k == 0 || k == 5 { hull } else { boot };
            put.quad(&mut b, [w[0][k], w[0][k + 1], w[1][k + 1], w[1][k]], c);
        }
    }
    // stern transom and bow end
    for sec in [&secs[0], &secs[secs.len() - 1]] {
        let mid = sec.iter().fold(DVec3::ZERO, |a, p| a + *p) / 7.0;
        for k in 0..7 {
            put.tri(&mut b, [mid, sec[k], sec[(k + 1) % 7]], hull);
        }
    }

    if d.deck {
        // the flight deck slab: non-skid top, grey edges, and an underside where it overhangs the hull
        let ring = deck_ring();
        let n = ring.len();
        let deck = rgb(0.21, 0.22, 0.23);
        let at = |p: DVec2, z: f64| DVec3::new(p.x, p.y, z);
        let lo = DECK_H - DECK_THICK;
        for i in 0..n {
            let (p, q) = (ring[i], ring[(i + 1) % n]);
            put.tri(&mut b, [at(DVec2::ZERO, DECK_H), at(p, DECK_H), at(q, DECK_H)], deck);
            put.tri(&mut b, [at(DVec2::ZERO, lo), at(q, lo), at(p, lo)], hull);
            put.quad(&mut b, [at(p, lo), at(q, lo), at(q, DECK_H), at(p, DECK_H)], hull);
        }
        deck_markings(&put, &mut b);
    } else {
        // the main deck between the hull's top edges
        let ring = hull_ring(d);
        let n = ring.len();
        let z: Vec<f64> = d.hull.iter().map(|s| s[3]).chain(d.hull.iter().rev().map(|s| s[3])).collect();
        let mid = DVec3::new(0.0, (d.hull[0][0] + d.hull[d.hull.len() - 1][0]) * 0.5, z.iter().sum::<f64>() / n as f64);
        let deck = rgb(0.40, 0.42, 0.44);
        for i in 0..n {
            let j = (i + 1) % n;
            put.tri(&mut b, [mid, DVec3::new(ring[i].x, ring[i].y, z[i]), DVec3::new(ring[j].x, ring[j].y, z[j])], deck);
        }
    }

    for k in d.blocks {
        put.block(&mut b, k, colours[k[6] as usize]);
    }
    b
}

fn deck_markings(put: &Put, b: &mut Buf) {
    let white = rgb(0.85, 0.85, 0.82);
    let yellow = rgb(0.85, 0.66, 0.12);
    let dark = rgb(0.06, 0.06, 0.07);
    let paint = DECK_H + 0.04;
    let dir = land_dir();
    let right = DVec2::new(dir.y, -dir.x);
    let along = |t: f64, off: f64| LAND_FROM + dir * t + right * off;
    // landing area: dashed centreline and solid edge lines
    let mut t = 8.0;
    while t + 6.0 <= LAND_LEN {
        put.strip(b, along(t, 0.0), along(t + 6.0, 0.0), 0.3, paint, white);
        t += 12.0;
    }
    for side in [-1.0, 1.0] {
        put.strip(b, along(0.0, side * LAND_HALF), along(LAND_LEN, side * LAND_HALF), 0.25, paint, white);
    }
    // the arresting wires, raised a little off the deck on their supports
    for w in WIRES {
        put.strip(b, along(w, -WIRE_HALF), along(w, WIRE_HALF), 0.12, DECK_H + 0.12, dark);
    }
    // catapult tracks on the bow, with the start of catapult 1 marked
    for x in [CAT_X, -7.0] {
        put.strip(b, DVec2::new(x, CAT_Y), DVec2::new(x, CAT_Y + CAT_STROKE), 0.18, paint, dark);
    }
    put.strip(b, DVec2::new(CAT_X - 3.0, CAT_Y), DVec2::new(CAT_X + 3.0, CAT_Y), 0.2, paint, yellow);
    // a taxi line from the landing area up the starboard side to the bow
    put.strip(b, DVec2::new(15.0, -40.0), DVec2::new(15.0, 60.0), 0.15, paint, yellow);
}

/* ---------- plugin ---------- */

pub struct FleetPlugin;

impl Plugin for FleetPlugin {
    fn build(&self, app: &mut App) {
        // after the jet module's Startup has made the shared aircraft model (`JetKit`)
        app.add_systems(PostStartup, spawn);
    }
}

fn spawn(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, mut kit: ResMut<JetKit>) {
    let mat = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.8, reflectance: 0.3, double_sided: true, cull_mode: None, ..default() });
    for s in &FLEET.ships {
        commands.spawn((
            Mesh3d(meshes.add(build(s).mesh())),
            MeshMaterial3d(mat.clone()),
            EcefAnchor(geo::to_ecef(s.lat, s.lon, 0.0)),
            Transform::default(),
            Visibility::default(),
            VisibilityRange::abrupt(0.0, 60_000.0),
        ));
        info!("ship: {} at {:.4}, {:.4}", s.name, s.lat, s.lon);
    }
    // a few Hornets parked on the carrier's deck
    let c = FLEET.carrier();
    for p in PARKED {
        let (lat, lon) = c.geo_of(DVec2::new(p[0], p[1]));
        let pos = geo::to_ecef(lat, lon, DECK_H + crate::aircraft::F18.gear_h);
        let r = DQuat::from_mat3(&geo::ecef_to_local(lat, lon));
        let q = r.inverse() * DQuat::from_rotation_y(-c.hdg.to_radians());
        let anim = Anim { gear: 1.0, ..default() };
        spawn_jet(&mut commands, &mut meshes, &mut mats, &mut kit, Pose { pos, q }, anim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_round_trip_and_axes() {
        let c = FLEET.carrier();
        let (lat, lon) = c.geo_of(DVec2::new(30.0, -120.0));
        assert!((c.frame(lat, lon) - DVec2::new(30.0, -120.0)).length() < 0.01);
        // forward is the heading
        let (lat, lon) = c.geo_of(DVec2::new(0.0, 1000.0));
        assert!((geo::bearing_deg(c.lat, c.lon, lat, lon) - c.hdg).abs() < 0.1);
    }

    #[test]
    fn deck_island_and_water() {
        let f = &*FLEET;
        let c = f.carrier();
        let at = |x: f64, y: f64| c.geo_of(DVec2::new(x, y));
        let (lat, lon) = at(CAT_X, CAT_Y);
        assert!(f.deck_at(lat, lon).is_some(), "catapult 1 is on the deck");
        let (lat, lon) = at(0.0, 200.0);
        assert!(f.deck_at(lat, lon).is_none(), "beyond the bow is water");
        let (lat, lon) = at(28.0, -10.0);
        assert!(f.inside(lat, lon, DECK_H + 10.0), "the island is solid");
        assert!(!f.inside(lat, lon, DECK_H + 60.0));
        let (lat, lon) = at(-5.0, 0.0);
        assert!(!f.inside(lat, lon, DECK_H + 0.5), "just above the deck is clear");
        assert!(f.inside(lat, lon, 5.0), "the hull is solid");
        // the escorts' hulls and superstructures are solid too
        let d = &f.ships[2];
        assert!(f.inside(d.lat, d.lon, 5.0));
    }

    #[test]
    fn the_deck_is_clear_where_the_jet_starts_and_lands() {
        let f = &*FLEET;
        let c = f.carrier();
        for (x, y) in [(CAT_X, CAT_Y), (CAT_X, CAT_Y + CAT_STROKE)] {
            for (dx, dy) in [(-HALF_SPAN, 0.0), (HALF_SPAN, 0.0), (0.0, -HALF_LEN), (0.0, HALF_LEN)] {
                let (lat, lon) = c.geo_of(DVec2::new(x + dx, y + dy));
                assert!(!f.inside(lat, lon, DECK_H + 1.6), "catapult clear at {x} {y} {dx} {dy}");
            }
        }
        for w in WIRES {
            let p = LAND_FROM + land_dir() * w;
            let (lat, lon) = c.geo_of(p);
            assert!(f.deck_at(lat, lon).is_some(), "wire at {w} m is on the deck");
            for side in [-HALF_SPAN, HALF_SPAN] {
                let q = p + DVec2::new(land_dir().y, -land_dir().x) * side;
                let (lat, lon) = c.geo_of(q);
                assert!(!f.inside(lat, lon, DECK_H + 1.4), "landing area clear at {w} m");
            }
        }
    }

    #[test]
    fn wires() {
        let p = |t: f64, off: f64| LAND_FROM + land_dir() * t + DVec2::new(land_dir().y, -land_dir().x) * off;
        // the hook trails the centre, so it reaches each wire `HOOK_AFT` later
        let h = HOOK_AFT;
        assert_eq!(wire_at(p(79.0 + h, 0.0)), Some(3));
        assert_eq!(wire_at(p(52.0 + h, 2.0)), Some(1));
        assert_eq!(wire_at(p(94.0 + h, -3.0)), Some(4));
        assert_eq!(wire_at(p(52.0, 0.0)), None, "hook short of the wires");
        assert_eq!(wire_at(p(120.0 + h, 0.0)), None);
        assert_eq!(wire_at(p(79.0 + h, 20.0)), None);
        let (t, off) = landing_frame(p(40.0, 3.0));
        assert!((t - 40.0).abs() < 1e-9 && (off - 3.0).abs() < 1e-9);
    }

    #[test]
    fn meshes_are_well_formed() {
        for s in &FLEET.ships {
            let b = build(s);
            assert!(!b.idx.is_empty());
            assert_eq!(b.pos.len(), b.nrm.len());
            assert_eq!(b.pos.len(), b.col.len());
            assert!(b.idx.iter().all(|&i| (i as usize) < b.pos.len()));
            assert!(b.pos.iter().all(|p| p.iter().all(|v| v.is_finite() && v.abs() < 400.0)));
        }
    }
}
