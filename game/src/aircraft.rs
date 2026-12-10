//! The aircraft you can fly, as plain data in SI units: mass, wing, drag, engine, flaps, gear, limits and
//! handling. The flight model reads everything about an aeroplane from here (through `flight::State::ac`), so a
//! new type is one more `static` plus its performance test in flight.rs.
//!
//! Numbers start from published figures (pilot's operating handbooks, manufacturer data) and were tuned so the
//! model's stall, rotate, top speed, climb and roll rate land near the real ones; see the bands in the spec,
//! docs/superpowers/specs/2026-10-05-aircraft-profiles-design.md.

/// Knots per metre per second.
pub const KT: f64 = 1.943_84;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Fly-by-wire jet: the stick commands a pitch rate, alpha and g are limited, turns are compensated.
    Jet,
    /// Light piston aeroplane: the stick sets alpha around a trimmed speed, nothing is limited for you.
    Prop,
}

#[derive(Debug)]
pub struct Mass {
    pub empty: f64,
    /// Pilot, passengers, bags or stores, kg.
    pub payload: f64,
    /// Usable internal fuel, kg.
    pub fuel: f64,
}

#[derive(Debug)]
pub struct Wing {
    pub area: f64,
    /// Lift slope per radian, and the lift coefficient at zero alpha.
    pub cl_alpha: f64,
    pub cl0: f64,
    /// Peak lift coefficient, clean.
    pub cl_max: f64,
    /// Lift lost per radian of alpha past the stall.
    pub post_stall: f64,
}

#[derive(Debug)]
pub struct Drag {
    pub cd0: f64,
    pub oswald: f64,
    pub aspect: f64,
    /// Extra drag coefficient with the gear fully down (zero for fixed gear: it is in cd0) and the hook down.
    pub gear: f64,
    pub hook: f64,
    /// Transonic wave drag: rises from M 0.85 to `wave_peak` at M 1.1, then eases to `wave_tail` by M 1.6.
    pub wave_peak: f64,
    pub wave_tail: f64,
    /// Side-force coefficient per radian of sideslip.
    pub side: f64,
}

#[derive(Debug)]
pub enum Engine {
    /// Thrust in newtons at sea level; TSFC in kg of fuel per newton-hour. The last 10% of the throttle is the
    /// afterburner, when there is one.
    Jet { mil: f64, ab: Option<f64>, tsfc_mil: f64, tsfc_ab: f64 },
    /// Shaft power in watts at sea level, the static thrust cap in newtons, propeller efficiency, and BSFC in kg of
    /// fuel per kilowatt-hour.
    Prop { power: f64, static_thrust: f64, efficiency: f64, bsfc: f64 },
}

#[derive(Debug)]
pub struct Flap {
    pub name: &'static str,
    /// Trailing-edge deflection.
    pub deg: f64,
    /// Maximum extended speed, kt (f64::INFINITY for the clean setting).
    pub vfe_kt: f64,
}

#[derive(Debug)]
pub struct Flaps {
    pub settings: &'static [Flap],
    /// Per degree of trailing-edge flap: added lift, added peak lift, added drag.
    pub cl_per_deg: f64,
    pub clmax_per_deg: f64,
    pub cd_per_deg: f64,
    /// Jets: leading- and trailing-edge flaps scheduled with alpha, blown back above the selected setting's speed.
    pub auto: bool,
    /// Trailing-edge flap that comes down with the gear (the F-16's flaperons), degrees.
    pub gear_deg: f64,
    /// The setting used for take-off.
    pub takeoff: usize,
}

#[derive(Debug, PartialEq)]
pub enum Gear {
    Retractable { cycle_s: f64, vle_kt: f64 },
    Fixed,
}

#[derive(Debug)]
pub struct Limits {
    pub g_max: f64,
    pub g_min: f64,
    /// Jets: the fly-by-wire alpha limit, radians.
    pub alpha_max: f64,
    pub vne_kt: f64,
}

#[derive(Debug)]
pub struct Handling {
    /// Body rates at full deflection and full authority, rad/s.
    pub roll_rate: f64,
    pub pitch_rate: f64,
    pub yaw_rate: f64,
    /// Airspeed (m/s) from which the controls have full authority.
    pub ref_speed: f64,
    /// Props: how hard alpha is pulled back to trim (1/s), and the clean trimmed speed (kt). The trim speed slides
    /// to `approach_kt` as the flaps come down, as if the pilot re-trimmed.
    pub stability: f64,
    pub trim_kt: f64,
}

