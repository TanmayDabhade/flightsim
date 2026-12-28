//! Where each frame's time goes, on the HUD's frame-rate line and in the log every few seconds. This Mac's GPU
//! can't time its own passes, so a slow graphics card shows up as waiting: the renderer blocks until the window
//! has a free image to draw into.
//!
//! The game and the renderer run side by side, so the parts overlap; the longest one is the one to fix.

use std::sync::atomic::{AtomicU32, Ordering::Relaxed};
use std::time::Instant;

use bevy::prelude::*;
use bevy::render::view::prepare_windows;
use bevy::render::{Render, RenderApp, RenderSystems};

use crate::game::{Game, Screen};

/// Seconds between log lines.
const EVERY: f32 = 5.0;

/// The renderer's last frame, microseconds: all of it, and the part spent waiting for the window. The renderer
/// lives in another world on another thread, so it leaves its numbers here.
static RENDER_US: AtomicU32 = AtomicU32::new(0);
static WAIT_US: AtomicU32 = AtomicU32::new(0);

/// Milliseconds.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Parts {
    pub frame: f32,
    /// Our systems and the engine's, before drawing.
    pub game: f32,
    /// Preparing and sending the drawing commands, without the wait.
    pub draw: f32,
    /// Waiting for the graphics card or the display.
    pub wait: f32,
}

impl Parts {
    fn each(self, o: Parts, f: impl Fn(f32, f32) -> f32) -> Parts {
        Parts { frame: f(self.frame, o.frame), game: f(self.game, o.game), draw: f(self.draw, o.draw), wait: f(self.wait, o.wait) }
    }
}

#[derive(Resource)]
pub struct Timing {
    /// Smoothed, for the HUD.
    pub now: Parts,
    began: Instant,
    sum: Parts,
    worst: Parts,
    frames: u32,
    since: f32,
}

impl Default for Timing {
    fn default() -> Self {
        Self { now: Parts::default(), began: Instant::now(), sum: Parts::default(), worst: Parts::default(), frames: 0, since: 0.0 }
    }
}

impl Timing {
    fn add(&mut self, p: Parts) {
        self.now = self.now.each(p, |a, b| a + (b - a) * 0.1);
        self.sum = self.sum.each(p, |a, b| a + b);
        self.worst = self.worst.each(p, f32::max);
        self.frames += 1;
        self.since += p.frame / 1000.0;
    }

    /// The average and the worst of each part since the last report, once `EVERY` seconds have gone by.
    fn report(&mut self) -> Option<(Parts, Parts)> {
        if self.since < EVERY {
            return None;
        }
        let n = self.frames as f32;
        let out = (self.sum.each(self.sum, |a, _| a / n), self.worst);
        (self.sum, self.worst, self.frames, self.since) = (Parts::default(), Parts::default(), 0, 0.0);
        Some(out)
    }
}

#[derive(Resource)]
struct RenderClock {
    began: Instant,
    asked: Instant,
    wait: u32,
}

pub struct TimingPlugin;

impl Plugin for TimingPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Timing>().add_systems(First, begin).add_systems(Last, end);
        let Some(render) = app.get_sub_app_mut(RenderApp) else { return };
        let now = Instant::now();
        render.insert_resource(RenderClock { began: now, asked: now, wait: 0 }).add_systems(
            Render,
            (
                (|mut c: ResMut<RenderClock>| c.began = Instant::now()).in_set(RenderSystems::ExtractCommands),
                (|mut c: ResMut<RenderClock>| c.asked = Instant::now()).in_set(RenderSystems::PrepareViews).before(prepare_windows),
                (|mut c: ResMut<RenderClock>| c.wait = micros(c.asked)).in_set(RenderSystems::PrepareViews).after(prepare_windows),
                (|c: Res<RenderClock>| {
                    RENDER_US.store(micros(c.began), Relaxed);
                    WAIT_US.store(c.wait, Relaxed);
                })
                .in_set(RenderSystems::PostCleanup),
            ),
        );
    }
}

fn micros(since: Instant) -> u32 {
    since.elapsed().as_micros().min(u32::MAX as u128) as u32
}

fn begin(mut t: ResMut<Timing>) {
    t.began = Instant::now();
}

fn end(mut t: ResMut<Timing>, time: Res<Time<Real>>, game: Res<Game>) {
    if game.screen != Screen::Flying {
        return;
    }
    let ms = |us: u32| us as f32 / 1000.0;
    let (render, wait) = (ms(RENDER_US.load(Relaxed)), ms(WAIT_US.load(Relaxed)));
    let p = Parts { frame: time.delta_secs() * 1000.0, game: ms(micros(t.began)), draw: (render - wait).max(0.0), wait };
    t.add(p);
    if let Some((avg, worst)) = t.report() {
        info!(
            "frame {:.1} ms: game {:.1}, draw {:.1}, wait {:.1} (worst {:.0}: {:.0}, {:.0}, {:.0})",
            avg.frame, avg.game, avg.draw, avg.wait, worst.frame, worst.game, worst.draw, worst.wait
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reports_the_average_and_the_worst_then_starts_again() {
        let mut t = Timing::default();
        let quick = Parts { frame: 1000.0, game: 4.0, draw: 6.0, wait: 2.0 };
        let slow = Parts { frame: 3000.0, game: 8.0, draw: 2.0, wait: 90.0 };
        t.add(quick);
        t.add(quick);
        assert_eq!(t.report(), None);
        t.add(slow);
        t.add(quick);
        let (avg, worst) = t.report().expect("six seconds have passed");
        assert_eq!(avg, Parts { frame: 1500.0, game: 5.0, draw: 5.0, wait: 24.0 });
        assert_eq!(worst, Parts { frame: 3000.0, game: 8.0, draw: 6.0, wait: 90.0 });
        assert_eq!(t.report(), None);
        assert_eq!(t.frames, 0);
    }
}
