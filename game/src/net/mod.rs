//! Multiplayer: other pilots' aircraft in your sky. One game hosts (it runs the relay on a thread of its own
//! and joins it like everyone else) or a headless `circuit --server` does; everyone else joins it over UDP. Each
//! game flies its own aircraft with its own physics and only shares where it is, so there is no lag on your own
//! controls; the others are drawn a moment in the past, smoothed (interp.rs).
//!
//!     circuit --host [port] [--name Maverick]     host a game (default port 47800)
//!     circuit --join 192.168.1.20[:port]          join one
//!     circuit --server [port]                     headless relay, no window
//!     circuit --bot 127.0.0.1 [--bots 3]          test pilots circling near Halden, no window
//!
//! The menu can host and join too, and lists games on the local network (lan.rs).

pub mod bot;
pub mod entry;
pub mod interp;
pub mod lan;
pub mod panel;
pub mod proto;
pub mod relay;

use std::collections::HashMap;
use std::io::ErrorKind;
use std::net::{SocketAddr, ToSocketAddrs, UdpSocket};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use bevy::prelude::*;

use crate::aircraft;
use crate::craft::{Anim, Pose};
use crate::game::{Game, Screen};
use crate::jet::{spawn_craft, JetKit, Look, Model};
use crate::origin::{Frame, RenderOrigin};
use crate::sim::Sim;
use interp::Track;
use proto::{Msg, RosterEntry, Snap, DEFAULT_PORT, TIMEOUT};
use relay::{Out, Relay, HOST_ID};

/// Our state goes out this often (Hz).
const SEND_HZ: f64 = 20.0;
const HELLO_EVERY: f64 = 1.0;

/// What the command line asked for.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct NetArgs {
    pub host: Option<u16>,
    pub join: Option<String>,
    pub server: Option<u16>,
    pub name: Option<String>,
    /// `--bot <server> [--bots N]`: windowless test pilots.
    pub bot: Option<String>,
    pub bots: usize,
}

impl NetArgs {
    pub fn parse<I: IntoIterator<Item = String>>(args: I) -> Self {
        let mut a = NetArgs::default();
        let mut it = args.into_iter().peekable();
        let port = |it: &mut std::iter::Peekable<I::IntoIter>| -> u16 {
            match it.peek().and_then(|s| s.parse::<u16>().ok()) {
                Some(p) => {
                    it.next();
                    p
                }
                None => DEFAULT_PORT,
            }
        };
        while let Some(s) = it.next() {
            match s.as_str() {
                "--host" => a.host = Some(port(&mut it)),
                "--server" => a.server = Some(port(&mut it)),
                "--join" => a.join = it.next(),
                "--name" => a.name = it.next(),
                "--bot" => a.bot = it.next(),
                "--bots" => a.bots = it.next().and_then(|n| n.parse().ok()).unwrap_or(1),
                _ => {}
            }
        }
        a
    }
}

/// "host", "host:port", "[v6]:port": a port is added when missing.
pub fn resolve(addr: &str) -> Option<SocketAddr> {
    let addr = addr.trim();
    if addr.is_empty() {
        return None;
    }
    if let Ok(a) = addr.parse::<SocketAddr>() {
        return Some(a);
    }
    let has_port = addr.matches(':').count() == 1 && addr.rsplit(':').next().is_some_and(|p| p.parse::<u16>().is_ok());
    let full = if has_port {
        addr.to_string()
    } else if addr.contains(':') {
        format!("[{}]:{DEFAULT_PORT}", addr.trim_matches(['[', ']']))
    } else {
        format!("{addr}:{DEFAULT_PORT}")
    };
    let all: Vec<SocketAddr> = full.to_socket_addrs().ok()?.collect();
    all.iter().find(|a| a.is_ipv4()).or(all.first()).copied()
}

/// This machine's address on the local network, for telling friends what to join. Connecting a UDP socket only
/// picks the route; nothing is sent.
pub fn lan_ip() -> Option<std::net::IpAddr> {
    let s = UdpSocket::bind(("0.0.0.0", 0)).ok()?;
    s.connect(("192.0.2.1", 9)).ok()?; // TEST-NET-1: never routed anywhere real
    let ip = s.local_addr().ok()?.ip();
    (!ip.is_unspecified()).then_some(ip)
}

pub fn aircraft_index(ac: &aircraft::Aircraft) -> u8 {
    aircraft::ALL.iter().position(|a| std::ptr::eq(*a, ac)).unwrap_or(0) as u8
}

pub enum Role {
    Off,
    /// Connected (or connecting) to a relay; `hosting` when it is our own, on a thread of this process.
    Client { server: SocketAddr, id: Option<u16>, heard: f64, hello_t: f64, hosting: Option<Hosting> },
}

