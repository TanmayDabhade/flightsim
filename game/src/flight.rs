//! Flight model in physical units: lift, drag and thrust in newtons from the aircraft's profile
//! (`aircraft.rs`), the ISA atmosphere, transonic wave drag, fuel burn and a mass that falls with it. Jets keep
//! the fly-by-wire rate control ported from src/flight.js (turn compensation, alpha and g limits); the light
//! aircraft get a stable direct model where the stick sets alpha around a trimmed speed. Plus the ground roll.
//! It works in a local flat frame (+Y up, -Z north, nose along body -Z); the simulation re-expresses the state
//! in the frame under the aeroplane before every step.
//! Units: metres, seconds, radians, kilograms, newtons.

use bevy::math::{DQuat, DVec3, EulerRot};

use crate::aircraft::{self, Aircraft, Class, Engine, Gear, KT};

pub const G: f64 = 9.81;
/// Sea-level density, kg/m³.
pub const RHO0: f64 = 1.225;
/// Jets in a bank pull on their own for up to this load factor.
const N_TURN_MAX: f64 = 2.5;
/// Height (m) that counts as well clear of the ground.
const FAR: f64 = 1.0e4;
/// The jets' manoeuvre flaps only schedule with alpha below this speed (m/s).
const AUTO_FLAP_SPEED: f64 = 250.0 / KT;

/// Stick, rudder and throttle rate, each -1..1.
#[derive(Clone, Copy, Debug, Default)]
pub struct Input {
    pub pitch: f64,
    pub roll: f64,
    pub yaw: f64,
    pub throttle: f64,
}

#[derive(Clone, Debug)]
pub struct State {
    pub ac: &'static Aircraft,
    /// Velocity and attitude (body -> frame) in the current local frame.
    pub v: DVec3,
    pub q: DQuat,
    /// Body rates: x pitch (nose up +), y yaw (nose right +), z roll (right wing down +).
    pub w: DVec3,
    pub alt: f64,
    pub elev: f64,
    pub ail: f64,
    pub rud: f64,
    pub throttle: f64,
    /// Fuel on board, kg.
    pub fuel: f64,
    pub gear: bool,
    pub gear_pos: f64,
    pub hook: bool,
    pub hook_pos: f64,
    pub flap_sel: usize,
    /// A jet's flaps blown back to AUTO because the selected setting's speed is exceeded.
    pub flap_sched: bool,
    pub tef: f64,
    pub lef: f64,
    pub alpha: f64,
    pub beta: f64,
    pub gload: f64,
    pub speed: f64,
    pub vs: f64,
    pub pitch: f64,
    pub yaw: f64,
    pub roll: f64,
    pub on_ground: bool,
    /// Height of the wheels above the surface below, m (the simulation sets it; ground effect reads it).
    pub agl: f64,
    /// The last step's total acceleration (turn compensation and the light aircraft's path following read it).
    acc: DVec3,
}

impl State {
    /// At rest, full of fuel, gear up unless it is fixed.
    pub fn new(ac: &'static Aircraft) -> Self {
        let fixed = !ac.retractable();
        Self {
            ac,
            v: DVec3::ZERO,
            q: DQuat::IDENTITY,
            w: DVec3::ZERO,
            alt: 0.0,
            elev: 0.0,
            ail: 0.0,
            rud: 0.0,
            throttle: 0.0,
            fuel: ac.mass.fuel,
            gear: fixed,
            gear_pos: if fixed { 1.0 } else { 0.0 },
            hook: false,
            hook_pos: 0.0,
            flap_sel: 0,
            flap_sched: false,
            tef: 0.0,
            lef: 0.0,
            alpha: 0.0,
            beta: 0.0,
            gload: 1.0,
            speed: 0.0,
            vs: 0.0,
            pitch: 0.0,
            yaw: 0.0,
            roll: 0.0,
            on_ground: false,
            agl: FAR,
            acc: DVec3::ZERO,
        }
    }

    pub fn mass(&self) -> f64 {
        self.ac.mass.empty + self.ac.mass.payload + self.fuel.max(0.0)
    }
}

impl Default for State {
    fn default() -> Self {
        Self::new(&aircraft::F18)
    }
}

/* ---------- atmosphere ---------- */

/// ISA density, kg/m³: the troposphere lapse to 11 km, isothermal above.
pub fn density(alt: f64) -> f64 {
    let h = alt.max(0.0);
    if h < 11_000.0 { RHO0 * (1.0 - 2.2558e-5 * h).powf(4.2559) } else { 0.3639 * (-(h - 11_000.0) / 6341.6).exp() }
}

/// Density relative to sea level.
pub fn sigma(alt: f64) -> f64 {
    density(alt) / RHO0
}

/// Speed of sound, m/s.
pub fn sound_speed(alt: f64) -> f64 {
    (1.4 * 287.05 * (288.15 - 0.0065 * alt.max(0.0)).max(216.65)).sqrt()
}

/* ---------- aerodynamics ---------- */

/// Lift coefficient at alpha `a`. Flaps add `flap_cl` everywhere and `flap_clmax` to the peak; past the peak the
/// lift falls away (never below 0.6, as the JS curve).
pub fn lift_coeff(ac: &Aircraft, a: f64, flap_cl: f64, flap_clmax: f64) -> f64 {
    let w = &ac.wing;
    let base = w.cl0 + flap_cl;
    let peak = w.cl_max + flap_clmax;
    let stall = (peak - base) / w.cl_alpha;
    let neg_peak = -0.8 * w.cl_max;
    let neg_stall = (neg_peak - base) / w.cl_alpha;
    if a > stall {
        (peak - (a - stall) * w.post_stall).max(0.6)
    } else if a < neg_stall {
        (neg_peak + (neg_stall - a) * w.post_stall).min(-0.6)
    } else {
        base + w.cl_alpha * a
    }
}

