//! The game layer, ported from src/game.js: the menu / flying / result-card flow, start positions at real
//! airports, the tower (taxi clearances, take-off and landing clearances, taxi-in to a stand), the flight plan,
//! landing scores and saved settings, plus every in-flight key that isn't a flight control. One more start puts
//! the jet on the catapult of the carrier in the Bay (fleet.rs).

use std::collections::HashMap;

use bevy::math::DVec2;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::aircraft::{self, Aircraft, Class, KT};
use crate::airports::{Airport, AirportSet, Airports, Pave, PAVE_H};
use crate::craft::{HALF_LEN, HALF_SPAN};
use crate::fleet::{self, FLEET};
use crate::flight;
use crate::geo;
use crate::input::Controls;
use crate::origin::Frame;
use crate::plan::{self, Plan};
use crate::sim::{surface, Cat, Sim, SimEvent, Surface, Under};
use crate::taxi::{TaxiGraphs, TaxiRoute};
use crate::tiles::TileCache;

pub const CALLSIGN: &str = "Circuit 1";
/// Who you talk to on the boat.
const BOAT: &str = "Carrier";
/// Room kept between a parked aircraft and the nearest building, metres.
const STAND_CLEARANCE: f64 = 2.0;
/// T on final: this far before the aiming point, on the glide slope, at the aircraft's approach speed.
const FINAL_DIST: f64 = 8000.0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    Menu,
    Flying,
    Card,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StartKind {
    Parking,
    Runway,
    Approach,
    /// On catapult 1 of the carrier in the Bay, whatever airport is selected.
    Carrier,
}

