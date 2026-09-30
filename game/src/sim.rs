//! Fixed 60 Hz simulation. Position is 64-bit ECEF; before each step velocity and attitude are re-expressed in
//! the local flat frame under the jet, the flat-earth flight model runs, and the results go back to ECEF. So
//! gravity always points at the Earth's centre and the frame never drifts.

use bevy::math::{DQuat, DVec3, EulerRot};
use bevy::prelude::*;

use crate::flight::{self, State};
use crate::geo;
use crate::input::Controls;
use crate::origin::{Focus, Frame, RenderOrigin};
use crate::tiles::TileCache;

/// Wheels below the jet's origin, metres.
pub const GEAR_H: f64 = 1.6;

/// Start: over the Bay by the San Mateo bridge, heading north-west for the city.
pub const SPAWN_LAT: f64 = 37.585;
pub const SPAWN_LON: f64 = -122.215;
pub const SPAWN_ALT: f64 = 1500.0;
pub const SPAWN_HDG: f64 = 315.0;
pub const SPAWN_SPEED: f64 = 160.0;

#[derive(Resource, Clone)]
pub struct Sim {
    pub pos: DVec3,
    /// ECEF velocity and attitude (body -> ECEF).
    pub v: DVec3,
    pub q: DQuat,
    pub fs: State,
    pub prev_pos: DVec3,
    pub prev_q: DQuat,
    pub crashed: bool,
    pub ground: f64,
}

impl Sim {
    pub fn spawn() -> Self {
        let pos = geo::to_ecef(SPAWN_LAT, SPAWN_LON, SPAWN_ALT);
        let r = DQuat::from_mat3(&geo::ecef_to_local(SPAWN_LAT, SPAWN_LON));
        let mut fs = State::default();
        fs.alt = SPAWN_ALT;
        fs.throttle = 0.62;
        fs.speed = SPAWN_SPEED;
        flight::set_attitude(&mut fs, -SPAWN_HDG.to_radians(), 0.03, 0.0);
        fs.v = fs.q * DVec3::NEG_Z * SPAWN_SPEED;
        let q = r.inverse() * fs.q;
        let v = r.inverse() * fs.v;
        Self { pos, v, q, fs, prev_pos: pos, prev_q: q, crashed: false, ground: 0.0 }
    }

    /// Where to draw the jet this frame: between the last two steps.
    pub fn pose(&self, a: f64) -> (DVec3, DQuat) {
        (self.prev_pos.lerp(self.pos, a), self.prev_q.slerp(self.q, a))
    }

    pub fn heading_deg(&self) -> f64 {
        let g = geo::from_ecef(self.pos);
        let r = DQuat::from_mat3(&geo::ecef_to_local(g.lat, g.lon));
        let f = r * (self.q * DVec3::NEG_Z);
        (f.x.atan2(-f.z).to_degrees() + 360.0) % 360.0
    }
}

/// The jet's interpolated render pose for this frame.
#[derive(Resource, Clone, Copy)]
pub struct JetPose {
    pub pos: DVec3,
    pub q: DQuat,
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let sim = Sim::spawn();
        app.insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(RenderOrigin::at(sim.pos))
            .insert_resource(Focus(sim.pos))
            .insert_resource(JetPose { pos: sim.pos, q: sim.q })
            .insert_resource(sim)
            .add_systems(FixedUpdate, step)
            .add_systems(Update, toggles.in_set(Frame::Input))
            .add_systems(Update, follow.in_set(Frame::Follow));
    }
}

fn step(mut sim: ResMut<Sim>, controls: Res<Controls>, cache: Res<TileCache>, time: Res<Time>) {
    let dt = time.delta_secs_f64();
    sim.prev_pos = sim.pos;
    sim.prev_q = sim.q;
    if sim.crashed {
        return;
    }
    let g = geo::from_ecef(sim.pos);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let r = DQuat::from_mat3(&m);
    let Sim { v, q, fs, .. } = &mut *sim;
    fs.v = m * *v;
    fs.q = r * *q;
    fs.alt = g.h;
    fs.on_ground = false;
    flight::step_systems(fs, &controls.input, dt);
    flight::step_air(fs, dt);
    *v = m.transpose() * fs.v;
    *q = (r.inverse() * fs.q).normalize();
    let step = *v * dt;
    sim.pos += step;

    let g = geo::from_ecef(sim.pos);
    sim.ground = cache.ground_height(g.lat, g.lon).unwrap_or(0.0).max(0.0);
    if g.h - GEAR_H < sim.ground {
        sim.crashed = true;
        sim.fs.speed = 0.0;
        sim.v = DVec3::ZERO;
        let (_, pitch, _) = sim.fs.q.to_euler(EulerRot::YXZ);
        info!("crashed ({:.0} m, pitch {:.0}°) — press R", g.h, pitch.to_degrees());
    }
}

fn toggles(keys: Res<ButtonInput<KeyCode>>, mut sim: ResMut<Sim>) {
    if keys.just_pressed(KeyCode::KeyR) {
        *sim = Sim::spawn();
    }
    if keys.just_pressed(KeyCode::KeyG) && !sim.crashed {
        sim.fs.gear = !sim.fs.gear;
    }
}

pub fn follow(sim: Res<Sim>, time: Res<Time<Fixed>>, mut pose: ResMut<JetPose>, mut focus: ResMut<Focus>) {
    let (pos, q) = sim.pose(time.overstep_fraction() as f64);
    *pose = JetPose { pos, q };
    focus.0 = pos;
}
