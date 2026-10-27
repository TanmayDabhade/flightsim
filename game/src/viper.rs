//! The F-16C, drawn from the glTF in assets/models/f16c.glb (the F16C asset pack's LOD0, with its own PBR textures).
//! The file is rigged with one joint per moving part; this module turns the stabilators, flaperons and rudder
//! from the stick and pedals, swings the gear and doors through their retraction, and adds the jet's exhaust
//! glow and afterburner flame (animated by jet.rs like the Hornet's).
//!
//! The asset is modelled -X forward, +Y up, +Z left (glTF), ground at y = 0 with the gear down. The game's body
//! axes are x right, y up, nose toward -z, with the origin `GEAR_H` above the ground.

use std::f32::consts::FRAC_PI_2;

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::craft::{Anim, Pose};
use crate::geom::cone_z;
use crate::jet::{Glow, JetRoot, Model, Part, PartOf};
use crate::origin::Frame;

const PATH: &str = "models/f16c.glb";

/// Height of the body origin above the wheels' contact (aircraft.rs `F16.gear_h`).
const GEAR_H: f32 = 1.6;
/// Where along the model (its x, metres aft of its midpoint) the body origin sits: about the centre of gravity,
/// half a metre ahead of the main wheels, so rotating for take-off lifts the nose rather than sinking the mains.
const ORIGIN_X: f32 = 1.2;
/// The nozzle exit, in the model's axes.
const NOZZLE: Vec3 = Vec3::new(6.98, 1.8, 0.0);

/// Model axes to body axes.
fn to_body() -> Transform {
    Transform::from_translation(Vec3::new(0.0, -GEAR_H, -ORIGIN_X)).with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
}

/// The model's scene, and the exhaust meshes every copy shares.
#[derive(Resource)]
pub struct ViperKit {
    scene: Handle<WorldAsset>,
    flame_outer: Handle<Mesh>,
    flame_core: Handle<Mesh>,
    burner: Handle<Mesh>,
}

impl ViperKit {
    pub fn new(assets: &AssetServer, meshes: &mut Assets<Mesh>) -> Self {
        Self {
            scene: assets.load(GltfAssetLabel::Scene(0).from_asset(PATH)),
            flame_outer: meshes.add(cone_z(0.44, 1.0, 20).into_mesh()),
            flame_core: meshes.add(cone_z(0.28, 1.0, 20).into_mesh()),
            burner: meshes.add(Cylinder::new(0.46, 0.01).mesh().resolution(20).build()),
        }
    }
}

/// Marks an F-16's root, so its joints can find it.
#[derive(Component)]
struct ViperRoot;

/// A rig joint the sim drives. Sides are +1 right, -1 left. Angles are about the joint's own axes, which are the
/// model's (the rig's joints rest unrotated).
#[derive(Component, Clone, Copy, Debug, PartialEq)]
enum Joint {
    Stab(f32),
    Flaperon(f32),
    Rudder,
    /// A gear leg, wheel or door: at rest with the gear down, this rotation with it up (the file's `Gear_Retract`
    /// clip turns each about one fixed axis, so a slerp retraces it).
    Gear(Quat),
}

impl Joint {
    fn named(name: &str) -> Option<Self> {
        let up = |x: f32, y: f32, z: f32, w: f32| Some(Joint::Gear(Quat::from_xyzw(x, y, z, w).normalize()));
        match name {
            "Stabilator_L" => Some(Joint::Stab(-1.0)),
            "Stabilator_R" => Some(Joint::Stab(1.0)),
            "Flaperon_L" => Some(Joint::Flaperon(-1.0)),
            "Flaperon_R" => Some(Joint::Flaperon(1.0)),
            "Rudder" => Some(Joint::Rudder),
            "Gear_Nose" => up(0.0, 0.0, 0.924274, 0.381729),
            "Door_Nose" => up(-0.707107, 0.0, 0.0, 0.707107),
            "Gear_Main_L" => up(-0.169661, 0.269359, 0.521227, 0.791823),
            "Wheel_Main_L" => up(-0.439935, 0.178098, -0.559028, 0.679872),
            "Door_Main_L" => up(0.707107, 0.0, 0.0, 0.707107),
            "Gear_Main_R" => up(0.169661, -0.269359, 0.521227, 0.791823),
            "Wheel_Main_R" => up(0.439935, -0.178097, -0.559028, 0.679872),
            "Door_Main_R" => up(-0.707107, 0.0, 0.0, 0.707107),
            _ => None,
        }
    }

    /// The joint's rotation for these control and gear positions. About the model's +z (left), a positive angle
    /// raises a trailing edge; about +y it swings the rudder's trailing edge right.
    fn rotation(self, a: &Anim) -> Quat {
        match self {
            // all-moving tails: together for pitch, differentially to help the roll
            Joint::Stab(side) => Quat::from_rotation_z((a.elev * 0.3 + side * a.ail * 0.08).clamp(-0.37, 0.37)),
            // ailerons and flaps in one surface
            Joint::Flaperon(side) => Quat::from_rotation_z((side * a.ail * 0.38 - a.flap_deg.to_radians()).clamp(-0.4, 0.4)),
            Joint::Rudder => Quat::from_rotation_y(a.rud * 0.3),
            Joint::Gear(up) => Quat::IDENTITY.slerp(up, 1.0 - a.gear.clamp(0.0, 1.0)),
        }
    }
}

/// The F-16 a joint belongs to.
#[derive(Component)]
struct JointOf(Entity);

pub struct ViperPlugin;

impl Plugin for ViperPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, (bind_joints, pose_joints).chain().in_set(Frame::Place));
    }
}

