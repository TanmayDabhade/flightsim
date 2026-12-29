//! Airfield layouts as plain shapes, with no engine types. Each function draws one kind of field; bases.rs picks one
//! for every base and puts it on the map.
//!
//! A point is `[s, t]` in metres from the middle of the field: `s` along the runway heading, `t` to its right.

pub type P = [f64; 2];

pub const TAXI_WIDTH: f64 = 23.0;
/// From one stand to the next along a ramp.
const GAP: f64 = 45.0;

#[derive(Clone, Debug)]
pub struct Runway {
    pub a: P,
    pub b: P,
    pub width: f64,
}

#[derive(Clone, Debug)]
pub struct Building {
    pub kind: &'static str,
    pub height: f64,
    pub ring: Vec<P>,
}

/// Something small standing about: a vehicle, a mast, a parked car. `dir` is the way it faces.
#[derive(Clone, Debug, PartialEq)]
pub struct Prop {
    pub kind: &'static str,
    pub at: P,
    pub dir: P,
}

/// Every ring is convex; which way round it runs doesn't matter.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub runways: Vec<Runway>,
    pub taxiways: Vec<Vec<P>>,
    pub aprons: Vec<Vec<P>>,
    pub buildings: Vec<Building>,
    pub stands: Vec<P>,
    /// Roads and car parks: paved, but nothing taxies there.
    pub yards: Vec<Vec<P>>,
    pub props: Vec<Prop>,
}

fn dist(a: P, b: P) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// The point of the line `a`-`b` nearest `p`.
fn nearest(p: P, a: P, b: P) -> P {
    let ab = [b[0] - a[0], b[1] - a[1]];
    let k = ((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1]).max(1e-9);
    add(a, ab, k.clamp(0.0, 1.0))
}

