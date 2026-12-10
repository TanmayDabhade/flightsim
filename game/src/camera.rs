//! Chase camera, ported from game.js: a fixed following distance behind the eased flight path. It leans a little
//! into the bank, sinks below the jet as it pulls g, widens its view with speed and shakes with the runway, a
//! touchdown and buffet. Drag with the left mouse button to orbit freely, scroll to zoom, C to snap back behind
//! the jet.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::{Exposure, RenderTarget};
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::AtmosphereEnvironmentMapLight;
use bevy::math::{DQuat, DVec3};
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::window::PrimaryWindow;

use crate::aircraft::KT;
use crate::craft::{Player, Pose};
use crate::geo;
use crate::origin::{Focus, Frame, RenderOrigin};
use crate::sim::Sim;
use crate::tiles::TileCache;
use crate::ui::PointerOverUi;

const FOV_DEG: f32 = 60.0;
/// The view widens by up to this much with speed, from `FOV_FROM_KT` to `FOV_FULL_KT`.
const FOV_WIDEN_DEG: f32 = 12.0;
const FOV_FROM_KT: f64 = 200.0;
const FOV_FULL_KT: f64 = 650.0;
const CHASE_DIST: f64 = 22.0;
/// The camera drops this far (m) below its place per g pulled beyond 1, up to `SINK_MAX`.
const SINK_PER_G: f64 = 0.45;
const SINK_MAX: f64 = 2.6;
/// The camera rolls this fraction of the bank, up to `LEAN_MAX` radians.
const LEAN: f64 = 0.22;
const LEAN_MAX: f64 = 0.35;
/// The 3-D view renders into an offscreen image at this fraction of the window's physical pixels (a Retina
/// window is 4x the pixels of its logical size), then is stretched to the window. The fraction adapts to the
/// frame rate between the two limits, like the JS version's pixel-ratio governor.
const SCALE_MIN: f32 = 0.4;
const SCALE_MAX: f32 = 0.75;
const SCALE_START: f32 = 0.55;

/// The offscreen 3-D view and its adaptive resolution.
#[derive(Resource)]
pub struct RenderScale {
    pub scale: f32,
    pub size: UVec2,
    image: Handle<Image>,
    avg_dt: f32,
    calm: f32,
    cool: f32,
}

/// What the terrain streamer needs to know about the view.
#[derive(Resource, Clone, Copy)]
pub struct CameraView {
    pub ecef: DVec3,
    pub target: DVec3,
    pub up: DVec3,
    pub fov_y: f32,
    pub height_px: f32,
}

/// Another aircraft to watch instead of our own (multiplayer spectating); `None` follows ours.
#[derive(Resource, Default)]
pub struct Spectate(pub Option<Entity>);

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
    /// Last frame's jet position, to notice restarts (a jump) and snap behind instead of swinging across.
    last: DVec3,
    /// When the left button last went down, for double-click.
    clicked: f64,
    /// Eased: the view's width (degrees), the drop under g (m), the lean (rad), and a touchdown's jolt (0..1).
    fov: f32,
    sink: f64,
    lean: f64,
    jolt: f64,
    /// Airborne last frame, and the sink rate then (m/s), to feel a touchdown.
    was_air: bool,
    last_vs: f64,
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        let pos = app.world().resource::<Focus>().0;
        app.insert_resource(CameraView { ecef: pos, target: pos, up: DVec3::Z, fov_y: FOV_DEG.to_radians(), height_px: 900.0 })
            .init_resource::<Spectate>()
            .insert_resource(Chase {
                heading: 0.0,
                climb: 0.0,
                init: true,
                free: false,
                yaw: 0.0,
                pitch: 0.2,
                dist: CHASE_DIST,
                off: DVec3::ZERO,
                last: pos,
                clicked: -1.0,
                fov: FOV_DEG,
                sink: 0.0,
                lean: 0.0,
                jolt: 0.0,
                was_air: false,
                last_vs: 0.0,
            })
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, mouse.in_set(Frame::Input))
            .add_systems(Update, follow.in_set(Frame::Follow).after(crate::sim::follow))
            .add_systems(Update, place.in_set(Frame::Place))
            .add_systems(Update, adapt_resolution.in_set(Frame::Input));
    }
}

