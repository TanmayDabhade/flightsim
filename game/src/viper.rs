//! The F-16C's model: the authored asset in F16C/ (copied to assets/models/f16c_lod{0,2}.glb), not built in code
//! like the Hornet and the light aircraft. The detailed copy is drawn up close and the light one further out.
//!
//! The asset is rigged: every moving part hangs from a named joint whose rest rotation is the identity, in the
//! file's own axes (glTF: nose toward -X, up +Y, left wing toward +Z). The wing and tail surfaces hinge about Z,
//! the rudder about Y, and the gear's joints turn from rest (down) to the end pose of the file's `Gear_Retract`
//! clip (up). We set those rotations from the aircraft's `Anim` each frame instead of playing the clips, which
//! key every joint and would fight each other. The exhaust flame is ours, shared with the Hornet's look.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::VisibilityRange;
use bevy::gltf::GltfMaterialName;
use bevy::light::NotShadowCaster;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::craft::{Anim, Pose};
use crate::geom::cone_z;
use crate::jet::{exhaust_mats, Glow, JetRoot, Part, PartOf};
use crate::origin::Frame;

const NEAR: &str = "models/f16c_lod0.glb";
const FAR: &str = "models/f16c_lod2.glb";
/// Beyond this (m from the camera) the light copy is drawn instead of the detailed one.
const SWITCH_M: f32 = 400.0;

/// Wheels on the ground sit this far below the aircraft's origin (the profile's `gear_h`); the asset's are at
/// its y = 0.
const GEAR_H: f32 = 1.6;
/// Where the nozzle ends, in our axes (nose toward -Z): the asset's `Socket_Exhaust`.
const NOZZLE: Vec3 = Vec3::new(0.0, 1.8 - GEAR_H, 6.98);

/// Full deflections (radians): stabilators in pitch and as tailerons in roll, flaperons in roll, rudder.
const STAB: f32 = 0.38;
const STAB_ROLL: f32 = 0.09;
const FLAPERON: f32 = 0.37;
const RUDDER: f32 = 0.52;
/// Leading-edge flaps droop this much per degree of trailing-edge flap (gear-down flap on the F-16).
const LEF_PER_TEF: f32 = 0.75;

/// The two copies of the asset, loaded once.
#[derive(Clone, Default)]
pub struct ViperScenes {
    near: Handle<WorldAsset>,
    far: Handle<WorldAsset>,
}

impl ViperScenes {
    pub fn load(assets: &AssetServer) -> Self {
        Self { near: assets.load(GltfAssetLabel::Scene(0).from_asset(NEAR)), far: assets.load(GltfAssetLabel::Scene(0).from_asset(FAR)) }
    }
}

/// A joint of the asset we move, and how. `side` is -1 for the left, 1 for the right.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Joint {
    Stab(f32),
    Flaperon(f32),
    LeadingFlap,
    Rudder,
    /// A gear leg, wheel or door, turned toward this rotation as the gear comes up.
    Gear(Quat),
}

/// The joint called `name` in the asset, if it is one we move.
fn joint(name: &str) -> Option<Joint> {
    let side = |n: &str| if n.ends_with("_L") { -1.0 } else { 1.0 };
    let gear_up = |x: f32, y: f32, z: f32, w: f32| Joint::Gear(Quat::from_xyzw(x, y, z, w).normalize());
    Some(match name {
        "Stabilator_L" | "Stabilator_R" => Joint::Stab(side(name)),
        "Flaperon_L" | "Flaperon_R" => Joint::Flaperon(side(name)),
        "Leading_Flap_L" | "Leading_Flap_R" => Joint::LeadingFlap,
        "Rudder" => Joint::Rudder,
        // the last frame of the asset's Gear_Retract clip
        "Gear_Nose" => gear_up(0.0, 0.0, 0.92427, 0.38173),
        "Door_Nose" | "Door_Main_R" => Joint::Gear(Quat::from_rotation_x(-FRAC_PI_2)),
        "Door_Main_L" => Joint::Gear(Quat::from_rotation_x(FRAC_PI_2)),
        "Gear_Main_L" => gear_up(-0.16966, 0.26936, 0.52123, 0.79182),
        "Gear_Main_R" => gear_up(0.16966, -0.26936, 0.52123, 0.79182),
        "Wheel_Main_L" => gear_up(-0.43994, 0.17810, -0.55903, 0.67987),
        "Wheel_Main_R" => gear_up(0.43994, -0.17810, -0.55903, 0.67987),
        _ => return None,
    })
}

