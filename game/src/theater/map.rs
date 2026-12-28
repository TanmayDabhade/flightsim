//! The world as pure functions of position, with no engine types: two ASCII maps (assets/maps, compiled in) say what
//! kind of country each cell is, and fixed-seed noise adds the coast and hills between them. The same point gives
//! the same ground on every machine, so nothing is stored, downloaded or sent over the network.
//!
//! Map coordinates are kilometres east (`x`) and south (`y`) of the world's north-west corner. The world sits on
//! open ocean at the equator, where degrees are very nearly square. Outside the map there is only sea.

/// World size, km.
pub const SIZE: (f64, f64) = (1024.0, 896.0);
/// Latitude and longitude of the middle of the map.
pub const CENTRE: (f64, f64) = (0.0, -150.0);
/// North-west corner (km) and size of the detailed strait map.
const STRAIT: (f64, f64, f64, f64) = (416.0, 336.0, 192.0, 160.0);
/// The strait map fades into the world map over this many km inside its edge.
const STRAIT_FADE: f64 = 10.0;
/// Kilometres per degree at the equator (WGS84).
const KM_LON: f64 = 111.319_49;
const KM_LAT: f64 = 110.574_28;

/// Ground within this distance of an airfield (km) is flat at field elevation, blending out to `SITE_BLEND`.
const SITE_FLAT: f64 = 2.5;
const SITE_BLEND: f64 = 5.0;
/// Valleys are cut along runway centrelines out to about here (km), so mountain fields have clear approaches.
const APPROACH: f64 = 40.0;

/// (latitude, longitude) of a map position in km.
pub fn geo_of(x: f64, y: f64) -> (f64, f64) {
    (CENTRE.0 + (SIZE.1 * 0.5 - y) / KM_LAT, CENTRE.1 + (x - SIZE.0 * 0.5) / KM_LON)
}

/// Map position in km of a latitude and longitude.
pub fn km_of(lat: f64, lon: f64) -> (f64, f64) {
    ((lon - CENTRE.1) * KM_LON + SIZE.0 * 0.5, SIZE.1 * 0.5 - (lat - CENTRE.0) * KM_LAT)
}

/// An airfield the ground makes room for.
#[derive(Clone, Copy, Debug)]
pub struct Site {
    pub x: f64,
    pub y: f64,
    /// Field elevation, m.
    pub elev: f64,
    /// Runway heading, degrees true.
    pub heading: f64,
}

/// What a map character stands for. `land` runs from -1 (deep sea) through 0 (the waterline) to 1 (inland).
#[derive(Clone, Copy, Debug, Default)]
struct Cell {
    land: f64,
    /// Lowest ground and how far hills rise above it, m.
    base: f64,
    relief: f64,
    /// 0 rolling .. 1 sharp ridges.
    ridged: f64,
    forest: f64,
    desert: f64,
}

impl Cell {
    fn of(c: u8) -> Option<Self> {
        let cell = |land, base, relief, ridged, forest, desert| Some(Cell { land, base, relief, ridged, forest, desert });
        match c {
            b'~' => cell(-1.0, 0.0, 0.0, 0.0, 0.0, 0.0),
            b'-' => cell(-0.35, 0.0, 0.0, 0.0, 0.0, 0.0),
            b'.' => cell(0.2, 3.0, 6.0, 0.0, 0.0, 0.2),
            b',' => cell(1.0, 25.0, 60.0, 0.0, 0.15, 0.0),
            b'f' => cell(1.0, 40.0, 110.0, 0.2, 1.0, 0.0),
            b':' => cell(1.0, 50.0, 80.0, 0.1, 0.0, 1.0),
            b'h' => cell(1.0, 150.0, 450.0, 0.6, 0.45, 0.0),
            b'^' => cell(1.0, 600.0, 1800.0, 1.0, 0.1, 0.0),
            _ => None,
        }
    }

    fn add(&mut self, o: &Cell, w: f64) {
        self.land += o.land * w;
        self.base += o.base * w;
        self.relief += o.relief * w;
        self.ridged += o.ridged * w;
        self.forest += o.forest * w;
        self.desert += o.desert * w;
    }
}