/// What the flaps (and a jet's leading-edge flaps) add right now: lift, peak lift, drag coefficients.
fn flap_coeffs(s: &State) -> (f64, f64, f64) {
    let f = &s.ac.flaps;
    (s.tef * f.cl_per_deg, s.tef * f.clmax_per_deg + s.lef / 25.0 * 0.2, s.tef * f.cd_per_deg)
}

/// The stall alpha in the current configuration.
pub fn stall_alpha(s: &State) -> f64 {
    let (cl, clmax, _) = flap_coeffs(s);
    let w = &s.ac.wing;
    (w.cl_max + clmax - w.cl0 - cl) / w.cl_alpha
}

/// 1 g stall speed (true airspeed at the current altitude) in the current configuration and weight.
pub fn stall_speed(s: &State) -> f64 {
    let (_, clmax, _) = flap_coeffs(s);
    (2.0 * s.mass() * G / (density(s.alt) * s.ac.wing.area * (s.ac.wing.cl_max + clmax))).sqrt()
}

/// When to start pulling on the take-off roll (sea-level equivalent, m/s): 1.1 x the stall speed in this
/// configuration, or nearly the lift-off speed at the tail-strike pitch if the wing can't reach the stall on the
/// wheels (the jets).
pub fn rotate_speed(s: &State) -> f64 {
    let (cl, clmax, _) = flap_coeffs(s);
    let w = &s.ac.wing;
    let weight = 2.0 * s.mass() * G / (RHO0 * w.area);
    let vs = (weight / (w.cl_max + clmax)).sqrt();
    let vlof = (weight / lift_coeff(s.ac, s.ac.ground.max_pitch, cl, clmax)).sqrt();
    (1.1 * vs).max(0.95 * vlof)
}

fn wave_drag(ac: &Aircraft, mach: f64) -> f64 {
    let d = &ac.drag;
    if mach < 0.85 {
        0.0
    } else if mach < 1.1 {
        d.wave_peak * ((mach - 0.85) / 0.25).powi(2)
    } else {
        d.wave_peak - (d.wave_peak - d.wave_tail) * ((mach - 1.1) / 0.5).min(1.0)
    }
}

/// Ground effect at the current height: (lift factor, induced-drag factor). Within about a wingspan of the
/// ground the wingtip vortices are squashed: induced drag falls (McCormick's φ = x / (1 + x), x = (16 h / b)²,
/// h the wing's height) and lift rises a little. The wing sits about the origin's height above the wheels.
pub fn ground_effect(s: &State) -> (f64, f64) {
    let ac = s.ac;
    let span = (ac.drag.aspect * ac.wing.area).sqrt();
    let h = s.agl.max(0.0) + ac.gear_h;
    if h > 2.0 * span {
        return (1.0, 1.0);
    }
    let x = (16.0 * h / span).powi(2);
    let phi = x / (1.0 + x);
    (1.0 + 0.1 * (1.0 - phi), phi)
}

/// Drag coefficient at lift coefficient `cl` in the current configuration and Mach number.
fn drag_coeff(s: &State, cl: f64, mach: f64) -> f64 {
    let d = &s.ac.drag;
    let (_, _, flap_cd) = flap_coeffs(s);
    let gear = if s.ac.retractable() { d.gear * s.gear_pos } else { 0.0 };
    let induced = cl * cl / (std::f64::consts::PI * d.oswald * d.aspect) * ground_effect(s).1;
    d.cd0 + gear + d.hook * s.hook_pos + flap_cd + induced + wave_drag(s.ac, mach)
}

/* ---------- engine ---------- */

/// Throttle split into dry power (0..1) and afterburner (0..1); the last 10% is the burner when there is one.
fn throttle_split(ac: &Aircraft, thr: f64) -> (f64, f64) {
    if ac.afterburner() { ((thr / 0.9).min(1.0), ((thr - 0.9) / 0.1).max(0.0)) } else { (thr, 0.0) }
}

/// Thrust in newtons at airspeed `v`. Jets lapse with density; a propeller gives at most its static thrust and
/// otherwise power over speed, so it fades as you go faster. Nothing with the tanks dry.
pub fn thrust(s: &State, v: f64) -> f64 {
    if s.fuel <= 0.0 {
        return 0.0;
    }
    let sig = sigma(s.alt);
    match s.ac.engine {
        Engine::Jet { mil, ab, .. } => {
            let (dry, burner) = throttle_split(s.ac, s.throttle);
            (dry * mil + burner * (ab.unwrap_or(mil) - mil)) * sig.powf(0.7)
        }
        Engine::Prop { power, static_thrust, efficiency, .. } => {
            let sp = ((sig - 0.12) / 0.88).max(0.0);
            s.throttle * sp * static_thrust.min(efficiency * power / v.max(1.0))
        }
    }
}

/// Fuel flow at the current throttle, kg/s.
pub fn fuel_flow(s: &State) -> f64 {
    let sig = sigma(s.alt);
    match s.ac.engine {
        Engine::Jet { mil, ab, tsfc_mil, tsfc_ab } => {
            let (dry, burner) = throttle_split(s.ac, s.throttle);
            let lapse = sig.powf(0.7);
            (tsfc_mil * dry * mil + tsfc_ab * burner * (ab.unwrap_or(mil) - mil)) * lapse / 3600.0
        }
        Engine::Prop { power, bsfc, .. } => bsfc * power / 1000.0 * s.throttle * ((sig - 0.12) / 0.88).max(0.0) / 3600.0,
    }
}

/// The throttle that flies `v` (m/s) on a flight path `gamma` (radians, negative descending) in the current
/// configuration, within dry power. For start positions.
pub fn throttle_for(s: &State, v: f64, gamma: f64) -> f64 {
    let m = s.mass();
    let qs = 0.5 * density(s.alt) * v * v * s.ac.wing.area;
    let cl = m * G * gamma.cos() / qs;
    let need = qs * drag_coeff(s, cl, v / sound_speed(s.alt)) + m * G * gamma.sin();
    let dry_max = if s.ac.afterburner() { 0.9 } else { 1.0 };
    let mut full = s.clone();
    full.throttle = dry_max;
    let t = thrust(&full, v);
    if t <= 0.0 { dry_max } else { (need / t * dry_max).clamp(0.0, dry_max) }
}