fn edges(ring: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
    (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
}

fn inside(p: P, ring: &[P]) -> bool {
    let side = |(a, b): (P, P)| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
    edges(ring).all(|e| side(e) >= -1e-6) || edges(ring).all(|e| side(e) <= 1e-6)
}

/// Distance from a point to a ring, 0 inside it.
fn ring_dist(p: P, ring: &[P]) -> f64 {
    if inside(p, ring) { 0.0 } else { edges(ring).map(|(a, b)| dist(p, nearest(p, a, b))).fold(f64::MAX, f64::min) }
}

fn middle(ring: &[P]) -> P {
    let n = ring.len() as f64;
    [ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n]
}

fn add(p: P, d: P, k: f64) -> P {
    [p[0] + d[0] * k, p[1] + d[1] * k]
}

/// A quarter turn to the right.
fn right(d: P) -> P {
    [-d[1], d[0]]
}

fn unit(a: P, b: P) -> P {
    let l = (b[0] - a[0]).hypot(b[1] - a[1]);
    [(b[0] - a[0]) / l, (b[1] - a[1]) / l]
}

/// A rectangle reaching from `u.0` to `u.1` metres from `p` along `d`, and `v` either side of that line.
fn block(p: P, d: P, u: (f64, f64), v: f64) -> Vec<P> {
    let r = right(d);
    [(u.0, -v), (u.1, -v), (u.1, v), (u.0, v)].iter().map(|c| add(add(p, d, c.0), r, c.1)).collect()
}

fn rect(s: (f64, f64), t: (f64, f64)) -> Vec<P> {
    vec![[s.0, t.0], [s.1, t.0], [s.1, t.1], [s.0, t.1]]
}

impl Layout {
    fn runway(&mut self, a: P, b: P, width: f64) {
        self.runways.push(Runway { a, b, width });
    }

    fn taxi(&mut self, pts: &[P]) {
        self.taxiways.push(pts.to_vec());
    }

    fn apron(&mut self, s: (f64, f64), t: (f64, f64)) {
        self.aprons.push(rect(s, t));
    }

    fn build(&mut self, kind: &'static str, height: f64, s: (f64, f64), t: (f64, f64)) {
        self.buildings.push(Building { kind, height, ring: rect(s, t) });
    }

    fn tower(&mut self, s: f64, t: f64) {
        self.build("tower", 28.0, (s - 6.0, s + 6.0), (t - 6.0, t + 6.0));
    }

    fn round(&mut self, kind: &'static str, height: f64, c: P, r: f64) {
        let ring = (0..12).map(|i| (i as f64 * std::f64::consts::TAU / 12.0).sin_cos()).map(|(y, x)| [c[0] + r * x, c[1] + r * y]).collect();
        self.buildings.push(Building { kind, height, ring });
    }

    fn radar(&mut self, s: f64, t: f64) {
        self.round("radar", 16.0, [s, t], 9.0);
    }

    fn tanks(&mut self, n: usize, s: f64, t: f64) {
        for i in 0..n {
            self.round("tank", 11.0, [s + i as f64 * 28.0, t], 10.0);
        }
    }

    /// `n` alike buildings in a row about `mid`, `pitch` apart.
    #[allow(clippy::too_many_arguments)]
    fn row(&mut self, kind: &'static str, height: f64, n: usize, mid: f64, pitch: f64, wide: f64, t: (f64, f64)) {
        for i in 0..n {
            let s = mid + (i as f64 - (n as f64 - 1.0) * 0.5) * pitch;
            self.build(kind, height, (s - wide * 0.5, s + wide * 0.5), t);
        }
    }

    /// `n` stands in a row about `mid`.
    fn park(&mut self, n: usize, mid: f64, gap: f64, t: f64) {
        self.stands.extend((0..n).map(|i| [mid + (i as f64 - (n as f64 - 1.0) * 0.5) * gap, t]));
    }

    /// A hardened shelter with a stand at its door, reached from a point on a taxiway in direction `d`.
    fn shelter(&mut self, from: P, d: P) {
        self.aprons.push(block(from, d, (0.0, 48.0), 11.0));
        self.stands.push(add(from, d, 34.0));
        self.buildings.push(Building { kind: "shelter", height: 9.0, ring: block(from, d, (48.0, 76.0), 13.0) });
    }

    /// Shelters on both sides of a lane along the runway at `t`.
    fn shelter_lane(&mut self, n: usize, first: f64, step: f64, t: f64) {
        for i in 0..n {
            for side in [-1.0, 1.0] {
                self.shelter([first + step * i as f64, t], [0.0, side]);
            }
        }
    }

    /// A taxiway beside the runway at `t`, joined to it at each of `at`.
    fn parallel(&mut self, t: f64, runway: f64, s: (f64, f64), at: &[f64]) {
        self.taxi(&[[s.0, t], [s.1, t]]);
        for &x in at {
            self.taxi(&[[x, t], [x, runway]]);
        }
    }

    fn taxi_segments(&self) -> impl Iterator<Item = (P, P)> + '_ {
        self.taxiways.iter().flat_map(|t| t.windows(2).map(|w| (w[0], w[1])))
    }

    /// Where a stand's way out meets the nearest taxiway.
    fn way_out(&self, stand: P) -> P {
        self.taxi_segments().map(|(a, b)| nearest(stand, a, b)).min_by(|a, b| dist(*a, stand).total_cmp(&dist(*b, stand))).unwrap_or(stand)
    }

    /// Puts a thing down if it is clear of buildings, everything else and wherever aircraft park or roll.
    fn put(&mut self, kind: &'static str, at: P, dir: P, room: f64) -> bool {
        let clear = self.taxi_segments().all(|(a, b)| dist(at, nearest(at, a, b)) > TAXI_WIDTH * 0.5 + 6.0)
            && self.runways.iter().all(|r| dist(at, nearest(at, r.a, r.b)) > r.width * 0.5 + 35.0)
            && self.buildings.iter().all(|b| ring_dist(at, &b.ring) > 4.5)
            && self.props.iter().all(|p| dist(at, p.at) > room)
            && self.stands.iter().all(|s| dist(at, *s) > 11.5 && dist(at, nearest(at, *s, self.way_out(*s))) > 9.0);
        if clear {
            self.props.push(Prop { kind, at, dir });
        }
        clear
    }

    fn on_ramp(&self, p: P) -> bool {
        self.aprons.iter().any(|a| inside(p, a))
    }

    /// Whether a block of new buildings fits here, with some grass round it.
    fn free(&self, s: (f64, f64), t: (f64, f64)) -> bool {
        let ring = rect((s.0 - 14.0, s.1 + 14.0), (t.0 - 14.0, t.1 + 14.0));
        let cover = |line: (P, P), gap: f64| (0..=60).any(|k| ring_dist(add(line.0, [line.1[0] - line.0[0], line.1[1] - line.0[1]], k as f64 / 60.0), &ring) < gap);
        !self.runways.iter().any(|r| cover((r.a, r.b), 90.0))
            && !self.taxi_segments().any(|l| cover(l, 14.0))
            && !self.aprons.iter().chain(self.buildings.iter().map(|b| &b.ring)).any(|r| edges(r).any(|e| cover(e, 1.0)) || inside(middle(&ring), r))
    }

    /// Everything that makes a field look lived in: quarters with a car park, a road to the ramp, vehicles, lights.
    pub fn furnished(mut self) -> Self {
        self.forecourts();
        self.quarters();
        self.service();
        self
    }

    /// Paves the gap between each hangar's doors and the ramp.
    fn forecourts(&mut self) {
        for b in self.buildings.iter().filter(|b| b.kind == "hangar") {
            let gap = |(p, q): (P, P)| {
                let mid = add(p, [q[0] - p[0], q[1] - p[1]], 0.5);
                self.aprons.iter().map(|a| ring_dist(mid, a)).fold(f64::MAX, f64::min)
            };
            let Some((p, q)) = edges(&b.ring).min_by(|a, b| gap(*a).total_cmp(&gap(*b))) else { continue };
            let deep = gap((p, q));
            if deep < 60.0 {
                let mid = add(p, [q[0] - p[0], q[1] - p[1]], 0.5);
                let out = unit(middle(&b.ring), mid);
                self.yards.push(block(mid, out, (0.0, deep + 1.0), dist(p, q) * 0.46));
            }
        }
    }

    /// Offices, quarters, a fire station and a car park, on the nearest free ground to the ramps.
    fn quarters(&mut self) {
        let big = self.runways[0].b[0] - self.runways[0].a[0] > 2000.0;
        let (w, d) = if big { (210.0, 96.0) } else { (124.0, 84.0) };
        let ramps: Vec<P> = self.aprons.iter().filter(|a| dist(a[0], a[1]).min(dist(a[1], a[2])) > 60.0).map(|a| middle(a)).collect();
        let [along, across] = self.reach();
        let mut spots: Vec<(f64, P)> = vec![];
        for i in -60..=60 {
            for j in -60..=60 {
                let c = [i as f64 * 30.0, j as f64 * 15.0];
                if c[0].abs() < along - 150.0 && c[1].abs() < across + 140.0 {
                    let near = ramps.iter().map(|r| dist(*r, c)).fold(f64::MAX, f64::min);
                    spots.push((near, c));
                }
            }
        }
        spots.sort_by(|a, b| a.0.total_cmp(&b.0));
        let Some((_, c)) = spots.into_iter().find(|(_, c)| self.free((c[0] - w * 0.5, c[0] + w * 0.5), (c[1] - d * 0.5, c[1] + d * 0.5))) else { return };
        let (s, t) = (c[0] - w * 0.5, c[1] - d * 0.5);
        // a street down the middle, offices and the fire station on one side, quarters on the other
        self.yards.push(rect((s - 6.0, s + w + 6.0), (t + 44.0, t + 52.0)));
        self.build("garage", 8.0, (s, s + 34.0), (t + 12.0, t + 30.0));
        self.yards.push(rect((s, s + 34.0), (t + 30.0, t + 45.0)));
        for (k, kind) in [(9.0, "fire"), (25.0, "fire")] {
            self.put(kind, [s + k, t + 37.5], [0.0, 1.0], 5.0);
        }
        self.build("office", 13.0, (s + 44.0, s + 84.0), (t + 8.0, t + 24.0));
        let lots = if big { 14 } else { 8 };
        let (p0, p1) = (s + 92.0, s + 96.0 + lots as f64 * 3.2);
        let (p0, p1) = if big { (p0, p1) } else { (s + 92.0, s + 124.0) };
        self.yards.push(rect((p0, p1), (t + 14.0, t + 45.0)));
        for i in 0..lots * 2 {
            let (col, row) = (i % lots, i / lots);
            let x = p0 + 3.0 + col as f64 * (p1 - p0 - 6.0) / (lots - 1) as f64;
            if (i * 7 + 3) % 5 != 0 {
                self.put(if (i * 3) % 7 == 0 { "van" } else { "car" }, [x, t + if row == 0 { 19.0 } else { 38.0 }], [0.0, if row == 0 { -1.0 } else { 1.0 }], 2.6);
            }
        }
        if big {
            self.build("depot", 9.0, (s + 158.0, s + 206.0), (t + 10.0, t + 34.0));
        }
        let n = if big { 4 } else { 2 };
        self.row("barracks", 10.0, n, s + w * 0.5, w / n as f64, w / n as f64 - 12.0, (t + 64.0, t + 78.0));
        // the road to the ramp: along, then across, or the other way about, whichever stays clear
        let from = [s + w * 0.5, t + 48.0];
        let mut goals: Vec<P> = self.aprons.iter().filter(|a| dist(a[0], a[1]).min(dist(a[1], a[2])) > 60.0).flat_map(|a| edges(a).flat_map(|(p, q)| [0.15, 0.5, 0.85].map(|k| add(p, [q[0] - p[0], q[1] - p[1]], k))).collect::<Vec<_>>()).collect();
        goals.sort_by(|a, b| dist(*a, from).total_cmp(&dist(*b, from)));
        // crossing a taxiway only where there is no other way
        for (g, cross) in goals.iter().map(|g| (*g, false)).chain(goals.iter().map(|g| (*g, true))) {
            for gate in [s + 39.0, s + 88.0, s - 2.0, s + w + 2.0] {
                let start = [gate, t + 48.0];
                for bend in [[g[0], start[1]], [gate, g[1]]] {
                    let legs = [(start, bend), (bend, g)];
                    let open = legs.iter().all(|(a, b)| {
                        (0..=40).all(|k| {
                            let p = add(*a, [b[0] - a[0], b[1] - a[1]], k as f64 / 40.0);
                            self.buildings.iter().all(|b| ring_dist(p, &b.ring) > 4.5)
                                && self.props.iter().all(|q| dist(p, q.at) > 6.0)
                                && (cross || self.taxi_segments().all(|(a, b)| dist(p, nearest(p, a, b)) > 16.0))
                                && self.runways.iter().all(|r| dist(p, nearest(p, r.a, r.b)) > 80.0)
                        })
                    });
                    if open {
                        for (a, b) in legs {
                            if dist(a, b) > 0.5 {
                                self.yards.push(block(a, unit(a, b), (-3.5, dist(a, b) + 3.5), 3.5));
                            }
                        }
                        return;
                    }
                }
            }
        }
    }

    /// Vehicles and gear round the stands and hangars, floodlights along the ramps, a windsock.
    fn service(&mut self) {
        for (i, s) in self.stands.clone().into_iter().enumerate() {
            let q = self.way_out(s);
            if dist(q, s) < 1.0 {
                continue;
            }
            let out = unit(s, q);
            let side = right(out);
            // each kind of gear in its own place round the parked jet; what has no room is left out
            let mut near = |kind, back: f64, off: f64, dir: P, room: f64| {
                let at = add(add(s, out, -back), side, off);
                if self.on_ramp(at) {
                    self.put(kind, at, dir, room);
                }
            };
            match i % 4 {
                0 => near("fuel", 6.0, 17.5, out, 9.0),
                1 => near("tug", 14.0, 4.0, side, 6.0),
                2 => near("loader", 9.0, -15.0, out, 7.0),
                _ => near("van", 13.0, -9.0, side, 6.0),
            }
            near("power", 11.0, 8.5, side, 4.0);
            if i % 2 == 0 {
                near("cart", 12.5, -4.0, side, 4.0);
            }
        }
        // between the hangar doors, and outside the other sheds
        for b in self.buildings.clone() {
            let kinds: &[&'static str] = match b.kind {
                "hangar" => &["tug", "stairs", "cart", "van"],
                "depot" => &["truck", "truck", "loader"],
                "terminal" => &["bus", "cart", "cart", "van", "stairs"],
                "tank" | "bunker" => &["truck"],
                "barracks" | "office" => &["car", "van"],
                _ => &[],
            };
            let first = b.ring[0][0].abs() as usize % 3;
            let mut k = first;
            let c = middle(&b.ring);
            for (p, q) in edges(&b.ring) {
                let (along, len) = (unit(p, q), dist(p, q));
                let mut out = right(along);
                let mid = add(p, along, len * 0.5);
                if dist(add(mid, out, 1.0), c) < dist(mid, c) {
                    out = [-out[0], -out[1]];
                }
                if len < 12.0 || kinds.is_empty() {
                    continue;
                }
                for f in [0.12, 0.88] {
                    let at = add(add(p, along, len * f), out, 6.5);
                    let paved = self.on_ramp(at) || self.yards.iter().any(|y| inside(at, y));
                    if k < first + 2 && (paved || matches!(b.kind, "depot" | "tank" | "bunker")) && self.put(kinds[k % kinds.len()], at, along, 8.0) {
                        k += 1;
                    }
                }
            }
        }
        for a in self.aprons.clone() {
            if dist(a[0], a[1]).min(dist(a[1], a[2])) < 60.0 {
                continue;
            }
            let c = middle(&a);
            for (p, q) in edges(&a) {
                let n = (dist(p, q) / 25.0).ceil() as usize;
                for i in 0..=n {
                    let at = add(p, [q[0] - p[0], q[1] - p[1]], i as f64 / n as f64);
                    let at = add(at, unit(c, at), 3.0);
                    if !self.on_ramp(at) && !self.yards.iter().any(|y| inside(at, y)) && self.props.iter().all(|o| o.kind != "light" || dist(o.at, at) > 55.0) {
                        self.put("light", at, unit(at, c), 4.0);
                    }
                }
            }
        }
        for r in self.runways.clone() {
            let d = unit(r.a, r.b);
            for (end, d) in [(r.a, d), (r.b, [-d[0], -d[1]])] {
                for off in [-1.0, 1.0].map(|k| k * (r.width * 0.5 + 45.0)) {
                    if self.put("sock", add(add(end, d, 330.0), right(d), off), d, 6.0) {
                        break;
                    }
                }
            }
        }
    }

    /// How far everything reaches from the middle: (along, across), m.
    pub fn reach(&self) -> P {
        let runways = self.runways.iter().flat_map(|r| [r.a, r.b]);
        let rest = self.taxiways.iter().chain(&self.aprons).chain(&self.yards).chain(self.buildings.iter().map(|b| &b.ring)).flatten().copied();
        runways.chain(rest).fold([0.0, 0.0], |m, p| [f64::max(m[0], p[0].abs()), f64::max(m[1], p[1].abs())])
    }
}

