//! Electronic flight bag, ported from src/efb.js: a tablet in the bottom-left corner (B), with the flight plan
//! and a destination picker, a north-up moving map over aerial imagery, the airport diagram and data, and the
//! radio log with a contact button. It never takes the keyboard, so the flight controls keep working.

use bevy::math::{DVec2, Vec2};
use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::airports::{AirportSet, Airports};
use crate::canvas::{airport_diagram, hex, paint_basemap, Basemap, Canvas};
use crate::game::{self, freqs, menu_order, short_name, Atc, Game, Screen, StartCtx};
use crate::geo;
use crate::plan::WpKind;
use crate::sim::Sim;
use crate::taxi::TaxiRoute;
use crate::ui::{self, button, text, Fonts, AMBER, DIM, INK, MAGENTA, OK, SCREEN, SCREEN_DK, SKY};

const W: f32 = 600.0;
const H: f32 = 440.0;
const MAP: (usize, usize) = (572, 330);
const APT: (usize, usize) = (260, 170);
const RANGES: [f64; 5] = [3.0, 6.0, 12.0, 25.0, 50.0];
const NM: f64 = 1852.0;
const LEGS: usize = 5;
const LOG: usize = 9;
const LABELS: usize = 40;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tab {
    Plan,
    Map,
    Apt,
    Atc,
}

#[derive(Component)]
struct EfbRoot;

#[derive(Component)]
struct Page(Tab);

