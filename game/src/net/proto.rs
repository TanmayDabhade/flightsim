//! The wire format: small little-endian UDP datagrams, each `MAGIC`, `VERSION`, a type byte and a body. Nothing
//! here touches Bevy or sockets, so the relay (headless server) and the game share it and it tests on its own.
//!
//! Flow: a client sends `Hello` until it gets `Welcome` (its peer id); from then on it sends `State` about 20
//! times a second and the relay forwards every pilot's `State` to everyone else, plus a `Roster` (who is on) once
//! a second. `Bye` is a polite leave; silence for `TIMEOUT` seconds is an impolite one.

use bevy::math::{DQuat, DVec3};

use crate::craft::Anim;

pub const MAGIC: [u8; 2] = *b"CI";
pub const VERSION: u8 = 2;
pub const DEFAULT_PORT: u16 = 47_800;
/// Seconds without a datagram before a peer (or the relay, seen from a client) is dropped.
pub const TIMEOUT: f64 = 6.0;
pub const MAX_NAME: usize = 24;
pub const MAX_CHAT: usize = 120;
/// Everything fits well under a typical 1200-byte safe MTU.
pub const MAX_DATAGRAM: usize = 1200;
pub const MAX_PEERS: usize = 32;

/// One pilot's aircraft at one instant, as the sender saw it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub id: u16,
    pub seq: u32,
    /// Sender's clock, seconds; only differences between one sender's snaps mean anything.
    pub t: f64,
    /// ECEF position (m), velocity (m/s), attitude (body -> ECEF).
    pub pos: DVec3,
    pub vel: DVec3,
    pub q: DQuat,
    pub anim: Anim,
    /// Index into aircraft::ALL.
    pub aircraft: u8,
    pub flags: u8,
}

pub const FLAG_CRASHED: u8 = 1;
pub const FLAG_ON_GROUND: u8 = 2;
/// In the menu or on a result card: not in the world, don't draw.
pub const FLAG_IDLE: u8 = 4;

#[derive(Clone, Debug, PartialEq)]
pub struct RosterEntry {
    pub id: u16,
    pub name: String,
    pub aircraft: u8,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Msg {
    Hello { name: String, aircraft: u8 },
    Welcome { id: u16 },
    /// The relay is full or speaks another version.
    Reject { reason: String },
    State(Snap),
    Roster(Vec<RosterEntry>),
    Chat { id: u16, text: String },
    Bye { id: u16 },
    /// A landing, for the session leaderboard: where, the score and the sink rate.
    Score { id: u16, airport: String, score: i32, fpm: i32 },
}

const T_HELLO: u8 = 1;
const T_WELCOME: u8 = 2;
const T_REJECT: u8 = 3;
const T_STATE: u8 = 4;
const T_ROSTER: u8 = 5;
const T_CHAT: u8 = 6;
const T_BYE: u8 = 7;
const T_SCORE: u8 = 8;

/// Cut to at most `max` bytes on a character boundary, dropping control characters.
pub fn clean(s: &str, max: usize) -> String {
    let mut out = String::new();
    for c in s.chars().filter(|c| !c.is_control()) {
        if out.len() + c.len_utf8() > max {
            break;
        }
        out.push(c);
    }
    out
}

struct W(Vec<u8>);

impl W {
    fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn f64(&mut self, v: f64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    fn str(&mut self, s: &str, max: usize) {
        let s = clean(s, max.min(255));
        self.u8(s.len() as u8);
        self.0.extend_from_slice(s.as_bytes());
    }
    /// A 0..1-ish value in a byte; `lo..hi` maps onto 0..255.
    fn unit(&mut self, v: f32, lo: f32, hi: f32) {
        let x = ((v - lo) / (hi - lo)).clamp(0.0, 1.0);
        self.u8((x * 255.0).round() as u8);
    }
}

struct R<'a>(&'a [u8]);

impl R<'_> {
    fn take(&mut self, n: usize) -> Option<&[u8]> {
        if self.0.len() < n {
            return None;
        }
        let (a, b) = self.0.split_at(n);
        self.0 = b;
        Some(a)
    }
    fn u8(&mut self) -> Option<u8> {
        self.take(1).map(|b| b[0])
    }
    fn u16(&mut self) -> Option<u16> {
        self.take(2).map(|b| u16::from_le_bytes([b[0], b[1]]))
    }
    fn u32(&mut self) -> Option<u32> {
        self.take(4).map(|b| u32::from_le_bytes(b.try_into().unwrap()))
    }
    fn f32(&mut self) -> Option<f32> {
        self.take(4).map(|b| f32::from_le_bytes(b.try_into().unwrap())).filter(|v| v.is_finite())
    }
    fn f64(&mut self) -> Option<f64> {
        self.take(8).map(|b| f64::from_le_bytes(b.try_into().unwrap())).filter(|v| v.is_finite())
    }
    fn str(&mut self, max: usize) -> Option<String> {
        let n = self.u8()? as usize;
        let s = std::str::from_utf8(self.take(n)?).ok()?;
        Some(clean(s, max))
    }
    fn unit(&mut self, lo: f32, hi: f32) -> Option<f32> {
        Some(lo + (hi - lo) * self.u8()? as f32 / 255.0)
    }
}