struct Grid {
    w: usize,
    h: usize,
    /// Cell size, km.
    cw: f64,
    ch: f64,
    cells: Vec<Cell>,
    deep: Vec<bool>,
}

impl Grid {
    /// Rows of map characters; lines starting with `#` are comments.
    fn parse(text: &str, w: usize, h: usize, size: (f64, f64)) -> Result<Self, String> {
        let rows: Vec<&str> = text.lines().map(str::trim_end).filter(|l| !l.is_empty() && !l.starts_with('#')).collect();
        if rows.len() != h {
            return Err(format!("{} rows, expected {h}", rows.len()));
        }
        let mut cells = Vec::with_capacity(w * h);
        for (j, r) in rows.iter().enumerate() {
            if r.len() != w {
                return Err(format!("row {} has {} characters, expected {w}", j + 1, r.len()));
            }
            for (i, c) in r.bytes().enumerate() {
                cells.push(Cell::of(c).ok_or_else(|| format!("row {} column {}: unknown terrain '{}'", j + 1, i + 1, c as char))?);
            }
        }
        let deep = cells.iter().map(|c| c.land <= -1.0).collect();
        Ok(Self { w, h, cw: size.0 / w as f64, ch: size.1 / h as f64, cells, deep })
    }

    /// Cells around a point (km from the grid's corner), blended with a quadratic B-spline: smooth, no creases.
    fn sample(&self, x: f64, y: f64) -> Cell {
        let axis = |p: f64| {
            let i = p.floor();
            let t = p - i - 0.5; // -0.5..0.5 from the cell's middle
            (i as i64, [0.5 * (0.5 - t) * (0.5 - t), 0.75 - t * t, 0.5 * (0.5 + t) * (0.5 + t)])
        };
        let (i, wx) = axis(x / self.cw);
        let (j, wy) = axis(y / self.ch);
        let mut out = Cell::default();
        for (dj, wj) in wy.iter().enumerate() {
            let r = (j + dj as i64 - 1).clamp(0, self.h as i64 - 1) as usize;
            for (di, wi) in wx.iter().enumerate() {
                let c = (i + di as i64 - 1).clamp(0, self.w as i64 - 1) as usize;
                out.add(&self.cells[r * self.w + c], wi * wj);
            }
        }
        out
    }

    /// Whether every cell touching a box (km from the grid's corner; may reach outside) is deep sea.
    fn all_deep(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        let span = |a: f64, b: f64, cell: f64, n: usize| {
            let lo = (a / cell).floor().max(0.0) as usize;
            let hi = (b / cell).floor();
            (lo, if hi < 0.0 { 0 } else { (hi as usize + 1).min(n) })
        };
        let (c0, c1) = span(x0, x1, self.cw, self.w);
        let (r0, r1) = span(y0, y1, self.ch, self.h);
        (r0..r1).all(|r| (c0..c1).all(|c| self.deep[r * self.w + c]))
    }
}

/* ---------- noise ---------- */

fn hash(i: i64, j: i64, seed: u32) -> u32 {
    let mut h = (i as u32).wrapping_mul(0x9E37_79B1) ^ (j as u32).wrapping_mul(0x85EB_CA77) ^ seed.wrapping_mul(0xC2B2_AE3D);
    h = (h ^ (h >> 15)).wrapping_mul(0x2C1B_3C6D);
    h = (h ^ (h >> 12)).wrapping_mul(0x297A_2D39);
    h ^ (h >> 15)
}

/// Gradient noise, about -1..1. (Interpolating plain random values instead gives boxy ridges.)
fn noise(x: f64, y: f64, seed: u32) -> f64 {
    const D: f64 = std::f64::consts::FRAC_1_SQRT_2;
    const DIRS: [(f64, f64); 8] = [(1.0, 0.0), (D, D), (0.0, 1.0), (-D, D), (-1.0, 0.0), (-D, -D), (0.0, -1.0), (D, -D)];
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let (i, j) = (i as i64, j as i64);
    let corner = |di: i64, dj: i64| {
        let (gx, gy) = DIRS[(hash(i + di, j + dj, seed) >> 29) as usize];
        gx * (u - di as f64) + gy * (v - dj as f64)
    };
    let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let (fu, fv) = (fade(u), fade(v));
    // the raw range is about ±0.7
    1.4 * lerp(lerp(corner(0, 0), corner(1, 0), fu), lerp(corner(0, 1), corner(1, 1), fu), fv)
}