#[derive(Component, Clone, Copy, PartialEq)]
enum Btn {
    Tab(Tab),
    Dest(usize),
    Zoom(i32),
    Contact,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum Txt {
    Time,
    Route,
    Sum,
    AptInfo,
    AtcHead,
    Atis,
    AtcState,
    MapBar,
    Range,
    Leg(usize, usize),
    LogTime(usize),
    LogFrom(usize),
    LogMsg(usize),
}

#[derive(Component)]
struct LegRow(usize);

#[derive(Component)]
struct LogRow(usize);

#[derive(Component)]
struct MapLabel(usize);

#[derive(Resource)]
struct Efb {
    tab: Tab,
    range: usize,
    map: Canvas,
    map_img: Handle<Image>,
    apt: Canvas,
    apt_img: Handle<Image>,
    apt_for: Option<usize>,
    t_text: f32,
    t_map: f32,
    labels: Vec<(Vec2, String, Color)>,
}

pub struct EfbPlugin;

impl Plugin for EfbPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, (press, show, texts, draw_map, draw_apt, place_labels).chain());
    }
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>, airports: Res<Airports>, mut images: ResMut<Assets<Image>>) {
    let map = Canvas::new(MAP.0, MAP.1);
    let apt = Canvas::new(APT.0, APT.1);
    let map_img = images.add(map.image());
    let apt_img = images.add(apt.image());
    commands.insert_resource(Efb { tab: Tab::Plan, range: 1, map, map_img: map_img.clone(), apt, apt_img: apt_img.clone(), apt_for: None, t_text: 0.0, t_map: 0.0, labels: vec![] });
    let f = &*fonts;
    let set: &AirportSet = &airports.0;
    let pad = |h: f32, v: f32| UiRect::axes(Val::Px(h), Val::Px(v));
    let tab_btn = |t: Tab, label: &str| button(Btn::Tab(t), label.to_string(), f.semi(16.0), DIM, Color::NONE, pad(11.0, 6.0));
    let page = |t: Tab| (Page(t), Node { display: Display::None, flex_direction: FlexDirection::Column, flex_grow: 1.0, row_gap: Val::Px(8.0), padding: pad(12.0, 10.0), overflow: Overflow::clip(), ..default() });

    commands
        .spawn((
            EfbRoot,
            Node { position_type: PositionType::Absolute, left: Val::Px(16.0), bottom: Val::Px(16.0), width: Val::Px(W), height: Val::Px(H), padding: UiRect::all(Val::Px(14.0)), border_radius: BorderRadius::all(Val::Px(26.0)), border: UiRect::all(Val::Px(2.0)), ..default() },
            BackgroundColor(ui::hex(0x0d0f12)),
            BorderColor::all(ui::hex(0x2a2f35)),
            Interaction::None,
            FocusPolicy::Block,
            ui::Blocks,
            GlobalZIndex(4),
            Visibility::Hidden,
        ))
        .with_children(|bezel| {
            bezel
                .spawn((Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, border_radius: BorderRadius::all(Val::Px(14.0)), overflow: Overflow::clip(), ..default() }, BackgroundColor(SCREEN)))
                .with_children(|scr| {
                    // top bar
                    scr.spawn((Node { align_items: AlignItems::Center, column_gap: Val::Px(10.0), padding: pad(10.0, 6.0), border: UiRect::bottom(Val::Px(1.0)), ..default() }, BackgroundColor(SCREEN_DK), BorderColor::all(SKY.with_alpha(0.18))))
                        .with_children(|bar| {
                            bar.spawn((text("T+00:00", f.semi(15.0), SKY), Txt::Time, Node { min_width: Val::Px(58.0), ..default() }));
                            bar.spawn(Node { column_gap: Val::Px(4.0), ..default() }).with_children(|tabs| {
                                tabs.spawn(tab_btn(Tab::Plan, "Plan"));
                                tabs.spawn(tab_btn(Tab::Map, "Map"));
                                tabs.spawn(tab_btn(Tab::Apt, "Airport"));
                                tabs.spawn(tab_btn(Tab::Atc, "ATC"));
                            });
                            bar.spawn((text("B to close", f.medium(13.0), DIM), Node { margin: UiRect::left(Val::Auto), ..default() }));
                        });

                    // plan
                    scr.spawn(page(Tab::Plan)).with_children(|p| {
                        p.spawn(Node { column_gap: Val::Px(6.0), align_items: AlignItems::Center, ..default() }).with_children(|r| {
                            r.spawn((text("Route", f.medium(13.0), DIM), Node { min_width: Val::Px(70.0), ..default() }));
                            r.spawn((text("", f.semi(17.0), INK), Txt::Route));
                        });
                        p.spawn(Node { column_gap: Val::Px(4.0), row_gap: Val::Px(4.0), flex_wrap: FlexWrap::Wrap, align_items: AlignItems::Center, ..default() }).with_children(|r| {
                            r.spawn((text("Destination", f.medium(13.0), DIM), Node { min_width: Val::Px(70.0), ..default() }));
                            for i in menu_order(set) {
                                r.spawn(button(Btn::Dest(i), set.list[i].ident.clone(), f.semi(14.0), DIM, Color::NONE, pad(7.0, 4.0)));
                            }
                        });
                        p.spawn(Node { flex_direction: FlexDirection::Column, ..default() }).with_children(|tbl| {
                            let cols = [("Wpt", 190.0), ("Brg", 70.0), ("Dist", 70.0), ("Alt", 80.0), ("ETE", 70.0)];
                            tbl.spawn((Node { padding: pad(6.0, 4.0), border: UiRect::bottom(Val::Px(1.0)), ..default() }, BorderColor::all(SKY.with_alpha(0.18)))).with_children(|h| {
                                for (name, w) in cols {
                                    h.spawn((text(name, f.medium(13.0), DIM), Node { width: Val::Px(w), ..default() }));
                                }
                            });
                            for i in 0..LEGS {
                                tbl.spawn((LegRow(i), Node { padding: pad(6.0, 4.0), border: UiRect::left(Val::Px(3.0)), ..default() }, BackgroundColor(Color::NONE), BorderColor::all(Color::NONE)))
                                    .with_children(|row| {
                                        for (c, (_, w)) in cols.iter().enumerate() {
                                            row.spawn((text("", f.medium(15.0), INK), Txt::Leg(i, c), Node { width: Val::Px(*w), ..default() }));
                                        }
                                    });
                            }
                        });
                        p.spawn((text("", f.medium(14.0), DIM), Txt::Sum, Node { margin: UiRect::top(Val::Auto), ..default() }));
                    });

                    // map
                    scr.spawn((Page(Tab::Map), Node { display: Display::None, flex_grow: 1.0, ..default() })).with_children(|m| {
                        m.spawn((ImageNode::new(map_img.clone()), Node { width: Val::Px(MAP.0 as f32), height: Val::Px(MAP.1 as f32), ..default() }));
                        m.spawn((Node { position_type: PositionType::Absolute, left: Val::ZERO, top: Val::ZERO, width: Val::Percent(100.0), padding: pad(10.0, 5.0), ..default() }, BackgroundColor(Color::srgba(0.03, 0.08, 0.12, 0.75))))
                            .with_child((text("", f.semi(16.0), INK), Txt::MapBar));
                        for i in 0..LABELS {
                            m.spawn((MapLabel(i), text("", f.semi(15.0), Color::WHITE), Node { position_type: PositionType::Absolute, ..default() }, Visibility::Hidden));
                        }
                        m.spawn((
                            Node { position_type: PositionType::Absolute, right: Val::Px(10.0), bottom: Val::Px(10.0), align_items: AlignItems::Center, column_gap: Val::Px(4.0), padding: UiRect::all(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(9.0)), ..default() },
                            BackgroundColor(Color::srgba(0.03, 0.08, 0.12, 0.8)),
                        ))
                        .with_children(|z| {
                            z.spawn(button(Btn::Zoom(-1), "−", f.semi(20.0), INK, Color::NONE, pad(10.0, 2.0)));
                            z.spawn((text("6 NM", f.semi(14.0), INK), Txt::Range, Node { min_width: Val::Px(44.0), justify_content: JustifyContent::Center, ..default() }));
                            z.spawn(button(Btn::Zoom(1), "+", f.semi(20.0), INK, Color::NONE, pad(10.0, 2.0)));
                        });
                    });

                    // airport
                    scr.spawn(page(Tab::Apt)).with_children(|a| {
                        a.spawn(Node { column_gap: Val::Px(12.0), ..default() }).with_children(|r| {
                            r.spawn((ImageNode::new(apt_img.clone()), Node { width: Val::Px(APT.0 as f32), height: Val::Px(APT.1 as f32), border_radius: BorderRadius::all(Val::Px(8.0)), flex_shrink: 0.0, ..default() }));
                            r.spawn((text("", f.medium(14.0), INK), Txt::AptInfo, Node { flex_shrink: 1.0, ..default() }));
                        });
                    });

                    // ATC
                    scr.spawn(page(Tab::Atc)).with_children(|a| {
                        a.spawn((text("", f.semi(16.0), INK), Txt::AtcHead));
                        a.spawn((text("", f.medium(13.0), DIM), Txt::Atis));
                        a.spawn((Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, row_gap: Val::Px(4.0), padding: UiRect::all(Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(8.0)), justify_content: JustifyContent::End, overflow: Overflow::clip(), ..default() }, BackgroundColor(SCREEN_DK)))
                            .with_children(|log| {
                                for i in 0..LOG {
                                    log.spawn((
                                        LogRow(i),
                                        Node { padding: pad(7.0, 3.0), border: UiRect::left(Val::Px(3.0)), border_radius: BorderRadius::new(Val::ZERO, Val::Px(6.0), Val::Px(6.0), Val::ZERO), column_gap: Val::Px(5.0), flex_wrap: FlexWrap::Wrap, ..default() },
                                        BackgroundColor(OK.with_alpha(0.06)),
                                        BorderColor::all(OK),
                                        Visibility::Hidden,
                                    ))
                                    .with_children(|l| {
                                        l.spawn((text("", f.medium(12.0), DIM), Txt::LogTime(i)));
                                        l.spawn((text("", f.semi(14.0), OK), Txt::LogFrom(i)));
                                        l.spawn((text("", f.medium(14.0), INK), Txt::LogMsg(i)));
                                    });
                                }
                            });
                        a.spawn(Node { column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..default() }).with_children(|r| {
                            r.spawn(button(Btn::Contact, "Contact  (T)", f.semi(16.0), SCREEN, OK, pad(12.0, 6.0)));
                            r.spawn((text("", f.medium(14.0), AMBER), Txt::AtcState));
                        });
                    });
                });
        });
}

