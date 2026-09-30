//! Mesh-building helpers, ported from src/geom.js: lofted skins, superellipse sections, station tables and
//! tapered airfoil surfaces, plus a few open primitives Bevy doesn't have.

use std::f32::consts::{PI, TAU};

use bevy::asset::RenderAssetUsages;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;

#[derive(Default, Clone)]
pub struct MeshBuf {
    pub pos: Vec<Vec3>,
    pub uv: Vec<Vec2>,
    pub idx: Vec<u32>,
    pub col: Vec<[f32; 4]>,
}

impl MeshBuf {
    pub fn transformed(mut self, m: Mat4) -> Self {
        for p in &mut self.pos {
            *p = m.transform_point3(*p);
        }
        self
    }

    pub fn map(mut self, f: impl Fn(Vec3) -> Vec3) -> Self {
        for p in &mut self.pos {
            *p = f(*p);
        }
        self
    }

    /// Area-weighted vertex normals (like three's computeVertexNormals).
    pub fn normals(&self) -> Vec<Vec3> {
        let mut n = vec![Vec3::ZERO; self.pos.len()];
        for t in self.idx.chunks_exact(3) {
            let (a, b, c) = (t[0] as usize, t[1] as usize, t[2] as usize);
            let f = (self.pos[b] - self.pos[a]).cross(self.pos[c] - self.pos[a]);
            n[a] += f;
            n[b] += f;
            n[c] += f;
        }
        n.into_iter().map(|v| v.normalize_or(Vec3::Y)).collect()
    }

    pub fn into_mesh(self) -> Mesh {
        let normals: Vec<[f32; 3]> = self.normals().iter().map(|v| v.to_array()).collect();
        let uv: Vec<[f32; 2]> = if self.uv.len() == self.pos.len() {
            self.uv.iter().map(|v| v.to_array()).collect()
        } else {
            vec![[0.0, 0.0]; self.pos.len()]
        };
        let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD)
            .with_inserted_attribute(Mesh::ATTRIBUTE_POSITION, self.pos.iter().map(|v| v.to_array()).collect::<Vec<_>>())
            .with_inserted_attribute(Mesh::ATTRIBUTE_NORMAL, normals)
            .with_inserted_attribute(Mesh::ATTRIBUTE_UV_0, uv);
        if self.col.len() == self.pos.len() {
            m.insert_attribute(Mesh::ATTRIBUTE_COLOR, self.col);
        }
        m.insert_indices(Indices::U32(self.idx));
        m
    }
}

fn centroid(r: &[Vec3]) -> Vec3 {
    r.iter().copied().sum::<Vec3>() / r.len() as f32
}

/// Skin rings (each the same length, implicitly closed) into one mesh; u runs around each ring, v along the list.
pub fn loft(rings: &[Vec<Vec3>], cap_start: bool, cap_end: bool) -> MeshBuf {
    let n = rings[0].len();
    let m = rings.len();
    let mut b = MeshBuf::default();
    for (j, ring) in rings.iter().enumerate() {
        for i in 0..=n {
            b.pos.push(ring[i % n]);
            b.uv.push(Vec2::new(i as f32 / n as f32, j as f32 / (m - 1) as f32));
        }
    }
    // winding: pick the order whose normal points away from the ring's centre, tested on the widest ring
    let mut jw = 0;
    let mut best = -1.0;
    for (j, r) in rings.iter().enumerate().take(m - 1) {
        let d = r[0].distance(centroid(r));
        if d > best {
            best = d;
            jw = j;
        }
    }
    let c0 = centroid(&rings[jw]);
    let mut outward = 0.0;
    for i in 0..n {
        let (a, bb, c) = (rings[jw][i], rings[jw][(i + 1) % n], rings[jw + 1][i]);
        outward += (bb - a).cross(c - a).dot(a - c0);
    }
    let flip = outward < 0.0;
    let w = (n + 1) as u32;
    for j in 0..(m - 1) as u32 {
        for i in 0..n as u32 {
            let a = j * w + i;
            let (bb, c, d) = (a + 1, a + w, a + w + 1);
            if flip {
                b.idx.extend_from_slice(&[a, c, bb, bb, c, d]);
            } else {
                b.idx.extend_from_slice(&[a, bb, c, bb, d, c]);
            }
        }
    }
    let mut cap = |ring: &Vec<Vec3>, neighbour: &Vec<Vec3>, v: f32| {
        let c = centroid(ring);
        let away = c - centroid(neighbour);
        let base = b.pos.len() as u32;
        b.pos.push(c);
        b.uv.push(Vec2::new(0.5, v));
        for p in ring {
            b.pos.push(*p);
            b.uv.push(Vec2::new(0.5, v));
        }
        let rev = (ring[0] - c).cross(ring[1] - c).dot(away) < 0.0;
        for i in 0..n as u32 {
            let (a, bb) = (base + 1 + i, base + 1 + (i + 1) % n as u32);
            if rev {
                b.idx.extend_from_slice(&[base, bb, a]);
            } else {
                b.idx.extend_from_slice(&[base, a, bb]);
            }
        }
    };
    if cap_start {
        cap(&rings[0], &rings[1], 0.0);
    }
    if cap_end {
        cap(&rings[m - 1], &rings[m - 2], 1.0);
    }
    b
}

