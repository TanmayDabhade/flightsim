//! Flight effects drawn around the aircraft: condensation over the wing in a hard pull, vapor trails off the
//! wingtips, and tyre smoke on touchdown. All of them use one soft, procedurally made cloud texture on flat
//! sheets, so they cost a handful of draws. The vapor follows each aircraft's `Anim::vapor` (so other pilots'
//! jets show it too); the trails are remembered in ECEF and stay where they were left in the air; the smoke is
//! our own landing's.

use std::collections::VecDeque;

use bevy::asset::RenderAssetUsages;
use bevy::light::NotShadowCaster;
use bevy::math::DVec3;
use bevy::mesh::{Indices, PrimitiveTopology};
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::camera::CameraView;
use crate::craft::{Anim, Player, Pose};
use crate::jet::Look;
use crate::origin::{Frame, RenderOrigin};
use crate::sim::Sim;

/// How long a trail lingers, s, and how often it takes a point.
const TRAIL_LIFE: f32 = 1.4;
const TRAIL_STEP: f32 = 1.0 / 30.0;
/// Trail half-width as it leaves the tip, and how much it spreads over its life, m.
const TRAIL_W0: f32 = 0.12;
const TRAIL_GROW: f32 = 0.5;
/// Touchdowns faster than this (m/s) smoke the tyres.
const SMOKE_SPEED: f64 = 25.0;
const PUFF_LIFE: f32 = 2.6;

/// Where an aircraft's effects come from, in its own axes (nose toward -Z, right +X, origin `gear_h` above the
/// wheels). The right side; the left mirrors it.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct FxPoints {
    /// Where the trailing vortex leaves the right wingtip.
    pub tip: Vec3,
    /// The right main wheel's contact with the ground.
    pub main: Vec3,
    /// The vapor sheet over the right wing root (and leading-edge extension): centre and half-size (span, chord).
    pub vapor: Option<(Vec3, Vec2)>,
}

impl FxPoints {
    pub fn of(look: Look) -> Option<Self> {
        Some(match look {
            Look::Hornet => Self { tip: Vec3::new(6.26, -0.25, 3.0), main: Vec3::new(1.62, -1.6, 1.3), vapor: Some((Vec3::new(1.9, 0.35, 0.2), Vec2::new(1.5, 3.0))) },
            // measured off the assets (authored.rs: right is the asset's -Z)
            Look::Viper => Self { tip: Vec3::new(5.0, 0.2, 3.7), main: Vec3::new(1.15, -1.6, 1.72), vapor: Some((Vec3::new(1.8, 0.3, 0.4), Vec2::new(1.3, 2.7))) },
            Look::SuperHornet => Self { tip: Vec3::new(6.8, 0.17, 4.5), main: Vec3::new(1.86, -2.0, 2.42), vapor: Some((Vec3::new(2.1, 0.45, 0.4), Vec2::new(1.7, 3.3))) },
            Look::Light => return None,
        })
    }

    fn sides(p: Vec3) -> [Vec3; 2] {
        [Vec3::new(-p.x, p.y, p.z), p]
    }
}

/// The shared texture and sheet.
#[derive(Resource)]
struct FxAssets {
    soft: Handle<Image>,
    quad: Handle<Mesh>,
    trail_mat: Handle<StandardMaterial>,
}

/// An aircraft's vapor material (its opacity follows the aircraft's `Anim::vapor`).
#[derive(Component)]
struct VaporMat(Handle<StandardMaterial>);

/// An aircraft's wingtip trails: recent tip positions (ECEF) with their age and strength, left and right.
#[derive(Component)]
struct Trail {
    ribbon: Entity,
    mesh: Handle<Mesh>,
    points: VecDeque<([DVec3; 2], f32, f32)>,
    since: f32,
}

/// A trail's ribbon, drawn in render-origin coordinates and rebuilt every frame.
#[derive(Component)]
struct Ribbon;

