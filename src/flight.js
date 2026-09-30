// Flight model: full 3-D attitude (quaternion) with angle-of-attack lift, drag, sideslip and
// fly-by-wire style rate control, plus a separate ground-roll model. Units: metres, seconds, radians.
import * as THREE from 'three';

export const G = 9.81;
export const VR = 57;                         // rotation speed on the runway
export const ALPHA_STALL = 15 * Math.PI / 180;
const ALPHA_MAX = 24 * Math.PI / 180;         // fly-by-wire angle-of-attack limit
const CL_SLOPE = 5.0, K_LIFT = 0.004;         // lift accel = K_LIFT * V² * CL
const CD0 = 0.00045, CD_GEAR = 0.00016, CD_HOOK = 0.00001, CD_FLAP = 0.00014, K_IND = 0.00055, K_SIDE = 0.0012;
const G_MAX = 9, G_MIN = -3;
const N_TURN_MAX = 2.5;                       // most g the fly-by-wire adds on its own to hold a banked turn

const _f = new THREE.Vector3(), _u = new THREE.Vector3(), _r = new THREE.Vector3(), _vh = new THREE.Vector3();
const _acc = new THREE.Vector3(), _ld = new THREE.Vector3(), _w = new THREE.Vector3();
const _dq = new THREE.Quaternion(), _e = new THREE.Euler();

/**
 * Lift coefficient at angle of attack `a`. Trailing-edge flaps add lift at every angle (`dCL`); leading-edge
 * flaps delay the stall (`dStall`, radians).
 */
export function liftCoeff(a, dCL = 0, dStall = 0) {
  const s = Math.sign(a), m = Math.abs(a), stall = ALPHA_STALL + dStall;
  if (m <= stall) return CL_SLOPE * a + dCL;
  return s * Math.max(0.6, CL_SLOPE * stall - (m - stall) * 3.2) + dCL;   // post-stall lift loss
}

/* ---------- flaps, F/A-18 style: a three-position switch, AUTO / HALF / FULL ---------- */
export const FLAP_NAMES = ['AUTO', 'HALF', 'FULL'];
const TEF_SET = [0, 30, 45];                       // trailing-edge flap, degrees, for HALF and FULL
const FLAP_BLOWBACK = 250 / 1.944;                 // above 250 kt, HALF and FULL fall back to the AUTO schedule
const flapLift = S => S.tef * 0.0075;              // FULL adds ~0.34 to CL
const flapStall = S => S.lef / 25 * 3 * Math.PI / 180;   // fully drooped leading edge buys ~3° of stall margin
/** Rotation speed on the runway: flaps let the jet fly sooner. */
export const rotateSpeed = S => VR - S.tef * 0.22;
const density = alt => Math.exp(-Math.max(0, alt) / 9500);

/** Engine thrust as acceleration; the last 10% of throttle is afterburner. */
export function thrustAcc(throttle, alt) {
  return (throttle * 10.5 + Math.max(0, (throttle - 0.9) / 0.1) * 7.5) * (0.35 + 0.65 * density(alt));
}

/** Ease control surfaces, throttle, gear and hook toward their commands. */
export function stepSystems(S, input, dt) {
  const ease = (cur, tgt, rate) => cur + Math.max(-rate * dt, Math.min(rate * dt, tgt - cur));
  S.elev = ease(S.elev, input.pitch, 6);
  S.ail = ease(S.ail, input.roll, 7);
  S.rud = ease(S.rud, input.yaw, 5);
  S.throttle = Math.max(0, Math.min(1, S.throttle + input.throttle * 0.6 * dt));
  S.gearPos = ease(S.gearPos, S.gear ? 1 : 0, 1 / 2.2);         // ~2 s transit
  S.hookPos = ease(S.hookPos, S.hook ? 1 : 0, 1 / 0.8);
  // AUTO schedules both flaps with angle of attack at low speed; HALF / FULL set the trailing edge, unless
  // we're too fast, when they blow back to the AUTO schedule (the FLAP SCHED caution)
  const aDeg = Math.max(0, (S.onGround ? 0 : S.alpha) * 180 / Math.PI), slow = S.speed < FLAP_BLOWBACK;
  S.flapSched = S.flapSel > 0 && !slow;
  const tefAuto = slow ? Math.min(8, Math.max(0, (aDeg - 2) * 1.2)) : 0;
  const tef = S.flapSel > 0 && slow ? TEF_SET[S.flapSel] : tefAuto;
  const lef = Math.min(25, Math.max(S.flapSel > 0 && slow ? 12 : 0, (aDeg - 3) * 1.5));
  S.tef = ease(S.tef, tef, 15); S.lef = ease(S.lef, lef, 20);
}

