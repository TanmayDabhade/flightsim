//! Start menu and result card, ported from index.html / game.js: pick an aircraft, one of the real airports (with
//! a diagram drawn from the same data the physics uses), a start position, the stick sensitivity, then fly. The card
//! comes up after a crash with "fly again" and "change airport".

use bevy::prelude::*;

use crate::aircraft;
use crate::airports::{AirportSet, Airports};
use crate::canvas::{airport_diagram, Canvas};
use crate::game::{self, best_key, menu_order, short_name, Game, Screen, StartCtx, StartKind, World};
use crate::ui::{self, button, glass, text, Fonts, AMBER, DIM, EDGE, INK, OK, SKY, WARN};

const DIAGRAM: (usize, usize) = (480, 300);

#[derive(Component)]
struct MenuRoot;

#[derive(Component)]
struct CardRoot;

#[derive(Component, Clone, Copy, PartialEq)]
enum MenuBtn {
    /// Index into aircraft::ALL.
    Aircraft(usize),
    Airport(usize),
    Start(StartKind),
    SensDown,
    SensUp,
    Fly,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum CardBtn {
    Again,
    Change,
}

#[derive(Component, Clone, Copy, PartialEq)]
enum MenuText {
    Name,
    Info,
    Best,
    Hint,
    Sens,
    Keys,
    CardTitle,
    CardText,
}

#[derive(Resource)]
struct Diagram {
    cv: Canvas,
    image: Handle<Image>,
    drawn: Option<usize>,
}

pub struct MenuPlugin;

impl Plugin for MenuPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn)
            .add_systems(Update, (press, card_press, sync, diagram));
    }
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>, airports: Res<Airports>, mut images: ResMut<Assets<Image>>) {
    let set: &AirportSet = &airports.0;
    let cv = Canvas::new(DIAGRAM.0, DIAGRAM.1);
    let image = images.add(cv.image());
    commands.insert_resource(Diagram { cv, image: image.clone(), drawn: None });
    let f = &*fonts;
    let pad = |h: f32, v: f32| UiRect::axes(Val::Px(h), Val::Px(v));

    commands
        .spawn((MenuRoot, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, justify_content: JustifyContent::SpaceBetween, ..default() }, GlobalZIndex(5)))
        .with_children(|root| {
            root.spawn((Node { flex_direction: FlexDirection::Column, padding: UiRect::new(Val::Px(28.0), Val::Px(28.0), Val::Px(22.0), Val::Px(18.0)), row_gap: Val::Px(8.0), ..default() }, BackgroundColor(Color::srgba(0.03, 0.08, 0.12, 0.55))))
                .with_children(|h| {
                    h.spawn(text("Circuit", f.bold(64.0), INK));
                    h.spawn(text(
                        "Choose an aircraft and a starting airport in the San Francisco Bay Area. Take off, climb above 300 ft, then land on any runway.",
                        f.medium(18.0),
                        INK,
                    ));
                });

            root.spawn(Node { flex_direction: FlexDirection::Column, padding: UiRect::new(Val::Px(24.0), Val::Px(24.0), Val::ZERO, Val::Px(20.0)), row_gap: Val::Px(12.0), ..default() })
                .with_children(|sheet| {
                    // aircraft
                    sheet
                        .spawn(glass(Node { column_gap: Val::Px(6.0), padding: UiRect::all(Val::Px(10.0)), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() }))
                        .with_children(|row| {
                            for (i, ac) in aircraft::ALL.iter().enumerate() {
                                row.spawn((
                                    Button,
                                    MenuBtn::Aircraft(i),
                                    Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, flex_basis: Val::Px(0.0), padding: pad(12.0, 8.0), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(9.0)), row_gap: Val::Px(2.0), ..default() },
                                    BackgroundColor(Color::NONE),
                                    BorderColor::all(EDGE),
                                    ui::Blocks,
                                ))
                                .with_children(|b| {
                                    b.spawn(text(ac.name, f.bold(20.0), INK));
                                    t_line(b, f, ac.blurb.into(), SKY);
                                });
                            }
                        });

                    crate::net::panel::build(sheet, f);

                    sheet.spawn(Node { column_gap: Val::Px(12.0), align_items: AlignItems::Stretch, ..default() }).with_children(|row| {
                        // airport grid
                        row.spawn(glass(Node {
                            display: Display::Grid,
                            grid_template_columns: RepeatedGridTrack::flex(3, 1.0),
                            row_gap: Val::Px(6.0),
                            column_gap: Val::Px(6.0),
                            padding: UiRect::all(Val::Px(10.0)),
                            flex_grow: 1.0,
                            border_radius: BorderRadius::all(Val::Px(12.0)),
                            ..default()
                        }))
                        .with_children(|grid| {
                            for i in menu_order(set) {
                                let ap = &set.list[i];
                                let longest = ap.runways.iter().map(|r| r.length).fold(0.0, f64::max);
                                grid.spawn((
                                    Button,
                                    MenuBtn::Airport(i),
                                    Node { flex_direction: FlexDirection::Column, padding: pad(10.0, 7.0), border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(9.0)), row_gap: Val::Px(2.0), ..default() },
                                    BackgroundColor(Color::NONE),
                                    BorderColor::all(EDGE),
                                    ui::Blocks,
                                ))
                                .with_children(|b| {
                                    b.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Baseline, ..default() }).with_children(|t| {
                                        t.spawn(text(ap.ident.clone(), f.bold(20.0), INK));
                                        t.spawn(text(short_name(&ap.name), f.medium(16.0), INK));
                                    });
                                    t_line(b, f, format!("{} runway{} · longest {:.0} ft", ap.runways.len(), if ap.runways.len() == 1 { "" } else { "s" }, longest * 3.280_84), SKY);
                                });
                            }
                        });
                        // selected airport
                        row.spawn(glass(Node { flex_direction: FlexDirection::Column, padding: UiRect::all(Val::Px(10.0)), row_gap: Val::Px(6.0), width: Val::Px(DIAGRAM.0 as f32 + 20.0), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() }))
                            .with_children(|d| {
                                d.spawn((ImageNode::new(image.clone()), Node { width: Val::Px(DIAGRAM.0 as f32), height: Val::Px(DIAGRAM.1 as f32), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() }));
                                d.spawn((text("", f.semi(24.0), INK), MenuText::Name));
                                d.spawn((text("", f.medium(15.0), SKY), MenuText::Info));
                                d.spawn((text("", f.medium(14.0), DIM), MenuText::Best));
                            });
                    });

                    // foot: start position, stick, controls, fly
                    sheet.spawn(glass(Node { column_gap: Val::Px(20.0), align_items: AlignItems::Center, padding: pad(14.0, 12.0), border_radius: BorderRadius::all(Val::Px(12.0)), ..default() })).with_children(|foot| {
                        foot.spawn(Node { column_gap: Val::Px(10.0), align_items: AlignItems::Center, ..default() }).with_children(|s| {
                            s.spawn(text("Start", f.medium(14.0), DIM));
                            s.spawn(Node { border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(8.0)), overflow: Overflow::clip(), ..default() })
                                .insert(BorderColor::all(EDGE))
                                .with_children(|seg| {
                                    for k in StartKind::ALL {
                                        seg.spawn(button(MenuBtn::Start(k), format!("{}  {}", k.label(), k.key()), f.semi(18.0), DIM, Color::NONE, pad(14.0, 9.0)));
                                    }
                                });
                        });
                        foot.spawn(Node { column_gap: Val::Px(8.0), align_items: AlignItems::Center, ..default() }).with_children(|s| {
                            s.spawn(text("Stick", f.medium(14.0), DIM));
                            s.spawn(button(MenuBtn::SensDown, "−", f.semi(20.0), INK, Color::srgba(1.0, 1.0, 1.0, 0.08), pad(10.0, 4.0)));
                            s.spawn((text("100%", f.semi(17.0), INK), MenuText::Sens, Node { min_width: Val::Px(46.0), justify_content: JustifyContent::Center, ..default() }));
                            s.spawn(button(MenuBtn::SensUp, "+", f.semi(20.0), INK, Color::srgba(1.0, 1.0, 1.0, 0.08), pad(10.0, 4.0)));
                        });
                        foot.spawn(Node { flex_direction: FlexDirection::Column, flex_grow: 1.0, ..default() }).with_children(|c| {
                            c.spawn((text("", f.medium(14.0), DIM), MenuText::Keys));
                            t_line(c, f, "Space brakes · T tower · B flight bag · Up / Down pick airport · [ ] stick".into(), DIM);
                        });
                        foot.spawn(Node { column_gap: Val::Px(14.0), align_items: AlignItems::Center, ..default() }).with_children(|fly| {
                            fly.spawn((text("", f.medium(14.0), DIM), MenuText::Hint));
                            fly.spawn(button(MenuBtn::Fly, "Fly  (Enter)", f.semi(24.0), ui::hex(0x1b1204), AMBER, pad(30.0, 13.0)));
                        });
                    });
                });
        });

    // result card
    commands
        .spawn((
            CardRoot,
            Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), justify_content: JustifyContent::Center, align_items: AlignItems::Center, ..default() },
            BackgroundColor(Color::srgba(0.03, 0.08, 0.12, 0.45)),
            GlobalZIndex(6),
            Visibility::Hidden,
        ))
        .with_children(|c| {
            c.spawn(glass(Node { flex_direction: FlexDirection::Column, row_gap: Val::Px(12.0), padding: pad(28.0, 26.0), max_width: Val::Px(520.0), border_radius: BorderRadius::all(Val::Px(16.0)), ..default() }))
                .with_children(|inner| {
                    inner.spawn((text("", f.bold(48.0), WARN), MenuText::CardTitle));
                    inner.spawn((text("", f.medium(17.0), INK), MenuText::CardText));
                    inner.spawn(Node { column_gap: Val::Px(10.0), ..default() }).with_children(|b| {
                        b.spawn(button(CardBtn::Again, "Fly again  (Enter)", f.semi(20.0), ui::hex(0x1b1204), AMBER, pad(22.0, 12.0)));
                        b.spawn(button(CardBtn::Change, "Change airport", f.semi(20.0), INK, Color::NONE, pad(22.0, 12.0)));
                    });
                });
        });
}