/// A tyre-smoke puff: where it is, how it drifts, how old.
#[derive(Component)]
struct Puff {
    at: DVec3,
    drift: DVec3,
    age: f32,
    size: f32,
}

pub struct FxPlugin;

impl Plugin for FxPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup)
            .add_systems(Update, (attach, vapor, smoke).in_set(Frame::Follow).after(crate::sim::follow))
            .add_systems(Update, (trails, puffs, drop_orphans).in_set(Frame::Place));
    }
}

/// A soft round cloud: opaque white in the middle fading to nothing at the edge, a little lumpy.
fn soft_texture() -> Image {
    const N: usize = 64;
    let mut px = vec![0u8; N * N * 4];
    for y in 0..N {
        for x in 0..N {
            let (u, v) = ((x as f32 + 0.5) / N as f32 * 2.0 - 1.0, (y as f32 + 0.5) / N as f32 * 2.0 - 1.0);
            let r = (u * u + v * v).sqrt();
            let lump = 0.85 + 0.15 * ((u * 9.0).sin() * (v * 7.0 + 1.3).sin());
            let a = ((1.0 - r).max(0.0).powf(1.6) * lump).clamp(0.0, 1.0);
            let i = (y * N + x) * 4;
            px[i..i + 4].copy_from_slice(&[255, 255, 255, (a * 255.0) as u8]);
        }
    }
    Image::new(Extent3d { width: N as u32, height: N as u32, depth_or_array_layers: 1 }, TextureDimension::D2, px, TextureFormat::Rgba8UnormSrgb, RenderAssetUsages::RENDER_WORLD)
}

fn cloud(soft: &Handle<Image>, color: Color) -> StandardMaterial {
    StandardMaterial {
        base_color: color,
        base_color_texture: Some(soft.clone()),
        unlit: true,
        alpha_mode: AlphaMode::Blend,
        double_sided: true,
        cull_mode: None,
        ..default()
    }
}

fn setup(mut commands: Commands, mut images: ResMut<Assets<Image>>, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>) {
    let soft = images.add(soft_texture());
    // a unit sheet in the XZ plane (seen from above), and the trails' material: vertex colours carry the fade
    let quad = meshes.add(Plane3d::default().mesh().size(1.0, 1.0));
    let trail_mat = mats.add(StandardMaterial { base_color: Color::srgb(0.93, 0.95, 0.98), unlit: true, alpha_mode: AlphaMode::Blend, double_sided: true, cull_mode: None, ..default() });
    commands.insert_resource(FxAssets { soft, quad, trail_mat });
}

/// Give each new aircraft its vapor sheets and its trail.
fn attach(
    mut commands: Commands,
    fx: Option<Res<FxAssets>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    new: Query<(Entity, &FxPoints), Added<FxPoints>>,
) {
    let Some(fx) = fx else { return };
    for (root, p) in &new {
        if let Some((c, half)) = p.vapor {
            let mat = mats.add(cloud(&fx.soft, Color::srgba(0.95, 0.96, 0.99, 0.0)));
            for at in FxPoints::sides(c) {
                // a flat sheet hugging the wing and a second one tilted up across it, for some depth
                for tilt in [0.0f32, 0.45] {
                    let roll = if at.x < 0.0 { -tilt } else { tilt };
                    commands.spawn((
                        Mesh3d(fx.quad.clone()),
                        MeshMaterial3d(mat.clone()),
                        Transform::from_translation(at).with_rotation(Quat::from_rotation_z(roll)).with_scale(Vec3::new(half.x * 2.0, 1.0, half.y * 2.0)),
                        Visibility::Hidden,
                        ChildOf(root),
                        VaporSheet(root),
                        NotShadowCaster,
                    ));
                }
            }
            commands.entity(root).insert(VaporMat(mat));
        }
        // never an empty mesh: the renderer's mesh allocator mishandles zero-sized vertex buffers, so a trail with
        // nothing to show is hidden instead, over a placeholder
        let mesh = meshes.add(placeholder());
        let ribbon = commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(fx.trail_mat.clone()), Transform::default(), Visibility::Hidden, Ribbon, NotShadowCaster)).id();
        commands.entity(root).insert(Trail { ribbon, mesh, points: VecDeque::new(), since: 0.0 });
    }
}

