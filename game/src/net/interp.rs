//! Smoothing another pilot's aircraft: snaps arrive ~20 times a second with jitter and the odd loss, so we draw
//! each aircraft a little in the past (`DELAY`), between the two snaps either side of that moment, along a
//! Hermite curve through their positions and velocities. If the stream stalls we carry on along the last velocity
//! for up to `MAX_EXTRAPOLATE`, then hold.

use std::collections::VecDeque;

use bevy::math::{DQuat, DVec3};

use super::proto::Snap;
use crate::craft::Anim;

/// How far behind the newest snap we draw: a little over two send intervals.
pub const DELAY: f64 = 0.12;
pub const MAX_EXTRAPOLATE: f64 = 0.5;
const KEEP: usize = 32;

#[derive(Default)]
pub struct Track {
    snaps: VecDeque<Snap>,
    /// local clock - sender clock, as low as it has been (the least-delayed datagram), drifting up slowly so
    /// clock skew and route changes don't leave it stuck.
    offset: Option<f64>,
    /// Local time the newest datagram arrived.
    heard: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Sample {
    pub pos: DVec3,
    pub q: DQuat,
    pub vel: DVec3,
    pub anim: Anim,
    pub flags: u8,
    pub aircraft: u8,
}

fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

fn lerp_anim(a: &Anim, b: &Anim, t: f32) -> Anim {
    Anim {
        elev: lerp(a.elev, b.elev, t),
        ail: lerp(a.ail, b.ail, t),
        rud: lerp(a.rud, b.rud, t),
        flap_deg: lerp(a.flap_deg, b.flap_deg, t),
        gear: lerp(a.gear, b.gear, t),
        hook: lerp(a.hook, b.hook, t),
        thrust: lerp(a.thrust, b.thrust, t),
        burner: lerp(a.burner, b.burner, t),
    }
}

/// Cubic Hermite between p0 (velocity v0) and p1 (v1) over `dt` seconds, at fraction `s`.
fn hermite(p0: DVec3, v0: DVec3, p1: DVec3, v1: DVec3, dt: f64, s: f64) -> DVec3 {
    let (s2, s3) = (s * s, s * s * s);
    let h00 = 2.0 * s3 - 3.0 * s2 + 1.0;
    let h10 = s3 - 2.0 * s2 + s;
    let h01 = -2.0 * s3 + 3.0 * s2;
    let h11 = s3 - s2;
    p0 * h00 + v0 * (h10 * dt) + p1 * h01 + v1 * (h11 * dt)
}

impl Track {
    pub fn push(&mut self, s: Snap, now: f64) {
        self.heard = now;
        let o = now - s.t;
        self.offset = Some(match self.offset {
            Some(prev) if o >= prev => prev + (o - prev).min(1.0) * 0.02,
            _ => o,
        });
        // the sender restarted its clock (rejoined): start over
        if self.snaps.back().is_some_and(|b| s.t < b.t - 5.0) {
            self.snaps.clear();
            self.offset = Some(o);
        }
        // keep them in sender-time order; duplicates and late arrivals slot in or drop
        let at = self.snaps.iter().rposition(|x| x.t <= s.t).map_or(0, |i| i + 1);
        if at > 0 && self.snaps[at - 1].t == s.t {
            return;
        }
        self.snaps.insert(at, s);
        while self.snaps.len() > KEEP {
            self.snaps.pop_front();
        }
    }

    /// Seconds since anything arrived.
    pub fn age(&self, now: f64) -> f64 {
        now - self.heard
    }

    pub fn latest(&self) -> Option<&Snap> {
        self.snaps.back()
    }

