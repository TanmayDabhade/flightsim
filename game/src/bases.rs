//! The world's airfields: where each one is, how high and which way its runway lies, and a plain layout around it
//! (runway, parallel taxiway, apron, stands, hangars, tower) in the form `airports.rs` builds from.

use bevy::math::DVec2;

use crate::airports::{AirportJson, AirportSet, BuildingJson, EndJson, PolyJson, RunwayJson, StandJson, TaxiwayJson};
use crate::geo;
use crate::theater::map::{geo_of, Site};

/// One airfield. `x` and `y` are km on the world map, `elev` metres, `heading` degrees true for the first
/// designator, `side` which side of the runway the apron is on (1 right, -1 left, seen along the heading).
struct Base {
    ident: &'static str,
    name: &'static str,
    x: f64,
    y: f64,
    elev: f64,
    heading: f64,
    length: f64,
    stands: usize,
    side: f64,
}

#[allow(clippy::too_many_arguments)]
const fn base(ident: &'static str, name: &'static str, x: f64, y: f64, elev: f64, heading: f64, length: f64, stands: usize, side: f64) -> Base {
    Base { ident, name, x, y, elev, heading, length, stands, side }
}

/// First letter: B blue, R red, N neutral.
const BASES: [Base; 22] = [
    base("BHAL", "Halden Air Base", 440.0, 414.0, 45.0, 90.0, 3000.0, 16, 1.0),
    base("BSTR", "Sterling Naval Air Station", 456.0, 442.0, 6.0, 20.0, 2400.0, 12, 1.0),
    base("BWRN", "Wren Strip", 478.0, 362.0, 20.0, 90.0, 1800.0, 8, 1.0),
    base("BEAS", "Eastmark Air Base", 250.0, 440.0, 90.0, 90.0, 3000.0, 16, 1.0),
    base("BROC", "Rochefort Air Base", 300.0, 300.0, 80.0, 90.0, 3000.0, 16, 1.0),
    base("BFRO", "Frosthavn Air Base", 150.0, 150.0, 60.0, 90.0, 3000.0, 16, 1.0),
    base("BSAH", "Sahra West Strip", 330.0, 800.0, 80.0, 90.0, 1800.0, 8, 1.0),
    base("BTAR", "Tarn Strip", 380.0, 210.0, 25.0, 90.0, 1800.0, 8, 1.0),
    base("RVOL", "Volkograd Air Base", 580.0, 394.0, 50.0, 90.0, 3000.0, 16, -1.0),
    base("RSEV", "Severny Naval Air Station", 576.0, 434.0, 6.0, 20.0, 2400.0, 12, -1.0),
    base("RKAM", "Kamen Air Base", 590.0, 370.0, 900.0, 180.0, 2500.0, 12, 1.0),
    base("RZUB", "Zub Strip", 544.0, 432.0, 8.0, 90.0, 1800.0, 8, 1.0),
    base("RARK", "Arkhansk Air Base", 800.0, 400.0, 90.0, 90.0, 3000.0, 16, -1.0),
    base("RBEL", "Belaya Air Base", 760.0, 300.0, 80.0, 90.0, 3000.0, 16, -1.0),
    base("RPOL", "Polyarny Air Base", 880.0, 140.0, 70.0, 90.0, 3000.0, 16, -1.0),
    base("RSAH", "Sahra East Strip", 610.0, 800.0, 80.0, 90.0, 1800.0, 8, -1.0),
    base("RMYS", "Mys Strip", 640.0, 200.0, 25.0, 90.0, 1800.0, 8, -1.0),
    base("NMER", "Meridian International Airport", 512.0, 404.0, 15.0, 90.0, 2800.0, 14, 1.0),
    base("NCOR", "Coral Strip", 514.0, 470.0, 4.0, 90.0, 1200.0, 6, 1.0),
    base("NSKA", "Skarn Strip", 500.0, 120.0, 30.0, 90.0, 1500.0, 6, 1.0),
    base("NOAS", "Oasis Strip", 470.0, 800.0, 70.0, 90.0, 1500.0, 6, 1.0),
    base("NLAG", "Lagos Strip", 700.0, 620.0, 20.0, 90.0, 1500.0, 6, 1.0),
];

