//! On-disk tile format written by tools/tilegen:
//!   manifest.json
//!   img/{z}/{x}/{y}.jpg   512x512 RGB, pixel-is-area, row 0 north
//!   dem/{z}/{x}/{y}.bin   "CTD1", u16 N, u16 M, N*N u16 heights (m = v*0.25 - 1000, samples on the corners
//!                         and edges, row-major from the NW corner), M*M u8 water fraction (pixel-is-area)

use serde::Deserialize;

use super::key::{Bounds, TileKey};

pub const HEIGHT_SCALE: f32 = 0.25;
pub const HEIGHT_OFFSET: f32 = -1000.0;

#[derive(Deserialize, Clone, Debug)]
pub struct Area {
    pub name: String,
    pub bounds: [f64; 4],
    pub min_level: u8,
    pub max_level: u8,
}

#[derive(Deserialize, Clone, Debug)]
pub struct Manifest {
    pub format: u32,
    pub height_max_level: u8,
    pub global_max_level: u8,
    #[serde(default)]
    pub areas: Vec<Area>,
}

impl Manifest {
    /// Stand-in when no tiles have been generated: a flat, data-less globe.
    pub fn synthetic() -> Self {
        Self { format: 1, height_max_level: 0, global_max_level: 9, areas: vec![] }
    }

    /// A tile exists if it's in the global pyramid, or its parent overlaps an area whose level range covers it.
    /// (So the four children of a tile always exist together.)
    pub fn exists(&self, k: TileKey) -> bool {
        if k.z <= self.global_max_level {
            return true;
        }
        let Some(p) = k.parent() else { return true };
        let pb = p.bounds();
        self.areas
            .iter()
            .any(|a| k.z >= a.min_level && k.z <= a.max_level && pb.intersects(&Bounds::from_array(a.bounds)))
    }

    pub fn has_children(&self, k: TileKey) -> bool {
        k.z < 30 && self.exists(k.children()[0])
    }

    pub fn has_dem(&self, k: TileKey) -> bool {
        k.z <= self.height_max_level && self.exists(k)
    }
}

/// A tile's height grid and water mask.
#[derive(Clone, Debug)]
pub struct Dem {
    pub n: usize,
    pub heights: Vec<f32>,
    pub m: usize,
    pub water: Vec<u8>,
}

impl Dem {
    pub fn flat(h: f32, water: u8) -> Self {
        Self { n: 2, heights: vec![h; 4], m: 1, water: vec![water] }
    }

    pub fn parse(b: &[u8]) -> Result<Self, String> {
        if b.len() < 8 || &b[0..4] != b"CTD1" {
            return Err("not a CTD1 tile".into());
        }
        let n = u16::from_le_bytes([b[4], b[5]]) as usize;
        let m = u16::from_le_bytes([b[6], b[7]]) as usize;
        let need = 8 + n * n * 2 + m * m;
        if n < 2 || b.len() != need {
            return Err(format!("bad size: {} bytes, expected {need}", b.len()));
        }
        let heights = b[8..8 + n * n * 2]
            .chunks_exact(2)
            .map(|c| u16::from_le_bytes([c[0], c[1]]) as f32 * HEIGHT_SCALE + HEIGHT_OFFSET)
            .collect();
        let water = b[8 + n * n * 2..].to_vec();
        Ok(Self { n, heights, m, water })
    }

    /// Water fraction (0..1) of the mask pixel containing (u, v).
    pub fn water_at(&self, u: f64, v: f64) -> f32 {
        let m = self.m as f64;
        let x = ((u * m).floor().max(0.0) as usize).min(self.m - 1);
        let y = ((v * m).floor().max(0.0) as usize).min(self.m - 1);
        self.water[y * self.m + x] as f32 / 255.0
    }

    /// Bilinear height at (u, v) in this tile's 0..1 space (u east, v south); clamped to the tile.
    pub fn sample(&self, u: f64, v: f64) -> f32 {
        let f = (self.n - 1) as f64;
        let x = (u.clamp(0.0, 1.0) * f).min(f);
        let y = (v.clamp(0.0, 1.0) * f).min(f);
        let (x0, y0) = ((x.floor() as usize).min(self.n - 2), (y.floor() as usize).min(self.n - 2));
        let (fx, fy) = ((x - x0 as f64) as f32, (y - y0 as f64) as f32);
        let h = |i: usize, j: usize| self.heights[j * self.n + i];
        let top = h(x0, y0) + (h(x0 + 1, y0) - h(x0, y0)) * fx;
        let bot = h(x0, y0 + 1) + (h(x0 + 1, y0 + 1) - h(x0, y0 + 1)) * fx;
        top + (bot - top) * fy
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture() -> Vec<u8> {
        // 3x3 heights 0..8 metres (v = (h + 1000) / 0.25), 2x2 water
        let mut b = b"CTD1".to_vec();
        b.extend(3u16.to_le_bytes());
        b.extend(2u16.to_le_bytes());
        for h in 0..9 {
            b.extend(((((h as f32) - HEIGHT_OFFSET) / HEIGHT_SCALE) as u16).to_le_bytes());
        }
        b.extend([0u8, 255, 0, 128]);
        b
    }

    #[test]
    fn parse_and_sample() {
        let d = Dem::parse(&fixture()).unwrap();
        assert_eq!((d.n, d.m), (3, 2));
        assert_eq!(d.sample(0.0, 0.0), 0.0);
        assert_eq!(d.sample(1.0, 1.0), 8.0);
        assert!((d.sample(0.5, 0.5) - 4.0).abs() < 1e-4);
        assert!((d.sample(0.25, 0.0) - 0.5).abs() < 1e-4);
        assert_eq!(d.water, vec![0, 255, 0, 128]);
    }

    #[test]
    fn rejects_garbage() {
        assert!(Dem::parse(b"nope").is_err());
        let mut f = fixture();
        f.pop();
        assert!(Dem::parse(&f).is_err());
    }

    #[test]
    fn python_fixture_matches() {
        // written by tools/tilegen/test_tilegen.py; skipped until that test has been run once
        let p = concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/tilegen/fixtures/fixture.bin");
        let Ok(b) = std::fs::read(p) else { return };
        let d = Dem::parse(&b).unwrap();
        assert_eq!((d.n, d.m), (5, 4));
        assert_eq!(d.heights[0], -10.0);
        assert_eq!(d.heights[24], 1234.5);
        assert_eq!(d.water[0], 255);
    }

    #[test]
    fn existence_rule() {
        let m = Manifest {
            format: 1,
            height_max_level: 13,
            global_max_level: 5,
            areas: vec![Area { name: "bay".into(), bounds: [-123.2, 37.0, -121.6, 38.3], min_level: 6, max_level: 15 }],
        };
        let sfo = TileKey::containing(37.62, -122.38, 15);
        assert!(m.exists(sfo));
        assert!(!m.has_children(sfo));
        assert!(m.exists(TileKey::containing(10.0, 10.0, 5)));
        assert!(!m.exists(TileKey::containing(10.0, 10.0, 6)));
        for c in sfo.parent().unwrap().children() {
            assert!(m.exists(c));
        }
    }
}
