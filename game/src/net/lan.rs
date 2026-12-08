//! Finding games on the local network: a hosting game broadcasts a small beacon once a second on `BEACON_PORT`
//! (and to localhost, for two copies on one machine); every game listens for them and the menu lists what it
//! heard in the last few seconds. Optional: if the port is taken the list just stays empty.

use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};

use bevy::prelude::*;

use super::proto::{self, MAGIC, MAX_NAME, VERSION};
use super::{Net, Role};

pub const BEACON_PORT: u16 = 47_801;
const BEACON_EVERY: f64 = 1.0;
const FORGET_AFTER: f64 = 4.0;
const T_BEACON: u8 = 0xB0;

#[derive(Clone, Debug, PartialEq)]
pub struct Beacon {
    pub name: String,
    pub port: u16,
    pub pilots: u8,
}

pub fn encode(b: &Beacon) -> Vec<u8> {
    let mut v = MAGIC.to_vec();
    v.push(VERSION);
    v.push(T_BEACON);
    v.extend_from_slice(&b.port.to_le_bytes());
    v.push(b.pilots);
    let name = proto::clean(&b.name, MAX_NAME);
    v.push(name.len() as u8);
    v.extend_from_slice(name.as_bytes());
    v
}

pub fn decode(v: &[u8]) -> Option<Beacon> {
    if v.len() < 8 || v[..2] != MAGIC || v[2] != VERSION || v[3] != T_BEACON {
        return None;
    }
    let port = u16::from_le_bytes([v[4], v[5]]);
    let pilots = v[6];
    let n = v[7] as usize;
    let name = std::str::from_utf8(v.get(8..8 + n)?).ok()?;
    Some(Beacon { name: proto::clean(name, MAX_NAME), port, pilots })
}

/// A game heard on the network.
#[derive(Clone, Debug)]
pub struct Found {
    pub addr: SocketAddr,
    pub beacon: Beacon,
    pub seen: f64,
}

#[derive(Resource, Default)]
pub struct Lan {
    listen: Option<UdpSocket>,
    send: Option<UdpSocket>,
    sent_t: f64,
    pub found: Vec<Found>,
}

pub struct LanPlugin;

impl Plugin for LanPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, setup).add_systems(Update, beacon);
    }
}

fn setup(mut commands: Commands) {
    let listen = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, BEACON_PORT)).and_then(|s| s.set_nonblocking(true).map(|_| s));
    if let Err(e) = &listen {
        info!("lan: not listening for games on port {BEACON_PORT}: {e}");
    }
    let send = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).and_then(|s| {
        s.set_broadcast(true)?;
        s.set_nonblocking(true)?;
        Ok(s)
    });
    commands.insert_resource(Lan { listen: listen.ok(), send: send.ok(), sent_t: f64::NEG_INFINITY, found: vec![] });
}

fn beacon(mut lan: ResMut<Lan>, net: Res<Net>, time: Res<Time<Real>>) {
    let now = time.elapsed_secs_f64();
    if let Role::Host { relay, port } = &net.role
        && now - lan.sent_t >= BEACON_EVERY
    {
        lan.sent_t = now;
        let b = encode(&Beacon { name: net.name.clone(), port: *port, pilots: (relay.peer_count() + 1).min(255) as u8 });
        if let Some(s) = &lan.send {
            let _ = s.send_to(&b, (Ipv4Addr::BROADCAST, BEACON_PORT));
            let _ = s.send_to(&b, (Ipv4Addr::LOCALHOST, BEACON_PORT));
        }
    }
    let mut buf = [0u8; 256];
    let mut heard = vec![];
    if let Some(s) = &lan.listen {
        loop {
            match s.recv_from(&mut buf) {
                Ok((n, from)) => {
                    if let Some(b) = decode(&buf[..n]) {
                        heard.push((SocketAddr::new(from.ip(), b.port), b));
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                Err(_) => break,
            }
        }
    }
    let own_port = if let Role::Host { port, .. } = &net.role { Some(*port) } else { None };
    for (addr, b) in heard {
        // our own beacon, coming back
        if Some(b.port) == own_port && (addr.ip().is_loopback() || b.name == net.name) {
            continue;
        }
        // the same game heard both on the LAN and on localhost: keep one
        if let Some(f) = lan.found.iter_mut().find(|f| f.addr == addr || (f.beacon.port == b.port && f.beacon.name == b.name)) {
            f.seen = now;
            f.beacon = b;
        } else {
            lan.found.push(Found { addr, beacon: b, seen: now });
        }
    }
    lan.found.retain(|f| now - f.seen < FORGET_AFTER);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn beacons_round_trip() {
        let b = Beacon { name: "Iceman".into(), port: 47800, pilots: 3 };
        assert_eq!(decode(&encode(&b)), Some(b));
    }

    #[test]
    fn strangers_are_ignored() {
        assert_eq!(decode(b"hello there friend"), None);
        let mut v = encode(&Beacon { name: "x".into(), port: 1, pilots: 1 });
        v.truncate(v.len() - 1);
        assert_eq!(decode(&v), None);
    }
}
