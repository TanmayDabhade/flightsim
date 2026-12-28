//! A small CPU 2-D canvas (anti-aliased lines, filled polygons, discs and rings) for the radar, the flight
//! bag's moving map and the airport diagrams; the pixels are copied into a Bevy `Image` shown by the UI.
//! Also the basemap: a picture of the whole world, drawn from the same map as the ground.

use std::sync::{Arc, OnceLock};

use bevy::asset::RenderAssetUsages;
use bevy::math::{DVec2, Vec2};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};
use bevy::tasks::AsyncComputeTaskPool;

use crate::airports::Airport;
use crate::theater::map::{self, World as Map};

pub type Rgba = [u8; 4];

pub const fn hex(c: u32, a: u8) -> Rgba {
    [(c >> 16) as u8, (c >> 8) as u8, c as u8, a]
}

pub struct Canvas {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

impl Canvas {
    pub fn new(w: usize, h: usize) -> Self {
        Self { w, h, px: vec![0; w * h * 4] }
    }

    pub fn clear(&mut self, c: Rgba) {
        for p in self.px.chunks_exact_mut(4) {
            p.copy_from_slice(&c);
        }
    }

    /// Source-over blend of `c` with extra coverage `cov` (0..1) at a pixel.
    #[inline]
    pub fn blend(&mut self, x: i32, y: i32, c: Rgba, cov: f32) {
        if x < 0 || y < 0 || x >= self.w as i32 || y >= self.h as i32 || cov <= 0.0 {
            return;
        }
        let i = (y as usize * self.w + x as usize) * 4;
        let a = (c[3] as f32 / 255.0) * cov.min(1.0);
        let d = &mut self.px[i..i + 4];
        for k in 0..3 {
            d[k] = (d[k] as f32 + (c[k] as f32 - d[k] as f32) * a).round() as u8;
        }
        d[3] = (d[3] as f32 + (255.0 - d[3] as f32) * a).round() as u8;
    }

    pub fn set(&mut self, x: usize, y: usize, c: Rgba) {
        let i = (y * self.w + x) * 4;
        self.px[i..i + 4].copy_from_slice(&c);
    }

