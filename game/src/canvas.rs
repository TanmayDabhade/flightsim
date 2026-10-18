//! A small CPU 2-D canvas (anti-aliased lines, filled polygons, discs and rings) for the radar, the flight
//! bag's moving map and the airport diagrams; the pixels are copied into a Bevy `Image` shown by the UI.
//! Also the basemap: an aerial picture of the detailed terrain area stitched from the tile imagery.

use std::path::Path;

use bevy::asset::RenderAssetUsages;
use bevy::math::Vec2;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::airports::Airport;
use crate::tiles::key::TileKey;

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

/// Aerial imagery of the detailed area at one tile level, as one RGB picture.
#[derive(Resource)]
pub struct Basemap {
    w: usize,
    h: usize,
    rgb: Vec<u8>,
    /// west, south, east, north (degrees)
    bounds: [f64; 4],
}

impl Basemap {
    pub const BLANK: [u8; 3] = [27, 59, 85];

    pub fn empty() -> Self {
        Self { w: 0, h: 0, rgb: vec![], bounds: [0.0; 4] }
    }

    /// Stitch level-`z` imagery tiles covering `area` (w, s, e, n) from a tile folder.
    pub fn load(root: &Path, area: [f64; 4], z: u8) -> Self {
        let [w, s, e, n] = area;
        let nw = TileKey::containing(n, w, z);
        let se = TileKey::containing(s, e, z);
        let (cols, rows) = ((se.x - nw.x + 1) as usize, (se.y - nw.y + 1) as usize);
        const T: usize = 512;
        if cols * rows > 400 {
            return Self::empty();
        }
        let (bw, bh) = (cols * T, rows * T);
        let mut rgb = vec![0u8; bw * bh * 3];
        for c in rgb.chunks_exact_mut(3) {
            c.copy_from_slice(&Self::BLANK);
        }
        for ty in 0..rows {
            for tx in 0..cols {
                let k = TileKey::new(z, nw.x + tx as u32, nw.y + ty as u32);
                let p = root.join("img").join(z.to_string()).join(k.x.to_string()).join(format!("{}.jpg", k.y));
                let Ok(bytes) = std::fs::read(&p) else { continue };
                let Ok(img) = image::load_from_memory_with_format(&bytes, image::ImageFormat::Jpeg) else { continue };
                let img = img.to_rgb8();
                if img.width() as usize != T || img.height() as usize != T {
                    continue;
                }
                for y in 0..T {
                    let src = &img.as_raw()[y * T * 3..(y + 1) * T * 3];
                    let o = ((ty * T + y) * bw + tx * T) * 3;
                    rgb[o..o + T * 3].copy_from_slice(src);
                }
            }
        }
        let b0 = nw.bounds();
        let b1 = se.bounds();
        Self { w: bw, h: bh, rgb, bounds: [b0.w, b1.s, b1.e, b0.n] }
    }

    /// Colour at a point (nearest texel), or the blank sea colour outside.
    #[inline]
    pub fn sample(&self, lat: f64, lon: f64) -> [u8; 3] {
        if self.w == 0 {
            return Self::BLANK;
        }
        let [w, s, e, n] = self.bounds;
        let u = (lon - w) / (e - w);
        let v = (n - lat) / (n - s);
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
            return Self::BLANK;
        }
        let (x, y) = ((u * self.w as f64) as usize, (v * self.h as f64) as usize);
        let i = (y * self.w + x) * 3;
        [self.rgb[i], self.rgb[i + 1], self.rgb[i + 2]]
    }
}

/// Fill a canvas with the basemap. `geo_at(x, y)` gives the (lat, lon) of a pixel centre; `dim` darkens it so
/// symbols stand out.
pub fn paint_basemap(cv: &mut Canvas, map: &Basemap, dim: f32, geo_at: impl Fn(f32, f32) -> (f64, f64)) {
    let k = dim.clamp(0.0, 1.0);
    for y in 0..cv.h {
        for x in 0..cv.w {
            let (lat, lon) = geo_at(x as f32 + 0.5, y as f32 + 0.5);
            let c = map.sample(lat, lon);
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
}
