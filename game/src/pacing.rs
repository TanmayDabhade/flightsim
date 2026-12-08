//! How often the app updates and renders. Flying runs at the display's rate; the menu and the result card only
//! need a frame when something happens, so they wait for input or at most 1/30 s; a window in the background
//! drops to 10 frames a second. Every frame costs real CPU and GPU time here (the renderer recomputes the sky
//! and re-uploads its buffers each frame), so idle screens running flat out kept the fans going.

use std::time::Duration;

use bevy::prelude::*;
use bevy::winit::{UpdateMode, WinitSettings};

use crate::game::{Game, Screen, World};

pub struct PacingPlugin;

impl Plugin for PacingPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pace);
    }
}

pub fn pacing(screen: Screen) -> WinitSettings {
    let focused = match screen {
        Screen::Flying => UpdateMode::Continuous,
        Screen::Menu | Screen::Card => UpdateMode::reactive_low_power(Duration::from_secs_f64(1.0 / 30.0)),
    };
    WinitSettings { focused_mode: focused, unfocused_mode: UpdateMode::reactive_low_power(Duration::from_secs_f64(0.1)) }
}

fn pace(game: Res<Game>, mut winit: ResMut<WinitSettings>, mut last: Local<Option<(Screen, bool)>>) {
    // loading streams tiles as fast as it can
    let loading = matches!(game.world, World::Loading(_));
    if *last != Some((game.screen, loading)) {
        *last = Some((game.screen, loading));
        *winit = if loading { pacing(Screen::Flying) } else { pacing(game.screen) };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait(m: UpdateMode) -> Option<Duration> {
        match m {
            UpdateMode::Continuous => None,
            UpdateMode::Reactive { wait, .. } => Some(wait),
        }
    }

    #[test]
    fn flying_is_continuous_and_idle_screens_wait() {
        assert_eq!(wait(pacing(Screen::Flying).focused_mode), None);
        for s in [Screen::Menu, Screen::Card] {
            let w = wait(pacing(s).focused_mode).expect("idle screens are reactive");
            assert!((w.as_secs_f64() - 1.0 / 30.0).abs() < 1e-9);
        }
        for s in [Screen::Menu, Screen::Flying, Screen::Card] {
            assert_eq!(wait(pacing(s).unfocused_mode), Some(Duration::from_millis(100)));
        }
    }
}
