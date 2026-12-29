//! The world's airfields: where each one is, how high and which way it lies, and which layout (layout.rs) it has,
//! put on the map in the form `airports.rs` builds from.

use bevy::math::DVec2;

use crate::airports::{AirportJson, AirportSet, BuildingJson, EndJson, PolyJson, PropJson, RunwayJson, StandJson, TaxiwayJson};
use crate::geo;
use crate::layout::{self as lay, Layout, P};
use crate::theater::map::{geo_of, Site};

/// One airfield. `x` and `y` are km on the world map, `elev` metres, `heading` degrees true along the layout.
pub struct Base {
    pub ident: &'static str,
    name: &'static str,
    x: f64,
    y: f64,
    elev: f64,
    heading: f64,
    /// Swaps the layout's left and right.
    mirrored: bool,
}

#[allow(clippy::too_many_arguments)]
const fn base(ident: &'static str, name: &'static str, x: f64, y: f64, elev: f64, heading: f64, mirrored: bool) -> Base {
    Base { ident, name, x, y, elev, heading, mirrored }
}

/// First letter: B blue, R red, N neutral.
pub const BASES: [Base; 22] = [
    base("BHAL", "Halden Air Base", 440.0, 414.0, 45.0, 70.0, false),
    base("BSTR", "Sterling Naval Air Station", 456.0, 442.0, 6.0, 20.0, false),
    base("BWRN", "Wren Strip", 478.0, 362.0, 20.0, 130.0, false),
    base("BEAS", "Eastmark Air Base", 250.0, 440.0, 90.0, 110.0, true),
    base("BROC", "Rochefort Air Base", 300.0, 300.0, 80.0, 50.0, false),
    base("BFRO", "Frosthavn Air Base", 150.0, 150.0, 60.0, 160.0, false),
    base("BSAH", "Sahra West Strip", 330.0, 800.0, 80.0, 100.0, false),
    base("BTAR", "Tarn Strip", 380.0, 210.0, 25.0, 30.0, false),
    base("RVOL", "Volkograd Air Base", 580.0, 394.0, 50.0, 100.0, true),
    base("RSEV", "Severny Naval Air Station", 576.0, 434.0, 6.0, 170.0, true),
    base("RKAM", "Kamen Air Base", 590.0, 370.0, 900.0, 180.0, true),
    base("RZUB", "Zub Strip", 544.0, 432.0, 8.0, 60.0, false),
    base("RARK", "Arkhansk Air Base", 800.0, 400.0, 90.0, 80.0, false),
    base("RBEL", "Belaya Air Base", 760.0, 300.0, 80.0, 140.0, true),
    base("RPOL", "Polyarny Air Base", 880.0, 140.0, 70.0, 40.0, false),
    base("RSAH", "Sahra East Strip", 610.0, 800.0, 80.0, 80.0, true),
    base("RMYS", "Mys Strip", 640.0, 200.0, 25.0, 120.0, true),
    base("NMER", "Meridian International Airport", 512.0, 404.0, 15.0, 90.0, false),
    base("NCOR", "Coral Strip", 514.0, 470.0, 4.0, 110.0, false),
    base("NSKA", "Skarn Strip", 500.0, 120.0, 30.0, 10.0, true),
    base("NOAS", "Oasis Strip", 470.0, 800.0, 70.0, 150.0, true),
    base("NLAG", "Lagos Strip", 700.0, 620.0, 20.0, 60.0, true),
];

/// Where the ground has to make room for airfields: one site each, and another for any runway that points its own way
/// and needs its approaches cleared too.
pub fn sites() -> Vec<Site> {
    let mut out = vec![];
    for b in &BASES {
        let plan = b.plan();
        let [along, across] = plan.reach();
        out.push(Site { x: b.x, y: b.y, elev: b.elev, heading: b.heading, reach: (along / 1000.0 + 0.3, across / 1000.0 + 0.15) });
        for r in &plan.runways {
            let (a, z) = (b.en(r.a), b.en(r.b));
            let heading = bearing(z - a);
            if turn(heading, b.heading).abs() > 5.0 {
                let mid = (a + z) * 0.5 / 1000.0;
                out.push(Site { x: b.x + mid.x, y: b.y - mid.y, elev: b.elev, heading, reach: (a.distance(z) / 2000.0 + 0.3, 0.2) });
            }
        }
    }
    out
}

pub fn airports() -> AirportSet {
    AirportSet::from_json(BASES.iter().map(Base::airport).collect())
}

/// True heading of a direction (metres east, north), degrees 0..360.
fn bearing(d: DVec2) -> f64 {
    d.x.atan2(d.y).to_degrees().rem_euclid(360.0)
}

/// From one heading to another, -180..180.
fn turn(from: f64, to: f64) -> f64 {
    (to - from + 540.0).rem_euclid(360.0) - 180.0
}