/// Superellipse cross-section at z: half-width w, height above / below the centreline t / b, exponent e.
pub fn section(z: f32, w: f32, t: f32, b: f32, yc: f32, e: f32, count: usize) -> Vec<Vec3> {
    (0..count)
        .map(|i| {
            let a = i as f32 / count as f32 * TAU;
            let (s, c) = a.sin_cos();
            let x = w * c.signum() * c.abs().powf(2.0 / e);
            let y = yc + if s >= 0.0 { t } else { b } * s.signum() * s.abs().powf(2.0 / e);
            Vec3::new(x, y, z)
        })
        .collect()
}

/// Interpolate a table of stations [z, values...] at z; returns the whole row.
pub fn station_at<const N: usize>(table: &[[f32; N]], z: f32) -> [f32; N] {
    if z <= table[0][0] {
        return table[0];
    }
    for w in table.windows(2) {
        let (a, b) = (w[0], w[1]);
        if z <= b[0] {
            let t = (z - a[0]) / (b[0] - a[0]);
            let mut out = a;
            for k in 0..N {
                out[k] = a[k] + (b[k] - a[k]) * t;
            }
            return out;
        }
    }
    table[table.len() - 1]
}

#[derive(Clone, Copy, Debug)]
pub struct Station {
    pub s: f32,
    pub le: f32,
    pub chord: f32,
}

/// Symmetric NACA 00xx ring, cosine-spaced: trailing edge -> leading edge along the top, back along the bottom.
fn airfoil_ring() -> Vec<(f32, f32)> {
    const AF_N: usize = 12;
    let top: Vec<(f32, f32)> = (0..=AF_N)
        .map(|i| {
            let x = 0.5 * (1.0 - (PI * i as f32 / AF_N as f32).cos());
            let yt = 5.0 * (0.2969 * x.sqrt() - 0.1260 * x - 0.3516 * x * x + 0.2843 * x.powi(3) - 0.1036 * x.powi(4));
            (x, yt)
        })
        .collect();
    let mut ring: Vec<(f32, f32)> = (0..=AF_N).rev().map(|i| top[i]).collect();
    ring.extend((1..AF_N).map(|i| (top[i].0, -top[i].1)));
    ring
}

/// A tapered lifting surface lofted between airfoil sections. `map(s, z, t)` places spanwise s, chordwise z
/// and thickness offset t. `tc` is thickness / chord.
pub fn airfoil_surface(stations: &[Station], tc: f32, map: impl Fn(f32, f32, f32) -> Vec3) -> MeshBuf {
    let af = airfoil_ring();
    let rings: Vec<Vec<Vec3>> = stations
        .iter()
        .map(|st| af.iter().map(|&(x, y)| map(st.s, st.le + x * st.chord, y * tc * st.chord)).collect())
        .collect();
    loft(&rings, true, true)
}

/// Open (uncapped) tube along Y, centred, like three's CylinderGeometry(rTop, rBottom, h, seg, 1, true).
pub fn tube(r_top: f32, r_bottom: f32, h: f32, seg: usize) -> MeshBuf {
    let ring = |r: f32, y: f32| (0..seg).map(|i| {
        let a = i as f32 / seg as f32 * TAU;
        Vec3::new(r * a.sin(), y, r * a.cos())
    }).collect::<Vec<_>>();
    loft(&[ring(r_bottom, -h / 2.0), ring(r_top, h / 2.0)], false, false)
}

