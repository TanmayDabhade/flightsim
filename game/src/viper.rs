//! The F-16C's model: the authored asset in F16C/ (copied to assets/models/f16c_lod{0,2}.glb), not built in code
//! like the Hornet and the light aircraft. The detailed copy is drawn up close and the light one further out.
//!
//! The asset is rigged: every moving part hangs from a named joint whose rest rotation is the identity, in the
//! file's own axes (glTF: nose toward -X, up +Y, left wing toward +Z). The joints of the wing and tail surfaces sit
//! near the middle of their parts, not on the hinges, and the leading edge and the rudder's hinge are swept, so we
//! turn those parts about hinge lines measured from the mesh (`hinge_line`). The gear's joints turn from rest (down) to the end pose of the file's `Gear_Retract`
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

/// Where the asset's `Root` joint is; the joints we move hang from it, so theirs are relative to this.
const ROOT: Vec3 = Vec3::new(0.0, 1.7, 0.0);

/// Two points on the hinge of the control surface called `name`, in the asset's axes, measured from its mesh. The
/// line runs toward +Z (or up, for the rudder), so a positive angle means the same on both sides.
fn hinge_line(name: &str) -> Option<(Vec3, Vec3)> {
    // the left side's, from the root out; the stabilator turns on a shaft at a quarter of its mean chord
    let (a, b) = match name.trim_end_matches("_L").trim_end_matches("_R") {
        "Leading_Flap" => (Vec3::new(0.403, 1.820, 1.32), Vec3::new(2.781, 1.771, 4.82)),
        "Flaperon" => (Vec3::new(3.04, 1.815, 1.68), Vec3::new(3.04, 1.777, 4.43)),
        "Stabilator" => (Vec3::new(5.58, 1.76, 0.83), Vec3::new(5.58, 1.73, 3.0)),
        "Rudder" => (Vec3::new(5.79, 2.47, 0.0), Vec3::new(6.91, 4.79, 0.0)),
        _ => return None,
    };
    let mirror = Vec3::new(1.0, 1.0, -1.0);
    Some(if name.ends_with("_R") { (b * mirror, a * mirror) } else { (a, b) })
}

/// A control surface's hinge, relative to its joint.
#[derive(Component, Clone, Copy, Debug)]
struct Hinged {
    /// The joint's resting translation.
    rest: Vec3,
    /// A point on the hinge, from the joint.
    at: Vec3,
    axis: Vec3,
}

impl Hinged {
    fn new(name: &str, rest: Vec3) -> Option<Self> {
        let (a, b) = hinge_line(name)?;
        Some(Self { rest, at: a - (ROOT + rest), axis: (b - a).normalize() })
    }

    /// The joint's translation and rotation with its part turned by `angle` about the hinge.
    fn turned(&self, angle: f32) -> (Vec3, Quat) {
        let q = Quat::from_axis_angle(self.axis, angle);
        (self.rest + self.at - q * self.at, q)
    }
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
    /// How far a control surface is turned about its hinge (radians) for these control positions. A positive angle
    /// lifts a trailing edge, drops a leading edge and swings the rudder's trailing edge right.
    fn angle(self, a: &Anim) -> f32 {
        match self {
            Joint::Stab(side) => a.elev * STAB + side * a.ail * STAB_ROLL,
            Joint::Flaperon(side) => side * a.ail * FLAPERON - a.flap_deg.to_radians(),
            Joint::LeadingFlap => (a.flap_deg * LEF_PER_TEF).to_radians(),
            Joint::Rudder => a.rud * RUDDER,
            Joint::Gear(_) => 0.0,
        }
    }
}