/// Two parallel runways `apart` with everything between them. The second is `second` long and starts `stagger`
/// further along. `n` stands on the main ramp, `m` on the other, and `k` pairs of shelters at each end.
pub fn twin(length: f64, apart: f64, second: f64, stagger: f64, n: usize, m: usize, k: usize) -> Layout {
    let mut l = Layout::default();
    let (ra, rb) = (-apart * 0.5, apart * 0.5);
    l.runway([-length * 0.5, ra], [length * 0.5, ra], 45.0);
    l.runway([stagger - second * 0.5, rb], [stagger + second * 0.5, rb], 45.0);
    let (ta, tb) = (ra + 180.0, rb - 180.0);
    let half = n.max(m) as f64 * GAP * 0.5 + 25.0;
    let cross = half + 35.0;
    let e = length * 0.5 - 30.0;
    l.parallel(ta, ra, (-e, e), &[-e, -e * 0.4, e * 0.4, e]);
    let (e0, e1) = (stagger - second * 0.5 + 30.0, stagger + second * 0.5 - 30.0);
    l.parallel(tb, rb, (e0.min(-cross), e1.max(cross)), &[e0, e0 + (e1 - e0) * 0.35, e1]);
    for s in [-cross, cross] {
        l.taxi(&[[s, ta], [s, tb]]);
        let far = s.signum() * (cross + 70.0 + k as f64 * 60.0);
        l.taxi(&[[s, 0.0], [far, 0.0]]);
        for i in 0..k {
            for side in [-1.0, 1.0] {
                l.shelter([s + s.signum() * (60.0 + 60.0 * i as f64), 0.0], [0.0, side]);
            }
        }
        l.row("bunker", 6.0, 3, far + s.signum() * 170.0, 60.0, 36.0, (-12.0, 12.0));
    }
    let w = n as f64 * GAP * 0.5 + 20.0;
    l.apron((-w, w), (ta, ta + 125.0));
    l.park(n, 0.0, GAP, ta + 85.0);
    l.row("hangar", 16.0, n / 4, 0.0, 90.0, 64.0, (ta + 135.0, ta + 185.0));
    l.tower(-w + 6.0, ta + 160.0);
    if m > 0 {
        let w = m as f64 * GAP * 0.5 + 20.0;
        l.apron((-w, w), (tb - 110.0, tb));
        l.park(m, 0.0, GAP, tb - 75.0);
        l.row("depot", 11.0, m / 3, -w * 0.3, 70.0, 50.0, (tb - 150.0, tb - 122.0));
        l.tanks(3, w * 0.55, tb - 136.0);
    } else {
        l.row("barracks", 12.0, 5, 0.0, 75.0, 55.0, (tb - 75.0, tb - 57.0));
        l.tanks(4, 200.0, tb - 66.0);
    }
    l.radar(-length * 0.5, 0.0);
    l
}

