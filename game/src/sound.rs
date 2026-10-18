//! Sound. The continuous parts are synthesized live, as in the JS version: filtered noise for the jet's roar,
//! wind and ground rumble, a whine, a buzzy prop engine and the warning tones, all in one voice whose settings the
//! game writes each frame and the voice eases toward (like Web Audio's setTargetAtTime). Short one-off sounds
//! (tyre chirp, gear clunk, flap click, crash, radio click) are WAVs rendered by tools/make_sounds.py.
//!
//! The one-offs come from comparing what the player's aircraft is doing now with the last frame (`cues`), so the
//! sim needs no hooks for them.

use std::f32::consts::TAU;
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;
use std::time::Duration;

use bevy::audio::{AddAudioSource, ChannelCount, Decodable, Sample, SampleRate, Source, Volume};
use bevy::prelude::*;
use bevy::reflect::TypePath;

use crate::aircraft::Class;
use crate::craft::Anim;
use crate::game::{self, Game, Screen};
use crate::origin::Frame;
use crate::sim::Sim;
use crate::tiles::TileCache;

const RATE: u32 = 44_100;

/// What the synth voice plays. Gains are linear amplitudes, `_hz` are filter cut-offs or pitches, and
/// `warn_beep` is the warning tone's on/off rate (0 for a steady tone).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Mix {
    pub roar: f32,
    pub roar_hz: f32,
    pub whine: f32,
    pub whine_hz: f32,
    pub burner: f32,
    pub prop: f32,
    pub prop_hz: f32,
    pub wind: f32,
    pub wind_hz: f32,
    pub rumble: f32,
    pub warn: f32,
    pub warn_hz: f32,
    pub warn_beep: f32,
}

const N: usize = 13;

/// How quickly the voice follows each setting (time constant, s), in `Mix` order. Warnings cut in and out at once.
const TAU_S: [f32; N] = [0.2, 0.3, 0.2, 0.4, 0.3, 0.15, 0.3, 0.3, 0.3, 0.2, 0.01, 0.0, 0.0];

impl Mix {
    fn to_array(self) -> [f32; N] {
        [
            self.roar, self.roar_hz, self.whine, self.whine_hz, self.burner, self.prop, self.prop_hz, self.wind, self.wind_hz, self.rumble,
            self.warn, self.warn_hz, self.warn_beep,
        ]
    }

    fn from_array(a: [f32; N]) -> Self {
        let [roar, roar_hz, whine, whine_hz, burner, prop, prop_hz, wind, wind_hz, rumble, warn, warn_hz, warn_beep] = a;
        Self { roar, roar_hz, whine, whine_hz, burner, prop, prop_hz, wind, wind_hz, rumble, warn, warn_hz, warn_beep }
    }

    /// The sound of the player's aircraft. `on` is false when nothing should be heard (menu, muted, wrecked);
    /// `warn` is the HUD's flashing word (game::warning).
    pub fn of(sim: &Sim, on: bool, warn: &str) -> Self {
        let s = &sim.fs;
        let (th, v) = (s.throttle as f32, s.speed as f32);
        let mut m = Mix {
            roar_hz: 250.0 + th * 2200.0,
            whine_hz: 700.0 + th * 1500.0 + v * 1.5,
            // a four-cylinder four-stroke fires twice a revolution; the airflow windmills the prop at idle
            prop_hz: (700.0 + th * 2000.0 + v * 6.0).min(2800.0) / 60.0 * 2.0,
            wind_hz: (200.0 + v * 12.0).min(3000.0),
            ..default()
        };
        if !on {
            return m;
        }
        match s.ac.class {
            Class::Jet => {
                m.roar = 0.05 + th * 0.12;
                m.whine = 0.006 + th * 0.008;
                m.burner = Anim::from_sim(sim).burner * 0.12;
            }
            Class::Prop => m.prop = 0.04 + th * 0.06,
        }
        m.wind = ((v / 150.0).powi(2) * 0.05).min(0.12);
        if s.on_ground && v > 0.5 {
            m.rumble = (v / 30.0).min(1.0) * if sim.surf.paved() { 0.07 } else { 0.12 };
        }
        (m.warn, m.warn_hz, m.warn_beep) = match (warn, s.ac.class) {
            ("STALL", Class::Prop) => (0.05, 1250.0, 0.0),
            ("STALL", Class::Jet) => (0.05, 800.0, 5.0),
            ("OVERSPEED", _) => (0.04, 1600.0, 8.0),
            _ => (0.0, 1000.0, 0.0),
        };
        m
    }
}

