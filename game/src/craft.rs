//! What every drawn aircraft carries, whoever flies it: where it is this frame and what its moving parts are
//! doing. The model (jet.rs) reads only these, so the player's aircraft, a replay or another pilot's aircraft
//! are all just entities with a `Pose` and an `Anim`; the player's is the one marked `Player`, fed by the sim.

use bevy::math::{DQuat, DVec3};
use bevy::prelude::*;

use crate::sim::Sim;

/// Interpolated render pose for this frame: ECEF position and attitude (body -> ECEF).
#[derive(Component, Clone, Copy, Debug)]
pub struct Pose {
    pub pos: DVec3,
    pub q: DQuat,
}

/// The local player's aircraft.
#[derive(Component)]
pub struct Player;

/// The moving parts: control surfaces (-1..1), trailing-edge flap (degrees), gear and hook (0 up .. 1 down),
/// engine glow (0..1), afterburner (0..1), and how much the air is condensing over the wing (0..1).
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
    pub vapor: f32,
}

impl Anim {
    pub fn from_sim(sim: &Sim) -> Self {
        let s = &sim.fs;
        // jets show it as exhaust glow, props as propeller speed; a wreck shows neither
        let thrust = if sim.crashed { 0.0 } else { s.throttle as f32 };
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
            vapor: if sim.crashed { 0.0 } else { vapor(s) as f32 },
        }
    }
}

/// Condensation over a jet's wing: the low pressure of a hard pull (g) or a high angle of attack, fast enough to
/// matter, in the moister low air. 0 none .. 1 thick.
fn vapor(s: &crate::flight::State) -> f64 {
    if s.ac.class != crate::aircraft::Class::Jet || s.on_ground {
        return 0.0;
    }
    let pull = ((s.gload - 3.0) / 3.0).max((s.alpha.to_degrees() - 10.0) / 12.0).clamp(0.0, 1.0);
    let fast = ((s.speed * crate::aircraft::KT - 140.0) / 80.0).clamp(0.0, 1.0);
    let moist = (1.0 - s.alt / 9000.0).clamp(0.15, 1.0);
    pull * fast * moist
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
    fn vapor_needs_a_hard_fast_pull_in_a_jet() {
        let mut s = sim(&F18, 0.8);
        s.fs.speed = 200.0;
        (s.fs.gload, s.fs.alpha) = (1.0, 0.05);
        assert_eq!(Anim::from_sim(&s).vapor, 0.0, "cruising");
        s.fs.gload = 6.5;
        assert!(Anim::from_sim(&s).vapor > 0.7, "a 6.5 g pull, low");
        s.fs.alt = 12_000.0;
        assert!(Anim::from_sim(&s).vapor < 0.2, "thin dry air up high");
        let mut p = sim(&C172, 1.0);
        p.fs.gload = 6.0;
        assert_eq!(Anim::from_sim(&p).vapor, 0.0);
    }

    #[test]
    fn props_turn_with_throttle_and_wrecks_stop() {
        assert_eq!(Anim::from_sim(&sim(&C172, 1.0)).thrust, 1.0);
        assert_eq!(Anim::from_sim(&sim(&C172, 1.0)).burner, 0.0);
        let mut s = sim(&F18, 1.0);
        s.crashed = true;
        let a = Anim::from_sim(&s);
        assert_eq!((a.thrust, a.burner), (0.0, 0.0));
    }
}
