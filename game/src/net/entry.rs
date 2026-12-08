//! Typing: the pilot name and server address in the menu, and chat in flight (Enter opens it, Enter sends, Esc
//! cancels). While a line is open it takes the keyboard: the key state is cleared before the game and the flight
//! controls look at it, so typing "w" doesn't pitch the nose down.

use bevy::input::keyboard::{Key, KeyboardInput};
use bevy::input::ButtonState;
use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use super::proto::{self, MAX_CHAT, MAX_NAME};
use super::{Net, Request};
use crate::game::{self, Game, Screen};
use crate::origin::Frame;
use crate::ui::{Fonts, AMBER, DIM, GLASS, INK, SKY};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    Name,
    Addr,
    Chat,
}

impl Field {
    fn max(self) -> usize {
        match self {
            Field::Name => MAX_NAME,
            Field::Addr => 64,
            Field::Chat => MAX_CHAT,
        }
    }
}

/// What's remembered between runs.
#[derive(Serialize, Deserialize, Default, Clone)]
pub struct Prefs {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub addr: String,
}

pub const PREFS_FILE: &str = "multiplayer.json";

#[derive(Resource, Default)]
pub struct Entry {
    /// The open field and what's typed so far.
    pub open: Option<(Field, String)>,
    /// Last server address typed (the join field's text when closed).
    pub addr: String,
}

impl Entry {
    pub fn begin(&mut self, f: Field, net: &Net) {
        let start = match f {
            Field::Name => net.name.clone(),
            Field::Addr => self.addr.clone(),
            Field::Chat => String::new(),
        };
        self.open = Some((f, start));
    }

    pub fn is(&self, f: Field) -> bool {
        self.open.as_ref().is_some_and(|(o, _)| *o == f)
    }

    /// The field's text for display, with a caret when it is being typed in.
    pub fn shown(&self, f: Field, net: &Net) -> String {
        match &self.open {
            Some((o, s)) if *o == f => format!("{s}|"),
            _ => match f {
                Field::Name => net.name.clone(),
                Field::Addr => self.addr.clone(),
                Field::Chat => String::new(),
            },
        }
    }
}

/// Apply typed characters to `s`; returns `Some(true)` on Enter, `Some(false)` on Esc.
pub fn edit(s: &mut String, max: usize, key: &Key) -> Option<bool> {
    match key {
        Key::Enter => return Some(true),
        Key::Escape => return Some(false),
        Key::Backspace => {
            s.pop();
        }
        Key::Space => {
            if s.len() < max {
                s.push(' ');
            }
        }
        Key::Character(c) => {
            for ch in c.chars().filter(|c| !c.is_control()) {
                if s.len() + ch.len_utf8() <= max {
                    s.push(ch);
                }
            }
        }
        _ => {}
    }
    None
}

#[derive(Component)]
struct ChatLine;

#[derive(Component)]
struct NetLine;

pub struct EntryPlugin;