/// Open cone along +Z: base ring of radius r at z = 0, apex at z = len.
pub fn cone_z(r: f32, len: f32, seg: usize) -> MeshBuf {
    let mut b = MeshBuf::default();
    b.pos.push(Vec3::new(0.0, 0.0, len));
    for i in 0..seg {
        let a = i as f32 / seg as f32 * TAU;
        b.pos.push(Vec3::new(r * a.cos(), r * a.sin(), 0.0));
    }
    for i in 0..seg as u32 {
        b.idx.extend_from_slice(&[0, 1 + i, 1 + (i + 1) % seg as u32]);
    }
    b
}

/// Unit upper hemisphere (y >= 0).
pub fn hemisphere(seg_w: usize, seg_h: usize) -> MeshBuf {
    let mut b = MeshBuf::default();
    for j in 0..=seg_h {
        let th = j as f32 / seg_h as f32 * PI / 2.0;
        for i in 0..=seg_w {
            let ph = i as f32 / seg_w as f32 * TAU;
            b.pos.push(Vec3::new(-ph.cos() * th.sin(), th.cos(), ph.sin() * th.sin()));
            b.uv.push(Vec2::new(i as f32 / seg_w as f32, j as f32 / seg_h as f32));
        }
    }
    let w = (seg_w + 1) as u32;
    for j in 0..seg_h as u32 {
        for i in 0..seg_w as u32 {
            let a = j * w + i;
            b.idx.extend_from_slice(&[a, a + w, a + 1, a + 1, a + w, a + w + 1]);
        }
    }
    b
}

/// A flat plate: polygon (x, z) extruded between y0 and y1, flat-shaded faces.
pub fn prism(poly: &[Vec2], y0: f32, y1: f32) -> MeshBuf {
    let mut b = MeshBuf::default();
    let c = poly.iter().copied().sum::<Vec2>() / poly.len() as f32;
    for y in [y0, y1] {
        let base = b.pos.len() as u32;
        b.pos.push(Vec3::new(c.x, y, c.y));
        b.pos.extend(poly.iter().map(|p| Vec3::new(p.x, y, p.y)));
        let n = poly.len() as u32;
        for i in 0..n {
            let (p, q) = (base + 1 + i, base + 1 + (i + 1) % n);
            if y == y1 { b.idx.extend_from_slice(&[base, q, p]) } else { b.idx.extend_from_slice(&[base, p, q]) }
        }
    }
    for i in 0..poly.len() {
        let (p, q) = (poly[i], poly[(i + 1) % poly.len()]);
        let base = b.pos.len() as u32;
        b.pos.extend([Vec3::new(p.x, y0, p.y), Vec3::new(q.x, y0, q.y), Vec3::new(q.x, y1, q.y), Vec3::new(p.x, y1, p.y)]);
        b.idx.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }
    b
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loft_normals_point_outward() {
        let rings: Vec<Vec<Vec3>> = [0.0, 1.0, 2.0].iter().map(|&z| section(z, 1.0, 1.0, 1.0, 0.0, 2.0, 16)).collect();
        let b = loft(&rings, true, true);
        let n = b.normals();
        // a vertex on the side of the middle ring faces away from the axis
        let k = 17 + 4; // ring 1, point 4 (top)
        assert!(n[k].dot(Vec3::new(b.pos[k].x, b.pos[k].y, 0.0)) > 0.5);
    }

    #[test]
    fn stations_interpolate() {
        let t = [[0.0, 1.0, 10.0], [2.0, 3.0, 30.0]];
        assert_eq!(station_at(&t, 1.0), [1.0, 2.0, 20.0]);
        assert_eq!(station_at(&t, -5.0), t[0]);
        assert_eq!(station_at(&t, 9.0), t[1]);
    }

    #[test]
    fn airfoil_is_closed_and_thin() {
        let r = airfoil_ring();
        assert_eq!(r.len(), 24);
        let max_t = r.iter().map(|p| p.1.abs()).fold(0.0, f32::max);
        assert!((max_t - 0.5).abs() < 0.02); // 5 * thickness formula peaks at ~0.5 of t/c
    }
}
