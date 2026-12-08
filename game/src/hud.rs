//! The flying HUD, ported from index.html / game.js: task line, speed and altitude tapes, the heading-up radar
//! with its guidance line, warnings, the tower's radio lines, the landing report, the systems panel along the
//! bottom and the key help (for the aircraft being flown). Text is only rewritten when it changes, so idle frames
//! do no layout work.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::math::DVec3;
use bevy::math::{DVec2, Vec2};
use bevy::prelude::*;

use crate::airports::{AirportSet, Airports};
use crate::camera::RenderScale;
use crate::canvas::{hex, paint_basemap, Basemap, Canvas};
use crate::aircraft::{self, KT};
use crate::flight;
use crate::game::{self, Game, Screen};
use crate::geo;
use crate::input::Controls;
use crate::origin::Frame;
use crate::sim::Sim;
use crate::taxi::TaxiRoute;
use crate::tiles::{TileCache, TileSource};
use crate::ui::{self, glass, text, Fonts, AMBER, DIM, INK, OK, SKY, WARN};

const RADAR_PX: usize = 320;

#[derive(Component)]
struct HudRoot;

#[derive(Component)]
struct LeftTape;

#[derive(Component)]
struct KeysBox;

#[derive(Component)]
struct WarnBox;

#[derive(Component)]
struct ReportBox;

#[derive(Component)]
struct RadioLine(usize);

#[derive(Component)]
struct ThrottleFill;

#[derive(Component, Clone, Copy, PartialEq, Eq)]
enum Field {
    Task,
    Spd,
    GAoa,
    Bank,
    Alt,
    Vs,
    Msl,
    Guide,
    Warn,
    RadioFrom(usize),
    RadioMsg(usize),
    ReportTitle,
    ReportText,
    Thr,
    Hdg,
    Gear,
    Hook,
    Flap,
    Sens,
    Brk,
    Fps,
    /// A line of the key help.
    Key(usize),
}

/// Lines in the key help box (aircraft::keys_help).
const KEY_LINES: usize = 7;

#[derive(Resource)]
struct Radar {
    cv: Canvas,
    image: Handle<Image>,
    t: f32,
}

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, (load_basemap, spawn).chain())
            .add_systems(Update, (texts, radar, layout).in_set(Frame::Place));
    }
}