/// A gear joint's rotation with the gear at `gear` (0 up .. 1 down): from rest toward its `up` pose.
fn gear_turn(up: Quat, gear: f32) -> Quat {
    Quat::IDENTITY.slerp(up, 1.0 - gear.clamp(0.0, 1.0))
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
                  names: Query<(&Name, &Transform)>,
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
                    if let Ok((name, at_rest)) = names.get(e)
                        && let Some(j) = joint(name.as_str())
                    {
                        commands.entity(e).insert((j, PartOf(root)));
                        if let Some(h) = Hinged::new(name.as_str(), at_rest.translation) {
                            commands.entity(e).insert(h);
                        }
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
fn pose_joints(crafts: Query<&Anim>, mut joints: Query<(&Joint, Option<&Hinged>, &PartOf, &mut Transform)>) {
    for (j, hinge, of, mut t) in &mut joints {
        let Ok(a) = crafts.get(of.0) else { continue };
        let (at, r) = match (*j, hinge) {
            (Joint::Gear(up), _) => (t.translation, gear_turn(up, a.gear)),
            (j, Some(h)) => h.turned(j.angle(a)),
            _ => continue,
        };
        if t.rotation != r || t.translation != at {
            t.rotation = r;
            t.translation = at;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The joints' resting translations in the asset.
    fn rest(name: &str) -> Vec3 {
        let left = match name.trim_end_matches("_L").trim_end_matches("_R") {
            "Leading_Flap" => Vec3::new(1.05, 0.13, 2.8),
            "Flaperon" => Vec3::new(3.04, 0.12, 2.8),
            "Stabilator" => Vec3::new(5.35, 0.06, 0.82),
            "Rudder" => Vec3::new(6.55, 1.8, 0.0),
            _ => panic!("{name}"),
        };
        if name.ends_with("_R") { left * Vec3::new(1.0, 1.0, -1.0) } else { left }
    }

    /// How far a point of a part (in the asset's axes, at rest) moves with the controls at `a`.
    fn moved(name: &str, a: Anim, p: Vec3) -> Vec3 {
        let (t, q) = Hinged::new(name, rest(name)).unwrap().turned(joint(name).unwrap().angle(&a));
        ROOT + t + q * (p - ROOT - rest(name)) - p
    }

    /// The middle of a part's hinge.
    fn middle(name: &str) -> Vec3 {
        let (a, b) = hinge_line(name).unwrap();
        (a + b) / 2.0
    }

    const SURFACES: [&str; 7] = ["Stabilator_L", "Stabilator_R", "Flaperon_L", "Flaperon_R", "Leading_Flap_L", "Leading_Flap_R", "Rudder"];

    #[test]
    fn names_map_to_the_moving_parts() {
        assert_eq!(joint("Stabilator_L"), Some(Joint::Stab(-1.0)));
        assert_eq!(joint("Flaperon_R"), Some(Joint::Flaperon(1.0)));
        assert!(matches!(joint("Gear_Main_L"), Some(Joint::Gear(_))));
        assert_eq!(joint("F16C_Stabilator_L"), None, "the mesh nodes are not joints");
        assert_eq!(joint("Canopy"), None);
        assert!(Hinged::new("Gear_Nose", Vec3::ZERO).is_none());
    }

    #[test]
    fn every_surface_stays_attached_along_its_hinge() {
        let a = Anim { elev: 1.0, ail: 0.7, rud: 1.0, flap_deg: 20.0, ..default() };
        for name in SURFACES {
            let (p, q) = hinge_line(name).unwrap();
            assert!(joint(name).unwrap().angle(&a).abs() > 0.05, "{name} turns");
            assert!(moved(name, a, p).length() < 1e-4 && moved(name, a, q).length() < 1e-4, "{name}");
            assert!(moved(name, Anim::default(), Vec3::ONE).length() < 1e-5, "{name} rests where the asset has it");
        }
    }

    #[test]
    fn pulling_raises_both_stabilator_trailing_edges() {
        let pull = Anim { elev: 1.0, ..default() };
        for name in ["Stabilator_L", "Stabilator_R"] {
            assert!(moved(name, pull, middle(name) + Vec3::X).y > 0.3);
        }
    }

    #[test]
    fn rolling_right_drops_the_left_flaperon_and_lifts_the_right() {
        let right = Anim { ail: 1.0, ..default() };
        assert!(moved("Flaperon_L", right, middle("Flaperon_L") + Vec3::X).y < -0.3);
        assert!(moved("Flaperon_R", right, middle("Flaperon_R") + Vec3::X).y > 0.3);
        assert!(moved("Stabilator_L", right, middle("Stabilator_L") + Vec3::X).y < 0.0, "tailerons help");
    }

    #[test]
    fn flaps_droop_both_edges() {
        let flap = Anim { flap_deg: 20.0, ..default() };
        for side in ["_L", "_R"] {
            let (te, le) = (format!("Flaperon{side}"), format!("Leading_Flap{side}"));
            assert!(moved(&te, flap, middle(&te) + Vec3::X).y < -0.3);
            assert!(moved(&le, flap, middle(&le) - Vec3::X).y < -0.15);
        }
    }

    #[test]
    fn right_rudder_swings_the_trailing_edge_right() {
        // the asset's right is -Z
        assert!(moved("Rudder", Anim { rud: 1.0, ..default() }, middle("Rudder") + Vec3::X).z < -0.4);
    }

    #[test]
    fn gear_rests_down_and_reaches_the_clips_up_pose() {
        let Some(Joint::Gear(up)) = joint("Gear_Nose") else { panic!() };
        assert_eq!(gear_turn(up, 1.0), Quat::IDENTITY);
        assert!(gear_turn(up, 0.0).angle_between(up) < 1e-4);
        let half = gear_turn(up, 0.5).angle_between(Quat::IDENTITY);
        assert!((half - up.angle_between(Quat::IDENTITY) / 2.0).abs() < 1e-3);
    }
}
