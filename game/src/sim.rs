//! Fixed 60 Hz simulation. Position is 64-bit ECEF; before each step velocity and attitude are re-expressed in
//! the local flat frame under the jet, the flat-earth flight model runs, and the results go back to ECEF. So
//! gravity always points at the Earth's centre and the frame never drifts.
//!
//! Touching the ground is a landing if the gear is down, the wheels meet a runway, and the sink rate, bank and
//! pitch are inside the aircraft's limits; anything else is a crash. On the ground the ground-roll model takes over
//! until lift-off. A light aircraft pulled past its ultimate load (1.5 x the limit) breaks up.
//! What happens is reported as `SimEvent`s for the game layer (radio, scores, the tower) to act on.
//!
//! The carrier's flight deck (fleet.rs) is a surface like a runway, with a catapult that throws the jet off the
//! bow and wires that stop it when the hook is down. No part of the aircraft may enter a building or a ship:
//! taxiing into one stops you short, anything faster is a crash.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::aircraft::{Aircraft, Class};
use crate::airports::{AirportSet, Airports, Pave, PAVE_H};
use crate::craft::{Anim, Player, Pose, HULL};
use crate::fleet::{self, FLEET};
use crate::flight::{self, State, G};
use crate::game::{Game, Screen};
use crate::geo;
use crate::input::Controls;
use crate::origin::{Focus, Frame, RenderOrigin};
use crate::tiles::TileCache;

/// "Took off" once this high above the ground (300 ft), as in the JS version.
pub const TAKEOFF_AGL: f64 = 91.0;
/// The catapult fires after this long at (nearly) full power, then adds this acceleration down its track: with
/// the engines that is about 160 kt at the end of the 94 m stroke.
const CAT_POWER: f64 = 0.9;
const CAT_HOLD: f64 = 1.5;
const CAT_ACCEL: f64 = 34.0;
/// An arrested landing stops at about 3 g.
const TRAP_DECEL: f64 = 30.0;
/// Rolling off the deck edge at flying speed, the nose is at least this high (the Hornet's flight controls set
/// the take-off attitude off the catapult by themselves).
const EDGE_PITCH: f64 = 0.15;
/// Sink rates on the deck may be this much firmer than the aircraft's runway limit, as carrier landings are.
const DECK_FPM: f64 = 1.4;
/// Taxiing into something below this speed stops you short of it; above it, it's a crash.
const BUMP_SPEED: f64 = 6.0;
/// Turning on the spot with differential braking and a little power, rad/s at full rudder.
const PIVOT_RATE: f64 = 0.35;

/// What the wheels are over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Under {
    Terrain,
    Water,
    Pavement(Pave),
    /// The carrier's flight deck.
    Deck,
}

#[derive(Clone, Copy, Debug)]
pub struct Surface {
    pub h: f64,
    pub under: Under,
    pub airport: Option<usize>,
    pub runway: Option<usize>,
}

impl Surface {
    pub fn paved(&self) -> bool {
        matches!(self.under, Under::Pavement(_) | Under::Deck)
    }
    /// On a runway or the flight deck: somewhere to take off from.
    pub fn on_runway(&self) -> bool {
        matches!(self.under, Under::Pavement(Pave::Runway) | Under::Deck)
    }
}

#[derive(Clone, Debug)]
pub enum SimEvent {
    Crash(String),
    /// Wheels on a runway: sink rate (ft/min) and distance off the centreline (m).
    Touchdown { fpm: f64, off: f64, airport: usize, runway: usize },
    /// Slowed to taxi speed after a touchdown.
    Landed { airport: Option<usize> },
    Liftoff,
    /// First time above 300 ft since leaving the ground.
    TookOff,
    /// The catapult fired.
    Launch,
    /// The hook caught a wire (1 to 4).
    Trap { wire: u32 },
    /// Touched down on the deck without catching a wire and rolled off the angle, flying.
    Bolter,
    /// Taxiing into something stopped the aircraft short.
    Blocked,
}

/// Hooked up to the catapult: waiting for full power, then on the stroke with `left` metres to go.
#[derive(Clone, Copy, Debug)]
pub struct Cat {
    pub fired: bool,
    pub hold: f64,
    pub left: f64,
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
    pub surf: Surface,
    /// Rolling out after a touchdown, until slowed to taxi speed.
    pub rollout: bool,
    pub took_off: bool,
    /// On the carrier's catapult.
    pub cat: Option<Cat>,
    /// Caught by an arresting wire and being pulled up; the wire it was.
    pub trap: bool,
    pub wire: Option<u32>,
    /// Seconds since the flight started.
    pub time: f64,
    pub events: Vec<SimEvent>,
}

