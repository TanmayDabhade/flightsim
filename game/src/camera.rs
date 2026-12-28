//! Chase camera, ported from game.js: a fixed following distance behind the eased flight path with a level
//! horizon. Drag with the left mouse button to orbit freely, scroll to zoom, C to snap back behind the jet.

use bevy::anti_alias::smaa::Smaa;
use bevy::camera::{Exposure, RenderTarget, ShadowLodOrigin};
use bevy::image::{ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::core_pipeline::tonemapping::Tonemapping;
use bevy::input::mouse::{AccumulatedMouseMotion, AccumulatedMouseScroll};
use bevy::light::{AtmosphereEnvironmentMapLight, EnvironmentMapLight, GeneratedEnvironmentMapLight};
use bevy::math::{DQuat, DVec3};
use bevy::pbr::AtmosphereSettings;
use bevy::post_process::bloom::Bloom;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureFormat};
use bevy::window::PrimaryWindow;

use crate::craft::{Player, Pose};
use crate::geo;
use crate::origin::{Focus, Frame, RenderOrigin};
use crate::sim::Sim;
use crate::theater::Ground;
use crate::ui::PointerOverUi;

const FOV_DEG: f32 = 60.0;
const CHASE_DIST: f64 = 22.0;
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
    /// Ground rumble phase: advances with distance rolled, so speeding up raises its rate without a jump.
    rumble: f64,
}

pub struct CameraPlugin;

impl Plugin for CameraPlugin {
    fn build(&self, app: &mut App) {
        let pos = app.world().resource::<Focus>().0;
        app.insert_resource(CameraView { ecef: pos, target: pos, up: DVec3::Z, fov_y: FOV_DEG.to_radians(), height_px: 900.0 })
            .init_resource::<Spectate>()
            .insert_resource(Chase { heading: 0.0, climb: 0.0, init: true, free: false, yaw: 0.0, pitch: 0.2, dist: CHASE_DIST, off: DVec3::ZERO, last: pos, clicked: -1.0, rumble: 0.0 })
            .add_systems(Startup, spawn_camera)
            .add_systems(Update, mouse.in_set(Frame::Input))
            .add_systems(Update, follow.in_set(Frame::Follow).after(crate::sim::follow))
            .add_systems(Update, (place, rest_sky_light).in_set(Frame::Place))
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
        // Shadow maps measure draw distances (VisibilityRange) from this camera. Left to choose, Bevy takes the one that
        // renders to the window: the interface's, which sits at the render origin, so the jet lost its shadow wherever
        // it was more than its near model's 400 m from there.
        ShadowLodOrigin,
        Projection::Perspective(PerspectiveProjection { fov: FOV_DEG.to_radians(), near: 0.3, far: 2.0e7, ..default() }),
        AtmosphereSettings { aerial_view_lut_max_distance: 1.5e5, ..default() },
        // ambient light and reflections from the sky: 128² keeps the jet's glossy panels and canopy reflecting a
        // recognisable sky and horizon (64² smeared them flat) and is still far cheaper than 512²
        AtmosphereEnvironmentMapLight { size: UVec2::splat(128), ..default() },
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
    ground: Res<Ground>,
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
    let floor = ground.height(cg.lat, cg.lon) + 1.8;
    if cg.h < floor {
        cam = geo::to_ecef(cg.lat, cg.lon, floor);
    }
    view.ecef = cam;
    chase.rumble += dt * (4.0 + sim.fs.speed * 0.35);
    view.target = pose.pos + to_ecef * (DVec3::new(0.0, 1.2, 0.0) + rumble(&sim, watched.is_some(), chase.rumble));
    view.up = to_ecef * DVec3::Y;
}

/// A small shake of the look-at point while rolling: pavement seams and roughness come through the gear, more
/// on grass, growing with speed. Sums of incommensurate sines, so it never visibly repeats.
fn rumble(sim: &Sim, spectating: bool, d: f64) -> DVec3 {
    if spectating || sim.crashed || !sim.fs.on_ground {
        return DVec3::ZERO;
    }
    let v = sim.fs.speed;
    let amp = (v / 60.0).min(1.0) * if sim.surf.paved() { 0.035 } else { 0.11 };
    if amp < 1e-4 {
        return DVec3::ZERO;
    }
    let y = (d * 1.0).sin() * 0.5 + (d * 2.71 + 1.3).sin() * 0.3 + (d * 6.13 + 0.4).sin() * 0.2;
    let x = (d * 0.83 + 2.1).sin() * 0.6 + (d * 3.37).sin() * 0.4;
    DVec3::new(x * amp * 0.4, y * amp, 0.0)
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

/// Seconds between refreshes of the sky's light, and how many frames each one runs for: the first may still
/// filter the sky as it was a frame ago.
const SKY_LIGHT_EVERY: f32 = 1.0;
const SKY_LIGHT_FRAMES: u32 = 2;

/// When the sky's light is worth working out again.
#[derive(Default)]
struct SkyLight {
    age: f32,
    frames: u32,
    source: Option<GeneratedEnvironmentMapLight>,
}

impl SkyLight {
    /// Whether to work it out this frame. `moved`: the render origin jumped, so the sky may be a different one.
    fn due(&mut self, dt: f32, moved: bool) -> bool {
        self.age += dt;
        if moved || self.age >= SKY_LIGHT_EVERY {
            (self.age, self.frames) = (0.0, SKY_LIGHT_FRAMES);
        }
        let on = self.frames > 0;
        self.frames = self.frames.saturating_sub(1);
        on
    }
}

/// The engine filters the sky into ambient light and reflections every frame, about 3 ms of a Radeon Pro 5500M
/// whatever the resolution. The sun doesn't move, so once a second is plenty: it works on cameras that have the
/// `GeneratedEnvironmentMapLight`, and the light it made last stays in use while that is off.
fn rest_sky_light(
    mut commands: Commands,
    time: Res<Time<Real>>,
    origin: Res<RenderOrigin>,
    mut light: Local<SkyLight>,
    cams: Query<(Entity, Option<&GeneratedEnvironmentMapLight>), With<EnvironmentMapLight>>,
) {
    let Ok((cam, live)) = cams.single() else { return };
    if let Some(g) = live
        && light.source.is_none()
    {
        light.source = Some(g.clone());
    }
    match (light.due(time.delta_secs(), origin.is_changed()), live) {
        (true, None) => {
            if let Some(g) = light.source.clone() {
                commands.entity(cam).insert(g);
            }
        }
        (false, Some(_)) => {
            commands.entity(cam).remove::<GeneratedEnvironmentMapLight>();
        }
        _ => {}
    }
}

fn place(origin: Res<RenderOrigin>, view: Res<CameraView>, mut cams: Query<&mut Transform, With<Camera3d>>) {
    for mut t in &mut cams {
        t.translation = origin.local(view.ecef);
        t.look_at(origin.local(view.target), origin.local_dir(view.up));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_light_rests_between_refreshes() {
        let mut l = SkyLight::default();
        let on: Vec<bool> = (0..20).map(|_| l.due(0.125, false)).collect();
        // eight frames to a second, two of them working
        let want: Vec<bool> = (1..=20).map(|i| i >= 8 && i % 8 < 2).collect();
        assert_eq!(on, want);
        assert!(l.due(0.125, true), "a jump refreshes at once");
    }
}