/// The settings, shared between the game (writer) and the audio thread (reader).
pub struct Shared([AtomicU32; N]);

impl Default for Shared {
    fn default() -> Self {
        Self(std::array::from_fn(|_| AtomicU32::new(0)))
    }
}

impl Shared {
    fn store(&self, m: Mix) {
        for (a, x) in self.0.iter().zip(m.to_array()) {
            a.store(x.to_bits(), Ordering::Relaxed);
        }
    }
    fn load(&self) -> [f32; N] {
        std::array::from_fn(|i| f32::from_bits(self.0[i].load(Ordering::Relaxed)))
    }
}

/// Two one-pole low-passes in a row. `band` scales the output back to the input's loudness, so filtered noise
/// is as loud at any cut-off and its gain alone sets the level.
#[derive(Default)]
struct Lp2([f32; 2]);

impl Lp2 {
    fn run(&mut self, x: f32, hz: f32) -> f32 {
        let a = Self::coef(hz);
        self.0[0] += a * (x - self.0[0]);
        self.0[1] += a * (self.0[0] - self.0[1]);
        self.0[1]
    }

    fn band(&mut self, x: f32, hz: f32) -> f32 {
        // white-noise power through two poles at p = 1 - a: a^4 (1 + p^2) / (1 - p^2)^3
        let a = Self::coef(hz);
        let p = 1.0 - a;
        let power = a.powi(4) * (1.0 + p * p) / (1.0 - p * p).powi(3);
        self.run(x, hz) / power.sqrt()
    }

    fn coef(hz: f32) -> f32 {
        1.0 - (-TAU * hz.clamp(1.0, RATE as f32 / 4.0) / RATE as f32).exp()
    }
}

/// The synthesizer: one sample at a time, easing toward the target settings.
pub struct Voice {
    cur: [f32; N],
    k: [f32; N],
    seed: u32,
    roar: Lp2,
    burner: Lp2,
    prop: Lp2,
    wind: Lp2,
    rumble: Lp2,
    whine_ph: f32,
    prop_ph: f32,
    warn_ph: f32,
    beep_ph: f32,
}

impl Default for Voice {
    fn default() -> Self {
        Self {
            cur: [0.0; N],
            k: TAU_S.map(|t| if t > 0.0 { 1.0 - (-1.0 / (t * RATE as f32)).exp() } else { 1.0 }),
            seed: 0x9e37_79b9,
            roar: Lp2::default(),
            burner: Lp2::default(),
            prop: Lp2::default(),
            wind: Lp2::default(),
            rumble: Lp2::default(),
            whine_ph: 0.0,
            prop_ph: 0.0,
            warn_ph: 0.0,
            beep_ph: 0.0,
        }
    }
}

impl Voice {
    fn noise(&mut self) -> f32 {
        // xorshift32
        let mut x = self.seed;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.seed = x;
        x as f32 / u32::MAX as f32 * 2.0 - 1.0
    }

    pub fn sample(&mut self, target: &[f32; N]) -> f32 {
        for i in 0..N {
            self.cur[i] += (target[i] - self.cur[i]) * self.k[i];
        }
        let m = Mix::from_array(self.cur);
        let dt = 1.0 / RATE as f32;
        let step = |ph: &mut f32, hz: f32| {
            *ph = (*ph + hz * dt).fract();
            *ph
        };
        let n = self.noise();

        let mut out = self.roar.band(n, m.roar_hz) * m.roar;
        out += self.burner.band(n, 140.0) * m.burner;
        out += self.wind.band(n, m.wind_hz) * m.wind;
        out += self.rumble.band(n, 90.0) * m.rumble;
        out += (step(&mut self.whine_ph, m.whine_hz) * TAU).sin() * m.whine;

        // the prop: a sawtooth at the firing rate plus a half-order square for the uneven beat, muffled
        if m.prop > 0.0001 {
            let p = step(&mut self.prop_ph, m.prop_hz * 0.5);
            let fire = (p * 2.0).fract() * 2.0 - 1.0;
            let beat = if p < 0.5 { 1.0 } else { -1.0 };
            out += self.prop.run(fire * 0.7 + beat * 0.3 + n * 0.15, 900.0) * m.prop * 3.0;
        }

        if m.warn > 0.0001 {
            let w = (step(&mut self.warn_ph, m.warn_hz) * TAU).sin();
            let gate = if m.warn_beep > 0.0 { if step(&mut self.beep_ph, m.warn_beep) < 0.5 { 1.0 } else { 0.0 } } else { 1.0 };
            out += (w + (w * 3.0).sin() * 0.3) * gate * m.warn;
        }
        out.clamp(-1.0, 1.0)
    }
}