/** Derive yaw / pitch / roll (for HUD, guidance and camera) from the attitude quaternion. */
export function syncAngles(S) {
  _e.setFromQuaternion(S.q, 'YXZ');
  S.pitch = _e.x; S.yaw = _e.y; S.roll = -_e.z;
}
export function setAttitude(S, yaw, pitch, roll = 0) {
  _e.set(pitch, yaw, -roll, 'YXZ');
  S.q.setFromEuler(_e);
  S.pitch = pitch; S.yaw = yaw; S.roll = roll;
}

/** One airborne step: aerodynamics, thrust, gravity and attitude dynamics. */
export function stepAir(S, dt) {
  _f.set(0, 0, -1).applyQuaternion(S.q);
  _u.set(0, 1, 0).applyQuaternion(S.q);
  _r.set(1, 0, 0).applyQuaternion(S.q);
  const V = Math.max(0.5, S.v.length()), rho = density(S.alt), qd = V * V * rho;
  const vf = S.v.dot(_f), vu = S.v.dot(_u), vr = S.v.dot(_r);
  const alpha = Math.atan2(-vu, vf), beta = Math.atan2(vr, Math.max(1, vf));
  const CL = liftCoeff(alpha, flapLift(S), flapStall(S));
  let lift = K_LIFT * qd * CL;
  lift = Math.max(G_MIN * G, Math.min(G_MAX * G, lift));
  const CLe = lift / (K_LIFT * qd);                    // lift actually produced, for induced drag
  _vh.copy(S.v).divideScalar(V);
  _ld.copy(_u).addScaledVector(_vh, -_u.dot(_vh));
  if (_ld.lengthSq() < 1e-6) _ld.copy(_u); else _ld.normalize();
  const drag = qd * (CD0 + CD_GEAR * S.gearPos + CD_HOOK * S.hookPos + CD_FLAP * S.tef / 45 + K_IND * CLe * CLe);
  const thrust = thrustAcc(S.throttle, S.alt);
  _acc.set(0, -G, 0)
    .addScaledVector(_f, thrust)
    .addScaledVector(_ld, lift)
    .addScaledVector(_vh, -drag)
    .addScaledVector(_r, -K_SIDE * qd * Math.sin(beta));
  S.gload = (_acc.dot(_u) + G * _u.y) / G;          // specific force along the jet's vertical axis
  S.v.addScaledVector(_acc, dt);
  S.x += S.v.x * dt; S.alt += S.v.y * dt; S.z += S.v.z * dt;
  S.alpha = alpha; S.beta = beta;

  // attitude: control authority grows with airspeed
  const eff = Math.max(0.12, Math.min(1.5, V / 85)) * (0.4 + 0.6 * rho);
  let pT = S.elev * 0.95 * eff;                       // pitch rate (nose up +)
  let rT = S.ail * 3.8 * eff + S.rud * 0.07 * eff;    // roll rate (right wing down +)
  let yT = S.rud * 0.4 * eff + beta * 2.2 * eff;      // yaw rate (nose right +), weathercock into the airflow
  pT += turnComp(S, V, qd, lift, alpha);
  if (pT > 0 && alpha > ALPHA_MAX - 0.08) pT *= Math.max(0, (ALPHA_MAX - alpha) / 0.08);
  if (pT < 0 && alpha < -0.2) pT *= Math.max(0, (alpha + 0.3) / 0.1);
  if (pT > 0 && S.gload > G_MAX - 0.8) pT *= Math.max(0, (G_MAX - S.gload) / 0.8);
  if (Math.abs(alpha) > ALPHA_STALL) pT -= Math.sign(alpha) * (Math.abs(alpha) - ALPHA_STALL) * 3.5;   // nose drops in a stall
  if (eff < 0.6) pT -= alpha * (0.6 - eff) * 2.5;                                                      // slow: nose falls to the flight path
  S.w.x += (pT - S.w.x) * Math.min(1, dt * 7);
  S.w.y += (yT - S.w.y) * Math.min(1, dt * 4);
  S.w.z += (rT - S.w.z) * Math.min(1, dt * 9);
  // body rotation: pitch about +x, yaw about -y, roll about -z
  _w.set(S.w.x, -S.w.y, -S.w.z);
  const ang = _w.length() * dt;
  if (ang > 1e-9) { _dq.setFromAxisAngle(_w.normalize(), ang); S.q.multiply(_dq).normalize(); }
  syncAngles(S);
  S.speed = S.v.length(); S.vs = S.v.y;
}

