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
    pub fn from_array(b: [f64; 4]) -> Self {
        Self { w: b[0], s: b[1], e: b[2], n: b[3] }
    }
    pub fn intersects(&self, o: &Bounds) -> bool {
        self.w < o.e && self.e > o.w && self.s < o.n && self.n > o.s
    }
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
    pub fn parent(self) -> Option<TileKey> {
        (self.z > 0).then(|| TileKey::new(self.z - 1, self.x / 2, self.y / 2))
    }
    #[cfg(test)]
    pub fn ancestor_at(self, z: u8) -> TileKey {
        let d = self.z - z;
        TileKey::new(z, self.x >> d, self.y >> d)
    }
    pub fn containing(lat: f64, lon: f64, z: u8) -> TileKey {
        let s = 180.0 / (1u64 << z) as f64;
        let cols = 1u64 << (z + 1);
        let rows = 1u64 << z;
        let x = (((lon + 180.0) / s).floor().max(0.0) as u64).min(cols - 1);
        let y = (((90.0 - lat) / s).floor().max(0.0) as u64).min(rows - 1);
        TileKey::new(z, x as u32, y as u32)
    }
    pub fn path(self) -> String {
        format!("{}/{}/{}", self.z, self.x, self.y)
    }
    /// Where this tile's rectangle sits inside an ancestor's, as (u0, v0, scale) in the ancestor's 0..1 space.
    pub fn rect_in(self, ancestor: TileKey) -> (f64, f64, f64) {
        let d = self.z - ancestor.z;
        let scale = 1.0 / (1u64 << d) as f64;
        let u0 = (self.x - (ancestor.x << d)) as f64 * scale;
        let v0 = (self.y - (ancestor.y << d)) as f64 * scale;
        (u0, v0, scale)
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
        for c in k.children() {
            assert_eq!(c.parent(), Some(k));
        }
        assert_eq!(k.ancestor_at(5), TileKey::containing(37.6189, -122.375, 5));
        let (u0, v0, s) = k.children()[3].rect_in(k);
        assert_eq!((u0, v0, s), (0.5, 0.5, 0.5));
    }

    #[test]
    fn edges_clamp() {
        assert_eq!(TileKey::containing(-90.0, 180.0, 3), TileKey::new(3, 15, 7));
        assert_eq!(TileKey::containing(90.0, -180.0, 3), TileKey::new(3, 0, 0));
    }
}