/// The synth as a Bevy audio source: it plays forever, reading its settings from `Shared`.
#[derive(Asset, TypePath)]
pub struct EngineSound {
    shared: Arc<Shared>,
}

pub struct EngineDecoder {
    voice: Voice,
    shared: Arc<Shared>,
    target: [f32; N],
    n: u32,
}

impl Iterator for EngineDecoder {
    type Item = Sample;

    fn next(&mut self) -> Option<Sample> {
        if self.n % 64 == 0 {
            self.target = self.shared.load();
        }
        self.n = self.n.wrapping_add(1);
        Some(self.voice.sample(&self.target) as Sample)
    }
}

impl Source for EngineDecoder {
    fn current_span_len(&self) -> Option<usize> {
        None
    }
    fn channels(&self) -> ChannelCount {
        ChannelCount::new(1).unwrap()
    }
    fn sample_rate(&self) -> SampleRate {
        SampleRate::new(RATE).unwrap()
    }
    fn total_duration(&self) -> Option<Duration> {
        None
    }
}

impl Decodable for EngineSound {
    type Decoder = EngineDecoder;

    fn decoder(&self) -> EngineDecoder {
        EngineDecoder { voice: Voice::default(), shared: self.shared.clone(), target: [0.0; N], n: 0 }
    }
}

/// What the one-off sounds are triggered from: the player's aircraft and the radio log, sampled each frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Snap {
    pub time: f64,
    pub crashed: bool,
    pub on_ground: bool,
    /// Vertical speed, m/s (the last airborne frame's is the touchdown sink rate).
    pub vs: f64,
    pub gear: f64,
    pub flap_sel: usize,
    /// The last radio call heard: its time and length, enough to tell one from the next.
    pub radio: Option<(f64, usize)>,
}