impl Sim {
    fn with_state(lat: f64, lon: f64, alt: f64, fs: State) -> Self {
        let pos = geo::to_ecef(lat, lon, alt);
        let r = DQuat::from_mat3(&geo::ecef_to_local(lat, lon));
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
            surf: Surface { h: 0.0, under: Under::Terrain, airport: None, runway: None },
            rollout: false,
            took_off: false,
            cat: None,
            trap: false,
            wire: None,
            time: 0.0,
            events: vec![],
        }
    }

    /// Airborne at a geodetic position, flying `hdg` (degrees true) at `speed` m/s with the nose at `pitch`
    /// and the flight path at `climb` (radians).
    #[allow(clippy::too_many_arguments)]
    pub fn airborne(ac: &'static Aircraft, lat: f64, lon: f64, alt: f64, hdg: f64, speed: f64, pitch: f64, climb: f64, throttle: f64) -> Self {
        let mut fs = State::new(ac);
        fs.alt = alt;
        fs.throttle = throttle;
        fs.speed = speed;
        let yaw = -hdg.to_radians();
        flight::set_attitude(&mut fs, yaw, pitch, 0.0);
        let fwd = DVec3::new(-yaw.sin(), 0.0, -yaw.cos());
        fs.v = (fwd * climb.cos() + DVec3::Y * climb.sin()) * speed;
        fs.vs = fs.v.y;
        let mut s = Self::with_state(lat, lon, alt, fs);
        s.took_off = true;
        s
    }

    /// Stopped on the ground at `ground` metres (MSL), facing `hdg`, gear down, take-off flaps.
    pub fn parked(ac: &'static Aircraft, lat: f64, lon: f64, ground: f64, hdg: f64, surf: Surface) -> Self {
        let mut fs = State::new(ac);
        fs.alt = ground + ac.gear_h;
        flight::set_attitude(&mut fs, -hdg.to_radians(), 0.0, 0.0);
        flight::to_ground(&mut fs);
        fs.gear = true;
        fs.gear_pos = 1.0;
        flight::snap_flaps(&mut fs, ac.flaps.takeoff);
        let mut s = Self::with_state(lat, lon, ground + ac.gear_h, fs);
        s.surf = surf;
        s
    }

    /// Where to draw the jet this frame: between the last two steps.
    pub fn pose(&self, a: f64) -> (DVec3, DQuat) {
        (self.prev_pos.lerp(self.pos, a), self.prev_q.slerp(self.q, a))
    }

    pub fn geo(&self) -> geo::Geo {
        geo::from_ecef(self.pos)
    }

    pub fn heading_deg(&self) -> f64 {
        let g = geo::from_ecef(self.pos);
        let r = DQuat::from_mat3(&geo::ecef_to_local(g.lat, g.lon));
        let f = r * (self.q * DVec3::NEG_Z);
        (f.x.atan2(-f.z).to_degrees() + 360.0) % 360.0
    }

    /// Velocity in the local frame under the jet (+X east, +Y up, -Z north).
    pub fn v_local(&self) -> DVec3 {
        let g = geo::from_ecef(self.pos);
        geo::ecef_to_local(g.lat, g.lon) * self.v
    }

    pub fn agl(&self) -> f64 {
        geo::from_ecef(self.pos).h - self.fs.ac.gear_h - self.surf.h
    }

    fn crash(&mut self, why: &str) {
        self.crashed = true;
        self.rollout = false;
        self.fs.speed = 0.0;
        self.fs.throttle = 0.0;
        self.v = DVec3::ZERO;
        self.events.push(SimEvent::Crash(why.to_string()));
        info!("crashed: {why}");
    }
}