fn spawn_camera(mut commands: Commands, mut images: ResMut<Assets<Image>>) {
    let mut target = Image::new_target_texture(16, 16, TextureFormat::Rgba8Unorm, Some(TextureFormat::Rgba8UnormSrgb));
    target.sampler = ImageSampler::Descriptor(ImageSamplerDescriptor {
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        ..default()
    });
    let image = images.add(target);
    commands.insert_resource(RenderScale { scale: SCALE_START, size: UVec2::splat(16), image: image.clone(), avg_dt: 1.0 / 60.0, calm: 0.0, cool: 1.0 });

    // the window shows the scaled 3-D view on a full-screen UI image, with the HUD text on top
    commands.spawn(Camera2d);
    commands.spawn((
        ImageNode::new(image.clone()),
        Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() },
        GlobalZIndex(-1),
    ));

    commands.spawn((
        Camera3d::default(),
        // stays active even before the world loads: the atmosphere's environment-map pass needs a view to
        // bind (bevy_pbr panics without one); the menu's opaque backdrop hides it meanwhile (boot.rs)
        Camera { order: -1, ..default() },
        RenderTarget::Image(image.into()),
        Projection::Perspective(PerspectiveProjection { fov: FOV_DEG.to_radians(), near: 0.3, far: 2.0e7, ..default() }),
        AtmosphereSettings { aerial_view_lut_max_distance: 1.5e5, ..default() },
        // ambient light and reflections from the sky: a small cubemap is plenty and far cheaper than 512²
        AtmosphereEnvironmentMapLight { size: UVec2::splat(64), ..default() },
        Exposure { ev100: 13.0 },
        Tonemapping::AcesFitted,
        Bloom::NATURAL,
        Msaa::Off,
        Smaa::default(),
    ));
}

#[allow(clippy::too_many_arguments)]
fn mouse(
    buttons: Res<ButtonInput<MouseButton>>,
    keys: Res<ButtonInput<KeyCode>>,
    motion: Res<AccumulatedMouseMotion>,
    scroll: Res<AccumulatedMouseScroll>,
    over_ui: Res<PointerOverUi>,
    time: Res<Time<Real>>,
    mut dragging: Local<bool>,
    mut chase: ResMut<Chase>,
) {
    if keys.just_pressed(KeyCode::KeyC) {
        chase.free = false;
        chase.dist = CHASE_DIST;
    }
    // drags only count when they start over the 3-D view, not over a panel or button
    if buttons.just_pressed(MouseButton::Left) {
        *dragging = !over_ui.0;
        let now = time.elapsed_secs_f64();
        if *dragging && now - chase.clicked < 0.35 {
            chase.free = false; // double-click: lock behind the jet again
        }
        chase.clicked = now;
    }
    if !buttons.pressed(MouseButton::Left) {
        *dragging = false;
    }
    if *dragging && motion.delta != Vec2::ZERO {
        if !chase.free {
            chase.free = true;
            chase.yaw = 0.0;
            chase.pitch = 0.2;
        }
        chase.yaw -= motion.delta.x as f64 * 0.005;
        chase.pitch = (chase.pitch + motion.delta.y as f64 * 0.005).clamp(-1.2, 1.4);
    }
    if scroll.delta.y != 0.0 && !over_ui.0 {
        chase.dist = (chase.dist * (-(scroll.delta.y as f64) * 0.08).exp()).clamp(8.0, 250.0);
    }
}