fn load_basemap(mut commands: Commands, source: Res<TileSource>) {
    let map = match (&source.root, source.manifest.areas.first()) {
        (Some(root), Some(area)) => Basemap::load(root, area.bounds, 9),
        _ => Basemap::empty(),
    };
    commands.insert_resource(map);
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>, mut images: ResMut<Assets<Image>>) {
    let cv = Canvas::new(RADAR_PX, RADAR_PX);
    let image = images.add(cv.image());
    commands.insert_resource(Radar { cv, image: image.clone(), t: 0.0 });
    let f = &*fonts;
    let abs = |left: Val, right: Val, top: Val, bottom: Val| Node { position_type: PositionType::Absolute, left, right, top, bottom, ..default() };
    let auto = Val::Auto;

    commands
        .spawn((HudRoot, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, Visibility::Hidden))
        .with_children(|root| {
            // brief: title and the current task
            root.spawn(Node { flex_direction: FlexDirection::Column, max_width: Val::Px(440.0), row_gap: Val::Px(6.0), ..abs(Val::Px(16.0), auto, Val::Px(14.0), auto) })
                .with_children(|b| {
                    b.spawn(text("Circuit", f.bold(30.0), INK));
                    b.spawn((
                        Node { padding: UiRect::axes(Val::Px(11.0), Val::Px(7.0)), border: UiRect::left(Val::Px(3.0)), border_radius: BorderRadius::new(Val::ZERO, Val::Px(6.0), Val::Px(6.0), Val::ZERO), ..default() },
                        BackgroundColor(ui::GLASS),
                        BorderColor::all(AMBER),
                    ))
                    .with_child((text("", f.medium(16.0), INK), Field::Task));
                });

            // airspeed tape
            root.spawn((LeftTape, glass(Node { flex_direction: FlexDirection::Column, padding: UiRect::new(Val::Px(14.0), Val::Px(14.0), Val::Px(10.0), Val::Px(12.0)), min_width: Val::Px(112.0), ..abs(Val::Px(16.0), auto, Val::Percent(40.0), auto) })))
                .with_children(|t| {
                    t.spawn(text("Airspeed", f.medium(14.0), DIM));
                    t.spawn(Node { align_items: AlignItems::Baseline, column_gap: Val::Px(4.0), ..default() }).with_children(|r| {
                        r.spawn((text("0", f.semi(46.0), INK), Field::Spd));
                        r.spawn(text("kt", f.medium(14.0), DIM));
                    });
                    t.spawn((text("1.0 G · AoA 0°", f.medium(18.0), SKY), Field::GAoa));
                    t.spawn((text("Bank 0°", f.medium(15.0), DIM), Field::Bank));
                });

            // altitude tape
            root.spawn(glass(Node { flex_direction: FlexDirection::Column, align_items: AlignItems::End, padding: UiRect::new(Val::Px(14.0), Val::Px(14.0), Val::Px(10.0), Val::Px(12.0)), min_width: Val::Px(112.0), ..abs(auto, Val::Px(16.0), Val::Percent(40.0), auto) }))
                .with_children(|t| {
                    t.spawn(text("Altitude", f.medium(14.0), DIM));
                    t.spawn(Node { align_items: AlignItems::Baseline, column_gap: Val::Px(4.0), ..default() }).with_children(|r| {
                        r.spawn((text("0", f.semi(46.0), INK), Field::Alt));
                        r.spawn(text("ft", f.medium(14.0), DIM));
                    });
                    t.spawn((text("0 ft/min", f.medium(18.0), SKY), Field::Vs));
                    t.spawn((text("", f.medium(15.0), DIM), Field::Msl));
                });

            // radar and guidance
            root.spawn(glass(Node { flex_direction: FlexDirection::Column, width: Val::Px(172.0), padding: UiRect::all(Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..abs(auto, Val::Px(16.0), Val::Px(14.0), auto) }))
                .with_children(|m| {
                    m.spawn((ImageNode::new(image.clone()), Node { width: Val::Px(160.0), height: Val::Px(160.0), ..default() }));
                    m.spawn((text("", f.medium(14.0), INK), Field::Guide, Node { margin: UiRect::new(Val::Px(2.0), Val::Px(2.0), Val::Px(6.0), Val::Px(2.0)), min_height: Val::Px(34.0), ..default() }));
                });

            // radio lines, top centre
            root.spawn(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(4.0), width: Val::Px(560.0), margin: UiRect::left(Val::Px(-280.0)), ..abs(Val::Percent(50.0), auto, Val::Px(14.0), auto) })
                .with_children(|r| {
                    for i in 0..3 {
                        r.spawn((
                            RadioLine(i),
                            Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)), border: UiRect::left(Val::Px(3.0)), border_radius: BorderRadius::new(Val::ZERO, Val::Px(8.0), Val::Px(8.0), Val::ZERO), column_gap: Val::Px(5.0), flex_wrap: FlexWrap::Wrap, ..default() },
                            BackgroundColor(ui::GLASS),
                            BorderColor::all(OK),
                            Visibility::Hidden,
                        ))
                        .with_children(|l| {
                            l.spawn((text("", f.semi(15.0), OK), Field::RadioFrom(i)));
                            l.spawn((text("", f.medium(15.0), INK), Field::RadioMsg(i), Node { flex_shrink: 1.0, ..default() }));
                        });
                    }
                });

            // warning strip, centred
            let row = |top: Val, bottom: Val| Node { width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..abs(Val::ZERO, auto, top, bottom) };
            root.spawn(row(Val::Px(150.0), auto)).with_children(|w| {
                w.spawn((WarnBox, Node { padding: UiRect::axes(Val::Px(16.0), Val::Px(8.0)), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() }, BackgroundColor(WARN.with_alpha(0.92)), Visibility::Hidden))
                    .with_child((text("", f.semi(17.0), Color::WHITE), Field::Warn));
            });

            // landing report, centred above the panel
            root.spawn(row(auto, Val::Px(84.0))).with_children(|w| {
                w.spawn((
                    ReportBox,
                    Node { flex_direction: FlexDirection::Column, align_items: AlignItems::Center, max_width: Val::Px(620.0), padding: UiRect::axes(Val::Px(16.0), Val::Px(10.0)), border: UiRect::top(Val::Px(3.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..default() },
                    BackgroundColor(ui::GLASS),
                    BorderColor::all(OK),
                    Visibility::Hidden,
                ))
                .with_children(|r| {
                    r.spawn((text("", f.bold(24.0), OK), Field::ReportTitle));
                    r.spawn((text("", f.medium(16.0), INK), Field::ReportText, TextLayout::new(Justify::Center, LineBreak::WordBoundary)));
                });
            });

            // systems panel along the bottom
            root.spawn(Node { width: Val::Percent(100.0), justify_content: JustifyContent::Center, ..abs(Val::ZERO, auto, auto, Val::Px(16.0)) }).with_children(|w| {
                w.spawn(glass(Node { column_gap: Val::Px(18.0), align_items: AlignItems::Center, padding: UiRect::axes(Val::Px(16.0), Val::Px(9.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() }))
                    .with_children(|p| {
                        p.spawn(Node { align_items: AlignItems::Center, column_gap: Val::Px(8.0), ..default() }).with_children(|t| {
                            t.spawn(text("Throttle", f.medium(14.0), DIM));
                            t.spawn((Node { width: Val::Px(150.0), height: Val::Px(10.0), border_radius: BorderRadius::all(Val::Px(5.0)), overflow: Overflow::clip(), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.14))))
                                .with_child((ThrottleFill, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(AMBER)));
                            t.spawn((text("0%", f.semi(16.0), INK), Field::Thr, Node { min_width: Val::Px(40.0), ..default() }));
                        });
                        p.spawn(Node { align_items: AlignItems::Baseline, column_gap: Val::Px(6.0), ..default() }).with_children(|h| {
                            h.spawn(text("Heading", f.medium(13.0), DIM));
                            h.spawn((text("000°", f.semi(22.0), INK), Field::Hdg));
                        });
                        for fld in [Field::Gear, Field::Hook, Field::Flap, Field::Sens, Field::Brk] {
                            p.spawn((text("", f.medium(14.0), DIM), fld));
                        }
                        p.spawn((text("", f.medium(12.0), DIM), Field::Fps));
                    });
            });

            // key help, bottom left
            root.spawn((KeysBox, glass(Node { flex_direction: FlexDirection::Column, padding: UiRect::axes(Val::Px(12.0), Val::Px(10.0)), row_gap: Val::Px(2.0), ..abs(Val::Px(16.0), auto, auto, Val::Px(70.0)) })))
                .with_children(|k| {
                    for i in 0..KEY_LINES {
                        k.spawn((text("", f.medium(14.0), INK), Field::Key(i)));
                    }
                });
        });
}