/// Three runways round a triangle, one into the wind whatever it does, with the ramps in the middle. Their ends stop
/// short of the corners, so none crosses another.
pub fn triangle(length: f64) -> Layout {
    let mut l = Layout::default();
    let side = length + 700.0;
    let deep = side * 0.75f64.sqrt() / 3.0; // from the middle to each side
    let mut inner = vec![];
    for k in 0..3 {
        let (sin, cos) = (k as f64 * std::f64::consts::TAU / 3.0).sin_cos();
        let (d, out) = ([cos, sin], [sin, -cos]);
        let mid = add([0.0, 0.0], out, deep);
        let (a, b) = (add(mid, d, -length * 0.5), add(mid, d, length * 0.5));
        l.runway(a, b, 45.0);
        let e = length * 0.5 - 30.0;
        let lane = |u: f64| add(add(mid, d, u), out, -170.0);
        for u in [-e, 0.0, e] {
            l.taxi(&[add(mid, d, u), lane(u)]);
        }
        inner.extend([lane(-e), lane(e)]);
    }
    inner.push(inner[0]);
    l.taxi(&inner);
    // the ramps back on to each other across a street of hangars
    let top = -deep + 170.0;
    l.apron((-330.0, 330.0), (top, top + 125.0));
    l.park(14, 0.0, GAP, top + 88.0);
    l.row("hangar", 16.0, 5, 0.0, 100.0, 70.0, (top + 137.0, top + 187.0));
    l.tower(-310.0, top + 165.0);
    let low = top + 330.0;
    l.taxi(&[[-420.0, top], [-420.0, low], [420.0, low], [420.0, top]]);
    l.apron((-250.0, 250.0), (low - 110.0, low));
    l.park(10, 0.0, GAP, low - 78.0);
    for i in 0..6 {
        l.shelter([-155.0 + 62.0 * i as f64, low], [0.0, 1.0]);
    }
    l.tanks(4, 285.0, top + 165.0);
    l.radar(560.0, top + 120.0);
    l.row("bunker", 6.0, 3, -580.0, 60.0, 36.0, (top + 60.0, top + 84.0));
    l
}