/// The alpha that holds 1 g at `v` (m/s) in the current configuration, on the linear part of the lift curve.
pub fn alpha_for(s: &State, v: f64) -> f64 {
    let w = &s.ac.wing;
    let (cl, _, _) = flap_coeffs(s);
    let need = 2.0 * s.mass() * G / (density(s.alt) * v * v * w.area);
    ((need - w.cl0 - cl) / w.cl_alpha).min(stall_alpha(s) - 0.02)
}

/* ---------- systems ---------- */

/// Select a flap setting and put the flaps straight there (for start positions).
pub fn snap_flaps(s: &mut State, sel: usize) {
    let f = &s.ac.flaps;
    s.flap_sel = sel.min(f.settings.len() - 1);
    s.tef = f.settings[s.flap_sel].deg.max(f.gear_deg * s.gear_pos);
    s.lef = if f.auto && (s.flap_sel > 0 || f.gear_deg * s.gear_pos > 1.0) { 12.0 } else { 0.0 };
    s.flap_sched = false;
}

/// Ease control surfaces, throttle, gear, hook and flaps toward their commands, and burn fuel.
pub fn step_systems(s: &mut State, input: &Input, dt: f64) {
    let ac = s.ac;
    let ease = |cur: f64, tgt: f64, rate: f64| cur + (tgt - cur).clamp(-rate * dt, rate * dt);
    s.elev = ease(s.elev, input.pitch, 6.0);
    s.ail = ease(s.ail, input.roll, 7.0);
    s.rud = ease(s.rud, input.yaw, 5.0);
    s.throttle = (s.throttle + input.throttle * 0.6 * dt).clamp(0.0, 1.0);
    s.fuel = (s.fuel - fuel_flow(s) * dt).max(0.0);
    match ac.gear {
        Gear::Retractable { cycle_s, .. } => s.gear_pos = ease(s.gear_pos, if s.gear { 1.0 } else { 0.0 }, 1.0 / cycle_s),
        Gear::Fixed => {
            (s.gear, s.gear_pos) = (true, 1.0);
        }
    }
    if ac.hook {
        s.hook_pos = ease(s.hook_pos, if s.hook { 1.0 } else { 0.0 }, 1.0 / 0.8);
    } else {
        (s.hook, s.hook_pos) = (false, 0.0);
    }
    let f = &ac.flaps;
    let sel = &f.settings[s.flap_sel.min(f.settings.len() - 1)];
    let (tef, lef) = if f.auto {
        let a_deg = (if s.on_ground { 0.0 } else { s.alpha }).to_degrees().max(0.0);
        let over = s.speed * KT > sel.vfe_kt;
        s.flap_sched = s.flap_sel > 0 && over;
        let slow = s.speed < AUTO_FLAP_SPEED;
        let manoeuvre = if slow { ((a_deg - 2.0) * 1.2).clamp(0.0, 8.0) } else { 0.0 };
        let set = s.flap_sel > 0 && !over;
        let tef = (if set { sel.deg } else { manoeuvre }).max(f.gear_deg * s.gear_pos);
        let lef = ((a_deg - 3.0) * 1.5).max(if set || f.gear_deg * s.gear_pos > 1.0 { 12.0 } else { 0.0 }).min(25.0);
        (tef, lef)
    } else {
        s.flap_sched = false;
        (sel.deg, 0.0)
    };
    // jets' flaps are quick; a light aircraft's electric flaps take a few seconds
    let rate = if f.auto { 15.0 } else { 6.0 };
    s.tef = ease(s.tef, tef, rate);
    s.lef = ease(s.lef, lef, 20.0);
}

/// Yaw / pitch / roll (for HUD, guidance and camera) from the attitude quaternion (three.js 'YXZ' order).
pub fn sync_angles(s: &mut State) {
    let (y, x, z) = s.q.to_euler(EulerRot::YXZ);
    s.pitch = x;
    s.yaw = y;
    s.roll = -z;
}

pub fn set_attitude(s: &mut State, yaw: f64, pitch: f64, roll: f64) {
    s.q = DQuat::from_euler(EulerRot::YXZ, yaw, pitch, -roll);
    s.pitch = pitch;
    s.yaw = yaw;
    s.roll = roll;
}

/* ---------- air ---------- */

