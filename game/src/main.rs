//! Circuit: a native jet flight game on a round, streamed Earth. Bevy renders through wgpu, which on macOS
//! means Metal; the startup log prints the adapter (look for `backend: Metal`).

// Release builds on Windows open no console window next to the game.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod aircraft;
mod airports;
mod camera;
mod canvas;
mod craft;
mod efb;
mod fleet;
mod flight;
mod game;
mod geo;
mod geom;
mod hud;
mod input;
mod jet;
mod menu;
mod origin;
mod pacing;
mod paths;
mod plan;
mod sim;
mod sky;
mod sound;
mod taxi;
mod terrain;
mod tiles;
mod ui;
mod viper;

use bevy::prelude::*;

fn main() {
    App::new()
        .add_plugins(DefaultPlugins.set(WindowPlugin {
            primary_window: Some(Window {
                title: "Circuit".into(),
                resolution: (1440, 900).into(),
                ..default()
            }),
            ..default()
        }))
        .add_plugins((
            ui::UiKitPlugin,
            origin::OriginPlugin,
            game::GamePlugin,
            sim::SimPlugin, // inserts the render origin and focus the others start from
            input::InputPlugin,
            camera::CameraPlugin,
            sky::SkyPlugin,
            terrain::TerrainPlugin,
            tiles::TilesPlugin, // loads the airports too: they shape the terrain
        ))
        .add_plugins((
            airports::AirportsPlugin,
            fleet::FleetPlugin,
            taxi::TaxiPlugin,
            jet::JetPlugin,
            hud::HudPlugin,
            menu::MenuPlugin,
            efb::EfbPlugin,
            sound::SoundPlugin,
            pacing::PacingPlugin,
        ))
        .run();
}
