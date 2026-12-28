//! The part of the HUD drawn over the world for flying from behind the jet: a heading tape along the top, and in the
//! air a horizon and pitch ladder, the nose (its bars roll with the wings) and the flight path, the point the jet is
//! really travelling toward. Each stands where that direction is in the chase camera's view, so the flight path mark
//! on the runway means the runway is where you'll arrive. The chase camera keeps the horizon level, so the ladder
//! never tilts.

use bevy::math::DVec3;
use bevy::prelude::*;

use crate::camera::{CameraView, RenderScale, Spectate};
use crate::craft::{Player, Pose};
use crate::game::{Game, Screen};
use crate::geo;
use crate::origin::Frame;
use crate::sim::Sim;
use crate::ui::{text, Fonts, INK, OK, SKY};

/// Degrees between the ladder's rungs, and how far from the nose they show.
const RUNG_STEP: i32 = 10;
const RUNG_REACH: f64 = 22.0;
/// The heading tape: its width, pixels per degree, degrees between ticks, and ticks each side of the middle.
const TAPE_W: f32 = 420.0;
const TAPE_PX: f32 = 6.0;
const TICK_DEG: i32 = 5;
const TICKS: i32 = 9;
const SLOT_W: f32 = 40.0;

#[derive(Component)]
struct MarksRoot;

/// Something that stands at a direction in the world. The node has no size; its children hang around it.
#[derive(Component, Clone, Copy, PartialEq, Debug)]
enum Mark {
    Nose,
    Path,
    /// A ladder rung at this many degrees above the horizon.
    Rung(i32),
}

/// The nose mark's bars, turned with the bank.
#[derive(Component)]
struct NoseBars;

/// A tick of the heading tape, counted from the middle.
#[derive(Component)]
struct Tick(i32);

#[derive(Component)]
struct TickLabel(i32);

pub struct MarksPlugin;

impl Plugin for MarksPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn).add_systems(Update, (marks, tape).in_set(Frame::Place));
    }
}

/// A thin bar at an offset from its parent's corner, edged dark so it reads against bright sky.
fn bar(left: f32, top: f32, w: f32, h: f32, c: Color) -> impl Bundle {
    (
        Node { position_type: PositionType::Absolute, left: Val::Px(left), top: Val::Px(top), width: Val::Px(w), height: Val::Px(h), ..default() },
        BackgroundColor(c),
        Outline::new(Val::Px(1.0), Val::ZERO, Color::srgba(0.0, 0.05, 0.1, 0.4)),
    )
}

fn shadow() -> TextShadow {
    TextShadow { offset: Vec2::splat(1.5), color: Color::srgba(0.0, 0.0, 0.0, 0.7) }
}

