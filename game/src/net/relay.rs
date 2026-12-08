//! The relay: who is connected, and what to send whom. It does no I/O of its own: datagrams go in through
//! `receive` and `tick`, and come out as `Out`s, so the same code runs inside a hosting game (where the host is
//! pilot 0 and sees the others through `Out::Local`) and in the headless `--server` (where nobody is local).

use std::collections::HashMap;
use std::net::SocketAddr;

use super::proto::{self, Msg, RosterEntry, Snap, MAX_PEERS, TIMEOUT};

/// The hosting pilot's id when the relay runs inside a game.
pub const HOST_ID: u16 = 0;
/// Seconds between roster broadcasts.
const ROSTER_EVERY: f64 = 1.0;

#[derive(Debug, PartialEq)]
pub enum Out {
    Send(SocketAddr, Vec<u8>),
    /// For the hosting game itself: another pilot's state, the roster, chat, a leave.
    Local(Msg),
}

struct Peer {
    id: u16,
    name: String,
    aircraft: u8,
    seen: f64,
    last_seq: Option<u32>,
    /// Chat allowance: refills at `CHAT_RATE` lines a second up to `CHAT_BURST`.
    chat_tokens: f64,
    chat_t: f64,
}

const CHAT_BURST: f64 = 5.0;
const CHAT_RATE: f64 = 0.5;

pub struct Relay {
    peers: HashMap<SocketAddr, Peer>,
    /// The hosting pilot, when there is one.
    host: Option<RosterEntry>,
    next_id: u16,
    roster_t: f64,
}

impl Relay {
    pub fn new(host: Option<(String, u8)>) -> Self {
        Self {
            peers: HashMap::new(),
            host: host.map(|(name, aircraft)| RosterEntry { id: HOST_ID, name, aircraft }),
            next_id: 1,
            roster_t: f64::NEG_INFINITY,
        }
    }

    pub fn peer_count(&self) -> usize {
        self.peers.len()
    }

    pub fn set_host_aircraft(&mut self, aircraft: u8) {
        if let Some(h) = &mut self.host {
            h.aircraft = aircraft;
        }
    }

    pub fn roster(&self) -> Vec<RosterEntry> {
        let mut list: Vec<_> = self.host.iter().cloned().collect();
        let mut peers: Vec<_> = self.peers.values().map(|p| RosterEntry { id: p.id, name: p.name.clone(), aircraft: p.aircraft }).collect();
        peers.sort_by_key(|e| e.id);
        list.extend(peers);
        list
    }