fn t_line(p: &mut ChildSpawnerCommands, f: &Fonts, s: String, c: Color) {
    p.spawn(text(s, f.medium(14.0), c));
}

fn press(q: Query<(&Interaction, &MenuBtn), Changed<Interaction>>, mut game: ResMut<Game>, mut ctx: StartCtx) {
    if game.screen != Screen::Menu || matches!(game.world, World::Loading(_)) {
        return;
    }
    let airports = ctx.airports.0.clone();
    let set: &AirportSet = &airports;
    for (i, b) in &q {
        if *i != Interaction::Pressed {
            continue;
        }
        match *b {
            MenuBtn::Aircraft(k) => {
                let ac = aircraft::ALL[k];
                if !std::ptr::eq(game.aircraft(), ac) {
                    game.set_aircraft(ac);
                    game.resumable = false;
                    game::reset(&mut game, set, &mut ctx);
                }
            }
            MenuBtn::Airport(a) => {
                if game.sel != a {
                    game.sel = a;
                    game.resumable = false;
                    game.plan_dest = None;
                    game::reset(&mut game, set, &mut ctx);
                }
            }
            MenuBtn::Start(k) => {
                if game.start != k {
                    game.start = k;
                    game.resumable = false;
                    game::reset(&mut game, set, &mut ctx);
                }
            }
            MenuBtn::SensDown => {
                let v = game.settings.sens - 0.05;
                game.set_sens(v, false);
            }
            MenuBtn::SensUp => {
                let v = game.settings.sens + 0.05;
                game.set_sens(v, false);
            }
            MenuBtn::Fly => game::fly(&mut game, set, &mut ctx),
        }
    }
}

