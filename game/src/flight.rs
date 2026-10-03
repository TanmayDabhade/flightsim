//! Flight model, ported from src/flight.js: full 3-D attitude with angle-of-attack lift, drag, sideslip and
//! fly-by-wire style rate control, plus the JS ground-roll model. It works in a local flat frame (+Y up, -Z north, nose along body -Z);
//! the simulation re-expresses the state in the frame under the jet before every step.
//! Units: metres, seconds, radians.

use bevy::math::{DQuat, DVec3, EulerRot};

pub const G: f64 = 9.81;
pub const VR: f64 = 57.0;
pub const ALPHA_STALL: f64 = 15.0 * std::f64::consts::PI / 180.0;
const ALPHA_MAX: f64 = 24.0 * std::f64::consts::PI / 180.0;
const CL_SLOPE: f64 = 5.0;
const K_LIFT: f64 = 0.004;
const CD0: f64 = 0.00045;
const CD_GEAR: f64 = 0.00016;
const CD_HOOK: f64 = 0.00001;
const CD_FLAP: f64 = 0.00014;
const K_IND: f64 = 0.00055;
const K_SIDE: f64 = 0.0012;
const G_MAX: f64 = 9.0;
const G_MIN: f64 = -3.0;
const N_TURN_MAX: f64 = 2.5;

pub const FLAP_NAMES: [&str; 3] = ["AUTO", "HALF", "FULL"];
const TEF_SET: [f64; 3] = [0.0, 30.0, 45.0];
const FLAP_BLOWBACK: f64 = 250.0 / 1.944;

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
    pub gear: bool,
    pub gear_pos: f64,
    pub hook: bool,
    pub hook_pos: f64,
    pub flap_sel: usize,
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
    /// The last step's total acceleration (turn compensation reads it, like the JS module-level vector).
    acc: DVec3,
}

impl Default for State {
    fn default() -> Self {
        Self {
            v: DVec3::ZERO,
            q: DQuat::IDENTITY,
            w: DVec3::ZERO,
            alt: 0.0,
            elev: 0.0,
            ail: 0.0,
            rud: 0.0,
            throttle: 0.0,
            gear: false,
            gear_pos: 0.0,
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
            acc: DVec3::ZERO,
        }
    }
}

/// Lift coefficient at angle of attack `a`; flaps add `d_cl` everywhere and delay the stall by `d_stall`.
pub fn lift_coeff(a: f64, d_cl: f64, d_stall: f64) -> f64 {
    let (s, m, stall) = (a.signum(), a.abs(), ALPHA_STALL + d_stall);
    if m <= stall {
        return CL_SLOPE * a + d_cl;
    }
    s * (CL_SLOPE * stall - (m - stall) * 3.2).max(0.6) + d_cl
}

fn flap_lift(s: &State) -> f64 {
    s.tef * 0.0075
}
fn flap_stall(s: &State) -> f64 {
    s.lef / 25.0 * 3.0 * std::f64::consts::PI / 180.0
}
pub fn rotate_speed(s: &State) -> f64 {
    VR - s.tef * 0.22
}
pub fn density(alt: f64) -> f64 {
    (-alt.max(0.0) / 9500.0).exp()
}

/// Engine thrust as acceleration; the last 10% of throttle is afterburner.
pub fn thrust_acc(throttle: f64, alt: f64) -> f64 {
    (throttle * 10.5 + ((throttle - 0.9) / 0.1).max(0.0) * 7.5) * (0.35 + 0.65 * density(alt))
}