/// The number painted on a runway end you land on flying `heading`: 0 is runway 36.
fn number(heading: f64) -> i32 {
    ((heading / 10.0).round() as i32 + 35).rem_euclid(36) + 1
}

impl Base {
    pub fn plan(&self) -> Layout {
        let plan = match self.ident {
            "BHAL" => lay::twin(3000.0, 1000.0, 3000.0, 0.0, 16, 9, 3),
            "BEAS" => lay::triangle(2100.0),
            "RVOL" => lay::twin(3000.0, 1200.0, 2400.0, 500.0, 12, 12, 5),
            "RARK" => lay::twin(3000.0, 1080.0, 3000.0, 0.0, 14, 0, 8),
            "BROC" => lay::open_v(2800.0, 1900.0),
            "BFRO" => lay::comb(3000.0),
            "RBEL" => lay::crescent(3000.0),
            "RPOL" => lay::bomber(3000.0),
            "BSTR" => lay::harbour(2400.0),
            "RSEV" => lay::split(2400.0),
            "RKAM" => lay::mountain(2500.0),
            "NMER" => lay::civil(2800.0),
            "BWRN" => lay::strip_side(1800.0, 8, 0.0),
            "RMYS" => lay::strip_side(1800.0, 6, -520.0),
            "BTAR" => lay::strip_ends(1800.0, 8),
            "NSKA" => lay::strip_ends(1500.0, 6),
            "RZUB" => lay::strip_loop(1800.0, 8, 150.0),
            "NLAG" => lay::strip_loop(1500.0, 6, -300.0),
            "BSAH" => lay::strip_slant(1800.0, 8, -300.0),
            "RSAH" => lay::strip_slant(1800.0, 6, 200.0),
            "NOAS" => lay::strip_backtrack(1500.0, 8, 250.0),
            _ => lay::strip_backtrack(1200.0, 6, 0.0), // Coral
        };
        plan.furnished()
    }

    /// Metres east and north of the middle.
    fn en(&self, p: P) -> DVec2 {
        let (sin, cos) = self.heading.to_radians().sin_cos();
        let t = if self.mirrored { -p[1] } else { p[1] };
        DVec2::new(sin, cos) * p[0] + DVec2::new(cos, -sin) * t
    }

    /// Longitude and latitude.
    fn at(&self, p: P) -> [f64; 2] {
        let p = self.en(p);
        let (lat, lon) = geo_of(self.x, self.y);
        let (m_lon, m_lat) = geo::metres_per_deg(lat);
        [lon + p.x / m_lon, lat + p.y / m_lat]
    }

    /// A convex ring's corners, counter-clockwise from above, and its triangles.
    fn ring(&self, ring: &[P]) -> (Vec<[f64; 2]>, Vec<u32>) {
        let mut r: Vec<P> = ring.to_vec();
        let area: f64 = (0..r.len()).map(|i| self.en(r[i]).perp_dot(self.en(r[(i + 1) % r.len()]))).sum();
        if area < 0.0 {
            r.reverse();
        }
        (r.iter().map(|p| self.at(*p)).collect(), (1..r.len() as u32 - 1).flat_map(|i| [0, i, i + 1]).collect())
    }

    /// The runways, numbered from their headings; two side by side are told apart as left and right.
    fn runways(&self, plan: &Layout) -> Vec<RunwayJson> {
        let lines: Vec<(DVec2, DVec2)> = plan.runways.iter().map(|r| (self.en(r.a), self.en(r.b))).collect();
        let name = |i: usize, a: DVec2, z: DVec2| {
            let heading = bearing(z - a);
            let beside = lines.iter().enumerate().find(|(j, (p, q))| {
                let off = turn(heading, bearing(*q - *p)).abs();
                *j != i && !(5.0..=175.0).contains(&off)
            });
            let letter = match beside {
                Some((_, (p, _))) if (z - a).perp_dot(*p - a) < 0.0 => "L", // the other is on the right
                Some(_) => "R",
                None => "",
            };
            format!("{:02}{letter}", number(heading))
        };
        plan.runways
            .iter()
            .enumerate()
            .map(|(i, r)| {
                let (a, z) = lines[i];
                let end = |p: P, ident| {
                    let [lon, lat] = self.at(p);
                    EndJson { ident, lat, lon, disp: 0.0 }
                };
                RunwayJson { width: r.width, ends: [end(r.a, name(i, a, z)), end(r.b, name(i, z, a))] }
            })
            .collect()
    }

