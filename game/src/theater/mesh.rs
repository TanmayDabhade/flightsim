//! Turns the ground heights over a tile into mesh data: a GRID x GRID vertex sheet on the ellipsoid, in ECEF axes
//! relative to the tile's centre, plus a skirt hanging from each edge to hide cracks against coarser neighbours.

use bevy::math::DVec3;

use super::key::TileKey;
use crate::geo;

pub const GRID: usize = 65;
/// Detail-texture coordinates are metres, reduced modulo this period per tile so they stay small in f32 and
/// still line up across tiles. Every detail texture's repeat length must divide it.
pub const DETAIL_PERIOD: f64 = 4096.0;
const M_PER_DEG_LAT: f64 = 111_132.0;

pub struct TileMeshData {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uv0: Vec<[f32; 2]>,
    pub uv1: Vec<[f32; 2]>,
    pub indices: Vec<u16>,
    pub center: DVec3,
    pub radius: f64,
    /// 0 flat .. 1 vertical at each grid vertex.
    slopes: Vec<f32>,
    /// Height (m) at each grid vertex.
    heights: Vec<f32>,
}

impl TileMeshData {
    /// Ground steepness (0 flat .. 1 vertical) near a point in the tile's 0..1 space (v down from the north).
    pub fn slope(&self, u: f64, v: f64) -> f64 {
        let at = |t: f64| ((t * (GRID - 1) as f64).round() as usize).min(GRID - 1);
        self.slopes[at(v) * GRID + at(u)] as f64
    }

    /// Height (m) of the mesh itself at a point in the tile's 0..1 space: things standing on it neither float nor sink.
    pub fn height(&self, u: f64, v: f64) -> f64 {
        let (x, y) = (u * (GRID - 1) as f64, v * (GRID - 1) as f64);
        let (i, j) = ((x as usize).min(GRID - 2), (y as usize).min(GRID - 2));
        let (s, t) = (x - i as f64, y - j as f64);
        let at = |i: usize, j: usize| self.heights[j * GRID + i] as f64;
        // each square is split from its south-west corner to its north-east one
        if s + t <= 1.0 {
            let o = at(i, j);
            o + (at(i + 1, j) - o) * s + (at(i, j + 1) - o) * t
        } else {
            let o = at(i + 1, j + 1);
            o + (at(i, j + 1) - o) * (1.0 - s) + (at(i + 1, j) - o) * (1.0 - t)
        }
    }
}