/// A vapor sheet, and whose.
#[derive(Component)]
struct VaporSheet(Entity);

/// How thick the vapor looks: it billows rather than holding steady.
fn vapor_alpha(v: f32, t: f32) -> f32 {
    if v <= 0.02 { 0.0 } else { (v * 0.7 * (0.82 + 0.18 * (t * 23.0).sin() * (t * 7.3).cos())).clamp(0.0, 0.75) }
}

fn vapor(time: Res<Time>, mut mats: ResMut<Assets<StandardMaterial>>, crafts: Query<(&Anim, &VaporMat)>, mut sheets: Query<(&VaporSheet, &mut Visibility)>) {
    let t = time.elapsed_secs();
    for (a, m) in &crafts {
        let alpha = vapor_alpha(a.vapor, t);
        if let Some(mut mat) = mats.get_mut(&m.0)
            && (mat.base_color.alpha() - alpha).abs() > 0.004
        {
            mat.base_color.set_alpha(alpha);
        }
    }
    for (s, mut vis) in &mut sheets {
        let on = crafts.get(s.0).is_ok_and(|(a, _)| a.vapor > 0.02);
        let want = if on { Visibility::Inherited } else { Visibility::Hidden };
        if *vis != want {
            *vis = want;
        }
    }
}

/// Record each aircraft's wingtips while it pulls vapor, and rebuild its trail ribbons facing the camera.
fn trails(
    time: Res<Time>,
    origin: Res<RenderOrigin>,
    view: Res<CameraView>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut crafts: Query<(&Pose, &Anim, &FxPoints, &mut Trail)>,
    mut ribbons: Query<&mut Visibility, With<Ribbon>>,
) {
    let dt = time.delta_secs();
    for (pose, a, p, mut trail) in &mut crafts {
        let tips = FxPoints::sides(p.tip).map(|tip| pose.pos + pose.q * tip.as_dvec3());
        for pt in trail.points.iter_mut() {
            pt.1 += dt;
        }
        while trail.points.front().is_some_and(|pt| pt.1 > TRAIL_LIFE) {
            trail.points.pop_front();
        }
        trail.since += dt;
        if trail.since >= TRAIL_STEP {
            trail.since = 0.0;
            // a jump (a restart, a respawn) must not draw a streak across the sky
            if trail.points.back().is_some_and(|pt| pt.0[0].distance(tips[0]) > 200.0) {
                trail.points.clear();
            }
            if a.vapor > 0.02 || trail.points.back().is_some_and(|pt| pt.2 > 0.02) {
                trail.points.push_back((tips, 0.0, a.vapor));
            }
        }
        let shown = !trail.points.is_empty();
        if let Ok(mut vis) = ribbons.get_mut(trail.ribbon) {
            let want = if shown { Visibility::Inherited } else { Visibility::Hidden };
            if *vis != want {
                *vis = want;
            }
        }
        if !shown {
            continue;
        }
        let mut pts: Vec<([DVec3; 2], f32, f32)> = trail.points.iter().copied().collect();
        pts.push((tips, 0.0, a.vapor));
        let mesh = ribbon_mesh(&pts, &origin, view.ecef);
        if let Some(mut m) = meshes.get_mut(&trail.mesh) {
            *m = mesh;
        }
    }
}

/// A one-triangle stand-in for a ribbon with nothing to draw (it is hidden meanwhile).
fn placeholder() -> Mesh {
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, vec![[0.0f32; 3]; 3]);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; 3]);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, vec![[1.0f32, 1.0, 1.0, 0.0]; 3]);
    m.insert_indices(Indices::U32(vec![0, 1, 2]));
    m
}

