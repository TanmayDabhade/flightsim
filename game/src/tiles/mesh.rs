//! Turns a tile's height grid into mesh data: a GRID x GRID vertex sheet on the ellipsoid, in ECEF axes relative
//! to the tile's centre, plus a skirt hanging from each edge to hide cracks against coarser neighbours.

use bevy::math::DVec3;

use super::format::Dem;
use super::key::TileKey;
use crate::airports::AirportSet;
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
    pub indices: Vec<u32>,
    pub center: DVec3,
    pub radius: f64,
    pub min_h: f32,
    pub max_h: f32,
}

/// Heights for `key` come from `dem`, which belongs to `dem_key` (the tile itself or an ancestor), levelled
/// around airports.
pub fn build(key: TileKey, dem: &Dem, dem_key: TileKey, airports: &AirportSet) -> TileMeshData {
    let b = key.bounds();
    let (du0, dv0, ds) = key.rect_in(dem_key);
    let (clat, clon) = key.center();
    let center = geo::to_ecef(clat, clon, 0.0);
    let size = key.size_deg();
    let step = size / (GRID - 1) as f64;
    // heights anywhere, in this tile's 0..1 space (may reach outside it for normals; the DEM clamps)
    let h_at = |u: f64, v: f64| {
        let h = dem.sample(du0 + u * ds, dv0 + v * ds) as f64;
        airports.flatten(b.n - v * size, b.w + u * size, h)
    };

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
        min_h: f32::MAX,
        max_h: f32::MIN,
    };
    let mut heights = vec![0.0f64; n_main];

    for j in 0..GRID {
        let v = j as f64 / (GRID - 1) as f64;
        let lat = b.n - j as f64 * step;
        let (m_lon, m_lat) = geo::metres_per_deg(lat);
        for i in 0..GRID {
            let u = i as f64 / (GRID - 1) as f64;
            let lon = b.w + i as f64 * step;
            let h = h_at(u, v);
            heights[j * GRID + i] = h;
            out.min_h = out.min_h.min(h as f32);
            out.max_h = out.max_h.max(h as f32);

            // normal from the height gradient (central differences, one-sided at the DEM's edge)
            let d = 1.0 / (GRID - 1) as f64;
            let (ua, ub) = (u - d, u + d);
            let (va, vb) = (v - d, v + d);
            let dx = (h_at(ub, v) - h_at(ua, v)) / ((ub - ua) * size * m_lon).max(1e-6);
            let dy = (h_at(u, va) - h_at(u, vb)) / ((vb - va) * size * m_lat).max(1e-6); // +y is north
            let (e, n, up) = geo::enu(lat, lon);
            let nrm = (up - e * dx - n * dy).normalize();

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

    for j in 0..GRID as u32 - 1 {
        for i in 0..GRID as u32 - 1 {
            let a = j * GRID as u32 + i;
            let (bb, c, dd) = (a + GRID as u32, a + 1, a + GRID as u32 + 1);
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
        let base = out.positions.len() as u32;
        for &k in &edge {
            let (i, j) = (k % GRID, k / GRID);
            let lat = b.n - j as f64 * step;
            let lon = b.w + i as f64 * step;
            let p = geo::to_ecef(lat, lon, heights[k] - depth) - center;
            out.positions.push(p.as_vec3().to_array());
            out.normals.push(out.normals[k]);
            out.uv0.push(out.uv0[k]);
            out.uv1.push(out.uv1[k]);
        }
        for s in 0..edge.len() as u32 - 1 {
            let (t0, t1) = (edge[s as usize] as u32, edge[s as usize + 1] as u32);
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
        let m = build(k, &Dem::flat(0.0, 0), k.ancestor_at(0), &AirportSet::default());
        assert_eq!(m.positions.len(), GRID * GRID + 4 * GRID);
        let b = k.bounds();
        let nw = DVec3::from(m.positions[0].map(|v| v as f64)) + m.center;
        let g = geo::from_ecef(nw);
        assert!((g.lat - b.n).abs() < 1e-6 && (g.lon - b.w).abs() < 1e-6 && g.h.abs() < 0.05);
        // flat ground: normals point straight up
        let (_, _, up) = geo::enu(b.n, b.w);
        assert!(DVec3::from(m.normals[0].map(|v| v as f64)).dot(up) > 0.9999);
        assert!(m.indices.iter().all(|&i| (i as usize) < m.positions.len()));
    }

    #[test]
    fn neighbours_share_edges_and_detail_coords() {
        let a = TileKey::containing(37.62, -122.38, 14);
        let b = TileKey::new(a.z, a.x + 1, a.y);
        let dem = Dem::flat(10.0, 0);
        let (ma, mb) = (build(a, &dem, a, &AirportSet::default()), build(b, &dem, b, &AirportSet::default()));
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
