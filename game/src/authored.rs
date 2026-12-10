//! Aircraft drawn from an authored, rigged glTF asset rather than built in code: the F-16C (viper.rs) and the
//! F/A-18F (super_hornet.rs). Each asset comes as a detailed copy, drawn up close, and a light one further out.
//!
//! The assets share conventions: metres, true scale, nose toward -X, up +Y, left wing toward +Z, wheels on y = 0
//! with the gear down. Every moving part hangs from a named joint. A model's `Spec` maps joint names to how
//! they move (`Move`), and each frame we set those joints from the aircraft's `Anim` instead of playing the
//! asset's clips, which key every joint and would fight each other. The exhaust flames are ours, shared with the
//! built Hornet's look.

use std::f32::consts::FRAC_PI_2;

use bevy::camera::visibility::VisibilityRange;
use bevy::prelude::*;
use bevy::world_serialization::WorldInstanceReady;

use crate::craft::{Anim, Pose};
use crate::jet::{exhaust_mats, spawn_flame, JetRoot, PartOf};
use crate::origin::Frame;

/// Beyond this (m from the camera) the light copy is drawn instead of the detailed one.
const SWITCH_M: f32 = 400.0;

/// One authored model.
pub struct Spec {
    pub near: &'static str,
    pub far: &'static str,
    /// Wheels on the ground sit this far below the aircraft's origin (the profile's `gear_h`).
    pub gear_h: f32,
    /// Where each nozzle ends, in the asset's axes: its exhaust sockets.
    pub nozzles: &'static [Vec3],
    /// Nozzle radius, m.
    pub nozzle_r: f32,
    /// How the joint called `name` moves, if it is one we move.
    pub joint: fn(&str) -> Option<Move>,
}

impl Spec {
    /// A point in the asset's axes, in ours (nose toward -Z, right +X, origin `gear_h` above the wheels).
    pub fn ours(&self, p: Vec3) -> Vec3 {
        Vec3::new(-p.z, p.y - self.gear_h, p.x)
    }

    fn to_ours(&self) -> Transform {
        Transform::from_xyz(0.0, -self.gear_h, 0.0).with_rotation(Quat::from_rotation_y(-FRAC_PI_2))
    }
}

/// How a joint moves, from its rest pose in the file.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Move {
    /// A hinged surface: turns about the line along `axis` through `pivot` (the joint's own axes, from its
    /// origin) by the sum of each control times its gain: radians per unit of stick or pedal, and per radian of
    /// trailing-edge flap. About +Z a positive angle lifts a trailing edge and drops a leading edge.
    Hinge { axis: Vec3, pivot: Vec3, elev: f32, ail: f32, rud: f32, flap: f32 },
    /// Turns from rest to `to` and scales from 1 to `scale`, as the gear comes up or the hook goes down: the end
    /// pose of the asset's clip.
    Swing { to: Quat, scale: Vec3, by: Drive },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Drive {
    GearUp,
    HookDown,
}

impl Move {
    pub fn hinge(axis: Vec3, elev: f32, ail: f32, rud: f32, flap: f32) -> Self {
        Move::Hinge { axis: axis.normalize(), pivot: Vec3::ZERO, elev, ail, rud, flap }
    }
    /// The same hinge, its line through `p` instead of the joint's origin: a surface whose joint is not on
    /// its hinge line would otherwise swing away from what it is hinged to.
    pub fn at(self, p: Vec3) -> Self {
        match self {
            Move::Hinge { axis, elev, ail, rud, flap, .. } => Move::Hinge { axis, pivot: p, elev, ail, rud, flap },
            m => m,
        }
    }
    /// A gear leg, wheel or door that ends at `to` with the gear up.
    pub fn gear(to: Quat) -> Self {
        Move::Swing { to, scale: Vec3::ONE, by: Drive::GearUp }
    }
}

/// A joint we move, and its rest pose in the file.
#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Joint {
    pub rest: Quat,
    pub rest_at: Vec3,
    pub mv: Move,
}

