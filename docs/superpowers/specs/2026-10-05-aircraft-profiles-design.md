# Aircraft profiles: a physical-units flight model and four real aircraft

Date: 2026-10-05. Branch: `feat/bevy-globe`. Status: design approved in conversation (approach B, physical
units); this spec awaits review.

## Goal

Pick an aircraft in the menu and fly it: an F-16C, an F/A-18C, a Cessna 172S or a Diamond DA40 NG. Each one
flies like its real counterpart: speeds, climb, stall, turn and roll performance close to published figures.
The HUD, the key list and the game's advice fit the aircraft (no gear key on a fixed-gear Cessna, no "250 kt
flap" warning in a 120 kt aeroplane).

This is the first of three pieces. Next: (2) the EFB chart with airspace, real frequencies and automatic radio
handoffs; (3) recognisable 3-D models (glTF). Until (3), every aircraft is drawn with the current jet model.

## Success criteria

Each profile, run through the flight model in tests (sea level, standard day, typical weight), lands inside these
bands. Sources are pilot operating handbooks and published performance; bands are loose on purpose (we match
how the aeroplane feels, not a certified model).

| | F-16C | F/A-18C | C172S | DA40 NG |
|---|---|---|---|---|
| Stall, clean (KCAS) | 125–150 | 120–145 | 48–56 | 52–60 |
| Stall, landing config | n/a (auto flaps) | 105–125 | 42–50 | 46–54 |
| Rotate (KIAS) | 135–160 | 135–155 | 50–60 | 55–64 |
| Max level speed, sea level (kt) | 750–800 | 700–750 | 120–130 | 145–155 |
| Climb, sea level (ft/min) | > 40,000 (AB) | > 35,000 (AB) | 650–800 | 950–1,150 |
| Max sustained roll rate (deg/s) | 240–300 | 180–240 | 50–80 | 60–90 |
| g limits | +9 / −3 | +7.5 / −3 | +3.8 / −1.5 | +3.8 / −1.5 |

Also:
- The existing tests in `flight.rs` and `sim.rs` still pass, rewritten against a profile where they used the old
  constants.
- The jets still feel like today's jet: the fly-by-wire still holds the flight path in a bank, still limits
  alpha and g, still lets you drop the stick and fly straight.
- The props feel like light aircraft: slow roll, mushy at low speed, a nose that drops when you let go near the
  stall, and a stall that bites if you keep pulling.

**A known feel change:** today's jet is very light and very powerful (it rotates at about 110 kt; its
military thrust alone is over 1 g). A real F/A-18 rotates around 145 kt and accelerates much more slowly on
military power. So the jets will need longer runways than today. KSFO, KOAK, KSJC, KNUQ and KSUU are fine; KPAO
and the short GA fields are not.

## The profile

A new `src/aircraft.rs` holds plain data, one `const` per aircraft, and a Bevy resource for the selected one:

```rust
pub struct Aircraft {
    pub id: &'static str,          // "f16c", saved in settings.json
    pub name: &'static str,        // "F-16C Fighting Falcon"
    pub short: &'static str,       // "F-16C", for the HUD and radio ("Circuit 1, F-16")
    pub class: Class,              // Jet or Prop: chooses the handling and the HUD wording
    pub mass: Mass,                // empty kg, payload kg, fuel capacity kg, start fuel fraction
    pub wing: Wing,                // area m², CLα /rad, CL0, CLmax clean, α at CLmax, post-stall drop
    pub drag: Drag,                // CD0, Oswald e, aspect ratio, ΔCD for gear / flaps / hook, wave drag on/off
    pub engine: Engine,            // see below
    pub flaps: &'static [Flap],    // name, ΔCL, ΔCLmax, ΔCD, max-extend speed; empty slice = automatic only
    pub gear: Gear,                // Retractable { cycle_s, max_extend_kt } or Fixed; wheel height below origin m
    pub hook: bool,
    pub limits: Limits,            // g max/min, α limit (jets), Vne/Vmo kt
    pub handling: Handling,        // max roll rate, pitch rate, yaw authority, control rate, stability
    pub ground: GroundHandling,    // rolling friction, brake decel, steering, tail-strike pitch
    pub touchdown: Touchdown,      // sink rate (ft/min), bank, nose-down limits for a good landing
    pub approach_kt: f64,          // final approach speed, for the "start on final" option and guidance
}

pub enum Engine {
    Jet { mil_n: f64, ab_n: Option<f64>, tsfc_mil: f64, tsfc_ab: f64 },   // newtons, kg/(N·h)
    Prop { power_w: f64, static_n: f64, efficiency: f64, bsfc: f64 },     // watts, newtons, kg/(kW·h)
}
```