#[derive(Debug)]
pub struct GroundHandling {
    /// Rolling friction coefficient on pavement and off it.
    pub mu_paved: f64,
    pub mu_rough: f64,
    /// Tyre scrub per m/s at taxi speed, fading out on the take-off roll (gives a steady taxi speed for a given
    /// throttle).
    pub scrub: f64,
    /// Full-brake deceleration, m/s².
    pub brake: f64,
    pub steer: f64,
    /// Nose-up pitch at which the tail touches the runway, radians.
    pub max_pitch: f64,
}

#[derive(Debug)]
pub struct Touchdown {
    /// Hardest acceptable sink rate, ft/min; bank and nose-down pitch limits, degrees.
    pub fpm: f64,
    pub bank_deg: f64,
    pub nose_deg: f64,
}

#[derive(Debug)]
pub struct Aircraft {
    /// Saved in settings.json.
    pub id: &'static str,
    pub name: &'static str,
    /// For the HUD and notices.
    pub short: &'static str,
    /// What the tower calls you after the callsign.
    pub radio: &'static str,
    /// One line for the menu card.
    pub blurb: &'static str,
    pub class: Class,
    pub mass: Mass,
    pub wing: Wing,
    pub drag: Drag,
    pub engine: Engine,
    pub flaps: Flaps,
    pub gear: Gear,
    pub hook: bool,
    pub limits: Limits,
    pub handling: Handling,
    pub ground: GroundHandling,
    pub touchdown: Touchdown,
    /// Final approach speed, kt.
    pub approach_kt: f64,
    /// Wheels below the model's origin, metres.
    pub gear_h: f64,
}

impl Aircraft {
    pub fn afterburner(&self) -> bool {
        matches!(self.engine, Engine::Jet { ab: Some(_), .. })
    }
    pub fn retractable(&self) -> bool {
        self.gear != Gear::Fixed
    }
}

const DEG: f64 = std::f64::consts::PI / 180.0;
const CLEAN: f64 = f64::INFINITY;

/// F-16C Block 50: one F110-GE-129, relaxed stability and a 9 g fly-by-wire.
pub static F16: Aircraft = Aircraft {
    id: "f16c",
    name: "F-16C Fighting Falcon",
    short: "F-16C",
    radio: "Viper",
    blurb: "Single-engine fighter · Mach 2 · 9 g · afterburner",
    class: Class::Jet,
    mass: Mass { empty: 8570.0, payload: 255.0, fuel: 3175.0 },
    wing: Wing { area: 27.87, cl_alpha: 3.6, cl0: 0.05, cl_max: 1.25, post_stall: 2.4 },
    drag: Drag { cd0: 0.0175, oswald: 0.8, aspect: 3.2, gear: 0.012, hook: 0.0005, wave_peak: 0.032, wave_tail: 0.024, side: 0.6 },
    engine: Engine::Jet { mil: 76.0e3, ab: Some(131.0e3), tsfc_mil: 0.0775, tsfc_ab: 0.19 },
    flaps: Flaps {
        settings: &[Flap { name: "AUTO", deg: 0.0, vfe_kt: CLEAN }],
        cl_per_deg: 0.0125,
        clmax_per_deg: 0.015,
        cd_per_deg: 0.0005,
        auto: true,
        gear_deg: 20.0,
        takeoff: 0,
    },
    gear: Gear::Retractable { cycle_s: 3.0, vle_kt: 300.0 },
    hook: true,
    limits: Limits { g_max: 9.0, g_min: -3.0, alpha_max: 25.0 * DEG, vne_kt: 800.0 },
    handling: Handling { roll_rate: 4.7, pitch_rate: 1.05, yaw_rate: 0.4, ref_speed: 85.0, stability: 0.0, trim_kt: 0.0 },
    ground: GroundHandling { mu_paved: 0.02, mu_rough: 0.1, scrub: 0.03, brake: 5.0, steer: 0.65, max_pitch: 13.0 * DEG },
    touchdown: Touchdown { fpm: 800.0, bank_deg: 12.0, nose_deg: 4.0 },
    approach_kt: 150.0,
    gear_h: 1.6,
};