/// Where the ground has to make room for airfields.
pub fn sites() -> Vec<Site> {
    BASES.iter().map(|b| Site { x: b.x, y: b.y, elev: b.elev, heading: b.heading, reach: (b.length / 2000.0 + 0.45, 0.8) }).collect()
}

pub fn airports() -> AirportSet {
    AirportSet::from_json(BASES.iter().map(Base::layout).collect())
}

const STAND_GAP: f64 = 45.0;
/// Metres from the runway centreline: the parallel taxiway, the apron's edges, the stands and the buildings.
const TAXIWAY: f64 = 180.0;
const APRON: (f64, f64) = (185.0, 330.0);
const STANDS: f64 = 280.0;
const BUILDINGS: f64 = 355.0;

impl Base {
    /// Longitude and latitude of a point `s` metres along the runway heading from the middle and `t` to the
    /// apron's side.
    fn at(&self, s: f64, t: f64) -> [f64; 2] {
        let (sin, cos) = self.heading.to_radians().sin_cos();
        let p = DVec2::new(sin, cos) * s + DVec2::new(cos, -sin) * t * self.side;
        let (lat, lon) = geo_of(self.x, self.y);
        let (m_lon, m_lat) = geo::metres_per_deg(lat);
        [lon + p.x / m_lon, lat + p.y / m_lat]
    }

    /// A rectangle's corners, counter-clockwise from above.
    fn rect(&self, s: (f64, f64), t: (f64, f64)) -> Vec<[f64; 2]> {
        let mut r = vec![self.at(s.0, t.0), self.at(s.0, t.1), self.at(s.1, t.1), self.at(s.1, t.0)];
        if self.side < 0.0 {
            r.reverse(); // away from the runway then along it is only counter-clockwise on the right-hand side
        }
        // from the first two edges: positive means counter-clockwise
        debug_assert!((r[1][0] - r[0][0]) * (r[2][1] - r[1][1]) - (r[1][1] - r[0][1]) * (r[2][0] - r[1][0]) > 0.0);
        r
    }

    fn building(&self, kind: &str, height: f64, s: (f64, f64), depth: f64) -> BuildingJson {
        BuildingJson { kind: kind.into(), height, pts: self.rect(s, (BUILDINGS, BUILDINGS + depth)), tris: vec![0, 1, 2, 0, 2, 3] }
    }