fn card_press(q: Query<(&Interaction, &CardBtn), Changed<Interaction>>, mut game: ResMut<Game>, mut ctx: StartCtx) {
    if game.screen != Screen::Card {
        return;
    }
    let airports = ctx.airports.0.clone();
    let set: &AirportSet = &airports;
    for (i, b) in &q {
        if *i == Interaction::Pressed {
            match b {
                CardBtn::Again => game::start_flight(&mut game, set, &mut ctx),
                CardBtn::Change => game::open_menu(&mut game, set, &mut ctx),
            }
        }
    }
}

#[allow(clippy::type_complexity)]
fn sync(
    game: Res<Game>,
    airports: Res<Airports>,
    mut menu: Query<&mut Visibility, (With<MenuRoot>, Without<CardRoot>)>,
    mut card: Query<&mut Visibility, (With<CardRoot>, Without<MenuRoot>)>,
    mut btns: Query<(&MenuBtn, &Interaction, &mut BackgroundColor, &mut BorderColor, &Children)>,
    mut labels: Query<&mut TextColor, Without<MenuText>>,
    mut texts: Query<(&mut Text, &mut TextColor, &MenuText)>,
) {
    let vis = |on: bool| if on { Visibility::Visible } else { Visibility::Hidden };
    for mut v in &mut menu {
        v.set_if_neq(vis(game.screen == Screen::Menu && !matches!(game.world, World::Loading(_))));
    }
    for mut v in &mut card {
        v.set_if_neq(vis(game.screen == Screen::Card));
    }
    if game.screen == Screen::Flying {
        return;
    }
    let set: &AirportSet = &airports.0;
    for (b, inter, mut bg, mut border, kids) in &mut btns {
        let hover = *inter != Interaction::None;
        let (want_bg, want_border, label) = match *b {
            MenuBtn::Aircraft(k) if std::ptr::eq(aircraft::ALL[k], game.aircraft()) => (Color::srgba(1.0, 0.71, 0.28, 0.16), AMBER, None),
            MenuBtn::Aircraft(_) => (Color::NONE, if hover { SKY.with_alpha(0.55) } else { EDGE }, None),
            MenuBtn::Airport(i) if i == game.sel => (Color::srgba(1.0, 0.71, 0.28, 0.16), AMBER, None),
            MenuBtn::Airport(_) => (Color::NONE, if hover { SKY.with_alpha(0.55) } else { EDGE }, None),
            MenuBtn::Start(k) if k == game.start => (Color::srgba(1.0, 0.71, 0.28, 0.2), Color::NONE, Some(AMBER)),
            MenuBtn::Start(_) => (Color::NONE, Color::NONE, Some(if hover { INK } else { DIM })),
            MenuBtn::Fly => (if hover { AMBER.lighter(0.08) } else { AMBER }, Color::NONE, None),
            MenuBtn::SensDown | MenuBtn::SensUp => (Color::srgba(1.0, 1.0, 1.0, if hover { 0.16 } else { 0.08 }), Color::NONE, None),
        };
        if bg.0 != want_bg {
            bg.0 = want_bg;
        }
        if border.top != want_border {
            *border = BorderColor::all(want_border);
        }
        if let Some(lc) = label {
            for n in 0..kids.len() {
                if let Ok(mut tc) = labels.get_mut(kids[n])
                    && tc.0 != lc
                {
                    tc.0 = lc;
                }
            }
        }
    }
    if set.list.is_empty() {
        // no tiles/airports.json (the tiles folder isn't in git): say how to get them instead of a dead menu
        for (mut t, mut c, which) in &mut texts {
            let v = match which {
                MenuText::Name => "No airports found".to_string(),
                MenuText::Info => "Copy the tiles folder from a machine that has it into the repo root, or build it: python tools/tilegen/tilegen.py download, then global and bay --quick, then python tools/airports/airports.py.".to_string(),
                _ => continue,
            };
            if t.0 != v {
                t.0 = v;
            }
            if c.0 != WARN {
                c.0 = WARN;
            }
        }
        return;
    }
    let ap = &set.list[game.sel];
    for (mut t, mut c, which) in &mut texts {
        let (v, col) = match which {
            MenuText::Name => (format!("{}  {}", ap.name, ap.ident), None),
            MenuText::Info => {
                let rws: Vec<String> = ap.runways.iter().map(|r| format!("{} ({:.0} ft)", r.name(), r.length * 3.280_84)).collect();
                (format!("Runways {} · elevation {:.0} ft · {} stands", rws.join(", "), ap.elev * 3.280_84, ap.stands.len()), None)
            }
            MenuText::Best => {
                let ac = game.aircraft();
                (
                    match game.bests.get(&best_key(ac, &ap.ident)) {
                        Some(b) => format!("Best {} landing here: {} ({} ft/min)", ac.short, b.score, b.fpm),
                        None => format!("No {} landing here yet", ac.short),
                    },
                    None,
                )
            }
            MenuText::Hint => ((if game.resumable { "Esc to resume your flight." } else { "" }).into(), None),
            MenuText::Sens => (format!("{:.0}%", game.settings.sens * 100.0), None),
            MenuText::Keys => (aircraft::menu_keys(game.aircraft()), None),
            MenuText::CardTitle => {
                let good = game.card.as_ref().is_some_and(|c| c.good);
                (game.card.as_ref().map(|c| c.title.clone()).unwrap_or_default(), Some(if good { OK } else { WARN }))
            }
            MenuText::CardText => (game.card.as_ref().map(|c| c.text.clone()).unwrap_or_default(), None),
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

fn diagram(game: Res<Game>, airports: Res<Airports>, mut d: ResMut<Diagram>, mut images: ResMut<Assets<Image>>) {
    let set: &AirportSet = &airports.0;
    if game.screen != Screen::Menu || set.list.is_empty() || d.drawn == Some(game.sel) {
        return;
    }
    d.drawn = Some(game.sel);
    let Diagram { cv, image, .. } = &mut *d;
    airport_diagram(cv, &set.list[game.sel]);
    cv.upload(&mut images, image);
}
