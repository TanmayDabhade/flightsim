//! Chase camera, ported from game.js: a fixed following distance behind the eased flight path with a level
//! horizon. Drag with the left mouse button to orbit freely, scroll to zoom, C to snap back behind the jet.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::Exposure;
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::math::{DQuat, DVec3};
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::window::PrimaryWindow;

use crate::geo;
use crate::origin::{Frame, RenderOrigin};
use crate::sim::{JetPose, Sim};
use crate::tiles::TileCache;

const FOV_DEG: f32 = 60.0;
const CHASE_DIST: f64 = 22.0;

/// What the terrain streamer needs to know about the view.
#[derive(Resource, Clone, Copy)]
pub struct CameraView {
    pub ecef: DVec3,
    pub target: DVec3,
    pub up: DVec3,
    pub fov_y: f32,
    pub height_px: f32,
}

#[derive(Resource)]
struct Chase {
    heading: f64,
    climb: f64,
    init: bool,
    free: bool,
    yaw: f64,
    pitch: f64,
    dist: f64,
    off: DVec3,
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        let pos = app.world().resource::<JetPose>().pos;
        app.insert_resource(CameraView { ecef: pos, target: pos, up: DVec3::Z, fov_y: FOV_DEG.to_radians(), height_px: 900.0 })
            .insert_resource(Chase { heading: 0.0, climb: 0.0, init: true, free: false, yaw: 0.0, pitch: 0.2, dist: CHASE_DIST, off: DVec3::ZERO })
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, mouse.in_set(Frame::Input))
            .add_systems(Update, follow.in_set(Frame::Follow).after(crate::sim::follow))
            .add_systems(Update, place.in_set(Frame::Place));
    }
}

fn spawn_camera(mut commands: Commands) {
    commands.spawn((
        Camera3d::default(),
        Projection::Perspective(PerspectiveProjection { fov: FOV_DEG.to_radians(), near: 0.3, far: 2.0e7, ..default() }),
        AtmosphereSettings { aerial_view_lut_max_distance: 1.5e5, ..default() },
        AtmosphereEnvironmentMapLight::default(),
        Exposure { ev100: 13.0 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Off,
        Smaa::default(),
    ));
}

fn mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    mut chase: ResMut<Chase>,
) {
    if keys.just_pressed(KeyCode::KeyC) {
        chase.free = false;
        chase.dist = CHASE_DIST;
    }
    if buttons.pressed(MouseButton::Left) && motion.delta != Vec2::ZERO {
        if !chase.free {
            chase.free = true;
            chase.yaw = 0.0;
            chase.pitch = 0.2;
        }
        chase.yaw -= motion.delta.x as f64 * 0.005;
        chase.pitch = (chase.pitch + motion.delta.y as f64 * 0.005).clamp(-1.2, 1.4);
    }
    if scroll.delta.y != 0.0 {
        chase.dist = (chase.dist * (-(scroll.delta.y as f64) * 0.08).exp()).clamp(8.0, 250.0);
    }
}

fn follow(
    pose: Res<JetPose>,
    sim: Res<Sim>,
    cache: Res<TileCache>,
    time: Res<Time>,
    mut chase: ResMut<Chase>,
    mut view: ResMut<CameraView>,
    windows: Query<&Window, With<PrimaryWindow>>,
) {
    let dt = time.delta_secs_f64();
    let g = geo::from_ecef(pose.pos);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let to_ecef = m.transpose();
    let v = m * sim.v;
    let q_local = DQuat::from_mat3(&m) * pose.q;

    // where the chase camera points: the direction of travel, eased
    let fwd = q_local * DVec3::NEG_Z;
    let mut hdg = (-fwd.x).atan2(-fwd.z); // three.js yaw sense: 0 north, positive toward -X
    let mut climb = 0.0;
    let (h, sp) = ((v.x * v.x + v.z * v.z).sqrt(), v.length());
    if !sim.crashed && sp > 1.0 {
        hdg = if h > 12.0 && h > sp * 0.25 { (-v.x).atan2(-v.z) } else { chase.heading };
        climb = (v.y / sp.max(1.0)).clamp(-1.0, 1.0).asin().clamp(-0.6, 0.6);
    }
    if chase.init {
        chase.heading = hdg;
        chase.climb = climb;
        chase.init = false;
    } else {
        let d = hdg - chase.heading;
        let d = d.sin().atan2(d.cos());
        chase.heading += d * (1.0 - (-dt * 2.2).exp());
        chase.climb += (climb - chase.climb) * (1.0 - (-dt * 1.8).exp());
    }

    let off = if chase.free {
        let (a, p) = (chase.heading + chase.yaw, chase.pitch);
        let tgt = DVec3::new(a.sin() * p.cos(), p.sin(), a.cos() * p.cos()) * chase.dist;
        chase.off = chase.off.lerp(tgt, 1.0 - (-dt * 14.0).exp());
        chase.off
    } else {
        let (a, c) = (chase.heading, chase.climb);
        chase.off = DVec3::new(a.sin() * c.cos(), -c.sin(), a.cos() * c.cos()) * chase.dist + DVec3::new(0.0, 4.2, 0.0);
        chase.off
    };
    let mut cam = pose.pos + to_ecef * off;
    let cg = geo::from_ecef(cam);
    let floor = cache.ground_height(cg.lat, cg.lon).unwrap_or(0.0).max(0.0) + 1.8;
    if cg.h < floor {
        cam = geo::to_ecef(cg.lat, cg.lon, floor);
    }
    view.ecef = cam;
    view.target = pose.pos + to_ecef * DVec3::new(0.0, 1.2, 0.0);
    view.up = to_ecef * DVec3::Y;
    if let Ok(w) = windows.single() {
        view.height_px = w.resolution.physical_height().max(1) as f32;
    }
}

fn place(origin: Res<RenderOrigin>, view: Res<CameraView>, mut cams: Query<&mut Transform, With<Camera3d>>) {
    for mut t in &mut cams {
        t.translation = origin.local(view.ecef);
        t.look_at(origin.local(view.target), origin.local_dir(view.up));
    }
}
