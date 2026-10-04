//! Taxi routing, ported from src/taxi.js: a graph over each airport's OSM taxiway centrelines, its runway
//! centrelines and its parking stands, with Dijkstra for tower-issued routes. Everything is in the airport's
//! frame (metres east, north). Also draws the route as a line of green lights.

use std::cmp::Ordering;
use std::collections::{BinaryHeap, HashMap};

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::math::{DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

use crate::airports::{Airport, Airports, PAVE_H};
use crate::geo;
use crate::origin::EcefAnchor;

/// A runway centreline costs this much more per metre than a taxiway, so routes cross runways rather than
/// run along them.
const RUNWAY_COST: f64 = 3.0;
const SNAP: f64 = 3.0;

pub struct Graph {
    pub nodes: Vec<DVec2>,
    adj: Vec<Vec<(usize, f64)>>,
    edges: Vec<(usize, usize, f64)>,
    /// Graph node for each of the airport's stands.
    pub stand_nodes: Vec<usize>,
}

struct Line {
    a: DVec2,
    b: DVec2,
    cost: f64,
    /// Split points as (t along a->b, point).
    pts: Vec<(f64, DVec2)>,
    runway: Option<usize>,
}

fn project(a: DVec2, b: DVec2, p: DVec2) -> (f64, DVec2, f64) {
    let ab = b - a;
    let t = ((p - a).dot(ab) / ab.length_squared().max(1e-12)).clamp(0.0, 1.0);
    let q = a + ab * t;
    (t, q, q.distance(p))
}

/// Where segments p0-p1 and q0-q1 cross: (t on p, t on q).
fn intersect(p0: DVec2, p1: DVec2, q0: DVec2, q1: DVec2) -> Option<(f64, f64)> {
    let r = p1 - p0;
    let s = q1 - q0;
    let den = r.x * s.y - r.y * s.x;
    if den.abs() < 1e-9 {
        return None;
    }
    let d = q0 - p0;
    let t = (d.x * s.y - d.y * s.x) / den;
    let u = (d.x * r.y - d.y * r.x) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some((t, u))
}

impl Graph {
    pub fn build(ap: &Airport) -> Self {
        let mut lines: Vec<Line> = vec![];
        for t in &ap.taxiways {
            for w in t.pts.windows(2) {
                if w[0].distance(w[1]) > 0.1 {
                    lines.push(Line { a: w[0], b: w[1], cost: 1.0, pts: vec![], runway: None });
                }
            }
        }
        let n_taxi = lines.len();
        for (ri, r) in ap.runways.iter().enumerate() {
            lines.push(Line { a: r.ends[0].pos, b: r.ends[1].pos, cost: RUNWAY_COST, pts: vec![], runway: Some(ri) });
        }
        for l in &mut lines {
            let (a, b) = (l.a, l.b);
            l.pts.push((0.0, a));
            l.pts.push((1.0, b));
        }
        let mut spurs: Vec<(DVec2, DVec2)> = vec![];
        // taxiway ends that stop on another line (without a shared OSM node) split it
        let ends: Vec<DVec2> = ap.taxiways.iter().flat_map(|t| [t.pts[0], *t.pts.last().unwrap()]).collect();
        for p in &ends {
            for l in lines.iter_mut() {
                let (t, q, d) = project(l.a, l.b, *p);
                if d < SNAP && t > 0.0 && t < 1.0 {
                    l.pts.push((t, q));
                }
            }
        }
        // taxiways crossing a runway centreline join it there; taxiway ends inside a runway get a spur to it
        for ri in n_taxi..lines.len() {
            let (ra, rb) = (lines[ri].a, lines[ri].b);
            let rw = &ap.runways[lines[ri].runway.unwrap()];
            let mut hits = vec![];
            for (li, l) in lines[..n_taxi].iter().enumerate() {
                if let Some((t, u)) = intersect(l.a, l.b, ra, rb) {
                    hits.push((li, t, u));
                }
            }
            for (li, t, u) in hits {
                let p = ra + (rb - ra) * u;
                lines[li].pts.push((t, p));
                lines[ri].pts.push((u, p));
            }
            for p in &ends {
                if rw.contains(*p) {
                    let (u, q, d) = project(ra, rb, *p);
                    if d > 0.5 {
                        lines[ri].pts.push((u, q));
                        spurs.push((*p, q));
                    }
                }
            }
        }
        // stands connect straight across the apron to the nearest taxiway
        let mut stand_links = vec![];
        for st in &ap.stands {
            let best = lines[..n_taxi]
                .iter()
                .enumerate()
                .map(|(i, l)| (i, project(l.a, l.b, st.pos)))
                .min_by(|a, b| a.1 .2.total_cmp(&b.1 .2));
            match best {
                Some((i, (t, q, _))) => {
                    lines[i].pts.push((t, q));
                    stand_links.push(Some(q));
                }
                None => stand_links.push(None),
            }
        }

        let mut g = Graph { nodes: vec![], adj: vec![], edges: vec![], stand_nodes: vec![] };
        let mut index: HashMap<(i64, i64), usize> = HashMap::new();
        let mut node = |g: &mut Graph, p: DVec2| -> usize {
            let k = ((p.x * 2.0).round() as i64, (p.y * 2.0).round() as i64);
            *index.entry(k).or_insert_with(|| {
                g.nodes.push(p);
                g.adj.push(vec![]);
                g.nodes.len() - 1
            })
        };
        fn link(g: &mut Graph, a: usize, b: usize, cost: f64) {
            if a == b {
                return;
            }
            let w = g.nodes[a].distance(g.nodes[b]) * cost;
            g.adj[a].push((b, w));
            g.adj[b].push((a, w));
            g.edges.push((a, b, cost));
        }
        for l in &mut lines {
            l.pts.sort_by(|a, b| a.0.total_cmp(&b.0));
            for w in l.pts.windows(2) {
                let (a, b) = (node(&mut g, w[0].1), node(&mut g, w[1].1));
                link(&mut g, a, b, l.cost);
            }
        }
        for (p, q) in spurs {
            let (a, b) = (node(&mut g, p), node(&mut g, q));
            link(&mut g, a, b, 1.0);
        }
        for (st, entry) in ap.stands.iter().zip(stand_links) {
            let s = node(&mut g, st.pos);
            if let Some(q) = entry {
                let e = node(&mut g, q);
                link(&mut g, s, e, 1.0);
            }
            g.stand_nodes.push(s);
        }
        g
    }

    /// Shortest taxi route (airport-frame points) from a point to a goal node.
    pub fn route_to(&self, from: DVec2, goal: usize) -> Option<Vec<DVec2>> {
        let (ei, (_, p, _)) = self
            .edges
            .iter()
            .enumerate()
            .map(|(i, e)| (i, project(self.nodes[e.0], self.nodes[e.1], from)))
            .min_by(|a, b| a.1 .2.total_cmp(&b.1 .2))?;
        let (ea, eb, cost) = self.edges[ei];
        let mut dist = vec![f64::INFINITY; self.nodes.len()];
        let mut prev = vec![usize::MAX; self.nodes.len()];
        let mut heap = BinaryHeap::new();
        for n in [ea, eb] {
            let d = p.distance(self.nodes[n]) * cost;
            if d < dist[n] {
                dist[n] = d;
                heap.push(Item(d, n));
            }
        }
        while let Some(Item(d, u)) = heap.pop() {
            if d > dist[u] {
                continue;
            }
            if u == goal {
                break;
            }
            for &(v, w) in &self.adj[u] {
                let nd = d + w;
                if nd < dist[v] {
                    dist[v] = nd;
                    prev[v] = u;
                    heap.push(Item(nd, v));
                }
            }
        }
        if !dist[goal].is_finite() {
            return None;
        }
        let mut pts = vec![];
        let mut n = goal;
        while n != usize::MAX {
            pts.push(self.nodes[n]);
            n = prev[n];
        }
        pts.push(p);
        if from.distance(p) > 2.0 {
            pts.push(from);
        }
        pts.reverse();
        pts.dedup_by(|a, b| a.distance(*b) < 0.5);
        Some(pts)
    }

    /// The node on runway `rw`'s centreline nearest end `end`'s threshold: where you line up for take-off.
    pub fn lineup_node(&self, ap: &Airport, rw: usize, end: usize) -> Option<usize> {
        let r = &ap.runways[rw];
        let thr = r.threshold(end);
        (0..self.nodes.len())
            .filter(|&i| {
                let (s, t) = r.frame(self.nodes[i]);
                // on the centreline, but not the bare runway end (lines up where a taxiway joins instead)
                t.abs() < 0.6 && s > -1.0 && s < r.length + 1.0 && self.nodes[i].distance(thr) > 5.0
            })
            .min_by(|&a, &b| self.nodes[a].distance(thr).total_cmp(&self.nodes[b].distance(thr)))
    }

    /// The stand nearest a point: (stand index, its graph node).
    pub fn stand_near(&self, ap: &Airport, p: DVec2) -> Option<(usize, usize)> {
        (0..ap.stands.len())
            .min_by(|&a, &b| ap.stands[a].pos.distance(p).total_cmp(&ap.stands[b].pos.distance(p)))
            .map(|i| (i, self.stand_nodes[i]))
    }
}

#[derive(PartialEq)]
struct Item(f64, usize);
impl Eq for Item {}
impl Ord for Item {
    fn cmp(&self, o: &Self) -> Ordering {
        o.0.total_cmp(&self.0) // min-heap on distance
    }
}
impl PartialOrd for Item {
    fn partial_cmp(&self, o: &Self) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

/// Taxi graphs, built the first time an airport needs one.
#[derive(Resource, Default)]
pub struct TaxiGraphs(HashMap<usize, Graph>);

impl TaxiGraphs {
    pub fn get(&mut self, airports: &Airports, ap: usize) -> &Graph {
        self.0.entry(ap).or_insert_with(|| Graph::build(&airports.0.list[ap]))
    }
}

/// The current taxi route, drawn as green lights: (airport, points in its frame). `version` bumps on change.
#[derive(Resource, Default)]
pub struct TaxiRoute {
    pub route: Option<(usize, Vec<DVec2>)>,
    pub version: u64,
    drawn: u64,
}

impl TaxiRoute {
    pub fn set(&mut self, route: Option<(usize, Vec<DVec2>)>) {
        self.route = route;
        self.version += 1;
    }
}

#[derive(Component)]
struct RouteLights;

pub struct TaxiPlugin;

impl Plugin for TaxiPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<TaxiGraphs>().init_resource::<TaxiRoute>().add_systems(Update, draw_route);
    }
}