impl Plugin for EntryPlugin {
    fn build(&self, app: &mut App) {
        let prefs: Prefs = game::load_json(PREFS_FILE).unwrap_or_default();
        app.insert_resource(Entry { open: None, addr: prefs.addr })
            .add_systems(Startup, spawn)
            .add_systems(Update, (open_chat, typing, quick_chat).chain().before(Frame::Input))
            .add_systems(Update, show);
    }
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>) {
    // in flight: who's on, and the chat line when open
    commands
        .spawn((
            Node { position_type: PositionType::Absolute, bottom: Val::Px(14.0), left: Val::Percent(30.0), width: Val::Percent(40.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, row_gap: Val::Px(6.0), ..default() },
            GlobalZIndex(3),
            bevy::ui::FocusPolicy::Pass,
        ))
        .with_children(|c| {
            c.spawn((
                ChatLine,
                Text::new(""),
                fonts.semi(18.0),
                TextColor(INK),
                Node { padding: UiRect::axes(Val::Px(12.0), Val::Px(6.0)), border_radius: BorderRadius::all(Val::Px(8.0)), ..default() },
                BackgroundColor(GLASS),
                Visibility::Hidden,
            ));
            c.spawn((NetLine, Text::new(""), fonts.medium(14.0), TextColor(DIM), TextShadow::default()));
        });
}

fn open_chat(keys: Res<ButtonInput<KeyCode>>, game: Res<Game>, net: Res<Net>, mut entry: ResMut<Entry>) {
    if entry.open.is_none() && game.screen == Screen::Flying && net.my_id().is_some() && !game.efb_open && (keys.just_pressed(KeyCode::Enter) || keys.just_pressed(KeyCode::Slash)) {
        entry.begin(Field::Chat, &net);
    }
}

/// F1-F4 in flight: the calls you'd otherwise type, with where you are filled in.
pub const QUICK: [(KeyCode, &str); 4] = [(KeyCode::F1, "ready"), (KeyCode::F2, "taking off"), (KeyCode::F3, "on final"), (KeyCode::F4, "good flight!")];

fn quick_chat(keys: Res<ButtonInput<KeyCode>>, game: Res<Game>, mut net: ResMut<Net>, entry: Res<Entry>, sim: Res<crate::sim::Sim>, airports: Res<crate::airports::Airports>) {
    if entry.open.is_some() || game.screen != Screen::Flying || net.my_id().is_none() || net.request.is_some() {
        return;
    }
    let Some(&(_, what)) = QUICK.iter().find(|(k, _)| keys.just_pressed(*k)) else { return };
    let g = sim.geo();
    let at = airports.0.nearest(g.lat, g.lon).filter(|(_, d)| *d < 15_000.0).map(|(i, _)| airports.0.list[i].ident.clone());
    let text = match (what, at) {
        ("good flight!", _) | (_, None) => what.to_string(),
        (w, Some(ap)) => format!("{w} at {ap}"),
    };
    net.request = Some(Request::Chat(text));
}

fn typing(mut ev: MessageReader<KeyboardInput>, mut keys: ResMut<ButtonInput<KeyCode>>, mut entry: ResMut<Entry>, mut net: ResMut<Net>, game: Res<Game>) {
    let Some((field, mut s)) = entry.open.take() else {
        ev.clear();
        return;
    };
    // the chat line closes if the flight ends under it; the menu fields when the menu goes
    let screen_ok = match field {
        Field::Chat => game.screen == Screen::Flying,
        _ => game.screen == Screen::Menu,
    };
    if !screen_ok {
        return;
    }
    let mut done = None;
    for e in ev.read() {
        if e.state != ButtonState::Pressed {
            continue;
        }
        // the Enter or / that opened the chat line arrives this same frame
        if field == Field::Chat && s.is_empty() && matches!(&e.logical_key, Key::Character(c) if c == "/") && keys.just_pressed(KeyCode::Slash) {
            continue;
        }
        if field == Field::Chat && s.is_empty() && e.logical_key == Key::Enter && keys.just_pressed(KeyCode::Enter) {
            continue;
        }
        if let Some(d) = edit(&mut s, field.max(), &e.logical_key) {
            done = Some(d);
            break;
        }
    }
    keys.reset_all();
    match done {
        None => entry.open = Some((field, s)),
        Some(false) => {}
        Some(true) => {
            let s = s.trim().to_string();
            match field {
                Field::Chat => {
                    if !s.is_empty() {
                        net.request = Some(Request::Chat(s));
                    }
                }
                Field::Name => {
                    if !s.is_empty() {
                        net.name = proto::clean(&s, MAX_NAME);
                        save(&net, &entry);
                    }
                }
                Field::Addr => {
                    entry.addr = s.clone();
                    save(&net, &entry);
                    if !s.is_empty() {
                        net.request = Some(Request::Join(s));
                    }
                }
            }
        }
    }
}

pub fn save(net: &Net, entry: &Entry) {
    game::save_json(PREFS_FILE, &Prefs { name: net.name.clone(), addr: entry.addr.clone() });
}

#[allow(clippy::too_many_arguments, clippy::type_complexity)]
fn show(
    sim: Res<crate::sim::Sim>,
    entry: Res<Entry>,
    net: Res<Net>,
    game: Res<Game>,
    mut chat: Query<(&mut Text, &mut Visibility), (With<ChatLine>, Without<NetLine>)>,
    mut line: Query<(&mut Text, &mut TextColor), (With<NetLine>, Without<ChatLine>)>,
) {
    if let Ok((mut t, mut v)) = chat.single_mut() {
        let open = entry.is(Field::Chat);
        v.set_if_neq(if open { Visibility::Inherited } else { Visibility::Hidden });
        if open {
            let s = format!("Say: {}", entry.shown(Field::Chat, &net));
            if t.0 != s {
                t.0 = s;
            }
        }
    }
    if let Ok((mut t, mut c)) = line.single_mut() {
        let s = if !matches!(game.screen, Screen::Flying | Screen::Card) || !net.active() {
            String::new()
        } else if net.my_id().is_none() {
            net.status.clone()
        } else {
            let who = net.pilots_line();
            match net.watching {
                Some(id) => format!("Watching {}   ·   Tab for the next pilot", net.name_of(id)),
                None if entry.is(Field::Chat) => who,
                None if super::may_watch(&game, &sim) => format!("{who}   ·   Enter to chat · Tab to watch the others"),
                None => format!("{who}   ·   Enter to chat · F1-F4 quick calls"),
            }
        };
        let board = net.leaderboard();
        let s = if board.is_empty() || s.is_empty() { s } else { format!("{s}
{board}") };
        let col = if net.my_id().is_some() { SKY } else { AMBER };
        if t.0 != s {
            t.0 = s;
        }
        if c.0 != col {
            c.0 = col;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn editing() {
        let mut s = String::new();
        for k in [Key::Character("h".into()), Key::Character("i".into()), Key::Space, Key::Character("x".into()), Key::Backspace] {
            assert_eq!(edit(&mut s, 10, &k), None);
        }
        assert_eq!(s, "hi ");
        assert_eq!(edit(&mut s, 10, &Key::Enter), Some(true));
        assert_eq!(edit(&mut s, 10, &Key::Escape), Some(false));
    }

    #[test]
    fn editing_respects_the_limit() {
        let mut s = "abc".to_string();
        edit(&mut s, 4, &Key::Character("de".into()));
        assert_eq!(s, "abcd");
        edit(&mut s, 4, &Key::Space);
        assert_eq!(s, "abcd");
    }
}
