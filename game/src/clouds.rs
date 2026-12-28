//! A drifting layer of fair-weather cumulus. It's a stack of thin, curved, transparent sheets centred under the
//! camera (so they always reach the horizon) that sample one tileable noise texture at a few scales. Each sheet
//! takes a cross-section of the same cloud field, thinner toward the tops, so together they read as flat-
//! bottomed puffy clouds with depth. The pattern is pinned to the ground (not the camera) and blows with the
//! wind, and the detail layer drifts at its own speed so the shapes slowly change.
//!
//! The sheets draw in the transparent pass, after the atmosphere has been composited onto the opaque scene,
//! so they fake their own haze toward the horizon instead of getting aerial perspective.

use bevy::asset::RenderAssetUsages;
use bevy::light::light_consts::lux;
use bevy::light::NotShadowCaster;
use bevy::math::{DVec2, DVec3};
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

use crate::camera::CameraView;
use crate::geo;
use crate::origin::{Frame, RenderOrigin};
use crate::terrain::linear_image;

/// Cloud base and top, metres above sea level.
const BASE_M: f64 = 1700.0;
const TOP_M: f64 = 2500.0;
/// Number of sheets between base and top.
const SHEETS: usize = 6;
/// How far the sheets reach from the camera, metres.
const RADIUS_M: f32 = 60_000.0;
/// Wind the clouds drift with, m/s (x east, y north): a westerly sea breeze.
const WIND: DVec2 = DVec2::new(9.0, 2.5);
/// The detail layer's extra drift, m/s, so shapes evolve rather than translate rigidly.
const WIND_DETAIL: DVec2 = DVec2::new(-3.0, 4.0);
/// Repeat lengths of the noise at its three scales, metres. Each divides the first, so one wrap of the
/// offsets lines all of them up.
const PERIODS: [f64; 3] = [16_384.0, 4_096.0, 1_024.0];
/// Fixed reference point for the ground-pinned cloud pattern.
const ANCHOR: (f64, f64) = crate::theater::map::CENTRE;

#[derive(ShaderType, Debug, Clone, Copy, Default)]
pub struct CloudParams {
    /// xy: the large-scale pattern's offset (m) at the sheet centre; zw: the detail layer's.
    pub offset: Vec4,
    /// xyz: direction to the sun in the render frame; w: this sheet's height through the layer, 0 base .. 1 top.
    pub sun: Vec4,
    /// rgb: sunlight reaching the clouds, lux; w: coverage (0 clear .. 1 overcast).
    pub sun_lux: Vec4,
    /// x: sheet radius (m); y: layer thickness (m); z: opacity per sheet; w: camera height in the layer, 0..1
    /// (can be outside), for lighting the undersides darker from above.
    pub shape: Vec4,
}

/// The base material only sets up the pipeline (blended, both faces, no shadows or fog); the extension's
/// fragment shader does all the shading.
pub type CloudMaterial = ExtendedMaterial<StandardMaterial, CloudExt>;

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct CloudExt {
    #[uniform(100)]
    pub params: CloudParams,
    #[texture(101)]
    #[sampler(102)]
    pub noise: Handle<Image>,
}

impl MaterialExtension for CloudExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/clouds.wgsl".into()
    }
}

fn cloud_material(noise: Handle<Image>) -> CloudMaterial {
    ExtendedMaterial {
        base: StandardMaterial {
            base_color: Color::WHITE,
            unlit: true,
            alpha_mode: AlphaMode::Blend,
            cull_mode: None,
            double_sided: true,
            fog_enabled: false,
            ..default()
        },
        extension: CloudExt { params: CloudParams::default(), noise },
    }
}

/// One sheet of the stack.
#[derive(Component)]
struct Sheet {
    /// 0 at the base .. 1 at the top.
    frac: f32,
    mat: Handle<CloudMaterial>,
}

#[derive(Resource)]
struct Anchor {
    ecef: DVec3,
    east: DVec3,
    north: DVec3,
}

pub struct CloudsPlugin;

impl Plugin for CloudsPlugin {
    fn build(&self, app: &mut App) {
        let (e, n, _) = geo::enu(ANCHOR.0, ANCHOR.1);
        app.add_plugins(MaterialPlugin::<CloudMaterial>::default())
            .insert_resource(Anchor { ecef: geo::to_ecef(ANCHOR.0, ANCHOR.1, 0.0), east: e, north: n })
            .add_systems(Startup, spawn)
            .add_systems(Update, place.in_set(Frame::Place));
    }
}