/// The ground under a point: airport pavement wins, then the terrain tiles (levelled around airports).
pub fn surface(cache: &TileCache, airports: &AirportSet, lat: f64, lon: f64) -> Surface {
    if FLEET.deck_at(lat, lon).is_some() {
        return Surface { h: fleet::DECK_H, under: Under::Deck, airport: None, runway: None };
    }
    if let Some((i, p)) = airports.pavement(lat, lon) {
        let ap = &airports.list[i];
        let runway = if p == Pave::Runway { ap.runway_at(ap.local(lat, lon)) } else { None };
        return Surface { h: ap.elev + PAVE_H, under: Under::Pavement(p), airport: Some(i), runway };
    }
    let h = cache.ground_height(lat, lon).unwrap_or(0.0).max(0.0);
    let water = cache.water(lat, lon).unwrap_or(0.0) > 0.5;
    Surface { h, under: if water { Under::Water } else { Under::Terrain }, airport: None, runway: None }
}

/// Whether a point is inside an airport building or a ship.
pub fn solid(airports: &AirportSet, lat: f64, lon: f64, h: f64) -> bool {
    airports.building_top(lat, lon).is_some_and(|top| h < top) || FLEET.inside(lat, lon, h)
}

/// What an aircraft at `pos` with attitude `q` (body -> ECEF) has run into, if anything.
pub fn hit(airports: &AirportSet, pos: DVec3, q: DQuat) -> Option<&'static str> {
    HULL.iter().find_map(|b| {
        let g = geo::from_ecef(pos + q * *b);
        if airports.building_top(g.lat, g.lon).is_some_and(|top| g.h < top) {
            Some("a building")
        } else if FLEET.inside(g.lat, g.lon, g.h) {
            Some("a ship")
        } else {
            None
        }
    })
}

/// Rolling velocity in the local frame from a ground state's speed, heading and pitch (as `step_ground` sets it).
fn roll_v(fs: &State) -> DVec3 {
    DVec3::new(-fs.yaw.sin(), 0.0, -fs.yaw.cos()) * (fs.speed * fs.pitch.cos())
}

/// Why a touchdown is a crash, if it is one, by the aircraft's limits.
fn touchdown_fault(fs: &State, under: Under) -> Option<String> {
    let td = &fs.ac.touchdown;
    let lim = if under == Under::Deck { td.fpm * DECK_FPM } else { td.fpm };
    let gear_ok = !fs.ac.retractable() || fs.gear_pos >= 0.97;
    let fpm = -fs.vs * 196.85;
    let why = match under {
        Under::Water => "You went into the water.",
        Under::Terrain if !gear_ok || fs.vs < -10.0 => "You flew into the terrain.",
        _ if !gear_ok => {
            if fs.gear {
                "The gear was still coming down. Lower it earlier with G."
            } else {
                "Belly landing. Lower the gear with G before touchdown."
            }
        }
        Under::Terrain => "You touched down off the runway.",
        Under::Pavement(p) if p != Pave::Runway => "You touched down off the runway.",
        _ if fpm > lim * 2.0 => "You hit the runway far too hard.",
        _ if fpm > lim => {
            let aim = (lim * 2.0 / 3.0 / 100.0).round() * 100.0;
            return Some(format!("Too hard: more than {lim:.0} ft/min at touchdown. Aim for under {aim:.0}."));
        }
        _ if fs.roll.abs() > td.bank_deg.to_radians() => "A wing tip struck the runway. Level the wings before touchdown.",
        _ if fs.pitch < -td.nose_deg.to_radians() => "You landed nose-first. Raise the nose slightly just before touchdown.",
        _ => return None,
    };
    Some(why.into())
}

pub struct SimPlugin;

impl Plugin for SimPlugin {
    fn build(&self, app: &mut App) {
        let sim = crate::game::default_start();
        app.insert_resource(Time::<Fixed>::from_hz(60.0))
            .insert_resource(RenderOrigin::at(sim.pos))
            .insert_resource(Focus(sim.pos))
            .insert_resource(sim)
            .add_systems(FixedUpdate, step.run_if(|g: Res<Game>| g.screen == Screen::Flying))
            .add_systems(Update, follow.in_set(Frame::Follow));
    }
}

