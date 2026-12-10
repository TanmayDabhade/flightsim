//! Sun and physically based atmosphere (sky + aerial perspective). The sun is fixed in ECEF (a Bay Area
//! afternoon) and re-expressed whenever the render origin moves; the atmosphere's planet is placed so its
//! surface matches sea level under the origin.

use bevy::light::atmosphere::ScatteringMedium;
use bevy::light::light_consts::lux;
use bevy::light::{Atmosphere, CascadeShadowConfigBuilder, DirectionalLightShadowMap};
use bevy::math::DVec3;
use bevy::prelude::*;

use crate::geo;
use crate::origin::{Frame, RenderOrigin};

/// Sun azimuth (from north, clockwise) and elevation at SFO, degrees.
const SUN_AZ: f64 = 225.0;
const SUN_EL: f64 = 38.0;

#[derive(Resource)]
struct Sun(DVec3);

pub struct SkyPlugin;

impl Plugin for SkyPlugin {
    fn build(&self, app: &mut App) {
        let (e, n, u) = geo::enu(37.62, -122.38);
        let (az, el) = (SUN_AZ.to_radians(), SUN_EL.to_radians());
        let dir = e * (az.sin() * el.cos()) + n * (az.cos() * el.cos()) + u * el.sin();
        app.insert_resource(ClearColor(Color::BLACK))
            // sharp enough that the jet's shadow meets its wheels: ~1.5 cm texels in the nearest cascade
            .insert_resource(DirectionalLightShadowMap { size: 4096 })
            .insert_resource(GlobalAmbientLight::NONE)
            .insert_resource(Sun(dir.normalize()))
            .add_systems(Startup, spawn)
            .add_systems(Update, place.in_set(Frame::Place));
    }
}

fn spawn(mut commands: Commands, mut media: ResMut<Assets<ScatteringMedium>>) {
    commands.spawn((
        DirectionalLight { illuminance: lux::RAW_SUNLIGHT, shadow_maps_enabled: true, ..default() },
        CascadeShadowConfigBuilder {
            num_cascades: 3,
            minimum_distance: 0.3,
            // the chase camera sits 22 m back: the whole jet and its shadow fit in the first cascade
            first_cascade_far_bound: 45.0,
            maximum_distance: 800.0, // only the jet casts shadows; terrain is lit by its normals
            overlap_proportion: 0.2,
        }
        .build(),
        Transform::default(),
    ));
    let atmosphere = Atmosphere::earth(media.add(ScatteringMedium::earth(256, 256)));
    let r = atmosphere.inner_radius;
    commands.spawn((atmosphere, GlobalTransform::from_translation(-Vec3::Y * r)));
}

fn place(
    origin: Res<RenderOrigin>,
    sun: Res<Sun>,
    mut lights: Query<&mut Transform, With<DirectionalLight>>,
    mut planets: Query<(&Atmosphere, &mut GlobalTransform)>,
) {
    if !origin.is_changed() {
        return;
    }
    let d = origin.local_dir(sun.0);
    for mut t in &mut lights {
        *t = Transform::default().looking_to(-d, Vec3::Y);
    }
    for (a, mut gt) in &mut planets {
        *gt = GlobalTransform::from_translation(-Vec3::Y * (origin.geo.h as f32 + a.inner_radius));
    }
}