fn spawn(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<CloudMaterial>>, mut images: ResMut<Assets<Image>>) {
    let noise = images.add(noise_image(256));
    let mesh = meshes.add(sheet_mesh(RADIUS_M, 28, 72));
    for i in 0..SHEETS {
        let frac = i as f32 / (SHEETS - 1) as f32;
        let mat = mats.add(cloud_material(noise.clone()));
        commands.spawn((
            Mesh3d(mesh.clone()),
            MeshMaterial3d(mat.clone()),
            Sheet { frac, mat },
            NotShadowCaster,
            Transform::default(),
            Visibility::default(),
        ));
    }
}

/// Keep the sheets under the camera at their heights and feed them the pattern offsets and the sun.
fn place(
    origin: Res<RenderOrigin>,
    view: Res<CameraView>,
    time: Res<Time>,
    anchor: Res<Anchor>,
    lights: Query<&Transform, (With<DirectionalLight>, Without<Sheet>)>,
    mut sheets: Query<(&Sheet, &mut Transform)>,
    mut mats: ResMut<Assets<CloudMaterial>>,
) {
    let cam = geo::from_ecef(view.ecef);
    let rel = view.ecef - anchor.ecef;
    let here = DVec2::new(rel.dot(anchor.east), rel.dot(anchor.north));
    let t = time.elapsed_secs_f64();
    // offsets wrapped by the largest period (every period divides it) to keep f32 precision in the shader
    let wrap = |v: DVec2| DVec2::new(v.x.rem_euclid(PERIODS[0]), v.y.rem_euclid(PERIODS[0])).as_vec2();
    let big = wrap(here - WIND * t);
    let detail = wrap(here - (WIND + WIND_DETAIL) * t);
    let sun = lights.iter().next().map(|l| -l.forward().as_vec3()).unwrap_or(Vec3::Y);
    // sunlight through the atmosphere at the afternoon sun's height: a little warm
    let sun_lux = Vec3::new(1.0, 0.94, 0.84) * lux::RAW_SUNLIGHT * 0.82;
    let thick = (TOP_M - BASE_M) as f32;
    let cam_in = ((cam.h - BASE_M) / (TOP_M - BASE_M)) as f32;
    for (sheet, mut tf) in &mut sheets {
        let alt = BASE_M + (TOP_M - BASE_M) * sheet.frac as f64;
        tf.translation = origin.local(geo::to_ecef(cam.lat, cam.lon, alt));
        tf.rotation = Quat::IDENTITY;
        if let Some(mut m) = mats.get_mut(&sheet.mat) {
            m.extension.params = CloudParams {
                offset: Vec4::new(big.x, big.y, detail.x, detail.y),
                sun: sun.extend(sheet.frac),
                sun_lux: sun_lux.extend(0.42),
                shape: Vec4::new(RADIUS_M, thick, 0.32, cam_in),
            };
        }
    }
}

/// A flat disc of `rings` x `segs`, denser near the middle, with its rim dropped for the Earth's curvature so
/// the far clouds sink toward the horizon. UV is metres east / north of the centre.
fn sheet_mesh(radius: f32, rings: usize, segs: usize) -> Mesh {
    let earth = geo::A as f32;
    let mut pos = vec![[0.0, 0.0, 0.0]];
    let mut uv = vec![[0.0, 0.0]];
    for i in 1..=rings {
        let f = i as f32 / rings as f32;
        let r = radius * f * f;
        let drop = r * r / (2.0 * earth);
        for j in 0..segs {
            let a = std::f32::consts::TAU * j as f32 / segs as f32;
            let (x, z) = (r * a.cos(), r * a.sin());
            pos.push([x, -drop, z]);
            uv.push([x, -z]);
        }
    }
    let nrm = vec![[0.0, 1.0, 0.0]; pos.len()];
    let mut idx = vec![];
    let segs32 = segs as u32;
    for j in 0..segs32 {
        idx.extend_from_slice(&[0, 1 + (j + 1) % segs32, 1 + j]);
    }
    for i in 0..(rings as u32 - 1) {
        let a0 = 1 + i * segs32;
        let b0 = a0 + segs32;
        for j in 0..segs32 {
            let j1 = (j + 1) % segs32;
            let (a, b, c, d) = (a0 + j, a0 + j1, b0 + j, b0 + j1);
            idx.extend_from_slice(&[a, b, d, a, d, c]);
        }
    }
    let mut mesh = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::RENDER_WORLD);
    mesh.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    mesh.insert_attribute(Mesh::ATTRIBUTE_NORMAL, nrm);
    mesh.insert_attribute(Mesh::ATTRIBUTE_UV_0, uv);
    mesh.insert_indices(Indices::U32(idx));
    mesh
}

