//! Minimal flight data overlay until the real HUD (piece 3) lands.

use bevy::diagnostic::{DiagnosticsStore, FrameTimeDiagnosticsPlugin};
use bevy::prelude::*;
use bevy::text::FontSize;

use crate::airports::Airports;
use crate::camera::RenderScale;
use crate::flight::FLAP_NAMES;
use crate::geo;
use crate::origin::Frame;
use crate::sim::Sim;

#[derive(Component)]
struct Readout;

pub struct HudPlugin;

impl Plugin for HudPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(FrameTimeDiagnosticsPlugin::default())
            .add_systems(Startup, spawn)
            .add_systems(Update, update.in_set(Frame::Place));
    }
}

fn spawn(mut commands: Commands) {
    let font = |px: f32| TextFont { font_size: FontSize::Px(px), ..default() };
    commands.spawn((
        Readout,
        Text::new(""),
        font(17.0),
        TextColor(Color::srgb(0.75, 1.0, 0.8)),
        Node { position_type: PositionType::Absolute, left: Val::Px(16.0), top: Val::Px(14.0), ..default() },
    ));
    commands.spawn((
        Text::new(
            "W/S pitch | A/D roll | Z/X rudder & steer | E/Shift & Q throttle | G gear | V flaps | Space brake | \
             T approach | Y line up | R restart | C chase | drag to look | F fullscreen",
        ),
        font(13.0),
        TextColor(Color::srgba(1.0, 1.0, 1.0, 0.6)),
        Node { position_type: PositionType::Absolute, left: Val::Px(16.0), bottom: Val::Px(12.0), ..default() },
    ));
}

fn update(
    sim: Res<Sim>,
    airports: Res<Airports>,
    diag: Res<DiagnosticsStore>,
    rs: Option<Res<RenderScale>>,
    mut q: Query<&mut Text, With<Readout>>,
) {
    let g = geo::from_ecef(sim.pos);
    let s = &sim.fs;
    let mut text = format!(
        "SPD {:>4.0} kt   ALT {:>6.0} ft   AGL {:>6.0} ft   HDG {:03.0}   VS {:>+6.0} fpm\nTHR {:>3.0}%{}   G {:>4.1}   AOA {:>4.1}   GEAR {}   FLAP {}{}\n{:.4}, {:.4}",
        s.speed * 1.943_84,
        g.h * 3.280_84,
        (g.h - sim.ground) * 3.280_84,
        sim.heading_deg(),
        s.vs * 196.85,
        s.throttle * 100.0,
        if s.throttle > 0.9 { " AB" } else { "" },
        s.gload,
        s.alpha.to_degrees(),
        if s.gear { "DOWN" } else { "UP" },
        FLAP_NAMES[s.flap_sel],
        if s.on_ground { "   ON GROUND" } else { "" },
        g.lat,
        g.lon,
    );
    let fps = diag.get(&FrameTimeDiagnosticsPlugin::FPS).and_then(|d| d.smoothed()).unwrap_or(0.0);
    if let Some(rs) = rs {
        text.push_str(&format!("\n{fps:.0} fps   render {}x{} ({:.0}%)", rs.size.x, rs.size.y, rs.scale * 100.0));
    }
    if let Some((i, d)) = airports.0.nearest(g.lat, g.lon) {
        let ap = &airports.0.list[i];
        text.push_str(&format!("   {} {:.1} nm", ap.ident, d / 1852.0));
    }
    if !sim.message.is_empty() {
        text.push_str("\n\n");
        text.push_str(&sim.message);
    }
    for mut t in &mut q {
        t.0 = text.clone();
    }
}