impl Joint {
    /// Its rotation for these control positions. About +Z a positive angle lifts a trailing edge (and drops a
    /// leading edge); about +Y it swings the rudder's trailing edge right.
    fn rotation(self, a: &Anim) -> Quat {
        match self {
            Joint::Stab(side) => Quat::from_rotation_z(a.elev * STAB + side * a.ail * STAB_ROLL),
            Joint::Flaperon(side) => Quat::from_rotation_z(side * a.ail * FLAPERON - a.flap_deg.to_radians()),
            Joint::LeadingFlap => Quat::from_rotation_z((a.flap_deg * LEF_PER_TEF).to_radians()),
            Joint::Rudder => Quat::from_rotation_y(a.rud * RUDDER),
            Joint::Gear(up) => Quat::IDENTITY.slerp(up, 1.0 - a.gear.clamp(0.0, 1.0)),
        }
    }
}

pub struct ViperPlugin;

impl Plugin for ViperPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pose_joints.in_set(Frame::Place));
    }
}

/// Spawns one F-16C at `pose` and returns its root.
pub fn spawn_viper(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, scenes: &ViperScenes, pose: Pose, anim: Anim) -> Entity {
    let (burner, flame_outer, flame_core) = exhaust_mats(mats);
    let root = commands
        .spawn((
            JetRoot,
            pose,
            anim,
            Glow { burner: burner.clone(), flame_outer: flame_outer.clone(), flame_core: flame_core.clone(), shown: None },
            Transform::default(),
            Visibility::default(),
        ))
        .id();

    // the asset's axes to ours: its -X (nose) to our -Z, wheels down to our gear height
    let to_ours = Transform::from_xyz(0.0, -GEAR_H, 0.0).with_rotation(Quat::from_rotation_y(-FRAC_PI_2));
    for (scene, range) in [(&scenes.near, VisibilityRange::abrupt(0.0, SWITCH_M)), (&scenes.far, VisibilityRange::abrupt(SWITCH_M, 1.0e9))] {
        commands.spawn((WorldAssetRoot(scene.clone()), to_ours, Visibility::default(), ChildOf(root))).observe(
            move |ready: On<WorldInstanceReady>,
                  kids: Query<&Children>,
                  names: Query<&Name>,
                  drawn: Query<(), With<Mesh3d>>,
                  looks: Query<(&GltfMaterialName, &MeshMaterial3d<StandardMaterial>)>,
                  mut mats: ResMut<Assets<StandardMaterial>>,
                  mut commands: Commands| {
                for e in kids.iter_descendants(ready.entity) {
                    if let Ok((name, mat)) = looks.get(e)
                        && let Some(mut m) = mats.get_mut(&mat.0)
                    {
                        touch_up(name.0.as_str(), &mut m);
                    }
                    if let Some(j) = names.get(e).ok().and_then(|n| joint(n.as_str())) {
                        commands.entity(e).insert((j, PartOf(root)));
                    }
                    if drawn.contains(e) {
                        commands.entity(e).insert(range.clone());
                    }
                }
            },
        );
    }

    // afterburner glow just inside the nozzle, and the flame out of it
    let along = Quat::from_rotation_x(FRAC_PI_2);
    commands.spawn((
        Mesh3d(meshes.add(Cylinder::new(0.4, 0.01).mesh().resolution(20).build())),
        MeshMaterial3d(burner),
        Transform::from_translation(NOZZLE - Vec3::Z * 0.25).with_rotation(along),
        ChildOf(root),
    ));
    let fg = commands.spawn((Transform::from_translation(NOZZLE), Visibility::default(), ChildOf(root))).id();
    for (r, core, m) in [(0.42, false, flame_outer), (0.27, true, flame_core)] {
        commands.spawn((Mesh3d(meshes.add(cone_z(r, 1.0, 20).into_mesh())), MeshMaterial3d(m), Transform::default(), ChildOf(fg), Part::Flame { core }, PartOf(root), NotShadowCaster));
    }
    root
}