fn press(q: Query<(&Interaction, &Btn), Changed<Interaction>>, mut efb: ResMut<Efb>, mut game: ResMut<Game>, mut ctx: StartCtx) {
    if !game.efb_open || game.screen != Screen::Flying {
        return;
    }
    let airports = ctx.airports.0.clone();
    let set: &AirportSet = &airports;
    for (i, b) in &q {
        if *i != Interaction::Pressed {
            continue;
        }
        match *b {
            Btn::Tab(t) => {
                efb.tab = t;
                efb.t_text = 0.0;
                efb.t_map = 0.0;
                efb.apt_for = None;
            }
            Btn::Dest(d) => {
                let sim = ctx.sim.clone();
                game::set_dest(&mut game, set, &sim, d);
                efb.t_text = 0.0;
            }
            Btn::Zoom(z) => {
                efb.range = (efb.range as i32 - z).clamp(0, RANGES.len() as i32 - 1) as usize;
                efb.t_map = 0.0;
            }
            Btn::Contact => {
                if !ctx.sim.crashed {
                    game::tower_call(&mut game, set, &mut ctx);
                }
            }
        }
    }
}

#[allow(clippy::type_complexity)]
fn show(
    game: Res<Game>,
    efb: Res<Efb>,
    mut root: Query<&mut Visibility, With<EfbRoot>>,
    mut pages: Query<(&Page, &mut Node)>,
    mut btns: Query<(&Btn, &Interaction, &mut BackgroundColor, &mut BorderColor, &Children)>,
    mut labels: Query<&mut TextColor>,
) {
    let open = game.efb_open && game.screen == Screen::Flying;
    for mut v in &mut root {
        v.set_if_neq(if open { Visibility::Visible } else { Visibility::Hidden });
    }
    if !open {
        return;
    }
    for (p, mut n) in &mut pages {
        let want = if p.0 == efb.tab { Display::Flex } else { Display::None };
        if n.display != want {
            n.display = want;
        }
    }
    let dest = game.plan.as_ref().map(|p| p.dest);
    for (b, inter, mut bg, mut border, kids) in &mut btns {
        let hover = *inter != Interaction::None;
        let (want_bg, want_border, label) = match *b {
            Btn::Tab(t) if t == efb.tab => (SKY, Color::NONE, SCREEN),
            Btn::Tab(_) => (Color::NONE, if hover { SKY.with_alpha(0.3) } else { Color::NONE }, if hover { INK } else { DIM }),
            Btn::Dest(d) if Some(d) == dest => (MAGENTA, MAGENTA, SCREEN),
            Btn::Dest(_) => (Color::NONE, SKY.with_alpha(if hover { 0.6 } else { 0.3 }), if hover { INK } else { DIM }),
            Btn::Zoom(_) => (Color::NONE, if hover { SKY.with_alpha(0.3) } else { Color::NONE }, INK),
            Btn::Contact => (if hover { OK.lighter(0.08) } else { OK }, Color::NONE, SCREEN),
        };
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
        if border.top != want_border {
            *border = BorderColor::all(want_border);
        }
        for n in 0..kids.len() {
            if let Ok(mut tc) = labels.get_mut(kids[n])
                && tc.0 != label
            {
                tc.0 = label;
            }
        }
    }
}