    fn fresh_id(&mut self) -> u16 {
        loop {
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1).max(1);
            if id != HOST_ID && !self.peers.values().any(|p| p.id == id) {
                return id;
            }
        }
    }

    /// Send `m` to every peer but `except`, and to the host too when `local`.
    fn broadcast(&self, m: &Msg, except: Option<SocketAddr>, local: bool, out: &mut Vec<Out>) {
        let bytes = proto::encode(m);
        for addr in self.peers.keys() {
            if Some(*addr) != except {
                out.push(Out::Send(*addr, bytes.clone()));
            }
        }
        if local && self.host.is_some() {
            out.push(Out::Local(m.clone()));
        }
    }

    pub fn receive(&mut self, from: SocketAddr, bytes: &[u8], now: f64) -> Vec<Out> {
        let mut out = vec![];
        let Some(m) = proto::decode(bytes) else { return out };
        match m {
            Msg::Hello { name, aircraft } => {
                if let Some(p) = self.peers.get_mut(&from) {
                    // a repeat (our Welcome was lost): same id again
                    p.seen = now;
                    p.aircraft = aircraft;
                    out.push(Out::Send(from, proto::encode(&Msg::Welcome { id: p.id })));
                    return out;
                }
                if self.peers.len() + self.host.iter().count() >= MAX_PEERS {
                    out.push(Out::Send(from, proto::encode(&Msg::Reject { reason: "The server is full.".into() })));
                    return out;
                }
                let id = self.fresh_id();
                let name = if name.trim().is_empty() { format!("Pilot {id}") } else { name };
                self.peers.insert(from, Peer { id, name: name.clone(), aircraft, seen: now, last_seq: None, chat_tokens: CHAT_BURST, chat_t: now });
                out.push(Out::Send(from, proto::encode(&Msg::Welcome { id })));
                let joined = Msg::Chat { id, text: format!("{name} joined") };
                self.broadcast(&joined, None, true, &mut out);
                self.roster_t = f64::NEG_INFINITY; // tell everyone at the next tick
            }
            Msg::State(mut s) => {
                let Some(p) = self.peers.get_mut(&from) else { return out };
                p.seen = now;
                // drop stale reordered datagrams; allow wrap and restarts
                if let Some(last) = p.last_seq
                    && s.seq <= last
                    && last - s.seq < 1_000
                {
                    return out;
                }
                p.last_seq = Some(s.seq);
                p.aircraft = s.aircraft;
                s.id = p.id; // a peer only ever speaks for itself
                self.broadcast(&Msg::State(s), Some(from), true, &mut out);
            }
            Msg::Chat { text, .. } => {
                let Some(p) = self.peers.get_mut(&from) else { return out };
                p.seen = now;
                p.chat_tokens = (p.chat_tokens + (now - p.chat_t) * CHAT_RATE).min(CHAT_BURST);
                p.chat_t = now;
                if p.chat_tokens < 1.0 {
                    return out; // flooding: dropped
                }
                p.chat_tokens -= 1.0;
                let m = Msg::Chat { id: p.id, text };
                self.broadcast(&m, None, true, &mut out);
            }
            Msg::Bye { .. } => {
                if let Some(p) = self.peers.remove(&from) {
                    self.left(p, &mut out);
                }
            }
            // only relays send these
            Msg::Welcome { .. } | Msg::Reject { .. } | Msg::Roster(_) => {}
        }
        out
    }

    fn left(&mut self, p: Peer, out: &mut Vec<Out>) {
        self.broadcast(&Msg::Bye { id: p.id }, None, true, out);
        self.broadcast(&Msg::Chat { id: p.id, text: format!("{} left", p.name) }, None, true, out);
        self.roster_t = f64::NEG_INFINITY;
    }

    /// The hosting pilot's own state, to everyone.
    pub fn host_state(&mut self, mut s: Snap) -> Vec<Out> {
        let mut out = vec![];
        if let Some(h) = &mut self.host {
            s.id = HOST_ID;
            h.aircraft = s.aircraft;
            self.broadcast(&Msg::State(s), None, false, &mut out);
        }
        out
    }

    pub fn host_chat(&mut self, text: &str) -> Vec<Out> {
        let mut out = vec![];
        if self.host.is_some() {
            self.broadcast(&Msg::Chat { id: HOST_ID, text: proto::clean(text, proto::MAX_CHAT) }, None, true, &mut out);
        }
        out
    }

    /// Drop the silent, and send the roster when it is due.
    pub fn tick(&mut self, now: f64) -> Vec<Out> {
        let mut out = vec![];
        let gone: Vec<SocketAddr> = self.peers.iter().filter(|(_, p)| now - p.seen > TIMEOUT).map(|(a, _)| *a).collect();
        for a in gone {
            if let Some(p) = self.peers.remove(&a) {
                self.left(p, &mut out);
            }
        }
        if now - self.roster_t >= ROSTER_EVERY {
            self.roster_t = now;
            self.broadcast(&Msg::Roster(self.roster()), None, true, &mut out);
        }
        out
    }

    /// Closing down: tell everyone.
    pub fn shutdown(&mut self) -> Vec<Out> {
        let mut out = vec![];
        if self.host.is_some() {
            self.broadcast(&Msg::Bye { id: HOST_ID }, None, false, &mut out);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use bevy::math::{DQuat, DVec3};

    use super::*;
    use crate::craft::Anim;

    fn addr(p: u16) -> SocketAddr {
        SocketAddr::from(([10, 0, 0, 1], p))
    }

    fn snap(seq: u32) -> Snap {
        Snap { id: 999, seq, t: seq as f64 * 0.05, pos: DVec3::X * 6.4e6, vel: DVec3::ZERO, q: DQuat::IDENTITY, anim: Anim::default(), aircraft: 1, flags: 0 }
    }

    fn sends(out: &[Out]) -> Vec<(SocketAddr, Msg)> {
        out.iter().filter_map(|o| if let Out::Send(a, b) = o { Some((*a, proto::decode(b).unwrap())) } else { None }).collect()
    }

    fn locals(out: &[Out]) -> Vec<Msg> {
        out.iter().filter_map(|o| if let Out::Local(m) = o { Some(m.clone()) } else { None }).collect()
    }

    fn hello(r: &mut Relay, a: SocketAddr, name: &str, now: f64) -> u16 {
        let out = r.receive(a, &proto::encode(&Msg::Hello { name: name.into(), aircraft: 0 }), now);
        sends(&out).iter().find_map(|(to, m)| if let (true, Msg::Welcome { id }) = (*to == a, m) { Some(*id) } else { None }).unwrap()
    }

    #[test]
    fn joins_get_distinct_ids_and_a_repeat_hello_keeps_its_id() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        let a = hello(&mut r, addr(1), "A", 0.0);
        let b = hello(&mut r, addr(2), "B", 0.0);
        assert!(a != b && a != HOST_ID && b != HOST_ID);
        assert_eq!(hello(&mut r, addr(1), "A", 0.5), a);
        assert_eq!(r.peer_count(), 2);
        let names: Vec<_> = r.roster().into_iter().map(|e| e.name).collect();
        assert_eq!(names, ["Host", "A", "B"]);
    }

    #[test]
    fn states_go_to_everyone_else_with_the_senders_true_id() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        let a = hello(&mut r, addr(1), "A", 0.0);
        hello(&mut r, addr(2), "B", 0.0);
        let out = r.receive(addr(1), &proto::encode(&Msg::State(snap(1))), 0.1);
        let s = sends(&out);
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].0, addr(2));
        let Msg::State(got) = &s[0].1 else { panic!() };
        assert_eq!(got.id, a, "spoofed id replaced");
        assert!(matches!(locals(&out)[..], [Msg::State(Snap { id, .. })] if id == a));
    }

    #[test]
    fn stale_states_are_dropped() {
        let mut r = Relay::new(None);
        hello(&mut r, addr(1), "A", 0.0);
        hello(&mut r, addr(2), "B", 0.0);
        assert_eq!(sends(&r.receive(addr(1), &proto::encode(&Msg::State(snap(10))), 0.1)).len(), 1);
        assert_eq!(sends(&r.receive(addr(1), &proto::encode(&Msg::State(snap(9))), 0.2)).len(), 0);
        assert_eq!(sends(&r.receive(addr(1), &proto::encode(&Msg::State(snap(11))), 0.3)).len(), 1);
    }

    #[test]
    fn strangers_states_are_ignored() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        assert!(r.receive(addr(5), &proto::encode(&Msg::State(snap(1))), 0.0).is_empty());
        assert!(r.receive(addr(5), b"junk", 0.0).is_empty());
    }

    #[test]
    fn silent_peers_time_out_and_everyone_hears() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        let a = hello(&mut r, addr(1), "A", 0.0);
        hello(&mut r, addr(2), "B", 0.0);
        r.receive(addr(2), &proto::encode(&Msg::State(snap(1))), TIMEOUT);
        let out = r.tick(TIMEOUT + 0.5);
        assert_eq!(r.peer_count(), 1);
        assert!(sends(&out).iter().any(|(to, m)| *to == addr(2) && *m == Msg::Bye { id: a }));
        assert!(locals(&out).contains(&Msg::Bye { id: a }));
    }

    #[test]
    fn chat_floods_are_cut_off() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        hello(&mut r, addr(1), "A", 0.0);
        let chat = proto::encode(&Msg::Chat { id: 0, text: "spam".into() });
        let n = (0..20).filter(|_| !locals(&r.receive(addr(1), &chat, 1.0)).is_empty()).count();
        assert_eq!(n, CHAT_BURST as usize);
        assert!(!locals(&r.receive(addr(1), &chat, 4.0)).is_empty(), "allowance refills");
    }

    #[test]
    fn roster_once_a_second() {
        let mut r = Relay::new(None);
        hello(&mut r, addr(1), "A", 0.0);
        let n = |out: Vec<Out>| sends(&out).iter().filter(|(_, m)| matches!(m, Msg::Roster(_))).count();
        assert_eq!(n(r.tick(0.0)), 1);
        assert_eq!(n(r.tick(0.5)), 0);
        assert_eq!(n(r.tick(1.0)), 1);
    }

    #[test]
    fn full_server_rejects() {
        let mut r = Relay::new(None);
        for p in 0..MAX_PEERS as u16 {
            hello(&mut r, addr(100 + p), "x", 0.0);
        }
        let out = r.receive(addr(7), &proto::encode(&Msg::Hello { name: "late".into(), aircraft: 0 }), 0.0);
        assert!(matches!(sends(&out)[..], [(_, Msg::Reject { .. })]));
    }

    #[test]
    fn host_state_reaches_peers_only() {
        let mut r = Relay::new(Some(("Host".into(), 0)));
        hello(&mut r, addr(1), "A", 0.0);
        let out = r.host_state(snap(1));
        assert!(locals(&out).is_empty());
        assert!(matches!(sends(&out)[..], [(_, Msg::State(Snap { id: HOST_ID, .. }))]));
    }
}