/// One airborne step: aerodynamics, thrust, gravity and attitude dynamics. The caller integrates position
/// with the updated `v` (as the JS did).
pub fn step_air(s: &mut State, dt: f64) {
    let ac = s.ac;
    let m = s.mass();
    let f = s.q * DVec3::NEG_Z;
    let u = s.q * DVec3::Y;
    let r = s.q * DVec3::X;
    let vmag = s.v.length().max(0.5);
    let rho = density(s.alt);
    let sig = rho / RHO0;
    let qs = 0.5 * rho * vmag * vmag * ac.wing.area;
    let (vf, vu, vr) = (s.v.dot(f), s.v.dot(u), s.v.dot(r));
    let alpha = (-vu).atan2(vf);
    let beta = vr.atan2(vf.max(1.0));
    let (flap_cl, flap_clmax, _) = flap_coeffs(s);
    let cl = lift_coeff(ac, alpha, flap_cl, flap_clmax) * ground_effect(s).0;
    let mut lift = qs * cl / m;
    if ac.class == Class::Jet {
        // the fly-by-wire never lets the wing pull past the g limits
        lift = lift.clamp(ac.limits.g_min * G, ac.limits.g_max * G);
    }
    let cle = lift * m / qs;
    let vh = s.v / vmag;
    let mut ld = u - vh * u.dot(vh);
    ld = if ld.length_squared() < 1e-6 { u } else { ld.normalize() };
    let drag = qs * drag_coeff(s, cle, vmag / sound_speed(s.alt)) / m;
    let push = thrust(s, vmag) / m;
    let side = qs * ac.drag.side * beta.sin() / m;
    s.acc = DVec3::new(0.0, -G, 0.0) + f * push + ld * lift - vh * drag - r * side;
    s.gload = (s.acc.dot(u) + G * u.y) / G;
    s.v += s.acc * dt;
    s.alpha = alpha;
    s.beta = beta;

    // attitude: control authority grows with airspeed
    let h = &ac.handling;
    let eff = (vmag / h.ref_speed).clamp(0.12, 1.5) * (0.4 + 0.6 * sig);
    let roll_eff = eff.min(1.0);
    let stall = stall_alpha(s);
    let (pt, rt, yt) = match ac.class {
        Class::Jet => {
            let mut pt = s.elev * h.pitch_rate * eff;
            let rt = s.ail * h.roll_rate * roll_eff + s.rud * 0.07 * eff;
            let yt = s.rud * h.yaw_rate * eff + beta * 2.2 * eff;
            pt += turn_comp(s, vmag, qs / m, lift, alpha, ld, stall);
            let a_max = ac.limits.alpha_max;
            if pt > 0.0 && alpha > a_max - 0.08 {
                pt *= ((a_max - alpha) / 0.08).max(0.0);
            }
            if pt < 0.0 && alpha < -0.2 {
                pt *= ((alpha + 0.3) / 0.1).max(0.0);
            }
            let g_max = ac.limits.g_max;
            if pt > 0.0 && s.gload > g_max - 0.8 {
                pt *= ((g_max - s.gload) / 0.8).max(0.0);
            }
            if alpha.abs() > stall {
                pt -= alpha.signum() * (alpha.abs() - stall) * 3.5;
            }
            if eff < 0.6 {
                pt -= alpha * (0.6 - eff) * 2.5;
            }
            (pt, rt, yt)
        }
        Class::Prop => {
            // the nose follows the flight path; the stick moves alpha away from the trimmed alpha, which the
            // aeroplane's stability pulls it back to (slowly when slow)
            let q_path = s.acc.dot(ld) / vmag;
            let pt = q_path + eff * (s.elev * h.pitch_rate - h.stability * (alpha - trim_alpha(s)));
            let mut rt = s.ail * h.roll_rate * roll_eff + s.rud * 0.1 * eff;
            if alpha > stall {
                // a stalled wing drops toward the slip
                rt += (beta * (alpha - stall) * 40.0).clamp(-1.5, 1.5);
            }
            let yt = s.rud * h.yaw_rate * eff + beta * 2.2 * eff - s.ail * 0.08 * eff;
            (pt, rt, yt)
        }
    };
    s.w.x += (pt - s.w.x) * (dt * 7.0).min(1.0);
    s.w.y += (yt - s.w.y) * (dt * 4.0).min(1.0);
    s.w.z += (rt - s.w.z) * (dt * 9.0).min(1.0);
    // body rotation: pitch about +x, yaw about -y, roll about -z
    let wb = DVec3::new(s.w.x, -s.w.y, -s.w.z);
    let ang = wb.length() * dt;
    if ang > 1e-9 {
        s.q = (s.q * DQuat::from_axis_angle(wb.normalize(), ang)).normalize();
    }
    sync_angles(s);
    s.speed = s.v.length();
    s.vs = s.v.y;
}

/// A light aircraft's trimmed alpha: the alpha for its trim speed (indicated, so sea-level density), which slides
/// from the cruise trim to the approach speed as the flaps come down.
fn trim_alpha(s: &State) -> f64 {
    let ac = s.ac;
    let full = ac.flaps.settings.last().map(|f| f.deg).unwrap_or(0.0);
    let k = if full > 0.0 { (s.tef / full).clamp(0.0, 1.0) } else { 0.0 };
    let v = (ac.handling.trim_kt + (ac.approach_kt - ac.handling.trim_kt) * k) / KT;
    let (flap_cl, _, _) = flap_coeffs(s);
    let cl = 2.0 * s.mass() * G / (RHO0 * v * v * ac.wing.area);
    (cl - ac.wing.cl0 - flap_cl) / ac.wing.cl_alpha
}

/// Bank-coupled pitch for the jets: in a bank the jet pulls on its own for the load factor that holds the
/// flight path, n = cos(climb) / cos(bank), capped at N_TURN_MAX; never past the stall, and it fades out while
/// the stick is deflected. `lift_per_cl` is q·S/m.
fn turn_comp(s: &State, vmag: f64, lift_per_cl: f64, lift: f64, alpha: f64, ld: DVec3, stall: f64) -> f64 {
    let bank = s.roll.abs();
    let w = ((bank - 0.09) / 0.35).clamp(0.0, 1.0) * ((1.92 - bank) / 0.35).clamp(0.0, 1.0);
    if w <= 0.0 {
        return 0.0;
    }
    let cos_gam = (1.0 - (s.v.y / vmag).powi(2)).max(0.0).sqrt();
    let n_cmd = N_TURN_MAX.min(cos_gam / bank.cos().max(0.05));
    let q_path = s.acc.dot(ld) / vmag;
    let mut corr = (3.0 * (n_cmd * G - lift) / (lift_per_cl * s.ac.wing.cl_alpha)).clamp(-0.5, 0.5);
    if corr > 0.0 {
        corr *= ((stall - 0.035 - alpha) / 0.05).clamp(0.0, 1.0);
    }
    w * (1.0 - s.elev.abs() / 0.3).max(0.0) * (q_path + corr)
}

/* ---------- ground ---------- */

/// Leave the ground: carry the rolling speed and attitude into the 3-D state.
pub fn to_air(s: &mut State) {
    set_attitude(s, s.yaw, s.pitch, 0.0);
    s.v = DVec3::new(-s.yaw.sin(), 0.0, -s.yaw.cos()) * s.speed;
    s.v.y = s.v.y.max(s.vs);
    s.w = DVec3::ZERO;
    s.on_ground = false;
}

