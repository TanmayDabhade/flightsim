//! The menu's multiplayer row: your pilot name, Host, a server address with Join, games heard on the local
//! network (one click to join), Leave, and how it's going.

use bevy::prelude::*;

use super::entry::{self, Entry, Field};
use super::lan::Lan;
use super::proto::DEFAULT_PORT;
use super::{proto, Net, Remote, Request, Role};
use crate::game::{self, Game, Screen, StartCtx, World};
use crate::geo;
use crate::ui::{self, glass, text, Fonts, AMBER, DIM, EDGE, INK, OK, SKY, WARN};

const LAN_SLOTS: usize = 3;

#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum NetBtn {
    Name,
    Host,
    Addr,
    Join,
    Lan(usize),
    Leave,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum NetText {
    Name,
    Addr,
    Lan(usize),
    Status,
}

pub struct PanelPlugin;

impl Plugin for PanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (press, follow_others, sync).chain());
    }
}

fn field_btn(p: &mut ChildSpawnerCommands, f: &Fonts, b: NetBtn, t: NetText, min_w: f32) {
    p.spawn((
        Button,
        b,
        Node { padding: UiRect::axes(Val::Px(10.0), Val::Px(6.0)), min_width: Val::Px(min_w), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(7.0)), align_items: AlignItems::Center, ..default() },
        BackgroundColor(Color::srgba(0.0, 0.0, 0.0, 0.25)),
        BorderColor::all(EDGE),
        ui::Blocks,
    ))
    .with_children(|c| {
        c.spawn((text("", f.semi(17.0), INK), t));
    });
}

fn plain_btn(p: &mut ChildSpawnerCommands, f: &Fonts, b: NetBtn, label: &str) {
    p.spawn(ui::button(b, label, f.semi(17.0), INK, Color::srgba(1.0, 1.0, 1.0, 0.08), UiRect::axes(Val::Px(14.0), Val::Px(6.0))));
}

/// Spawned by the menu, between the aircraft and the airports.
pub fn build(sheet: &mut ChildSpawnerCommands, f: &Fonts) {
    sheet
        .spawn(glass(Node { column_gap: Val::Px(8.0), row_gap: Val::Px(6.0), align_items: AlignItems::Center, flex_wrap: FlexWrap::Wrap, padding: UiRect::axes(Val::Px(14.0), Val::Px(8.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() }))
        .with_children(|row| {
            row.spawn(text("Multiplayer", f.medium(14.0), DIM));
            row.spawn(text("Pilot", f.medium(14.0), DIM));
            field_btn(row, f, NetBtn::Name, NetText::Name, 120.0);
            plain_btn(row, f, NetBtn::Host, "Host");
            row.spawn(text("or join", f.medium(14.0), DIM));
            field_btn(row, f, NetBtn::Addr, NetText::Addr, 190.0);
            plain_btn(row, f, NetBtn::Join, "Join");
            for i in 0..LAN_SLOTS {
                row.spawn((
                    Button,
                    NetBtn::Lan(i),
                    Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(7.0)), display: Display::None, ..default() },
                    BackgroundColor(Color::srgba(0.5, 0.88, 0.63, 0.12)),
                    BorderColor::all(OK.with_alpha(0.5)),
                    ui::Blocks,
                ))
                .with_children(|c| {
                    c.spawn((text("", f.semi(17.0), OK), NetText::Lan(i)));
                });
            }
            plain_btn(row, f, NetBtn::Leave, "Leave");
            row.spawn((text("", f.medium(14.0), SKY), NetText::Status, Node { flex_grow: 1.0, ..default() }));
        });
}

fn press(q: Query<(&Interaction, &NetBtn), Changed<Interaction>>, game: Res<Game>, mut net: ResMut<Net>, mut entry: ResMut<Entry>, lan: Option<Res<Lan>>) {
    if game.screen != Screen::Menu {
        return;
    }
    for (i, b) in &q {
        if *i != Interaction::Pressed {
            continue;
        }
        // clicking anywhere in the row commits nothing typed half-way; it just closes the field
        let was = entry.open.take();
        match *b {
            NetBtn::Name => {
                if !matches!(was, Some((Field::Name, _))) {
                    entry.begin(Field::Name, &net);
                }
            }
            NetBtn::Addr => {
                if !matches!(was, Some((Field::Addr, _))) {
                    entry.begin(Field::Addr, &net);
                }
            }
            NetBtn::Host => net.request = Some(Request::Host(DEFAULT_PORT)),
            NetBtn::Join => {
                // a half-typed address counts
                if let Some((Field::Addr, s)) = was {
                    entry.addr = s.trim().to_string();
                    entry::save(&net, &entry);
                }
                if entry.addr.trim().is_empty() {
                    net.status = "Type the host's address first (e.g. 192.168.1.20)".into();
                    entry.begin(Field::Addr, &net);
                } else {
                    net.request = Some(Request::Join(entry.addr.clone()));
                }
            }
            NetBtn::Lan(k) => {
                if let Some(f) = lan.as_ref().and_then(|l| l.found.get(k)) {
                    net.request = Some(Request::Join(f.addr.to_string()));
                }
            }
            NetBtn::Leave => net.request = Some(Request::Leave),
        }
    }
}