/// Two runways opening like a V from one end, the ramp in the mouth of it.
pub fn open_v(length: f64, second: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, e) = (-560.0, length * 0.5 - 30.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 45.0);
    let t1 = t0 + 180.0;
    let (p, d) = ([-700.0, -50.0], [0.75f64.sqrt(), 0.5]);
    let (q, n) = (add(p, d, 30.0), [0.5, -(0.75f64.sqrt())]);
    l.runway(p, add(p, d, second), 45.0);
    let (near, far) = (add(q, n, 160.0), add(add(p, d, second - 30.0), n, 160.0));
    l.parallel(t1, t0, (-e, e), &[-e, -300.0, 550.0, e]);
    // the second runway's own taxiway, and the way down to the first
    l.taxi(&[near, far]);
    for u in [0.0, (second - 60.0) * 0.55, second - 60.0] {
        l.taxi(&[add(near, d, u), add(add(near, d, u), n, -160.0)]);
    }
    l.taxi(&[near, [near[0], t1]]);
    for i in 0..9 {
        l.shelter(add(near, d, 780.0 + 60.0 * i as f64), n);
    }
    l.apron((60.0, 640.0), (t1, t1 + 130.0));
    l.park(12, 350.0, GAP, t1 + 88.0);
    l.row("hangar", 16.0, 4, 390.0, 95.0, 66.0, (t1 + 142.0, t1 + 192.0));
    l.tower(150.0, t1 + 165.0);
    l.row("barracks", 12.0, 3, -120.0, 75.0, 52.0, (t1 + 40.0, t1 + 58.0));
    l.tanks(4, -160.0, t1 + 100.0);
    l.radar(1150.0, t1 + 160.0);
    l.row("bunker", 6.0, 4, -1050.0, 60.0, 36.0, (t1 + 120.0, t1 + 144.0));
    l
}

/// One runway, and a taxiway that swings out in a wide arc with shelters round the outside and the ramp inside.
pub fn crescent(length: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1, e) = (-300.0, -120.0, length * 0.5 - 30.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 45.0);
    l.parallel(t1, t0, (-e, e), &[-e, -520.0, 520.0, e]);
    let arc: Vec<P> = (0..=24)
        .map(|i| {
            let (sin, cos) = (i as f64 * std::f64::consts::PI / 24.0).sin_cos();
            [-560.0 * cos, t1 + 470.0 * sin]
        })
        .collect();
    for i in 4..20 {
        let (a, b) = (arc[i], arc[i + 1]);
        let d = unit(a, b);
        l.shelter([(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5], [d[1], -d[0]].map(|v| -v));
    }
    l.taxi(&arc);
    l.apron((-250.0, 250.0), (t1, t1 + 125.0));
    l.park(10, 0.0, GAP, t1 + 85.0);
    l.row("hangar", 16.0, 3, 0.0, 95.0, 66.0, (t1 + 138.0, t1 + 188.0));
    l.tower(-190.0, t1 + 165.0);
    l.row("barracks", 12.0, 3, 0.0, 75.0, 52.0, (t1 + 245.0, t1 + 263.0));
    l.tanks(3, 175.0, t1 + 165.0);
    l.row("bunker", 6.0, 4, 1050.0, 60.0, 36.0, (t1 + 130.0, t1 + 154.0));
    l.radar(-1000.0, t1 + 200.0);
    l
}

/// Three lanes running back from the taxiway like the teeth of a comb, stands both sides of each, big hangars between.
pub fn comb(length: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1, e) = (-280.0, -100.0, length * 0.5 - 30.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 45.0);
    l.parallel(t1, t0, (-e, e), &[-e, -200.0, 200.0, e]);
    let back = t1 + 390.0;
    for s in [-400.0, 0.0, 400.0] {
        l.taxi(&[[s, t1], [s, back]]);
        l.apron((s - 62.0, s + 62.0), (t1 + 45.0, t1 + 300.0));
        for i in 0..5 {
            for side in [-40.0, 40.0] {
                l.stands.push([s + side, t1 + 75.0 + i as f64 * 48.0]);
            }
        }
    }
    l.taxi(&[[-400.0, back], [400.0, back]]);
    for s in [-200.0, 200.0] {
        l.build("hangar", 24.0, (s - 110.0, s + 110.0), (t1 + 60.0, t1 + 140.0));
        l.build("hangar", 24.0, (s - 110.0, s + 110.0), (t1 + 190.0, t1 + 270.0));
    }
    l.tower(-520.0, t1 + 60.0);
    l.tanks(4, 520.0, t1 + 70.0);
    l.tanks(4, 520.0, t1 + 105.0);
    l.row("barracks", 12.0, 4, -640.0, 75.0, 52.0, (t1 + 150.0, t1 + 168.0));
    l.row("depot", 11.0, 3, 640.0, 80.0, 60.0, (t1 + 190.0, t1 + 225.0));
    l.radar(-1100.0, t1 + 150.0);
    l
}

/// A bomber field: an extra-wide runway, one enormous ramp at one end, and fighters in shelters at the other.
pub fn bomber(length: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1, e) = (-300.0, -110.0, length * 0.5 - 35.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 60.0);
    l.parallel(t1, t0, (-e, e), &[-e, -350.0, e]);
    l.apron((-1180.0, -300.0), (t1, t1 + 190.0));
    l.park(11, -740.0, 76.0, t1 + 105.0);
    l.row("hangar", 30.0, 5, -740.0, 170.0, 130.0, (t1 + 210.0, t1 + 300.0));
    l.tower(-200.0, t1 + 90.0);
    l.row("barracks", 12.0, 2, -100.0, 75.0, 52.0, (t1 + 180.0, t1 + 198.0));
    // the fighters' lane loops back to the taxiway
    l.taxi(&[[300.0, t1], [300.0, t1 + 200.0], [900.0, t1 + 200.0], [900.0, t1]]);
    for i in 0..9 {
        l.shelter([360.0 + 60.0 * i as f64, t1 + 200.0], [0.0, 1.0]);
    }
    l.tanks(6, 520.0, t1 + 100.0);
    l.row("bunker", 6.0, 6, 1200.0, 60.0, 36.0, (t1 + 170.0, t1 + 194.0));
    l.radar(0.0, t1 + 330.0);
    l
}

/// A port: two ramps either side of the tower, with a road of warehouses behind them.
pub fn harbour(length: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1, e) = (-280.0, -110.0, length * 0.5 - 30.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 45.0);
    l.parallel(t1, t0, (-e, e), &[-e, -150.0, 150.0, e]);
    for s in [-460.0, 460.0] {
        l.apron((s - 190.0, s + 190.0), (t1, t1 + 125.0));
        l.park(7, s, 50.0, t1 + 85.0);
        l.row("hangar", 16.0, 2, s, 130.0, 80.0, (t1 + 138.0, t1 + 188.0));
    }
    l.taxi(&[[-700.0, t1], [-700.0, t1 + 215.0], [700.0, t1 + 215.0], [700.0, t1]]);
    l.tower(0.0, t1 + 90.0);
    l.row("barracks", 12.0, 2, 0.0, 130.0, 60.0, (t1 + 140.0, t1 + 160.0));
    l.row("depot", 13.0, 6, -160.0, 105.0, 80.0, (t1 + 250.0, t1 + 285.0));
    l.row("depot", 13.0, 6, -160.0, 105.0, 80.0, (t1 + 310.0, t1 + 345.0));
    l.tanks(5, 300.0, t1 + 275.0);
    l.tanks(5, 300.0, t1 + 320.0);
    l.radar(-950.0, t1 + 120.0);
    l
}