fn clock(t: f64) -> String {
    format!("{:02}:{:02}", (t / 60.0).floor() as i64, (t % 60.0).floor() as i64)
}

fn ete(m: f64, v: f64) -> String {
    if v > 20.0 { clock(m / v) } else { "--:--".into() }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn texts(
    time: Res<Time>,
    game: Res<Game>,
    sim: Res<Sim>,
    airports: Res<Airports>,
    mut efb: ResMut<Efb>,
    mut txt: Query<(&mut Text, &mut TextColor, &Txt), Without<MapLabel>>,
    mut legs: Query<(&LegRow, &mut BackgroundColor, &mut BorderColor), Without<LogRow>>,
    mut logs: Query<(&LogRow, &mut Visibility, &mut BackgroundColor, &mut BorderColor), Without<LegRow>>,
) {
    if !game.efb_open || game.screen != Screen::Flying {
        return;
    }
    efb.t_text -= time.delta_secs();
    if efb.t_text > 0.0 {
        return;
    }
    efb.t_text = 0.25;
    let set: &AirportSet = &airports.0;
    if set.list.is_empty() {
        return;
    }
    let g = sim.geo();
    let v = sim.fs.speed;
    let plan = game.plan.as_ref();
    let near = set.nearest(g.lat, g.lon).map(|n| n.0).unwrap_or(game.site);
    let apt_i = plan.map(|p| p.dest).unwrap_or(near);

    // plan legs: bearing, distance, altitude, time en route, measured from the jet along the route
    let mut rows: Vec<[String; 5]> = vec![];
    let mut total = 0.0;
    if let Some(p) = plan {
        let (mut plat, mut plon) = (g.lat, g.lon);
        for (i, w) in p.wps.iter().enumerate() {
            let done = i < p.active;
            let (d, brg) = if done { (0.0, String::new()) } else { (geo::distance_m(plat, plon, w.lat, w.lon), format!("{:03.0}°", geo::bearing_deg(plat, plon, w.lat, w.lon))) };
            if !done {
                total += d;
                plat = w.lat;
                plon = w.lon;
            }
            rows.push([
                format!("{}  {}", w.id, w.name),
                brg,
                if done { "done".into() } else { format!("{:.1}", d / NM) },
                format!("{:.0}", w.alt_ft),
                if done { String::new() } else { ete(total, v) },
            ]);
        }
    }
    for (row, mut bg, mut border) in &mut legs {
        let act = plan.is_some_and(|p| p.active == row.0);
        let want = if act { MAGENTA.with_alpha(0.14) } else { Color::NONE };
        if bg.0 != want {
            bg.0 = want;
        }
        let wb = if act { MAGENTA } else { Color::NONE };
        if border.left != wb {
            *border = BorderColor::all(wb);
        }
    }

    let ap = &set.list[apt_i];
    let (twr, gnd) = freqs(apt_i);
    let here = &set.list[near];
    let (ntwr, ngnd) = freqs(near);
    let dep_name = game.dep.map(|d| set.list[d.airport].runways[d.runway].ends[d.end].ident.clone()).unwrap_or_default();
    let atis = (b'A' + ((near * 7 + (sim.time / 600.0) as usize) % 26) as u8) as char;
    let log_start = game.log.len().saturating_sub(LOG);
    let shown: Vec<&game::RadioMsg> = game.log[log_start..].iter().collect();

    for (mut t, mut c, which) in &mut txt {
        let (s, col): (String, Option<Color>) = match *which {
            Txt::Time => (format!("T+{}", clock(sim.time)), None),
            Txt::Route => (plan.map(|p| p.route(set)).unwrap_or_else(|| "—".into()), None),
            Txt::Sum => (
                match plan.and_then(|p| p.active_wp()) {
                    Some(w) => format!("Next {} at {:.0} ft · {:.1} NM to go · ETA {} · Fuel {}", w.id, w.alt_ft, total / NM, ete(total, v), crate::aircraft::fuel_text(sim.fs.fuel)),
                    None => "Arrived.".into(),
                },
                None,
            ),
            Txt::Leg(i, col) => {
                let s = rows.get(i).map(|r| r[col].clone()).unwrap_or_default();
                let done = plan.is_some_and(|p| i < p.active);
                (s, Some(if done { INK.with_alpha(0.4) } else { INK }))
            }
            Txt::AptInfo => {
                let mut s = format!("{}  {}\n", ap.name, ap.ident);
                s.push_str(&format!("Elevation {:.0} ft · {} stands\n\n", ap.elev * 3.280_84, ap.stands.len()));
                for r in &ap.runways {
                    s.push_str(&format!(
                        "Runway {}   {:.0} x {:.0} ft   {:03.0}° / {:03.0}°\n",
                        r.name(),
                        r.length * 3.280_84,
                        r.width * 3.280_84,
                        r.heading_deg(0),
                        r.heading_deg(1)
                    ));
                }
                s.push_str(&format!("\nTower {twr} · Ground {gnd}"));
                (s, None)
            }
            Txt::AtcHead => (format!("{}   Tower {ntwr} · Ground {ngnd}", short_name(&here.name)), None),
            Txt::Atis => (
                format!("Information {atis}: wind calm, visibility 10 km, few clouds 5000 ft, temperature 18, altimeter 29.92, departing runway {dep_name}."),
                None,
            ),
            Txt::AtcState => (
                match game.atc {
                    Atc::None => "No clearance. Contact for taxi.".into(),
                    Atc::TaxiOut => format!("Taxi to runway {dep_name}, hold short."),
                    Atc::Cleared => format!("Cleared for take-off, runway {dep_name}."),
                    Atc::Airborne => "Airborne. Contact when inbound.".into(),
                    Atc::TaxiIn => "Taxi to your stand.".into(),
                    Atc::Parked => "Parked.".into(),
                },
                None,
            ),
            Txt::MapBar => (
                format!("GS {:.0} KT   ALT {:.0} FT   HDG {:03.0}°   N up", v * 1.944, g.h * 3.280_84, sim.heading_deg()),
                None,
            ),
            Txt::Range => (format!("{} NM", RANGES[efb.range]), None),
            Txt::LogTime(i) => (shown.get(i).map(|m| clock(m.t)).unwrap_or_default(), None),
            Txt::LogFrom(i) => (shown.get(i).map(|m| m.from.clone()).unwrap_or_default(), Some(if shown.get(i).is_some_and(|m| m.me) { SKY } else { OK })),
            Txt::LogMsg(i) => (shown.get(i).map(|m| m.msg.clone()).unwrap_or_default(), None),
        };
        if t.0 != s {
            t.0 = s;
        }
        if let Some(col) = col
            && c.0 != col
        {
            c.0 = col;
        }
    }
    for (row, mut vis, mut bg, mut border) in &mut logs {
        let m = shown.get(row.0);
        vis.set_if_neq(if m.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        let me = m.is_some_and(|m| m.me);
        let (wb, wbg) = if me { (SKY, SKY.with_alpha(0.07)) } else { (OK, OK.with_alpha(0.06)) };
        if bg.0 != wbg {
            bg.0 = wbg;
        }
        if border.left != wb {
            *border = BorderColor::all(wb);
        }
    }
}

/// The north-up moving map: basemap, range rings, airports, the plan, the taxi route and the jet.
#[allow(clippy::too_many_arguments)]
fn draw_map(
    time: Res<Time>,
    game: Res<Game>,
    sim: Res<Sim>,
    airports: Res<Airports>,
    route: Res<TaxiRoute>,
    map: Option<Res<Basemap>>,
    mut efb: ResMut<Efb>,
    mut images: ResMut<Assets<Image>>,
    net: Res<crate::net::Net>,
    remotes: Query<(&crate::net::Remote, &crate::craft::Pose, &Visibility)>,
) {
    if !game.efb_open || game.screen != Screen::Flying {
        return;
    }
    if efb.tab != Tab::Map {
        efb.labels.clear();
        return;
    }
    efb.t_map -= time.delta_secs();
    if efb.t_map > 0.0 {
        return;
    }
    efb.t_map = 0.1;
    let Some(map) = map else { return };
    let set: &AirportSet = &airports.0;
    let g = sim.geo();
    let (w, h) = (MAP.0 as f32, MAP.1 as f32);
    let (cx, cy) = (w * 0.5, h * 0.5 + 14.0);
    let range = RANGES[efb.range];
    let r_m = range * NM;
    let sc = (w.min(h) * 0.5) as f64 / r_m;
    let px = |lat: f64, lon: f64| {
        let d = geo::offset_en(g.lat, g.lon, lat, lon);
        Vec2::new(cx + (d.x * sc) as f32, cy - (d.y * sc) as f32)
    };
    let mut labels: Vec<(Vec2, String, Color)> = vec![];
    let Efb { map: cv, map_img, .. } = &mut *efb;
    paint_basemap(cv, &map, 0.75, |x, y| geo::add_en(g.lat, g.lon, DVec2::new(((x - cx) as f64) / sc, ((cy - y) as f64) / sc)));
    for k in [0.5f32, 1.0] {
        let rr = (r_m * sc) as f32 * k;
        cv.ring(Vec2::new(cx, cy), rr, 1.5, hex(0x8fd3ff, 56));
        labels.push((Vec2::new(cx + 6.0, cy - rr + 2.0), format!("{} NM", range * k as f64), SKY.with_alpha(0.7)));
    }
    for ap in &set.list {
        let c = px(ap.lat, ap.lon);
        if c.x < -200.0 || c.y < -200.0 || c.x > w + 200.0 || c.y > h + 200.0 {
            continue;
        }
        for r in &ap.runways {
            let (a, b) = (ap.geo_of(r.ends[0].pos), ap.geo_of(r.ends[1].pos));
            cv.line(px(a.0, a.1), px(b.0, b.1), ((r.width * sc) as f32).max(3.0), hex(0xe8e6dc, 255));
        }
        labels.push((c + Vec2::new(10.0, -24.0), ap.ident.clone(), Color::WHITE));
    }
    if let Some(p) = &game.plan {
        let pts: Vec<Vec2> = p.wps.iter().map(|w| px(w.lat, w.lon)).collect();
        for i in p.active..pts.len() {
            let a = if i == p.active { px(g.lat, g.lon) } else { pts[i - 1] };
            cv.line(a, pts[i], 3.0, if i == p.active { hex(0xff5ad2, 255) } else { hex(0xff5ad2, 166) });
        }
        for (i, (wp, q)) in p.wps.iter().zip(&pts).enumerate() {
            let col = if i < p.active { hex(0xffffff, 90) } else if i == p.active { hex(0xff5ad2, 255) } else { hex(0xffffff, 255) };
            cv.fill_poly(&[*q + Vec2::new(0.0, -7.0), *q + Vec2::new(7.0, 0.0), *q + Vec2::new(0.0, 7.0), *q + Vec2::new(-7.0, 0.0)], col);
            if wp.kind != WpKind::Rwy {
                labels.push((*q + Vec2::new(10.0, 2.0), format!("{} {:.0}", wp.id, wp.alt_ft), Color::WHITE));
            }
        }
    }
    if sim.fs.on_ground
        && let Some((ai, pts)) = &route.route
    {
        let ap = &set.list[*ai];
        let q: Vec<Vec2> = pts
            .iter()
            .map(|p| {
                let (a, o) = ap.geo_of(*p);
                px(a, o)
            })
            .collect();
        cv.dashed(&q, 3.0, hex(0x3cff7a, 255), 8.0, 6.0);
    }
    // other pilots: a cyan diamond with name and altitude
    for (r, pose, vis) in &remotes {
        if *vis == Visibility::Hidden {
            continue;
        }
        let o = geo::from_ecef(pose.pos);
        let q = px(o.lat, o.lon);
        if q.x < 0.0 || q.y < 0.0 || q.x > w || q.y > h {
            continue;
        }
        cv.fill_poly(&[q + Vec2::new(0.0, -6.0), q + Vec2::new(6.0, 0.0), q + Vec2::new(0.0, 6.0), q + Vec2::new(-6.0, 0.0)], hex(0x5ec8ff, 255));
        labels.push((q + Vec2::new(9.0, -8.0), format!("{} {:.0} ft", net.name_of(r.id), o.h * 3.280_84), SKY));
    }
    let hd = sim.heading_deg().to_radians() as f32;
    let rot = |v: Vec2| Vec2::new(v.x * hd.cos() - v.y * hd.sin(), v.x * hd.sin() + v.y * hd.cos()) + Vec2::new(cx, cy);
    cv.fill_poly(&[rot(Vec2::new(0.0, -16.0)), rot(Vec2::new(11.0, 12.0)), rot(Vec2::new(0.0, 6.0)), rot(Vec2::new(-11.0, 12.0))], hex(0xffb547, 255));
    cv.upload(&mut images, map_img);
    efb.labels = labels;
}

fn place_labels(efb: Res<Efb>, game: Res<Game>, mut q: Query<(&MapLabel, &mut Text, &mut TextColor, &mut Node, &mut Visibility)>) {
    let on = game.efb_open && efb.tab == Tab::Map;
    for (l, mut t, mut c, mut n, mut v) in &mut q {
        let item = if on { efb.labels.get(l.0) } else { None };
        match item {
            Some((p, s, col)) if p.x > -40.0 && p.y > 24.0 && p.x < MAP.0 as f32 && p.y < MAP.1 as f32 - 10.0 => {
                v.set_if_neq(Visibility::Inherited);
                if t.0 != *s {
                    t.0 = s.clone();
                }
                if c.0 != *col {
                    c.0 = *col;
                }
                let (lx, ly) = (Val::Px(p.x), Val::Px(p.y - 9.0));
                if n.left != lx || n.top != ly {
                    n.left = lx;
                    n.top = ly;
                }
            }
            _ => {
                v.set_if_neq(Visibility::Hidden);
            }
        }
    }
}

fn draw_apt(game: Res<Game>, sim: Res<Sim>, airports: Res<Airports>, mut efb: ResMut<Efb>, mut images: ResMut<Assets<Image>>) {
    if !game.efb_open || efb.tab != Tab::Apt {
        return;
    }
    let set: &AirportSet = &airports.0;
    if set.list.is_empty() {
        return;
    }
    let g = sim.geo();
    let i = game.plan.as_ref().map(|p| p.dest).or_else(|| set.nearest(g.lat, g.lon).map(|n| n.0)).unwrap_or(0);
    if efb.apt_for == Some(i) {
        return;
    }
    efb.apt_for = Some(i);
    let Efb { apt, apt_img, .. } = &mut *efb;
    airport_diagram(apt, &set.list[i]);
    apt.upload(&mut images, apt_img);
}