/// Just joined, still in the menu: pick the airport nearest the others (the host first) so we start together.
fn follow_others(mut net: ResMut<Net>, mut game: ResMut<Game>, mut ctx: StartCtx, remotes: Query<&Remote>) {
    if net.placed || net.my_id().is_none() || !matches!(net.role, Role::Client { .. }) || game.screen != Screen::Menu || game.resumable || matches!(game.world, World::Loading(_)) {
        return;
    }
    let mut best: Option<&Remote> = None;
    for r in &remotes {
        let flying = r.track.latest().is_some_and(|s| s.flags & proto::FLAG_IDLE == 0);
        if flying && best.is_none_or(|b| r.id < b.id) {
            best = Some(r);
        }
    }
    let Some(r) = best else { return };
    let Some(s) = r.track.latest() else { return };
    net.placed = true;
    let g = geo::from_ecef(s.pos);
    let airports = ctx.airports.0.clone();
    if let Some((i, _)) = airports.nearest(g.lat, g.lon)
        && i != game.sel
    {
        game.sel = i;
        game.plan_dest = None;
        game::reset(&mut game, &airports, &mut ctx);
        let who = net.name_of(r.id);
        game.notice(format!("{who} is near {}: selected it so you start together", airports.list[i].ident));
    }
}

#[allow(clippy::type_complexity)]
fn sync(
    game: Res<Game>,
    net: Res<Net>,
    entry: Res<Entry>,
    lan: Option<Res<Lan>>,
    mut btns: Query<(&NetBtn, &Interaction, &mut Node, &mut BorderColor)>,
    mut texts: Query<(&NetText, &mut Text, &mut TextColor)>,
) {
    if game.screen != Screen::Menu {
        return;
    }
    let found = lan.as_ref().map(|l| l.found.as_slice()).unwrap_or(&[]);
    let joined_or_joining = matches!(net.role, Role::Client { .. });
    let hosting = matches!(net.role, Role::Host { .. });
    for (b, inter, mut node, mut border) in &mut btns {
        let show = match *b {
            NetBtn::Host => !net.active(),
            NetBtn::Join | NetBtn::Addr => !net.active(),
            NetBtn::Lan(k) => !net.active() && k < found.len(),
            NetBtn::Leave => net.active(),
            NetBtn::Name => true,
        };
        let d = if show { Display::Flex } else { Display::None };
        if node.display != d {
            node.display = d;
        }
        let focus = match *b {
            NetBtn::Name => entry.is(Field::Name),
            NetBtn::Addr => entry.is(Field::Addr),
            _ => false,
        };
        let want = if focus {
            AMBER
        } else if *inter != Interaction::None {
            SKY.with_alpha(0.6)
        } else if matches!(b, NetBtn::Lan(_)) {
            OK.with_alpha(0.5)
        } else if matches!(b, NetBtn::Name | NetBtn::Addr) {
            EDGE
        } else {
            Color::NONE
        };
        if border.top != want {
            *border = BorderColor::all(want);
        }
    }
    for (t, mut s, mut c) in &mut texts {
        let (v, col) = match *t {
            NetText::Name => (entry.shown(Field::Name, &net), INK),
            NetText::Addr => {
                let v = entry.shown(Field::Addr, &net);
                if v.is_empty() { ("server address".into(), DIM) } else { (v, INK) }
            }
            NetText::Lan(k) => (found.get(k).map(|f| format!("Join {} ({})", f.beacon.name, f.beacon.pilots)).unwrap_or_default(), OK),
            NetText::Status => {
                let col = if hosting || (joined_or_joining && net.my_id().is_some()) {
                    OK
                } else if net.status.starts_with("Can't") || net.status.starts_with("Couldn't") || net.status.starts_with("Lost") || net.status.starts_with("Network") {
                    WARN
                } else {
                    SKY
                };
                let v = if !net.active() && net.status.is_empty() {
                    if found.is_empty() { "Fly with friends: one hosts, the others join.".into() } else { "Games on your network:".into() }
                } else if net.active() && !net.roster.is_empty() {
                    format!("{}  ·  {}", net.status, net.names())
                } else {
                    net.status.clone()
                };
                (v, col)
            }
        };
        if s.0 != v {
            s.0 = v;
        }
        if c.0 != col {
            c.0 = col;
        }
    }
}