impl Snap {
    pub fn of(game: &Game, sim: &Sim) -> Self {
        let s = &sim.fs;
        Self {
            time: sim.time,
            crashed: sim.crashed,
            on_ground: s.on_ground,
            vs: s.vs,
            gear: s.gear_pos,
            flap_sel: s.flap_sel,
            radio: game.log.iter().rev().find(|m| !m.me).map(|m| (m.t, m.msg.len())),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Cue {
    /// Tyres meeting the runway, at this volume (firmer is louder).
    Chirp(f32),
    Clunk,
    Flap,
    Crash,
    Radio,
}

/// The one-off sounds between two frames. A restart (the flight clock going back) is silent.
pub fn cues(prev: &Snap, now: &Snap) -> Vec<Cue> {
    let mut out = vec![];
    if now.time < prev.time {
        return out;
    }
    if now.crashed && !prev.crashed {
        out.push(Cue::Crash);
        return out;
    }
    if now.on_ground && !prev.on_ground && !now.crashed {
        let fpm = (-prev.vs * 196.85).max(0.0) as f32;
        out.push(Cue::Chirp((0.3 + fpm / 800.0).min(1.0)));
    }
    let moving = prev.gear > 0.0 && prev.gear < 1.0;
    if moving && (now.gear == 0.0 || now.gear == 1.0) {
        out.push(Cue::Clunk);
    }
    if now.flap_sel != prev.flap_sel {
        out.push(Cue::Flap);
    }
    if now.radio.is_some() && now.radio != prev.radio {
        out.push(Cue::Radio);
    }
    out
}

#[derive(Resource)]
struct Feed(Arc<Shared>);

#[derive(Resource)]
struct Clips {
    chirp: Handle<AudioSource>,
    clunk: Handle<AudioSource>,
    flap: Handle<AudioSource>,
    crash: Handle<AudioSource>,
    radio: Handle<AudioSource>,
}

pub struct SoundPlugin;

impl Plugin for SoundPlugin {
    fn build(&self, app: &mut App) {
        app.add_audio_source::<EngineSound>()
            .add_systems(Startup, setup)
            .add_systems(Update, play.after(Frame::Follow));
    }
}

fn setup(mut commands: Commands, mut synths: ResMut<Assets<EngineSound>>, assets: Res<AssetServer>) {
    let shared = Arc::new(Shared::default());
    commands.spawn(AudioPlayer(synths.add(EngineSound { shared: shared.clone() })));
    commands.insert_resource(Feed(shared));
    commands.insert_resource(Clips {
        chirp: assets.load("sounds/chirp.wav"),
        clunk: assets.load("sounds/clunk.wav"),
        flap: assets.load("sounds/flap.wav"),
        crash: assets.load("sounds/crash.wav"),
        radio: assets.load("sounds/radio.wav"),
    });
}

fn play(mut commands: Commands, game: Res<Game>, sim: Res<Sim>, cache: Res<TileCache>, feed: Res<Feed>, clips: Res<Clips>, mut last: Local<Option<Snap>>) {
    let flying = game.screen == Screen::Flying;
    let (_, word) = game::warning(&game, &sim, &cache);
    feed.0.store(Mix::of(&sim, flying && !game.muted && !sim.crashed, word));

    let now = Snap::of(&game, &sim);
    if let Some(prev) = last.replace(now)
        && flying
        && !game.muted
    {
        for cue in cues(&prev, &now) {
            let (clip, vol) = match cue {
                Cue::Chirp(v) => (&clips.chirp, v),
                Cue::Clunk => (&clips.clunk, 0.6),
                Cue::Flap => (&clips.flap, 0.4),
                Cue::Crash => (&clips.crash, 0.9),
                Cue::Radio => (&clips.radio, 0.35),
            };
            commands.spawn((AudioPlayer::new(clip.clone()), PlaybackSettings::DESPAWN.with_volume(Volume::Linear(vol))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::aircraft::{C172, F16, F18};

    fn render(m: Mix, secs: f32) -> Vec<f32> {
        let mut v = Voice::default();
        let t = m.to_array();
        (0..(secs * RATE as f32) as usize).map(|_| v.sample(&t)).collect()
    }

    fn rms(x: &[f32]) -> f32 {
        (x.iter().map(|s| s * s).sum::<f32>() / x.len() as f32).sqrt()
    }

    /// Upward zero crossings per second of the last half of `x`.
    fn pitch(x: &[f32]) -> f32 {
        let h = &x[x.len() / 2..];
        let ups = h.windows(2).filter(|w| w[0] < 0.0 && w[1] >= 0.0).count();
        ups as f32 / (h.len() as f32 / RATE as f32)
    }

    fn flying(ac: &'static crate::aircraft::Aircraft, throttle: f64, speed: f64) -> Sim {
        Sim::airborne(ac, 37.6, -122.3, 1000.0, 90.0, speed, 0.0, 0.0, throttle)
    }

    #[test]
    fn silence_when_off() {
        for ac in crate::aircraft::ALL {
            let m = Mix::of(&flying(ac, 1.0, 150.0), false, "STALL");
            assert!(render(m, 0.5).iter().all(|&s| s == 0.0), "{}", ac.id);
        }
    }

    #[test]
    fn output_stays_in_range_at_full_everything() {
        let m = Mix { roar: 1.0, roar_hz: 3000.0, whine: 1.0, whine_hz: 2000.0, burner: 1.0, prop: 1.0, prop_hz: 90.0, wind: 1.0, wind_hz: 3000.0, rumble: 1.0, warn: 1.0, warn_hz: 1000.0, warn_beep: 5.0 };
        assert!(render(m, 0.5).iter().all(|s| (-1.0..=1.0).contains(s)));
    }

    #[test]
    fn whine_pitch_follows_throttle() {
        let whine = |th| {
            let mut m = Mix::of(&flying(&F18, th, 0.0), true, "");
            (m.roar, m.burner, m.wind) = (0.0, 0.0, 0.0);
            pitch(&render(m, 4.0))
        };
        let (lo, hi) = (whine(0.1), whine(0.8));
        assert!((lo - 850.0).abs() < 40.0, "idle whine {lo} Hz");
        assert!((hi - 1900.0).abs() < 60.0, "high whine {hi} Hz");
    }

    #[test]
    fn louder_with_throttle_and_burner() {
        // once the voice has settled
        let loud = |ac, th| rms(&render(Mix::of(&flying(ac, th, 150.0), true, ""), 2.0)[RATE as usize..]);
        assert!(loud(&F18, 0.8) > loud(&F18, 0.2) * 1.3);
        assert!(loud(&F16, 1.0) > loud(&F16, 0.89) * 1.1, "burner adds rumble");
        assert!(loud(&C172, 1.0) > loud(&C172, 0.1) * 1.3);
    }

    #[test]
    fn engines_by_class() {
        let jet = Mix::of(&flying(&F18, 0.5, 150.0), true, "");
        assert!(jet.roar > 0.0 && jet.prop == 0.0);
        let prop = Mix::of(&flying(&C172, 0.5, 50.0), true, "");
        assert!(prop.prop > 0.0 && prop.roar == 0.0 && prop.whine == 0.0);
        assert!(prop.prop_hz > 40.0 && prop.prop_hz < 95.0, "{}", prop.prop_hz);
    }

    #[test]
    fn warnings_pick_their_tone() {
        let stall_prop = Mix::of(&flying(&C172, 0.5, 30.0), true, "STALL");
        assert_eq!((stall_prop.warn_hz, stall_prop.warn_beep), (1250.0, 0.0));
        let stall_jet = Mix::of(&flying(&F18, 0.5, 60.0), true, "STALL");
        assert!(stall_jet.warn > 0.0 && stall_jet.warn_beep > 0.0);
        let over = Mix::of(&flying(&F16, 1.0, 300.0), true, "OVERSPEED");
        assert_eq!(over.warn_hz, 1600.0);
        assert_eq!(Mix::of(&flying(&F16, 1.0, 300.0), true, "GEAR").warn, 0.0);
    }

    fn snap() -> Snap {
        Snap { time: 10.0, crashed: false, on_ground: false, vs: -2.0, gear: 1.0, flap_sel: 1, radio: Some((3.0, 40)) }
    }

    #[test]
    fn nothing_happening_is_quiet() {
        let a = snap();
        assert!(cues(&a, &Snap { time: 10.1, ..a }).is_empty());
    }

    #[test]
    fn touchdown_chirps_louder_when_firmer() {
        let a = snap();
        let soft = cues(&a, &Snap { time: 10.1, on_ground: true, ..a });
        let firm = cues(&Snap { vs: -4.0, ..a }, &Snap { time: 10.1, on_ground: true, ..a });
        let (Cue::Chirp(s), Cue::Chirp(f)) = (soft[0], firm[0]) else { panic!("{soft:?} {firm:?}") };
        assert!(f > s, "{f} vs {s}");
    }

    #[test]
    fn gear_clunks_once_when_it_locks() {
        let a = Snap { gear: 0.97, ..snap() };
        assert_eq!(cues(&a, &Snap { time: 10.1, gear: 0.99, ..a }), vec![]);
        assert_eq!(cues(&Snap { gear: 0.99, ..a }, &Snap { time: 10.1, gear: 1.0, ..a }), vec![Cue::Clunk]);
        assert_eq!(cues(&Snap { gear: 1.0, ..a }, &Snap { time: 10.1, gear: 1.0, ..a }), vec![]);
        assert_eq!(cues(&Snap { gear: 0.02, ..a }, &Snap { time: 10.1, gear: 0.0, ..a }), vec![Cue::Clunk]);
    }

    #[test]
    fn flaps_radio_and_crash() {
        let a = snap();
        assert_eq!(cues(&a, &Snap { time: 10.1, flap_sel: 2, ..a }), vec![Cue::Flap]);
        assert_eq!(cues(&a, &Snap { time: 10.1, radio: Some((10.1, 52)), ..a }), vec![Cue::Radio]);
        // a crash on touching down is a crash, not a landing
        assert_eq!(cues(&a, &Snap { time: 10.1, crashed: true, on_ground: true, ..a }), vec![Cue::Crash]);
    }

    #[test]
    fn restart_is_silent() {
        let a = Snap { gear: 0.5, ..snap() };
        assert!(cues(&a, &Snap { time: 0.0, gear: 1.0, on_ground: true, flap_sel: 0, radio: Some((0.0, 70)), ..a }).is_empty());
    }
}
