//! The F/A-18F Super Hornet's model: the authored asset in FA18F_Super_Hornet_Game_Asset/ (copied to
//! assets/models/fa18f_lod{0,2}.glb), drawn by authored.rs at true size: 18.3 m long and 13.6 m across the
//! wingtips, against the F-16C's 15.1 m and 10.0 m. Here: which of its joints move and how.
//!
//! The stabilators, flaps and ailerons hinge about Z. The leading-edge flaps hinge along their trailing edges,
//! swept back 23° with the wing's leading edge, and the rudders along their leading edges, which lean 11° aft and
//! 20° outboard with the fins. Their joints are not on those lines, so each hinge names a point on its line.
//! The gear legs, wheels, doors and the struts bracing them turn (the struts also stretch) from rest (down) to the
//! end pose of the file's `Gear_Retract` clip; the hook from rest to the end of `Tailhook_Down`. The wing fold,
//! canopy, probe and launch bar stay at rest.

use std::f32::consts::FRAC_PI_2;

use bevy::prelude::*;

use crate::authored::{Drive, Move, Spec};

pub static SUPER_HORNET: Spec = Spec {
    near: "models/fa18f_lod0.glb",
    far: "models/fa18f_lod2.glb",
    // the rig's root sits 2 m above the wheels
    gear_h: 2.0,
    // the asset's `Socket_Exhaust_L` and `Socket_Exhaust_R`
    nozzles: &[Vec3::new(8.53, 1.85, 0.69), Vec3::new(8.53, 1.85, -0.69)],
    nozzle_r: 0.42,
    joint,
};

/// Full deflections (radians): stabilators in pitch and differentially in roll, ailerons, trailing-edge flaps
/// in roll, rudders.
const STAB: f32 = 0.42;
const STAB_ROLL: f32 = 0.1;
const AILERON: f32 = 0.44;
const FLAP_ROLL: f32 = 0.15;
const RUDDER: f32 = 0.52;
/// Leading-edge flaps droop this much per degree of trailing-edge flap.
const LEF_PER_TEF: f32 = 0.75;
/// Hinge lines, measured off the mesh, for the left side (the asset's left is +Z); the right mirrors them. Each is
/// a direction and a point on the line relative to the part's joint.
/// The rudder's leading edge, root (6.42, 2.40, 1.107) to tip (6.93, 4.86, 2.005).
const RUDDER_AXIS: Vec3 = Vec3::new(0.1912, 0.9220, 0.3366);
const RUDDER_PIVOT: Vec3 = Vec3::new(-0.0634, 0.0, -0.0445);
/// The leading-edge flaps' trailing edges, along the wing's 23° sweep.
const SLAT_AXIS: Vec3 = Vec3::new(0.3963, -0.0075, 0.9181);
const SLAT_INNER_PIVOT: Vec3 = Vec3::new(0.2009, 0.0084, 0.0);
const SLAT_OUTER_PIVOT: Vec3 = Vec3::new(-0.2241, 0.0069, 0.0);

/// A left-side vector on the right: mirrored across the centreline (z flips).
const fn mirror(v: Vec3) -> Vec3 {
    Vec3::new(v.x, v.y, -v.z)
}

