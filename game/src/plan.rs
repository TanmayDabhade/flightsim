//! Flight plans, ported from src/plan.js: a departure fix off the take-off runway, then an approach to the
//! destination runway through an initial and a final approach fix on its extended centreline. Pure data and
//! geometry; the EFB shows it, the HUD and radar steer by it.

use crate::airports::{Airport, AirportSet};
use crate::geo;

/// Glide slope for every runway, degrees, and how far past the threshold the aim point sits, metres.
pub const GLIDE_DEG: f64 = 3.0;
pub const AIM: f64 = 300.0;
const IAF_D: f64 = 14_000.0;
const FAF_D: f64 = 7_000.0;
const FT: f64 = 3.280_84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WpKind {
    Dep,
    Iaf,
    Faf,
    Rwy,
}

#[derive(Clone, Debug)]
pub struct Waypoint {
    pub id: String,
    pub name: String,
    pub lat: f64,
    pub lon: f64,
    pub alt_ft: f64,
    pub kind: WpKind,
}

#[derive(Clone, Debug)]
pub struct Plan {
    pub origin: usize,
    pub dest: usize,
    /// Arrival runway and end at the destination.
    pub arr: (usize, usize),
    pub wps: Vec<Waypoint>,
    pub active: usize,
}

/// A point on a runway end's extended centreline, `d` metres before its aim point (negative: beyond it).
pub fn on_centreline(ap: &Airport, rw: usize, end: usize, d: f64) -> (f64, f64) {
    let r = &ap.runways[rw];
    let aim = r.threshold(end) + r.dir(end) * AIM;
    ap.geo_of(aim - r.dir(end) * d)
}

/// The runway end whose approach starts closest to a point, so the arrival comes in from our side.
pub fn pick_arrival(ap: &Airport, lat: f64, lon: f64) -> (usize, usize) {
    let mut best = (0, 0);
    let mut bd = f64::MAX;
    for (ri, _) in ap.runways.iter().enumerate() {
        for e in 0..2 {
            let (a, o) = on_centreline(ap, ri, e, IAF_D);
            let d = geo::distance_m(lat, lon, a, o);
            if d < bd {
                bd = d;
                best = (ri, e);
            }
        }
    }
    best
}

/// Where the departure leg ends: 5 km past the far end of the take-off runway.
pub fn departure_fix(ap: &Airport, rw: usize, end: usize) -> (f64, f64) {
    let r = &ap.runways[rw];
    on_centreline(ap, rw, end, -(r.length + 5_000.0))
}

/// Build a plan from `origin` to `dest`. `dep` is the departure runway (omit it once airborne); `from` is where
/// we are.
pub fn build(airports: &AirportSet, origin: usize, dest: usize, dep: Option<(usize, usize)>, from: (f64, f64)) -> Plan {
    build_to(airports, origin, dest, dep, from, None)
}

