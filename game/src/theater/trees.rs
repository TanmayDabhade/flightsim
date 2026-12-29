//! Trees for a ground tile, all in one mesh, so a wood costs one draw call. map.rs says where they grow; this puts
//! them on the tile's own surface and gives them shape.

use bevy::math::{DVec3, Vec3};

use super::key::TileKey;
use super::map::{self, Tree, World as Map, TREE_GAP};
use super::mesh::TileMeshData;
use super::MAX_LEVEL;
use crate::geo;

/// Trees stand on the finest tiles and the ones a level coarser, which keep one in four and make them wider and plainer,
/// so a wood looks as thick from further off. Beyond that the ground's colour is enough.
const LEVELS: u8 = 2;
/// Steepest ground (0 flat .. 1 vertical) a tree holds on to.
const STEEPEST: f64 = 0.16;
const SIDES: usize = 5;

#[derive(Default)]
pub struct TreeMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    /// Linear RGBA.
    pub colors: Vec<[f32; 4]>,
    pub indices: Vec<u32>,
}

/// The trees on a tile, in the same axes and around the same centre as its ground.
pub fn build(key: TileKey, map: &Map, ground: &TileMeshData) -> TreeMesh {
    let mut out = TreeMesh::default();
    if key.z > MAX_LEVEL || key.z + LEVELS <= MAX_LEVEL {
        return out;
    }
    let every = 1i64 << (MAX_LEVEL - key.z);
    let b = key.bounds();
    let ((x0, y0), (x1, y1)) = (map::km_of(b.n, b.w), map::km_of(b.s, b.e));
    // squares are counted over the whole world, so a tree stays put when the tile under it is swapped for a finer one
    let span = |a: f64, b: f64| ((a / TREE_GAP).floor() as i64).div_euclid(every)..=((b / TREE_GAP).floor() as i64).div_euclid(every);
    let (east, north, up) = geo::enu(key.center().0, key.center().1);
    let frame = [east, north, up].map(|v| v.as_vec3());
    for j in span(y0, y1) {
        for i in span(x0, x1) {
            let Some(t) = map.tree(i * every, j * every) else { continue };
            let (lat, lon) = map::geo_of(t.x, t.y);
            let (u, v) = ((lon - b.w) / key.size_deg(), (b.n - lat) / key.size_deg());
            // squares on the border belong to the tile the tree itself is in
            if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) || ground.slope(u, v) > STEEPEST {
                continue;
            }
            let foot = geo::to_ecef(lat, lon, ground.height(u, v)) - ground.center;
            out.plant(&t, foot, frame, every > 1);
        }
    }
    out
}