/// Ease control surfaces, throttle, gear and hook toward their commands.
pub fn step_systems(s: &mut State, input: &Input, dt: f64) {
    let ease = |cur: f64, tgt: f64, rate: f64| cur + (tgt - cur).clamp(-rate * dt, rate * dt);
    s.elev = ease(s.elev, input.pitch, 6.0);
    s.ail = ease(s.ail, input.roll, 7.0);
    s.rud = ease(s.rud, input.yaw, 5.0);
    s.throttle = (s.throttle + input.throttle * 0.6 * dt).clamp(0.0, 1.0);
    s.gear_pos = ease(s.gear_pos, if s.gear { 1.0 } else { 0.0 }, 1.0 / 2.2);
    s.hook_pos = ease(s.hook_pos, if s.hook { 1.0 } else { 0.0 }, 1.0 / 0.8);
    let a_deg = (if s.on_ground { 0.0 } else { s.alpha } * 180.0 / std::f64::consts::PI).max(0.0);
    let slow = s.speed < FLAP_BLOWBACK;
    s.flap_sched = s.flap_sel > 0 && !slow;
    let tef_auto = if slow { ((a_deg - 2.0) * 1.2).clamp(0.0, 8.0) } else { 0.0 };
    let tef = if s.flap_sel > 0 && slow { TEF_SET[s.flap_sel] } else { tef_auto };
    let lef = ((a_deg - 3.0) * 1.5).max(if s.flap_sel > 0 && slow { 12.0 } else { 0.0 }).min(25.0);
    s.tef = ease(s.tef, tef, 15.0);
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

/// One airborne step: aerodynamics, thrust, gravity and attitude dynamics. Returns nothing; the caller
/// integrates position with the updated `v` (as the JS did).
pub fn step_air(s: &mut State, dt: f64) {
    let f = s.q * DVec3::NEG_Z;
    let u = s.q * DVec3::Y;
    let r = s.q * DVec3::X;
    let vmag = s.v.length().max(0.5);
    let rho = density(s.alt);
    let qd = vmag * vmag * rho;
    let (vf, vu, vr) = (s.v.dot(f), s.v.dot(u), s.v.dot(r));
    let alpha = (-vu).atan2(vf);
    let beta = vr.atan2(vf.max(1.0));
    let cl = lift_coeff(alpha, flap_lift(s), flap_stall(s));
    let lift = (K_LIFT * qd * cl).clamp(G_MIN * G, G_MAX * G);
    let cle = lift / (K_LIFT * qd);
    let vh = s.v / vmag;
    let mut ld = u - vh * u.dot(vh);
    ld = if ld.length_squared() < 1e-6 { u } else { ld.normalize() };
    let drag = qd * (CD0 + CD_GEAR * s.gear_pos + CD_HOOK * s.hook_pos + CD_FLAP * s.tef / 45.0 + K_IND * cle * cle);
    let thrust = thrust_acc(s.throttle, s.alt);
    s.acc = DVec3::new(0.0, -G, 0.0) + f * thrust + ld * lift - vh * drag - r * (K_SIDE * qd * beta.sin());
    s.gload = (s.acc.dot(u) + G * u.y) / G;
    s.v += s.acc * dt;
    s.alpha = alpha;
    s.beta = beta;

    // attitude: control authority grows with airspeed
    let eff = (vmag / 85.0).clamp(0.12, 1.5) * (0.4 + 0.6 * rho);
    let mut pt = s.elev * 0.95 * eff;
    let rt = s.ail * 3.8 * eff + s.rud * 0.07 * eff;
    let yt = s.rud * 0.4 * eff + beta * 2.2 * eff;
    pt += turn_comp(s, vmag, qd, lift, alpha, ld);
    if pt > 0.0 && alpha > ALPHA_MAX - 0.08 {
        pt *= ((ALPHA_MAX - alpha) / 0.08).max(0.0);
    }
    if pt < 0.0 && alpha < -0.2 {
        pt *= ((alpha + 0.3) / 0.1).max(0.0);
    }
    if pt > 0.0 && s.gload > G_MAX - 0.8 {
        pt *= ((G_MAX - s.gload) / 0.8).max(0.0);
    }
    if alpha.abs() > ALPHA_STALL {
        pt -= alpha.signum() * (alpha.abs() - ALPHA_STALL) * 3.5;
    }
    if eff < 0.6 {
        pt -= alpha * (0.6 - eff) * 2.5;
    }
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

/// One ground step: thrust against drag, rolling resistance and brakes; nosewheel steering from rudder (and
/// half the roll input); rotation with back stick near rotate speed. Sets `v` to the rolling velocity and
/// returns the lift acceleration, so the caller can decide on lift-off.
pub fn step_ground(s: &mut State, dt: f64, paved: bool, brake: bool) -> f64 {
    let v = s.speed;
    let thrust = thrust_acc(s.throttle, s.alt);
    let rolling = if paved { 0.25 + 0.04 * v } else { 2.5 + 0.1 * v };
    let drag = v * v * (CD0 + CD_GEAR * s.gear_pos + CD_FLAP * s.tef / 45.0);
    s.speed = (v + (thrust - drag - rolling - if brake { 6.0 } else { 0.0 }) * dt).max(0.0);
    let steer = (s.rud + s.ail * 0.5).clamp(-1.0, 1.0);
    s.yaw -= steer * 0.65 * (v / 4.0).min(1.0) / (1.0 + v / 22.0) * dt;
    if v > rotate_speed(s) * 0.85 && s.elev > 0.0 {
        s.pitch = (s.pitch + 0.32 * s.elev * dt).min(13f64.to_radians());
    } else {
        s.pitch = (s.pitch - 0.25 * dt).max(0.0);
    }
    s.roll = 0.0;
    s.vs = 0.0;
    s.alpha = s.pitch;
    s.gload = 1.0;
    set_attitude(s, s.yaw, s.pitch, 0.0);
    s.v = DVec3::new(-s.yaw.sin(), 0.0, -s.yaw.cos()) * (s.speed * s.pitch.cos());
    K_LIFT * s.speed * s.speed * density(s.alt) * lift_coeff(s.pitch, flap_lift(s), flap_stall(s))
}

/// Bank-coupled pitch: in a bank the jet pulls on its own for the load factor that holds the flight path,
/// n = cos(climb) / cos(bank), capped at N_TURN_MAX; never past the stall, and it fades out while the stick
/// is deflected.
fn turn_comp(s: &State, vmag: f64, qd: f64, lift: f64, alpha: f64, ld: DVec3) -> f64 {
    let bank = s.roll.abs();
    let w = ((bank - 0.09) / 0.35).clamp(0.0, 1.0) * ((1.92 - bank) / 0.35).clamp(0.0, 1.0);
    if w <= 0.0 {
        return 0.0;
    }
    let cos_gam = (1.0 - (s.v.y / vmag).powi(2)).max(0.0).sqrt();
    let n_cmd = N_TURN_MAX.min(cos_gam / bank.cos().max(0.05));
    let q_path = s.acc.dot(ld) / vmag;
    let mut corr = (3.0 * (n_cmd * G - lift) / (K_LIFT * qd * CL_SLOPE)).clamp(-0.5, 0.5);
    if corr > 0.0 {
        corr *= ((ALPHA_STALL - 0.035 - alpha) / 0.05).clamp(0.0, 1.0);
    }
    w * (1.0 - s.elev.abs() / 0.3).max(0.0) * (q_path + corr)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cruise(speed: f64, alt: f64) -> State {
        let mut s = State { alt, throttle: 0.6, ..default_state() };
        set_attitude(&mut s, 0.0, 0.02, 0.0);
        s.v = s.q * DVec3::NEG_Z * speed;
        s.speed = speed;
        s
    }
    fn default_state() -> State {
        State::default()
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

    #[test]
    fn lift_curve() {
        assert_eq!(lift_coeff(0.0, 0.0, 0.0), 0.0);
        assert!((lift_coeff(0.1, 0.0, 0.0) - 0.5).abs() < 1e-12);
        assert!(lift_coeff(0.4, 0.0, 0.0) < lift_coeff(ALPHA_STALL, 0.0, 0.0));
        assert!(lift_coeff(-0.1, 0.0, 0.0) < 0.0);
    }

    #[test]
    fn hands_off_cruise_is_stable() {
        let mut s = cruise(160.0, 1500.0);
        let start_alt = s.alt;
        run(&mut s, Input::default(), 20.0);
        assert!(s.speed.is_finite() && s.speed > 60.0, "speed {}", s.speed);
        assert!((s.alt - start_alt).abs() < 1500.0, "alt {}", s.alt);
        assert!(s.roll.abs() < 0.2);
    }

    #[test]
    fn pull_climbs_and_roll_banks() {
        let mut s = cruise(180.0, 2000.0);
        run(&mut s, Input { pitch: 1.0, ..Default::default() }, 1.5);
        assert!(s.pitch > 0.15, "pitch {}", s.pitch);
        let mut s = cruise(180.0, 2000.0);
        run(&mut s, Input { roll: 1.0, ..Default::default() }, 0.5);
        assert!(s.roll > 0.3, "roll {}", s.roll);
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
        let mut s = State { throttle: 1.0, gear: true, gear_pos: 1.0, ..default_state() };
        set_attitude(&mut s, 0.4, 0.0, 0.0);
        to_ground(&mut s);
        let dt = 1.0 / 60.0;
        let mut lifted = false;
        for _ in 0..(40.0 / dt) as usize {
            let lift = step_ground(&mut s, dt, true, false);
            s.elev = if s.speed > rotate_speed(&s) { 1.0 } else { 0.0 };
            if lift > G * 1.02 && s.elev > 0.0 {
                lifted = true;
                break;
            }
        }
        assert!(lifted, "speed {} pitch {}", s.speed, s.pitch);
        assert!((s.yaw - 0.4).abs() < 1e-9, "no steering input, so the heading holds");
        to_air(&mut s);
        assert!(!s.on_ground && s.v.length() > VR * 0.8);
    }

    #[test]
    fn brakes_stop_the_roll() {
        let mut s = State { speed: 70.0, gear: true, gear_pos: 1.0, ..default_state() };
        to_ground(&mut s);
        s.speed = 70.0;
        let dt = 1.0 / 60.0;
        for _ in 0..(30.0 / dt) as usize {
            step_ground(&mut s, dt, true, true);
        }
        assert_eq!(s.speed, 0.0);
    }

    #[test]
    fn afterburner_adds_thrust() {
        assert!(thrust_acc(1.0, 0.0) > thrust_acc(0.9, 0.0) + 7.0);
        assert!(thrust_acc(1.0, 10000.0) < thrust_acc(1.0, 0.0));
    }
}