    fn layout(&self) -> AirportJson {
        let half = self.length * 0.5;
        let (lat, lon) = geo_of(self.x, self.y);
        let end = |heading: f64, s: f64| {
            let n = ((heading / 10.0).round() as i32 + 35).rem_euclid(36) + 1; // 0 is runway 36
            let [lon, lat] = self.at(s, 0.0);
            EndJson { ident: format!("{n:02}"), lat, lon, disp: 0.0 }
        };
        let taxi = |a: [f64; 2], b: [f64; 2]| TaxiwayJson { width: 23.0, pts: vec![a, b] };
        let link = half - 30.0;
        let mut taxiways = vec![taxi(self.at(-link, TAXIWAY), self.at(link, TAXIWAY))];
        for s in [-link, -link / 3.0, link / 3.0, link] {
            taxiways.push(taxi(self.at(s, TAXIWAY), self.at(s, 0.0)));
        }
        let row = self.stands as f64 * STAND_GAP * 0.5;
        let stands = (0..self.stands)
            .map(|i| {
                let [lon, lat] = self.at((i as f64 + 0.5) * STAND_GAP - row, STANDS);
                StandJson { id: format!("{}", i + 1), lat, lon }
            })
            .collect();

        let mut buildings = vec![self.building("tower", 28.0, (row + 30.0, row + 42.0), 12.0)];
        if self.ident == "NMER" {
            buildings.push(self.building("terminal", 18.0, (-row * 0.7, row * 0.7), 60.0));
        } else {
            let hangars = self.stands / 4;
            for i in 0..hangars {
                let s = (i as f64 - (hangars as f64 - 1.0) * 0.5) * 80.0;
                buildings.push(self.building("hangar", 14.0, (s - 30.0, s + 30.0), 50.0));
            }
        }
        AirportJson {
            ident: self.ident.into(),
            name: self.name.into(),
            lat,
            lon,
            elev: self.elev,
            runways: vec![RunwayJson { width: if self.length > 2000.0 { 45.0 } else { 30.0 }, ends: [end(self.heading, -half), end(self.heading + 180.0, half)] }],
            taxiways,
            aprons: vec![PolyJson { pts: self.rect((-row - 20.0, row + 20.0), APRON), tris: vec![0, 1, 2, 0, 2, 3] }],
            buildings,
            stands,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airports::Pave;
    use crate::taxi::Graph;
    use crate::theater::map::World;

    #[test]
    fn every_base_is_complete_and_its_stands_reach_the_runway() {
        let set = airports();
        assert_eq!(set.list.len(), BASES.len());
        for (ap, b) in set.list.iter().zip(&BASES) {
            assert_eq!(ap.ident, b.ident);
            assert!((ap.runways[0].length - b.length).abs() < 1.0);
            assert!((ap.runways[0].heading_deg(0) - b.heading).abs() < 0.1, "{}", ap.ident);
            assert_eq!(ap.stands.len(), b.stands);
            let g = Graph::build(ap);
            let (rw, end) = ap.departure_end().unwrap();
            let goal = g.lineup_node(ap, rw, end).unwrap();
            for st in &ap.stands {
                let (lat, lon) = ap.geo_of(st.pos);
                assert_eq!(set.pavement(lat, lon).map(|p| p.1), Some(Pave::Apron), "{} stand {}", ap.ident, st.id);
                let route = g.route_to(st.pos, goal).unwrap_or_else(|| panic!("{} stand {} is cut off", ap.ident, st.id));
                assert!(ap.runways[0].contains(*route.last().unwrap()));
            }
            // apron and roofs face up
            for p in ap.aprons.iter().chain(ap.buildings.iter().map(|b| &b.poly)) {
                let r = &p.ring;
                assert!((r[1] - r[0]).perp_dot(r[2] - r[1]) > 0.0, "{} winding", ap.ident);
            }
        }
        assert_eq!(set.list[1].runways[0].name(), "02/20");
        assert_eq!(set.list.iter().find(|a| a.ident == "RKAM").unwrap().runways[0].name(), "18/36");
    }

    #[test]
    fn bases_stand_on_level_ground_with_clear_approaches() {
        let world = World::new(&sites());
        for b in &BASES {
            let (sin, cos) = b.heading.to_radians().sin_cos();
            let ground = |s: f64, t: f64| world.ground(b.x + (sin * s + cos * t) / 1000.0, b.y - (cos * s - sin * t) / 1000.0);
            for s in [-b.length * 0.5, 0.0, b.length * 0.5] {
                for t in [-450.0, 0.0, 450.0] {
                    let g = ground(s, t);
                    assert!(!g.water && (g.h - b.elev).abs() < 0.01, "{}: {:.1} m at {s}, {t}", b.ident, g.h);
                }
            }
            // a 3 degree glide path from 16 km, both ways, with at least 40 m under the wheels past 2 km
            for dir in [-1.0, 1.0] {
                for k in 4..32 {
                    let d = k as f64 * 500.0;
                    let g = ground(dir * (b.length * 0.5 + d), 0.0);
                    let path = b.elev + d * 0.0524;
                    assert!(path - g.h > 40.0, "{}: ground {:.0} m under a {path:.0} m path {d:.0} m out", b.ident, g.h);
                }
            }
        }
    }
}