fn put_anim(w: &mut W, a: &Anim) {
    w.unit(a.elev, -1.0, 1.0);
    w.unit(a.ail, -1.0, 1.0);
    w.unit(a.rud, -1.0, 1.0);
    w.unit(a.flap_deg, 0.0, 60.0);
    w.unit(a.gear, 0.0, 1.0);
    w.unit(a.hook, 0.0, 1.0);
    w.unit(a.thrust, 0.0, 1.0);
    w.unit(a.burner, 0.0, 1.0);
    w.unit(a.vapor, 0.0, 1.0);
}

fn get_anim(r: &mut R) -> Option<Anim> {
    Some(Anim {
        elev: r.unit(-1.0, 1.0)?,
        ail: r.unit(-1.0, 1.0)?,
        rud: r.unit(-1.0, 1.0)?,
        flap_deg: r.unit(0.0, 60.0)?,
        gear: r.unit(0.0, 1.0)?,
        hook: r.unit(0.0, 1.0)?,
        thrust: r.unit(0.0, 1.0)?,
        burner: r.unit(0.0, 1.0)?,
        vapor: r.unit(0.0, 1.0)?,
    })
}

pub fn encode(m: &Msg) -> Vec<u8> {
    let mut w = W(Vec::with_capacity(96));
    w.0.extend_from_slice(&MAGIC);
    w.u8(VERSION);
    match m {
        Msg::Hello { name, aircraft } => {
            w.u8(T_HELLO);
            w.str(name, MAX_NAME);
            w.u8(*aircraft);
        }
        Msg::Welcome { id } => {
            w.u8(T_WELCOME);
            w.u16(*id);
        }
        Msg::Reject { reason } => {
            w.u8(T_REJECT);
            w.str(reason, MAX_CHAT);
        }
        Msg::State(s) => {
            w.u8(T_STATE);
            w.u16(s.id);
            w.u32(s.seq);
            w.f64(s.t);
            for v in [s.pos.x, s.pos.y, s.pos.z] {
                w.f64(v);
            }
            for v in [s.vel.x, s.vel.y, s.vel.z] {
                w.f32(v as f32);
            }
            let q = s.q.normalize();
            for v in [q.x, q.y, q.z, q.w] {
                w.f32(v as f32);
            }
            put_anim(&mut w, &s.anim);
            w.u8(s.aircraft);
            w.u8(s.flags);
        }
        Msg::Roster(list) => {
            w.u8(T_ROSTER);
            let list = &list[..list.len().min(MAX_PEERS)];
            w.u8(list.len() as u8);
            for e in list {
                w.u16(e.id);
                w.str(&e.name, MAX_NAME);
                w.u8(e.aircraft);
            }
        }
        Msg::Chat { id, text } => {
            w.u8(T_CHAT);
            w.u16(*id);
            w.str(text, MAX_CHAT);
        }
        Msg::Bye { id } => {
            w.u8(T_BYE);
            w.u16(*id);
        }
        Msg::Score { id, airport, score, fpm } => {
            w.u8(T_SCORE);
            w.u16(*id);
            w.str(airport, 8);
            w.u32(*score as u32);
            w.u32(*fpm as u32);
        }
    }
    w.0
}

