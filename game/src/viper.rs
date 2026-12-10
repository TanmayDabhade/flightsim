//! The F-16C's model: the authored asset in F16C/ (copied to assets/models/f16c_lod{0,2}.glb), drawn by
//! authored.rs. Here: which of its joints move and how. Every joint's rest rotation is the identity; the wing
//! and tail surfaces hinge about Z, the rudder about Y, and the gear turns from rest (down) to the end pose of
//! the file's `Gear_Retract` clip (up).

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::authored::{Move, Spec};

pub static VIPER: Spec = Spec {
    near: "models/f16c_lod0.glb",
    far: "models/f16c_lod2.glb",
    gear_h: 1.6,
    // the asset's `Socket_Exhaust`
    nozzles: &[Vec3::new(6.98, 1.8, 0.0)],
    nozzle_r: 0.42,
    joint,
};

/// Full deflections (radians): stabilators in pitch and as tailerons in roll, flaperons in roll, rudder.
const STAB: f32 = 0.38;
const STAB_ROLL: f32 = 0.09;
const FLAPERON: f32 = 0.37;
const RUDDER: f32 = 0.52;
/// Leading-edge flaps droop this much per degree of trailing-edge flap (gear-down flap on the F-16).
const LEF_PER_TEF: f32 = 0.75;

/// How the joint called `name` moves, if it is one we move. `side` is -1 for the left, 1 for the right.
fn joint(name: &str) -> Option<Move> {
    let side = if name.ends_with("_L") { -1.0 } else { 1.0 };
    let gear_up = |x: f32, y: f32, z: f32, w: f32| Move::gear(Quat::from_xyzw(x, y, z, w).normalize());
    Some(match name {
        "Stabilator_L" | "Stabilator_R" => Move::hinge(Vec3::Z, STAB, side * STAB_ROLL, 0.0, 0.0),
        "Flaperon_L" | "Flaperon_R" => Move::hinge(Vec3::Z, 0.0, side * FLAPERON, 0.0, -1.0),
        "Leading_Flap_L" | "Leading_Flap_R" => Move::hinge(Vec3::Z, 0.0, 0.0, 0.0, LEF_PER_TEF),
        "Rudder" => Move::hinge(Vec3::Y, 0.0, 0.0, RUDDER, 0.0),
        // the last frame of the asset's Gear_Retract clip
        "Gear_Nose" => gear_up(0.0, 0.0, 0.92427, 0.38173),
        "Door_Nose" | "Door_Main_R" => Move::gear(Quat::from_rotation_x(-FRAC_PI_2)),
        "Door_Main_L" => Move::gear(Quat::from_rotation_x(FRAC_PI_2)),
        "Gear_Main_L" => gear_up(-0.16966, 0.26936, 0.52123, 0.79182),
        "Gear_Main_R" => gear_up(0.16966, -0.26936, 0.52123, 0.79182),
        "Wheel_Main_L" => gear_up(-0.43994, 0.17810, -0.55903, 0.67987),
        "Wheel_Main_R" => gear_up(0.43994, -0.17810, -0.55903, 0.67987),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authored::tests::{joint as j, moved};
    use crate::craft::Anim;

    const AFT: Vec3 = Vec3::X;
    const FWD: Vec3 = Vec3::NEG_X;
    fn at_rest(name: &str) -> crate::authored::Joint {
        j(&VIPER, name, Quat::IDENTITY)
    }

    #[test]
    fn names_map_to_the_moving_parts() {
        assert!(joint("Stabilator_L").is_some() && joint("Flaperon_R").is_some() && joint("Gear_Main_L").is_some());
        assert_eq!(joint("F16C_Stabilator_L"), None, "the mesh nodes are not joints");
        assert_eq!(joint("Canopy"), None);
    }

    #[test]
    fn pulling_raises_both_stabilator_trailing_edges() {
        let pull = Anim { elev: 1.0, ..default() };
        assert!(moved(at_rest("Stabilator_L"), pull, AFT).y > 0.3);
        assert!(moved(at_rest("Stabilator_R"), pull, AFT).y > 0.3);
    }

    #[test]
    fn rolling_right_drops_the_left_flaperon_and_lifts_the_right() {
        let right = Anim { ail: 1.0, ..default() };
        assert!(moved(at_rest("Flaperon_L"), right, AFT).y < -0.3);
        assert!(moved(at_rest("Flaperon_R"), right, AFT).y > 0.3);
        assert!(moved(at_rest("Stabilator_L"), right, AFT).y < 0.0, "tailerons help");
    }

    #[test]
    fn flaps_droop_both_edges() {
        let flap = Anim { flap_deg: 20.0, ..default() };
        assert!(moved(at_rest("Flaperon_L"), flap, AFT).y < -0.3);
        assert!(moved(at_rest("Flaperon_R"), flap, AFT).y < -0.3);
        assert!(moved(at_rest("Leading_Flap_L"), flap, FWD).y < -0.2);
    }

    #[test]
    fn right_rudder_swings_the_trailing_edge_right() {
        // the asset's right is -Z
        assert!(moved(at_rest("Rudder"), Anim { rud: 1.0, ..default() }, AFT).z < -0.4);
    }

    #[test]
    fn gear_rests_down_and_reaches_the_clips_up_pose() {
        let g = at_rest("Gear_Nose");
        let Move::Swing { to, .. } = g.mv else { panic!() };
        assert!(g.pose(&Anim { gear: 1.0, ..default() }).rotation.angle_between(Quat::IDENTITY) < 1e-4);
        assert!(g.pose(&Anim { gear: 0.0, ..default() }).rotation.angle_between(to) < 1e-4);
        let half = g.pose(&Anim { gear: 0.5, ..default() }).rotation.angle_between(Quat::IDENTITY);
        assert!((half - to.angle_between(Quat::IDENTITY) / 2.0).abs() < 1e-3);
    }

    #[test]
    fn the_nozzle_is_where_it_was() {
        assert!((VIPER.ours(VIPER.nozzles[0]) - Vec3::new(0.0, 0.2, 6.98)).length() < 1e-5);
    }
}