impl StartKind {
    pub const ALL: [StartKind; 4] = [StartKind::Parking, StartKind::Runway, StartKind::Approach, StartKind::Carrier];
    pub fn label(self) -> &'static str {
        match self {
            StartKind::Parking => "Parking",
            StartKind::Runway => "Runway",
            StartKind::Approach => "Approach",
            StartKind::Carrier => "Carrier",
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            StartKind::Parking => "P",
            StartKind::Runway => "U",
            StartKind::Approach => "A",
            StartKind::Carrier => "K",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Atc {
    None,
    TaxiOut,
    Cleared,
    Airborne,
    TaxiIn,
    Parked,
}

/// The departure: airport, runway, end, and the graph node where you line up.
#[derive(Clone, Copy, Debug)]
pub struct Dep {
    pub airport: usize,
    pub runway: usize,
    pub end: usize,
    pub goal: Option<usize>,
}

#[derive(Clone, Debug)]
pub struct RadioMsg {
    pub from: String,
    pub msg: String,
    pub t: f64,
    pub me: bool,
}

#[derive(Clone, Debug)]
pub struct Card {
    pub title: String,
    pub text: String,
    pub good: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Td {
    pub fpm: f64,
    pub off: f64,
    pub airport: usize,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Settings {
    pub sens: f64,
    /// The aircraft's id (aircraft.rs); missing in files saved before there was a choice.
    #[serde(default = "default_aircraft")]
    pub aircraft: String,
}

fn default_aircraft() -> String {
    aircraft::F18.id.into()
}

impl Default for Settings {
    fn default() -> Self {
        Self { sens: 1.0, aircraft: default_aircraft() }
    }
}

/// Where a best landing is kept: per aircraft and airport. The Hornet keeps the bare ident, so the records from
/// before there was a choice of aircraft stay its own.
pub fn best_key(ac: &Aircraft, ident: &str) -> String {
    if std::ptr::eq(ac, &aircraft::F18) { ident.to_string() } else { format!("{}:{ident}", ac.id) }
}

#[derive(Serialize, Deserialize, Clone, Copy, Debug)]
pub struct Best {
    pub score: i32,
    pub fpm: i32,
}

#[derive(Resource)]
pub struct Game {
    pub screen: Screen,
    /// Selected airport (index into the airport list) and start position.
    pub sel: usize,
    pub start: StartKind,
    pub resumable: bool,
    /// The airport the current flight belongs to (where it started or last landed).
    pub site: usize,
    pub atc: Atc,
    pub cleared: bool,
    pub dep: Option<Dep>,
    pub stand: Option<(usize, usize)>,
    pub incursion: bool,
    pub landings: u32,
    pub td: Option<Td>,
    pub plan: Option<Plan>,
    pub plan_dest: Option<usize>,
    pub log: Vec<RadioMsg>,
    /// The last few radio lines shown over the view, with their age in seconds.
    pub toasts: Vec<(RadioMsg, f64)>,
    pub notice: String,
    pub notice_t: f64,
    pub report: Option<(String, String)>,
    pub report_t: f64,
    pub card: Option<Card>,
    pub settings: Settings,
    pub bests: HashMap<String, Best>,
    pub show_keys: bool,
    pub muted: bool,
    pub efb_open: bool,
}

impl Game {
    pub fn notice(&mut self, msg: impl Into<String>) {
        self.notice = msg.into();
        self.notice_t = 2.5;
    }

    pub fn radio(&mut self, from: impl Into<String>, msg: impl Into<String>, t: f64) {
        let m = RadioMsg { from: from.into(), msg: msg.into(), t, me: false };
        self.log.push(m.clone());
        self.toasts.insert(0, (m, 0.0));
        self.toasts.truncate(3);
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }

    /// Our side of the conversation: goes to the flight bag's log only.
    pub fn me(&mut self, msg: impl Into<String>, t: f64) {
        self.log.push(RadioMsg { from: CALLSIGN.into(), msg: msg.into(), t, me: true });
        if self.log.len() > 60 {
            self.log.remove(0);
        }
    }

    /// The aircraft chosen in the menu.
    pub fn aircraft(&self) -> &'static Aircraft {
        aircraft::by_id(&self.settings.aircraft)
    }

    pub fn set_aircraft(&mut self, ac: &'static Aircraft) {
        self.settings.aircraft = ac.id.into();
        save_json("settings.json", &self.settings);
    }

    pub fn set_sens(&mut self, v: f64, announce: bool) {
        self.settings.sens = ((v.clamp(0.3, 2.0)) * 20.0).round() / 20.0;
        save_json("settings.json", &self.settings);
        if announce {
            self.notice(format!("Control sensitivity {:.0}%", self.settings.sens * 100.0));
        }
    }
}

/* ---------- saved files ---------- */

fn load_json<T: for<'de> Deserialize<'de>>(name: &str) -> Option<T> {
    let bytes = std::fs::read(crate::paths::data_dir()?.join(name)).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn save_json<T: Serialize>(name: &str, v: &T) {
    let Some(dir) = crate::paths::data_dir() else { return };
    let _ = std::fs::create_dir_all(&dir);
    if let Ok(s) = serde_json::to_vec_pretty(v) {
        let _ = std::fs::write(dir.join(name), s);
    }
}

/* ---------- plugin ---------- */

pub struct GamePlugin;

impl Plugin for GamePlugin {
    fn build(&self, app: &mut App) {
        app.insert_resource(Game {
            screen: Screen::Menu,
            sel: 0,
            start: StartKind::Parking,
            resumable: false,
            site: 0,
            atc: Atc::None,
            cleared: false,
            dep: None,
            stand: None,
            incursion: false,
            landings: 0,
            td: None,
            plan: None,
            plan_dest: None,
            log: vec![],
            toasts: vec![],
            notice: String::new(),
            notice_t: 0.0,
            report: None,
            report_t: 0.0,
            card: None,
            settings: load_json("settings.json").unwrap_or_default(),
            bests: load_json("bests.json").unwrap_or_default(),
            show_keys: true,
            muted: false,
            efb_open: false,
        })
        .add_systems(Startup, setup)
        .add_systems(Update, (keys.in_set(Frame::Input), (events, watch).chain().after(Frame::Input).before(Frame::Follow)));
    }
}

/// Before the airports load: the old open-water spawn over the Bay (the menu covers it).
pub fn default_start() -> Sim {
    Sim::airborne(&aircraft::F18, 37.585, -122.215, 1500.0, 315.0, 160.0, 0.03, 0.03, 0.3)
}

/// Airports in menu order: the airline fields first, then by name.
pub fn menu_order(airports: &AirportSet) -> Vec<usize> {
    let rank = |i: usize| {
        let ap = &airports.list[i];
        let longest = ap.runways.iter().map(|r| r.length).fold(0.0, f64::max);
        (-(longest / 500.0).round() as i64, ap.name.clone())
    };
    let mut v: Vec<usize> = (0..airports.list.len()).collect();
    v.sort_by_key(|&i| rank(i));
    v
}

fn setup(mut game: ResMut<Game>, airports: Res<Airports>, mut ctx: StartCtx) {
    let set = &airports.0;
    game.sel = set.list.iter().position(|a| a.ident == "KSFO").unwrap_or(0);
    if !set.list.is_empty() {
        reset(&mut game, set, &mut ctx);
    }
}

/// Everything a restart touches besides the game and the airports.
#[derive(bevy::ecs::system::SystemParam)]
pub struct StartCtx<'w> {
    pub sim: ResMut<'w, Sim>,
    pub graphs: ResMut<'w, TaxiGraphs>,
    pub route: ResMut<'w, TaxiRoute>,
    pub cache: Res<'w, TileCache>,
    pub airports: Res<'w, Airports>,
}

/// Put the jet at the selected start and reset the flight's game state.
pub fn reset(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx) {
    let ai = game.sel;
    let ap = &set.list[ai];
    let ac = game.aircraft();
    game.site = ai;
    game.atc = Atc::None;
    game.cleared = false;
    game.stand = None;
    game.incursion = false;
    game.landings = 0;
    game.td = None;
    game.card = None;
    game.report = None;
    ctx.route.set(None);
    let Some((rw, end)) = ap.departure_end() else { return };
    let goal = ctx.graphs.get(&ctx.airports, ai).lineup_node(ap, rw, end);
    game.dep = Some(Dep { airport: ai, runway: rw, end, goal });
    let r = &ap.runways[rw];
    let ground = ap.elev + PAVE_H;

    let mut start = game.start;
    if start == StartKind::Parking && ap.stands.is_empty() {
        start = StartKind::Runway;
    }
    let parking = if start == StartKind::Parking { parking_spot(ap, ctx, ai, goal) } else { None };
    if start == StartKind::Parking && parking.is_none() {
        start = StartKind::Runway; // no stand with room for the aircraft
    }
    match start {
        StartKind::Parking => {
            // the stand nearest the middle of the field with room for the whole aircraft, facing the way out
            let (si, p, dir) = parking.unwrap();
            let hdg = (dir.x.atan2(dir.y).to_degrees() + 360.0) % 360.0;
            let (lat, lon) = ap.geo_of(p);
            let surf = Surface { h: ground, under: Under::Pavement(Pave::Apron), airport: Some(ai), runway: None };
            *ctx.sim = Sim::parked(ac, lat, lon, ground, hdg, surf);
            game.stand = Some((ai, si));
            taxi_out(game, set, ctx, false);
        }
        StartKind::Carrier => {
            let c = FLEET.carrier();
            let (lat, lon) = c.geo_of(DVec2::new(fleet::CAT_X, fleet::CAT_Y));
            let surf = Surface { h: fleet::DECK_H, under: Under::Deck, airport: None, runway: None };
            let mut sim = Sim::parked(ac, lat, lon, fleet::DECK_H, c.hdg, surf);
            sim.cat = Some(Cat { fired: false, hold: 0.0, left: fleet::CAT_STROKE });
            *ctx.sim = sim;
            game.atc = Atc::Cleared;
            game.cleared = true;
        }
        StartKind::Runway => {
            let (lat, lon) = ap.geo_of(r.threshold(end) + r.dir(end) * 20.0);
            let surf = Surface { h: ground, under: Under::Pavement(Pave::Runway), airport: Some(ai), runway: Some(rw) };
            *ctx.sim = Sim::parked(ac, lat, lon, ground, r.heading_deg(end), surf);
            game.atc = Atc::Cleared;
            game.cleared = true;
        }
        StartKind::Approach => {
            // land the way you'd take off: into the wind
            let (lat, lon) = plan::on_centreline(ap, rw, end, FINAL_DIST);
            let alt = ap.elev + PAVE_H + ac.gear_h + FINAL_DIST * plan::GLIDE_DEG.to_radians().tan();
            let glide = plan::GLIDE_DEG.to_radians();
            let speed = ac.approach_kt / KT;
            // gear down, landing flaps, nose at the alpha for the approach speed, power for the glide path
            let mut probe = flight::State::new(ac);
            (probe.alt, probe.gear, probe.gear_pos) = (alt, true, 1.0);
            flight::snap_flaps(&mut probe, ac.flaps.settings.len() - 1);
            let (alpha, thr) = (flight::alpha_for(&probe, speed), flight::throttle_for(&probe, speed, -glide));
            let mut sim = Sim::airborne(ac, lat, lon, alt, r.heading_deg(end), speed, alpha - glide, -glide, thr);
            sim.fs.gear = true;
            sim.fs.gear_pos = 1.0;
            flight::snap_flaps(&mut sim.fs, ac.flaps.settings.len() - 1);
            sim.surf = surface(&ctx.cache, set, lat, lon);
            *ctx.sim = sim;
            game.atc = Atc::Airborne;
        }
    }
    new_plan(game, set);
    if start == StartKind::Approach {
        // the plan is just this approach: IAF (behind us), FAF ahead, then the runway
        let g = ctx.sim.geo();
        let mut p = plan::build_to(set, ai, ai, None, (g.lat, g.lon), Some((rw, end)));
        p.active = 1;
        game.plan = Some(p);
    }
}

/// Where to park at the start: (stand, position, facing). Mapped stand points are often where the nose stops,
/// right against the terminal or under a jet bridge, so the aircraft goes at the first point along its way out
/// (towards the departure runway) where all of it clears the buildings. Stands are tried from the middle of the
/// field outwards.
fn parking_spot(ap: &Airport, ctx: &mut StartCtx, ai: usize, goal: Option<usize>) -> Option<(usize, DVec2, DVec2)> {
    let g = ctx.graphs.get(&ctx.airports, ai);
    let mut order: Vec<usize> = (0..ap.stands.len()).collect();
    order.sort_by(|&a, &b| ap.stands[a].pos.length().total_cmp(&ap.stands[b].pos.length()));
    order.into_iter().take(40).find_map(|si| {
        let p = ap.stands[si].pos;
        let (_, sn) = g.stand_near(ap, p)?;
        let route = g.route_to(p, goal.unwrap_or(sn)).filter(|r| r.len() >= 2).unwrap_or_else(|| vec![p, p + DVec2::Y]);
        clear_spot(ap, &route).map(|(q, dir)| (si, q, dir))
    })
}

/// The first point along `route`, within a hundred metres or so, where the aircraft fits facing along it.
fn clear_spot(ap: &Airport, route: &[DVec2]) -> Option<(DVec2, DVec2)> {
    let (hl, hs) = (HALF_LEN + STAND_CLEARANCE, HALF_SPAN + STAND_CLEARANCE);
    let mut walked = 0.0;
    for w in route.windows(2) {
        let len = w[0].distance(w[1]);
        if len < 0.5 {
            continue;
        }
        let dir = (w[1] - w[0]) / len;
        let mut t = 0.0;
        while t < len {
            let p = w[0] + dir * t;
            if ap.footprint_clear(p, dir, hl, hs) {
                return Some((p, dir));
            }
            t += 2.0;
            walked += 2.0;
            if walked > 120.0 {
                return None;
            }
        }
    }
    None
}

/// A plan from the current site to the chosen destination (or back), with a departure fix while on the ground.
pub fn new_plan(game: &mut Game, set: &AirportSet) {
    let dest = game.plan_dest.unwrap_or(game.site);
    let dep = game.dep.filter(|d| d.airport == game.site).map(|d| (d.runway, d.end));
    let ap = &set.list[game.site];
    game.plan = Some(plan::build(set, game.site, dest, dep, (ap.lat, ap.lon)));
}

/// Choose a destination from the flight bag.
pub fn set_dest(game: &mut Game, set: &AirportSet, sim: &Sim, dest: usize) {
    game.plan_dest = Some(dest);
    if sim.fs.on_ground {
        new_plan(game, set);
    } else {
        let g = sim.geo();
        let origin = game.plan.as_ref().map(|p| p.origin).unwrap_or(game.site);
        game.plan = Some(plan::build(set, origin, dest, None, (g.lat, g.lon)));
    }
    let o = game.plan.as_ref().map(|p| set.list[p.origin].ident.clone()).unwrap_or_default();
    game.notice(format!("Flight plan: {o} to {}", set.list[dest].name));
}

fn tower(set: &AirportSet, i: usize) -> String {
    format!("{} Tower", short_name(&set.list[i].name))
}
fn ground(set: &AirportSet, i: usize) -> String {
    format!("{} Ground", short_name(&set.list[i].name))
}
/// "San Francisco International Airport" -> "San Francisco".
pub fn short_name(name: &str) -> String {
    let mut s = name.to_string();
    for cut in [" International Airport", " Municipal Airport", " Executive Airport", " Regional Airport", " Federal Airfield", " Air Force Base", " County Airport", " Airport", " Field"] {
        if let Some(i) = s.find(cut) {
            s.truncate(i);
            break;
        }
    }
    s.split(" - ").next().unwrap_or(&s).trim().to_string()
}

/// Route the jet from where it is to the departure runway and tell the pilot.
fn taxi_out(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx, announce: bool) {
    let Some(dep) = game.dep else { return };
    let ap = &set.list[dep.airport];
    let g = ctx.sim.geo();
    let here = ap.local(g.lat, g.lon);
    let graph = ctx.graphs.get(&ctx.airports, dep.airport);
    let pts = dep.goal.and_then(|goal| graph.route_to(here, goal));
    let name = ap.runways[dep.runway].ends[dep.end].ident.clone();
    let Some(pts) = pts else {
        game.radio(tower(set, dep.airport), format!("{CALLSIGN}, unable to find you a route. Taxi to a taxiway and call again."), ctx.sim.time);
        return;
    };
    game.atc = Atc::TaxiOut;
    game.cleared = false;
    game.incursion = false;
    ctx.route.set(Some((dep.airport, pts)));
    new_plan(game, set);
    if announce {
        let ty = ctx.sim.fs.ac.radio;
        game.radio(ground(set, dep.airport), format!("{CALLSIGN}, {ty}, taxi to runway {name} via the green lights, hold short."), ctx.sim.time);
    }
}

/// Near the departure runway but not on it.
pub fn in_hold_zone(game: &Game, set: &AirportSet, sim: &Sim) -> bool {
    let Some(dep) = game.dep else { return false };
    if sim.surf.on_runway() {
        return false;
    }
    let ap = &set.list[dep.airport];
    let g = sim.geo();
    let r = &ap.runways[dep.runway];
    let (s, t) = r.frame(ap.local(g.lat, g.lon));
    t.abs() < r.width * 0.5 + 45.0 && s > -60.0 && s < r.length + 60.0
}

/// The airport the jet is at (on the ground, within its fence-ish radius).
fn airfield_here(set: &AirportSet, sim: &Sim) -> Option<usize> {
    if let Some(a) = sim.surf.airport {
        return Some(a);
    }
    let g = sim.geo();
    let (i, d) = set.nearest(g.lat, g.lon)?;
    let (lo, hi) = set.list[i].extent();
    (d < (hi - lo).length() * 0.5 + 600.0).then_some(i)
}

/// T: talk to the tower (or ground), whatever makes sense right now.
pub fn tower_call(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx) {
    let t = ctx.sim.time;
    if !ctx.sim.fs.on_ground {
        let g = ctx.sim.geo();
        let Some((i, _)) = set.nearest(g.lat, g.lon) else { return };
        let ty = ctx.sim.fs.ac.radio;
        game.me(format!("{}, {CALLSIGN}, {ty}, inbound, full stop.", tower(set, i)), t);
        let rwy = match &game.plan {
            Some(p) if p.dest == i => format!("runway {}", set.list[i].runways[p.arr.0].ends[p.arr.1].ident),
            _ => "any runway".into(),
        };
        game.radio(tower(set, i), format!("{CALLSIGN}, {ty}, cleared to land {rwy}. Wind calm."), t);
        return;
    }
    if game.atc == Atc::TaxiOut && in_hold_zone(game, set, &ctx.sim) {
        let name = game.dep.map(|d| set.list[d.airport].runways[d.runway].ends[d.end].ident.clone()).unwrap_or_default();
        game.me(format!("Tower, {CALLSIGN}, holding short runway {name}, ready for departure."), t);
    } else if game.td.is_none() {
        let dest = game.plan_dest.filter(|&d| d != game.site).map(|d| format!(", IFR to {}", set.list[d].name)).unwrap_or_default();
        game.me(format!("Ground, {CALLSIGN}, {}, request taxi{dest}.", ctx.sim.fs.ac.radio), t);
    }
    let Some(site) = airfield_here(set, &ctx.sim) else {
        game.radio("Tower", format!("{CALLSIGN}, you're not at an airfield we can see."), t);
        return;
    };
    if ctx.sim.rollout {
        game.radio(tower(set, site), format!("{CALLSIGN}, slow down and exit the runway first."), t);
        return;
    }
    let dep_name = |game: &Game| game.dep.map(|d| set.list[d.airport].runways[d.runway].ends[d.end].ident.clone()).unwrap_or_default();
    if game.atc == Atc::TaxiOut && in_hold_zone(game, set, &ctx.sim) {
        game.atc = Atc::Cleared;
        game.cleared = true;
        let n = dep_name(game);
        game.radio(tower(set, site), format!("{CALLSIGN}, runway {n}, cleared for takeoff."), t);
        return;
    }
    if game.atc == Atc::Cleared {
        let n = dep_name(game);
        game.radio(tower(set, site), format!("{CALLSIGN}, you're already cleared for takeoff on runway {n}."), t);
        return;
    }
    // a new departure from wherever we are now
    if game.dep.map(|d| d.airport) != Some(site) {
        let ap = &set.list[site];
        if let Some((rw, end)) = ap.departure_end() {
            let goal = ctx.graphs.get(&ctx.airports, site).lineup_node(ap, rw, end);
            game.dep = Some(Dep { airport: site, runway: rw, end, goal });
        }
    }
    game.site = site;
    taxi_out(game, set, ctx, true);
}

fn landing_score(game: &mut Game, set: &AirportSet) -> String {
    let Some(td) = game.td else { return "Landed.".into() };
    let fpm = td.fpm.round() as i32;
    let score = (1000.0 - td.fpm * 0.9 - td.off * 9.0).round().max(0.0) as i32;
    let grade = if fpm < 250 { "Butter-smooth landing" } else if fpm < 500 { "Smooth landing" } else if fpm < 750 { "Firm landing" } else { "Hard but safe landing" };
    let ap = &set.list[td.airport];
    let key = best_key(game.aircraft(), &ap.ident);
    let prev = game.bests.get(&key).copied();
    let mut note = "";
    if prev.is_none_or(|b| score > b.score) {
        game.bests.insert(key, Best { score, fpm });
        save_json("bests.json", &game.bests);
        note = " New best here.";
    }
    format!("{grade} at {}: {fpm} ft/min, {:.1} m off the centerline. Score {score}.{note}", short_name(&ap.name), td.off)
}

/// Slowed down after landing: report, then taxi in to a stand.
fn landed(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx, airport: Option<usize>) {
    if airport.is_none() && ctx.sim.surf.under == Under::Deck {
        game.landings += 1;
        game.td = None;
        game.atc = Atc::None;
        let text = match ctx.sim.wire.take() {
            Some(3) => "Caught the 3 wire: an OK pass. Press R to go back to the catapult.".to_string(),
            Some(w @ (2 | 4)) => format!("Caught the {w} wire: a fair pass. The 3 wire is the target."),
            Some(w) => format!("Caught the {w} wire: low in close. Fly the glide path all the way to the deck."),
            None => "Stopped on the deck without a wire. Lower the hook with H before you land.".to_string(),
        };
        game.report = Some(("Trap".into(), text));
        game.report_t = 9.0;
        return;
    }
    let text = landing_score(game, set);
    game.landings += 1;
    game.td = None;
    game.report = Some(("Landed".into(), text));
    game.report_t = 9.0;
    let Some(ai) = airport else {
        game.atc = Atc::None;
        return;
    };
    game.site = ai;
    if let Some(p) = &mut game.plan
        && p.dest == ai
    {
        p.active = p.wps.len();
    }
    let ap = &set.list[ai];
    let g = ctx.sim.geo();
    let here = ap.local(g.lat, g.lon);
    let graph = ctx.graphs.get(&ctx.airports, ai);
    let found = graph.stand_near(ap, here).and_then(|(si, sn)| graph.route_to(here, sn).map(|pts| (si, pts)));
    let t = ctx.sim.time;
    match found {
        Some((si, pts)) => {
            let id = ap.stands[si].id.clone();
            game.stand = Some((ai, si));
            game.atc = Atc::TaxiIn;
            ctx.route.set(Some((ai, pts)));
            game.radio(tower(set, ai), format!("{CALLSIGN}, welcome to {}. Exit the runway and taxi to stand {id}.", short_name(&ap.name)), t);
        }
        None => {
            game.atc = Atc::None;
            game.radio(tower(set, ai), format!("{CALLSIGN}, welcome to {}. Taxi to parking at your discretion.", short_name(&ap.name)), t);
        }
    }
    // the next departure is from here
    if let Some((rw, end)) = ap.departure_end() {
        let goal = ctx.graphs.get(&ctx.airports, ai).lineup_node(ap, rw, end);
        game.dep = Some(Dep { airport: ai, runway: rw, end, goal });
    }
}

/* ---------- screens ---------- */

pub fn start_flight(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx) {
    reset(game, set, ctx);
    game.screen = Screen::Flying;
    game.resumable = false;
    game.log.clear();
    game.toasts.clear();
    let t = 0.0;
    let site = game.site;
    let name = game.dep.map(|d| set.list[d.airport].runways[d.runway].ends[d.end].ident.clone()).unwrap_or_default();
    let ty = ctx.sim.fs.ac.radio;
    if ctx.sim.cat.is_some() {
        game.radio(BOAT, format!("{CALLSIGN}, {ty}, you're hooked up on cat one. Run it up to full power and she fires."), t);
        return;
    }
    match game.atc {
        Atc::TaxiOut => game.radio(ground(set, site), format!("{CALLSIGN}, {ty}, taxi to runway {name} via the green lights, hold short."), t),
        Atc::Cleared => game.radio(tower(set, site), format!("{CALLSIGN}, {ty}, runway {name}, cleared for takeoff."), t),
        Atc::Airborne => {
            let (rw, end) = game.plan.as_ref().map(|p| p.arr).unwrap_or((0, 0));
            let n = set.list[site].runways[rw].ends[end].ident.clone();
            game.radio(tower(set, site), format!("{CALLSIGN}, {ty}, cleared to land runway {n}. Wind calm."), t);
        }
        _ => {}
    }
}

pub fn open_menu(game: &mut Game, set: &AirportSet, ctx: &mut StartCtx) {
    game.efb_open = false;
    game.resumable = game.screen == Screen::Flying && !ctx.sim.crashed;
    game.screen = Screen::Menu;
    game.card = None;
    if !game.resumable {
        reset(game, set, ctx);
    }
}

fn keys(keys: Res<ButtonInput<KeyCode>>, mut game: ResMut<Game>, mut ctx: StartCtx, mut controls: ResMut<Controls>) {
    use KeyCode::*;
    let airports = ctx.airports.0.clone();
    let set: &AirportSet = &airports;
    if set.list.is_empty() {
        return;
    }
    controls.sens = game.settings.sens;
    if keys.just_pressed(BracketLeft) || keys.just_pressed(BracketRight) {
        let d = if keys.just_pressed(BracketRight) { 0.1 } else { -0.1 };
        let v = game.settings.sens + d;
        let announce = game.screen == Screen::Flying;
        game.set_sens(v, announce);
    }
    match game.screen {
        Screen::Menu => {
            let order = menu_order(set);
            let pos = order.iter().position(|&i| i == game.sel).unwrap_or(0);
            let step = |d: i32| order[((pos as i32 + d).rem_euclid(order.len() as i32)) as usize];
            let mut changed = false;
            if keys.just_pressed(ArrowDown) || keys.just_pressed(ArrowRight) {
                game.sel = step(1);
                changed = true;
            }
            if keys.just_pressed(ArrowUp) || keys.just_pressed(ArrowLeft) {
                game.sel = step(-1);
                changed = true;
            }
            for (k, s) in [(KeyP, StartKind::Parking), (KeyU, StartKind::Runway), (KeyA, StartKind::Approach), (KeyK, StartKind::Carrier)] {
                if keys.just_pressed(k) && game.start != s {
                    game.start = s;
                    changed = true;
                }
            }
            if changed {
                game.resumable = false;
                game.plan_dest = None;
                reset(&mut game, set, &mut ctx);
            }
            if keys.just_pressed(Enter) {
                start_flight(&mut game, set, &mut ctx);
            } else if keys.just_pressed(Escape) && game.resumable {
                game.screen = Screen::Flying;
                game.resumable = false;
            }
        }
        Screen::Card => {
            if keys.just_pressed(Enter) || keys.just_pressed(KeyR) {
                start_flight(&mut game, set, &mut ctx);
            } else if keys.just_pressed(Escape) {
                open_menu(&mut game, set, &mut ctx);
            }
        }
        Screen::Flying => {
            if keys.just_pressed(Escape) {
                open_menu(&mut game, set, &mut ctx);
                return;
            }
            if keys.just_pressed(KeyR) {
                start_flight(&mut game, set, &mut ctx);
                return;
            }
            if keys.just_pressed(KeyB) {
                game.efb_open = !game.efb_open;
            }
            if keys.just_pressed(KeyM) {
                game.muted = !game.muted;
                let m = if game.muted { "Sound off" } else { "Sound on" };
                game.notice(m);
            }
            if keys.just_pressed(KeyI) {
                game.show_keys = !game.show_keys;
            }
            if ctx.sim.crashed {
                return;
            }
            let ac = ctx.sim.fs.ac;
            if keys.just_pressed(KeyG) {
                if !ac.retractable() {
                    game.notice(format!("The {} has fixed gear.", ac.short));
                } else if ctx.sim.fs.on_ground && ctx.sim.fs.gear {
                    game.notice("The gear stays down on the ground.");
                } else {
                    ctx.sim.fs.gear = !ctx.sim.fs.gear;
                }
            }
            if keys.just_pressed(KeyH) {
                if ac.hook {
                    ctx.sim.fs.hook = !ctx.sim.fs.hook;
                } else {
                    game.notice(format!("The {} has no tailhook.", ac.short));
                }
            }
            if keys.just_pressed(KeyV) {
                let fs = &mut ctx.sim.fs;
                let settings = ac.flaps.settings;
                if settings.len() == 1 {
                    game.notice(format!("Flaps are automatic on the {}.", ac.short));
                } else {
                    fs.flap_sel = (fs.flap_sel + 1) % settings.len();
                    let f = &settings[fs.flap_sel];
                    let warn = if fs.speed * KT > f.vfe_kt {
                        if ac.flaps.auto { format!(" (too fast: {} until below {:.0} kt)", settings[0].name, f.vfe_kt) } else { format!(" (too fast: slow below {:.0} kt)", f.vfe_kt) }
                    } else {
                        String::new()
                    };
                    let msg = format!("Flaps {}{warn}", f.name);
                    game.notice(msg);
                }
            }
            if keys.just_pressed(KeyT) {
                tower_call(&mut game, set, &mut ctx);
            }
        }
    }
}

/// React to what the simulation reported this frame.
fn events(mut game: ResMut<Game>, mut ctx: StartCtx) {
    if ctx.sim.events.is_empty() {
        return;
    }
    let airports = ctx.airports.0.clone();
    let set: &AirportSet = &airports;
    let evs: Vec<SimEvent> = ctx.sim.events.drain(..).collect();
    for ev in evs {
        match ev {
            SimEvent::Crash(why) => {
                game.efb_open = false;
                game.screen = Screen::Card;
                game.card = Some(Card { title: "Crashed".into(), text: format!("{why} Press R or Fly again to retry, or pick another airport."), good: false });
                ctx.route.set(None);
            }
            SimEvent::Touchdown { fpm, off, airport, .. } => {
                if game.td.is_none() {
                    game.td = Some(Td { fpm, off, airport });
                }
            }
            SimEvent::Landed { airport } => landed(&mut game, set, &mut ctx, airport),
            SimEvent::Liftoff => {
                game.atc = Atc::Airborne;
                game.cleared = false;
                game.stand = None;
                game.td = None;
                ctx.route.set(None);
            }
            SimEvent::Launch => {
                let t = ctx.sim.time;
                game.radio(BOAT, format!("{CALLSIGN}, good shot."), t);
            }
            SimEvent::Trap { wire } => {
                game.td = None;
                game.notice(format!("Trap: {wire} wire."));
            }
            SimEvent::Bolter => {
                game.atc = Atc::Airborne;
                game.td = None;
                let t = ctx.sim.time;
                game.radio(BOAT, format!("{CALLSIGN}, bolter, bolter. Climb out and come around again, hook down."), t);
            }
            SimEvent::Blocked => game.notice("Something's in the way. Turn away with Z / X and a little power."),
            SimEvent::TookOff => {
                let g = ctx.sim.geo();
                if let Some((i, d)) = set.nearest(g.lat, g.lon)
                    && d < 8000.0
                {
                    let t = ctx.sim.time;
                    game.radio(tower(set, i), format!("{CALLSIGN}, airborne. Have a good flight."), t);
                }
            }
        }
    }
}

/// Things the tower notices, the plan sequencing, and the HUD timers.
fn watch(mut game: ResMut<Game>, sim: Res<Sim>, airports: Res<Airports>, time: Res<Time>) {
    let dt = time.delta_secs_f64();
    game.notice_t -= dt;
    game.report_t -= dt;
    if game.report_t <= 0.0 {
        game.report = None;
    }
    for t in &mut game.toasts {
        t.1 += dt;
    }
    game.toasts.retain(|t| t.1 < 14.0);
    if game.screen != Screen::Flying || sim.crashed {
        return;
    }
    let set: &AirportSet = &airports.0;
    if set.list.is_empty() {
        return;
    }
    let g = sim.geo();
    if !sim.fs.on_ground
        && let Some(p) = &mut game.plan
        && p.sequence(g.lat, g.lon)
    {
        if let Some(w) = p.active_wp() {
            let msg = format!("Next waypoint {}: {:.0} ft", w.id, w.alt_ft);
            game.notice(msg);
        }
    }
    // entering the departure runway before take-off clearance
    if sim.fs.on_ground
        && game.atc == Atc::TaxiOut
        && !game.cleared
        && !game.incursion
        && let Some(dep) = game.dep
        && sim.surf.airport == Some(dep.airport)
        && sim.surf.runway == Some(dep.runway)
    {
        game.incursion = true;
        let name = set.list[dep.airport].runways[dep.runway].ends[dep.end].ident.clone();
        let t = sim.time;
        game.radio(tower(set, dep.airport), format!("{CALLSIGN}, you entered runway {name} without clearance! Call for takeoff clearance."), t);
    }
    // arrived at the stand
    if game.atc == Atc::TaxiIn
        && let Some((ai, si)) = game.stand
    {
        let ap = &set.list[ai];
        if ap.local(g.lat, g.lon).distance(ap.stands[si].pos) < 9.0 && sim.fs.speed < 0.5 {
            game.atc = Atc::Parked;
            let id = ap.stands[si].id.clone();
            let t = sim.time;
            game.radio(ground(set, ai), format!("{CALLSIGN}, parked at stand {id}. Call when ready to taxi."), t);
            let n = game.landings;
            game.report = Some(("Parked".into(), format!("Stand {id}, {}. Landings this session: {n}. Press T to taxi out again.", short_name(&ap.name))));
            game.report_t = 9.0;
        }
    }
}

/// Frequencies, fixed per field (made up: real ones aren't in the data).
pub fn freqs(i: usize) -> (String, String) {
    (format!("{:.3}", 118.1 + (i % 20) as f64 * 0.35), format!("{:.3}", 121.7 + (i % 12) as f64 * 0.25))
}

/// What the HUD calls the flight phase.
pub fn hud_mode(sim: &Sim, game: &Game) -> &'static str {
    if sim.fs.on_ground {
        return if sim.surf.on_runway() && game.td.is_none() { "T/O" } else { "TAXI" };
    }
    if !sim.took_off {
        return "T/O";
    }
    if sim.fs.gear { "LDG" } else { "NAV" }
}

/// The task line at the top left, ported from taskText().
pub fn task_text(game: &Game, set: &AirportSet, sim: &Sim) -> String {
    if sim.crashed {
        return String::new();
    }
    if let Some(cat) = sim.cat {
        return if cat.fired { "Catapult firing. Hands off; climb away once off the bow.".into() } else { "On catapult 1. Full throttle (hold E or Shift) and keep it there to launch.".into() };
    }
    if sim.trap {
        return "The wire has you. Throttle to idle.".into();
    }
    if sim.fs.on_ground && sim.surf.under == Under::Deck && !sim.rollout {
        return "On the deck. Press R to go back to the catapult.".into();
    }
    let dep_name = game.dep.map(|d| set.list[d.airport].runways[d.runway].ends[d.end].ident.clone()).unwrap_or_default();
    if sim.fs.on_ground && !sim.rollout {
        let stand = game.stand.map(|(a, s)| set.list[a].stands[s].id.clone()).unwrap_or_default();
        match game.atc {
            Atc::TaxiIn => return format!("Taxi to stand {stand} along the green lights and stop there."),
            Atc::Parked => return format!("Parked at stand {stand}. Press T to request taxi for another flight."),
            Atc::TaxiOut if !game.cleared => {
                if in_hold_zone(game, set, sim) {
                    return format!("Hold short of runway {dep_name}. Press T for takeoff clearance.");
                }
                if sim.fs.speed < 1.0 && sim.fs.throttle < 0.08 {
                    return "Add a little throttle with E to start taxiing.".into();
                }
                return format!("Taxi along the green lights to runway {dep_name}. Steer with Z / X, brake with Space.");
            }
            _ => {}
        }
        if game.atc == Atc::None && !sim.surf.on_runway() {
            return "Press T to call the tower for taxi instructions.".into();
        }
        if !sim.surf.on_runway() {
            return format!("Cleared for takeoff. Taxi onto runway {dep_name} and line up.");
        }
        let vr = flight::rotate_speed(&sim.fs);
        if sim.fs.throttle < 0.95 && sim.fs.speed < vr {
            return "Full throttle: hold E or Shift.".into();
        }
        if sim.fs.speed < vr {
            return format!("Rolling. At {:.0} kt, pull back with S.", vr * KT);
        }
        return "Pull back (S) to lift off.".into();
    }
    if sim.rollout {
        return "Slow down with Space, then exit the runway.".into();
    }
    let ac = sim.fs.ac;
    if !sim.took_off {
        return if ac.retractable() && sim.fs.gear {
            "Climb above 300 ft and raise the gear with G.".into()
        } else if sim.fs.flap_sel > 0 {
            let f = &ac.flaps.settings[sim.fs.flap_sel];
            format!("Flaps to {} with V before {:.0} kt.", ac.flaps.settings[0].name, f.vfe_kt)
        } else {
            "Climb above 300 ft.".into()
        };
    }
    if sim.fs.gear { "Line up with a runway and land.".into() } else { "Pick a runway, lower the gear with G, and land.".into() }
}

/// A runway end you're on final for: (airport, runway, end, distance to the aim point, offset right, height
/// above the glide path).
pub struct Final {
    pub airport: usize,
    pub runway: usize,
    pub end: usize,
    pub along: f64,
    pub cross: f64,
    pub above: f64,
}

pub fn on_final(set: &AirportSet, sim: &Sim, max_along: f64, max_cross: f64, align: f64) -> Option<Final> {
    let g = sim.geo();
    let hd = sim.heading_deg().to_radians();
    let fwd = DVec2::new(hd.sin(), hd.cos());
    let mut best: Option<Final> = None;
    for (ai, ap) in set.list.iter().enumerate() {
        if geo::distance_m(g.lat, g.lon, ap.lat, ap.lon) > max_along + 6000.0 {
            continue;
        }
        let p = ap.local(g.lat, g.lon);
        for (ri, r) in ap.runways.iter().enumerate() {
            for e in 0..2 {
                let dir = r.dir(e);
                if fwd.dot(dir) < align {
                    continue;
                }
                let aim = r.threshold(e) + dir * plan::AIM;
                let along = (aim - p).dot(dir);
                let cross = (p - aim).perp_dot(dir); // positive: right of the centreline
                if along < 0.0 || along > max_along || cross.abs() > max_cross {
                    continue;
                }
                let above = (g.h - sim.fs.ac.gear_h - ap.elev) - along * plan::GLIDE_DEG.to_radians().tan();
                if best.as_ref().is_none_or(|b| along < b.along) {
                    best = Some(Final { airport: ai, runway: ri, end: e, along, cross, above });
                }
            }
        }
    }
    best
}

/// The line under the radar, ported from guidance().
pub fn guidance(game: &Game, set: &AirportSet, sim: &Sim) -> String {
    if sim.fs.on_ground {
        return match (game.atc, game.dep, game.stand) {
            (Atc::TaxiOut, Some(d), _) => format!("Green lights lead to runway {}.", set.list[d.airport].runways[d.runway].ends[d.end].ident),
            (Atc::TaxiIn, _, Some((a, s))) => format!("Green lights lead to stand {}.", set.list[a].stands[s].id),
            _ => String::new(),
        };
    }
    if let Some(f) = on_final(set, sim, 9000.0, 450.0, 0.85) {
        let vert = if f.above > 20.0 { "high, lose some height" } else if f.above < -20.0 { "low, add power" } else { "on the glide path" };
        let lat = if f.cross.abs() < 8.0 { "on centerline" } else if f.cross > 0.0 { "right of centerline" } else { "left of centerline" };
        let name = &set.list[f.airport].runways[f.runway].ends[f.end].ident;
        return format!("Runway {name}: {vert}, {lat}. {:.1} km to go.", f.along / 1000.0);
    }
    let g = sim.geo();
    let hdg = sim.heading_deg();
    let side = |brg: f64| {
        let rel = (brg - hdg + 540.0) % 360.0 - 180.0;
        if rel.abs() < 8.0 { "straight ahead".to_string() } else { format!("{:.0}° {}", rel.abs(), if rel > 0.0 { "right" } else { "left" }) }
    };
    if let Some(w) = game.plan.as_ref().and_then(|p| p.active_wp()).filter(|w| w.kind != plan::WpKind::Rwy) {
        let d = geo::distance_m(g.lat, g.lon, w.lat, w.lon);
        return format!("Next {}: {:.1} km, {}, at {:.0} ft.", w.id, d / 1000.0, side(geo::bearing_deg(g.lat, g.lon, w.lat, w.lon)), w.alt_ft);
    }
    let Some((i, d)) = set.nearest(g.lat, g.lon) else { return String::new() };
    let ap = &set.list[i];
    let rws: Vec<String> = ap.runways.iter().map(|r| r.name()).collect();
    format!("Nearest: {} {:.1} km, {}. Runways {}.", short_name(&ap.name), d / 1000.0, side(geo::bearing_deg(g.lat, g.lon, ap.lat, ap.lon)), rws.join(", "))
}

/// The red warning strip and the HUD's flashing word, ported from updateHUD().
pub fn warning(game: &Game, sim: &Sim, cache: &TileCache) -> (String, &'static str) {
    if game.screen != Screen::Flying || sim.crashed {
        return (String::new(), "");
    }
    let s = &sim.fs;
    let ac = s.ac;
    let agl = sim.agl();
    if !s.on_ground {
        let g = sim.geo();
        let v = sim.v_local();
        let ahead = geo::add_en(g.lat, g.lon, DVec2::new(v.x, -v.z) * 6.0);
        let terr = cache.ground_height(ahead.0, ahead.1).unwrap_or(0.0);
        let flap = &ac.flaps.settings[s.flap_sel.min(ac.flaps.settings.len() - 1)];
        let over_g = ac.limits.g_max - if ac.class == Class::Jet { 0.5 } else { 0.0 };
        let w: Option<(String, &'static str)> = if s.alpha > flight::stall_alpha(s) * 0.92 || s.speed < flight::stall_speed(s) * 1.05 {
            Some(("Stall. Push the nose down (W) and add throttle.".into(), "STALL"))
        } else if terr > sim.surf.h + 25.0 && g.h < terr + 60.0 {
            Some(("Terrain ahead. Pull up.".into(), "PULL UP"))
        } else if agl < 60.0 && s.roll.abs() > 100f64.to_radians() {
            Some(("Inverted and low. Roll upright.".into(), "ROLL"))
        } else if s.gload > over_g || s.gload < ac.limits.g_min {
            Some(("Over-G. Ease off the stick.".into(), "OVER-G"))
        } else if s.speed * flight::sigma(s.alt).sqrt() * KT > ac.limits.vne_kt {
            // equivalent airspeed, so the limit means the same thing at height
            Some((format!("Overspeed: above {:.0} kt. Throttle back and raise the nose.", ac.limits.vne_kt), "OVERSPEED"))
        } else if ac.retractable() && sim.took_off && !s.gear && agl < 55.0 && s.vs < 0.0 {
            Some(("Gear up. Press G to lower it.".into(), "GEAR"))
        } else if agl < 18.0 && s.vs < -7.0 {
            Some(("Sinking fast. Pull up.".into(), "SINK RATE"))
        } else if agl < 12.0 && s.roll.abs() > 20f64.to_radians() {
            Some(("Level the wings.".into(), "WINGS"))
        } else if s.flap_sched {
            let clean = ac.flaps.settings[0].name;
            Some((format!("Flaps blown back to {clean} above {:.0} kt. Set {clean} with V, or slow down.", flap.vfe_kt), "FLAP SCHED"))
        } else if !ac.flaps.auto && s.speed * KT > flap.vfe_kt {
            Some((format!("Flap overspeed. Slow below {:.0} kt or raise the flaps with V.", flap.vfe_kt), "FLAPS"))
        } else {
            None
        };
        if let Some((t, h)) = w {
            return (t, h);
        }
    } else if !sim.surf.on_runway() && s.speed > 16.0 {
        return ("Taxi slower, under 30 kt.".into(), "");
    }
    if game.notice_t > 0.0 {
        return (game.notice.clone(), "");
    }
    (String::new(), "")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_and_bests_per_aircraft() {
        let old: Settings = serde_json::from_str(r#"{"sens": 0.8}"#).unwrap();
        assert_eq!(old.aircraft, aircraft::F18.id, "files from before the choice fly the Hornet");
        assert!(std::ptr::eq(aircraft::by_id(&old.aircraft), &aircraft::F18));
        assert_eq!(best_key(&aircraft::F18, "KSFO"), "KSFO");
        assert_eq!(best_key(&aircraft::C172, "KSFO"), "c172s:KSFO");
    }

    #[test]
    fn short_names() {
        assert_eq!(short_name("San Francisco International Airport"), "San Francisco");
        assert_eq!(short_name("Marin County Airport - Gnoss Field"), "Marin");
        assert_eq!(short_name("Travis Air Force Base"), "Travis");
        assert_eq!(short_name("Buchanan Field"), "Buchanan");
    }
}