/// F/A-18C Hornet: two F404-GE-402s, carrier gear and hook, AUTO / HALF / FULL flaps. Today's jet model.
pub static F18: Aircraft = Aircraft {
    id: "f18c",
    name: "F/A-18C Hornet",
    short: "F/A-18C",
    radio: "Hornet",
    blurb: "Twin-engine carrier fighter · Mach 1.8 · 7.5 g · hook",
    class: Class::Jet,
    mass: Mass { empty: 10400.0, payload: 670.0, fuel: 4930.0 },
    wing: Wing { area: 37.16, cl_alpha: 4.0, cl0: 0.05, cl_max: 1.40, post_stall: 2.4 },
    drag: Drag { cd0: 0.020, oswald: 0.8, aspect: 3.5, gear: 0.012, hook: 0.0005, wave_peak: 0.035, wave_tail: 0.025, side: 0.6 },
    engine: Engine::Jet { mil: 98.0e3, ab: Some(158.0e3), tsfc_mil: 0.0826, tsfc_ab: 0.1886 },
    flaps: Flaps {
        settings: &[Flap { name: "AUTO", deg: 0.0, vfe_kt: CLEAN }, Flap { name: "HALF", deg: 30.0, vfe_kt: 250.0 }, Flap { name: "FULL", deg: 45.0, vfe_kt: 250.0 }],
        // trailing-edge flaps plus the drooped ailerons: half flaps lift a Hornet off at about 140 kt
        cl_per_deg: 0.0145,
        clmax_per_deg: 0.011,
        cd_per_deg: 0.0007,
        auto: true,
        gear_deg: 0.0,
        takeoff: 1,
    },
    gear: Gear::Retractable { cycle_s: 2.2, vle_kt: 250.0 },
    hook: true,
    limits: Limits { g_max: 7.5, g_min: -3.0, alpha_max: 24.0 * DEG, vne_kt: 750.0 },
    handling: Handling { roll_rate: 3.8, pitch_rate: 0.95, yaw_rate: 0.4, ref_speed: 85.0, stability: 0.0, trim_kt: 0.0 },
    ground: GroundHandling { mu_paved: 0.02, mu_rough: 0.1, scrub: 0.03, brake: 5.0, steer: 0.65, max_pitch: 12.0 * DEG },
    touchdown: Touchdown { fpm: 900.0, bank_deg: 12.0, nose_deg: 4.0 },
    approach_kt: 135.0,
    gear_h: 1.6,
};

/// F/A-18F Super Hornet: the larger two-seat Hornet. Two F414-GE-400s, a bigger wing and more fuel, carrier gear
/// and hook. Heavier and slower to roll than the C, with more thrust and range.
pub static F18F: Aircraft = Aircraft {
    id: "fa18f",
    name: "F/A-18F Super Hornet",
    short: "F/A-18F",
    radio: "Rhino",
    blurb: "Two-seat carrier strike fighter · Mach 1.8 · 7.5 g · hook",
    class: Class::Jet,
    mass: Mass { empty: 14552.0, payload: 900.0, fuel: 6350.0 },
    wing: Wing { area: 46.45, cl_alpha: 4.0, cl0: 0.05, cl_max: 1.45, post_stall: 2.4 },
    drag: Drag { cd0: 0.021, oswald: 0.8, aspect: 4.0, gear: 0.012, hook: 0.0005, wave_peak: 0.038, wave_tail: 0.027, side: 0.6 },
    engine: Engine::Jet { mil: 124.6e3, ab: Some(195.8e3), tsfc_mil: 0.0857, tsfc_ab: 0.1886 },
    flaps: Flaps {
        settings: &[Flap { name: "AUTO", deg: 0.0, vfe_kt: CLEAN }, Flap { name: "HALF", deg: 30.0, vfe_kt: 250.0 }, Flap { name: "FULL", deg: 40.0, vfe_kt: 250.0 }],
        // trailing-edge flaps plus the drooped ailerons: half flaps lift a Hornet off at about 140 kt
        cl_per_deg: 0.0145,
        clmax_per_deg: 0.011,
        cd_per_deg: 0.0007,
        auto: true,
        gear_deg: 0.0,
        takeoff: 1,
    },
    gear: Gear::Retractable { cycle_s: 2.5, vle_kt: 250.0 },
    hook: true,
    limits: Limits { g_max: 7.5, g_min: -3.0, alpha_max: 25.0 * DEG, vne_kt: 750.0 },
    handling: Handling { roll_rate: 3.3, pitch_rate: 0.9, yaw_rate: 0.4, ref_speed: 85.0, stability: 0.0, trim_kt: 0.0 },
    ground: GroundHandling { mu_paved: 0.02, mu_rough: 0.1, scrub: 0.03, brake: 5.0, steer: 0.65, max_pitch: 12.0 * DEG },
    touchdown: Touchdown { fpm: 900.0, bank_deg: 12.0, nose_deg: 4.0 },
    approach_kt: 140.0,
    // the authored model's origin (super_hornet.rs)
    gear_h: 2.0,
};