fn on_off(on: bool) -> Color {
    if on { AMBER } else { DIM }
}

#[allow(clippy::too_many_arguments)]
fn texts(
    game: Res<Game>,
    sim: Res<Sim>,
    airports: Res<Airports>,
    cache: Res<TileCache>,
    controls: Res<Controls>,
    diag: Res<DiagnosticsStore>,
    rs: Option<Res<RenderScale>>,
    mut fields: Query<(&mut Text, &mut TextColor, &Field)>,
) {
    if game.screen == Screen::Menu {
        return;
    }
    let set: &AirportSet = &airports.0;
    let s = &sim.fs;
    let g = sim.geo();
    let agl = sim.agl().max(0.0);
    let (warn, _) = game::warning(&game, &sim, &cache);
    let hdg = {
        let h = sim.heading_deg().round() as i32 % 360;
        if h == 0 { 360 } else { h }
    };
    let fps = diag.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()).unwrap_or(0.0);
    let ac = s.ac;
    let hot = s.gload > ac.limits.g_max - 1.5 || s.alpha > flight::stall_alpha(s) * 0.9;
    let braking = controls.brake && s.on_ground;
    let help = aircraft::keys_help(ac);
    for (mut t, mut c, f) in &mut fields {
        let (v, col): (String, Option<Color>) = match *f {
            Field::Task => (if set.list.is_empty() { String::new() } else { game::task_text(&game, set, &sim) }, None),
            Field::Spd => (format!("{:.0}", s.speed * KT), None),
            Field::GAoa => (format!("{:.1} G · AoA {:.0}°", s.gload, s.alpha.to_degrees()), Some(if hot { WARN } else { SKY })),
            Field::Bank => {
                let b = s.roll.to_degrees();
                (format!("Bank {:.0}° {}", b.abs(), if b.abs() < 1.0 { "" } else if b > 0.0 { "R" } else { "L" }), None)
            }
            Field::Alt => (format!("{:.0}", agl * 3.280_84), None),
            Field::Vs => {
                let fpm = (s.vs * 196.85 / 10.0).round() * 10.0;
                (format!("{}{fpm:.0} ft/min", if fpm > 0.0 { "+" } else { "" }), None)
            }
            Field::Msl => (format!("MSL {:.0} ft", g.h * 3.280_84), None),
            Field::Guide => (if set.list.is_empty() { String::new() } else { game::guidance(&game, set, &sim) }, None),
            Field::Warn => (warn.clone(), None),
            Field::RadioFrom(i) => (game.toasts.get(i).map(|(m, _)| format!("{}:", m.from)).unwrap_or_default(), None),
            Field::RadioMsg(i) => (game.toasts.get(i).map(|(m, _)| m.msg.clone()).unwrap_or_default(), None),
            Field::ReportTitle => (game.report.as_ref().map(|r| r.0.clone()).unwrap_or_default(), None),
            Field::ReportText => (game.report.as_ref().map(|r| r.1.clone()).unwrap_or_default(), None),
            Field::Thr => (format!("{:.0}%{}", s.throttle * 100.0, if ac.afterburner() && s.throttle > 0.9 { " AB" } else { "" }), None),
            Field::Hdg => (format!("{hdg:03}°"), None),
            Field::Gear if !ac.retractable() => ("Gear fixed".into(), Some(DIM)),
            Field::Gear => (
                (if s.gear_pos > 0.97 { "Gear down" } else if s.gear_pos < 0.03 { "Gear up" } else { "Gear moving" }).into(),
                Some(on_off(s.gear_pos > 0.03)),
            ),
            Field::Hook if !ac.hook => (String::new(), None),
            Field::Hook => (
                (if s.hook_pos > 0.9 { "Hook down" } else if s.hook_pos < 0.1 { "Hook up" } else { "Hook moving" }).into(),
                Some(on_off(s.hook_pos > 0.1)),
            ),
            Field::Flap => {
                let names = ac.flaps.settings;
                (format!("Flaps {}", names[s.flap_sel.min(names.len() - 1)].name), Some(on_off(s.tef > 0.5)))
            }
            Field::Sens => (format!("Stick {:.0}%", game.settings.sens * 100.0), None),
            Field::Brk => ((if braking { "Brakes on" } else { "Brakes off" }).into(), Some(on_off(braking))),
            Field::Fps => (
                match &rs {
                    Some(rs) => format!("{fps:.0} fps · {:.0}% res · {} · fuel {}", rs.scale * 100.0, ac.short, aircraft::fuel_text(s.fuel)),
                    None => format!("{fps:.0} fps"),
                },
                None,
            ),
            Field::Key(i) => (help.get(i).cloned().unwrap_or_default(), None),
        };
        if t.0 != v {
            t.0 = v;
        }
        if let Some(col) = col
            && c.0 != col
        {
            c.0 = col;
        }
    }
}