    pub fn sample(&self, now: f64) -> Option<Sample> {
        let off = self.offset?;
        let t = now - off - DELAY;
        let last = self.snaps.back()?;
        let first = self.snaps.front()?;
        let out = |pos, q, anim, s: &Snap| Sample { pos, q, vel: s.vel, anim, flags: s.flags, aircraft: s.aircraft };
        if t >= last.t {
            let dt = (t - last.t).min(MAX_EXTRAPOLATE);
            return Some(out(last.pos + last.vel * dt, last.q, last.anim, last));
        }
        if t <= first.t {
            return Some(out(first.pos, first.q, first.anim, first));
        }
        let i = self.snaps.iter().position(|x| x.t > t)?;
        let (a, b) = (&self.snaps[i - 1], &self.snaps[i]);
        let dt = b.t - a.t;
        let s = ((t - a.t) / dt).clamp(0.0, 1.0);
        // a long gap (lost datagrams) or a teleport (restart, respawn): don't sweep a curve across it
        let jump = (b.pos - a.pos).length() > 50.0 + (a.vel.length() + b.vel.length()) * dt;
        let pos = if jump { if s < 0.5 { a.pos } else { b.pos } } else { hermite(a.pos, a.vel, b.pos, b.vel, dt, s) };
        let q = if jump { if s < 0.5 { a.q } else { b.q } } else { a.q.slerp(b.q, s) };
        Some(out(pos, q, lerp_anim(&a.anim, &b.anim, s as f32), if s < 0.5 { a } else { b }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap(t: f64, x: f64, vx: f64) -> Snap {
        Snap { id: 1, seq: (t * 20.0) as u32, t, pos: DVec3::new(x, 0.0, 0.0), vel: DVec3::new(vx, 0.0, 0.0), q: DQuat::IDENTITY, anim: Anim::default(), aircraft: 0, flags: 0 }
    }

    #[test]
    fn empty_track_has_no_sample() {
        assert!(Track::default().sample(1.0).is_none());
    }

    #[test]
    fn constant_velocity_is_reproduced_exactly() {
        let mut tr = Track::default();
        // sender clock starts at 100, local at 0, constant 30 ms latency
        for i in 0..10 {
            let t = 100.0 + i as f64 * 0.05;
            tr.push(snap(t, 50.0 * (t - 100.0), 50.0), t - 100.0 + 0.03);
        }
        let now = 0.45 + 0.03;
        let s = tr.sample(now).unwrap();
        let expect = 50.0 * (0.45 - DELAY);
        assert!((s.pos.x - expect).abs() < 1e-6, "{} vs {expect}", s.pos.x);
    }

    #[test]
    fn out_of_order_and_duplicate_snaps_are_sorted() {
        let mut tr = Track::default();
        for (i, t) in [0.0, 0.1, 0.05, 0.1, 0.15].into_iter().enumerate() {
            tr.push(snap(t, t * 10.0, 10.0), t + i as f64 * 0.0);
        }
        let ts: Vec<f64> = tr.snaps.iter().map(|s| s.t).collect();
        assert_eq!(ts, [0.0, 0.05, 0.1, 0.15]);
    }

    #[test]
    fn extrapolation_is_capped() {
        let mut tr = Track::default();
        tr.push(snap(0.0, 0.0, 100.0), 0.0);
        let s = tr.sample(10.0).unwrap();
        assert!((s.pos.x - 100.0 * MAX_EXTRAPOLATE).abs() < 1e-9);
    }

    #[test]
    fn teleports_are_not_smeared() {
        let mut tr = Track::default();
        tr.push(snap(0.0, 0.0, 0.0), 0.0);
        tr.push(snap(0.05, 100_000.0, 0.0), 0.05);
        let s = tr.sample(0.05 + DELAY - 0.04).unwrap(); // 20 % of the way
        assert_eq!(s.pos.x, 0.0);
        let s = tr.sample(0.05 + DELAY - 0.01).unwrap(); // 80 %
        assert_eq!(s.pos.x, 100_000.0);
    }

    #[test]
    fn a_restarted_sender_starts_a_fresh_track() {
        let mut tr = Track::default();
        for i in 0..5 {
            tr.push(snap(500.0 + i as f64 * 0.05, 0.0, 0.0), i as f64 * 0.05);
        }
        tr.push(snap(0.0, 7.0, 0.0), 1.0);
        assert_eq!(tr.snaps.len(), 1);
        assert_eq!(tr.sample(1.0 + DELAY).unwrap().pos.x, 7.0);
    }
}