/// Spawns one F-16 at `pose` and returns its root. The model itself appears once the file has loaded.
pub fn spawn_viper(commands: &mut Commands, mats: &mut Assets<StandardMaterial>, kit: &ViperKit, pose: Pose, anim: Anim) -> Entity {
    let glow = Glow::new(mats);
    let (burner, flame_outer, flame_core) = (glow.burner.clone(), glow.flame_outer.clone(), glow.flame_core.clone());
    let root = commands.spawn((JetRoot, ViperRoot, Model::Viper, pose, anim, glow, Transform::default(), Visibility::default())).id();
    commands.spawn((WorldAssetRoot(kit.scene.clone()), to_body(), ChildOf(root)));

    // a glowing disc just inside the nozzle, and the flame cones trailing from its exit
    let exit = to_body().transform_point(NOZZLE);
    let along = Quat::from_rotation_x(FRAC_PI_2);
    commands.spawn((
        Mesh3d(kit.burner.clone()),
        MeshMaterial3d(burner),
        Transform::from_translation(exit - Vec3::Z * 0.25).with_rotation(along),
        ChildOf(root),
    ));
    let flames = commands.spawn((Transform::from_translation(exit), Visibility::default(), ChildOf(root))).id();
    for (mesh, core, mat) in [(&kit.flame_outer, false, flame_outer), (&kit.flame_core, true, flame_core)] {
        commands.spawn((Mesh3d(mesh.clone()), MeshMaterial3d(mat), Transform::default(), Part::Flame { core }, PartOf(root), NotShadowCaster, ChildOf(flames)));
    }
    root
}

/// Tags the rig joints of each newly spawned F-16 model with what drives them and whose they are.
fn bind_joints(mut commands: Commands, named: Query<(Entity, &Name), Added<Name>>, parents: Query<&ChildOf>, roots: Query<(), With<ViperRoot>>) {
    for (e, name) in &named {
        let Some(joint) = Joint::named(name.as_str()) else { continue };
        let mut up = e;
        while let Ok(p) = parents.get(up) {
            up = p.parent();
            if roots.contains(up) {
                commands.entity(e).insert((joint, JointOf(up)));
                break;
            }
        }
    }
}

fn pose_joints(crafts: Query<&Anim, With<ViperRoot>>, mut joints: Query<(&Joint, &JointOf, &mut Transform)>) {
    for (joint, of, mut t) in &mut joints {
        let Ok(a) = crafts.get(of.0) else { continue };
        let r = joint.rotation(a);
        if t.rotation != r {
            t.rotation = r;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Where a point a metre aft of a joint goes when the joint turns.
    fn trailing_edge(j: Joint, a: &Anim) -> Vec3 {
        j.rotation(a) * Vec3::X
    }

    #[test]
    fn model_sits_nose_forward_on_its_wheels() {
        let t = to_body();
        let nose = t.transform_point(Vec3::new(-7.53, 1.6, 0.0));
        let left_tip = t.transform_point(Vec3::new(1.0, 1.8, 5.0));
        let ground = t.transform_point(Vec3::new(1.72, 0.0, 0.7));
        assert!(nose.z < -8.0 && nose.x.abs() < 1e-4, "{nose}");
        assert!(left_tip.x < -4.9, "{left_tip}");
        assert!((ground.y + GEAR_H).abs() < 1e-4 && ground.z > 0.0 && ground.z < 1.0, "main wheels just behind the origin: {ground}");
        let exit = t.transform_point(NOZZLE);
        assert!(exit.z > 5.0 && exit.y.abs() < 0.5, "{exit}");
    }

    #[test]
    fn surfaces_move_the_right_way() {
        let pull = Anim { elev: 1.0, ..default() };
        assert!(trailing_edge(Joint::Stab(1.0), &pull).y > 0.2 && trailing_edge(Joint::Stab(-1.0), &pull).y > 0.2, "pulling raises the tails");
        let right = Anim { ail: 1.0, ..default() };
        assert!(trailing_edge(Joint::Flaperon(1.0), &right).y > 0.2, "rolling right raises the right flaperon");
        assert!(trailing_edge(Joint::Flaperon(-1.0), &right).y < -0.2, "and lowers the left");
        let flaps = Anim { flap_deg: 20.0, ..default() };
        assert!(trailing_edge(Joint::Flaperon(1.0), &flaps).y < -0.2 && trailing_edge(Joint::Flaperon(-1.0), &flaps).y < -0.2);
        // model -z is right
        assert!(trailing_edge(Joint::Rudder, &Anim { rud: 1.0, ..default() }).z < -0.2, "right pedal swings the rudder right");
    }

    #[test]
    fn gear_rests_down_and_folds_up() {
        let Some(Joint::Gear(up)) = Joint::named("Gear_Nose") else { panic!() };
        let j = Joint::Gear(up);
        assert!(j.rotation(&Anim { gear: 1.0, ..default() }).angle_between(Quat::IDENTITY) < 2e-3);
        assert!(j.rotation(&Anim { gear: 0.0, ..default() }).angle_between(up) < 2e-3);
        assert!((j.rotation(&Anim { gear: 0.5, ..default() }).angle_between(Quat::IDENTITY) - up.angle_between(Quat::IDENTITY) / 2.0).abs() < 5e-3);
        for n in ["Door_Nose", "Gear_Main_L", "Wheel_Main_L", "Door_Main_L", "Gear_Main_R", "Wheel_Main_R", "Door_Main_R"] {
            assert!(matches!(Joint::named(n), Some(Joint::Gear(_))), "{n}");
        }
        assert_eq!(Joint::named("F16C_Gear_Nose"), None, "the meshes aren't joints");
    }
}