#[allow(clippy::too_many_arguments)]
fn follow(
    player: Option<Single<&Pose, With<Player>>>,
    poses: Query<&Pose>,
    spectate: Res<Spectate>,
    sim: Res<Sim>,
    cache: Res<TileCache>,
    time: Res<Time>,
    mut chase: ResMut<Chase>,
    mut view: ResMut<CameraView>,
    mut focus: ResMut<crate::origin::Focus>,
) {
    let watched = spectate.0.and_then(|e| poses.get(e).ok());
    let Some(pose) = watched.or(player.as_deref().copied()) else { return };
    let pose = *pose;
    let dt = time.delta_secs_f64();
    // someone else's aircraft: its velocity from how far it moved, and the terrain and origin follow it
    let v_ecef = if watched.is_some() {
        focus.0 = pose.pos;
        if dt > 0.0 { (pose.pos - chase.last) / dt } else { DVec3::ZERO }
    } else {
        sim.v
    };
    let crashed = watched.is_none() && sim.crashed;
    if pose.pos.distance(chase.last) > 300.0 {
        chase.init = true;
        chase.free = false;
    }
    chase.last = pose.pos;
    let g = geo::from_ecef(pose.pos);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let to_ecef = m.transpose();
    let v = m * v_ecef;
    let q_local = DQuat::from_mat3(&m) * pose.q;

    // where the chase camera points: the direction of travel, eased
    let fwd = q_local * DVec3::NEG_Z;
    let mut hdg = (-fwd.x).atan2(-fwd.z); // three.js yaw sense: 0 north, positive toward -X
    let mut climb = 0.0;
    let (h, sp) = ((v.x * v.x + v.z * v.z).sqrt(), v.length());
    if !crashed && sp > 1.0 {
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

    // what the flying feels like from out here: our own aircraft's, not someone we watch
    let ours = watched.is_none() && !crashed;
    let fs = &sim.fs;
    let ease = |k: f64| 1.0 - (-dt * k).exp();
    let kt = if ours { fs.speed * KT } else { sp * KT };
    chase.fov += (FOV_DEG + FOV_WIDEN_DEG * fov_widen(kt) - chase.fov) * ease(1.5) as f32;
    let (sink, lean) = if ours && !fs.on_ground { (((fs.gload - 1.0) * SINK_PER_G).clamp(-0.8, SINK_MAX), (fs.roll * LEAN).clamp(-LEAN_MAX, LEAN_MAX)) } else { (0.0, 0.0) };
    chase.sink += (sink - chase.sink) * ease(3.0);
    chase.lean += (lean - chase.lean) * ease(2.5);
    if ours && chase.was_air && fs.on_ground {
        chase.jolt = (-chase.last_vs / 3.0).clamp(0.25, 1.0);
    }
    chase.was_air = ours && !fs.on_ground;
    chase.last_vs = fs.vs;
    chase.jolt *= 1.0 - ease(5.0);

    let off = if chase.free {
        let (a, p) = (chase.heading + chase.yaw, chase.pitch);
        let tgt = DVec3::new(a.sin() * p.cos(), p.sin(), a.cos() * p.cos()) * chase.dist;
        chase.off = chase.off.lerp(tgt, ease(14.0));
        chase.off
    } else {
        let (a, c) = (chase.heading, chase.climb);
        chase.off = DVec3::new(a.sin() * c.cos(), -c.sin(), a.cos() * c.cos()) * chase.dist + DVec3::new(0.0, 4.2 - chase.sink, 0.0);
        chase.off
    };
    let shake = if ours { shake_amp(fs.on_ground, kt, fs.alpha.to_degrees(), fs.throttle, chase.jolt) * shake_dir(time.elapsed_secs_f64()) } else { DVec3::ZERO };
    let mut cam = pose.pos + to_ecef * (off + shake * 0.3);
    let cg = geo::from_ecef(cam);
    let floor = cache.ground_height(cg.lat, cg.lon).unwrap_or(0.0).max(0.0) + 1.8;
    if cg.h < floor {
        cam = geo::to_ecef(cg.lat, cg.lon, floor);
    }
    view.ecef = cam;
    view.target = pose.pos + to_ecef * (DVec3::new(0.0, 1.2, 0.0) + shake);
    // lean into the bank: tip the up vector toward the side the jet rolls to (free orbit stays level)
    let up = to_ecef * DVec3::Y;
    let fwd = (view.target - cam).normalize_or(to_ecef * DVec3::NEG_Z);
    let lean = if chase.free { 0.0 } else { chase.lean };
    view.up = (up * lean.cos() + fwd.cross(up).normalize_or(DVec3::ZERO) * lean.sin()).normalize_or(up);
    view.fov_y = chase.fov.to_radians();
}

/// How much wider the view is with speed, 0..1, easing in and out.
fn fov_widen(kt: f64) -> f32 {
    let x = ((kt - FOV_FROM_KT) / (FOV_FULL_KT - FOV_FROM_KT)).clamp(0.0, 1.0);
    (x * x * (3.0 - 2.0 * x)) as f32
}

/// How hard the view shakes, m: the runway rumbling under the wheels, a touchdown's jolt, buffet at high speed
/// and at high angle of attack, and the afterburner's rumble.
fn shake_amp(on_ground: bool, kt: f64, alpha_deg: f64, throttle: f64, jolt: f64) -> f64 {
    // the runway is a faint rumble, felt more than seen; the afterburner's only in the air
    let roll = if on_ground { 0.003 * (kt / 20.0).clamp(0.0, 1.0) + 0.009 * (kt / 150.0).clamp(0.0, 1.0) } else { 0.0 };
    let high_q = 0.05 * ((kt - 480.0) / 250.0).clamp(0.0, 1.0);
    let buffet = if on_ground { 0.0 } else { 0.08 * ((alpha_deg - 15.0) / 10.0).clamp(0.0, 1.0) };
    let burner = if on_ground { 0.0 } else { 0.004 * ((throttle - 0.9) / 0.1).clamp(0.0, 1.0) };
    roll + high_q + buffet + burner + 0.35 * jolt
}

/// A wandering unit-ish direction: a few incommensurate sines per axis, so it never visibly repeats. Slow enough
/// (8-18 Hz) to read as bumps, not as frame-to-frame jitter.
fn shake_dir(t: f64) -> DVec3 {
    let n = |a: f64, b: f64, p: f64| ((t * a + p).sin() + 0.5 * (t * b + 2.0 * p).sin()) / 1.5;
    DVec3::new(n(9.0, 15.3, 0.3), n(11.7, 17.9, 1.1), n(8.3, 13.1, 2.3))
}

/// Size the offscreen view to the window times the current scale; nudge the scale down when frames are slow
/// and back up after a few calm seconds.
fn adapt_resolution(
    time: Res<Time>,
    windows: Query<&Window, With<PrimaryWindow>>,
    mut rs: ResMut<RenderScale>,
    mut images: ResMut<Assets<Image>>,
    mut view: ResMut<CameraView>,
) {
    let dt = time.delta_secs().min(0.25);
    rs.avg_dt += (dt - rs.avg_dt) * 0.05;
    rs.cool -= dt;
    if rs.cool <= 0.0 {
        if rs.avg_dt > 1.0 / 45.0 && rs.scale > SCALE_MIN {
            rs.scale = (rs.scale - 0.05).max(SCALE_MIN);
            rs.calm = 0.0;
            rs.cool = 2.0;
        } else if rs.avg_dt < 1.0 / 57.0 {
            rs.calm += dt;
            if rs.calm > 6.0 && rs.scale < SCALE_MAX {
                rs.scale = (rs.scale + 0.05).min(SCALE_MAX);
                rs.calm = 0.0;
                rs.cool = 2.0;
            }
        } else {
            rs.calm = 0.0;
        }
    }
    let Ok(w) = windows.single() else { return };
    let phys = UVec2::new(w.resolution.physical_width(), w.resolution.physical_height()).max(UVec2::ONE);
    let want = (phys.as_vec2() * rs.scale).round().as_uvec2().max(UVec2::splat(16));
    if want != rs.size {
        rs.size = want;
        if let Some(mut img) = images.get_mut(&rs.image) {
            img.resize(Extent3d { width: want.x, height: want.y, depth_or_array_layers: 1 });
        }
    }
    view.height_px = rs.size.y as f32;
}

fn place(origin: Res<RenderOrigin>, view: Res<CameraView>, mut cams: Query<(&mut Transform, &mut Projection), With<Camera3d>>) {
    for (mut t, mut proj) in &mut cams {
        t.translation = origin.local(view.ecef);
        t.look_at(origin.local(view.target), origin.local_dir(view.up));
        if let Projection::Perspective(p) = &mut *proj
            && (p.fov - view.fov_y).abs() > 1e-4
        {
            p.fov = view.fov_y;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_view_widens_with_speed() {
        assert_eq!(fov_widen(150.0), 0.0);
        assert_eq!(fov_widen(FOV_FULL_KT + 50.0), 1.0);
        assert!(fov_widen(300.0) > 0.0 && fov_widen(300.0) < fov_widen(500.0));
    }

    #[test]
    fn shake_comes_from_the_runway_buffet_and_touchdowns() {
        assert_eq!(shake_amp(false, 300.0, 5.0, 0.8, 0.0), 0.0, "smooth cruise");
        assert_eq!(shake_amp(true, 0.0, 0.0, 0.0, 0.0), 0.0, "parked");
        assert!(shake_amp(true, 150.0, 0.0, 0.8, 0.0) > shake_amp(true, 30.0, 0.0, 0.8, 0.0), "the runway rumbles harder faster");
        assert!(shake_amp(true, 160.0, 0.0, 1.0, 0.0) < 0.015, "but only faintly, even on a burner take-off");
        assert!(shake_amp(false, 300.0, 22.0, 0.8, 0.0) > 0.04, "high-alpha buffet");
        assert!(shake_amp(true, 130.0, 0.0, 0.0, 1.0) > 0.3, "a firm touchdown");
        assert!(shake_dir(1.234).length() < 2.0);
    }
}
