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

/// Every ring is convex; which way round it runs doesn't matter.
#[derive(Clone, Debug, Default)]
pub struct Layout {
    pub runways: Vec<Runway>,
    pub taxiways: Vec<Vec<P>>,
    pub aprons: Vec<Vec<P>>,
    pub buildings: Vec<Building>,
    pub stands: Vec<P>,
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

    /// How far everything reaches from the middle: (along, across), m.
    pub fn reach(&self) -> P {
        let runways = self.runways.iter().flat_map(|r| [r.a, r.b]);
        let rest = self.taxiways.iter().chain(&self.aprons).chain(self.buildings.iter().map(|b| &b.ring)).flatten().copied();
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
    }
    l.radar(-length * 0.5, 0.0);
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
    l.taxi(&[[120.0, 0.0], [120.0, 215.0]]);
    l.apron((55.0, 185.0), (95.0, 240.0));
    for t in [130.0, 190.0] {
        l.stands.extend([[78.0, t], [162.0, t]]);
    }
    l.tower(20.0, 150.0);
    l.build("hangar", 14.0, (205.0, 255.0), (110.0, 175.0));
    l.row("bunker", 6.0, 3, -950.0, 60.0, 36.0, (-230.0, -206.0));
    l.tanks(3, 310.0, 140.0);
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
    let s = length * 0.5 - 340.0;
    l.tower(0.0, 90.0);
    l.build("hangar", 12.0, (-80.0, -25.0), (70.0, 112.0));
    l.build("barracks", 7.0, (30.0, 75.0), (80.0, 94.0));
    l.tanks(3, 20.0, -90.0);
    l.radar(-s * 0.35, -110.0);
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
    for i in 0..n {
        // round the far side, clear of the way in
        let a = std::f64::consts::PI * (0.42 + 1.16 * i as f64 / (n as f64 - 1.0));
        let d = [-a.sin(), -a.cos()];
        let from = add(c, d, r * 0.985);
        l.aprons.push(block(from, d, (0.0, 52.0), 15.0));
        l.stands.push(add(from, d, 34.0));
    }
    l.tower(at, c[1]);
    l.build("hangar", 11.0, (at - 62.0, at - 22.0), (c[1] - 18.0, c[1] + 18.0));
    l.tanks(2, at + 28.0, c[1]);
    l.build("barracks", 7.0, (at + 70.0, at + 115.0), (t0 + 65.0, t0 + 79.0));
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
        let ab = [b[0] - a[0], b[1] - a[1]];
        let k = (((p[0] - a[0]) * ab[0] + (p[1] - a[1]) * ab[1]) / (ab[0] * ab[0] + ab[1] * ab[1])).clamp(0.0, 1.0);
        (p[0] - a[0] - ab[0] * k).hypot(p[1] - a[1] - ab[1] * k)
    }

    fn edges(ring: &[P]) -> impl Iterator<Item = (P, P)> + '_ {
        (0..ring.len()).map(|i| (ring[i], ring[(i + 1) % ring.len()]))
    }

    fn inside(p: P, ring: &[P]) -> bool {
        let side = |(a, b): (P, P)| (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0]);
        edges(ring).all(|e| side(e) >= -1e-6) || edges(ring).all(|e| side(e) <= 1e-6)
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
}