    fn airport(&self) -> AirportJson {
        let plan = self.plan();
        let (lat, lon) = geo_of(self.x, self.y);
        AirportJson {
            ident: self.ident.into(),
            name: self.name.into(),
            lat,
            lon,
            elev: self.elev,
            runways: self.runways(&plan),
            taxiways: plan.taxiways.iter().map(|t| TaxiwayJson { width: lay::TAXI_WIDTH, pts: t.iter().map(|p| self.at(*p)).collect() }).collect(),
            aprons: plan
                .aprons
                .iter()
                .map(|r| {
                    let (pts, tris) = self.ring(r);
                    PolyJson { pts, tris }
                })
                .collect(),
            buildings: plan
                .buildings
                .iter()
                .map(|b| {
                    let (pts, tris) = self.ring(&b.ring);
                    BuildingJson { kind: b.kind.into(), height: b.height, pts, tris }
                })
                .collect(),
            yards: plan
                .yards
                .iter()
                .map(|r| {
                    let (pts, tris) = self.ring(r);
                    PolyJson { pts, tris }
                })
                .collect(),
            props: plan
                .props
                .iter()
                .map(|p| {
                    let [lon, lat] = self.at(p.at);
                    let d = self.en(p.dir);
                    PropJson { kind: p.kind.into(), lat, lon, dir: [d.x, d.y] }
                })
                .collect(),
            stands: plan
                .stands
                .iter()
                .enumerate()
                .map(|(i, p)| {
                    let [lon, lat] = self.at(*p);
                    StandJson { id: format!("{}", i + 1), lat, lon }
                })
                .collect(),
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
    fn every_base_is_complete_and_its_stands_reach_the_runways() {
        let set = airports();
        assert_eq!(set.list.len(), BASES.len());
        for (ap, b) in set.list.iter().zip(&BASES) {
            let plan = b.plan();
            assert_eq!(ap.ident, b.ident);
            assert_eq!(ap.runways.len(), plan.runways.len());
            assert!((ap.runways[0].heading_deg(0) - b.heading).abs() < 0.1, "{}", ap.ident);
            assert_eq!(ap.stands.len(), plan.stands.len());
            let g = Graph::build(ap);
            for rw in 0..ap.runways.len() {
                for end in 0..2 {
                    let goal = g.lineup_node(ap, rw, end).unwrap();
                    for st in &ap.stands {
                        let (lat, lon) = ap.geo_of(st.pos);
                        assert_eq!(set.pavement(lat, lon).map(|p| p.1), Some(Pave::Apron), "{} stand {}", ap.ident, st.id);
                        let route = g.route_to(st.pos, goal).unwrap_or_else(|| panic!("{} stand {} is cut off", ap.ident, st.id));
                        assert!(ap.runways[rw].contains(*route.last().unwrap()));
                    }
                }
            }
            // apron and roofs face up
            for p in ap.aprons.iter().chain(ap.buildings.iter().map(|b| &b.poly)) {
                let r = &p.ring;
                assert!((r[1] - r[0]).perp_dot(r[2] - r[1]) > 0.0, "{} winding", ap.ident);
            }
        }
    }

    #[test]
    fn runways_are_numbered_like_real_ones() {
        let set = airports();
        let names = |id: &str| set.list.iter().find(|a| a.ident == id).unwrap().runways.iter().map(|r| r.name()).collect::<Vec<_>>();
        assert_eq!(names("BSTR"), ["02/20"]);
        assert_eq!(names("RKAM"), ["18/36"]);
        assert_eq!(names("BHAL"), ["07L/25R", "07R/25L"]);
        assert_eq!(names("RVOL"), ["10R/28L", "10L/28R"]); // mirrored: the first is on the right
        assert_eq!(names("BROC"), ["05/23", "08/26"]);
    }

    #[test]
    fn bases_stand_on_level_ground_with_clear_approaches() {
        let world = World::new(&sites());
        for b in &BASES {
            let plan = b.plan();
            let ground = |p: DVec2| world.ground(b.x + p.x / 1000.0, b.y - p.y / 1000.0);
            let everything = plan.taxiways.iter().chain(&plan.aprons).chain(plan.buildings.iter().map(|b| &b.ring)).flatten();
            for p in everything.chain(plan.runways.iter().flat_map(|r| [&r.a, &r.b])) {
                let g = ground(b.en(*p));
                assert!(!g.water && (g.h - b.elev).abs() < 0.01, "{}: {:.1} m at {p:?}", b.ident, g.h);
            }
            // a 3 degree glide path from 16 km, both ways, with at least 40 m under the wheels past 2 km
            for r in &plan.runways {
                for (from, to) in [(r.a, r.b), (r.b, r.a)] {
                    let (a, z) = (b.en(from), b.en(to));
                    let out = (z - a).normalize();
                    for k in 4..32 {
                        let d = k as f64 * 500.0;
                        let g = ground(z + out * d);
                        let path = b.elev + d * 0.0524;
                        assert!(path - g.h > 40.0, "{}: ground {:.0} m under a {path:.0} m path {d:.0} m out", b.ident, g.h);
                    }
                }
            }
        }
    }
}