impl Joint {
    /// Its transform for these control positions.
    pub fn pose(&self, a: &Anim) -> Transform {
        match self.mv {
            Move::Hinge { axis, pivot, elev, ail, rud, flap } => {
                let angle = a.elev * elev + a.ail * ail + a.rud * rud + a.flap_deg.to_radians() * flap;
                let turn = Quat::from_axis_angle(axis, angle);
                // turning about the pivot rather than the origin moves the origin too
                Transform::from_translation(self.rest_at + self.rest * (pivot - turn * pivot)).with_rotation(self.rest * turn)
            }
            Move::Swing { to, scale, by } => {
                let f = match by {
                    Drive::GearUp => 1.0 - a.gear.clamp(0.0, 1.0),
                    Drive::HookDown => a.hook.clamp(0.0, 1.0),
                };
                Transform::from_translation(self.rest_at).with_rotation(self.rest.slerp(to, f)).with_scale(Vec3::ONE.lerp(scale, f))
            }
        }
    }
}

/// The two copies of one asset, loaded once.
#[derive(Clone, Default)]
pub struct Scenes {
    near: Handle<WorldAsset>,
    far: Handle<WorldAsset>,
}

impl Scenes {
    pub fn load(assets: &AssetServer, spec: &Spec) -> Self {
        Self { near: assets.load(GltfAssetLabel::Scene(0).from_asset(spec.near)), far: assets.load(GltfAssetLabel::Scene(0).from_asset(spec.far)) }
    }
}

pub struct AuthoredPlugin;

impl Plugin for AuthoredPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, pose_joints.in_set(Frame::Place));
    }
}

/// Spawns one aircraft of this model at `pose` and returns its root.
pub fn spawn_authored(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, spec: &'static Spec, scenes: &Scenes, pose: Pose, anim: Anim) -> Entity {
    let glow = exhaust_mats(mats);
    let root = commands
        .spawn((
            JetRoot,
            pose,
            anim,
            glow.clone(),
            Transform::default(),
            Visibility::default(),
        ))
        .id();

    for (scene, range) in [(&scenes.near, VisibilityRange::abrupt(0.0, SWITCH_M)), (&scenes.far, VisibilityRange::abrupt(SWITCH_M, 1.0e9))] {
        commands.spawn((WorldAssetRoot(scene.clone()), spec.to_ours(), Visibility::default(), ChildOf(root))).observe(
            move |ready: On<WorldInstanceReady>, kids: Query<&Children>, names: Query<&Name>, rests: Query<&Transform>, drawn: Query<(), With<Mesh3d>>, mut commands: Commands| {
                for e in kids.iter_descendants(ready.entity) {
                    if let Some(mv) = names.get(e).ok().and_then(|n| (spec.joint)(n.as_str())) {
                        let rest = rests.get(e).copied().unwrap_or_default();
                        commands.entity(e).insert((Joint { rest: rest.rotation, rest_at: rest.translation, mv }, PartOf(root)));
                    }
                    if drawn.contains(e) {
                        commands.entity(e).insert(range.clone());
                    }
                }
            },
        );
    }

    // per nozzle: afterburner glow just inside it, and the flame out of it
    let along = Quat::from_rotation_x(FRAC_PI_2);
    let disc = meshes.add(Cylinder::new(spec.nozzle_r * 0.95, 0.01).mesh().resolution(20).build());
    for &n in spec.nozzles {
        let at = spec.ours(n);
        commands.spawn((Mesh3d(disc.clone()), MeshMaterial3d(glow.burner.clone()), Transform::from_translation(at - Vec3::Z * 0.25).with_rotation(along), ChildOf(root)));
        let fg = commands.spawn((Transform::from_translation(at), Visibility::default(), ChildOf(root))).id();
        spawn_flame(commands, meshes, fg, root, spec.nozzle_r, &glow);
    }
    root
}