/// Two ribbons (one per wingtip) through `pts`, oldest first, each turned edge-on to the camera at `eye`.
fn ribbon_mesh(pts: &[([DVec3; 2], f32, f32)], origin: &RenderOrigin, eye: DVec3) -> Mesh {
    let (mut pos, mut col, mut idx) = (Vec::<[f32; 3]>::new(), Vec::<[f32; 4]>::new(), Vec::<u32>::new());
    let eye = origin.local(eye);
    if pts.len() >= 2 {
        for side in 0..2 {
            let base = pos.len() as u32;
            let local: Vec<Vec3> = pts.iter().map(|pt| origin.local(pt.0[side])).collect();
            for (i, pt) in pts.iter().enumerate() {
                let along = (local[(i + 1).min(local.len() - 1)] - local[i.saturating_sub(1)]).normalize_or_zero();
                let across = along.cross(eye - local[i]).normalize_or_zero();
                let life = 1.0 - pt.1 / TRAIL_LIFE;
                let w = TRAIL_W0 + TRAIL_GROW * (1.0 - life);
                let alpha = (pt.2 * life * 0.55).clamp(0.0, 1.0);
                for s in [-1.0, 1.0] {
                    pos.push((local[i] + across * w * s).to_array());
                    col.push([1.0, 1.0, 1.0, alpha]);
                }
            }
            for i in 0..pts.len() as u32 - 1 {
                let k = base + i * 2;
                idx.extend([k, k + 1, k + 2, k + 1, k + 3, k + 2]);
            }
        }
    }
    let n = pos.len();
    let mut m = Mesh::new(PrimitiveTopology::TriangleList, RenderAssetUsages::default());
    m.insert_attribute(Mesh::ATTRIBUTE_POSITION, pos);
    m.insert_attribute(Mesh::ATTRIBUTE_NORMAL, vec![[0.0f32, 1.0, 0.0]; n]);
    m.insert_attribute(Mesh::ATTRIBUTE_COLOR, col);
    m.insert_indices(Indices::U32(idx));
    m
}

/// Smoke from both main wheels when our aircraft touches down.
fn smoke(
    mut commands: Commands,
    fx: Option<Res<FxAssets>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    sim: Res<Sim>,
    player: Query<(&Pose, &FxPoints), With<Player>>,
    mut was_air: Local<bool>,
) {
    let on_ground = sim.fs.on_ground;
    let touched = *was_air && on_ground;
    *was_air = !on_ground;
    let Some(fx) = fx else { return };
    if !touched || sim.crashed || sim.fs.speed < SMOKE_SPEED {
        return;
    }
    let Ok((pose, p)) = player.single() else { return };
    // the tyres spin up against the runway: a burst that hangs back where it was made
    let back = pose.q * DVec3::Z;
    for (w, main) in FxPoints::sides(p.main).into_iter().enumerate() {
        let at = pose.pos + pose.q * main.as_dvec3();
        for k in 0..3 {
            let mat = mats.add(cloud(&fx.soft, Color::srgba(0.82, 0.82, 0.8, 0.0)));
            let spread = (k as f64 - 1.0) * 0.4 + w as f64 * 0.13;
            commands.spawn((
                Mesh3d(fx.quad.clone()),
                MeshMaterial3d(mat),
                Transform::from_scale(Vec3::ZERO),
                Visibility::default(),
                Puff { at: at + back * (k as f64 * 1.5) + pose.q * DVec3::new(spread, 0.3, 0.0), drift: back * (1.5 + k as f64) + pose.q * DVec3::Y * 0.6, age: -0.05 * k as f32, size: 1.2 + 0.4 * k as f32 },
                NotShadowCaster,
            ));
        }
    }
}

