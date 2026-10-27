//! What every drawn aircraft carries, whoever flies it: where it is this frame and what its moving parts are
//! doing. The model (jet.rs) reads only these, so the player's aircraft, a replay or another pilot's aircraft
//! are all just entities with a `Pose` and an `Anim`; the player's is the one marked `Player`, fed by the sim.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::aircraft::Class;
use crate::sim::Sim;

/// Interpolated render pose for this frame: ECEF position and attitude (body -> ECEF).
#[derive(Component, Clone, Copy, Debug)]
pub struct Pose {
    pub pos: DVec3,
    pub q: DQuat,
}

/// Half the model's length and wingspan (jet.rs: nose at z -8.25, nozzles at +8.9, wingtip rails at x ±6.3).
pub const HALF_LEN: f64 = 9.0;
pub const HALF_SPAN: f64 = 6.4;

/// Points on the model (body axes: x right, y up, nose toward -z) that must stay out of buildings and ships:
/// nose, tail, wingtips, fin tips and the belly just above the wheels.
pub const HULL: [DVec3; 7] = [
    DVec3::new(0.0, 0.0, -8.2),
    DVec3::new(0.0, 0.0, 8.9),
    DVec3::new(-6.3, -0.2, 2.2),
    DVec3::new(6.3, -0.2, 2.2),
    DVec3::new(-1.8, 3.3, 6.9),
    DVec3::new(1.8, 3.3, 6.9),
    DVec3::new(0.0, -1.3, 0.0),
];

/// The local player's aircraft.
#[derive(Component)]
pub struct Player;

/// The moving parts: control surfaces (-1..1), trailing-edge flap (degrees), gear and hook (0 up .. 1 down),
/// engine glow (0..1) and afterburner (0..1).
#[derive(Component, Clone, Copy, Debug, Default, PartialEq)]
pub struct Anim {
    pub elev: f32,
    pub ail: f32,
    pub rud: f32,
    pub flap_deg: f32,
    pub gear: f32,
    pub hook: f32,
    pub thrust: f32,
    pub burner: f32,
}

impl Anim {
    pub fn from_sim(sim: &Sim) -> Self {
        let s = &sim.fs;
        // until each type has its own model (glTF), the props fly the jet model without a jet exhaust
        let jet = s.ac.class == Class::Jet;
        let thrust = if sim.crashed || !jet { 0.0 } else { s.throttle as f32 };
        let burner = if s.ac.afterburner() { ((thrust - 0.9) / 0.1).max(0.0) } else { 0.0 };
        Self {
            elev: s.elev as f32,
            ail: s.ail as f32,
            rud: s.rud as f32,
            flap_deg: s.tef as f32,
            gear: s.gear_pos as f32,
            hook: s.hook_pos as f32,
            thrust,
            burner,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aircraft::{C172, F16, F18};

    fn sim(ac: &'static crate::aircraft::Aircraft, throttle: f64) -> Sim {
        let mut s = Sim::airborne(ac, 37.6, -122.3, 500.0, 90.0, 120.0, 0.0, 0.0, throttle);
        (s.fs.elev, s.fs.ail, s.fs.rud, s.fs.gear_pos, s.fs.hook_pos) = (0.5, -0.25, 0.1, 1.0, 0.3);
        s
    }

    #[test]
    fn copies_the_surfaces_and_gear() {
        let a = Anim::from_sim(&sim(&F18, 0.5));
        assert_eq!((a.elev, a.ail, a.rud, a.gear, a.hook), (0.5, -0.25, 0.1, 1.0, 0.3));
        assert_eq!((a.thrust, a.burner), (0.5, 0.0));
    }

    #[test]
    fn burner_only_in_the_last_tenth_and_only_with_one() {
        assert!((Anim::from_sim(&sim(&F16, 1.0)).burner - 1.0).abs() < 1e-6);
        assert!((Anim::from_sim(&sim(&F16, 0.95)).burner - 0.5).abs() < 1e-5);
        assert_eq!(Anim::from_sim(&sim(&F16, 0.85)).burner, 0.0);
    }

    #[test]
    fn no_exhaust_for_props_or_wrecks() {
        assert_eq!(Anim::from_sim(&sim(&C172, 1.0)).thrust, 0.0);
        let mut s = sim(&F18, 1.0);
        s.crashed = true;
        let a = Anim::from_sim(&s);
        assert_eq!((a.thrust, a.burner), (0.0, 0.0));
    }
}