impl TreeMesh {
    /// A fir is two stacked cones, any other tree a trunkless crown; both close at the bottom just above the ground.
    fn plant(&mut self, t: &Tree, foot: DVec3, [east, north, up]: [Vec3; 3], far: bool) {
        let (tall, vary) = (t.tall as f32, t.vary as f32);
        let foot = foot.as_vec3();
        let turn = vary * std::f32::consts::TAU;
        let widen = if far { 1.7 } else { 1.0 };
        let shade = 0.8 + 0.4 * vary;
        // rings from the ground up: height and radius as shares of the tree's height, and how light the leaves are
        let rings: &[(f32, f32, f32)] = match (t.conifer, far) {
            (true, false) => &[(0.06, 0.25, 0.45), (0.50, 0.13, 0.85), (1.0, 0.0, 1.2)],
            (true, true) => &[(0.06, 0.24, 0.6), (1.0, 0.0, 1.2)],
            (false, false) => &[(0.10, 0.20, 0.40), (0.48, 0.44, 0.85), (0.84, 0.28, 1.1), (1.0, 0.0, 1.25)],
            (false, true) => &[(0.15, 0.34, 0.55), (0.70, 0.36, 1.0), (1.0, 0.0, 1.25)],
        };
        let color = if t.conifer { [0.020, 0.047, 0.020] } else { [0.043, 0.075, 0.021] };
        let first = self.positions.len() as u32;
        let last = rings.len() - 1;
        for (k, &(h, r, light)) in rings.iter().enumerate() {
            let n = if k == last { 1 } else { SIDES };
            for s in 0..n {
                let a = turn + (s as f32 + 0.5 * (k % 2) as f32) * std::f32::consts::TAU / SIDES as f32;
                let out = east * a.cos() + north * a.sin();
                // a little lopsided, so a wood isn't rows of the same tree
                let r = r * tall * widen * (0.85 + 0.3 * ((s as f32 * 2.4 + vary * 40.0).sin() * 0.5 + 0.5));
                self.positions.push((foot + up * (h * tall) + out * r).to_array());
                // leaves scatter light: rounder and more skyward than the flat faces really are
                let n = if k == last { up } else { (out * 0.75 + up * (0.25 + 0.6 * h)).normalize() };
                self.normals.push(n.to_array());
                let l = light * shade;
                self.colors.push([color[0] * l * (0.85 + 0.5 * vary), color[1] * l, color[2] * l, 1.0]);
            }
        }
        let n = SIDES as u32;
        for k in 0..last as u32 {
            let a = first + k * n;
            for s in 0..n {
                let next = (s + 1) % n;
                if k + 1 == last as u32 {
                    self.indices.extend_from_slice(&[a + s, a + next, a + n]);
                } else {
                    // odd rings are half a side round from even ones, so the triangles alternate
                    let (b, half) = (a + n, k % 2);
                    let (b0, b1) = if half == 0 { (b + s, b + next) } else { (b + next, b + (s + 2) % n) };
                    self.indices.extend_from_slice(&[a + s, a + next, b0, a + next, b1, b0]);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theater::mesh;

    fn one(conifer: bool, far: bool) -> TreeMesh {
        let mut m = TreeMesh::default();
        let t = Tree { x: 0.0, y: 0.0, tall: 10.0, conifer, vary: 0.3 };
        m.plant(&t, DVec3::ZERO, [Vec3::X, Vec3::NEG_Z, Vec3::Y], far);
        m
    }

    #[test]
    fn faces_point_outward() {
        for (conifer, far) in [(false, false), (true, false), (false, true), (true, true)] {
            let m = one(conifer, far);
            assert_eq!(m.positions.len(), m.normals.len());
            assert_eq!(m.positions.len(), m.colors.len());
            for t in m.indices.chunks(3) {
                let [a, b, c] = [t[0], t[1], t[2]].map(|i| Vec3::from(m.positions[i as usize]));
                let n = (b - a).cross(c - a);
                let mid = (a + b + c) / 3.0;
                assert!(n.length() > 0.1, "a sliver in the {}", if conifer { "fir" } else { "crown" });
                let out = Vec3::new(mid.x, 0.0, mid.z);
                assert!(n.normalize().dot(out.normalize()) > 0.0 || n.normalize().y > 0.5, "inside out at {mid}");
            }
        }
    }

    #[test]
    fn a_coarser_tile_keeps_trees_where_they_were() {
        let map = Map::new(&[]);
        // the thickest wood in a stretch of the western forests
        let key = (0..200)
            .map(|i| {
                let (lat, lon) = map::geo_of(200.0 + (i % 20) as f64 * 5.0, 380.0 + (i / 20) as f64 * 9.0);
                TileKey::containing(lat, lon, MAX_LEVEL - 1)
            })
            .max_by_key(|k| {
                let ((x0, y0), (i, j)) = (map::km_of(k.bounds().n, k.bounds().w), (0..10, 0..10));
                i.flat_map(|i| j.clone().map(move |j| (i, j))).filter(|(i, j)| map.tree(((x0 + *i as f64 * 0.2) / TREE_GAP) as i64, ((y0 + *j as f64 * 0.2) / TREE_GAP) as i64).is_some()).count()
            })
            .unwrap();
        let ground = |k: TileKey| mesh::build(k, |lat, lon| map.ground(map::km_of(lat, lon).0, map::km_of(lat, lon).1).h);
        let g = ground(key);
        let far = build(key, &map, &g);
        let near: Vec<TreeMesh> = key.children().iter().map(|k| build(*k, &map, &ground(*k))).collect();
        let count: usize = near.iter().map(|m| m.positions.len()).sum();
        assert!(far.positions.len() > 1000 && count > far.positions.len() * 3, "{} far, {count} near", far.positions.len());
        assert!(far.positions.iter().all(|p| Vec3::from(*p).length() < g.radius as f32 + 40.0));
        assert!(build(TileKey::containing(key.center().0, key.center().1, MAX_LEVEL - LEVELS), &map, &g).positions.is_empty());
    }
}