/// `height` gives the ground height (m) at a latitude and longitude.
pub fn build(key: TileKey, height: impl Fn(f64, f64) -> f64) -> TileMeshData {
    let b = key.bounds();
    let (clat, clon) = key.center();
    let center = geo::to_ecef(clat, clon, 0.0);
    let size = key.size_deg();
    let step = size / (GRID - 1) as f64;
    // heights on the grid plus one row all round it, for normals that match the neighbouring tiles'
    const P: usize = GRID + 2;
    let mut h = Vec::with_capacity(P * P);
    for j in 0..P {
        for i in 0..P {
            h.push(height((b.n - (j as f64 - 1.0) * step).clamp(-90.0, 90.0), b.w + (i as f64 - 1.0) * step));
        }
    }
    let h_at = |i: usize, j: usize| h[j * P + i]; // in padded indices

    let anchor_x = ((clon * geo::metres_per_deg(clat).0) / DETAIL_PERIOD).floor() * DETAIL_PERIOD;
    let anchor_y = ((clat * M_PER_DEG_LAT) / DETAIL_PERIOD).floor() * DETAIL_PERIOD;

    let n_main = GRID * GRID;
    let mut out = TileMeshData {
        positions: Vec::with_capacity(n_main + 4 * GRID),
        normals: Vec::with_capacity(n_main + 4 * GRID),
        uv0: Vec::with_capacity(n_main + 4 * GRID),
        uv1: Vec::with_capacity(n_main + 4 * GRID),
        indices: Vec::with_capacity((GRID - 1) * (GRID - 1) * 6 + 4 * (GRID - 1) * 6),
        center,
        radius: 0.0,
        slopes: Vec::with_capacity(n_main),
        heights: Vec::with_capacity(n_main),
    };

    for j in 0..GRID {
        let v = j as f64 / (GRID - 1) as f64;
        let lat = b.n - j as f64 * step;
        let (m_lon, m_lat) = geo::metres_per_deg(lat);
        for i in 0..GRID {
            let u = i as f64 / (GRID - 1) as f64;
            let lon = b.w + i as f64 * step;
            let h = h_at(i + 1, j + 1);

            // normal from the height gradient, by central differences
            let dx = (h_at(i + 2, j + 1) - h_at(i, j + 1)) / (2.0 * step * m_lon).max(1e-6);
            let dy = (h_at(i + 1, j) - h_at(i + 1, j + 2)) / (2.0 * step * m_lat).max(1e-6); // +y is north
            let (e, n, up) = geo::enu(lat, lon);
            let nrm = (up - e * dx - n * dy).normalize();
            out.slopes.push((1.0 - nrm.dot(up)) as f32);
            out.heights.push(h as f32);

            let p = geo::to_ecef(lat, lon, h) - center;
            out.radius = out.radius.max(p.length());
            out.positions.push(p.as_vec3().to_array());
            out.normals.push(nrm.as_vec3().to_array());
            out.uv0.push([u as f32, v as f32]);
            let mx = lon * m_lon - anchor_x;
            let my = lat * M_PER_DEG_LAT - anchor_y;
            out.uv1.push([mx as f32, -my as f32]);
        }
    }

    for j in 0..GRID as u16 - 1 {
        for i in 0..GRID as u16 - 1 {
            let a = j * GRID as u16 + i;
            let (bb, c, dd) = (a + GRID as u16, a + 1, a + GRID as u16 + 1);
            out.indices.extend_from_slice(&[a, bb, c, c, bb, dd]);
        }
    }

    // skirts: copy each edge row down by `depth` and stitch it to the edge
    let size_m = size * M_PER_DEG_LAT;
    let depth = (size_m * 0.02).clamp(8.0, 50_000.0);
    let edges: [Vec<usize>; 4] = [
        (0..GRID).collect(),                                  // north
        (0..GRID).map(|j| j * GRID + GRID - 1).collect(),     // east
        (0..GRID).rev().map(|i| (GRID - 1) * GRID + i).collect(), // south
        (0..GRID).rev().map(|j| j * GRID).collect(),          // west
    ];
    for edge in edges {
        let base = out.positions.len() as u16;
        for &k in &edge {
            let (i, j) = (k % GRID, k / GRID);
            let lat = b.n - j as f64 * step;
            let lon = b.w + i as f64 * step;
            let p = geo::to_ecef(lat, lon, h_at(i + 1, j + 1) - depth) - center;
            out.positions.push(p.as_vec3().to_array());
            out.normals.push(out.normals[k]);
            out.uv0.push(out.uv0[k]);
            out.uv1.push(out.uv1[k]);
        }
        for s in 0..edge.len() as u16 - 1 {
            let (t0, t1) = (edge[s as usize] as u16, edge[s as usize + 1] as u16);
            let (b0, b1) = (base + s, base + s + 1);
            out.indices.extend_from_slice(&[t0, b0, t1, t1, b0, b1]);
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flat_tile_sits_on_the_ellipsoid() {
        let k = TileKey::containing(37.62, -122.38, 12);
        let m = build(k, |_, _| 0.0);
        assert_eq!(m.positions.len(), GRID * GRID + 4 * GRID);
        let b = k.bounds();
        let nw = DVec3::from(m.positions[0].map(|v| v as f64)) + m.center;
        let g = geo::from_ecef(nw);
        assert!((g.lat - b.n).abs() < 1e-6 && (g.lon - b.w).abs() < 1e-6 && g.h.abs() < 0.05);
        // flat ground: normals point straight up
        let (_, _, up) = geo::enu(b.n, b.w);
        assert!(DVec3::from(m.normals[0].map(|v| v as f64)).dot(up) > 0.9999);
        assert!(m.slope(0.5, 0.5) < 1e-6);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
    }

    #[test]
    fn height_is_the_surface_drawn() {
        let k = TileKey::containing(0.3, -150.2, 14);
        let b = k.bounds();
        let step = k.size_deg() / (GRID - 1) as f64;
        // a saddle: the two ways of splitting a square give different heights in the middle
        let m = build(k, |lat, lon| 50.0 * ((b.n - lat) / step) * ((lon - b.w) / step));
        assert!((m.height(0.0, 0.0)).abs() < 1e-3);
        assert!((m.height(1.0, 1.0) - 50.0 * 64.0 * 64.0).abs() < 1.0);
        // the first square's corners are 0, 0, 0 and 50, and its middle lies on the edge between the two zeros
        assert!(m.height(0.5 / 64.0, 0.5 / 64.0).abs() < 0.01);
        assert!((m.height(0.75 / 64.0, 0.75 / 64.0) - 25.0).abs() < 0.01);
    }

    #[test]
    fn neighbours_share_edges_and_detail_coords() {
        let a = TileKey::containing(37.62, -122.38, 14);
        let b = TileKey::new(a.z, a.x + 1, a.y);
        let (ma, mb) = (build(a, |lat, _| lat * 10.0), build(b, |lat, _| lat * 10.0));
        for j in 0..GRID {
            let pa = DVec3::from(ma.positions[j * GRID + GRID - 1].map(|v| v as f64)) + ma.center;
            let pb = DVec3::from(mb.positions[j * GRID].map(|v| v as f64)) + mb.center;
            assert!(pa.distance(pb) < 0.01);
            let (ua, ub) = (ma.uv1[j * GRID + GRID - 1], mb.uv1[j * GRID]);
            let dx = (ua[0] - ub[0]) as f64;
            assert!((dx / DETAIL_PERIOD - (dx / DETAIL_PERIOD).round()).abs() < 1e-4, "{dx}");
        }
    }
}