    /// A thick, round-capped, anti-aliased segment.
    pub fn line(&mut self, a: Vec2, b: Vec2, width: f32, c: Rgba) {
        let r = (width * 0.5).max(0.5);
        let lo = a.min(b) - Vec2::splat(r + 1.0);
        let hi = a.max(b) + Vec2::splat(r + 1.0);
        let (x0, y0) = (lo.x.floor().max(0.0) as i32, lo.y.floor().max(0.0) as i32);
        let (x1, y1) = (hi.x.ceil().min(self.w as f32 - 1.0) as i32, hi.y.ceil().min(self.h as f32 - 1.0) as i32);
        if x1 < x0 || y1 < y0 {
            return;
        }
        let ab = b - a;
        let l2 = ab.length_squared().max(1e-6);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                let t = ((p - a).dot(ab) / l2).clamp(0.0, 1.0);
                let d = p.distance(a + ab * t);
                self.blend(x, y, c, r + 0.5 - d);
            }
        }
    }

    pub fn polyline(&mut self, pts: &[Vec2], width: f32, c: Rgba) {
        for w in pts.windows(2) {
            self.line(w[0], w[1], width, c);
        }
    }

    /// A dashed polyline: `dash` on, `gap` off, in pixels, continuing across vertices.
    pub fn dashed(&mut self, pts: &[Vec2], width: f32, c: Rgba, dash: f32, gap: f32) {
        let mut phase = 0.0f32;
        for w in pts.windows(2) {
            let len = w[0].distance(w[1]);
            if len < 1e-3 {
                continue;
            }
            let d = (w[1] - w[0]) / len;
            let mut s = 0.0;
            while s < len {
                let period = dash + gap;
                let into = phase % period;
                if into < dash {
                    let e = (s + dash - into).min(len);
                    self.line(w[0] + d * s, w[0] + d * e, width, c);
                    phase += e - s;
                    s = e;
                } else {
                    let e = (s + period - into).min(len);
                    phase += e - s;
                    s = e;
                }
            }
        }
    }

    /// Even-odd filled polygon, 4x vertically supersampled for smooth edges.
    pub fn fill_poly(&mut self, pts: &[Vec2], c: Rgba) {
        if pts.len() < 3 {
            return;
        }
        let (lo, hi) = pts.iter().fold((Vec2::MAX, Vec2::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
        let y0 = lo.y.floor().max(0.0) as i32;
        let y1 = hi.y.ceil().min(self.h as f32 - 1.0) as i32;
        let mut cover = vec![0.0f32; self.w];
        let mut xs: Vec<f32> = vec![];
        for y in y0..=y1 {
            let (mut cx0, mut cx1) = (self.w as i32, -1);
            for sub in 0..4 {
                let sy = y as f32 + (sub as f32 + 0.5) / 4.0;
                xs.clear();
                for i in 0..pts.len() {
                    let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
                    if (a.y <= sy) != (b.y <= sy) {
                        xs.push(a.x + (sy - a.y) / (b.y - a.y) * (b.x - a.x));
                    }
                }
                xs.sort_by(|a, b| a.total_cmp(b));
                for pair in xs.chunks_exact(2) {
                    let (l, r) = (pair[0].max(0.0), pair[1].min(self.w as f32));
                    if r <= l {
                        continue;
                    }
                    let (il, ir) = (l.floor() as i32, (r.ceil() as i32 - 1).min(self.w as i32 - 1));
                    cx0 = cx0.min(il);
                    cx1 = cx1.max(ir);
                    for x in il..=ir {
                        let cov = (r.min(x as f32 + 1.0) - l.max(x as f32)).clamp(0.0, 1.0);
                        cover[x as usize] += cov * 0.25;
                    }
                }
            }
            if cx1 >= cx0 {
                for x in cx0.max(0)..=cx1 {
                    let v = cover[x as usize];
                    if v > 0.0 {
                        self.blend(x, y, c, v);
                        cover[x as usize] = 0.0;
                    }
                }
            }
        }
    }

    pub fn disc(&mut self, center: Vec2, r: f32, c: Rgba) {
        let (x0, y0) = ((center.x - r - 1.0).floor() as i32, (center.y - r - 1.0).floor() as i32);
        let (x1, y1) = ((center.x + r + 1.0).ceil() as i32, (center.y + r + 1.0).ceil() as i32);
        for y in y0..=y1 {
            for x in x0..=x1 {
                let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(center);
                self.blend(x, y, c, r + 0.5 - d);
            }
        }
    }

    pub fn ring(&mut self, center: Vec2, r: f32, width: f32, c: Rgba) {
        let hw = width * 0.5;
        let (x0, y0) = ((center.x - r - hw - 1.0).floor() as i32, (center.y - r - hw - 1.0).floor() as i32);
        let (x1, y1) = ((center.x + r + hw + 1.0).ceil() as i32, (center.y + r + hw + 1.0).ceil() as i32);
        for y in y0.max(0)..=y1.min(self.h as i32 - 1) {
            for x in x0.max(0)..=x1.min(self.w as i32 - 1) {
                let d = (Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(center) - r).abs();
                self.blend(x, y, c, hw + 0.5 - d);
            }
        }
    }

    /// Make everything outside a circle transparent (with a soft edge).
    pub fn mask_circle(&mut self, center: Vec2, r: f32) {
        for y in 0..self.h {
            for x in 0..self.w {
                let d = Vec2::new(x as f32 + 0.5, y as f32 + 0.5).distance(center);
                let k = (r + 0.5 - d).clamp(0.0, 1.0);
                if k < 1.0 {
                    let i = (y * self.w + x) * 4 + 3;
                    self.px[i] = (self.px[i] as f32 * k) as u8;
                }
            }
        }
    }

    /// A Bevy image of this canvas's size (sRGB RGBA), for the UI to show.
    pub fn image(&self) -> Image {
        Image::new(
            Extent3d { width: self.w as u32, height: self.h as u32, depth_or_array_layers: 1 },
            TextureDimension::D2,
            self.px.clone(),
            TextureFormat::Rgba8UnormSrgb,
            RenderAssetUsages::default(),
        )
    }

    /// Copy the pixels into an image made by `image()`.
    pub fn upload(&self, images: &mut Assets<Image>, h: &Handle<Image>) {
        if let Some(mut img) = images.get_mut(h) {
            img.data = Some(self.px.clone());
        }
    }
}

/* ---------- basemap ---------- */

/// The world from above, one pixel every `BASEMAP_KM`. It is drawn in strips on background threads while the menu
/// is up; a strip that isn't done yet reads as blank sea.
#[derive(Resource)]
pub struct Basemap {
    w: usize,
    h: usize,
    strips: Arc<Vec<OnceLock<Vec<[u8; 3]>>>>,
}

const BASEMAP_KM: f64 = 0.5;
const STRIP: usize = 32;

impl Basemap {
    pub const BLANK: [u8; 3] = [22, 52, 78];

    /// Start drawing the world.
    pub fn start(world: &Arc<Map>) -> Self {
        let (w, h) = ((map::SIZE.0 / BASEMAP_KM) as usize, (map::SIZE.1 / BASEMAP_KM) as usize);
        let strips: Arc<Vec<OnceLock<Vec<[u8; 3]>>>> = Arc::new((0..h.div_ceil(STRIP)).map(|_| OnceLock::new()).collect());
        for s in 0..strips.len() {
            let (world, strips) = (world.clone(), strips.clone());
            AsyncComputeTaskPool::get()
                .spawn(async move {
                    let _ = strips[s].set(Self::draw(&world, w, s * STRIP, ((s + 1) * STRIP).min(h)));
                })
                .detach();
        }
        Self { w, h, strips }
    }

    /// Rows `y0..y1` of the picture, with the hills lightly shaded from the north-west.
    fn draw(world: &Map, w: usize, y0: usize, y1: usize) -> Vec<[u8; 3]> {
        let mut out = Vec::with_capacity(w * (y1 - y0));
        for y in y0..y1 {
            let ky = (y as f64 + 0.5) * BASEMAP_KM;
            let mut g = world.ground(0.5 * BASEMAP_KM, ky);
            for x in 0..w {
                let kx = (x as f64 + 0.5) * BASEMAP_KM;
                let east = world.ground(kx + BASEMAP_KM, ky);
                let (mut slope, mut light) = (0.0, 1.0);
                if !g.water {
                    let m = BASEMAP_KM * 1000.0;
                    let (dx, dy) = ((east.h - g.h) / m, (world.ground(kx, ky + BASEMAP_KM).h - g.h) / m);
                    slope = 1.0 - 1.0 / (1.0 + dx * dx + dy * dy).sqrt();
                    light = (1.0 - (dx + dy) * 1.5).clamp(0.6, 1.3);
                }
                out.push(world.colour(kx, ky, &g, slope, BASEMAP_KM * 1000.0).map(|c| (c as f64 * light).min(255.0) as u8));
                g = east;
            }
        }
        out
    }

    fn pixel(&self, x: i64, y: i64) -> [u8; 3] {
        if x < 0 || y < 0 || x >= self.w as i64 || y >= self.h as i64 {
            return Self::BLANK;
        }
        let (x, y) = (x as usize, y as usize);
        self.strips[y / STRIP].get().map_or(Self::BLANK, |s| s[(y % STRIP) * self.w + x])
    }

    /// Colour at a point of the map (km), smoothed between pixels; blank sea off the map.
    #[inline]
    fn sample(&self, x: f64, y: f64) -> [u8; 3] {
        let (x, y) = (x / BASEMAP_KM - 0.5, y / BASEMAP_KM - 0.5);
        let (i, j) = (x.floor(), y.floor());
        let (u, v) = ((x - i) as f32, (y - j) as f32);
        let (i, j) = (i as i64, j as i64);
        let (a, b, c, d) = (self.pixel(i, j), self.pixel(i + 1, j), self.pixel(i, j + 1), self.pixel(i + 1, j + 1));
        std::array::from_fn(|k| {
            let top = a[k] as f32 * (1.0 - u) + b[k] as f32 * u;
            let bottom = c[k] as f32 * (1.0 - u) + d[k] as f32 * u;
            (top * (1.0 - v) + bottom * v) as u8
        })
    }
}

/// Fill a canvas with the basemap. `geo_at(x, y)` gives the (lat, lon) of a canvas point; `dim` darkens it so
/// symbols stand out. Both maps are flat, so three corners place every pixel: asking `geo_at` for each one cost
/// 6 ms a redraw on the radar.
pub fn paint_basemap(cv: &mut Canvas, map: &Basemap, dim: f32, geo_at: impl Fn(f32, f32) -> (f64, f64)) {
    let k = dim.clamp(0.0, 1.0);
    let (w, h) = (cv.w as f32, cv.h as f32);
    let km = |x: f32, y: f32| {
        let (lat, lon) = geo_at(x, y);
        DVec2::from(map::km_of(lat, lon))
    };
    let at = km(0.0, 0.0);
    let (dx, dy) = ((km(w, 0.0) - at) / w as f64, (km(0.0, h) - at) / h as f64);
    for y in 0..cv.h {
        for x in 0..cv.w {
            let p = at + dx * (x as f64 + 0.5) + dy * (y as f64 + 0.5);
            let c = map.sample(p.x, p.y);
            cv.set(x, y, [(c[0] as f32 * k) as u8, (c[1] as f32 * k) as u8, (c[2] as f32 * k) as u8, 255]);
        }
    }
}

/// A plan-view diagram of an airport, north up, filling the canvas: aprons, taxiways, buildings, runways.
pub fn airport_diagram(cv: &mut Canvas, ap: &Airport) {
    cv.clear(hex(0x34503a, 255));
    let (lo, hi) = ap.extent();
    let pad = 30.0;
    let span = hi - lo;
    let sc = ((cv.w as f64 - 2.0 * pad) / span.x).min((cv.h as f64 - 2.0 * pad) / span.y);
    let mid = (lo + hi) * 0.5;
    let (cw, ch) = (cv.w as f64, cv.h as f64);
    let p = move |q: bevy::math::DVec2| Vec2::new((cw * 0.5 + (q.x - mid.x) * sc) as f32, (ch * 0.5 - (q.y - mid.y) * sc) as f32);
    let grey = hex(0x8b9096, 255);
    for a in &ap.aprons {
        let pts: Vec<Vec2> = a.ring.iter().map(|q| p(*q)).collect();
        cv.fill_poly(&pts, grey);
    }
    for t in &ap.taxiways {
        let pts: Vec<Vec2> = t.pts.iter().map(|q| p(*q)).collect();
        cv.polyline(&pts, ((t.width * sc) as f32).max(2.0), grey);
    }
    for b in &ap.buildings {
        let pts: Vec<Vec2> = b.poly.ring.iter().map(|q| p(*q)).collect();
        cv.fill_poly(&pts, hex(0x5b6168, 255));
    }
    for r in &ap.runways {
        cv.line(p(r.ends[0].pos), p(r.ends[1].pos), ((r.width * sc) as f32).max(4.0), hex(0xf3efe6, 255));
    }
    for t in &ap.taxiways {
        let pts: Vec<Vec2> = t.pts.iter().map(|q| p(*q)).collect();
        cv.polyline(&pts, 1.0, hex(0xf2c230, 200));
    }
    for st in &ap.stands {
        cv.disc(p(st.pos), 1.6, hex(0x3cff7a, 220));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_inside_and_clips_outside() {
        let mut cv = Canvas::new(20, 10);
        cv.clear([0, 0, 0, 255]);
        cv.line(Vec2::new(-5.0, 5.0), Vec2::new(25.0, 5.0), 2.0, [255, 0, 0, 255]);
        let at = |cv: &Canvas, x: usize, y: usize| cv.px[(y * cv.w + x) * 4];
        assert_eq!(at(&cv, 10, 4), 255);
        assert_eq!(at(&cv, 10, 0), 0);
        cv.fill_poly(&[Vec2::new(2.0, 1.0), Vec2::new(6.0, 1.0), Vec2::new(6.0, 3.0), Vec2::new(2.0, 3.0)], [0, 0, 255, 255]);
        assert_eq!(cv.px[(2 * cv.w + 4) * 4 + 2], 255);
        assert_eq!(cv.px[(2 * cv.w + 8) * 4 + 2], 0);
    }

    #[test]
    fn a_turned_map_lands_on_the_same_ground() {
        // a basemap that changes colour everywhere, seen turned and off-centre as the radar does
        let (w, h) = ((map::SIZE.0 / BASEMAP_KM) as usize, (map::SIZE.1 / BASEMAP_KM) as usize);
        let strip = |s: usize| {
            let rows = s * STRIP..((s + 1) * STRIP).min(h);
            OnceLock::from(rows.flat_map(|y| (0..w).map(move |x| [(x * 7 % 256) as u8, (y * 5 % 256) as u8, ((x + y) % 256) as u8])).collect::<Vec<_>>())
        };
        let map = Basemap { w, h, strips: Arc::new((0..h.div_ceil(STRIP)).map(strip).collect()) };
        let (lat, lon) = (map::CENTRE.0 + 1.0, map::CENTRE.1 - 2.0);
        let (sin, cos) = 0.7f64.sin_cos();
        let geo_at = |x: f32, y: f32| {
            let (r, f) = ((x - 32.0) as f64 * 150.0, (32.0 - y) as f64 * 150.0);
            crate::geo::add_en(lat, lon, DVec2::new(r * cos + f * sin, f * cos - r * sin))
        };
        let mut cv = Canvas::new(64, 48);
        paint_basemap(&mut cv, &map, 1.0, geo_at);
        for (x, y) in [(0, 0), (63, 0), (0, 47), (63, 47), (30, 20)] {
            let (la, lo) = geo_at(x as f32 + 0.5, y as f32 + 0.5);
            let (kx, ky) = map::km_of(la, lo);
            let (want, i) = (map.sample(kx, ky), (y * 64 + x) * 4);
            for k in 0..3 {
                assert!(cv.px[i + k].abs_diff(want[k]) <= 1, "{x},{y}");
            }
        }
    }
}