fn step(mut sim: ResMut<Sim>, controls: Res<Controls>, cache: Res<TileCache>, airports: Res<Airports>, time: Res<Time>) {
    let dt = time.delta_secs_f64();
    let s: &mut Sim = &mut sim;
    let airports: &AirportSet = &airports.0;
    s.prev_pos = s.pos;
    s.prev_q = s.q;
    if s.crashed {
        return;
    }
    s.time += dt;
    let gear_h = s.fs.ac.gear_h;
    let g = geo::from_ecef(s.pos);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let r = DQuat::from_mat3(&m);
    s.fs.v = m * s.v;
    s.fs.q = r * s.q;
    s.fs.alt = g.h;
    flight::step_systems(&mut s.fs, &controls.input, dt);

    if s.fs.on_ground {
        let paved = s.surf.paved();
        let (yaw0, pitch0) = (s.fs.yaw, s.fs.pitch);
        let holding = s.cat.is_some_and(|c| !c.fired);
        let lift = flight::step_ground(&mut s.fs, dt, paved, controls.brake || holding);
        if let Some(cat) = &mut s.cat {
            // on the catapult: held until it has had full power for a moment, then thrown down the track, straight
            if !cat.fired {
                cat.hold = if s.fs.throttle >= CAT_POWER { cat.hold + dt } else { 0.0 };
                if cat.hold >= CAT_HOLD {
                    cat.fired = true;
                    s.events.push(SimEvent::Launch);
                }
                s.fs.speed = 0.0;
            } else {
                s.fs.speed += CAT_ACCEL * dt;
                cat.left -= s.fs.speed * dt;
            }
            let pitch = s.fs.pitch;
            flight::set_attitude(&mut s.fs, yaw0, pitch, 0.0);
        }
        if s.cat.is_some_and(|c| c.fired && c.left <= 0.0) {
            s.cat = None;
        }
        if s.trap {
            s.fs.speed = (s.fs.speed - TRAP_DECEL * dt).max(0.0);
        } else if s.cat.is_none() && s.fs.speed < 1.0 && s.fs.throttle > 0.02 {
            // nearly stopped with a little power: turn on the spot (differential braking)
            let steer = (s.fs.rud + s.fs.ail * 0.5).clamp(-1.0, 1.0);
            let (yaw, pitch) = (s.fs.yaw - steer * PIVOT_RATE * dt, s.fs.pitch);
            flight::set_attitude(&mut s.fs, yaw, pitch, 0.0);
        }
        s.fs.v = roll_v(&s.fs);
        s.v = m.transpose() * s.fs.v;
        s.q = (r.inverse() * s.fs.q).normalize();
        s.pos += s.v * dt;
        let g = geo::from_ecef(s.pos);
        let here = surface(&cache, airports, g.lat, g.lon);
        if s.surf.under == Under::Deck && here.under != Under::Deck {
            // over the edge of the flight deck: off the bow after a launch, off the angle after a bolter
            let bolter = s.rollout;
            if s.fs.speed > 45.0 {
                s.fs.pitch = s.fs.pitch.max(EDGE_PITCH);
            }
            flight::to_air(&mut s.fs);
            s.v = m.transpose() * s.fs.v;
            s.q = (r.inverse() * s.fs.q).normalize();
            s.surf = here;
            (s.cat, s.trap, s.rollout) = (None, false, false);
            s.events.push(if bolter { SimEvent::Bolter } else { SimEvent::Liftoff });
            return;
        }
        s.pos = geo::to_ecef(g.lat, g.lon, here.h + gear_h);
        s.surf = here;
        if lift > G * 1.02 && s.fs.elev > 0.0 && s.cat.is_none() {
            if !here.on_runway() {
                s.crash("Take off from a runway, not the taxiway.");
                return;
            }
            flight::to_air(&mut s.fs);
            s.v = m.transpose() * s.fs.v;
            s.rollout = false;
            s.events.push(SimEvent::Liftoff);
            return;
        }
        if let Some(what) = hit(airports, s.pos, s.q) {
            if s.fs.speed > BUMP_SPEED {
                s.crash(&format!("You taxied into {what}."));
                return;
            }
            // stop short: keep a turn on the spot if that alone is clear, otherwise undo the whole step
            if hit(airports, s.prev_pos, s.q).is_some() {
                s.q = s.prev_q;
                flight::set_attitude(&mut s.fs, yaw0, pitch0, 0.0);
            }
            s.pos = s.prev_pos;
            s.fs.speed = 0.0;
            s.fs.v = DVec3::ZERO;
            s.v = DVec3::ZERO;
            s.events.push(SimEvent::Blocked);
            return;
        }
        if s.rollout && !s.trap && here.under == Under::Deck && s.fs.hook_pos > 0.9
            && let Some((_, p)) = FLEET.deck_at(g.lat, g.lon)
            && let Some(wire) = fleet::wire_at(p)
        {
            s.trap = true;
            s.wire = Some(wire);
            s.events.push(SimEvent::Trap { wire });
        }
        match here.under {
            Under::Water => s.crash("You rolled into the water."),
            Under::Terrain if s.fs.speed > 15.0 => s.crash("You rolled off the pavement at speed."),
            Under::Pavement(_) if s.rollout && s.fs.speed < 16.0 => {
                s.rollout = false;
                s.events.push(SimEvent::Landed { airport: here.airport });
            }
            Under::Deck if s.rollout && s.fs.speed < 0.5 => {
                if s.trap {
                    s.fs.throttle = 0.0; // throttle to idle once the wire has you
                }
                (s.rollout, s.trap) = (false, false);
                s.events.push(SimEvent::Landed { airport: None });
            }
            _ => {}
        }
        return;
    }

    flight::step_air(&mut s.fs, dt);
    let lim = &s.fs.ac.limits;
    if s.fs.ac.class == Class::Prop && (s.fs.gload > lim.g_max * 1.5 || s.fs.gload < lim.g_min * 1.5) {
        s.crash("You overstressed the airframe. Ease off the stick before the g limit.");
        return;
    }
    s.v = m.transpose() * s.fs.v;
    s.q = (r.inverse() * s.fs.q).normalize();
    s.pos += s.v * dt;

    let g = geo::from_ecef(s.pos);
    let here = surface(&cache, airports, g.lat, g.lon);
    s.surf = here;
    if let Some(what) = hit(airports, s.pos, s.q) {
        s.crash(&format!("You flew into {what}."));
        return;
    }
    if here.under == Under::Deck && g.h - gear_h < here.h - 2.0 {
        s.crash("You flew into the side of the ship.");
        return;
    }
    if !s.took_off && g.h - gear_h - here.h > TAKEOFF_AGL {
        s.took_off = true;
        s.events.push(SimEvent::TookOff);
    }
    if g.h - gear_h >= here.h {
        return;
    }
    if let Some(why) = touchdown_fault(&s.fs, here.under) {
        info!("impact at {:.0} m, {:.0} fpm", g.h, s.fs.vs * 196.85);
        s.crash(&why);
        return;
    }
    let fpm = -s.fs.vs * 196.85;
    flight::to_ground(&mut s.fs);
    s.pos = geo::to_ecef(g.lat, g.lon, here.h + gear_h);
    let m = geo::ecef_to_local(g.lat, g.lon);
    let r = DQuat::from_mat3(&m);
    s.q = (r.inverse() * s.fs.q).normalize();
    s.v = m.transpose() * (DVec3::new(-s.fs.yaw.sin(), 0.0, -s.fs.yaw.cos()) * s.fs.speed);
    if s.took_off {
        s.rollout = true;
        if let (Some(ai), Some(ri)) = (here.airport, here.runway) {
            let ap = &airports.list[ai];
            let (_, off) = ap.runways[ri].frame(ap.local(g.lat, g.lon));
            s.events.push(SimEvent::Touchdown { fpm, off: off.abs(), airport: ai, runway: ri });
        }
    }
}

