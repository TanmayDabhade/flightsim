//! `circuit --bot <server> [--bots N]`: test pilots with no window. Each joins like a player and flies a wide
//! level circle beside Halden, so multiplayer can be tried with one machine and one person.

use std::net::{SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

use bevy::math::{DQuat, DVec2};

use super::proto::{self, Msg, Snap};
use crate::aircraft;
use crate::craft::Anim;
use crate::geo;
use crate::sim::Sim;
use crate::theater::map::geo_of;

/// The circle: its middle in map km (6 km east of Halden), 2.5 km radius, 600 m up, at 110 m/s.
const CENTRE_KM: (f64, f64) = (446.0, 414.0);
const RADIUS: f64 = 2500.0;
const ALT: f64 = 600.0;
const SPEED: f64 = 110.0;

/// Where bot `i` of `n` is `t` seconds in, flying clockwise (a right turn): the state a player would send.
pub fn bot_state(i: usize, n: usize, t: f64) -> Snap {
    let ac = aircraft::ALL[i % aircraft::ALL.len()];
    let w = SPEED / RADIUS;
    let th = w * t + std::f64::consts::TAU * i as f64 / n.max(1) as f64;
    let centre = geo_of(CENTRE_KM.0, CENTRE_KM.1);
    let (lat, lon) = geo::add_en(centre.0, centre.1, DVec2::new(th.sin(), th.cos()) * RADIUS);
    let hdg = (th.to_degrees() + 90.0).rem_euclid(360.0);
    let alt = ALT + 60.0 * i as f64; // stacked, so they never meet
    let mut sim = Sim::airborne(ac, lat, lon, alt, hdg, SPEED, 0.05, 0.0, 0.7);
    // bank into the turn: tan(bank) = v^2 / (r g)
    let bank = (SPEED * SPEED / (RADIUS * 9.81)).atan();
    sim.q *= DQuat::from_rotation_z(-bank);
    sim.fs.gear_pos = 0.0;
    Snap { id: 0, seq: 0, t, pos: sim.pos, vel: sim.v, q: sim.q, anim: Anim { thrust: 0.7, ..Anim::from_sim(&sim) }, aircraft: (i % aircraft::ALL.len()) as u8, flags: 0 }
}

pub fn run_bots(server: SocketAddr, n: usize) -> std::io::Result<()> {
    let n = n.clamp(1, 16);
    let socks: Vec<UdpSocket> = (0..n).map(|_| UdpSocket::bind(("0.0.0.0", 0))).collect::<Result<_, _>>()?;
    for s in &socks {
        s.set_nonblocking(true)?;
    }
    let mut ids: Vec<Option<u16>> = vec![None; n];
    println!("{n} bot(s) joining {server}; Ctrl-C to stop.");
    let start = Instant::now();
    let mut seq = 0u32;
    let mut hello_t = -10.0;
    let mut buf = [0u8; 2048];
    loop {
        let t = start.elapsed().as_secs_f64();
        for (i, s) in socks.iter().enumerate() {
            while let Ok((len, from)) = s.recv_from(&mut buf) {
                if from != server {
                    continue;
                }
                match proto::decode(&buf[..len]) {
                    Some(Msg::Welcome { id }) => {
                        if ids[i].is_none() {
                            println!("bot {} joined as pilot {id}", i + 1);
                        }
                        ids[i] = Some(id);
                    }
                    Some(Msg::Reject { reason }) => {
                        eprintln!("bot {} rejected: {reason}", i + 1);
                        return Ok(());
                    }
                    _ => {}
                }
            }
            match ids[i] {
                None if t - hello_t >= 1.0 => {
                    let _ = s.send_to(&proto::encode(&Msg::Hello { name: format!("Bot {}", i + 1), aircraft: (i % aircraft::ALL.len()) as u8 }), server);
                }
                Some(id) => {
                    let snap = Snap { id, seq, ..bot_state(i, n, t) };
                    let _ = s.send_to(&proto::encode(&Msg::State(snap)), server);
                }
                None => {}
            }
        }
        if t - hello_t >= 1.0 {
            hello_t = t;
        }
        seq = seq.wrapping_add(1);
        std::thread::sleep(Duration::from_millis(50));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bots_fly_a_level_circle_at_their_own_heights() {
        let centre = geo_of(CENTRE_KM.0, CENTRE_KM.1);
        for i in 0..3 {
            for t in [0.0, 10.0, 77.0] {
                let s = bot_state(i, 3, t);
                let g = geo::from_ecef(s.pos);
                let d = geo::offset_en(centre.0, centre.1, g.lat, g.lon).length();
                assert!((d - RADIUS).abs() < 5.0, "{d}");
                assert!((g.h - (ALT + 60.0 * i as f64)).abs() < 1.0);
                assert!((s.vel.length() - SPEED).abs() < 1.0);
            }
        }
    }

    #[test]
    fn velocity_follows_the_circle() {
        let (a, b) = (bot_state(0, 1, 5.0), bot_state(0, 1, 5.1));
        let moved = (b.pos - a.pos) / 0.1;
        assert!(moved.angle_between(a.vel) < 0.05, "{}", moved.angle_between(a.vel));
    }
}