/// A port with the runway between its two halves: a long ramp on one side, shelters and stores across from it.
pub fn split(length: f64) -> Layout {
    let mut l = Layout::default();
    let e = length * 0.5 - 30.0;
    l.runway([-length * 0.5, 0.0], [length * 0.5, 0.0], 45.0);
    l.parallel(170.0, 0.0, (-e, e), &[-e, -250.0, 420.0, e]);
    l.apron((-420.0, 420.0), (170.0, 290.0));
    l.park(16, 0.0, 50.0, 255.0);
    l.row("hangar", 18.0, 5, 40.0, 120.0, 90.0, (302.0, 352.0));
    l.tower(-330.0, 325.0);
    l.row("depot", 13.0, 8, 0.0, 105.0, 80.0, (400.0, 435.0));
    l.tanks(4, 520.0, 330.0);
    l.taxi(&[[-420.0, 0.0], [-420.0, -190.0], [700.0, -190.0], [700.0, 0.0]]);
    for i in 0..8 {
        l.shelter([-330.0 + 62.0 * i as f64, -190.0], [0.0, -1.0]);
    }
    l.row("bunker", 6.0, 4, 420.0, 60.0, 36.0, (-270.0, -246.0));
    l.radar(-900.0, -200.0);
    l
}

/// A mountain base: a tight lane under a cliff with shelters dug into it, and a small pad across the runway.
pub fn mountain(length: f64) -> Layout {
    let mut l = Layout::default();
    let e = length * 0.5 - 30.0;
    l.runway([-length * 0.5, 0.0], [length * 0.5, 0.0], 45.0);
    l.parallel(-150.0, 0.0, (-e, 450.0), &[-e, -300.0, 450.0]);
    for i in 0..10 {
        l.shelter([-690.0 + 105.0 * i as f64, -150.0], [0.0, -1.0]);
    }
    // the open ramp, across the runway from the cliff
    l.taxi(&[[-150.0, 0.0], [-150.0, 140.0], [250.0, 140.0], [250.0, 0.0]]);
    l.apron((-130.0, 230.0), (140.0, 250.0));
    l.park(7, 50.0, GAP, 215.0);
    l.row("hangar", 14.0, 3, 50.0, 85.0, 62.0, (262.0, 308.0));
    l.tower(-155.0, 230.0);
    l.row("bunker", 6.0, 3, -950.0, 60.0, 36.0, (-230.0, -206.0));
    l.tanks(3, 290.0, 230.0);
    l.radar(700.0, 160.0);
    l
}

/// A civil airport: a terminal with two piers, fast turn-offs from the runway, cargo at one end and light aircraft at
/// the other.
pub fn civil(length: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1, e) = (-360.0, -180.0, length * 0.5 - 30.0);
    let lane = t1 + 85.0;
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 45.0);
    l.parallel(t1, t0, (-e, e), &[-e, e]);
    for s in [-1.0, 1.0] {
        l.taxi(&[[s * 330.0, t0], [s * 640.0, t1]]);
        l.taxi(&[[s * 420.0, t1], [s * 420.0, lane]]);
    }
    l.taxi(&[[-420.0, lane], [420.0, lane]]);
    l.apron((-400.0, 400.0), (lane, lane + 215.0));
    for s in [-170.0, 170.0] {
        l.build("terminal", 12.0, (s - 13.0, s + 13.0), (lane + 45.0, lane + 215.0));
        for side in [-1.0, 1.0] {
            l.stands.extend([70.0, 122.0, 174.0].map(|t| [s + side * 42.0, lane + t]));
        }
    }
    l.build("terminal", 20.0, (-300.0, 300.0), (lane + 215.0, lane + 275.0));
    l.tower(350.0, lane + 245.0);
    // cargo
    l.apron((740.0, 1080.0), (t1, t1 + 120.0));
    l.park(4, 910.0, 75.0, t1 + 80.0);
    l.row("depot", 15.0, 3, 910.0, 115.0, 95.0, (t1 + 132.0, t1 + 182.0));
    // light aircraft
    l.apron((-1000.0, -740.0), (t1, t1 + 95.0));
    l.park(5, -870.0, 48.0, t1 + 65.0);
    l.row("hangar", 9.0, 5, -870.0, 48.0, 36.0, (t1 + 105.0, t1 + 135.0));
    l.tanks(4, 560.0, t1 + 150.0);
    l.radar(-560.0, t1 + 200.0);
    l
}

/// A strip with a short taxiway beside the middle of it and one row of stands, `shift` metres along from the middle.
pub fn strip_side(length: f64, n: usize, shift: f64) -> Layout {
    let mut l = Layout::default();
    let (t0, t1) = (-150.0, 0.0);
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 30.0);
    let w = n as f64 * GAP * 0.5 + 20.0;
    let (s0, s1) = (shift - w - 60.0, shift + w + 60.0);
    l.parallel(t1, t0, (s0, s1), &[s0, s1]);
    l.apron((shift - w, shift + w), (t1, t1 + 105.0));
    l.park(n, shift, GAP, t1 + 72.0);
    l.row("hangar", 12.0, 2, shift - 40.0, 75.0, 50.0, (t1 + 116.0, t1 + 156.0));
    l.tower(shift + w - 30.0, t1 + 130.0);
    l.tanks(2, shift - w - 5.0, t1 + 135.0);
    l
}

