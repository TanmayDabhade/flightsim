//! Fixed 60 Hz simulation. Position is 64-bit ECEF; before each step velocity and attitude are re-expressed in
//! the local flat frame under the jet, the flat-earth flight model runs, and the results go back to ECEF. So
//! gravity always points at the Earth's centre and the frame never drifts.
//!
//! Touching the ground is a landing if the gear is down, the wheels meet pavement, and the sink rate, bank and
//! pitch are sane; anything else is a crash. On the ground the JS ground-roll model takes over until lift-off.

use bevy::math::{DQuat, DVec3, EulerRot};
use bevy::prelude::*;

use crate::airports::{AirportSet, Airports, Pave, PAVE_H};
use crate::flight::{self, State, G};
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

/// T puts the jet on a stabilised final: this far before the aiming point, on this glide slope, at this speed.
const FINAL_DIST: f64 = 8000.0;
const GLIDE_DEG: f64 = 3.0;
const APPROACH_SPEED: f64 = 72.0;
const AIM_POINT: f64 = 300.0;

/// What the wheels are over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    Terrain,
    Water,
    Pavement(Pave),
}

#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub h: f64,
    pub under: Under,
    pub airport: Option<usize>,
}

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
    pub under: Under,
    /// Rolling out after a touchdown, until slowed to taxi speed.
    pub rollout: bool,
    /// A line for the HUD (landing report, crash reason), and how long until it clears (crash lines stay).
    pub message: String,
    msg_t: f64,
}

impl Sim {
    pub fn spawn() -> Self {
        Self::new(SPAWN_LAT, SPAWN_LON, SPAWN_ALT, SPAWN_HDG, SPAWN_SPEED, 0.03, 0.03, 0.62)
    }