/// Moves each aircraft's joints to its controls, gear and hook.
fn pose_joints(crafts: Query<&Anim>, mut joints: Query<(&Joint, &PartOf, &mut Transform)>) {
    for (j, of, mut t) in &mut joints {
        if let Ok(a) = crafts.get(of.0) {
            let p = j.pose(a);
            if *t != p {
                *t = p;
            }
        }
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// The joint `name` of `spec`, at rest rotation `rest`.
    pub(crate) fn joint(spec: &Spec, name: &str, rest: Quat) -> Joint {
        Joint { rest, rest_at: Vec3::ZERO, mv: (spec.joint)(name).unwrap_or_else(|| panic!("{name} is not a joint")) }
    }

    /// Where a point of a joint's part ends up, in the asset's axes, relative to the joint.
    pub(crate) fn moved(j: Joint, a: Anim, p: Vec3) -> Vec3 {
        j.pose(&a).transform_point(p)
    }

    #[test]
    fn our_axes() {
        let s = Spec { near: "", far: "", gear_h: 2.0, nozzles: &[], nozzle_r: 0.4, joint: |_| None };
        // the scene's transform and `ours` agree: nose (-X) forward (-Z), left (+Z) to -X, wheels to -gear_h
        for p in [Vec3::NEG_X, Vec3::Z, Vec3::Y, Vec3::new(8.53, 1.85, 0.69)] {
            assert!((s.to_ours().transform_point(p) - s.ours(p)).length() < 1e-5, "{p}");
        }
        assert_eq!(s.ours(Vec3::NEG_X), Vec3::new(0.0, -2.0, -1.0));
        assert_eq!(s.ours(Vec3::Z).x, -1.0);
    }

    #[test]
    fn swings_run_from_rest_to_the_clips_end() {
        let rest = Quat::from_rotation_x(0.3);
        let to = Quat::from_rotation_z(1.2);
        let at = Vec3::new(1.0, 2.0, 3.0);
        let j = Joint { rest, rest_at: at, mv: Move::Swing { to, scale: Vec3::new(1.0, 1.3, 1.0), by: Drive::GearUp } };
        let p = j.pose(&Anim { gear: 1.0, ..default() });
        assert!(p.rotation.angle_between(rest) < 1e-4 && p.scale == Vec3::ONE && p.translation == at, "gear down is the file's pose");
        let p = j.pose(&Anim { gear: 0.0, ..default() });
        assert!(p.rotation.angle_between(to) < 1e-4 && (p.scale.y - 1.3).abs() < 1e-6 && p.translation == at);
        let hook = Joint { rest: Quat::IDENTITY, rest_at: Vec3::ZERO, mv: Move::Swing { to, scale: Vec3::ONE, by: Drive::HookDown } };
        assert!(hook.pose(&Anim { gear: 0.0, hook: 0.0, ..default() }).rotation.angle_between(Quat::IDENTITY) < 1e-4, "hook up regardless of gear");
        assert!(hook.pose(&Anim { hook: 1.0, ..default() }).rotation.angle_between(to) < 1e-4);
    }

    #[test]
    fn a_hinge_turns_about_its_line_not_the_joints_origin() {
        let rest_at = Vec3::new(5.0, 1.0, 2.0);
        let pivot = Vec3::new(-0.2, 0.0, 0.1);
        let axis = Vec3::new(0.2, 0.9, 0.3).normalize();
        let j = Joint { rest: Quat::IDENTITY, rest_at, mv: Move::hinge(axis, 0.0, 0.0, 1.0, 0.0).at(pivot) };
        let full = j.pose(&Anim { rud: 1.0, ..default() });
        // every point on the hinge line stays put, whatever the deflection
        for t in [-2.0, 0.0, 1.5] {
            let on = pivot + axis * t;
            assert!((full.transform_point(on) - (rest_at + on)).length() < 1e-5, "{t}");
        }
        let off = pivot + Vec3::X;
        assert!((full.transform_point(off) - (rest_at + off)).length() > 0.5, "the rest of the surface swings");
        assert_eq!(j.pose(&Anim::default()).translation, rest_at, "at rest it sits where the file has it");
    }
}