fn spawn(mut commands: Commands, fonts: Res<Fonts>) {
    let f = &*fonts;
    let point = || Node { position_type: PositionType::Absolute, width: Val::ZERO, height: Val::ZERO, ..default() };
    commands
        .spawn((MarksRoot, Node { position_type: PositionType::Absolute, width: Val::Percent(100.0), height: Val::Percent(100.0), ..default() }, Visibility::Hidden))
        .with_children(|root| {
            for deg in (-80..=80).step_by(RUNG_STEP as usize) {
                let c = SKY.with_alpha(if deg < 0 { 0.5 } else { 0.85 });
                // the horizon's arms are longer than the rungs'; the gap leaves the jet and the marks clear
                let (gap, arm) = if deg == 0 { (90.0, 150.0) } else { (90.0, 44.0) };
                root.spawn((Mark::Rung(deg), point(), Visibility::Hidden)).with_children(|r| {
                    r.spawn(bar(-gap - arm, -1.0, arm, 2.0, c));
                    r.spawn(bar(gap, -1.0, arm, 2.0, c));
                    if deg != 0 {
                        // the ends point toward the horizon
                        let top = if deg > 0 { 0.0 } else { -8.0 };
                        r.spawn(bar(-gap - arm, top, 2.0, 8.0, c));
                        r.spawn(bar(gap + arm - 2.0, top, 2.0, 8.0, c));
                        r.spawn((text(format!("{}", deg.abs()), f.medium(14.0), c), shadow(), Node { position_type: PositionType::Absolute, left: Val::Px(gap + arm + 8.0), top: Val::Px(-10.0), ..default() }));
                    }
                });
            }
            root.spawn((Mark::Nose, point(), Visibility::Hidden)).with_children(|m| {
                m.spawn((NoseBars, Node { position_type: PositionType::Absolute, left: Val::Px(-34.0), top: Val::Px(-12.0), width: Val::Px(68.0), height: Val::Px(24.0), ..default() }, UiTransform::IDENTITY))
                    .with_children(|b| {
                        b.spawn(bar(0.0, 11.0, 22.0, 2.0, INK));
                        b.spawn(bar(46.0, 11.0, 22.0, 2.0, INK));
                        b.spawn(bar(33.0, 0.0, 2.0, 7.0, INK));
                        b.spawn(bar(32.0, 10.0, 4.0, 4.0, INK));
                    });
            });
            root.spawn((Mark::Path, point(), Visibility::Hidden)).with_children(|m| {
                m.spawn((
                    Node { position_type: PositionType::Absolute, left: Val::Px(-9.0), top: Val::Px(-9.0), width: Val::Px(18.0), height: Val::Px(18.0), border: UiRect::all(Val::Px(2.0)), border_radius: BorderRadius::all(Val::Px(9.0)), ..default() },
                    BorderColor::all(OK),
                ));
                m.spawn(bar(-20.0, -1.0, 11.0, 2.0, OK));
                m.spawn(bar(9.0, -1.0, 11.0, 2.0, OK));
                m.spawn(bar(-1.0, -17.0, 2.0, 8.0, OK));
            });
            root.spawn(Node { position_type: PositionType::Absolute, left: Val::Percent(50.0), top: Val::Px(12.0), width: Val::Px(TAPE_W), height: Val::Px(32.0), margin: UiRect::left(Val::Px(-TAPE_W / 2.0)), overflow: Overflow::clip(), ..default() })
                .with_children(|t| {
                    for i in -TICKS..=TICKS {
                        t.spawn((Tick(i), Node { position_type: PositionType::Absolute, top: Val::ZERO, width: Val::Px(SLOT_W), height: Val::Percent(100.0), flex_direction: FlexDirection::Column, align_items: AlignItems::Center, justify_content: JustifyContent::FlexEnd, ..default() }))
                            .with_children(|s| {
                                s.spawn((TickLabel(i), text("", f.semi(16.0), INK), shadow()));
                                s.spawn((Node { width: Val::Px(2.0), height: Val::Px(7.0), ..default() }, BackgroundColor(INK)));
                            });
                    }
                });
        });
}

/// Where a direction is in the camera's view, in percent of the window from its top left; `None` behind the camera
/// or off the edge.
fn project(view: &CameraView, aspect: f64, dir: DVec3) -> Option<(f64, f64)> {
    let fwd = (view.target - view.ecef).normalize_or_zero();
    let right = fwd.cross(view.up).normalize_or_zero();
    let up = right.cross(fwd);
    let z = dir.dot(fwd);
    if z < 0.05 {
        return None;
    }
    let t = (view.fov_y as f64 / 2.0).tan();
    let (x, y) = (dir.dot(right) / (z * t * aspect), dir.dot(up) / (z * t));
    (x.abs() < 0.96 && y.abs() < 0.96).then_some((50.0 + 50.0 * x, 50.0 - 50.0 * y))
}

#[allow(clippy::type_complexity, clippy::too_many_arguments)]
fn marks(
    game: Res<Game>,
    sim: Res<Sim>,
    view: Res<CameraView>,
    rs: Option<Res<RenderScale>>,
    spectate: Res<Spectate>,
    player: Query<&Pose, With<Player>>,
    mut root: Query<&mut Visibility, (With<MarksRoot>, Without<Mark>)>,
    mut marks: Query<(&Mark, &mut Node, &mut Visibility), Without<MarksRoot>>,
    mut bars: Query<&mut UiTransform, With<NoseBars>>,
) {
    for mut v in &mut root {
        v.set_if_neq(if game.screen == Screen::Menu { Visibility::Hidden } else { Visibility::Visible });
    }
    let show = game.screen == Screen::Flying && !sim.fs.on_ground && !sim.crashed && spectate.0.is_none();
    let aspect = rs.map_or(1.6, |r| r.size.x as f64 / r.size.y.max(1) as f64);
    let g = sim.geo();
    let (e, n, u) = geo::enu(g.lat, g.lon);
    let hdg = sim.heading_deg().to_radians();
    let ahead = e * hdg.sin() + n * hdg.cos();
    let nose = player.iter().next().map_or(sim.q, |p| p.q) * DVec3::NEG_Z;
    let pitch = nose.dot(u).clamp(-1.0, 1.0).asin().to_degrees();
    for (mark, mut node, mut vis) in &mut marks {
        let dir = match *mark {
            Mark::Nose => Some(nose),
            Mark::Path => sim.v.try_normalize(),
            Mark::Rung(deg) => {
                let p = (deg as f64).to_radians();
                (deg == 0 || (deg as f64 - pitch).abs() < RUNG_REACH).then(|| ahead * p.cos() + u * p.sin())
            }
        };
        let at = dir.filter(|_| show).and_then(|d| project(&view, aspect, d));
        vis.set_if_neq(if at.is_some() { Visibility::Inherited } else { Visibility::Hidden });
        if let Some((x, y)) = at {
            let (left, top) = (Val::Percent(x as f32), Val::Percent(y as f32));
            if node.left != left || node.top != top {
                node.left = left;
                node.top = top;
            }
        }
    }
    for mut t in &mut bars {
        t.set_if_neq(UiTransform::from_rotation(Rot2::radians(sim.fs.roll as f32)));
    }
}

