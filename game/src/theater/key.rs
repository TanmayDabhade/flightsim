//! Geographic quadtree (EPSG:4326, Cesium-style). Level z has 2^(z+1) columns over longitude -180..180 and
//! 2^z rows over latitude 90..-90; row 0 is the north edge. Tiles are square in degrees.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct TileKey {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Bounds {
    pub w: f64,
    pub s: f64,
    pub e: f64,
    pub n: f64,
}

impl Bounds {
    pub fn contains(&self, lat: f64, lon: f64) -> bool {
        lon >= self.w && lon <= self.e && lat >= self.s && lat <= self.n
    }
}

impl TileKey {
    pub const ROOTS: [TileKey; 2] = [TileKey { z: 0, x: 0, y: 0 }, TileKey { z: 0, x: 1, y: 0 }];

    pub const fn new(z: u8, x: u32, y: u32) -> Self {
        Self { z, x, y }
    }
    pub fn size_deg(self) -> f64 {
        180.0 / (1u64 << self.z) as f64
    }
    pub fn bounds(self) -> Bounds {
        let s = self.size_deg();
        let w = -180.0 + self.x as f64 * s;
        let n = 90.0 - self.y as f64 * s;
        Bounds { w, s: n - s, e: w + s, n }
    }
    pub fn center(self) -> (f64, f64) {
        let b = self.bounds();
        ((b.n + b.s) * 0.5, (b.w + b.e) * 0.5)
    }
    /// NW, NE, SW, SE.
    pub fn children(self) -> [TileKey; 4] {
        let (z, x, y) = (self.z + 1, self.x * 2, self.y * 2);
        [TileKey::new(z, x, y), TileKey::new(z, x + 1, y), TileKey::new(z, x, y + 1), TileKey::new(z, x + 1, y + 1)]
    }
    pub fn containing(lat: f64, lon: f64, z: u8) -> TileKey {
        let s = 180.0 / (1u64 << z) as f64;
        let cols = 1u64 << (z + 1);
        let rows = 1u64 << z;
        let x = (((lon + 180.0) / s).floor().max(0.0) as u64).min(cols - 1);
        let y = (((90.0 - lat) / s).floor().max(0.0) as u64).min(rows - 1);
        TileKey::new(z, x as u32, y as u32)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roots_cover_the_world() {
        assert_eq!(TileKey::ROOTS[0].bounds(), Bounds { w: -180.0, s: -90.0, e: 0.0, n: 90.0 });
        assert_eq!(TileKey::ROOTS[1].bounds(), Bounds { w: 0.0, s: -90.0, e: 180.0, n: 90.0 });
    }

    #[test]
    fn containing_and_family() {
        let k = TileKey::containing(37.6189, -122.375, 15);
        assert!(k.bounds().contains(37.6189, -122.375));
        let kids = k.children();
        assert!(kids.iter().all(|c| c.z == 16 && k.bounds().contains(c.center().0, c.center().1)));
        assert_eq!(kids.iter().filter(|c| c.bounds().contains(37.6189, -122.375)).count(), 1);
        assert!(kids.contains(&TileKey::containing(37.6189, -122.375, 16)));
    }

    #[test]
    fn edges_clamp() {
        assert_eq!(TileKey::containing(-90.0, 180.0, 3), TileKey::new(3, 15, 7));
        assert_eq!(TileKey::containing(90.0, -180.0, 3), TileKey::new(3, 0, 0));
    }
}