/// Rebuild the green route lights when the route changes: a small glowing block every 15 m.
fn draw_route(
    mut commands: Commands,
    mut route: ResMut<TaxiRoute>,
    airports: Res<Airports>,
    old: Query<Entity, With<RouteLights>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut mat: Local<Option<Handle<StandardMaterial>>>,
) {
    if route.drawn == route.version {
        return;
    }
    route.drawn = route.version;
    for e in &old {
        commands.entity(e).despawn();
    }
    let Some((ai, pts)) = &route.route else { return };
    let ap = &airports.0.list[*ai];
    let mat = mat
        .get_or_insert_with(|| {
            mats.add(StandardMaterial {
                base_color: Color::srgb(0.24, 1.0, 0.48),
                emissive: LinearRgba::rgb(0.6, 6.0, 1.6),
                unlit: true,
                ..default()
            })
        })
        .clone();
    let center = ap.ecef(DVec2::ZERO, ap.elev);
    let (mut pos, mut nrm, mut idx) = (vec![], vec![], vec![]);
    let mut add = |p: DVec2| {
        let (lat, lon) = ap.geo_of(p);
        let up = geo::enu(lat, lon).2;
        let c = geo::to_ecef(lat, lon, ap.elev + PAVE_H + 0.12) - center;
        let (e, n, _) = geo::enu(lat, lon);
        let s = 0.35;
        let base = pos.len() as u32;
        // a little box: 8 corners, 12 triangles (normals are only used for lighting, which it ignores)
        for (dx, dy, dz) in [(-1.0, -1.0, 0.0), (1.0, -1.0, 0.0), (1.0, 1.0, 0.0), (-1.0, 1.0, 0.0), (-1.0, -1.0, 1.0), (1.0, -1.0, 1.0), (1.0, 1.0, 1.0), (-1.0, 1.0, 1.0)] {
            let v: DVec3 = c + e * (dx * s) + n * (dy * s) + up * (dz * 0.25);
            pos.push(v.as_vec3().to_array());
            nrm.push(up.as_vec3().to_array());
        }
        for f in [[0, 1, 2, 0, 2, 3], [4, 6, 5, 4, 7, 6], [0, 4, 5, 0, 5, 1], [1, 5, 6, 1, 6, 2], [2, 6, 7, 2, 7, 3], [3, 7, 4, 3, 4, 0]] {
            idx.extend(f.iter().map(|i| base + i));
        }
    };
    for w in pts.windows(2) {
        let len = w[0].distance(w[1]);
        let mut d = 0.0;
        while d < len {
            add(w[0] + (w[1] - w[0]) * (d / len));
            d += 15.0;
        }
    }
    if let Some(last) = pts.last() {
        add(*last);
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    mesh.insert_indices(Indices::U32(idx));
    commands.spawn((RouteLights, Mesh3d(meshes.add(mesh)), MeshMaterial3d(mat), EcefAnchor(center), Transform::default(), Visibility::default(), NotShadowCaster));
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::airports::AirportSet;

    // an east-west runway with a parallel taxiway north of it, two connectors, and a stand
    const FIELD: &str = r#"{"format":1,"airports":[{"ident":"KTST","name":"T","lat":37.6,"lon":-122.3,"elev":0.0,
        "runways":[{"width":45.0,"ends":[{"ident":"09","lat":37.6,"lon":-122.31},{"ident":"27","lat":37.6,"lon":-122.29}]}],
        "taxiways":[{"width":20.0,"pts":[[-122.309,37.6015],[-122.291,37.6015]]},
                    {"width":20.0,"pts":[[-122.309,37.6015],[-122.309,37.5998]]},
                    {"width":20.0,"pts":[[-122.291,37.6015],[-122.291,37.5998]]}],
        "stands":[{"ref":"A1","lat":37.6025,"lon":-122.300}]}]}"#;

    #[test]
    fn routes_from_the_stand_to_the_runway() {
        let set = AirportSet::parse(FIELD.as_bytes()).unwrap();
        let ap = &set.list[0];
        let g = Graph::build(ap);
        let (si, sn) = g.stand_near(ap, ap.stands[0].pos).unwrap();
        assert_eq!(si, 0);
        assert_eq!(g.nodes[sn], ap.stands[0].pos);
        // take off on 27 (end 1, at the east end): line up near the east connector
        let goal = g.lineup_node(ap, 0, 1).unwrap();
        assert!(ap.runways[0].contains(g.nodes[goal]));
        let route = g.route_to(ap.stands[0].pos, goal).unwrap();
        assert!(route.len() >= 4, "{route:?}");
        assert!(route[0].distance(ap.stands[0].pos) < 1.0);
        assert!(route.last().unwrap().distance(g.nodes[goal]) < 1.0);
        // it goes east along the taxiway rather than down the runway
        let east = ap.local(37.6, -122.291);
        assert!(route.iter().any(|p| p.distance(DVec2::new(east.x, p.y)) < 2.0 && p.y > 50.0));
    }
}