/// Cessna 172S Skyhawk: 180 hp Lycoming IO-360, high wing, 0 / 10 / 20 / 30° flaps, fixed gear.
pub static C172: Aircraft = Aircraft {
    id: "c172s",
    name: "Cessna 172S Skyhawk",
    short: "C172",
    radio: "Cessna",
    blurb: "Four-seat trainer · 124 kt · 180 hp · fixed gear",
    class: Class::Prop,
    mass: Mass { empty: 767.0, payload: 138.0, fuel: 145.0 },
    wing: Wing { area: 16.2, cl_alpha: 4.9, cl0: 0.30, cl_max: 1.55, post_stall: 3.0 },
    drag: Drag { cd0: 0.029, oswald: 0.75, aspect: 7.32, gear: 0.0, hook: 0.0, wave_peak: 0.0, wave_tail: 0.0, side: 0.6 },
    engine: Engine::Prop { power: 134.0e3, static_thrust: 1700.0, efficiency: 0.62, bsfc: 0.27 },
    flaps: Flaps {
        settings: &[
            Flap { name: "UP", deg: 0.0, vfe_kt: CLEAN },
            Flap { name: "10°", deg: 10.0, vfe_kt: 110.0 },
            Flap { name: "20°", deg: 20.0, vfe_kt: 85.0 },
            Flap { name: "30°", deg: 30.0, vfe_kt: 85.0 },
        ],
        cl_per_deg: 0.02,
        clmax_per_deg: 0.015,
        cd_per_deg: 0.001,
        auto: false,
        gear_deg: 0.0,
        takeoff: 1,
    },
    gear: Gear::Fixed,
    hook: false,
    limits: Limits { g_max: 3.8, g_min: -1.52, alpha_max: 0.0, vne_kt: 163.0 },
    handling: Handling { roll_rate: 1.2, pitch_rate: 0.95, yaw_rate: 0.5, ref_speed: 50.0, stability: 3.0, trim_kt: 100.0 },
    ground: GroundHandling { mu_paved: 0.02, mu_rough: 0.08, scrub: 0.03, brake: 3.5, steer: 0.8, max_pitch: 12.0 * DEG },
    touchdown: Touchdown { fpm: 700.0, bank_deg: 10.0, nose_deg: 3.0 },
    approach_kt: 65.0,
    gear_h: 1.6,
};

/// Diamond DA40 NG: 168 hp Austro AE330 diesel, low composite wing, UP / T/O / LDG flaps, fixed gear.
pub static DA40: Aircraft = Aircraft {
    id: "da40ng",
    name: "Diamond DA40 NG",
    short: "DA40",
    radio: "Diamond",
    blurb: "Four-seat tourer · 150 kt · 168 hp diesel · fixed gear",
    class: Class::Prop,
    mass: Mass { empty: 900.0, payload: 211.0, fuel: 89.0 },
    wing: Wing { area: 13.54, cl_alpha: 5.0, cl0: 0.25, cl_max: 1.55, post_stall: 3.0 },
    drag: Drag { cd0: 0.022, oswald: 0.8, aspect: 10.5, gear: 0.0, hook: 0.0, wave_peak: 0.0, wave_tail: 0.0, side: 0.6 },
    engine: Engine::Prop { power: 125.0e3, static_thrust: 2100.0, efficiency: 0.78, bsfc: 0.23 },
    flaps: Flaps {
        settings: &[Flap { name: "UP", deg: 0.0, vfe_kt: CLEAN }, Flap { name: "T/O", deg: 20.0, vfe_kt: 108.0 }, Flap { name: "LDG", deg: 42.0, vfe_kt: 91.0 }],
        cl_per_deg: 0.0145,
        clmax_per_deg: 0.011,
        cd_per_deg: 0.0007,
        auto: false,
        gear_deg: 0.0,
        takeoff: 1,
    },
    gear: Gear::Fixed,
    hook: false,
    limits: Limits { g_max: 3.8, g_min: -1.52, alpha_max: 0.0, vne_kt: 178.0 },
    handling: Handling { roll_rate: 1.35, pitch_rate: 1.0, yaw_rate: 0.5, ref_speed: 55.0, stability: 3.0, trim_kt: 120.0 },
    ground: GroundHandling { mu_paved: 0.02, mu_rough: 0.08, scrub: 0.03, brake: 3.5, steer: 0.8, max_pitch: 11.0 * DEG },
    touchdown: Touchdown { fpm: 700.0, bank_deg: 10.0, nose_deg: 3.0 },
    approach_kt: 70.0,
    gear_h: 1.6,
};

