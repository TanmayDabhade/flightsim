//! Circuit: a native jet flight game over a hand-made open world. Bevy renders through wgpu, which on macOS
//! means Metal; the startup log prints the adapter (look for `backend: Metal`).

mod aircraft;
mod airports;
mod bases;
mod boot;
mod camera;
mod canvas;
mod clouds;
mod craft;
mod efb;
mod flight;
mod game;
mod geo;
mod geom;
mod hud;
mod input;
mod jet;
mod layout;
mod marks;
mod menu;
mod net;
mod origin;
mod pacing;
mod pavement;
mod plan;
mod sim;
mod sky;
mod sound;
mod taxi;
mod terrain;
mod theater;
mod timing;
mod ui;
mod viper;

use bevy::prelude::*;

fn main() {
    let args = net::NetArgs::parse(std::env::args().skip(1));
    if let Some(port) = args.server {
        if let Err(e) = net::run_server(port) {
            eprintln!("circuit relay: {e}");
            std::process::exit(1);
        }
        return;
    }
    if let Some(addr) = &args.bot {
        let Some(server) = net::resolve(addr) else {
            eprintln!("circuit: can't find {addr}");
            std::process::exit(1);
        };
        if let Err(e) = net::bot::run_bots(server, args.bots.max(1)) {
            eprintln!("circuit bots: {e}");
            std::process::exit(1);
        }
        return;
    }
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
            theater::TheaterPlugin, // makes the airports too: they shape the terrain
        ))
        .add_plugins((
            airports::AirportsPlugin,
            pavement::PavementPlugin,
            clouds::CloudsPlugin,
            taxi::TaxiPlugin,
            jet::JetPlugin,
            viper::ViperPlugin,
            hud::HudPlugin,
            marks::MarksPlugin,
            menu::MenuPlugin,
            efb::EfbPlugin,
            sound::SoundPlugin,
            pacing::PacingPlugin,
            timing::TimingPlugin,
            net::NetPlugin { args },
            boot::BootPlugin,
        ))
        .run();
}