/// Show and hide the HUD's parts.
#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn layout(
    game: Res<Game>,
    sim: Res<Sim>,
    cache: Res<TileCache>,
    mut root: Query<&mut Visibility, With<HudRoot>>,
    mut keys: Query<&mut Visibility, (With<KeysBox>, Without<HudRoot>)>,
    mut warn: Query<&mut Visibility, (With<WarnBox>, Without<HudRoot>, Without<KeysBox>)>,
    mut report: Query<&mut Visibility, (With<ReportBox>, Without<HudRoot>, Without<KeysBox>, Without<WarnBox>)>,
    mut lines: Query<(&mut Visibility, &mut BackgroundColor, &RadioLine), (Without<HudRoot>, Without<KeysBox>, Without<WarnBox>, Without<ReportBox>)>,
    mut tape: Query<&mut Node, (With<LeftTape>, Without<ThrottleFill>)>,
    mut fill: Query<&mut Node, (With<ThrottleFill>, Without<LeftTape>)>,
) {
    let vis = |on: bool| if on { Visibility::Inherited } else { Visibility::Hidden };
    let flying = game.screen != Screen::Menu;
    for mut v in &mut root {
        v.set_if_neq(if flying { Visibility::Visible } else { Visibility::Hidden });
    }
    for mut v in &mut keys {
        v.set_if_neq(vis(game.show_keys && !game.efb_open));
    }
    let (w, _) = game::warning(&game, &sim, &cache);
    for mut v in &mut warn {
        v.set_if_neq(vis(!w.is_empty()));
    }
    for mut v in &mut report {
        v.set_if_neq(vis(game.report.is_some()));
    }
    for (mut v, mut bg, l) in &mut lines {
        let t = game.toasts.get(l.0);
        v.set_if_neq(vis(t.is_some()));
        let a = if t.is_some_and(|t| t.1 > 9.0) { 0.35 } else { 0.78 };
        if (bg.0.alpha() - a).abs() > 0.01 {
            bg.0 = ui::GLASS.with_alpha(a);
        }
    }
    let left = if game.efb_open { Val::Px(632.0) } else { Val::Px(16.0) };
    for mut n in &mut tape {
        if n.left != left {
            n.left = left;
        }
    }
    let pct = Val::Percent((sim.fs.throttle * 100.0) as f32);
    for mut n in &mut fill {
        if n.width != pct {
            n.width = pct;
        }
    }
}