/// Layered noise centred on 0, roughly -1..1; `x` and `y` are in units of the largest wave.
fn fbm(mut x: f64, mut y: f64, octaves: u32, seed: u32) -> f64 {
    let (mut sum, mut amp, mut total) = (0.0, 1.0, 0.0);
    for k in 0..octaves {
        sum += noise(x, y, seed + k) * amp;
        total += amp;
        amp *= 0.5;
        // turned a little each time, so the grid's axes don't show
        (x, y) = (1.6 * x + 1.2 * y, 1.6 * y - 1.2 * x);
    }
    sum / total
}

/// Mountain ridges, 0 valley .. 1 crest.
fn ridges(mut x: f64, mut y: f64, octaves: u32, seed: u32) -> f64 {
    let (mut sum, mut amp, mut total, mut prev) = (0.0, 1.0, 0.0, 1.0);
    for k in 0..octaves {
        let r = 1.0 - noise(x, y, seed + k).abs().min(1.0);
        let r = r * r;
        sum += r * amp * prev;
        total += amp;
        prev = r;
        amp *= 0.5;
        (x, y) = (1.6 * x + 1.2 * y, 1.6 * y - 1.2 * x);
    }
    sum / total
}

fn smoothstep(e0: f64, e1: f64, x: f64) -> f64 {
    let t = ((x - e0) / (e1 - e0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn lerp(a: f64, b: f64, t: f64) -> f64 {
    a + (b - a) * t
}

/* ---------- the world ---------- */

/// The natural ground at a point, before airfields level it.
#[derive(Clone, Copy, Debug)]
pub struct Ground {
    /// Height above the sea, m; 0 on water.
    pub h: f64,
    pub water: bool,
    land: f64,
    forest: f64,
    desert: f64,
}

pub struct World {
    world: Grid,
    strait: Grid,
    /// Each airfield with its runway direction (x east, y south).
    sites: Vec<(Site, f64, f64)>,
}

impl World {
    pub fn new(sites: &[Site]) -> Self {
        // the maps are part of the program: a typo in one should stop it (and the tests), with the line to fix
        let grid = |name: &str, text: &str, w, h, size| Grid::parse(text, w, h, size).unwrap_or_else(|e| panic!("assets/maps/{name}: {e}"));
        Self {
            world: grid("world.txt", include_str!("../../assets/maps/world.txt"), 128, 56, SIZE),
            strait: grid("strait.txt", include_str!("../../assets/maps/strait.txt"), 96, 40, (STRAIT.2, STRAIT.3)),
            sites: sites
                .iter()
                .map(|s| {
                    let (sin, cos) = s.heading.to_radians().sin_cos();
                    (*s, sin, -cos)
                })
                .collect(),
        }
    }

    fn cell(&self, x: f64, y: f64) -> Cell {
        // push the sampling point about, so coasts and biome edges don't follow the cells
        let wx = fbm(x / 17.0, y / 17.0, 5, 11);
        let wy = fbm(x / 17.0, y / 17.0, 5, 23);
        let (sx, sy) = (x - STRAIT.0, y - STRAIT.1);
        let inside = sx.min(sy).min(STRAIT.2 - sx).min(STRAIT.3 - sy);
        let t = smoothstep(0.0, STRAIT_FADE, inside);
        let mut c = Cell::default();
        if t < 1.0 {
            c.add(&self.world.sample(x + wx * 9.0, y + wy * 9.0), 1.0 - t);
        }
        if t > 0.0 {
            c.add(&self.strait.sample(sx + wx * 2.5, sy + wy * 2.5), t);
        }
        // past the edge of the map everything sinks into the sea
        let out = (-x).max(-y).max(x - SIZE.0).max(y - SIZE.1);
        c.land = lerp(c.land, -1.0, smoothstep(-14.0, 4.0, out + wx * 14.0));
        c
    }

    pub fn ground(&self, x: f64, y: f64) -> Ground {
        let mut c = self.cell(x, y);
        // how much each airfield near here levels the ground, and the ceiling its approaches put on it
        let (mut level, mut elev, mut ceiling) = (0.0, 0.0, f64::MAX);
        for (s, dx, dy) in &self.sites {
            let (ex, ey) = (x - s.x, y - s.y);
            if ex.abs() > APPROACH || ey.abs() > APPROACH {
                continue;
            }
            let w = 1.0 - smoothstep(SITE_FLAT, SITE_BLEND, (ex * ex + ey * ey).sqrt());
            if w > level {
                (level, elev) = (w, s.elev);
            }
            let along = (ex * dx + ey * dy).abs();
            let across = (ex * dy - ey * dx).abs();
            // 25 m/km under the 52 m/km glide path, steepening once an arrival would still be level
            let rise = (along - 2.0).max(0.0) * 25.0 + (along - 18.0).max(0.0) * 150.0 + (across - 1.5).max(0.0) * 260.0;
            ceiling = ceiling.min(s.elev + rise);
        }
        c.land = lerp(c.land, c.land.max(0.8), level);
        let water = c.land <= 0.0;
        let h = if water {
            0.0
        } else {
            let mut up = 0.0;
            if c.relief > 0.0 {
                let roll = 0.5 + 0.5 * fbm(x / 9.0, y / 9.0, 6, 41);
                let ridge = if c.ridged > 0.0 { ridges(x / 12.0, y / 12.0, 6, 67) } else { 0.0 };
                up = c.base + c.relief * lerp(roll, ridge, c.ridged.min(1.0));
            }
            let natural = (c.land * 40.0).min(2.5) + smoothstep(0.0, 0.7, c.land) * up;
            lerp(natural.min(ceiling), elev, level)
        };
        Ground { h, water, land: c.land, forest: c.forest * (1.0 - level), desert: c.desert }
    }

    /// Ground colour (sRGB) at a point; `slope` is 0 flat .. 1 vertical.
    pub fn colour(&self, x: f64, y: f64, g: &Ground, slope: f64) -> [u8; 3] {
        type C = [f64; 3];
        let mix = |a: C, b: C, t: f64| [lerp(a[0], b[0], t), lerp(a[1], b[1], t), lerp(a[2], b[2], t)];
        let c: C = if g.water {
            // paler over the shallows, deep blue offshore
            let deep = [22.0, 52.0, 78.0];
            let c = mix([36.0, 88.0, 104.0], deep, smoothstep(-0.12, -0.7, g.land));
            mix([92.0, 158.0, 150.0], c, smoothstep(0.0, -0.12, g.land))
        } else {
            let broad = 0.5 + 0.5 * fbm(x / 2.3, y / 2.3, 4, 83);
            let fine = 0.5 + 0.5 * fbm(x / 0.35, y / 0.35, 3, 97);
            let grass = mix([98.0, 112.0, 62.0], [142.0, 140.0, 86.0], broad);
            let trees = mix([44.0, 66.0, 38.0], [62.0, 84.0, 46.0], fine);
            let sand = mix([200.0, 168.0, 118.0], [218.0, 190.0, 140.0], broad);
            let mut c = mix(grass, trees, smoothstep(0.45, 0.62, g.forest * 0.75 + (broad - 0.5) * 0.7 + (fine - 0.5) * 0.25));
            c = mix(c, sand, smoothstep(0.3, 0.7, g.desert + (broad - 0.5) * 0.4));
            let rock = mix([104.0, 98.0, 90.0], [134.0, 126.0, 114.0], fine);
            c = mix(c, rock, smoothstep(0.10, 0.28, slope + smoothstep(900.0, 1700.0, g.h) * 0.16));
            // snow lies lower in the north and slides off steep faces
            let snow_line = 1000.0 + y * 1.3 + (broad - 0.5) * 300.0;
            c = mix(c, [236.0, 240.0, 245.0], smoothstep(snow_line, snow_line + 180.0, g.h) * (1.0 - smoothstep(0.25, 0.5, slope)));
            mix([206.0, 192.0, 152.0], c, smoothstep(0.05, 0.16, g.land))
        };
        c.map(|v| v.round().clamp(0.0, 255.0) as u8)
    }

    /// Whether a box of map (km) is certainly nothing but deep, even sea, so it needs no fine detail.
    pub fn open_sea(&self, x0: f64, y0: f64, x1: f64, y1: f64) -> bool {
        // the noise moves samples up to about 9 km on the world map and 2.5 km in the strait, plus the blend
        let m = (22.0, 34.0);
        if !self.world.all_deep(x0 - m.0, y0 - m.1, x1 + m.0, y1 + m.1) {
            return false;
        }
        let m = (7.0, 9.0);
        let (sx, sy) = (STRAIT.0, STRAIT.1);
        let touches = x1 > sx && y1 > sy && x0 < sx + STRAIT.2 && y0 < sy + STRAIT.3;
        if touches && !self.strait.all_deep(x0 - sx - m.0, y0 - sy - m.1, x1 - sx + m.0, y1 - sy + m.1) {
            return false;
        }
        self.sites.iter().all(|(s, ..)| s.x < x0 - SITE_BLEND || s.x > x1 + SITE_BLEND || s.y < y0 - SITE_BLEND || s.y > y1 + SITE_BLEND)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn coordinates_round_trip() {
        for (x, y) in [(0.0, 0.0), (512.0, 448.0), (1024.0, 896.0), (440.0, 414.0)] {
            let (lat, lon) = geo_of(x, y);
            let (a, b) = km_of(lat, lon);
            assert!((a - x).abs() < 1e-6 && (b - y).abs() < 1e-6);
        }
        assert!(geo_of(512.0, 0.0).0 > 0.0, "north is up");
    }

    #[test]
    fn bad_maps_say_where() {
        let err = |t: &str| Grid::parse(t, 3, 2, (3.0, 2.0)).err().unwrap();
        assert!(err("# note\n~~~\n").contains("1 rows"));
        assert!(err("~~~\n~~\n").contains("row 2"));
        assert!(err("~~~\n~?~\n").contains("row 2 column 2"));
    }

    #[test]
    fn the_map_reads_as_drawn() {
        let w = World::new(&[]);
        assert!(w.ground(512.0, 200.0).water, "the Frost Sea");
        assert!(!w.ground(250.0, 440.0).water, "western mainland");
        assert!(w.ground(330.0, 830.0).desert > 0.8, "the Sahra");
        let peak = (0..40).flat_map(|i| (0..40).map(move |j| (i, j))).map(|(i, j)| w.ground(60.0 + i as f64 * 2.0, 380.0 + j as f64 * 2.0).h).fold(0.0, f64::max);
        assert!((1200.0..2600.0).contains(&peak), "western mountains reach {peak:.0} m");
        for (x, y) in [(-200.0, 400.0), (1300.0, 400.0), (500.0, -300.0), (500.0, 1200.0)] {
            assert!(w.ground(x, y).water, "nothing but sea off the map");
        }
    }

    #[test]
    fn ground_is_continuous() {
        let w = World::new(&[Site { x: 590.0, y: 370.0, elev: 900.0, heading: 180.0 }]);
        for (x0, y0) in [(400.0, 400.0), (560.0, 370.0), (40.0, 420.0)] {
            let mut last = w.ground(x0, y0).h;
            for i in 1..4000 {
                let h = w.ground(x0 + i as f64 * 0.01, y0).h;
                assert!((h - last).abs() < 40.0, "a {:.0} m step in 10 m at {:.2}, {y0}", h - last, x0 + i as f64 * 0.01);
                last = h;
            }
        }
    }

    #[test]
    fn open_sea_is_really_empty() {
        let w = World::new(&[]);
        let mut found = 0;
        for i in 0..64 {
            for j in 0..56 {
                let (x, y) = (i as f64 * 16.0, j as f64 * 16.0);
                if w.open_sea(x, y, x + 16.0, y + 16.0) {
                    found += 1;
                    for (u, v) in [(0.0, 0.0), (8.0, 8.0), (16.0, 16.0), (0.0, 16.0), (16.0, 0.0)] {
                        let g = w.ground(x + u, y + v);
                        assert!(g.water && g.land < -0.7, "{x},{y}: {}", g.land);
                    }
                }
            }
        }
        assert!(found > 100, "{found}");
        assert!(w.open_sea(-5000.0, 0.0, -4000.0, 800.0));
    }
}