/// Settle onto the wheels: keep heading, drop roll, carry forward speed.
pub fn to_ground(s: &mut State) {
    sync_angles(s);
    let (fx, fz) = (-s.yaw.sin(), -s.yaw.cos());
    s.speed = (s.v.x * fx + s.v.z * fz).max(0.0);
    s.pitch = s.pitch.max(0.0);
    s.roll = 0.0;
    s.v = DVec3::ZERO;
    s.w = DVec3::ZERO;
    set_attitude(s, s.yaw, s.pitch, 0.0);
    s.on_ground = true;
}

/// Below this fraction of the rotate speed the tail can't lift or hold the nose off the runway.
const NOSE_AUTHORITY: f64 = 0.7;
/// How fast full back stick raises the nose on the runway (rad/s), and how fast it settles on its own.
const ROTATE_RATE: f64 = 0.16;
const DEROTATE_RATE: f64 = 0.05;
const NOSE_DROP_RATE: f64 = 0.25;

/// One ground step: thrust against drag, rolling friction, tyre scrub (strongest at taxi speed) and brakes; nosewheel steering from rudder
/// (and half the roll input); rotation. Once the tail has the authority, back stick raises the nose and it stays
/// where it is put while the aeroplane accelerates (forward stick lowers it; decelerating, it settles). Sets `v`
/// to the rolling velocity and returns the lift acceleration: the aeroplane flies when that carries its weight.
pub fn step_ground(s: &mut State, dt: f64, paved: bool, brake: bool) -> f64 {
    let ac = s.ac;
    let gr = &ac.ground;
    s.agl = 0.0;
    let v = s.speed;
    let m = s.mass();
    let qs = 0.5 * density(s.alt) * v * v * ac.wing.area;
    let (flap_cl, flap_clmax, _) = flap_coeffs(s);
    let cl = lift_coeff(ac, s.pitch, flap_cl, flap_clmax) * ground_effect(s).0;
    let lift = qs * cl / m;
    let drag = qs * drag_coeff(s, cl, v / sound_speed(s.alt)) / m;
    let mu = if paved { gr.mu_paved } else { gr.mu_rough };
    let rolling = mu * (G - lift).max(0.0) + gr.scrub * v / (1.0 + (v / 10.0).powi(2));
    let push = thrust(s, v) / m;
    let accel = push - drag - rolling - if brake { gr.brake } else { 0.0 };
    s.speed = (v + accel * dt).max(0.0);
    let steer = (s.rud + s.ail * 0.5).clamp(-1.0, 1.0);
    s.yaw -= steer * gr.steer * (v / 4.0).min(1.0) / (1.0 + v / 22.0) * dt;
    if v > rotate_speed(s) * NOSE_AUTHORITY {
        let settle = if s.elev.abs() < 0.05 && accel < 0.0 { DEROTATE_RATE } else { 0.0 };
        s.pitch = (s.pitch + (ROTATE_RATE * s.elev - settle) * dt).clamp(0.0, gr.max_pitch);
    } else {
        s.pitch = (s.pitch - NOSE_DROP_RATE * dt).max(0.0);
    }
    s.roll = 0.0;
    s.vs = 0.0;
    s.alpha = s.pitch;
    s.gload = 1.0;
    set_attitude(s, s.yaw, s.pitch, 0.0);
    s.v = DVec3::new(-s.yaw.sin(), 0.0, -s.yaw.cos()) * (s.speed * s.pitch.cos());
    lift
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aircraft::{ALL, C172, DA40, F16, F18, F18F};

    const FPM: f64 = 196.85;

    fn level(ac: &'static Aircraft, speed: f64, alt: f64) -> State {
        let mut s = State { alt, ..State::new(ac) };
        let a = alpha_for(&s, speed);
        set_attitude(&mut s, 0.0, a, 0.0);
        s.v = DVec3::NEG_Z * speed;
        s.speed = speed;
        s.throttle = throttle_for(&s, speed, 0.0);
        s
    }
    fn run(s: &mut State, input: Input, secs: f64) -> DVec3 {
        let dt = 1.0 / 60.0;
        let mut p = DVec3::ZERO;
        for _ in 0..(secs / dt) as usize {
            step_systems(s, &input, dt);
            step_air(s, dt);
            p += s.v * dt;
            s.alt += s.v.y * dt;
        }
        p
    }
    fn with_flaps(ac: &'static Aircraft, sel: usize, gear: bool) -> State {
        let mut s = State::new(ac);
        if gear {
            (s.gear, s.gear_pos) = (true, 1.0);
        }
        snap_flaps(&mut s, sel);
        s
    }
    /// Thrust minus drag in level flight at `v`, sea level (newtons).
    fn excess(s: &State, v: f64) -> f64 {
        let qs = 0.5 * RHO0 * v * v * s.ac.wing.area;
        thrust(s, v) - qs * drag_coeff(s, s.mass() * G / qs, v / sound_speed(0.0))
    }
    fn full_power(ac: &'static Aircraft) -> State {
        State { throttle: 1.0, ..State::new(ac) }
    }
    fn in_band(what: &str, ac: &Aircraft, v: f64, lo: f64, hi: f64) {
        assert!(v >= lo && v <= hi, "{}: {what} {v:.0} outside {lo}..{hi}", ac.id);
    }

    /// The spec's performance bands, sea level, standard day, full internal fuel.
    #[test]
    fn performance_matches_the_real_aircraft() {
        // (aircraft, clean stall kt, landing stall kt, rotate kt, top speed kt, climb ft/min, roll deg/s)
        let bands: [(&'static Aircraft, (f64, f64), Option<(f64, f64)>, (f64, f64), (f64, f64), (f64, f64), (f64, f64)); 5] = [
            (&F16, (125.0, 150.0), None, (135.0, 160.0), (750.0, 800.0), (40_000.0, 70_000.0), (240.0, 300.0)),
            (&F18, (120.0, 145.0), Some((105.0, 125.0)), (128.0, 150.0), (700.0, 750.0), (35_000.0, 60_000.0), (180.0, 240.0)),
            (&F18F, (125.0, 150.0), Some((110.0, 130.0)), (132.0, 155.0), (650.0, 730.0), (30_000.0, 55_000.0), (150.0, 220.0)),
            (&C172, (48.0, 56.0), Some((42.0, 50.0)), (50.0, 60.0), (120.0, 130.0), (650.0, 800.0), (50.0, 80.0)),
            (&DA40, (52.0, 60.0), Some((46.0, 54.0)), (55.0, 64.0), (145.0, 155.0), (950.0, 1150.0), (60.0, 90.0)),
        ];
        for (ac, clean, landing, rotate, top, climb, roll) in bands {
            in_band("clean stall", ac, stall_speed(&State::new(ac)) * KT, clean.0, clean.1);
            if let Some((lo, hi)) = landing {
                in_band("landing stall", ac, stall_speed(&with_flaps(ac, ac.flaps.settings.len() - 1, true)) * KT, lo, hi);
            }
            in_band("rotate", ac, rotate_speed(&with_flaps(ac, ac.flaps.takeoff, true)) * KT, rotate.0, rotate.1);

            let s = full_power(ac);
            let speeds: Vec<f64> = (40..2400).map(|i| i as f64 * 0.25).collect();
            let vmax = speeds.iter().copied().filter(|&v| excess(&s, v) >= 0.0).fold(0.0, f64::max);
            in_band("top speed", ac, vmax * KT, top.0, top.1);
            let roc = speeds.iter().copied().filter(|&v| v > stall_speed(&s) * 1.2).map(|v| excess(&s, v) * v / (s.mass() * G)).fold(0.0, f64::max);
            in_band("climb", ac, roc * FPM, climb.0, climb.1);

            // full aileron above the reference speed, flown
            let mut s = level(ac, ac.handling.ref_speed * 1.3, 300.0);
            let mut peak = 0.0f64;
            let dt = 1.0 / 60.0;
            let input = Input { roll: 1.0, ..Default::default() };
            for _ in 0..90 {
                step_systems(&mut s, &input, dt);
                step_air(&mut s, dt);
                peak = peak.max(s.w.z);
            }
            in_band("roll rate", ac, peak.to_degrees(), roll.0, roll.1);
        }
    }

    #[test]
    fn lift_curve() {
        let ac = &F18;
        assert!((lift_coeff(ac, 0.0, 0.0, 0.0) - 0.05).abs() < 1e-12);
        assert!((lift_coeff(ac, 0.1, 0.0, 0.0) - 0.45).abs() < 1e-12);
        let stall = (1.40 - 0.05) / 4.0;
        assert!((lift_coeff(ac, stall, 0.0, 0.0) - 1.40).abs() < 1e-9);
        assert!(lift_coeff(ac, stall + 0.2, 0.0, 0.0) < 1.40, "lift falls past the stall");
        assert!(lift_coeff(ac, -0.1, 0.0, 0.0) < 0.0);
        assert!(lift_coeff(ac, 0.1, 0.3, 0.3) > lift_coeff(ac, 0.1, 0.0, 0.0), "flaps add lift");
    }

    #[test]
    fn atmosphere_and_engines() {
        assert!((density(0.0) - RHO0).abs() < 1e-9);
        assert!((density(11_000.0) - 0.3639).abs() < 0.002, "{}", density(11_000.0));
        assert!((sound_speed(0.0) - 340.3).abs() < 0.5);
        for ac in ALL {
            let mut s = full_power(ac);
            let low = thrust(&s, 60.0);
            s.alt = 6000.0;
            assert!(thrust(&s, 60.0) < low * 0.8, "{}: thrust lapses with height", ac.id);
        }
        let s = full_power(&C172);
        assert!(thrust(&s, 70.0) < thrust(&s, 30.0) * 0.7, "prop thrust falls with speed");
        let s = full_power(&F18);
        let mil = State { throttle: 0.9, ..s.clone() };
        assert!(thrust(&s, 100.0) > thrust(&mil, 100.0) * 1.5, "afterburner adds thrust");
        assert!(fuel_flow(&s) > fuel_flow(&mil) * 2.0, "and burns much more fuel");
        let dry = State { fuel: 0.0, ..s };
        assert_eq!(thrust(&dry, 100.0), 0.0);
    }

    #[test]
    fn fuel_burns_and_the_aircraft_gets_lighter() {
        let mut s = level(&C172, 55.0, 1000.0);
        let (m0, f0) = (s.mass(), s.fuel);
        run(&mut s, Input::default(), 60.0);
        assert!(s.fuel < f0 && s.mass() < m0);
        // a C172 at cruise power burns very roughly 25-40 kg an hour
        let per_hour = (f0 - s.fuel) * 60.0 / s.throttle.max(0.01);
        assert!(per_hour > 5.0 && per_hour < 60.0, "{per_hour}");
    }

    #[test]
    fn hands_off_cruise_is_stable() {
        for ac in ALL {
            let v = if ac.class == Class::Jet { 160.0 } else { ac.handling.trim_kt / KT };
            let mut s = level(ac, v, 1500.0);
            let start_alt = s.alt;
            run(&mut s, Input::default(), 20.0);
            assert!(s.speed.is_finite() && s.speed > stall_speed(&s), "{}: speed {}", ac.id, s.speed);
            assert!((s.alt - start_alt).abs() < 600.0, "{}: alt {}", ac.id, s.alt - start_alt);
            assert!(s.roll.abs() < 0.2, "{}", ac.id);
        }
    }

    #[test]
    fn pull_climbs_and_roll_banks() {
        for ac in ALL {
            let v = if ac.class == Class::Jet { 180.0 } else { ac.handling.trim_kt / KT };
            let mut s = level(ac, v, 2000.0);
            run(&mut s, Input { pitch: 1.0, ..Default::default() }, 1.5);
            assert!(s.pitch > 0.1, "{}: pitch {}", ac.id, s.pitch);
            // long enough to bank, short enough not to roll past 180°
            let secs = if ac.class == Class::Jet { 0.5 } else { 1.0 };
            let mut s = level(ac, v, 2000.0);
            run(&mut s, Input { roll: 1.0, ..Default::default() }, secs);
            assert!(s.roll > 0.3, "{}: roll {}", ac.id, s.roll);
        }
    }

    /// Bank 60° and let go: the jet's turn compensation holds the height, the light aircraft sinks.
    #[test]
    fn jets_hold_height_in_a_bank_props_do_not() {
        for (ac, v) in [(&F18, 180.0), (&C172, 50.0)] {
            let mut s = level(ac, v, 2000.0);
            let a = s.pitch;
            set_attitude(&mut s, 0.0, a, 60f64.to_radians());
            s.throttle = throttle_for(&s, v, 0.0) * 1.3;
            let start = s.alt;
            run(&mut s, Input::default(), 8.0);
            if ac.class == Class::Jet {
                assert!((s.alt - start).abs() < 120.0, "jet lost {} m in the bank", start - s.alt);
            } else {
                assert!(s.alt < start - 30.0, "prop held its height ({} m) without back pressure", s.alt - start);
            }
        }
    }

    #[test]
    fn prop_nose_drops_near_the_stall() {
        let mut s = level(&C172, 30.0, 1500.0);
        let a = stall_alpha(&s) - 0.01;
        set_attitude(&mut s, 0.0, a, 0.0);
        s.v = DVec3::NEG_Z * 30.0;
        s.throttle = 0.0;
        run(&mut s, Input::default(), 4.0);
        assert!(s.pitch < 0.05, "pitch {}", s.pitch);
        assert!(s.alpha < stall_alpha(&s), "alpha {}", s.alpha);
    }

    #[test]
    fn prop_stalls_if_you_keep_pulling_jet_does_not() {
        let mut s = level(&C172, 40.0, 1500.0);
        s.throttle = 0.0;
        let dt = 1.0 / 60.0;
        let mut worst = 0.0f64;
        for _ in 0..(6.0 / dt) as usize {
            step_systems(&mut s, &Input { pitch: 1.0, ..Default::default() }, dt);
            step_air(&mut s, dt);
            s.alt += s.v.y * dt;
            worst = worst.max(s.alpha);
        }
        assert!(worst > stall_alpha(&s), "the C172 never stalled: {worst}");

        let mut s = level(&F18, 120.0, 3000.0);
        let mut worst = 0.0f64;
        for _ in 0..(6.0 / dt) as usize {
            step_systems(&mut s, &Input { pitch: 1.0, ..Default::default() }, dt);
            step_air(&mut s, dt);
            s.alt += s.v.y * dt;
            worst = worst.max(s.alpha);
        }
        assert!(worst < F18.limits.alpha_max + 0.05, "the Hornet passed its alpha limit: {}", worst.to_degrees());
    }

    #[test]
    fn attitude_round_trip() {
        let mut s = State::default();
        set_attitude(&mut s, 0.7, 0.2, -0.3);
        sync_angles(&mut s);
        assert!((s.yaw - 0.7).abs() < 1e-9 && (s.pitch - 0.2).abs() < 1e-9 && (s.roll + 0.3).abs() < 1e-9);
        // yaw 0 flies north (-Z); positive yaw turns the nose left (towards -X), as in three.js
        set_attitude(&mut s, 0.0, 0.0, 0.0);
        assert!((s.q * DVec3::NEG_Z - DVec3::NEG_Z).length() < 1e-12);
        set_attitude(&mut s, 0.5, 0.0, 0.0);
        assert!((s.q * DVec3::NEG_Z).x < 0.0);
    }

    #[test]
    fn ground_roll_accelerates_rotates_and_lifts_off() {
        for ac in ALL {
            let mut s = State { throttle: 1.0, ..with_flaps(ac, ac.flaps.takeoff, true) };
            set_attitude(&mut s, 0.4, 0.0, 0.0);
            to_ground(&mut s);
            let dt = 1.0 / 60.0;
            let mut lifted = false;
            for _ in 0..(60.0 / dt) as usize {
                step_systems(&mut s, &Input::default(), dt);
                let lift = step_ground(&mut s, dt, true, false);
                s.elev = if s.speed > rotate_speed(&s) { 1.0 } else { 0.0 };
                if lift > G * 1.02 && s.elev > 0.0 {
                    lifted = true;
                    break;
                }
            }
            assert!(lifted, "{}: speed {} pitch {}", ac.id, s.speed * KT, s.pitch);
            assert!((s.yaw - 0.4).abs() < 1e-9, "no steering input, so the heading holds");
            to_air(&mut s);
            assert!(!s.on_ground && s.v.length() > rotate_speed(&s) * 0.9, "{}", ac.id);
        }
    }

    #[test]
    fn brakes_stop_the_roll() {
        for ac in ALL {
            let mut s = with_flaps(ac, 0, true);
            to_ground(&mut s);
            s.speed = rotate_speed(&s);
            let dt = 1.0 / 60.0;
            for _ in 0..(30.0 / dt) as usize {
                step_ground(&mut s, dt, true, true);
            }
            assert_eq!(s.speed, 0.0, "{}", ac.id);
        }
    }

    #[test]
    fn fixed_gear_stays_down_and_hookless_aircraft_have_no_hook() {
        let mut s = State::new(&DA40);
        assert!(s.gear && s.gear_pos == 1.0);
        s.gear = false;
        s.hook = true;
        step_systems(&mut s, &Input::default(), 0.1);
        assert!(s.gear && s.gear_pos == 1.0 && !s.hook && s.hook_pos == 0.0);
    }

    #[test]
    fn hornet_flaps_blow_back_above_250_kt() {
        let mut s = level(&F18, 200.0, 1000.0);
        s.flap_sel = 2;
        step_systems(&mut s, &Input::default(), 0.1);
        assert!(s.flap_sched);
        let mut s = level(&C172, 60.0, 1000.0);
        s.flap_sel = 3;
        step_systems(&mut s, &Input::default(), 1.0);
        assert!(!s.flap_sched && s.tef > 0.0, "light aircraft flaps don't blow back");
    }

    #[test]
    fn approach_throttle_holds_the_glide_path() {
        for ac in ALL {
            let mut s = with_flaps(ac, ac.flaps.settings.len() - 1, true);
            s.alt = 300.0;
            let v = ac.approach_kt / KT;
            let thr = throttle_for(&s, v, -3f64.to_radians());
            assert!(thr > 0.0 && thr < 1.0, "{}: {thr}", ac.id);
        }
    }
}

#[cfg(test)]
mod takeoff {
    use super::*;
    use crate::aircraft::{F16, F18, F18F};

    struct Flight {
        /// Lift-off speed (kt) and time, if it flew.
        lof: Option<(f64, f64)>,
        /// Times it sank back onto the runway after lift-off.
        retouch: usize,
        alt: f64,
    }

    /// The take-off as sim.rs runs it: military power in the take-off configuration, back stick for `hold`
    /// seconds once past `pull_kt`, then hands off; it flies when the wing carries the weight, and goes back
    /// on its wheels if it sinks to the runway.
    fn takeoff(ac: &'static Aircraft, pull_kt: f64, hold: f64, secs: f64) -> Flight {
        let mut s = State { throttle: 0.9, ..State::new(ac) };
        (s.gear, s.gear_pos) = (true, 1.0);
        snap_flaps(&mut s, ac.flaps.takeoff);
        to_ground(&mut s);
        let dt = 1.0 / 60.0;
        let (mut t, mut pulled, mut f) = (0.0, None::<f64>, Flight { lof: None, retouch: 0, alt: 0.0 });
        while t < secs {
            if pulled.is_none() && s.speed * KT >= pull_kt {
                pulled = Some(t);
            }
            let stick = if pulled.is_some_and(|t0| t - t0 < hold) { 1.0 } else { 0.0 };
            step_systems(&mut s, &Input { pitch: stick, ..Default::default() }, dt);
            if s.on_ground {
                if step_ground(&mut s, dt, true, false) > G * 1.02 {
                    f.lof.get_or_insert((s.speed * KT, t));
                    to_air(&mut s);
                }
            } else {
                (s.alt, s.agl) = (f.alt, f.alt);
                step_air(&mut s, dt);
                f.alt += s.v.y * dt;
                if f.alt < 0.0 {
                    f.alt = 0.0;
                    to_ground(&mut s);
                    f.retouch += 1;
                }
            }
            t += dt;
        }
        f
    }

    #[test]
    fn a_short_pull_rotates_and_the_jet_flies_off_hands_off() {
        for ac in [&F18, &F18F, &F16] {
            for pull in [140.0, 160.0, 180.0] {
                let f = takeoff(ac, pull, 0.5, 40.0);
                assert!(f.lof.is_some(), "{} pulled at {pull} kt never left the runway", ac.id);
                assert_eq!(f.retouch, 0, "{} sank back onto the runway", ac.id);
                assert!(f.alt > 50.0, "{} pulled at {pull} kt is only {:.0} m up", ac.id, f.alt);
            }
        }
    }

    #[test]
    fn half_flaps_lift_a_hornet_off_near_140_kt() {
        for ac in [&F18, &F18F] {
            assert_eq!(ac.flaps.settings[ac.flaps.takeoff].name, "HALF");
            let (kt, _) = takeoff(ac, 135.0, 2.0, 30.0).lof.expect("it flies");
            assert!(kt < 155.0, "{}: lifted off at {kt:.0} kt", ac.id);
        }
    }

    #[test]
    fn the_nose_stays_up_without_the_stick_and_settles_after_landing() {
        let mut s = State { throttle: 0.9, ..with_flaps_down(&F18F) };
        s.speed = 120.0 / KT;
        s.pitch = 0.1;
        step_systems(&mut s, &Input::default(), 0.1);
        step_ground(&mut s, 0.1, true, false);
        assert!((s.pitch - 0.1).abs() < 1e-9, "accelerating, hands off: the nose holds");
        s.throttle = 0.0;
        for _ in 0..30 {
            step_ground(&mut s, 0.1, true, true);
        }
        assert!(s.pitch < 0.1, "braking with the stick neutral, it comes down");
        s.speed = 30.0;
        s.pitch = 0.1;
        step_ground(&mut s, 0.5, true, false);
        assert!(s.pitch < 0.1, "too slow for the tail to hold it");
    }

    fn with_flaps_down(ac: &'static Aircraft) -> State {
        let mut s = State::new(ac);
        (s.gear, s.gear_pos) = (true, 1.0);
        snap_flaps(&mut s, ac.flaps.takeoff);
        to_ground(&mut s);
        s
    }

    #[test]
    fn ground_effect_helps_only_near_the_ground() {
        let mut s = State::new(&F18F);
        s.agl = 0.0;
        let (lift, induced) = ground_effect(&s);
        assert!(lift > 1.0 && induced < 0.9, "{lift} {induced}");
        s.agl = 5.0;
        let (lift5, induced5) = ground_effect(&s);
        assert!(lift5 < lift && induced5 > induced, "fades with height");
        s.agl = 100.0;
        assert_eq!(ground_effect(&s), (1.0, 1.0));
        assert_eq!(ground_effect(&State::new(&F18F)), (1.0, 1.0), "a new state is well clear of the ground");
    }
}