Starting numbers (to be tuned inside the bands above):

| | F-16C Block 50 | F/A-18C | C172S | DA40 NG |
|---|---|---|---|---|
| Empty / typical mass (kg) | 8,570 / 12,000 | 10,400 / 16,000 | 767 / 1,050 | 900 / 1,200 |
| Internal fuel (kg) | 3,175 | 4,930 | 145 (53 gal avgas) | 89 (28 gal Jet-A) |
| Wing area (m²) | 27.9 | 37.2 | 16.2 | 13.5 |
| Engine | F110-GE-129: 76 kN mil, 131 kN AB | 2× F404-GE-402: 98 kN mil, 158 kN AB | 180 hp (134 kW) | 168 hp (125 kW) |
| Flaps | automatic | AUTO / HALF / FULL | 0 / 10 / 20 / 30° | UP / T/O / LDG |
| Gear | retractable | retractable | fixed | fixed |
| Hook | yes (emergency) | yes | no | no |
| Approach (KIAS) | 150 | 135 | 65 | 70 |

The F/A-18C replaces today's jet: the twin tails, the AUTO / HALF / FULL flaps and the 10.8k lb fuel load
already describe a Hornet. It is the default aircraft.

## Flight model, in physical units

`flight.rs` keeps its shape (`State`, `step_systems`, `step_air`, `step_ground`, `to_air`, `to_ground`), and
every function takes `&Aircraft`. The module-level constants go away.

**Atmosphere.** The ISA troposphere for density (`ρ = 1.225 (1 − 2.2558e-5 h)^4.256`, isothermal above 11 km)
and the speed of sound for Mach. This replaces the `exp(-h/9500)` approximation.

**Forces**, all as forces in newtons, divided by the current mass at the end:
- Lift `½ρV²·S·CL(α)`, with CL linear to CLmax and a post-stall drop, as now. Flaps add ΔCL and ΔCLmax.
- Drag `½ρV²·S·(CD0 + ΔCD_gear·gear + ΔCD_flaps + ΔCD_hook + CL²/(π·e·AR) + CD_wave(M))`. Wave drag is on for the
  jets only: zero below M 0.85, rising to about +0.025 at M 1.05, easing back to +0.015 by M 1.5. This is what
  sets a realistic top speed.
- Jet thrust: `throttle·mil + afterburner·(ab − mil)`, both scaled by `σ^0.7` (σ = ρ/ρ₀). The last 10% of the
  throttle is still the afterburner, as now.
- Prop thrust: `min(static, η·P·σ_p / V)`, where `σ_p = (σ − 0.12)/0.88` (normally aspirated). That gives a
  strong static pull falling off with speed, as on the real aeroplane.
- Side force from sideslip, as now, but scaled by `½ρV²·S`.

**Mass and fuel.** Mass = empty + payload + fuel. Fuel burns at `TSFC × thrust` (jets) or `BSFC × power`
(props), so the aeroplane gets lighter over a flight. `Sim.fuel` moves into kilograms; the HUD and EFB show
pounds (`10.8k lb` for the jets, `318 lb` for the props).

**Handling. Jets** keep today's fly-by-wire rate command (stick → pitch rate, turn compensation, alpha and g
limiters, the nose-down push past the stall), with the gains and limits read from `Handling` and `Limits`.
The F-16 rolls faster than the Hornet and limits alpha at 25°.