/// Menu order.
pub static ALL: [&Aircraft; 5] = [&F18, &F18F, &F16, &C172, &DA40];

/// The aircraft saved under `id`, or the Hornet.
pub fn by_id(id: &str) -> &'static Aircraft {
    ALL.iter().copied().find(|a| a.id == id).unwrap_or(&F18)
}

/// The in-flight key help, one string per line, listing only what this aircraft has.
pub fn keys_help(ac: &Aircraft) -> Vec<String> {
    let mut systems = vec![];
    if ac.retractable() {
        systems.push("G gear");
    }
    systems.push("V flaps");
    if ac.hook {
        systems.push("H hook");
    }
    systems.extend(["Space brakes", "C camera"]);
    vec![
        "S / Down  nose up    W / Up  nose down".into(),
        "A D / Left Right  roll    Z X  rudder (steers on the ground)".into(),
        format!("E or Shift  throttle up    Q  down{}", if ac.afterburner() { " (90%+ afterburner)" } else { "" }),
        systems.join("    "),
        "T tower    B flight bag    [ ]  stick sensitivity    hold Alt for fine control".into(),
        "Mouse: drag to look, wheel to zoom, double-click to lock behind".into(),
        "R restart    Esc menu    M sound    F full screen    I hide this".into(),
    ]
}

/// The menu's one-line control summary for this aircraft.
pub fn menu_keys(ac: &Aircraft) -> String {
    let mut s = String::from("S / W nose up / down · A D roll · Z X rudder · E Q throttle");
    if ac.retractable() {
        s.push_str(" · G gear");
    }
    s.push_str(" · V flaps");
    if ac.hook {
        s.push_str(" · H hook");
    }
    s
}

/// Fuel in pounds, the way the gauges show it: "10.8k lb" for the jets, "318 lb" for the light aircraft.
pub fn fuel_text(kg: f64) -> String {
    let lb = kg.max(0.0) * 2.204_62;
    if lb >= 1000.0 { format!("{:.1}k lb", lb / 1000.0) } else { format!("{lb:.0} lb") }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_found() {
        for (i, a) in ALL.iter().enumerate() {
            assert!(ALL.iter().skip(i + 1).all(|b| b.id != a.id), "duplicate id {}", a.id);
            assert!(std::ptr::eq(by_id(a.id), *a));
        }
        assert!(std::ptr::eq(by_id("nonsense"), &F18));
    }

    #[test]
    fn key_help_lists_only_what_the_aircraft_has() {
        let c172 = keys_help(&C172).join("\n");
        assert!(!c172.contains("G gear") && !c172.contains("H hook") && !c172.contains("afterburner"));
        assert!(c172.contains("V flaps"));
        let f18 = keys_help(&F18).join("\n");
        assert!(f18.contains("G gear") && f18.contains("H hook") && f18.contains("afterburner"));
        assert!(!menu_keys(&DA40).contains("G gear"));
    }

    #[test]
    fn profiles_are_consistent() {
        for a in ALL {
            assert!(a.flaps.takeoff < a.flaps.settings.len(), "{}", a.id);
            assert_eq!(a.flaps.settings[0].vfe_kt, CLEAN, "{}: the first flap setting is clean", a.id);
            assert_eq!(a.class == Class::Jet, matches!(a.engine, Engine::Jet { .. }), "{}", a.id);
            assert!(a.limits.g_max > 1.0 && a.limits.g_min < 0.0);
        }
    }

    #[test]
    fn fuel_reads_in_pounds() {
        assert_eq!(fuel_text(4930.0), "10.9k lb");
        assert_eq!(fuel_text(145.0), "320 lb");
        assert_eq!(fuel_text(-3.0), "0 lb");
    }
}