/// `None` for anything that isn't a well-formed datagram of this version: strangers on the port are ignored.
pub fn decode(b: &[u8]) -> Option<Msg> {
    let mut r = R(b);
    if r.take(2)? != MAGIC || r.u8()? != VERSION {
        return None;
    }
    let m = match r.u8()? {
        T_HELLO => Msg::Hello { name: r.str(MAX_NAME)?, aircraft: r.u8()? },
        T_WELCOME => Msg::Welcome { id: r.u16()? },
        T_REJECT => Msg::Reject { reason: r.str(MAX_CHAT)? },
        T_STATE => {
            let id = r.u16()?;
            let seq = r.u32()?;
            let t = r.f64()?;
            let pos = DVec3::new(r.f64()?, r.f64()?, r.f64()?);
            let vel = DVec3::new(r.f32()? as f64, r.f32()? as f64, r.f32()? as f64);
            let q = DQuat::from_xyzw(r.f32()? as f64, r.f32()? as f64, r.f32()? as f64, r.f32()? as f64);
            if q.length_squared() < 0.5 {
                return None;
            }
            let anim = get_anim(&mut r)?;
            Msg::State(Snap { id, seq, t, pos, vel, q: q.normalize(), anim, aircraft: r.u8()?, flags: r.u8()? })
        }
        T_ROSTER => {
            let n = r.u8()? as usize;
            let mut list = Vec::with_capacity(n);
            for _ in 0..n {
                list.push(RosterEntry { id: r.u16()?, name: r.str(MAX_NAME)?, aircraft: r.u8()? });
            }
            Msg::Roster(list)
        }
        T_CHAT => Msg::Chat { id: r.u16()?, text: r.str(MAX_CHAT)? },
        T_BYE => Msg::Bye { id: r.u16()? },
        T_SCORE => Msg::Score { id: r.u16()?, airport: r.str(8)?, score: r.u32()? as i32, fpm: r.u32()? as i32 },
        _ => return None,
    };
    Some(m)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn snap() -> Snap {
        Snap {
            id: 3,
            seq: 77,
            t: 12.5,
            pos: DVec3::new(-2_700_000.123, -4_290_000.5, 3_860_000.25),
            vel: DVec3::new(100.0, -5.0, 20.0),
            q: DQuat::from_rotation_y(0.4) * DQuat::from_rotation_x(0.1),
            anim: Anim { elev: 0.5, ail: -1.0, rud: 0.0, flap_deg: 30.0, gear: 1.0, hook: 0.0, thrust: 0.8, burner: 0.0, vapor: 0.6 },
            aircraft: 2,
            flags: FLAG_ON_GROUND,
        }
    }

    #[test]
    fn state_round_trips_within_quantisation() {
        let s = snap();
        let Some(Msg::State(d)) = decode(&encode(&Msg::State(s))) else { panic!() };
        assert_eq!((d.id, d.seq, d.t, d.pos, d.aircraft, d.flags), (s.id, s.seq, s.t, s.pos, s.aircraft, s.flags));
        assert!((d.vel - s.vel).length() < 1e-3);
        assert!(d.q.angle_between(s.q) < 1e-5);
        assert!((d.anim.elev - 0.5).abs() < 0.01 && (d.anim.ail + 1.0).abs() < 0.01 && (d.anim.flap_deg - 30.0).abs() < 0.2);
        assert!((d.anim.thrust - 0.8).abs() < 0.01 && d.anim.gear == 1.0 && (d.anim.vapor - 0.6).abs() < 0.01);
    }

    #[test]
    fn other_messages_round_trip() {
        let msgs = [
            Msg::Hello { name: "Maverick".into(), aircraft: 1 },
            Msg::Welcome { id: 9 },
            Msg::Reject { reason: "full".into() },
            Msg::Roster(vec![RosterEntry { id: 0, name: "Host".into(), aircraft: 0 }, RosterEntry { id: 4, name: "Goose".into(), aircraft: 3 }]),
            Msg::Chat { id: 4, text: "tally ho".into() },
            Msg::Bye { id: 4 },
            Msg::Score { id: 4, airport: "KSFO".into(), score: 912, fpm: 140 },
        ];
        for m in msgs {
            assert_eq!(decode(&encode(&m)), Some(m.clone()));
        }
    }

    #[test]
    fn rejects_garbage_truncation_and_other_versions() {
        assert_eq!(decode(b""), None);
        assert_eq!(decode(b"GET / HTTP/1.1"), None);
        let mut b = encode(&Msg::State(snap()));
        for n in 0..b.len() {
            assert_eq!(decode(&b[..n]), None, "truncated at {n}");
        }
        b[2] = VERSION + 1;
        assert_eq!(decode(&b), None);
    }

    #[test]
    fn rejects_non_finite_numbers() {
        let mut s = snap();
        s.pos.x = f64::NAN;
        assert_eq!(decode(&encode(&Msg::State(s))), None);
    }

    #[test]
    fn names_are_cut_on_char_boundaries_and_cleaned() {
        assert_eq!(clean("a\u{7}b\nc", 10), "abc");
        let long = "é".repeat(40);
        let c = clean(&long, MAX_NAME);
        assert!(c.len() <= MAX_NAME && c.chars().all(|ch| ch == 'é'));
    }

    #[test]
    fn a_full_roster_fits_one_datagram() {
        let list = (0..MAX_PEERS as u16).map(|id| RosterEntry { id, name: "x".repeat(MAX_NAME), aircraft: 0 }).collect();
        assert!(encode(&Msg::Roster(list)).len() <= MAX_DATAGRAM);
    }
}