/// A strip with a single way in and out: aircraft roll back down the runway and turn on a loop at each end.
pub fn strip_backtrack(length: f64, n: usize, at: f64) -> Layout {
    let mut l = Layout::default();
    let t0 = -100.0;
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 30.0);
    for d in [-1.0, 1.0] {
        let s = d * (length * 0.5 - 30.0);
        l.taxi(&[[s, t0], [s, t0 - 75.0], [s - d * 90.0, t0 - 75.0], [s - d * 90.0, t0]]);
    }
    // a square apron, stands facing each other across the lane
    let rows = n.div_ceil(2);
    let deep = 40.0 + rows as f64 * 48.0;
    l.taxi(&[[at, t0], [at, 10.0 + deep - 30.0]]);
    l.apron((at - 65.0, at + 65.0), (10.0, 10.0 + deep));
    for i in 0..n {
        l.stands.push([at + if i % 2 == 0 { -41.0 } else { 41.0 }, 48.0 + (i / 2) as f64 * 48.0]);
    }
    l.build("hangar", 12.0, (at - 130.0, at - 80.0), (30.0, 80.0));
    l.build("hangar", 12.0, (at - 30.0, at + 30.0), (22.0 + deep, 64.0 + deep));
    l.build("barracks", 7.0, (at + 80.0, at + 125.0), (30.0, 44.0));
    l.tower(at + 95.0, 75.0);
    l.tanks(2, at - 118.0, 105.0);
    l
}

/// A strip with two small dispersals, one near each end and on opposite sides, so one raid can't reach both.
pub fn strip_ends(length: f64, n: usize) -> Layout {
    let mut l = Layout::default();
    l.runway([-length * 0.5, 0.0], [length * 0.5, 0.0], 30.0);
    let each = n.div_ceil(2);
    for d in [-1.0, 1.0] {
        let s = d * (length * 0.5 - 30.0);
        let len = 80.0 + each as f64 * 56.0;
        l.taxi(&[[s, 0.0], [s, d * 130.0], [s - d * len, d * 130.0], [s - d * len, 0.0]]);
        for i in 0..each {
            l.shelter([s - d * (68.0 + 56.0 * i as f64), d * 130.0], [0.0, d]);
        }
    }
    // the open ramp between them, beside the middle of the runway
    l.taxi(&[[-125.0, 0.0], [-125.0, 130.0], [125.0, 130.0], [125.0, 0.0]]);
    l.apron((-110.0, 110.0), (130.0, 235.0));
    l.park(4, 0.0, GAP, 203.0);
    l.row("hangar", 12.0, 2, -20.0, 78.0, 54.0, (246.0, 288.0));
    l.tower(75.0, 262.0);
    l.tanks(3, -205.0, 215.0);
    l.radar(-160.0, -110.0);
    l
}

/// A strip with a round loop off its middle, stands on pads all round the outside.
pub fn strip_loop(length: f64, n: usize, at: f64) -> Layout {
    let mut l = Layout::default();
    let t0 = -130.0;
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 30.0);
    let r = 60.0 + 13.0 * n as f64;
    let c = [at, t0 + 95.0 + r];
    let ring: Vec<P> = (0..=20).map(|i| (i as f64 * std::f64::consts::TAU / 20.0).sin_cos()).map(|(sin, cos)| [c[0] - r * sin, c[1] - r * cos]).collect();
    l.taxi(&ring);
    l.taxi(&[[at, t0], ring[0]]);
    // pads down both sides of the loop, and an open ramp along the far edge of it
    let pads = n - 4;
    for i in 0..pads {
        let a = std::f64::consts::PI * (0.36 + 0.2 * (i / 2) as f64) * if i % 2 == 0 { 1.0 } else { -1.0 };
        let d = [-a.sin(), -a.cos()];
        let from = add(c, d, r * 0.985);
        l.aprons.push(block(from, d, (0.0, 52.0), 15.0));
        l.stands.push(add(from, d, 34.0));
    }
    let far = c[1] + r;
    l.taxi(&[[at - 120.0, far], [at, far], [at + 120.0, far]]); // through the loop's own corner, to join it
    l.apron((at - 115.0, at + 115.0), (far, far + 105.0));
    l.park(4, at, GAP, far + 72.0);
    l.row("hangar", 12.0, 2, at - 25.0, 78.0, 54.0, (far + 116.0, far + 158.0));
    l.tower(at + 75.0, far + 132.0);
    l.tanks(3, at - 28.0, c[1]);
    l
}

