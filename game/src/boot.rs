//! Opening the game: the menu comes up on its own, over an opaque backdrop (the 3-D view behind it shows only sky),
//! with no terrain streaming and no airport models. Pressing Fly loads the world: the airport models are made, and
//! the terrain around the start streams in behind a loading screen; the flight starts once the ground is in
//! (or after `MAX_WAIT`, so a slow machine never strands you there).

use bevy::prelude::*;

use crate::airports::Airports;
use crate::game::{self, Game, Screen, StartCtx, World};
use crate::theater::Ground;
use crate::ui::{Fonts, DIM, INK, SCREEN_DK, SKY};

/// Shortest loading screen (s): long enough for the first tiles around the start to be asked for.
const MIN_WAIT: f64 = 0.8;
const MAX_WAIT: f64 = 20.0;
/// Frames in a row with nothing loading before we call it done.
const SETTLED_FRAMES: u32 = 20;

#[derive(Component)]
struct Backdrop;

#[derive(Component)]
struct LoadingRoot;

#[derive(Component)]
enum LoadText {
    Title,
    Detail,
}

#[derive(Component)]
struct Bar;

pub struct BootPlugin;

impl Plugin for BootPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, (spawn, maximize)).add_systems(Update, ((load, show).chain(), fit_ui));
    }
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>) {
    let full = || Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() };
    commands.spawn((Backdrop, full(), BackgroundColor(SCREEN_DK), GlobalZIndex(4)));
    commands
        .spawn((
            LoadingRoot,
            Node { flex_direction: FlexDirection::Column, justify_content: JustifyContent::Center, align_items: AlignItems::Center, row_gap: Val::Px(14.0), ..full() },
            BackgroundColor(SCREEN_DK),
            GlobalZIndex(7),
            Visibility::Hidden,
        ))
        .with_children(|c| {
            c.spawn((LoadText::Title, Text::new(""), fonts.bold(44.0), TextColor(INK)));
            c.spawn((Node { width: Val::Px(360.0), height: Val::Px(6.0), border_radius: BorderRadius::all(Val::Px(3.0)), overflow: Overflow::clip(), ..default() }, BackgroundColor(Color::srgba(1.0, 1.0, 1.0, 0.1))))
                .with_children(|b| {
                    b.spawn((Bar, Node { width: Val::Percent(0.0), height: Val::Percent(100.0), ..default() }, BackgroundColor(SKY)));
                });
            c.spawn((LoadText::Detail, Text::new(""), fonts.medium(16.0), TextColor(DIM)));
        });
}

/// Open maximised: the 1440 x 900 default is taller than many laptop screens once display scaling is applied,
/// which cut off the bottom of the menu.
fn maximize(mut windows: Query<&mut Window, With<bevy::window::PrimaryWindow>>) {
    for mut w in &mut windows {
        w.set_maximized(true);
    }
}

/// The UI was laid out for a window about 900 px tall: scale it down to fit shorter ones (and keep it whole).
pub fn ui_scale_for(width: f32, height: f32) -> f32 {
    (height / 900.0).min(width / 1300.0).clamp(0.55, 1.0)
}

fn fit_ui(windows: Query<&Window, With<bevy::window::PrimaryWindow>>, mut scale: ResMut<UiScale>) {
    let Ok(w) = windows.single() else { return };
    let s = ui_scale_for(w.width(), w.height());
    if (scale.0 - s).abs() > 0.01 {
        scale.0 = s;
    }
}

/// What fraction of the way we are, from the time waited and the tiles still loading.
pub fn progress(waited: f64, ready: usize, loading: usize) -> f32 {
    let tiles = if ready + loading == 0 { 0.0 } else { ready as f64 / (ready + loading) as f64 };
    let time = (waited / MAX_WAIT).min(1.0);
    (tiles * 0.9 + time * 0.1).clamp(0.0, 1.0) as f32
}

#[allow(clippy::too_many_arguments)]
fn load(
    mut commands: Commands,
    mut game: ResMut<Game>,
    mut ctx: StartCtx,
    time: Res<Time<Real>>,
    mut settled: Local<u32>,
    mut models: Local<bool>,
) {
    let now = time.elapsed_secs_f64();
    let World::Loading(since) = game.world else { return };
    let Some(t0) = since else {
        // first frame of loading: make the airport models (once per run)
        if !*models {
            *models = true;
            commands.run_system_cached(crate::airports::spawn);
        }
        game.world = World::Loading(Some(now));
        *settled = 0;
        return;
    };
    let (_, loading) = ctx.ground.stats();
    *settled = if loading == 0 { *settled + 1 } else { 0 };
    let waited = now - t0;
    if (waited >= MIN_WAIT && *settled >= SETTLED_FRAMES) || waited >= MAX_WAIT {
        let airports: Res<Airports> = Res::clone(&ctx.airports);
        let set = airports.0.clone();
        game.world = World::Ready;
        // placed again now the ground under the start is known
        game::start_flight(&mut game, &set, &mut ctx);
    }
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn show(
    game: Res<Game>,
    airports: Res<Airports>,
    ground: Res<Ground>,
    time: Res<Time<Real>>,
    mut backdrop: Query<&mut Visibility, (With<Backdrop>, Without<LoadingRoot>)>,
    mut root: Query<&mut Visibility, (With<LoadingRoot>, Without<Backdrop>)>,
    mut texts: Query<(&LoadText, &mut Text)>,
    mut bar: Query<&mut Node, With<Bar>>,
) {
    let vis = |on: bool| if on { Visibility::Inherited } else { Visibility::Hidden };
    // the backdrop stands in for the world until there is one; once flying, the menu sits over the scene again
    for mut v in &mut backdrop {
        v.set_if_neq(vis(game.world != World::Ready && game.screen == Screen::Menu));
    }
    let loading = matches!(game.world, World::Loading(_));
    for mut v in &mut root {
        v.set_if_neq(vis(loading));
    }
    let World::Loading(since) = game.world else { return };
    let waited = since.map_or(0.0, |t| time.elapsed_secs_f64() - t);
    let (ready, pending) = ground.stats();
    let name = airports.0.list.get(game.sel).map(|a| format!("{}  {}", game::short_name(&a.name), a.ident)).unwrap_or_default();
    for (which, mut t) in &mut texts {
        let s = match which {
            LoadText::Title => format!("Loading {name}"),
            LoadText::Detail => format!("{} · {} · terrain {ready} tiles, {pending} to go", game.aircraft().name, game.start.label()),
        };
        if t.0 != s {
            t.0 = s;
        }
    }
    if let Ok(mut n) = bar.single_mut() {
        let w = Val::Percent(100.0 * progress(waited, ready, pending));
        if n.width != w {
            n.width = w;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ui_scales_down_for_small_windows_only() {
        assert_eq!(ui_scale_for(1440.0, 900.0), 1.0);
        assert_eq!(ui_scale_for(2560.0, 1400.0), 1.0);
        assert!((ui_scale_for(1280.0, 720.0) - 0.8).abs() < 0.02);
        assert_eq!(ui_scale_for(400.0, 300.0), 0.55);
    }

    #[test]
    fn progress_goes_from_zero_to_one() {
        assert_eq!(progress(0.0, 0, 0), 0.0);
        assert!(progress(1.0, 5, 5) > 0.4 && progress(1.0, 5, 5) < 0.5);
        assert_eq!(progress(MAX_WAIT, 10, 0), 1.0);
    }
}
