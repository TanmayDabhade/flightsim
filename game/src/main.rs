//! Circuit: a native jet flight game on a round, streamed Earth. Bevy renders through wgpu, which on macOS
//! means Metal; the startup log prints the adapter (look for `backend: Metal`).

mod airports;
mod camera;
mod flight;
mod geo;
mod geom;
mod hud;
mod input;
mod jet;
mod origin;
mod sim;
mod sky;
mod terrain;
mod tiles;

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
            origin::OriginPlugin,
            sim::SimPlugin, // inserts the render origin and jet pose the others start from
            input::InputPlugin,
            camera::CameraPlugin,
            sky::SkyPlugin,
            terrain::TerrainPlugin,
            tiles::TilesPlugin, // loads the airports too: they shape the terrain
            airports::AirportsPlugin,
            jet::JetPlugin,
            hud::HudPlugin,
        ))
        .run();
}