/// Grow, drift and fade the smoke, always facing the camera; gone when it has thinned away.
fn puffs(
    mut commands: Commands,
    time: Res<Time>,
    origin: Res<RenderOrigin>,
    view: Res<CameraView>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut q: Query<(Entity, &mut Puff, &mut Transform, &MeshMaterial3d<StandardMaterial>)>,
) {
    let dt = time.delta_secs();
    let eye = origin.local(view.ecef);
    for (e, mut puff, mut t, mat) in &mut q {
        puff.age += dt;
        if puff.age > PUFF_LIFE {
            commands.entity(e).despawn();
            mats.remove(&mat.0);
            continue;
        }
        let f = (puff.age / PUFF_LIFE).max(0.0);
        let drift = puff.drift;
        puff.at += drift * dt as f64;
        puff.drift *= (1.0 - 0.6 * dt as f64).max(0.0);
        let at = origin.local(puff.at);
        let size = puff.size * (1.0 + 3.0 * f.sqrt());
        // the sheet's normal (+Y) toward the camera
        *t = Transform::from_translation(at).with_rotation(Quat::from_rotation_arc(Vec3::Y, (eye - at).normalize_or(Vec3::Y))).with_scale(Vec3::new(size, 1.0, size));
        if let Some(mut m) = mats.get_mut(&mat.0) {
            let fade_in = (puff.age / 0.08).clamp(0.0, 1.0);
            m.base_color.set_alpha(0.75 * fade_in * (1.0 - f).powf(1.5));
        }
    }
}

/// An aircraft gone (another pilot left, a change of type): its trail ribbon goes too.
fn drop_orphans(mut commands: Commands, ribbons: Query<Entity, With<Ribbon>>, trails: Query<&Trail>) {
    for r in &ribbons {
        if !trails.iter().any(|t| t.ribbon == r) {
            commands.entity(r).despawn();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_jet_has_its_points_and_the_light_aircraft_none() {
        for look in [Look::Hornet, Look::Viper, Look::SuperHornet] {
            let p = FxPoints::of(look).unwrap();
            assert!(p.tip.x > 4.0 && p.main.x > 0.5 && p.main.y < -1.0, "{look:?}");
            let [l, r] = FxPoints::sides(p.tip);
            assert_eq!(l.x, -r.x);
        }
        assert_eq!(FxPoints::of(Look::Light), None);
        // the Super Hornet's wings reach further out than the F-16's
        assert!(FxPoints::of(Look::SuperHornet).unwrap().tip.x > FxPoints::of(Look::Viper).unwrap().tip.x + 1.0);
    }

    #[test]
    fn vapor_shows_only_when_there_is_some() {
        assert_eq!(vapor_alpha(0.0, 1.0), 0.0);
        for t in [0.0, 0.3, 1.7] {
            let a = vapor_alpha(1.0, t);
            assert!(a > 0.4 && a <= 0.75, "{a}");
        }
    }

    #[test]
    fn ribbons_fade_and_face_the_camera() {
        let origin = RenderOrigin::at(DVec3::new(6.378e6, 0.0, 0.0));
        let at = |x: f64| [DVec3::new(6.378e6 + 1000.0, 0.0, x), DVec3::new(6.378e6 + 1000.0, 10.0, x)];
        let pts = vec![(at(0.0), 1.0, 1.0), (at(5.0), 0.5, 1.0), (at(10.0), 0.0, 1.0)];
        let m = ribbon_mesh(&pts, &origin, DVec3::new(6.378e6 + 1100.0, 0.0, 5.0));
        let Some(bevy::mesh::VertexAttributeValues::Float32x4(col)) = m.attribute(Mesh::ATTRIBUTE_COLOR) else { panic!() };
        assert_eq!(col.len(), 12, "two ribbons, three points, two edges");
        assert!(col[0][3] < col[4][3], "older points are fainter");
        assert_eq!(m.indices().unwrap().len(), 2 * 2 * 6);
        assert_eq!(ribbon_mesh(&pts[..1], &origin, DVec3::ZERO).count_vertices(), 0, "one point draws nothing");
    }
}