/// Tileable `n` x `n` fractal value noise: red is the cloud field, green an independent field for detail and
/// erosion. Lattice indices wrap at each octave's frequency, so the texture repeats seamlessly.
fn noise_image(n: usize) -> Image {
    let r = periodic_fbm(n, 4, 6, 0x9E37_79B9);
    let g = periodic_fbm(n, 8, 5, 0x85EB_CA6B);
    let mut rgba = Vec::with_capacity(n * n * 4);
    for i in 0..n * n {
        rgba.extend_from_slice(&[r[i], g[i], 0, 255]);
    }
    linear_image(rgba, n as u32, n as u32, true)
}

fn lattice(x: i64, y: i64, period: i64, seed: u32) -> f32 {
    let (x, y) = (x.rem_euclid(period) as u32, y.rem_euclid(period) as u32);
    let mut h = x.wrapping_mul(0x8DA6_B343) ^ y.wrapping_mul(0xD816_3841) ^ seed;
    h = (h ^ (h >> 13)).wrapping_mul(0x5BD1_E995);
    h ^= h >> 15;
    h as f32 / u32::MAX as f32
}

/// Fractal value noise over one tile, `base` lattice cells across at the first octave, normalised to 0..255.
fn periodic_fbm(n: usize, base: i64, octaves: u32, seed: u32) -> Vec<u8> {
    let mut v = vec![0.0f32; n * n];
    for (o, amp) in (0..octaves).map(|o| (o, 0.5f32.powi(o as i32))) {
        let cells = base << o;
        let s = seed.wrapping_add(o.wrapping_mul(0x632B_E5AB));
        for j in 0..n {
            for i in 0..n {
                let x = i as f32 / n as f32 * cells as f32;
                let y = j as f32 / n as f32 * cells as f32;
                let (xi, yi) = (x.floor() as i64, y.floor() as i64);
                let (fx, fy) = (x - xi as f32, y - yi as f32);
                let (ux, uy) = (fx * fx * (3.0 - 2.0 * fx), fy * fy * (3.0 - 2.0 * fy));
                let a = lattice(xi, yi, cells, s);
                let b = lattice(xi + 1, yi, cells, s);
                let c = lattice(xi, yi + 1, cells, s);
                let d = lattice(xi + 1, yi + 1, cells, s);
                let top = a + (b - a) * ux;
                let bot = c + (d - c) * ux;
                v[j * n + i] += (top + (bot - top) * uy) * amp;
            }
        }
    }
    let (lo, hi) = v.iter().fold((f32::MAX, f32::MIN), |(l, h), &x| (l.min(x), h.max(x)));
    v.iter().map(|&x| (((x - lo) / (hi - lo).max(1e-6)) * 255.0).round() as u8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn noise_tiles_seamlessly() {
        let n = 64;
        let v = periodic_fbm(n, 4, 5, 7);
        let d = |a: u8, b: u8| (a as i32 - b as i32).abs();
        let seam = (0..n).map(|j| d(v[j * n + n - 1], v[j * n])).max().unwrap();
        let inner = (0..n).map(|j| d(v[j * n + 1], v[j * n])).max().unwrap();
        assert!(seam <= inner * 3 + 4, "seam {seam} inner {inner}");
        assert!(v.iter().any(|&x| x == 0) && v.iter().any(|&x| x == 255));
    }

    #[test]
    fn periods_divide_the_wrap() {
        for p in PERIODS {
            assert_eq!(PERIODS[0] % p, 0.0);
        }
    }

    #[test]
    fn sheet_mesh_is_well_formed() {
        let m = sheet_mesh(1000.0, 4, 8);
        let n = m.count_vertices();
        assert_eq!(n, 1 + 4 * 8);
        let Some(Indices::U32(idx)) = m.indices() else { panic!() };
        assert!(idx.iter().all(|&i| (i as usize) < n));
    }
}