    /// Airborne at a geodetic position, flying `hdg` (degrees true) at `speed` m/s with the nose at `pitch`
    /// and the flight path at `climb` (radians).
    #[allow(clippy::too_many_arguments)]
    fn new(lat: f64, lon: f64, alt: f64, hdg: f64, speed: f64, pitch: f64, climb: f64, throttle: f64) -> Self {
        let pos = geo::to_ecef(lat, lon, alt);
        let r = DQuat::from_mat3(&geo::ecef_to_local(lat, lon));
        let mut fs = State::default();
        fs.alt = alt;
        fs.throttle = throttle;
        fs.speed = speed;
        let yaw = -hdg.to_radians();
        flight::set_attitude(&mut fs, yaw, pitch, 0.0);
        let fwd = DVec3::new(-yaw.sin(), 0.0, -yaw.cos());
        fs.v = (fwd * climb.cos() + DVec3::Y * climb.sin()) * speed;
        fs.vs = fs.v.y;
        let q = r.inverse() * fs.q;
        let v = r.inverse() * fs.v;
        Self {
            pos,
            v,
            q,
            fs,
            prev_pos: pos,
            prev_q: q,
            crashed: false,
            ground: 0.0,
            under: Under::Terrain,
            rollout: false,
            message: String::new(),
            msg_t: 0.0,
        }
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

    fn say(&mut self, msg: String, secs: f64) {
        self.message = msg;
        self.msg_t = secs;
    }

    fn crash(&mut self, why: &str) {
        self.crashed = true;
        self.rollout = false;
        self.fs.speed = 0.0;
        self.v = DVec3::ZERO;
        self.say(format!("CRASHED: {why} R restarts, T sets up an approach, Y lines up on a runway."), 0.0);
        info!("crashed: {why}");
    }
}

/// The ground under a point: airport pavement wins, then the terrain tiles (levelled around airports).
pub fn surface(cache: &TileCache, airports: &AirportSet, lat: f64, lon: f64) -> Surface {
    if let Some((i, p)) = airports.pavement(lat, lon) {
        return Surface { h: airports.list[i].elev + PAVE_H, under: Under::Pavement(p), airport: Some(i) };
    }
    let h = cache.ground_height(lat, lon).unwrap_or(0.0).max(0.0);
    let water = cache.water(lat, lon).unwrap_or(0.0) > 0.5;
    Surface { h, under: if water { Under::Water } else { Under::Terrain }, airport: None }
}

/// Why a touchdown is a crash, if it is one.
fn touchdown_fault(fs: &State, under: Under) -> Option<&'static str> {
    let gear_ok = fs.gear_pos >= 0.97;
    match under {
        Under::Water => Some("You went into the water."),
        Under::Terrain if !gear_ok || fs.vs < -10.0 => Some("You flew into the terrain."),
        _ if !gear_ok => Some(if fs.gear { "The gear was still coming down. Lower it earlier with G." } else { "Belly landing. Lower the gear with G before touchdown." }),
        Under::Terrain => Some("You touched down off the pavement."),
        _ if fs.vs < -4.6 => Some("Too hard: more than 900 ft/min at touchdown."),
        _ if fs.roll.abs() > 12f64.to_radians() => Some("A wing tip struck the runway. Level the wings before touchdown."),
        _ if fs.pitch < -4f64.to_radians() => Some("You landed nose-first. Raise the nose slightly just before touchdown."),
        _ => None,
    }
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

/// The jet's interpolated render pose for this frame.
#[derive(Resource, Clone, Copy)]
pub struct JetPose {
    pub pos: DVec3,
    pub q: DQuat,
}

fn step(mut sim: ResMut<Sim>, controls: Res<Controls>, cache: Res<TileCache>, airports: Res<Airports>, time: Res<Time>) {
    let dt = time.delta_secs_f64();
    let s: &mut Sim = &mut sim;
    let airports: &AirportSet = &airports.0;
    s.prev_pos = s.pos;
    s.prev_q = s.q;
    if s.msg_t > 0.0 {
        s.msg_t -= dt;
        if s.msg_t <= 0.0 && !s.crashed {
            s.message.clear();
        }
    }
    if s.crashed {
        return;
    }
    let g = geo::from_ecef(s.pos);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let r = DQuat::from_mat3(&m);
    s.fs.v = m * s.v;
    s.fs.q = r * s.q;
    s.fs.alt = g.h;
    flight::step_systems(&mut s.fs, &controls.input, dt);

    if s.fs.on_ground {
        let paved = matches!(s.under, Under::Pavement(_));
        let lift = flight::step_ground(&mut s.fs, dt, paved, controls.brake);
        s.v = m.transpose() * s.fs.v;
        s.q = (r.inverse() * s.fs.q).normalize();
        s.pos += s.v * dt;
        let g = geo::from_ecef(s.pos);
        let here = surface(&cache, airports, g.lat, g.lon);
        s.pos = geo::to_ecef(g.lat, g.lon, here.h + GEAR_H);
        s.ground = here.h;
        s.under = here.under;
        if lift > G * 1.02 && s.fs.elev > 0.0 {
            flight::to_air(&mut s.fs);
            s.v = m.transpose() * s.fs.v;
            s.rollout = false;
            return;
        }
        match here.under {
            Under::Water => s.crash("You rolled into the water."),
            Under::Terrain if s.fs.speed > 15.0 => s.crash("You ran off the pavement at speed."),
            Under::Pavement(_) if s.rollout && s.fs.speed < 16.0 => {
                s.rollout = false;
                let name = here.airport.map(|i| airports.list[i].name.as_str()).unwrap_or("the field");
                s.say(format!("Landed at {name}. Steer with Z/X, brake with Space; Y lines up for another go."), 10.0);
            }
            _ => {}
        }
        return;
    }

    flight::step_air(&mut s.fs, dt);
    s.v = m.transpose() * s.fs.v;
    s.q = (r.inverse() * s.fs.q).normalize();
    s.pos += s.v * dt;

    let g = geo::from_ecef(s.pos);
    let here = surface(&cache, airports, g.lat, g.lon);
    s.ground = here.h;
    s.under = here.under;
    if g.h - GEAR_H >= here.h {
        return;
    }
    if let Some(why) = touchdown_fault(&s.fs, here.under) {
        let (_, pitch, _) = s.fs.q.to_euler(EulerRot::YXZ);
        info!("impact at {:.0} m, {:.0} fpm, pitch {:.0}°", g.h, s.fs.vs * 196.85, pitch.to_degrees());
        s.crash(why);
        return;
    }
    let fpm = -s.fs.vs * 196.85;
    flight::to_ground(&mut s.fs);
    s.pos = geo::to_ecef(g.lat, g.lon, here.h + GEAR_H);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let r = DQuat::from_mat3(&m);
    s.q = (r.inverse() * s.fs.q).normalize();
    s.v = m.transpose() * (DVec3::new(-s.fs.yaw.sin(), 0.0, -s.fs.yaw.cos()) * s.fs.speed);
    s.rollout = true;
    let feel = if fpm < 250.0 { "Butter" } else if fpm < 500.0 { "Smooth" } else if fpm < 750.0 { "Firm" } else { "Hard but safe" };
    let at = here.airport.map(|i| format!(" at {}", airports.list[i].ident)).unwrap_or_default();
    s.say(format!("{feel} touchdown{at}: {fpm:.0} ft/min. Throttle back and brake with Space."), 12.0);
}

/// Put the jet at the nearest airport: on final for the runway end best lined up with the current heading, or
/// lined up on its threshold ready to go.
fn at_runway(airports: &AirportSet, from: &Sim, approach: bool) -> Option<Sim> {
    let g = geo::from_ecef(from.pos);
    let (ai, _) = airports.nearest(g.lat, g.lon)?;
    let ap = &airports.list[ai];
    let (ri, e) = ap.nearest_end(ap.local(g.lat, g.lon), from.heading_deg())?;
    let rw = &ap.runways[ri];
    let dir = rw.dir(e);
    let thr = rw.ends[e].pos + dir * rw.ends[e].disp;
    let hdg = (dir.x.atan2(dir.y).to_degrees() + 360.0) % 360.0;
    let ident = &rw.ends[e].ident;
    let mut s = if approach {
        let (lat, lon) = ap.geo_of(thr + dir * (AIM_POINT - FINAL_DIST));
        let alt = ap.elev + PAVE_H + GEAR_H + FINAL_DIST * GLIDE_DEG.to_radians().tan();
        let mut s = Sim::new(lat, lon, alt, hdg, APPROACH_SPEED, -0.03, -GLIDE_DEG.to_radians(), 0.42);
        s.fs.flap_sel = 2;
        s.fs.tef = 45.0;
        s.fs.lef = 12.0;
        s.say(format!("On a 4 nm final for runway {ident}, {}. Gear down, full flap. Aim for the wide white blocks.", ap.name), 12.0);
        s
    } else {
        let (lat, lon) = ap.geo_of(thr + dir * 20.0);
        let mut s = Sim::new(lat, lon, ap.elev + PAVE_H + GEAR_H, hdg, 0.0, 0.0, 0.0, 0.0);
        flight::to_ground(&mut s.fs);
        s.fs.flap_sel = 1;
        s.fs.tef = 30.0;
        s.under = Under::Pavement(Pave::Runway);
        s.ground = ap.elev + PAVE_H;
        s.say(format!("Lined up on runway {ident}, {}. Full throttle (E), pull back (S) at 110 kt.", ap.name), 12.0);
        s
    };
    s.fs.gear = true;
    s.fs.gear_pos = 1.0;
    Some(s)
}

fn toggles(keys: Res<ButtonInput<KeyCode>>, mut sim: ResMut<Sim>, airports: Res<Airports>) {
    if keys.just_pressed(KeyCode::KeyR) {
        *sim = Sim::spawn();
    }
    for (key, approach) in [(KeyCode::KeyT, true), (KeyCode::KeyY, false)] {
        if keys.just_pressed(key) {
            match at_runway(&airports.0, &sim, approach) {
                Some(s) => *sim = s,
                None => sim.say("No airports loaded: run tools/airports/airports.py.".into(), 6.0),
            }
        }
    }
    if sim.crashed {
        return;
    }
    if keys.just_pressed(KeyCode::KeyG) && !sim.fs.on_ground {
        sim.fs.gear = !sim.fs.gear;
    }
    if keys.just_pressed(KeyCode::KeyV) {
        sim.fs.flap_sel = (sim.fs.flap_sel + 1) % flight::FLAP_NAMES.len();
    }
}

pub fn follow(sim: Res<Sim>, time: Res<Time<Fixed>>, mut pose: ResMut<JetPose>, mut focus: ResMut<Focus>) {
    let (pos, q) = sim.pose(time.overstep_fraction() as f64);
    *pose = JetPose { pos, q };
    focus.0 = pos;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fs(vs: f64, roll: f64, pitch: f64, gear: f64) -> State {
        let mut s = State::default();
        (s.vs, s.roll, s.pitch, s.gear, s.gear_pos) = (vs, roll, pitch, gear > 0.0, gear);
        s
    }

    #[test]
    fn touchdown_rules() {
        let rw = Under::Pavement(Pave::Runway);
        assert_eq!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), rw), None);
        assert_eq!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Pavement(Pave::Taxiway)), None);
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 0.0), rw).unwrap().contains("Belly"));
        assert!(touchdown_fault(&fs(-6.0, 0.0, 0.08, 1.0), rw).unwrap().contains("hard"));
        assert!(touchdown_fault(&fs(-2.0, 0.4, 0.08, 1.0), rw).unwrap().contains("wing"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, -0.1, 1.0), rw).unwrap().contains("nose"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Terrain).unwrap().contains("off the pavement"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Water).unwrap().contains("water"));
    }

    #[test]
    fn spawn_flies_the_requested_heading() {
        let s = Sim::new(37.6, -122.3, 500.0, 90.0, 100.0, 0.0, 0.0, 0.5);
        assert!((s.heading_deg() - 90.0).abs() < 1e-6, "{}", s.heading_deg());
        let s = Sim::new(37.6, -122.3, 500.0, 298.0, 100.0, 0.0, -0.05, 0.5);
        assert!((s.heading_deg() - 298.0).abs() < 1e-6);
        assert!(s.fs.vs < 0.0);
    }
}