/// Redraw the heading-up radar a few times a second: aerial basemap, runways and taxiways, the taxi route on
/// the ground, the flight plan in the air, a pointer to the nearest field, and the jet.
#[allow(clippy::too_many_arguments)]
fn radar(
    time: Res<Time>,
    game: Res<Game>,
    sim: Res<Sim>,
    airports: Res<Airports>,
    route: Res<TaxiRoute>,
    map: Option<Res<Basemap>>,
    mut radar: ResMut<Radar>,
    mut images: ResMut<Assets<Image>>,
    remotes: Query<(&crate::net::Remote, &crate::craft::Pose, &Visibility)>,
) {
    if game.screen == Screen::Menu {
        return;
    }
    radar.t -= time.delta_secs();
    if radar.t > 0.0 {
        return;
    }
    radar.t = 1.0 / 15.0;
    let Some(map) = map else { return };
    let set: &AirportSet = &airports.0;
    let g = sim.geo();
    let w = RADAR_PX as f32;
    let c = w * 0.5;
    let r_m = if sim.fs.on_ground { 1500.0 } else { 6000.0 };
    let sc = c as f64 / r_m;
    let h = sim.heading_deg().to_radians();
    let (fwd, right) = (DVec2::new(h.sin(), h.cos()), DVec2::new(h.cos(), -h.sin()));
    let to_px = |d: DVec2| Vec2::new((c as f64 + d.dot(right) * sc) as f32, (c as f64 - d.dot(fwd) * sc) as f32);
    let geo_px = |lat: f64, lon: f64| to_px(geo::offset_en(g.lat, g.lon, lat, lon));

    let Radar { cv, image, .. } = &mut *radar;
    paint_basemap(cv, &map, 0.55, |x, y| {
        let d = right * ((x - c) as f64 / sc) + fwd * ((c - y) as f64 / sc);
        geo::add_en(g.lat, g.lon, d)
    });
    for k in [2.5f32, 1.25] {
        cv.ring(Vec2::splat(c), c / k, 2.0, hex(0x8fd3ff, 64));
    }
    for ap in &set.list {
        if geo::distance_m(g.lat, g.lon, ap.lat, ap.lon) > r_m * 1.6 + 4000.0 {
            continue;
        }
        let ap_px = |p: DVec2| {
            let (la, lo) = ap.geo_of(p);
            geo_px(la, lo)
        };
        for r in &ap.runways {
            let (a, b) = (r.ends[0].pos - r.dir(0) * 5000.0, r.ends[1].pos + r.dir(0) * 5000.0);
            cv.dashed(&[ap_px(a), ap_px(b)], 2.0, hex(0xffb547, 100), 8.0, 8.0);
        }
        for t in &ap.taxiways {
            let pts: Vec<Vec2> = t.pts.iter().map(|p| ap_px(*p)).collect();
            cv.polyline(&pts, ((t.width * sc) as f32).max(1.5), hex(0xc8cdd2, 170));
        }
        for r in &ap.runways {
            cv.line(ap_px(r.ends[0].pos), ap_px(r.ends[1].pos), ((r.width * sc) as f32).max(4.0), hex(0xf3efe6, 255));
        }
    }
    if sim.fs.on_ground
        && let Some((ai, pts)) = &route.route
    {
        let ap = &set.list[*ai];
        let px: Vec<Vec2> = pts
            .iter()
            .map(|p| {
                let (la, lo) = ap.geo_of(*p);
                geo_px(la, lo)
            })
            .collect();
        cv.dashed(&px, 3.0, hex(0x3cff7a, 255), 6.0, 5.0);
    }
    if !sim.fs.on_ground
        && let Some(p) = &game.plan
        && p.active < p.wps.len()
    {
        let mut px = vec![Vec2::splat(c)];
        px.extend(p.wps[p.active..].iter().map(|w| geo_px(w.lat, w.lon)));
        cv.polyline(&px, 2.5, hex(0xff5ad2, 255));
    }
    // a pointer at the rim toward the nearest field when it's off the scope
    if let Some((i, _)) = set.nearest(g.lat, g.lon) {
        let ap = &set.list[i];
        let q = geo_px(ap.lat, ap.lon) - Vec2::splat(c);
        if q.length() > c - 10.0 {
            let ang = q.y.atan2(q.x);
            let at = Vec2::splat(c) + Vec2::new(ang.cos(), ang.sin()) * (c - 14.0);
            let tri = |a: f32| at + Vec2::new(a.cos(), a.sin()) * 12.0;
            cv.fill_poly(&[tri(ang), tri(ang + 2.4), tri(ang - 2.4)], hex(0xffb547, 255));
        }
    }
    // other pilots: a chevron along their heading, white above us and blue below; a dot on the rim when far
    for (_, pose, vis) in &remotes {
        if *vis == Visibility::Hidden {
            continue;
        }
        let o = geo::from_ecef(pose.pos);
        let d = geo::offset_en(g.lat, g.lon, o.lat, o.lon);
        let col = if o.h >= g.h { hex(0xffffff, 255) } else { hex(0x5ec8ff, 255) };
        let p = to_px(d);
        let q = p - Vec2::splat(c);
        if q.length() > c - 8.0 {
            let at = Vec2::splat(c) + q.normalize() * (c - 9.0);
            cv.fill_poly(&[at + Vec2::new(0.0, -4.0), at + Vec2::new(4.0, 0.0), at + Vec2::new(0.0, 4.0), at + Vec2::new(-4.0, 0.0)], col);
            continue;
        }
        let local = geo::ecef_to_local(o.lat, o.lon) * (pose.q * DVec3::NEG_Z);
        let dir = DVec2::new(local.x, -local.z).normalize_or(DVec2::Y);
        let side = DVec2::new(dir.y, -dir.x);
        let k = 1.0 / sc;
        let tip = to_px(d + dir * 12.0 * k);
        let l = to_px(d - dir * 8.0 * k - side * 8.0 * k);
        let r = to_px(d - dir * 8.0 * k + side * 8.0 * k);
        cv.fill_poly(&[tip, r, p, l], col);
    }
    let jet = [Vec2::new(c, c - 16.0), Vec2::new(c + 11.0, c + 12.0), Vec2::new(c, c + 6.0), Vec2::new(c - 11.0, c + 12.0)];
    cv.fill_poly(&jet, hex(0xffb547, 255));
    cv.ring(Vec2::splat(c), c - 2.0, 3.0, hex(0x8fd3ff, 128));
    cv.mask_circle(Vec2::splat(c), c - 1.0);
    cv.upload(&mut images, image);
}