/// The heading a tick stands for (0..359), and how far right of the tape's middle it is, in degrees.
fn tick(hdg: f64, i: i32) -> (i32, f64) {
    let deg = ((hdg / TICK_DEG as f64).round() as i32 + i) * TICK_DEG;
    (deg.rem_euclid(360), deg as f64 - hdg)
}

/// What the tape says at a heading: the compass points by letter, the other tens in two digits, nothing between.
fn tick_label(deg: i32) -> String {
    match deg {
        0 => "N".into(),
        90 => "E".into(),
        180 => "S".into(),
        270 => "W".into(),
        d if d % 10 == 0 => format!("{:02}", d / 10),
        _ => String::new(),
    }
}

fn tape(game: Res<Game>, sim: Res<Sim>, mut ticks: Query<(&Tick, &mut Node)>, mut labels: Query<(&TickLabel, &mut Text)>) {
    if game.screen == Screen::Menu {
        return;
    }
    let hdg = sim.heading_deg();
    for (t, mut node) in &mut ticks {
        let left = Val::Px((TAPE_W - SLOT_W) / 2.0 + tick(hdg, t.0).1 as f32 * TAPE_PX);
        if node.left != left {
            node.left = left;
        }
    }
    for (l, mut t) in &mut labels {
        let s = tick_label(tick(hdg, l.0).0);
        if t.0 != s {
            t.0 = s;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A camera at a point on the ground looking north, 60 degrees tall.
    fn looking_north() -> (CameraView, DVec3, DVec3, DVec3) {
        let (e, n, u) = geo::enu(0.3, -150.5);
        let at = geo::to_ecef(0.3, -150.5, 100.0);
        (CameraView { ecef: at, target: at + n * 20.0, up: u, fov_y: 60f32.to_radians(), height_px: 900.0 }, e, n, u)
    }

    #[test]
    fn directions_land_where_the_camera_sees_them() {
        let (v, e, n, u) = looking_north();
        let near = |a: Option<(f64, f64)>, x: f64, y: f64| a.is_some_and(|a| (a.0 - x).abs() < 1e-3 && (a.1 - y).abs() < 1e-3);
        assert!(near(project(&v, 1.6, n), 50.0, 50.0));
        let (s, c) = 15f64.to_radians().sin_cos();
        let off = 50.0 * 15f64.to_radians().tan() / 30f64.to_radians().tan();
        assert!(near(project(&v, 1.6, n * c + u * s), 50.0, 50.0 - off), "up is up");
        assert!(near(project(&v, 1.6, n * c + e * s), 50.0 + off / 1.6, 50.0), "east is right");
        assert_eq!(project(&v, 1.6, -n), None, "behind");
        assert_eq!(project(&v, 1.6, u), None, "off the top");
    }

    #[test]
    fn the_tape_wraps_through_north() {
        assert_eq!(tick(358.0, 0), (0, 2.0));
        assert_eq!(tick(358.0, 2), (10, 12.0));
        assert_eq!(tick(2.0, -1), (355, -7.0));
        assert_eq!(tick_label(0), "N");
        assert_eq!(tick_label(30), "03");
        assert_eq!(tick_label(35), "");
    }

    #[test]
    fn ticks_reach_past_both_ends_of_the_tape() {
        assert!((TICKS * TICK_DEG) as f32 * TAPE_PX - TICK_DEG as f32 * TAPE_PX / 2.0 >= (TAPE_W + SLOT_W) / 2.0);
    }
}