/// Adjusts a few of the asset's materials for our renderer. The canopy's glTF transmission needs Bevy's
/// screen-space transmission pass, which we don't run, so it came out murky: make it plain tinted glass that
/// mirrors the sky. The navigation lights glow instead of being painted red and green. Safe to repeat.
fn touch_up(name: &str, m: &mut StandardMaterial) {
    match name {
        "Canopy tinted glass" => {
            m.specular_transmission = 0.0;
            m.diffuse_transmission = 0.0;
            m.base_color = Color::srgba(0.10, 0.12, 0.10, 0.42);
            m.alpha_mode = AlphaMode::Blend;
            m.perceptual_roughness = 0.04;
            m.metallic = 0.0;
            m.reflectance = 0.7;
        }
        "Port navigation" | "Starboard navigation" => {
            // nits: bright enough to read in daylight at our exposure without blooming into a blob
            m.emissive = m.base_color.to_linear() * 12_000.0;
        }
        _ => {}
    }
}

/// Moves each aircraft's joints to its controls and gear.
fn pose_joints(crafts: Query<&Anim>, mut joints: Query<(&Joint, &PartOf, &mut Transform)>) {
    for (j, of, mut t) in &mut joints {
        if let Ok(a) = crafts.get(of.0) {
            let r = j.rotation(a);
            if t.rotation != r {
                t.rotation = r;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point of a joint's part ends up, in the asset's axes, relative to the joint.
    fn moved(j: Joint, a: Anim, p: Vec3) -> Vec3 {
        j.rotation(&a) * p
    }
    const AFT: Vec3 = Vec3::X;
    const FWD: Vec3 = Vec3::NEG_X;

    #[test]
    fn names_map_to_the_moving_parts() {
        assert_eq!(joint("Stabilator_L"), Some(Joint::Stab(-1.0)));
        assert_eq!(joint("Flaperon_R"), Some(Joint::Flaperon(1.0)));
        assert!(matches!(joint("Gear_Main_L"), Some(Joint::Gear(_))));
        assert_eq!(joint("F16C_Stabilator_L"), None, "the mesh nodes are not joints");
        assert_eq!(joint("Canopy"), None);
    }

    #[test]
    fn pulling_raises_both_stabilator_trailing_edges() {
        let pull = Anim { elev: 1.0, ..default() };
        assert!(moved(Joint::Stab(-1.0), pull, AFT).y > 0.3);
        assert!(moved(Joint::Stab(1.0), pull, AFT).y > 0.3);
    }

    #[test]
    fn rolling_right_drops_the_left_flaperon_and_lifts_the_right() {
        let right = Anim { ail: 1.0, ..default() };
        assert!(moved(Joint::Flaperon(-1.0), right, AFT).y < -0.3);
        assert!(moved(Joint::Flaperon(1.0), right, AFT).y > 0.3);
        assert!(moved(Joint::Stab(-1.0), right, AFT).y < 0.0, "tailerons help");
    }

    #[test]
    fn flaps_droop_both_edges() {
        let flap = Anim { flap_deg: 20.0, ..default() };
        assert!(moved(Joint::Flaperon(-1.0), flap, AFT).y < -0.3);
        assert!(moved(Joint::Flaperon(1.0), flap, AFT).y < -0.3);
        assert!(moved(Joint::LeadingFlap, flap, FWD).y < -0.2);
    }

    #[test]
    fn right_rudder_swings_the_trailing_edge_right() {
        // the asset's right is -Z
        assert!(moved(Joint::Rudder, Anim { rud: 1.0, ..default() }, AFT).z < -0.4);
    }

    #[test]
    fn gear_rests_down_and_reaches_the_clips_up_pose() {
        let Some(Joint::Gear(up)) = joint("Gear_Nose") else { panic!() };
        let g = Joint::Gear(up);
        assert_eq!(g.rotation(&Anim { gear: 1.0, ..default() }), Quat::IDENTITY);
        assert!(g.rotation(&Anim { gear: 0.0, ..default() }).angle_between(up) < 1e-4);
        let half = g.rotation(&Anim { gear: 0.5, ..default() }).angle_between(Quat::IDENTITY);
        assert!((half - up.angle_between(Quat::IDENTITY) / 2.0).abs() < 1e-3);
    }
}
