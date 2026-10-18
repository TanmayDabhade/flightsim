//! Keyboard -> flight input, with the JS version's ramp: a held key starts at 30% and reaches full deflection
//! over ~0.4 s. Stick convention: ↑/W pushes the nose down, ↓/S pulls it up.

use bevy::prelude::*;
use bevy::window::{MonitorSelection, PrimaryWindow, WindowMode};

use crate::flight;
use crate::origin::Frame;

#[derive(Resource)]
pub struct Controls {
    pub input: flight::Input,
    pub brake: bool,
    /// Stick sensitivity (0.3..2): scales both the deflection and how fast a held key ramps up.
    pub sens: f64,
    held: [f64; 3],
    sign: [f64; 3],
}

impl Default for Controls {
    fn default() -> Self {
        Self { input: flight::Input::default(), brake: false, sens: 1.0, held: [0.0; 3], sign: [0.0; 3] }
    }
}

pub struct InputPlugin;

impl Plugin for InputPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Controls>().add_systems(Update, (read_controls, fullscreen).in_set(Frame::Input));
    }
}

fn axis(keys: &ButtonInput<KeyCode>, pos: &[KeyCode], neg: &[KeyCode]) -> f64 {
    (pos.iter().any(|k| keys.pressed(*k)) as i32 - neg.iter().any(|k| keys.pressed(*k)) as i32) as f64
}

fn read_controls(keys: Res<ButtonInput<KeyCode>>, time: Res<Time>, mut c: ResMut<Controls>) {
    use KeyCode::*;
    let dt = time.delta_secs_f64();
    let raw = [
        axis(&keys, &[ArrowDown, KeyS], &[ArrowUp, KeyW]),
        axis(&keys, &[ArrowRight, KeyD], &[ArrowLeft, KeyA]),
        axis(&keys, &[KeyX], &[KeyZ]),
    ];
    let fine = if keys.any_pressed([AltLeft, AltRight]) { 0.4 } else { 1.0 };
    let ramp = 0.55 / c.sens;
    let mut out = [0.0; 3];
    for a in 0..3 {
        if raw[a] != c.sign[a] {
            c.held[a] = 0.0;
            c.sign[a] = raw[a];
        }
        if raw[a] != 0.0 {
            c.held[a] += dt;
        }
        out[a] = raw[a] * (0.3 + c.held[a] / ramp).min(1.0) * c.sens * fine;
    }
    c.input = flight::Input {
        pitch: out[0],
        roll: out[1],
        yaw: out[2],
        throttle: axis(&keys, &[KeyE, ShiftLeft, ShiftRight], &[KeyQ]),
    };
    c.brake = keys.pressed(Space);
}

fn fullscreen(keys: Res<ButtonInput<KeyCode>>, mut windows: Query<&mut Window, With<PrimaryWindow>>) {
    if !keys.just_pressed(KeyCode::KeyF) {
        return;
    }
    for mut w in &mut windows {
        w.mode = match w.mode {
            WindowMode::Windowed => WindowMode::BorderlessFullscreen(MonitorSelection::Current),
            _ => WindowMode::Windowed,
        };
    }
}