/// A strip with its ramp set at an angle, reached by slanting taxiways from both directions.
pub fn strip_slant(length: f64, n: usize, at: f64) -> Layout {
    let mut l = Layout::default();
    let t0 = -140.0;
    l.runway([-length * 0.5, t0], [length * 0.5, t0], 30.0);
    let d = [0.75f64.sqrt(), 0.5];
    let long = 130.0 + n as f64 * GAP;
    let (a, b) = ([at - 200.0, t0], add([at - 200.0, t0], d, 110.0 + long));
    l.taxi(&[a, b]);
    l.taxi(&[b, [b[0] + 120.0, t0]]);
    // the ramp lies along the slanting taxiway, on its far side
    let out = right(d);
    let mid = add(a, d, 150.0 + n as f64 * GAP * 0.5);
    l.aprons.push(block(mid, out, (0.0, 100.0), n as f64 * GAP * 0.5 + 15.0));
    for i in 0..n {
        l.stands.push(add(add(mid, out, 68.0), d, (i as f64 - (n as f64 - 1.0) * 0.5) * GAP));
    }
    for k in [-38.0, 38.0] {
        l.buildings.push(Building { kind: "hangar", height: 12.0, ring: block(add(mid, d, k), out, (112.0, 152.0), 26.0) });
    }
    l.buildings.push(Building { kind: "barracks", height: 7.0, ring: block(add(mid, d, 110.0), out, (115.0, 130.0), 22.0) });
    l.tower(b[0] - 20.0, b[1] + 60.0);
    l.tanks(2, b[0] + 90.0, b[1] - 20.0);
    l
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<(&'static str, Layout)> {
        crate::bases::BASES.iter().map(|b| (b.ident, b.plan())).collect()
    }

    fn seg_dist(p: P, a: P, b: P) -> f64 {
        dist(p, nearest(p, a, b))
    }

    /// Points every couple of metres over a convex ring.
    fn fill(ring: &[P]) -> Vec<P> {
        let mut out: Vec<P> = edges(ring).flat_map(|(a, b)| (0..20).map(move |k| add(a, [b[0] - a[0], b[1] - a[1]], k as f64 / 20.0))).collect();
        let n = ring.len() as f64;
        out.push([ring.iter().map(|p| p[0]).sum::<f64>() / n, ring.iter().map(|p| p[1]).sum::<f64>() / n]);
        out
    }

    fn segments(l: &Layout) -> Vec<(P, P)> {
        l.taxiways.iter().flat_map(|t| t.windows(2).map(|w| (w[0], w[1]))).collect()
    }

    #[test]
    fn nothing_stands_on_pavement_or_on_anything_else() {
        for (id, l) in all() {
            for (i, b) in l.buildings.iter().enumerate() {
                for p in fill(&b.ring) {
                    for r in &l.runways {
                        assert!(seg_dist(p, r.a, r.b) > r.width * 0.5 + 40.0, "{id}: {} {i} at {p:?} is too close to a runway", b.kind);
                    }
                    for (a, z) in segments(&l) {
                        assert!(seg_dist(p, a, z) > TAXI_WIDTH * 0.5 + 6.0, "{id}: {} {i} at {p:?} is on a taxiway", b.kind);
                    }
                    for s in &l.stands {
                        assert!((p[0] - s[0]).hypot(p[1] - s[1]) > 13.0, "{id}: {} {i} at {p:?} is on stand {s:?}", b.kind);
                    }
                    for (j, o) in l.buildings.iter().enumerate() {
                        // the terminal's piers grow out of it
                        assert!(i == j || b.kind == "terminal" || !inside(p, &o.ring), "{id}: {} {i} is in {} {j}", b.kind, o.kind);
                    }
                }
            }
            for (i, a) in l.stands.iter().enumerate() {
                assert!(l.aprons.iter().any(|r| inside(*a, r)), "{id}: stand {i} is on the grass");
                for b in &l.stands[..i] {
                    assert!((a[0] - b[0]).hypot(a[1] - b[1]) > 30.0, "{id}: stands {a:?} and {b:?} are too close");
                }
                for r in &l.runways {
                    assert!(seg_dist(*a, r.a, r.b) > 100.0, "{id}: stand {i} is by the runway");
                }
            }
        }
    }

    #[test]
    fn every_stand_can_taxi_to_every_runway() {
        for (id, l) in all() {
            let segs = segments(&l);
            let touch = |a: (P, P), b: (P, P)| [seg_dist(a.0, b.0, b.1), seg_dist(a.1, b.0, b.1), seg_dist(b.0, a.0, a.1), seg_dist(b.1, a.0, a.1)].into_iter().fold(f64::MAX, f64::min) < 1.0;
            let mut seen = vec![false; segs.len()];
            let mut next = vec![0];
            seen[0] = true;
            while let Some(i) = next.pop() {
                for j in 0..segs.len() {
                    if !seen[j] && touch(segs[i], segs[j]) {
                        seen[j] = true;
                        next.push(j);
                    }
                }
            }
            // two halves with only the runway between them are joined by it
            let on = |r: &Runway, s: &(P, P)| seg_dist(s.0, r.a, r.b).min(seg_dist(s.1, r.a, r.b)) < 1.0;
            for r in &l.runways {
                assert!(segs.iter().zip(&seen).any(|(s, k)| *k && on(r, s)), "{id}: a runway has no taxiway");
            }
            for i in 0..segs.len() {
                let mut group = vec![i];
                let mut k = 0;
                while k < group.len() {
                    for j in 0..segs.len() {
                        if !group.contains(&j) && touch(segs[group[k]], segs[j]) {
                            group.push(j);
                        }
                    }
                    k += 1;
                }
                assert!(group.iter().any(|&g| l.runways.iter().any(|r| on(r, &segs[g]))), "{id}: taxiway {:?} leads nowhere", segs[i]);
            }
            for s in &l.stands {
                // the way out is straight to the nearest taxiway, and must not go through a wall
                let q = segs
                    .iter()
                    .map(|(a, b)| {
                        let ab = [b[0] - a[0], b[1] - a[1]];
                        let k = (((s[0] - a[0]) * ab[0] + (s[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
                        add(*a, ab, k)
                    })
                    .min_by(|a, b| (a[0] - s[0]).hypot(a[1] - s[1]).total_cmp(&(b[0] - s[0]).hypot(b[1] - s[1])))
                    .unwrap();
                for k in 0..=40 {
                    let p = add(*s, [q[0] - s[0], q[1] - s[1]], k as f64 / 40.0);
                    assert!(!l.buildings.iter().any(|b| inside(p, &b.ring)), "{id}: stand {s:?} is walled in");
                }
            }
        }
    }

    #[test]
    fn no_two_fields_are_alike() {
        let all = all();
        for (i, (a, x)) in all.iter().enumerate() {
            for (b, y) in &all[..i] {
                assert!(x.taxiways != y.taxiways || x.stands != y.stands, "{a} and {b} are the same");
            }
        }
    }

    #[test]
    fn every_field_has_a_ramp_hangars_buildings_and_vehicles() {
        for (id, l) in all() {
            let count = |kind: &str| l.buildings.iter().filter(|b| b.kind == kind).count();
            let ramp = l.aprons.iter().map(|a| l.stands.iter().filter(|s| inside(**s, a)).count()).max().unwrap();
            assert!(ramp >= 4, "{id}: the biggest ramp holds {ramp}");
            assert!(count("hangar") >= 2, "{id}: {} hangars", count("hangar"));
            for kind in ["tower", "office", "garage", "barracks", "tank"] {
                assert!(count(kind) >= 1, "{id} has no {kind}");
            }
            assert!(l.yards.len() >= 4, "{id}: no road from the quarters to the ramp");
            let props = |kinds: &[&str]| l.props.iter().filter(|p| kinds.contains(&p.kind)).count();
            assert!(props(&["fuel", "tug", "loader", "van", "truck", "stairs", "bus", "fire"]) >= 7, "{id}: {} vehicles", props(&["fuel", "tug", "loader", "van", "truck", "stairs", "bus", "fire"]));
            assert!(props(&["fuel"]) >= 1 && props(&["light"]) >= 3 && props(&["sock"]) >= 1, "{id}");
            for p in &l.props {
                for (a, b) in segments(&l) {
                    assert!(seg_dist(p.at, a, b) > 17.0, "{id}: a {} is on a taxiway", p.kind);
                }
                assert!(l.stands.iter().all(|s| dist(*s, p.at) > 11.0), "{id}: a {} is on a stand", p.kind);
            }
        }
    }
}