/// Feed the player's aircraft its interpolated pose and moving parts for this frame.
pub fn follow(sim: Res<Sim>, time: Res<Time<Fixed>>, player: Option<Single<(&mut Pose, &mut Anim), With<Player>>>, mut focus: ResMut<Focus>) {
    let (pos, q) = sim.pose(time.overstep_fraction() as f64);
    focus.0 = pos;
    if let Some(mut player) = player {
        let (pose, anim) = &mut *player;
        **pose = Pose { pos, q };
        **anim = Anim::from_sim(&sim);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aircraft::{C172, F18};
    use crate::airports::AirportSet;

    fn fs(vs: f64, roll: f64, pitch: f64, gear: f64) -> State {
        let mut s = State::default();
        (s.vs, s.roll, s.pitch, s.gear, s.gear_pos) = (vs, roll, pitch, gear > 0.0, gear);
        s
    }

    #[test]
    fn touchdown_rules() {
        let rw = Under::Pavement(Pave::Runway);
        assert_eq!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), rw), None);
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Pavement(Pave::Taxiway)).unwrap().contains("off the runway"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 0.0), rw).unwrap().contains("Belly"));
        assert!(touchdown_fault(&fs(-6.0, 0.0, 0.08, 1.0), rw).unwrap().contains("hard"));
        assert!(touchdown_fault(&fs(-2.0, 0.4, 0.08, 1.0), rw).unwrap().contains("wing"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, -0.1, 1.0), rw).unwrap().contains("nose"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Terrain).unwrap().contains("off the runway"));
        assert!(touchdown_fault(&fs(-2.0, 0.0, 0.08, 1.0), Under::Water).unwrap().contains("water"));
    }

    #[test]
    fn touchdown_limits_follow_the_aircraft() {
        let rw = Under::Pavement(Pave::Runway);
        // 800 ft/min: fine in the Hornet (900), too hard in the Cessna (700)
        let mut s = State::new(&C172);
        (s.vs, s.pitch) = (-800.0 / 196.85, 0.08);
        assert!(touchdown_fault(&s, rw).unwrap().contains("700 ft/min"));
        let mut h = State::new(&F18);
        (h.vs, h.pitch, h.gear, h.gear_pos) = (-800.0 / 196.85, 0.08, true, 1.0);
        assert_eq!(touchdown_fault(&h, rw), None);
        // fixed gear always counts as down, whatever the gear flag says
        let mut s = State::new(&C172);
        (s.vs, s.pitch, s.gear, s.gear_pos) = (-2.0, 0.08, false, 0.0);
        assert_eq!(touchdown_fault(&s, rw), None);
    }

    #[test]
    fn the_deck_takes_firmer_landings_than_a_runway() {
        let mut h = State::new(&F18);
        (h.vs, h.pitch, h.gear, h.gear_pos) = (-1100.0 / 196.85, 0.08, true, 1.0);
        assert!(touchdown_fault(&h, Under::Pavement(Pave::Runway)).unwrap().contains("900 ft/min"));
        assert_eq!(touchdown_fault(&h, Under::Deck), None);
        h.vs = -2000.0 / 196.85;
        assert!(touchdown_fault(&h, Under::Deck).is_some());
    }

    /// A world with no terrain tiles or airports (the ground is at sea level), the fleet in the Bay, and `sim`.
    fn world(sim: Sim, throttle: f64) -> bevy::ecs::world::World {
        let mut w = bevy::ecs::world::World::new();
        let mut t = Time::<()>::default();
        t.advance_by(std::time::Duration::from_secs_f64(1.0 / 60.0));
        w.insert_resource(t);
        w.insert_resource(TileCache::default());
        w.insert_resource(Airports::default());
        let mut c = Controls::default();
        c.input.throttle = throttle;
        w.insert_resource(c);
        w.insert_resource(sim);
        w
    }

    fn run(w: &mut bevy::ecs::world::World, secs: f64) -> Vec<SimEvent> {
        use bevy::ecs::system::RunSystemOnce;
        let mut evs = vec![];
        for _ in 0..(secs * 60.0) as usize {
            w.run_system_once(step).unwrap();
            evs.extend(w.resource_mut::<Sim>().events.drain(..));
        }
        evs
    }

    fn on_deck(p: bevy::math::DVec2, hdg: f64) -> Sim {
        let c = FLEET.carrier();
        let (lat, lon) = c.geo_of(p);
        let surf = Surface { h: fleet::DECK_H, under: Under::Deck, airport: None, runway: None };
        Sim::parked(&F18, lat, lon, fleet::DECK_H, hdg, surf)
    }

    #[test]
    fn the_catapult_waits_for_full_power_then_launches_the_jet_off_the_bow() {
        let mut sim = on_deck(bevy::math::DVec2::new(fleet::CAT_X, fleet::CAT_Y), FLEET.carrier().hdg);
        sim.cat = Some(Cat { fired: false, hold: 0.0, left: fleet::CAT_STROKE });
        // no power: it stays put
        let mut w = world(sim.clone(), 0.0);
        run(&mut w, 3.0);
        assert!(w.resource::<Sim>().fs.speed == 0.0 && !w.resource::<Sim>().cat.unwrap().fired);
        // full power: fires, leaves the bow flying, and climbs away from the water
        let mut w = world(sim, 1.0);
        let evs = run(&mut w, 12.0);
        let s = w.resource::<Sim>();
        assert!(!s.crashed, "{evs:?}");
        assert!(evs.iter().any(|e| matches!(e, SimEvent::Launch)));
        assert!(evs.iter().any(|e| matches!(e, SimEvent::Liftoff)));
        assert!(!s.fs.on_ground && s.cat.is_none());
        assert!(s.geo().h > fleet::DECK_H + 10.0, "climbing: {:.1} m", s.geo().h);
    }

    /// Rolling down the angled deck from short of the wires, as if just touched down.
    fn landing_roll(hook: bool) -> bevy::ecs::world::World {
        let c = FLEET.carrier();
        let start = (0..400).map(|i| bevy::math::DVec2::new(4.0, -160.0) + bevy::math::DVec2::new(-(9f64.to_radians().sin()), 9f64.to_radians().cos()) * i as f64 * 0.1)
            .find(|p| fleet::landing_frame(*p).0 >= 35.0)
            .unwrap();
        let mut sim = on_deck(start, c.landing_heading());
        sim.fs.speed = 68.0;
        (sim.rollout, sim.took_off) = (true, true);
        (sim.fs.hook, sim.fs.hook_pos) = (hook, if hook { 1.0 } else { 0.0 });
        sim.fs.throttle = 0.9;
        world(sim, 0.0)
    }

    #[test]
    fn the_hook_catches_a_wire_and_stops_the_jet_on_the_deck() {
        let mut w = landing_roll(true);
        let evs = run(&mut w, 6.0);
        let s = w.resource::<Sim>();
        assert!(!s.crashed, "{evs:?}");
        assert!(evs.iter().any(|e| matches!(e, SimEvent::Trap { wire: 1 })), "{evs:?}");
        assert!(evs.iter().any(|e| matches!(e, SimEvent::Landed { airport: None })));
        assert!(s.fs.on_ground && s.fs.speed == 0.0 && s.surf.under == Under::Deck);
    }

    #[test]
    fn without_the_hook_it_bolters_off_the_angle() {
        let mut w = landing_roll(false);
        let evs = run(&mut w, 5.0);
        assert!(evs.iter().any(|e| matches!(e, SimEvent::Bolter)), "{evs:?}");
        assert!(!evs.iter().any(|e| matches!(e, SimEvent::Trap { .. })));
    }

    #[test]
    fn whole_aircraft_hits_the_island_but_not_the_open_deck() {
        let c = FLEET.carrier();
        let up = |x: f64, y: f64| {
            let (lat, lon) = c.geo_of(bevy::math::DVec2::new(x, y));
            let pos = geo::to_ecef(lat, lon, fleet::DECK_H + F18.gear_h);
            let r = DQuat::from_mat3(&geo::ecef_to_local(lat, lon));
            (pos, r.inverse() * DQuat::from_rotation_y(-c.hdg.to_radians()))
        };
        let set = AirportSet::default();
        let (p, q) = up(fleet::CAT_X, fleet::CAT_Y);
        assert_eq!(hit(&set, p, q), None);
        // the centre clear of the island, a wingtip in it
        let (p, q) = up(19.0, -10.0);
        assert_eq!(hit(&set, p, q), Some("a ship"));
    }

    #[test]
    fn airborne_start_flies_the_requested_heading() {
        let s = Sim::airborne(&F18, 37.6, -122.3, 500.0, 90.0, 100.0, 0.0, 0.0, 0.5);
        assert!((s.heading_deg() - 90.0).abs() < 1e-6, "{}", s.heading_deg());
        let s = Sim::airborne(&F18, 37.6, -122.3, 500.0, 298.0, 100.0, 0.0, -0.05, 0.5);
        assert!((s.heading_deg() - 298.0).abs() < 1e-6);
        assert!(s.fs.vs < 0.0);
    }

    #[test]
    fn parked_start_is_on_the_ground_facing_the_heading() {
        let surf = Surface { h: 4.0, under: Under::Pavement(Pave::Apron), airport: Some(0), runway: None };
        for ac in crate::aircraft::ALL {
            let s = Sim::parked(ac, 37.6, -122.3, 4.0, 200.0, surf);
            assert!(s.fs.on_ground && s.fs.gear && s.fs.speed == 0.0);
            assert!((s.heading_deg() - 200.0).abs() < 1e-6);
            assert!((s.geo().h - (4.0 + ac.gear_h)).abs() < 1e-6);
            assert_eq!(s.fs.flap_sel, ac.flaps.takeoff, "{}", ac.id);
            assert_eq!(s.fs.fuel, ac.mass.fuel);
        }
    }
}