/// As `build`, optionally forcing the arrival runway end.
pub fn build_to(
    airports: &AirportSet,
    origin: usize,
    dest: usize,
    dep: Option<(usize, usize)>,
    from: (f64, f64),
    arrival: Option<(usize, usize)>,
) -> Plan {
    let o = &airports.list[origin];
    let d = &airports.list[dest];
    let mut wps = vec![];
    if let Some((rw, end)) = dep {
        let (lat, lon) = departure_fix(o, rw, end);
        wps.push(Waypoint { id: "DEP".into(), name: format!("{} departure", o.ident), lat, lon, alt_ft: 3000.0, kind: WpKind::Dep });
    }
    let start = wps.first().map(|w| (w.lat, w.lon)).unwrap_or(from);
    let (rw, end) = arrival.unwrap_or_else(|| pick_arrival(d, start.0, start.1));
    let name = d.runways[rw].ends[end].ident.clone();
    let tag = format!("RW{name}");
    let glide = GLIDE_DEG.to_radians().tan();
    // level at 3000 ft, or as high as a mountain field needs to meet the glide path from below
    let level = |elev: f64, above: f64| ((elev + above) * FT / 100.0).ceil().max(30.0) * 100.0;
    let (ia, io) = on_centreline(d, rw, end, IAF_D);
    let (fa, fo) = on_centreline(d, rw, end, FAF_D);
    let (ra, ro) = on_centreline(d, rw, end, AIM);
    wps.push(Waypoint { id: "IAF".into(), name: format!("{tag} initial approach"), lat: ia, lon: io, alt_ft: level(d.elev, IAF_D * glide), kind: WpKind::Iaf });
    wps.push(Waypoint {
        id: "FAF".into(),
        name: format!("{tag} final approach fix"),
        lat: fa,
        lon: fo,
        alt_ft: ((d.elev + FAF_D * glide) * FT / 10.0).round() * 10.0,
        kind: WpKind::Faf,
    });
    wps.push(Waypoint { id: tag, name: format!("{} runway {name}", d.ident), lat: ra, lon: ro, alt_ft: (d.elev * FT).round(), kind: WpKind::Rwy });
    Plan { origin, dest, arr: (rw, end), wps, active: 0 }
}

impl Plan {
    /// Move to the next waypoint once we're close to the active one (the runway completes on landing).
    pub fn sequence(&mut self, lat: f64, lon: f64) -> bool {
        let Some(w) = self.wps.get(self.active) else { return false };
        if w.kind == WpKind::Rwy {
            return false;
        }
        let reach = if w.kind == WpKind::Faf { 1200.0 } else { 2000.0 };
        if geo::distance_m(lat, lon, w.lat, w.lon) < reach {
            self.active += 1;
            return true;
        }
        false
    }

    pub fn active_wp(&self) -> Option<&Waypoint> {
        self.wps.get(self.active)
    }

    /// "KSFO DEP IAF FAF RW28R".
    pub fn route(&self, airports: &AirportSet) -> String {
        let mut s = airports.list[self.origin].ident.clone();
        for w in &self.wps {
            s.push_str(" · ");
            s.push_str(&w.id);
        }
        s
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const TWO: &str = r#"{"format":1,"airports":[
        {"ident":"KAAA","name":"A","lat":37.6,"lon":-122.3,"elev":3.0,
         "runways":[{"width":45.0,"ends":[{"ident":"09","lat":37.6,"lon":-122.31},{"ident":"27","lat":37.6,"lon":-122.29}]}]},
        {"ident":"KBBB","name":"B","lat":37.9,"lon":-122.3,"elev":10.0,
         "runways":[{"width":45.0,"ends":[{"ident":"18","lat":37.91,"lon":-122.3},{"ident":"36","lat":37.89,"lon":-122.3}]}]}]}"#;

    #[test]
    fn plan_flies_out_and_lines_up_from_our_side() {
        let set = AirportSet::parse(TWO.as_bytes()).unwrap();
        let p = build(&set, 0, 1, Some((0, 1)), (37.6, -122.3));
        let ids: Vec<&str> = p.wps.iter().map(|w| w.id.as_str()).collect();
        assert_eq!(ids, ["DEP", "IAF", "FAF", "RW36"]); // B is north of A: come in from the south, landing north
        // the departure fix is west of A (taking off on 27)
        assert!(p.wps[0].lon < -122.31);
        // the FAF sits on the 3° slope above B's elevation
        let faf = &p.wps[2];
        assert!((faf.alt_ft - (10.0 + 7000.0 * 3f64.to_radians().tan()) * FT).abs() < 10.0);
    }

    #[test]
    fn sequencing() {
        let set = AirportSet::parse(TWO.as_bytes()).unwrap();
        let mut p = build(&set, 0, 1, None, (37.6, -122.3));
        let iaf = p.wps[0].clone();
        assert!(!p.sequence(37.6, -122.3));
        assert!(p.sequence(iaf.lat, iaf.lon));
        assert_eq!(p.active_wp().unwrap().kind, WpKind::Faf);
    }
}