/// The relay we host. It runs on its own thread so the game keeps serving the others even when its window is
/// minimised or stalls; our own game joins it over localhost like anyone else. Dropping it stops the thread,
/// which tells everyone the game is over.
pub struct Hosting {
    pub port: u16,
    /// What others type to join: this machine's LAN address and the port.
    pub addr: String,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Drop for Hosting {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

fn host(port: u16, name: String) -> std::io::Result<Hosting> {
    let sock = UdpSocket::bind(("0.0.0.0", port))?;
    let port = sock.local_addr()?.port();
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let thread = std::thread::Builder::new().name("relay".into()).spawn(move || {
        if let Err(e) = serve(sock, port, &name, Some(s2), false) {
            warn!("relay: {e}");
        }
    })?;
    let addr = lan_ip().map(|ip| if port == DEFAULT_PORT { ip.to_string() } else { format!("{ip}:{port}") }).unwrap_or_else(|| format!("this computer's address, port {port}"));
    Ok(Hosting { port, addr, stop, thread: Some(thread) })
}

#[derive(Resource)]
pub struct Net {
    pub role: Role,
    socket: Option<UdpSocket>,
    pub roster: Vec<RosterEntry>,
    /// One line for the menu and HUD: "Hosting on port 47800 · 3 pilots", "Connecting to ...", errors.
    pub status: String,
    pub name: String,
    seq: u32,
    send_t: f64,
    /// A requested change, applied by `pump` (it has the world access the change needs).
    pub request: Option<Request>,
    /// After joining, the menu's airport has been set to the one nearest the others (once per join).
    pub placed: bool,
    /// The pilot the camera is watching (Tab), if any.
    pub watching: Option<u16>,
    /// This session's best landing per pilot: (score, ft/min, airport).
    pub best: HashMap<u16, (i32, i32, String)>,
    /// After a dropped connection: the server to try again, attempts made, and when to try next.
    retry: Option<(SocketAddr, u32, f64)>,
}

/// Tries to get back after a dropped connection, and the pause before each.
const RETRIES: u32 = 3;
const RETRY_AFTER: f64 = 3.0;

#[derive(Clone, Debug, PartialEq)]
pub enum Request {
    Host(u16),
    Join(String),
    Leave,
    Chat(String),
}

impl Net {
    pub fn active(&self) -> bool {
        !matches!(self.role, Role::Off)
    }

    pub fn my_id(&self) -> Option<u16> {
        match &self.role {
            Role::Off => None,
            Role::Client { id, .. } => *id,
        }
    }

    pub fn hosting(&self) -> Option<&Hosting> {
        match &self.role {
            Role::Client { hosting, .. } => hosting.as_ref(),
            Role::Off => None,
        }
    }

    pub fn name_of(&self, id: u16) -> String {
        self.roster.iter().find(|e| e.id == id).map(|e| e.name.clone()).unwrap_or_else(|| format!("Pilot {id}"))
    }

    /// Everyone on, as one short line for the HUD.
    pub fn pilots_line(&self) -> String {
        match self.roster.len() {
            0 => String::new(),
            n => format!("{n} pilot{} · {}", if n == 1 { "" } else { "s" }, self.roster.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")),
        }
    }

    /// "Best landings: Goose 912 KSFO · Ice 870 KOAK", top three.
    pub fn leaderboard(&self) -> String {
        let mut v: Vec<(&u16, &(i32, i32, String))> = self.best.iter().collect();
        v.sort_by(|a, b| b.1.0.cmp(&a.1.0).then(a.0.cmp(b.0)));
        if v.is_empty() {
            return String::new();
        }
        let top: Vec<String> = v.iter().take(3).map(|(id, (s, _, ap))| format!("{} {s} {ap}", self.name_of(**id))).collect();
        format!("Best landings: {}", top.join(" · "))
    }

    pub fn names(&self) -> String {
        self.roster.iter().map(|e| e.name.as_str()).collect::<Vec<_>>().join(", ")
    }

    fn send(&self, to: SocketAddr, bytes: &[u8]) {
        if let Some(s) = &self.socket {
            // a full send buffer or an unreachable peer is just a lost datagram
            let _ = s.send_to(bytes, to);
        }
    }

}

/// Another pilot's aircraft.
#[derive(Component)]
pub struct Remote {
    pub id: u16,
    pub track: Track,
}

/// The name floating over another pilot's aircraft.
#[derive(Component)]
struct NameTag(u16);

pub struct NetPlugin {
    pub args: NetArgs,
}

impl Plugin for NetPlugin {
    fn build(&self, app: &mut App) {
        let prefs: entry::Prefs = crate::game::load_json(entry::PREFS_FILE).unwrap_or_default();
        let name = self.args.name.clone().or_else(|| std::env::var("CIRCUIT_NAME").ok()).or_else(|| Some(prefs.name).filter(|n| !n.trim().is_empty())).or_else(|| std::env::var("USERNAME").ok()).or_else(|| std::env::var("USER").ok()).unwrap_or_else(|| "Pilot".into());
        let request = match (&self.args.host, &self.args.join) {
            (Some(p), _) => Some(Request::Host(*p)),
            (None, Some(j)) => Some(Request::Join(j.clone())),
            _ => None,
        };
        app.insert_resource(Net {
            role: Role::Off,
            socket: None,
            roster: vec![],
            status: String::new(),
            name: proto::clean(&name, proto::MAX_NAME),
            seq: 0,
            send_t: f64::NEG_INFINITY,
            request,
            placed: false,
            watching: None,
            best: HashMap::new(),
            retry: None,
        })
        .add_plugins((lan::LanPlugin, entry::EntryPlugin, panel::PanelPlugin))
        .add_systems(Update, pump.after(Frame::Input).before(Frame::Follow))
        .add_systems(Update, (follow_remotes, collide, traffic, tell_tower).chain().in_set(Frame::Follow))
        .add_systems(Update, spectate.in_set(Frame::Input))
        .add_systems(Update, tags.after(Frame::Place))
        .add_systems(Last, goodbye);
    }
}

fn open(port: u16) -> std::io::Result<UdpSocket> {
    let s = UdpSocket::bind(("0.0.0.0", port))?;
    s.set_nonblocking(true)?;
    Ok(s)
}

#[allow(clippy::too_many_arguments)]
fn pump(
    mut commands: Commands,
    mut net: ResMut<Net>,
    mut game: ResMut<Game>,
    sim: Res<Sim>,
    time: Res<Time<Real>>,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    kit: Option<ResMut<JetKit>>,
    mut remotes: Query<(Entity, &mut Remote)>,
    tags: Query<(Entity, &NameTag)>,
    fonts: Res<crate::ui::Fonts>,
    models: Query<&Model>,
) {
    let now = time.elapsed_secs_f64();
    let me = aircraft_index(game.aircraft());
    let slot = net.my_id().unwrap_or(0);
    if game.slot != slot {
        game.slot = slot;
    }
    let mut local: Vec<Msg> = vec![];

    // landings and crashes, as chat
    let said = std::mem::take(&mut game.outbox);
    if net.request.is_none()
        && net.my_id().is_some()
        && let Some(s) = said.into_iter().last()
    {
        net.request = Some(Request::Chat(s));
    }

    // landings, for the leaderboard
    for (airport, score, fpm) in std::mem::take(&mut game.scores_out) {
        if let Role::Client { server, id: Some(id), .. } = &net.role {
            net.send(*server, &proto::encode(&Msg::Score { id: *id, airport, score, fpm }));
        }
    }

    // a dropped connection: try again a few times
    if !net.active()
        && net.request.is_none()
        && let Some((server, n, at)) = net.retry
        && now >= at
        && let Ok(s) = open(0)
    {
        net.socket = Some(s);
        net.role = Role::Client { server, id: None, heard: now, hello_t: f64::NEG_INFINITY, hosting: None };
        net.status = format!("Reconnecting to {server} ({n}/{RETRIES})…");
    }

    // requested changes
    if let Some(req) = net.request.take() {
        net.retry = None;
        let leaving = matches!(req, Request::Host(_) | Request::Join(_) | Request::Leave);
        if leaving && net.active() {
            leave(&mut net);
            for (e, _) in &remotes {
                commands.entity(e).despawn();
            }
            for (e, _) in &tags {
                commands.entity(e).despawn();
            }
        }
        match req {
            Request::Host(port) => match (host(port, net.name.clone()), open(0)) {
                (Ok(h), Ok(s)) => {
                    net.socket = Some(s);
                    let server = SocketAddr::from(([127, 0, 0, 1], h.port));
                    net.status = format!("Hosting · others join {}", h.addr);
                    game.notice(format!("Hosting: others join {}", h.addr));
                    net.role = Role::Client { server, id: None, heard: now, hello_t: f64::NEG_INFINITY, hosting: Some(h) };
                    net.placed = true; // we're the one others come to
                }
                (_, Err(e)) | (Err(e), _) => {
                    net.status = format!("Can't host on port {port}: {e}");
                    game.notice(net.status.clone());
                }
            },
            Request::Join(addr) => match (resolve(&addr), open(0)) {
                (Some(server), Ok(s)) => {
                    net.socket = Some(s);
                    net.role = Role::Client { server, id: None, heard: now, hello_t: f64::NEG_INFINITY, hosting: None };
                    net.placed = false;
                    net.status = format!("Connecting to {server}…");
                }
                (None, _) => {
                    net.status = format!("Can't find {addr}");
                    game.notice(net.status.clone());
                }
                (_, Err(e)) => {
                    net.status = format!("Network error: {e}");
                    game.notice(net.status.clone());
                }
            },
            Request::Leave => {
                net.status = String::new();
            }
            Request::Chat(text) => {
                let text = proto::clean(&text, proto::MAX_CHAT);
                if !text.is_empty()
                    && let Role::Client { server, id: Some(id), .. } = &net.role
                {
                    net.send(*server, &proto::encode(&Msg::Chat { id: *id, text }));
                }
            }
        }
    }

    // incoming
    let mut welcomed = false;
    let mut buf = [0u8; proto::MAX_DATAGRAM * 2];
    while let Some(sock) = &net.socket {
        let (n, from) = match sock.recv_from(&mut buf) {
            Ok(v) => v,
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            // Windows reports an ICMP "port unreachable" from an earlier send as an error on the next receive
            Err(e) if matches!(e.kind(), ErrorKind::ConnectionReset | ErrorKind::ConnectionRefused | ErrorKind::Interrupted) => continue,
            Err(e) => {
                warn!("net: {e}");
                break;
            }
        };
        let bytes = &buf[..n];
        match &mut net.role {
            Role::Client { server, id, heard, .. } => {
                if from != *server {
                    continue;
                }
                *heard = now;
                match proto::decode(bytes) {
                    Some(Msg::Welcome { id: mine }) => {
                        if id.is_none() && !server.ip().is_loopback() {
                            game.notice(format!("Joined {server} as pilot {mine}"));
                        }
                        welcomed = true;
                        *id = Some(mine);
                    }
                    Some(Msg::Reject { reason }) => {
                        let s = format!("Couldn't join: {reason}");
                        net.role = Role::Off;
                        net.socket = None;
                        net.status = s.clone();
                        game.notice(s);
                        break;
                    }
                    Some(m) => local.push(m),
                    None => {}
                }
            }
            Role::Off => {}
        }
    }

    if welcomed {
        net.retry = None;
    }

    // housekeeping and our own state
    let due = now - net.send_t >= 1.0 / SEND_HZ;
    let snap = || Snap {
        id: 0,
        seq: 0,
        t: now,
        pos: sim.pos,
        vel: sim.v,
        q: sim.q,
        anim: Anim::from_sim(&sim),
        aircraft: me,
        flags: (if sim.crashed { proto::FLAG_CRASHED } else { 0 })
            | (if sim.fs.on_ground { proto::FLAG_ON_GROUND } else { 0 })
            | (if game.screen != Screen::Flying { proto::FLAG_IDLE } else { 0 }),
    };
    let mut lost = None;
    let mut retry = net.retry;
    let name = net.name.clone();
    let seq = net.seq;
    match &mut net.role {
        Role::Client { server, id, heard, hello_t, hosting } => {
            let hosted = hosting.as_ref().map(|h| h.addr.clone());
            let server = *server;
            if now - *heard > TIMEOUT {
                let retrying = retry.map(|r| r.1);
                lost = Some(match (id.is_some(), retrying) {
                    (true, _) if hosted.is_none() => {
                        retry = Some((server, 1, now + RETRY_AFTER));
                        format!("Lost the connection to {server}; trying again…")
                    }
                    (true, _) => format!("Lost the connection to {server}"),
                    (false, Some(n)) if n < RETRIES => {
                        retry = Some((server, n + 1, now + RETRY_AFTER));
                        format!("No answer from {server}; trying again…")
                    }
                    (false, Some(_)) => {
                        retry = None;
                        format!("Couldn't get back to {server}. Join again from the menu.")
                    }
                    (false, None) => format!("Couldn't reach {server}: is the game hosted there, and is UDP port {} open?", server.port()),
                });
            } else if id.is_none() {
                if now - *hello_t >= HELLO_EVERY {
                    *hello_t = now;
                    net.send(server, &proto::encode(&Msg::Hello { name, aircraft: me }));
                }
            } else if due {
                let id = id.unwrap();
                net.send(server, &proto::encode(&Msg::State(Snap { id, seq, ..snap() })));
                let n = net.roster.len().max(1);
                let s = if n == 1 { "" } else { "s" };
                net.status = match hosted {
                    Some(a) => format!("Hosting · others join {a} · {n} pilot{s}"),
                    None => format!("Connected to {server} · {n} pilot{s}"),
                };
            }
        }
        Role::Off => {}
    }
    net.retry = retry;
    if due && net.active() {
        net.send_t = now;
        net.seq = net.seq.wrapping_add(1);
    }
    if let Some(msg) = lost {
        net.role = Role::Off;
        net.socket = None;
        net.roster.clear();
        net.status = msg.clone();
        game.notice(msg);
        for (e, _) in &remotes {
            commands.entity(e).despawn();
        }
        for (e, _) in &tags {
            commands.entity(e).despawn();
        }
        return;
    }

    // what we heard
    let my_id = net.my_id();
    let mut by_id: HashMap<u16, Mut<Remote>> = HashMap::new();
    let mut ents: HashMap<u16, Entity> = HashMap::new();
    for (e, r) in remotes.iter_mut() {
        ents.insert(r.id, e);
        by_id.insert(r.id, r);
    }
    let mut kit = kit;
    for m in local {
        match m {
            Msg::State(s) if Some(s.id) != my_id => {
                let look = Look::of(aircraft::ALL[s.aircraft as usize % aircraft::ALL.len()]);
                // they changed type: drop the old model, the next state brings the new one
                if let Some(&e) = ents.get(&s.id)
                    && models.get(e).is_ok_and(|m| m.0 != look)
                    && by_id.contains_key(&s.id)
                {
                    commands.entity(e).despawn();
                    by_id.remove(&s.id);
                    ents.remove(&s.id);
                    continue;
                }
                if let Some(r) = by_id.get_mut(&s.id) {
                    r.track.push(s, now);
                } else if let Some(kit) = kit.as_deref_mut() {
                    if ents.contains_key(&s.id) {
                        continue; // spawned earlier this frame
                    }
                    let mut track = Track::default();
                    track.push(s, now);
                    let e = spawn_craft(&mut commands, &mut meshes, &mut mats, kit, look, Pose { pos: s.pos, q: s.q }, s.anim);
                    commands.entity(e).insert((Remote { id: s.id, track }, Visibility::Hidden));
                    ents.insert(s.id, e);
                    if tags.iter().any(|(_, t)| t.0 == s.id) {
                        continue;
                    }
                    commands.spawn((
                        NameTag(s.id),
                        Text::new(net.name_of(s.id)),
                        fonts.semi(16.0),
                        TextColor(crate::ui::SKY),
                        TextShadow::default(),
                        Node { position_type: PositionType::Absolute, ..default() },
                        Visibility::Hidden,
                        GlobalZIndex(1),
                    ));
                }
            }
            Msg::Roster(list) => {
                // anyone no longer listed is gone (covers a missed Bye)
                for (id, e) in &ents {
                    if !list.iter().any(|x| x.id == *id) {
                        commands.entity(*e).despawn();
                    }
                }
                for (e, t) in &tags {
                    if !list.iter().any(|x| x.id == t.0) {
                        commands.entity(e).despawn();
                    }
                }
                net.roster = list;
            }
            Msg::Chat { id, text } => {
                let from = net.name_of(id);
                // join / leave notices come from the relay about the pilot concerned
                let from = if text.ends_with(" joined") || text.ends_with(" left") { "Server".to_string() } else { from };
                let t = sim.time;
                game.radio(from, text, t);
            }
            Msg::Score { id, airport, score, fpm } => {
                let better = net.best.get(&id).is_none_or(|b| score > b.0);
                if better {
                    net.best.insert(id, (score, fpm, airport));
                }
            }
            Msg::Bye { id } => {
                if let Some(e) = ents.remove(&id) {
                    commands.entity(e).despawn();
                }
                for (e, t) in &tags {
                    if t.0 == id {
                        commands.entity(e).despawn();
                    }
                }
                if id == HOST_ID && net.hosting().is_none() {
                    let s = "The host ended the game".to_string();
                    net.role = Role::Off;
                    net.socket = None;
                    net.roster.clear();
                    net.status = s.clone();
                    game.notice(s);
                    for e in ents.values() {
                        commands.entity(*e).despawn();
                    }
                    for (e, _) in &tags {
                        commands.entity(e).despawn();
                    }
                    break;
                }
            }
            _ => {}
        }
    }
}

fn leave(net: &mut Net) {
    if let Role::Client { server, id: Some(id), .. } = &net.role {
        net.send(*server, &proto::encode(&Msg::Bye { id: *id }));
    }
    // dropping the role stops a hosted relay, which says goodbye to everyone
    net.role = Role::Off;
    net.best.clear();
    net.socket = None;
    net.roster.clear();
}

fn goodbye(mut exit: MessageReader<AppExit>, mut net: ResMut<Net>) {
    if exit.read().next().is_some() && net.active() {
        leave(&mut net);
    }
}

fn follow_remotes(time: Res<Time<Real>>, mut q: Query<(&Remote, &mut Pose, &mut Anim, &mut Visibility)>) {
    let now = time.elapsed_secs_f64();
    for (r, mut pose, mut anim, mut vis) in &mut q {
        let Some(s) = r.track.sample(now) else { continue };
        let stale = r.track.age(now) > 2.0;
        let show = s.flags & proto::FLAG_IDLE == 0 && !stale;
        vis.set_if_neq(if show { Visibility::Inherited } else { Visibility::Hidden });
        *pose = Pose { pos: s.pos, q: s.q };
        anim.set_if_neq(s.anim);
    }
}

/// Whether we may watch someone else: after a crash (the result card), or stopped on the ground. Our own aircraft
/// needs the terrain under it while it flies, and the terrain streams around whoever the camera follows.
pub fn may_watch(game: &Game, sim: &Sim) -> bool {
    game.screen == Screen::Card || (game.screen == Screen::Flying && sim.fs.on_ground && sim.fs.speed < 2.0)
}

/// Tab: watch the next pilot, and after the last one our own aircraft again (see `may_watch`); it ends when that
/// pilot leaves or we start moving.
fn spectate(keys: Res<ButtonInput<KeyCode>>, game: Res<Game>, sim: Res<Sim>, mut net: ResMut<Net>, mut watch: ResMut<crate::camera::Spectate>, remotes: Query<(Entity, &Remote, &Visibility)>, mut last_screen: Local<Option<Screen>>) {
    // a new screen (fly again, back to the menu) starts on our own aircraft
    let fresh = game.is_changed() && *last_screen != Some(game.screen);
    *last_screen = Some(game.screen);
    let allowed = may_watch(&game, &sim) && net.active() && !fresh;
    let mut ids: Vec<(u16, Entity)> = remotes.iter().filter(|(_, _, v)| **v != Visibility::Hidden).map(|(e, r, _)| (r.id, e)).collect();
    ids.sort_by_key(|x| x.0);
    let current = watch.0.and_then(|e| ids.iter().position(|x| x.1 == e));
    if !allowed || (watch.0.is_some() && current.is_none()) {
        watch.0 = None;
    } else if keys.just_pressed(KeyCode::Tab) {
        let next = match current {
            None => ids.first(),
            Some(i) => ids.get(i + 1),
        };
        watch.0 = next.map(|x| x.1);
    }
    let w = watch.0.and_then(|e| ids.iter().find(|x| x.1 == e)).map(|x| x.0);
    if net.watching != w {
        net.watching = w;
    }
}

/// Look this far ahead for a conflict (s), and call it one inside this distance (m) or this height (m).
const TRAFFIC_LOOKAHEAD: f64 = 25.0;
const TRAFFIC_MISS: f64 = 300.0;
const TRAFFIC_VERT: f64 = 150.0;

/// Closest approach of two aircraft flying straight: (seconds from now, clamped to the look-ahead; distance).
pub fn closest_approach(rel_pos: bevy::math::DVec3, rel_vel: bevy::math::DVec3) -> (f64, f64) {
    let vv = rel_vel.length_squared();
    let t = if vv < 1e-6 { 0.0 } else { (-rel_pos.dot(rel_vel) / vv).clamp(0.0, TRAFFIC_LOOKAHEAD) };
    (t, (rel_pos + rel_vel * t).length())
}

/// "2 o'clock" from our heading (degrees true) and the bearing to the other aircraft (degrees true).
pub fn clock(heading: f64, bearing: f64) -> u32 {
    let rel = (bearing - heading).rem_euclid(360.0);
    let h = (rel / 30.0).round() as u32 % 12;
    if h == 0 { 12 } else { h }
}

/// A simple collision-avoidance alert: the nearest pilot we'd pass within `TRAFFIC_MISS` in the next
/// `TRAFFIC_LOOKAHEAD` seconds, by clock position and above or below. Only in the air.
fn traffic(mut game: ResMut<Game>, sim: Res<Sim>, net: Res<Net>, q: Query<(&Remote, &Pose, &Visibility)>) {
    let mut found: Option<(f64, String)> = None;
    if game.screen == Screen::Flying && !sim.crashed && !sim.fs.on_ground {
        let me = sim.geo();
        let to_local = crate::geo::ecef_to_local(me.lat, me.lon);
        for (r, pose, vis) in &q {
            let Some(s) = r.track.latest() else { continue };
            if *vis == Visibility::Hidden || s.flags & (proto::FLAG_ON_GROUND | proto::FLAG_CRASHED) != 0 {
                continue;
            }
            let rel = to_local * (pose.pos - sim.pos);
            if rel.length() > 15_000.0 {
                continue;
            }
            let (t, miss) = closest_approach(rel, to_local * (s.vel - sim.v));
            let vert = (rel + to_local * (s.vel - sim.v) * t).y;
            if miss < TRAFFIC_MISS && vert.abs() < TRAFFIC_VERT && found.as_ref().is_none_or(|f| t < f.0) {
                let bearing = rel.x.atan2(-rel.z).to_degrees();
                let o = clock(sim.heading_deg(), bearing);
                let level = if rel.y > 60.0 { "high" } else if rel.y < -60.0 { "low" } else { "same height" };
                found = Some((t, format!("Traffic: {} at {o} o'clock, {level}, {:.1} nm. Turn or change height.", net.name_of(r.id), rel.length() / 1852.0)));
            }
        }
    }
    let msg = found.map(|f| f.1);
    if game.traffic != msg {
        game.traffic = msg;
    }
}

/// Keep the game's list of the other pilots (for the tower) up to date, a few times a second.
fn tell_tower(mut game: ResMut<Game>, net: Res<Net>, time: Res<Time<Real>>, q: Query<(&Remote, &Pose, &Visibility)>, mut last: Local<f64>) {
    let now = time.elapsed_secs_f64();
    if now - *last < 0.25 {
        return;
    }
    *last = now;
    let mut others = vec![];
    for (r, pose, vis) in &q {
        let Some(s) = r.track.latest() else { continue };
        if *vis == Visibility::Hidden || s.flags & proto::FLAG_CRASHED != 0 {
            continue;
        }
        let g = crate::geo::from_ecef(pose.pos);
        let up = crate::geo::to_ecef(g.lat, g.lon, 1.0) - crate::geo::to_ecef(g.lat, g.lon, 0.0);
        others.push(crate::game::Other { name: net.name_of(r.id), lat: g.lat, lon: g.lon, alt: g.h, vs: s.vel.dot(up), on_ground: s.flags & proto::FLAG_ON_GROUND != 0 });
    }
    if game.others != others {
        game.others = others;
    }
}

/// Two aircraft closer than this (m, centre to centre) have hit each other. About a wingspan.
pub const COLLIDE_M: f64 = 11.0;

/// Whether a moving aircraft at `a` hits one at `b`: close enough, and not both sitting still (parked side by
/// side on an apron is fine).
pub fn collides(a: bevy::math::DVec3, b: bevy::math::DVec3, speed_a: f64, speed_b: f64) -> bool {
    (a - b).length() < COLLIDE_M && speed_a.max(speed_b) > 3.0
}

/// Each game checks its own aircraft against the others' drawn positions; both sides see the same picture
/// to within the smoothing delay, so both crash.
fn collide(net: Res<Net>, game: Res<Game>, mut sim: ResMut<Sim>, q: Query<(&Remote, &Pose, &Visibility)>) {
    if game.screen != Screen::Flying || sim.crashed || !net.active() {
        return;
    }
    for (r, pose, vis) in &q {
        if *vis == Visibility::Hidden {
            continue;
        }
        let other = r.track.latest().map_or(0.0, |s| s.vel.length());
        if r.track.latest().is_some_and(|s| s.flags & proto::FLAG_CRASHED != 0) {
            continue;
        }
        if collides(sim.pos, pose.pos, sim.v.length(), other) {
            let who = net.name_of(r.id);
            sim.crash(&format!("Collided with {who}."));
            return;
        }
    }
}

/// Name tags over the others, with their distance; hidden behind us and past 40 km.
fn tags(
    net: Res<Net>,
    sim: Res<Sim>,
    origin: Res<RenderOrigin>,
    cams: Query<(&Camera, &GlobalTransform), With<Camera3d>>,
    remotes: Query<(&Remote, &Pose, &Visibility), Without<NameTag>>,
    mut tags: Query<(&NameTag, &mut Node, &mut Text, &mut Visibility), Without<Remote>>,
) {
    let Ok((cam, cam_t)) = cams.single() else { return };
    let size = cam.logical_viewport_size().unwrap_or(Vec2::ONE).max(Vec2::ONE);
    for (tag, mut node, mut text, mut vis) in &mut tags {
        let Some((_, pose, rvis)) = remotes.iter().find(|(r, ..)| r.id == tag.0) else {
            *vis = Visibility::Hidden;
            continue;
        };
        let d = (pose.pos - sim.pos).length();
        let world = origin.local(pose.pos) + Vec3::Y * 6.0;
        let on = *rvis != Visibility::Hidden && d < 40_000.0;
        match cam.world_to_viewport(cam_t, world) {
            Ok(p) if on => {
                *vis = Visibility::Inherited;
                node.left = Val::Percent(100.0 * p.x / size.x);
                node.top = Val::Percent(100.0 * p.y / size.y);
                let dist = if d < 1852.0 { format!("{:.0} m", d) } else { format!("{:.1} nm", d / 1852.0) };
                let ty = remotes.iter().find(|(r, ..)| r.id == tag.0).and_then(|(r, ..)| r.track.latest()).map(|l| aircraft::ALL[l.aircraft as usize % aircraft::ALL.len()].short).unwrap_or("");
                let s = format!("{} · {ty} · {dist}", net.name_of(tag.0));
                if text.0 != s {
                    text.0 = s;
                }
            }
            _ => *vis = Visibility::Hidden,
        }
    }
}

/// `circuit --server [port]`: the relay alone, no window. Ctrl-C to stop.
pub fn run_server(port: u16) -> std::io::Result<()> {
    let sock = UdpSocket::bind(("0.0.0.0", port))?;
    println!("Circuit relay listening on UDP port {port}. Players join with: circuit --join <this machine's address>:{port}");
    let host = std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_else(|_| "Server".into());
    serve(sock, port, &format!("{host} server"), None, true)
}

/// The relay loop, for the headless server and a hosting game's thread: forward, time out, beacon on the LAN
/// as `name`, until `stop` (then tell everyone the game is over).
fn serve(sock: UdpSocket, port: u16, name: &str, stop: Option<Arc<AtomicBool>>, log: bool) -> std::io::Result<()> {
    sock.set_read_timeout(Some(std::time::Duration::from_millis(20)))?;
    // the game shows up in the menu's list of games on the local network
    let beacon = UdpSocket::bind(("0.0.0.0", 0)).and_then(|s| s.set_broadcast(true).map(|_| s)).ok();
    let mut beacon_t = f64::NEG_INFINITY;
    let start = std::time::Instant::now();
    let mut relay = Relay::new(None);
    let mut buf = [0u8; 2048];
    let mut last_count = 0;
    loop {
        if stop.as_ref().is_some_and(|s| s.load(Ordering::Relaxed)) {
            for o in relay.farewell() {
                if let Out::Send(a, b) = o {
                    let _ = sock.send_to(&b, a);
                }
            }
            return Ok(());
        }
        let now = start.elapsed().as_secs_f64();
        let mut outs = vec![];
        match sock.recv_from(&mut buf) {
            Ok((n, from)) => outs.extend(relay.receive(from, &buf[..n], now)),
            Err(e) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut | ErrorKind::ConnectionReset | ErrorKind::Interrupted) => {}
            Err(e) => return Err(e),
        }
        outs.extend(relay.tick(now));
        if now - beacon_t >= 1.0
            && let Some(b) = &beacon
        {
            beacon_t = now;
            let bytes = lan::encode(&lan::Beacon { name: name.to_string(), port, pilots: relay.peer_count().min(255) as u8 });
            let _ = b.send_to(&bytes, (std::net::Ipv4Addr::BROADCAST, lan::BEACON_PORT));
            let _ = b.send_to(&bytes, (std::net::Ipv4Addr::LOCALHOST, lan::BEACON_PORT));
        }
        for o in outs {
            if let Out::Send(a, b) = o {
                let _ = sock.send_to(&b, a);
            }
        }
        if log && relay.peer_count() != last_count {
            last_count = relay.peer_count();
            let names: Vec<_> = relay.roster().into_iter().map(|e| e.name).collect();
            println!("{} pilot(s): {}", last_count, names.join(", "));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(s: &str) -> NetArgs {
        NetArgs::parse(s.split_whitespace().map(String::from))
    }

    #[test]
    fn parses_the_command_line() {
        assert_eq!(args("circuit"), NetArgs::default());
        assert_eq!(args("circuit --host").host, Some(DEFAULT_PORT));
        assert_eq!(args("circuit --host 5000 --name Ice").host, Some(5000));
        assert_eq!(args("circuit --host 5000 --name Ice").name.as_deref(), Some("Ice"));
        assert_eq!(args("circuit --join 10.0.0.2:5000").join.as_deref(), Some("10.0.0.2:5000"));
        assert_eq!(args("circuit --server").server, Some(DEFAULT_PORT));
        assert_eq!(args("circuit --server 9000").server, Some(9000));
    }

    #[test]
    fn resolves_with_and_without_a_port() {
        assert_eq!(resolve("127.0.0.1"), Some(SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT))));
        assert_eq!(resolve("127.0.0.1:5000"), Some(SocketAddr::from(([127, 0, 0, 1], 5000))));
        assert_eq!(resolve(" 127.0.0.1 "), Some(SocketAddr::from(([127, 0, 0, 1], DEFAULT_PORT))));
        assert!(resolve("localhost").is_some());
        assert_eq!(resolve(""), None);
    }

    #[test]
    fn closest_approach_of_head_on_and_diverging_traffic() {
        use bevy::math::DVec3;
        // 2 km ahead, closing at 200 m/s, offset 100 m: closest in 10 s at 100 m
        let (t, d) = closest_approach(DVec3::new(100.0, 0.0, -2000.0), DVec3::new(0.0, 0.0, 200.0));
        assert!((t - 10.0).abs() < 1e-9 && (d - 100.0).abs() < 1e-9);
        // moving apart: closest is now
        let (t, d) = closest_approach(DVec3::new(0.0, 0.0, -500.0), DVec3::new(0.0, 0.0, -50.0));
        assert_eq!(t, 0.0);
        assert!((d - 500.0).abs() < 1e-9);
    }

    #[test]
    fn clock_positions() {
        assert_eq!(clock(0.0, 0.0), 12);
        assert_eq!(clock(0.0, 90.0), 3);
        assert_eq!(clock(90.0, 0.0), 9);
        assert_eq!(clock(350.0, 20.0), 1);
        assert_eq!(clock(0.0, 185.0), 6);
    }

    #[test]
    fn collisions_need_closeness_and_motion() {
        use bevy::math::DVec3;
        let a = DVec3::new(6.4e6, 0.0, 0.0);
        assert!(collides(a, a + DVec3::Y * 5.0, 50.0, 0.0));
        assert!(!collides(a, a + DVec3::Y * 5.0, 0.0, 0.0), "parked side by side");
        assert!(!collides(a, a + DVec3::Y * 30.0, 200.0, 200.0));
    }

    #[test]
    fn leaderboard_ranks_the_best_three() {
        let mut net = Net { role: Role::Off, socket: None, roster: vec![], status: String::new(), name: "Me".into(), seq: 0, send_t: 0.0, request: None, placed: false, watching: None, best: HashMap::new(), retry: None };
        assert_eq!(net.leaderboard(), "");
        for (id, s) in [(1u16, 500), (2, 900), (3, 700), (4, 100)] {
            net.roster.push(RosterEntry { id, name: format!("P{id}"), aircraft: 0 });
            net.best.insert(id, (s, 200, "KSFO".into()));
        }
        assert_eq!(net.leaderboard(), "Best landings: P2 900 KSFO · P3 700 KSFO · P1 500 KSFO");
    }

    #[test]
    fn aircraft_indices_match_the_list() {
        for (i, a) in aircraft::ALL.iter().enumerate() {
            assert_eq!(aircraft_index(a) as usize, i);
        }
    }

    #[test]
    fn two_clients_see_each_other_through_a_real_server() {
        use std::time::{Duration, Instant};
        let port = { UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port() };
        std::thread::spawn(move || run_server(port));
        std::thread::sleep(Duration::from_millis(200));
        let server: SocketAddr = format!("127.0.0.1:{port}").parse().unwrap();
        let client = || {
            let s = UdpSocket::bind("127.0.0.1:0").unwrap();
            s.set_read_timeout(Some(Duration::from_millis(100))).unwrap();
            s
        };
        let wait_for = |s: &UdpSocket, want: &dyn Fn(&Msg) -> bool, resend: &dyn Fn()| -> Msg {
            let end = Instant::now() + Duration::from_secs(3);
            let mut buf = [0u8; 2048];
            while Instant::now() < end {
                resend();
                if let Ok((n, _)) = s.recv_from(&mut buf)
                    && let Some(m) = proto::decode(&buf[..n])
                    && want(&m)
                {
                    return m;
                }
            }
            panic!("timed out");
        };
        let (a, b) = (client(), client());
        let hello = |s: &UdpSocket, name: &str| {
            let m = wait_for(s, &|m| matches!(m, Msg::Welcome { .. }), &|| {
                s.send_to(&proto::encode(&Msg::Hello { name: name.into(), aircraft: 1 }), server).unwrap();
            });
            let Msg::Welcome { id } = m else { unreachable!() };
            id
        };
        let ida = hello(&a, "A");
        let _idb = hello(&b, "B");
        let snap = Snap { id: ida, seq: 1, t: 1.0, pos: bevy::math::DVec3::new(1.0, 2.0, 3.0), vel: bevy::math::DVec3::ZERO, q: bevy::math::DQuat::IDENTITY, anim: Anim::default(), aircraft: 1, flags: 0 };
        let seq = std::cell::Cell::new(1u32);
        let got = wait_for(&b, &|m| matches!(m, Msg::State(_)), &|| {
            seq.set(seq.get() + 1);
            a.send_to(&proto::encode(&Msg::State(Snap { seq: seq.get(), ..snap })), server).unwrap();
        });
        let Msg::State(s) = got else { unreachable!() };
        assert_eq!((s.id, s.pos), (ida, snap.pos));
        let Msg::Roster(r) = wait_for(&b, &|m| matches!(m, Msg::Roster(r) if r.len() == 2), &|| {}) else { unreachable!() };
        assert_eq!(r.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["A", "B"]);
    }

    #[test]
    fn a_hosted_relay_runs_on_its_own_and_says_goodbye_when_dropped() {
        use std::time::{Duration, Instant};
        let h = host(0, "Host".into()).unwrap();
        let server = SocketAddr::from(([127, 0, 0, 1], h.port));
        let c = UdpSocket::bind("127.0.0.1:0").unwrap();
        c.set_read_timeout(Some(Duration::from_millis(50))).unwrap();
        let mut buf = [0u8; 2048];
        let mut wait = |want: &dyn Fn(&Msg) -> bool, poke: &dyn Fn()| {
            let end = Instant::now() + Duration::from_secs(3);
            while Instant::now() < end {
                poke();
                if let Ok((n, _)) = c.recv_from(&mut buf)
                    && let Some(m) = proto::decode(&buf[..n])
                    && want(&m)
                {
                    return true;
                }
            }
            false
        };
        assert!(wait(&|m| matches!(m, Msg::Welcome { .. }), &|| {
            c.send_to(&proto::encode(&Msg::Hello { name: "A".into(), aircraft: 0 }), server).unwrap();
        }));
        drop(h);
        assert!(wait(&|m| *m == Msg::Bye { id: HOST_ID }, &|| {}));
    }
}