/**
 * Bank-coupled pitch (fly-by-wire turn compensation): in a bank the jet pulls on its own for the
 * load factor that holds the flight path, n = cos(climb) / cos(bank), capped at N_TURN_MAX so a
 * steep bank still sinks. It never pulls past the stall, and it fades out while the stick is
 * deflected, so a held pull still flies exactly as the plain rate command.
 */
function turnComp(S, V, qd, lift, alpha) {
  const bank = Math.abs(S.roll);
  const w = Math.min(1, Math.max(0, (bank - 0.09) / 0.35)) * Math.min(1, Math.max(0, (1.92 - bank) / 0.35));
  if (w <= 0) return 0;
  const cosGam = Math.sqrt(Math.max(0, 1 - (S.v.y / V) ** 2));
  const nCmd = Math.min(N_TURN_MAX, cosGam / Math.max(0.05, Math.cos(bank)));
  const qPath = _acc.dot(_ld) / V;                                    // flight path's pitch-plane turn rate
  let corr = 3 * (nCmd * G - lift) / (K_LIFT * qd * CL_SLOPE);        // close the alpha gap in ~1/3 s
  corr = Math.max(-0.5, Math.min(0.5, corr));
  if (corr > 0) corr *= Math.min(1, Math.max(0, (ALPHA_STALL - 0.035 - alpha) / 0.05));
  return w * Math.max(0, 1 - Math.abs(S.elev) / 0.3) * (qPath + corr);
}

/** Leave the ground: carry the rolling speed and attitude into the 3-D state. */
export function toAir(S) {
  setAttitude(S, S.yaw, S.pitch, 0);
  _f.set(-Math.sin(S.yaw), 0, -Math.cos(S.yaw));
  S.v.copy(_f).multiplyScalar(S.speed);
  S.v.y = Math.max(S.v.y, S.vs || 0);
  S.w.set(0, 0, 0);
}

/** Settle onto the wheels: keep heading, drop roll, carry forward speed. */
export function toGround(S) {
  syncAngles(S);
  const fx = -Math.sin(S.yaw), fz = -Math.cos(S.yaw);
  S.speed = Math.max(0, S.v.x * fx + S.v.z * fz);
  S.pitch = Math.max(0, S.pitch); S.roll = 0;
  S.v.set(0, 0, 0); S.w.set(0, 0, 0);
  setAttitude(S, S.yaw, S.pitch, 0);
}

/**
 * One ground step. `extra` is additional forward acceleration (catapult, -arresting gear); returns the
 * lift acceleration so the caller can decide on lift-off.
 */
export function stepGround(S, dt, { paved, brake, extra = 0, lockSteer = false, holdPitch = null }) {
  const V = S.speed, thrust = thrustAcc(S.throttle, S.alt);
  const rolling = paved ? 0.25 + 0.04 * V : 2.5 + 0.1 * V;
  const drag = V * V * (CD0 + CD_GEAR * S.gearPos + CD_FLAP * S.tef / 45);
  S.speed = Math.max(0, V + (thrust - drag - rolling - (brake ? 6 : 0) + extra) * dt);
  if (!lockSteer) {
    const steer = Math.max(-1, Math.min(1, S.rud + S.ail * 0.5));
    S.yaw -= steer * 0.65 * Math.min(1, V / 4) / (1 + V / 22) * dt;
  }
  if (holdPitch !== null) S.pitch += (holdPitch - S.pitch) * Math.min(1, dt * 3);
  else if (V > rotateSpeed(S) * 0.85 && S.elev > 0) S.pitch = Math.min(S.pitch + 0.32 * S.elev * dt, 13 * Math.PI / 180);
  else S.pitch = Math.max(0, S.pitch - 0.25 * dt);
  S.roll = 0; S.vs = 0; S.alpha = S.pitch; S.gload = 1;
  setAttitude(S, S.yaw, S.pitch, 0);
  const h = S.speed * Math.cos(S.pitch);
  S.x += -Math.sin(S.yaw) * h * dt; S.z += -Math.cos(S.yaw) * h * dt;
  return K_LIFT * S.speed * S.speed * density(S.alt) * liftCoeff(S.pitch, flapLift(S), flapStall(S));
}