/// How the joint called `name` moves, if it is one we move. `side` is -1 for the left, 1 for the right.
fn joint(name: &str) -> Option<Move> {
    let side = if name.ends_with("_L") { -1.0 } else { 1.0 };
    let q = |x: f32, y: f32, z: f32, w: f32| Quat::from_xyzw(x, y, z, w).normalize();
    let gear_up = |x, y, z, w| Move::gear(q(x, y, z, w));
    let strut = |x, y, z, w, stretch: f32| Move::Swing { to: q(x, y, z, w), scale: Vec3::new(1.0, stretch, 1.0), by: Drive::GearUp };
    Some(match name {
        "Stabilator_L" | "Stabilator_R" => Move::hinge(Vec3::Z, STAB, side * STAB_ROLL, 0.0, 0.0),
        "Aileron_L" | "Aileron_R" => Move::hinge(Vec3::Z, 0.0, side * AILERON, 0.0, 0.0),
        "Flap_L" | "Flap_R" => Move::hinge(Vec3::Z, 0.0, side * FLAP_ROLL, 0.0, -1.0),
        // the slat axes point outboard on the left; on the right, mirrored and reversed so a positive angle still
        // droops the leading edge
        "Slat_Inner_L" => Move::hinge(SLAT_AXIS, 0.0, 0.0, 0.0, LEF_PER_TEF).at(SLAT_INNER_PIVOT),
        "Slat_Inner_R" => Move::hinge(-mirror(SLAT_AXIS), 0.0, 0.0, 0.0, LEF_PER_TEF).at(mirror(SLAT_INNER_PIVOT)),
        "Slat_Outer_L" => Move::hinge(SLAT_AXIS, 0.0, 0.0, 0.0, LEF_PER_TEF).at(SLAT_OUTER_PIVOT),
        "Slat_Outer_R" => Move::hinge(-mirror(SLAT_AXIS), 0.0, 0.0, 0.0, LEF_PER_TEF).at(mirror(SLAT_OUTER_PIVOT)),
        // the rudder axes point up, so both swing the same way for the same pedal
        "Rudder_L" => Move::hinge(RUDDER_AXIS, 0.0, 0.0, RUDDER, 0.0).at(RUDDER_PIVOT),
        "Rudder_R" => Move::hinge(mirror(RUDDER_AXIS), 0.0, 0.0, RUDDER, 0.0).at(mirror(RUDDER_PIVOT)),
        // the last frame of the asset's Gear_Retract clip
        "Gear_Nose" => gear_up(0.0, 0.0, -0.73460, 0.67850),
        "Gear_Main_L" => gear_up(-0.13865, 0.35453, 0.53517, 0.75411),
        "Gear_Main_R" => gear_up(0.13865, -0.35453, 0.53517, 0.75411),
        "Wheel_Main_L" => gear_up(-0.43519, 0.12774, -0.62911, 0.63127),
        "Wheel_Main_R" => gear_up(0.43519, -0.12774, -0.62911, 0.63127),
        "Door_Main_L" | "Door_Nose_L" => Move::gear(Quat::from_rotation_x(FRAC_PI_2)),
        "Door_Main_R" | "Door_Nose_R" => Move::gear(Quat::from_rotation_x(-FRAC_PI_2)),
        "Brace_Nose_L" | "Brace_Nose_R" => strut(-0.61241, 0.69942, 0.24274, 0.27722, 1.2828),
        "Brace_Main_L" => strut(-0.54807, -0.66180, -0.32037, 0.39875, 1.1642),
        "Brace_Main_R" => strut(-0.50945, -0.62613, -0.37878, 0.45271, 1.1642),
        // the last frame of Tailhook_Down
        "Tailhook" => Move::Swing { to: q(0.0, 0.0, -0.23345, 0.97237), scale: Vec3::ONE, by: Drive::HookDown },
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::authored::tests::{joint as j, moved};
    use crate::authored::Joint;
    use crate::craft::Anim;

    const AFT: Vec3 = Vec3::X;
    const FWD: Vec3 = Vec3::NEG_X;
    fn at_rest(name: &str) -> Joint {
        j(&SUPER_HORNET, name, Quat::IDENTITY)
    }

    #[test]
    fn names_map_to_the_moving_parts() {
        for n in ["Stabilator_L", "Aileron_R", "Flap_L", "Slat_Outer_R", "Rudder_L", "Rudder_R", "Gear_Nose", "Brace_Main_R", "Door_Nose_L", "Tailhook"] {
            assert!(joint(n).is_some(), "{n}");
        }
        for n in ["FA18F_Aileron_L", "Canopy", "Wing_Fold_L", "Refuel_Probe", "Launch_Bar", "Wheel_Nose_L", "Store_Tip_L", "Root"] {
            assert_eq!(joint(n), None, "{n}");
        }
    }

    #[test]
    fn pulling_raises_both_stabilator_trailing_edges() {
        let pull = Anim { elev: 1.0, ..default() };
        assert!(moved(at_rest("Stabilator_L"), pull, AFT).y > 0.3);
        assert!(moved(at_rest("Stabilator_R"), pull, AFT).y > 0.3);
    }

    #[test]
    fn rolling_right_drops_the_left_wing_surfaces_and_lifts_the_right() {
        let right = Anim { ail: 1.0, ..default() };
        assert!(moved(at_rest("Aileron_L"), right, AFT).y < -0.3);
        assert!(moved(at_rest("Aileron_R"), right, AFT).y > 0.3);
        assert!(moved(at_rest("Flap_L"), right, AFT).y < 0.0 && moved(at_rest("Flap_R"), right, AFT).y > 0.0);
        assert!(moved(at_rest("Stabilator_L"), right, AFT).y < 0.0, "the tail helps");
    }

    #[test]
    fn flaps_droop_both_edges() {
        let flap = Anim { flap_deg: 30.0, ..default() };
        assert!(moved(at_rest("Flap_L"), flap, AFT).y < -0.3 && moved(at_rest("Flap_R"), flap, AFT).y < -0.3);
        assert!(moved(at_rest("Slat_Inner_L"), flap, FWD).y < -0.2 && moved(at_rest("Slat_Outer_R"), flap, FWD).y < -0.2);
    }

    #[test]
    fn right_rudder_swings_both_trailing_edges_right() {
        let right = Anim { rud: 1.0, ..default() };
        for n in ["Rudder_L", "Rudder_R"] {
            assert!(moved(at_rest(n), right, AFT).z < moved(at_rest(n), Anim::default(), AFT).z - 0.4, "{n}: the asset's right is -Z");
        }
    }

    /// The joints' places in the rig (the parents' offsets added up; their rotations are all the identity).
    const RUDDER_L_AT: Vec3 = Vec3::new(6.67, 3.3, 1.48);
    const SLAT_INNER_L_AT: Vec3 = Vec3::new(1.15, 2.17, 3.0);
    const SLAT_OUTER_L_AT: Vec3 = Vec3::new(2.65, 2.15, 5.70);

    /// Points of the mesh on `name`'s hinge line (rig space), and where its joint is: they must not move at any
    /// deflection, or the surface opens a gap where it meets the fin or the wing.
    fn stays_attached(name: &str, at: Vec3, line: [Vec3; 2], a: Anim) {
        let j = Joint { rest: Quat::IDENTITY, rest_at: at, mv: joint(name).unwrap() };
        for p in line {
            let local = p - at;
            let gap = (j.pose(&a).transform_point(local) - p).length();
            assert!(gap < 0.01, "{name}: {p} moved {gap} m");
        }
    }

    #[test]
    fn rudders_stay_on_their_fins_top_and_bottom() {
        let (root, tip) = (Vec3::new(6.42, 2.4, 1.107), Vec3::new(6.93, 4.86, 2.005));
        for rud in [-1.0, 1.0] {
            let a = Anim { rud, ..default() };
            stays_attached("Rudder_L", RUDDER_L_AT, [root, tip], a);
            stays_attached("Rudder_R", mirror(RUDDER_L_AT), [mirror(root), mirror(tip)], a);
        }
    }

    #[test]
    fn leading_edge_flaps_droop_about_their_swept_hinges() {
        let a = Anim { flap_deg: 40.0, ..default() };
        let inner = [Vec3::new(0.738, 2.19, 1.58), Vec3::new(2.064, 2.165, 4.652)];
        let outer = [Vec3::new(1.98, 2.165, 4.668), Vec3::new(2.858, 2.149, 6.7)];
        stays_attached("Slat_Inner_L", SLAT_INNER_L_AT, inner, a);
        stays_attached("Slat_Outer_L", SLAT_OUTER_L_AT, outer, a);
        stays_attached("Slat_Inner_R", mirror(SLAT_INNER_L_AT), inner.map(mirror), a);
        stays_attached("Slat_Outer_R", mirror(SLAT_OUTER_L_AT), outer.map(mirror), a);
        // and the leading edge, ahead of the hinge, goes down on both sides
        for (n, at, le) in [("Slat_Inner_L", SLAT_INNER_L_AT, Vec3::new(0.3, 2.18, 3.0)), ("Slat_Inner_R", mirror(SLAT_INNER_L_AT), Vec3::new(0.3, 2.18, -3.0))] {
            let j = Joint { rest: Quat::IDENTITY, rest_at: at, mv: joint(n).unwrap() };
            assert!(j.pose(&a).transform_point(le - at).y < le.y - 0.2, "{n}");
        }
    }

    #[test]
    fn gear_struts_and_hook_reach_their_clip_poses() {
        let brace_rest = Quat::from_xyzw(-0.86423, 0.34255, 0.34255, 0.13577).normalize();
        let brace = j(&SUPER_HORNET, "Brace_Nose_L", brace_rest);
        let p = brace.pose(&Anim { gear: 1.0, ..default() });
        assert!(p.rotation.angle_between(brace_rest) < 1e-4 && p.scale == Vec3::ONE, "gear down is the file's rest pose");
        let p = brace.pose(&Anim { gear: 0.0, ..default() });
        let (r, s) = (p.rotation, p.scale);
        let Move::Swing { to, .. } = brace.mv else { panic!() };
        assert!(r.angle_between(to) < 1e-4 && (s.y - 1.2828).abs() < 1e-4);

        let hook = at_rest("Tailhook");
        assert!(hook.pose(&Anim { gear: 0.0, ..default() }).rotation.angle_between(Quat::IDENTITY) < 1e-4, "stowed with the hook up");
        // 27° down at the tip, aft of the pivot
        assert!(moved(hook, Anim { hook: 1.0, ..default() }, AFT).y < -0.4);
    }

    #[test]
    fn two_nozzles_side_by_side_at_the_tail() {
        let [l, r] = [SUPER_HORNET.ours(SUPER_HORNET.nozzles[0]), SUPER_HORNET.ours(SUPER_HORNET.nozzles[1])];
        assert!(l.x < -0.6 && r.x > 0.6 && (l.x + r.x).abs() < 1e-6, "left nozzle to our -X: {l} {r}");
        assert!(l.z > 8.0 && (l.y - r.y).abs() < 1e-6);
    }

    #[test]
    fn origin_height_matches_the_flight_model() {
        assert!((SUPER_HORNET.gear_h as f64 - crate::aircraft::F18F.gear_h).abs() < 1e-6);
        assert!((crate::viper::VIPER.gear_h as f64 - crate::aircraft::F16.gear_h).abs() < 1e-6);
    }
}
