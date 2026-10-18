# Aircraft profiles implementation plan

> Executed inline (native) in the session that wrote it; the user asked to go straight to implementation.
> The user runs `cargo test` / `cargo run` themselves (no cargo from the agent), so coefficients were tuned
> against the spec's bands with throwaway Python solvers of the same equations before going into Rust.

**Goal:** four selectable aircraft (F-16C, F/A-18C, C172S, DA40 NG) on a physical-units flight model.

**Architecture:** `aircraft.rs` holds `static` profiles; `flight::State` carries `ac: &'static Aircraft` and the
fuel load, so every flight function reads the profile through the state it already takes and the sim, HUD and
game layer reach it as `sim.fs.ac`. Jets keep the fly-by-wire; props get a stable direct model.

**Spec:** `docs/superpowers/specs/2026-10-05-aircraft-profiles-design.md`

## Global constraints

- Bevy 0.19, Rust 2024 let-chains style as in the codebase; no new crates.
- No cargo runs by the agent; every test must be deterministic and self-contained.
- Wheel height stays 1.6 m for all four (they share the jet model until piece 3).
- Default aircraft: F/A-18C. Saved as `aircraft` in settings.json (missing field = default).

## Tuned starting values (from the Python solver)

| | F-16C | F/A-18C | C172S | DA40 NG |
|---|---|---|---|---|
| Vs clean / landing (kt) | 144 / – | 136 / 117 | 50 / 44 | 59 / 52 |
| Rotate (kt) | ~145 | ~137 | ~53 | ~61 |
| Vmax sea level (kt) | 772 | 717 | 123 | 153 |
| Climb sea level (ft/min) | 51,000 | 43,000 | 700 | 1,100 |

## Design decisions made while planning

- **Rotate speed** = max(1.1 × stall speed in take-off config, 0.95 × lift-off speed at the tail-strike pitch).
  Jets are limited by pitch on the ground, so 1.1 × Vs alone would ask for a rotation they cannot reach.
- **Prop trim.** There are no free trim keys, so the props trim to a speed that follows the configuration:
  `trim_kt` clean, sliding to `approach_kt` at full flap. A released stick returns to that speed.
- **Prop overstress.** Over the g limit is a warning; past the ultimate load (1.5 × limit) is a crash.
- **Roll authority** is capped at full deflection rate from the reference speed upwards (it used to keep
  growing to 1.5×), so the sustained roll rates match the bands.
- **Performance tests** use the model's own force functions (level-flight balance, excess power, stall CL)
  rather than long closed-loop flights; roll rate and the handling checks fly the model step by step.

## Tasks

1. **Profiles** (`src/aircraft.rs`, `main.rs`): the `Aircraft` struct, four statics, `ALL`, `by_id`, keys-help
   lines. Tests: ids are unique; `by_id` falls back to the F/A-18C; the keys list has no gear key for fixed gear,
   no hook key without a hook, and no afterburner hint without one.
2. **Flight model** (`src/flight.rs`): ISA atmosphere, physical forces, jet/prop thrust, wave drag, fuel burn and
   mass, FBW for jets, direct model for props, ground roll from the profile, `rotate_speed`, `stall_speed`,
   `stall_alpha`, `throttle_for`. Tests: the spec's performance bands per aircraft; the old tests on a profile;
   jet holds height in a 60° bank hands-off while a prop descends; prop nose drops near the stall; jet never
   passes its alpha limit; thrust lapses with height; prop thrust falls with speed; fuel burns.
3. **Sim** (`src/sim.rs`): constructors take the aircraft; fuel lives in `fs`; wheel height from the profile;
   touchdown limits from the profile; prop overstress crash. Tests: touchdown rules per profile, fixed gear
   always counts as down, start positions per aircraft.
4. **Game layer** (`game.rs`, `hud.rs`, `efb.rs`, `jet.rs`): settings field, aircraft selection, keys G/H/V per
   profile, warnings, task text, approach start, radio type, bests per aircraft, fuel text, keys box lines,
   flames off for props. Tests: fuel text formats; bests key; settings default.
5. **Menu** (`menu.rs`): aircraft picker row and per-aircraft control line.
6. **Review**: whole-branch read-through against the spec, then commit and push, PR.