**Props** get a direct model in place of the fly-by-wire:
- The stick commands a pitch rate proportional to dynamic pressure, so it is mushy when slow.
- A static-stability term pulls alpha back toward the trim alpha, so a released stick returns to roughly
  level flight, and near the stall the nose drops by itself.
- No alpha limiter and no g limiter. Pull past CLmax and the lift drops, and a wing goes down if there is
  sideslip. Overstress past the g limit is a crash ("You overstressed the airframe").
- No turn compensation: hold back pressure in a turn, as in a real Cessna.
- Some adverse yaw from aileron, which the rudder corrects.

**Ground.** Rolling friction, brake deceleration, nosewheel steering and the tail-strike pitch limit come from
`GroundHandling`. Lift-off happens when lift exceeds weight, the same rule as today, but with physical lift
against the actual weight. Rotate speed is no longer a constant (`VR`): it is computed from the profile as
1.1 × stall speed in the take-off configuration, for the guidance text.

## The rest of the game

- **Menu.** An aircraft picker above the airport list: the four aircraft as cards (name, class, one line of
  numbers like "Mach 2 · 9 g · AB"). The choice is saved as `aircraft` in `settings.json`, and the F/A-18C is
  the default.
- **Keys box.** Built from the profile: "G gear" only with retractable gear, "H hook" only with a hook,
  "(90%+ afterburner)" only with an afterburner, and the flap names from the profile.
- **Keys.** G and H do nothing on aircraft without them (a short notice: "The C172 has fixed gear"). V cycles
  the profile's flap settings; aircraft with automatic flaps show "Flaps automatic".
- **HUD.** The flap readout uses the profile's names. The stall warning uses the profile's stall speed in the
  current configuration (no more hard-coded 42 m/s). The flap-overspeed warning uses each flap's maximum-extend
  speed, and the gear warning the gear's.
- **Guidance and the tower.** The "rolling, rotate at N kt" line, the approach speed and "start on final" read
  the profile. The radio callsign stays the same; the tower says the type ("Circuit 1, Cessna, cleared to land
  runway 28L").
- **Parked start.** Take-off flaps per profile (HALF on the Hornet, 10° on the C172, T/O on the DA40).
- **Touchdown rules** (`touchdown_fault`). The limits come from `Touchdown`. Fixed gear always counts as down,
  and the messages no longer mention G on aircraft without gear to lower.
- **Best landings** are kept per aircraft and airport, so a Cessna greaser doesn't overwrite a Hornet one.
- **Model.** `GEAR_H` becomes the profile's wheel height. All four stay at 1.6 m for now, because they all use
  the jet's model. The jet's control-surface, flame and gear animations read the profile (no flame on a prop).

## Testing

All in `cargo test`, which the user runs:
- **Per profile:** stall speed, rotate speed, top speed, sea-level climb rate and roll rate, measured by flying
  the model (hold alpha for stall, hold full power level for top speed, and so on) and checked against the
  bands above.
- **Model invariants:** lift and drag scale with ρV²; thrust lapses with altitude; prop thrust falls with speed;
  mass drops as fuel burns.
- **Handling:** a jet holds altitude in a 60° bank hands-off (turn compensation), while a prop in the same bank
  descends. A released stick on a prop near the stall drops the nose. A jet never passes its alpha limit.
- **The existing tests** (lift curve, stable cruise, pull and roll, attitude round trip, ground roll and
  lift-off, brakes, afterburner, touchdown rules, start positions), rewritten against a profile.
- **Game:** the keys box has no "G gear" for the C172; G on a C172 leaves the gear down; settings.json keeps
  the chosen aircraft.

## Out of scope

The 3-D models (piece 3); cockpit views; engine start-up, mixture and prop RPM; weight and balance; wind; a
carrier; more aircraft. Adding a fifth aircraft later is one new `const` plus its tests.
