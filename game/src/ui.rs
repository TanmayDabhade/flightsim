//! Shared UI pieces: the bundled Barlow Condensed font (it has the °, · and – the default font lacks), the
//! colour palette from the JS version's style.css, and small builders for its glass panels and buttons.

use bevy::prelude::*;
use bevy::ui::FocusPolicy;

use crate::game::{Game, Screen};

pub const INK: Color = Color::srgb(0.953, 0.937, 0.902);
pub const DIM: Color = Color::srgb(0.725, 0.769, 0.8);
pub const AMBER: Color = Color::srgb(1.0, 0.71, 0.278);
pub const SKY: Color = Color::srgb(0.561, 0.827, 1.0);
pub const WARN: Color = Color::srgb(1.0, 0.353, 0.306);
pub const OK: Color = Color::srgb(0.498, 0.878, 0.627);
pub const MAGENTA: Color = Color::srgb(1.0, 0.353, 0.824);
pub const GLASS: Color = Color::srgba(0.031, 0.078, 0.125, 0.78);
pub const EDGE: Color = Color::srgba(0.561, 0.827, 1.0, 0.28);
pub const SCREEN: Color = Color::srgb(0.063, 0.125, 0.18);
pub const SCREEN_DK: Color = Color::srgb(0.039, 0.086, 0.125);

#[derive(Resource, Clone)]
pub struct Fonts {
    pub medium: Handle<Font>,
    pub semi: Handle<Font>,
    pub bold: Handle<Font>,
}

impl Fonts {
    pub fn medium(&self, px: f32) -> TextFont {
        font(&self.medium, px)
    }
    pub fn semi(&self, px: f32) -> TextFont {
        font(&self.semi, px)
    }
    pub fn bold(&self, px: f32) -> TextFont {
        font(&self.bold, px)
    }
}

pub fn font(h: &Handle<Font>, px: f32) -> TextFont {
    TextFont { font: FontSource::Handle(h.clone()), font_size: FontSize::Px(px), ..default() }
}

/// Set when the mouse is over a UI panel, so dragging there doesn't swing the camera.
#[derive(Resource, Default)]
pub struct PointerOverUi(pub bool);

/// Marks UI nodes that should swallow the mouse (panels, buttons).
#[derive(Component)]
pub struct Blocks;

pub struct UiKitPlugin;

impl Plugin for UiKitPlugin {
    fn build(&self, app: &mut App) {
        let server = app.world().resource::<AssetServer>();
        let fonts = Fonts {
            medium: server.load("fonts/BarlowCondensed-Medium.ttf"),
            semi: server.load("fonts/BarlowCondensed-SemiBold.ttf"),
            bold: server.load("fonts/BarlowCondensed-Bold.ttf"),
        };
        app.insert_resource(fonts).init_resource::<PointerOverUi>().add_systems(PreUpdate, pointer_over_ui.after(bevy::ui::UiSystems::Focus));
    }
}

fn pointer_over_ui(q: Query<(&Interaction, &InheritedVisibility), With<Blocks>>, game: Res<Game>, mut over: ResMut<PointerOverUi>) {
    over.0 = game.screen != Screen::Flying || q.iter().any(|(i, v)| v.get() && *i != Interaction::None);
}

/// A glass panel: translucent dark blue with a thin sky-blue edge and rounded corners.
pub fn glass(node: Node) -> impl Bundle {
    (
        Node { border: UiRect::all(Val::Px(1.0)), border_radius: BorderRadius::all(Val::Px(10.0)), ..node },
        BackgroundColor(GLASS),
        BorderColor::all(EDGE),
        Interaction::None,
        FocusPolicy::Block,
        Blocks,
    )
}

pub fn text(s: impl Into<String>, f: TextFont, c: Color) -> impl Bundle {
    (Text::new(s), f, TextColor(c))
}

/// A clickable button with a text label; `tag` identifies it to the system that reacts to presses.
pub fn button<T: Component>(tag: T, label: impl Into<String>, f: TextFont, c: Color, bg: Color, pad: UiRect) -> impl Bundle {
    (
        Button,
        tag,
        Node {
            padding: pad,
            border: UiRect::all(Val::Px(1.0)),
            border_radius: BorderRadius::all(Val::Px(7.0)),
            justify_content: JustifyContent::Center,
            align_items: AlignItems::Center,
            ..default()
        },
        BackgroundColor(bg),
        BorderColor::all(Color::NONE),
        Blocks,
        children![text(label, f, c)],
    )
}

pub fn hex(c: u32) -> Color {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}
