//! The single-seat twin-tail carrier fighter, ported from src/jet.js: nose toward -Z, wheels touching y = -1.6.
//! Control surfaces sit on hinge pivots; gear, hook, flames and lights animate. Any number can be spawned with
//! `spawn_jet`: each follows its own `Pose` and `Anim` (craft.rs), and they share meshes and materials.
//! The light aircraft get their own high-wing model (`spawn_prop`); the F-16C and F/A-18F their authored assets
//! (authored.rs, viper.rs, super_hornet.rs). `spawn_craft` picks by `Look`, and our own aircraft's model is swapped when the type changes.

use std::f32::consts::{FRAC_PI_2, PI};

use bevy::light::NotShadowCaster;
use bevy::prelude::*;

use crate::geom::{airfoil_surface, cone_z, hemisphere, loft, prism, section, station_at, tube, MeshBuf, Station};
use crate::craft::{Anim, Player, Pose};
use crate::origin::{Frame, RenderOrigin};
use crate::aircraft::{self, Aircraft, Class};
use crate::sim::Sim;
use crate::authored::{spawn_authored, Scenes};
use crate::super_hornet::SUPER_HORNET;
use crate::viper::VIPER;

/// Fuselage stations: z, half-width, top, bottom, centre y, superellipse exponent.
const FUS: [[f32; 6]; 15] = [
    [-8.25, 0.02, 0.02, 0.02, 0.04, 2.0],
    [-7.9, 0.13, 0.12, 0.11, 0.04, 2.0],
    [-7.3, 0.27, 0.25, 0.22, 0.05, 2.1],
    [-6.5, 0.42, 0.39, 0.33, 0.06, 2.2],
    [-5.6, 0.56, 0.52, 0.42, 0.07, 2.4],
    [-4.7, 0.66, 0.62, 0.5, 0.08, 2.6],
    [-3.6, 0.75, 0.69, 0.56, 0.09, 2.8],
    [-2.4, 0.84, 0.72, 0.62, 0.08, 3.0],
    [-1.0, 0.93, 0.71, 0.67, 0.05, 3.2],
    [0.8, 0.99, 0.68, 0.69, 0.02, 3.4],
    [2.6, 1.01, 0.64, 0.66, 0.0, 3.4],
    [4.4, 1.01, 0.58, 0.6, 0.0, 3.4],
    [6.2, 0.99, 0.52, 0.52, 0.0, 3.2],
    [7.4, 0.97, 0.48, 0.47, 0.0, 3.0],
    [8.1, 0.95, 0.46, 0.45, 0.0, 3.0],
];

#[derive(Component)]
pub(crate) struct JetRoot;

/// The aircraft (its `JetRoot`) a moving part belongs to.
#[derive(Component, Clone, Copy)]
pub(crate) struct PartOf(pub(crate) Entity);

#[derive(Component, Clone, Copy)]
pub(crate) enum Part {
    Stab(f32),
    Aileron(f32),
    Flap,
    Rudder,
    Hook,
    Gear,
    Flame { core: bool },
    /// The `k`th shock diamond in the afterburner plume of a nozzle of radius `r`.
    Diamond { k: u8, r: f32 },
    Strobe,
    /// A propeller, turning about the aircraft's Z axis faster with more throttle.
    Prop,
}

/// Which model an aircraft is drawn with.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Look {
    /// The twin-tail carrier fighter built here.
    Hornet,
    /// The F-16C asset (viper.rs).
    Viper,
    /// The F/A-18F asset (super_hornet.rs).
    SuperHornet,
    /// The high-wing light aircraft built here.
    Light,
}

impl Look {
    pub fn of(ac: &Aircraft) -> Self {
        match ac.class {
            Class::Prop => Look::Light,
            Class::Jet if ac.id == aircraft::F16.id => Look::Viper,
            Class::Jet if ac.id == aircraft::F18F.id => Look::SuperHornet,
            Class::Jet => Look::Hornet,
        }
    }
}

/// Which model an aircraft root carries, so a change of type can swap it.
#[derive(Component, Clone, Copy, PartialEq, Eq, Debug)]
pub struct Model(pub Look);

/// A pivot's rest rotation; animation rotates about its local X (the hinge line).
#[derive(Component)]
struct Hinge(Quat);

/// Each aircraft's own exhaust materials: their glow follows its throttle.
#[derive(Component, Clone, Default)]
pub(crate) struct Glow {
    /// The nozzle's inside, glowing with heat.
    pub(crate) burner: Handle<StandardMaterial>,
    pub(crate) flame_outer: Handle<StandardMaterial>,
    pub(crate) flame_core: Handle<StandardMaterial>,
    /// The afterburner's shock diamonds.
    pub(crate) diamond: Handle<StandardMaterial>,
    /// The thrust and afterburner the materials were last set for.
    pub(crate) shown: Option<(f32, f32)>,
}

/// A new aircraft's own exhaust materials.
pub(crate) fn exhaust_mats(mats: &mut Assets<StandardMaterial>) -> Glow {
    let burner = mats.add(StandardMaterial { base_color: hex(0x2a2522), perceptual_roughness: 0.5, metallic: 0.7, ..default() });
    let mut glow = |c: LinearRgba| mats.add(StandardMaterial { base_color: c.into(), unlit: true, alpha_mode: AlphaMode::Add, double_sided: true, cull_mode: None, ..default() });
    let flame_outer = glow(LinearRgba::new(4.0, 1.2, 0.3, 0.5));
    let flame_core = glow(LinearRgba::new(1.6, 2.4, 4.0, 0.7));
    let diamond = glow(LinearRgba::new(6.0, 3.6, 2.4, 0.0));
    Glow { burner, flame_outer, flame_core, diamond, shown: None }
}

/// Shock diamonds per plume.
const DIAMONDS: u8 = 4;

/// The flame out of one nozzle of radius `r`, under `parent` (at the nozzle's exit, pointing aft along +Z): the
/// outer flame and its core, which stretch with thrust, and the afterburner's shock diamonds.
pub(crate) fn spawn_flame(commands: &mut Commands, meshes: &mut Assets<Mesh>, parent: Entity, root: Entity, r: f32, glow: &Glow) {
    for (radius, core, m) in [(r, false, &glow.flame_outer), (r * 0.63, true, &glow.flame_core)] {
        commands.spawn((Mesh3d(meshes.add(cone_z(radius, 1.0, 20).into_mesh())), MeshMaterial3d(m.clone()), Transform::default(), ChildOf(parent), Part::Flame { core }, PartOf(root), NotShadowCaster));
    }
    let blob = meshes.add(Sphere::new(1.0).mesh().uv(12, 8));
    for k in 0..DIAMONDS {
        commands.spawn((Mesh3d(blob.clone()), MeshMaterial3d(glow.diamond.clone()), Transform::default(), Visibility::Hidden, ChildOf(parent), Part::Diamond { k, r }, PartOf(root), NotShadowCaster));
    }
}

impl Glow {
    /// Whether the materials need changing for this thrust and afterburner. Touching a material makes the
    /// renderer re-upload it, so only do it when the glow actually changes.
    fn stale(&mut self, th: f32, ab: f32) -> bool {
        let stale = self.shown != Some((th, ab));
        self.shown = Some((th, ab));
        stale
    }
}

/// The materials every copy of the model shares.
#[derive(Clone)]
struct Mats {
    skin: Handle<StandardMaterial>,
    skin_flat: Handle<StandardMaterial>,
    dark: Handle<StandardMaterial>,
    intake: Handle<StandardMaterial>,
    metal: Handle<StandardMaterial>,
    tyre: Handle<StandardMaterial>,
    hub: Handle<StandardMaterial>,
    strut_m: Handle<StandardMaterial>,
    white: Handle<StandardMaterial>,
    frame: Handle<StandardMaterial>,
    pit: Handle<StandardMaterial>,
    helmet: Handle<StandardMaterial>,
    visor: Handle<StandardMaterial>,
    suit: Handle<StandardMaterial>,
    radome: Handle<StandardMaterial>,
    yellow: Handle<StandardMaterial>,
    glass: Handle<StandardMaterial>,
    nav_red: Handle<StandardMaterial>,
    nav_green: Handle<StandardMaterial>,
    nav_white: Handle<StandardMaterial>,
}

/// Shared materials, and the meshes in the order the builder makes them: the first `spawn_jet` fills `meshes`
/// and later ones reuse them by position.
#[derive(Resource)]
pub struct JetKit {
    mats: Mats,
    meshes: Vec<Handle<Mesh>>,
    /// The light aircraft's meshes, shared the same way.
    prop_meshes: Vec<Handle<Mesh>>,
    /// The authored assets, once `spawn_player` has asked for them.
    viper: Scenes,
    super_hornet: Scenes,
}

impl JetKit {
    pub fn new(mats: &mut Assets<StandardMaterial>) -> Self {
        let mut mat = |c: u32, rough: f32, metal: f32| {
            mats.add(StandardMaterial {
                base_color: hex(c),
                perceptual_roughness: rough,
                metallic: metal,
                double_sided: true,
                cull_mode: None,
                ..default()
            })
        };
        let skin_flat = mat(0x98a1a9, 0.55, 0.2);
        let dark = mat(0x1c1e21, 0.7, 0.2);
        let intake = mat(0x2a2d31, 0.8, 0.0);
        let metal = mat(0x5e5852, 0.38, 0.85);
        let tyre = mat(0x1b1b1b, 0.9, 0.0);
        let hub = mat(0xd8d8d4, 0.4, 0.6);
        let strut_m = mat(0xe6e6e2, 0.35, 0.7);
        let white = mat(0xf2f2ee, 0.4, 0.1);
        let frame = mat(0x7c858c, 0.5, 0.3);
        let pit = mat(0x25292d, 0.85, 0.0);
        let helmet = mat(0xe9e7de, 0.35, 0.0);
        let visor = mat(0x1a1508, 0.05, 0.9);
        let suit = mat(0x5a6048, 0.9, 0.0);
        let radome = mat(0x8d949a, 0.45, 0.1);
        let yellow = mat(0xe8c33a, 0.6, 0.0);
        let skin = mats.add(StandardMaterial { base_color: Color::WHITE, perceptual_roughness: 0.55, metallic: 0.2, double_sided: true, cull_mode: None, ..default() });
        let glass = mats.add(StandardMaterial {
            base_color: hex(0x2a3a44).with_alpha(0.32),
            perceptual_roughness: 0.04,
            metallic: 0.6,
            alpha_mode: AlphaMode::Blend,
            double_sided: true,
            cull_mode: None,
            ..default()
        });
        let mut bulb = |c: LinearRgba| mats.add(StandardMaterial { base_color: c.into(), unlit: true, ..default() });
        let nav_red = bulb(LinearRgba::rgb(30.0, 1.0, 0.5));
        let nav_green = bulb(LinearRgba::rgb(0.5, 30.0, 3.0));
        let nav_white = bulb(LinearRgba::rgb(40.0, 40.0, 40.0));
        let mats = Mats {
            skin, skin_flat, dark, intake, metal, tyre, hub, strut_m, white, frame, pit, helmet, visor, suit, radome, yellow, glass,
            nav_red, nav_green, nav_white,
        };
        Self { mats, meshes: vec![], prop_meshes: vec![], viper: Scenes::default(), super_hornet: Scenes::default() }
    }
}

pub struct JetPlugin;

impl Plugin for JetPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Startup, spawn_player).add_systems(Update, swap_player.before(Frame::Follow)).add_systems(Update, (place, animate).in_set(Frame::Place));
    }
}

fn spawn_player(mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>, assets: Res<AssetServer>, sim: Res<Sim>) {
    let mut kit = JetKit::new(&mut mats);
    kit.viper = Scenes::load(&assets, &VIPER);
    kit.super_hornet = Scenes::load(&assets, &SUPER_HORNET);
    let (pos, q) = sim.pose(1.0);
    let e = spawn_craft(&mut commands, &mut meshes, &mut mats, &mut kit, Look::of(sim.fs.ac), Pose { pos, q }, Anim::from_sim(&sim));
    commands.entity(e).insert(Player);
    commands.insert_resource(kit);
}

/// An aircraft drawn with `look`.
#[allow(clippy::too_many_arguments)]
pub fn spawn_craft(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, kit: &mut JetKit, look: Look, pose: Pose, anim: Anim) -> Entity {
    let e = match look {
        Look::Hornet => spawn_jet(commands, meshes, mats, kit, pose, anim),
        Look::Viper => spawn_authored(commands, meshes, mats, &VIPER, &kit.viper, pose, anim),
        Look::SuperHornet => spawn_authored(commands, meshes, mats, &SUPER_HORNET, &kit.super_hornet, pose, anim),
        Look::Light => spawn_prop(commands, meshes, mats, kit, pose, anim),
    };
    commands.entity(e).insert(Model(look));
    if let Some(p) = crate::fx::FxPoints::of(look) {
        commands.entity(e).insert(p);
    }
    e
}

/// A different type chosen: swap our aircraft's model.
fn swap_player(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    kit: Option<ResMut<JetKit>>,
    sim: Res<Sim>,
    player: Query<(Entity, &Model), With<Player>>,
) {
    let Some(mut kit) = kit else { return };
    let want = Look::of(sim.fs.ac);
    for (e, m) in &player {
        if m.0 != want {
            commands.entity(e).despawn();
            let (pos, q) = sim.pose(1.0);
            let n = spawn_craft(&mut commands, &mut meshes, &mut mats, &mut kit, want, Pose { pos, q }, Anim::from_sim(&sim));
            commands.entity(n).insert(Player);
        }
    }
}

/// A high-wing single-engine light aircraft (a generic trainer): nose toward -Z, wheels touching y = -1.6 like
/// the jet, fixed tricycle gear, wing struts, a two-blade propeller, and the same moving surfaces.
pub fn spawn_prop(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, kit: &mut JetKit, pose: Pose, anim: Anim) -> Entity {
    let Mats { white, dark, tyre, hub, strut_m, glass, nav_red, nav_green, nav_white, metal, .. } = kit.mats.clone();
    // a prop has no flame, so it needs no exhaust materials
    let stripe = mats.add(StandardMaterial { base_color: hex(0x1f4e8c), perceptual_roughness: 0.5, double_sided: true, cull_mode: None, ..default() });
    let root = commands
        .spawn((
            JetRoot,
            pose,
            anim,
            Glow::default(),
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    let mut b = Builder { commands, meshes, shared: &mut kit.prop_meshes, next: 0, root };

    /* fuselage: cowling, cabin, tapering tail cone */
    const PFUS: [[f32; 6]; 10] = [
        [-3.9, 0.08, 0.08, 0.08, -0.35, 2.0],
        [-3.7, 0.38, 0.36, 0.38, -0.35, 2.4],
        [-3.2, 0.5, 0.48, 0.52, -0.32, 2.8],
        [-2.4, 0.56, 0.62, 0.6, -0.28, 3.2],
        [-1.6, 0.6, 1.0, 0.62, -0.25, 3.5],
        [-0.4, 0.6, 1.03, 0.62, -0.25, 3.5],
        [0.6, 0.55, 0.88, 0.58, -0.25, 3.2],
        [1.8, 0.36, 0.58, 0.42, -0.15, 2.8],
        [3.2, 0.18, 0.36, 0.22, 0.0, 2.4],
        [4.3, 0.07, 0.24, 0.1, 0.1, 2.2],
    ];
    b.buf(root, loft(&PFUS.map(|[z, w, t, bb, yc, n]| section(z, w, t, bb, yc, n, 32)), true, true), &white);
    // cabin glazing: a slightly larger shell over the upper cabin
    let glaze: Vec<Vec<Vec3>> = [[-1.75, 0.5, 0.2], [-1.5, 0.61, 0.62], [-0.5, 0.615, 0.7], [0.5, 0.56, 0.5], [0.9, 0.45, 0.2]]
        .iter()
        .map(|&[z, w, t]| section(z, w, t, 0.01, 0.12, 3.0, 28).into_iter().filter(|p| p.y >= 0.12).collect::<Vec<_>>())
        .collect();
    let n = glaze.iter().map(|r| r.len()).min().unwrap_or(0);
    if n > 3 {
        let glaze: Vec<Vec<Vec3>> = glaze.into_iter().map(|r| r[..n].to_vec()).collect();
        b.buf(root, loft(&glaze, false, false), &glass);
    }
    // a stripe down each side
    for s in [-1.0f32, 1.0] {
        b.put(root, Cuboid::new(0.01, 0.12, 4.6).into(), &stripe, Transform::from_xyz(s * 0.57, -0.42, 0.3));
    }

    /* high wing with a touch of dihedral, flaps inboard and ailerons outboard */
    let wing_y = 0.8;
    let wing_map = |side: f32| move |s: f32, z: f32, t: f32| Vec3::new(side * s, wing_y + s * 0.03 + t, z);
    let (wa, wb, wf) = (Station { s: 0.0, le: -1.55, chord: 1.55 }, Station { s: 2.6, le: -1.55, chord: 1.55 }, Station { s: 5.5, le: -1.42, chord: 1.15 });
    let lerp_st = |a: Station, b2: Station, t: f32, s: f32| Station { s, le: a.le + (b2.le - a.le) * t, chord: a.chord + (b2.chord - a.chord) * t };
    let wing_at = |s: f32| if s <= wb.s { lerp_st(wa, wb, (s - wa.s) / (wb.s - wa.s), s) } else { lerp_st(wb, wf, (s - wb.s) / (wf.s - wb.s), s) };
    let (ail_s1, ail_s2, ail_c) = (3.1, 5.2, 0.36);
    let (flap_s1, flap_s2, flap_c) = (0.65, 2.9, 0.42);
    let cut = |s: f32, c: f32| { let w = wing_at(s); Station { s, le: w.le, chord: w.chord - c } };
    let wing_st = [
        wa, wing_at(flap_s1 - 0.01), cut(flap_s1, flap_c), cut(wb.s, flap_c), cut(flap_s2, flap_c), wing_at(flap_s2 + 0.01),
        wing_at(ail_s1 - 0.01), cut(ail_s1, ail_c), cut(ail_s2, ail_c), wing_at(ail_s2 + 0.01), wf,
    ];
    let surface = |s1: f32, s2: f32, c: f32| -> [Station; 2] {
        [s1 + 0.005, s2 - 0.005].map(|s| { let w = wing_at(s); Station { s, le: w.le + w.chord - c + 0.02, chord: c - 0.02 } })
    };
    for side in [-1.0f32, 1.0] {
        let map = wing_map(side);
        b.buf(root, airfoil_surface(&wing_st, 0.12, map), &white);
        let st = surface(ail_s1, ail_s2, ail_c);
        b.hinged(root, airfoil_surface(&st, 0.12, map), map(st[0].s, st[0].le, 0.0), map(st[1].s, st[1].le, 0.0), &white, false, Part::Aileron(side));
        let st = surface(flap_s1, flap_s2, flap_c);
        b.hinged(root, airfoil_surface(&st, 0.12, map), map(st[0].s, st[0].le, 0.0), map(st[1].s, st[1].le, 0.0), &white, false, Part::Flap);
        // the strut from the lower fuselage to under the wing
        b.strut(root, Vec3::new(side * 0.5, -0.82, -0.95), Vec3::new(side * 2.7, wing_y + 2.7 * 0.03 - 0.06, -0.95), 0.04, &strut_m);
    }

    /* tail: stabiliser with an elevator, fin with a rudder */
    let stab_map = |side: f32| move |s: f32, z: f32, t: f32| Vec3::new(side * s, 0.12 + t, z);
    let (sa, sf) = (Station { s: 0.0, le: 3.2, chord: 1.0 }, Station { s: 1.75, le: 3.45, chord: 0.65 });
    let stab_at = |s: f32| lerp_st(sa, sf, s / sf.s, s);
    let elev_c = 0.36;
    for side in [-1.0f32, 1.0] {
        let map = stab_map(side);
        let fixed = [0.0, 0.85, 1.75].map(|s| { let w = stab_at(s); Station { s, le: w.le, chord: w.chord - elev_c } });
        b.buf(root, airfoil_surface(&fixed, 0.1, map), &white);
        let st = [0.05, 1.7].map(|s| { let w = stab_at(s); Station { s, le: w.le + w.chord - elev_c + 0.02, chord: elev_c - 0.02 } });
        b.hinged(root, airfoil_surface(&st, 0.1, map), map(st[0].s, st[0].le, 0.0), map(st[1].s, st[1].le, 0.0), &white, false, Part::Stab(0.0));
    }
    let fin_map = |s: f32, z: f32, t: f32| Vec3::new(t, 0.2 + s, z);
    let (fa, ff) = (Station { s: 0.0, le: 2.75, chord: 1.5 }, Station { s: 1.45, le: 3.75, chord: 0.7 });
    let fin_at = |s: f32| lerp_st(fa, ff, s / ff.s, s);
    let rud_c = 0.4;
    let fixed = [0.0, 0.7, 1.45].map(|s| { let w = fin_at(s); Station { s, le: w.le, chord: w.chord - rud_c } });
    b.buf(root, airfoil_surface(&fixed, 0.1, fin_map), &white);
    let st = [0.02, 1.43].map(|s| { let w = fin_at(s); Station { s, le: w.le + w.chord - rud_c + 0.02, chord: rud_c - 0.02 } });
    b.hinged(root, airfoil_surface(&st, 0.1, fin_map), fin_map(st[0].s, st[0].le, 0.0), fin_map(st[1].s, st[1].le, 0.0), &stripe, true, Part::Rudder);

    /* fixed tricycle gear: wheels touch y = -1.6 */
    for s in [-1.0f32, 1.0] {
        b.strut(root, Vec3::new(s * 0.45, -0.85, -0.35), Vec3::new(s * 1.15, -1.3, -0.35), 0.05, &strut_m);
        b.wheel(root, Vec3::new(s * 1.2, -1.3, -0.35), 0.3, 0.16, &tyre, &hub);
    }
    b.strut(root, Vec3::new(0.0, -0.75, -3.0), Vec3::new(0.0, -1.32, -3.05), 0.045, &strut_m);
    b.wheel(root, Vec3::new(0.0, -1.32, -3.05), 0.28, 0.13, &tyre, &hub);

    /* propeller: spinner and two blades on a hub that turns */
    let prop = b.commands.spawn((Transform::from_xyz(0.0, -0.35, -3.95), Visibility::default(), ChildOf(root), Hinge(Quat::IDENTITY), Part::Prop, PartOf(root))).id();
    b.put(prop, Sphere::new(0.16).mesh().uv(12, 8), &metal, Transform::from_scale(Vec3::new(1.0, 1.0, 1.6)));
    for s in [-1.0f32, 1.0] {
        b.put(prop, Cuboid::new(0.13, 0.9, 0.035).into(), &dark, Transform::from_xyz(0.0, s * 0.5, -0.02).with_rotation(Quat::from_rotation_y(s * 0.25)));
    }

    /* navigation lights: red left tip, green right tip, white tail */
    for (p, m) in [(Vec3::new(-5.55, wing_y + 0.17, -0.9), &nav_red), (Vec3::new(5.55, wing_y + 0.17, -0.9), &nav_green), (Vec3::new(0.0, 0.3, 4.35), &nav_white)] {
        let e = b.put(root, Sphere::new(0.05).mesh().uv(8, 6), m, Transform::from_translation(p));
        b.commands.entity(e).insert(NotShadowCaster);
    }
    root
}

fn hex(c: u32) -> Color {
    Color::srgb_u8((c >> 16) as u8, (c >> 8) as u8, c as u8)
}

fn lin(c: u32) -> LinearRgba {
    hex(c).to_linear()
}

struct Builder<'a, 'w, 's> {
    commands: &'a mut Commands<'w, 's>,
    meshes: &'a mut Assets<Mesh>,
    shared: &'a mut Vec<Handle<Mesh>>,
    next: usize,
    root: Entity,
}

impl Builder<'_, '_, '_> {
    fn group(&mut self, parent: Entity, t: Transform) -> Entity {
        self.commands.spawn((t, Visibility::default(), ChildOf(parent))).id()
    }
    /// A mesh under `parent`. Copies after the first reuse the first copy's mesh made at this point in the build
    /// (they still compute the geometry, which is cheap next to keeping one set per aircraft on the GPU).
    fn put(&mut self, parent: Entity, mesh: Mesh, mat: &Handle<StandardMaterial>, t: Transform) -> Entity {
        let m = match self.shared.get(self.next).cloned() {
            Some(h) => h,
            None => {
                let h = self.meshes.add(mesh);
                self.shared.push(h.clone());
                h
            }
        };
        self.next += 1;
        self.commands.spawn((Mesh3d(m), MeshMaterial3d(mat.clone()), t, ChildOf(parent))).id()
    }
    fn buf(&mut self, parent: Entity, b: MeshBuf, mat: &Handle<StandardMaterial>) -> Entity {
        self.put(parent, b.into_mesh(), mat, Transform::default())
    }
    /// A control surface on a hinge line h1 -> h2 (geometry in parent space).
    fn hinged(&mut self, parent: Entity, b: MeshBuf, h1: Vec3, h2: Vec3, mat: &Handle<StandardMaterial>, prefer_y: bool, part: Part) {
        let mut d = h2 - h1;
        if (prefer_y && d.y < 0.0) || (!prefer_y && d.x < 0.0) {
            d = -d;
        }
        let rot = Quat::from_rotation_arc(Vec3::X, d.normalize());
        let inv = Mat4::from_rotation_translation(rot, h1).inverse();
        let pivot = self.commands.spawn((Transform::from_translation(h1).with_rotation(rot), Visibility::default(), ChildOf(parent), Hinge(rot), part, PartOf(self.root))).id();
        self.buf(pivot, b.transformed(inv), mat);
    }
    /// A wheel (tyre and hub) turning about X.
    fn wheel(&mut self, parent: Entity, at: Vec3, r: f32, w: f32, tyre: &Handle<StandardMaterial>, hub: &Handle<StandardMaterial>) {
        let t = Transform::from_translation(at).with_rotation(Quat::from_rotation_z(FRAC_PI_2));
        self.put(parent, Cylinder::new(r, w).mesh().resolution(20).build(), tyre, t);
        self.put(parent, Cylinder::new(r * 0.55, w * 1.04).mesh().resolution(16).build(), hub, t);
    }
    /// Cylinder of radius r from a to b.
    fn strut(&mut self, parent: Entity, a: Vec3, b: Vec3, r: f32, mat: &Handle<StandardMaterial>) {
        let d = b - a;
        let t = Transform::from_translation(a + d * 0.5).with_rotation(Quat::from_rotation_arc(Vec3::Y, d.normalize()));
        self.put(parent, Cylinder::new(r, d.length()).mesh().resolution(8).build(), mat, t);
    }
}

/// Spawns one copy of the model at `pose` and returns its root.
pub fn spawn_jet(commands: &mut Commands, meshes: &mut Assets<Mesh>, mats: &mut Assets<StandardMaterial>, kit: &mut JetKit, pose: Pose, anim: Anim) -> Entity {
    let Mats {
        skin, skin_flat, dark, intake, metal, tyre, hub, strut_m, white, frame, pit, helmet, visor, suit, radome, yellow, glass,
        nav_red, nav_green, nav_white,
    } = kit.mats.clone();
    let glow = exhaust_mats(mats);
    let burner = glow.burner.clone();

    let root = commands
        .spawn((
            JetRoot,
            pose,
            anim,
            glow.clone(),
            Transform::default(),
            Visibility::default(),
        ))
        .id();
    let mut b = Builder { commands, meshes, shared: &mut kit.meshes, next: 0, root };

    /* fuselage, two-tone: darker grey on top */
    let mut fus = loft(&FUS.map(|[z, w, t, bb, yc, n]| section(z, w, t, bb, yc, n, 40)), true, true);
    let (top, bot) = (lin(0x8b949c), lin(0xaeb6bd));
    fus.col = fus
        .normals()
        .iter()
        .map(|n| {
            let t = ((n.y + 0.25) / 0.6).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            let c = bot.mix(&top, t);
            [c.red, c.green, c.blue, 1.0]
        })
        .collect();
    b.buf(root, fus, &skin);
    // radome tint over the first metre and a half, a hair proud of the skin
    b.buf(root, loft(&FUS[..4].iter().map(|&[z, w, t, bb, yc, n]| section(z, w * 1.006, t * 1.006, bb * 1.006, yc, n, 40)).collect::<Vec<_>>(), true, false), &radome);
    // dorsal spine behind the canopy
    let spine: Vec<Vec<Vec3>> = [[-2.4, 0.08, 0.04], [-1.6, 0.36, 0.17], [0.5, 0.46, 0.22], [3.6, 0.4, 0.14], [5.4, 0.1, 0.02]]
        .iter()
        .map(|&[z, w, t]| {
            let st = station_at(&FUS, z);
            section(z, w, t, 0.06, st[2] + st[4] - 0.1, 2.4, 24)
        })
        .collect();
    b.buf(root, loft(&spine, true, true), &skin_flat);

    /* intakes under the LERX */
    for s in [-1.0f32, 1.0] {
        let rings: Vec<Vec<Vec3>> = [[-1.9, 0.3, 0.4], [-1.2, 0.34, 0.44], [0.4, 0.36, 0.44], [2.2, 0.28, 0.38], [3.6, 0.05, 0.1]]
            .iter()
            .map(|&[z, w, h]| section(z, w, h, h, -0.3, 3.2, 24).into_iter().map(|p| p + Vec3::X * s * 1.02).collect())
            .collect();
        b.buf(root, loft(&rings, false, true), &skin_flat);
        b.put(root, Cuboid::new(0.56, 0.74, 0.01).into(), &dark, Transform::from_xyz(s * 1.02, -0.3, -1.88));
        b.put(root, tube(0.26, 0.26, 0.6, 16).into_mesh(), &intake, Transform::from_xyz(s * 1.02, -0.3, -1.6).with_rotation(Quat::from_rotation_x(FRAC_PI_2)));
    }

    /* LERX strakes blending into the wing roots */
    for s in [-1.0f32, 1.0] {
        let poly: Vec<Vec2> = [[0.62, -5.6], [0.95, -4.0], [1.35, -2.6], [2.05, -0.9], [2.4, -0.4], [0.85, -0.4]]
            .iter()
            .map(|&[x, z]| Vec2::new(s * x, z))
            .collect();
        b.buf(root, prism(&poly, 0.08, 0.15), &skin_flat);
    }

    /* wings: 5% airfoil, 26° leading-edge sweep, slight anhedral */
    let wing_map = |side: f32| move |s: f32, z: f32, t: f32| Vec3::new(side * s, 0.02 - (s - 0.95) * 0.05 + t, z);
    let (wa, wb, wf) = (Station { s: 0.95, le: -0.8, chord: 4.4 }, Station { s: 3.4, le: 0.39, chord: 2.98 }, Station { s: 6.2, le: 1.76, chord: 1.6 });
    let lerp_st = |a: Station, b2: Station, t: f32, s: f32| Station { s, le: a.le + (b2.le - a.le) * t, chord: a.chord + (b2.chord - a.chord) * t };
    let wing_at = |s: f32| if s <= wb.s { lerp_st(wa, wb, (s - wa.s) / (wb.s - wa.s), s) } else { lerp_st(wb, wf, (s - wb.s) / (wf.s - wb.s), s) };
    let (ail_s1, ail_s2, ail_c) = (3.7, 5.85, 0.55);
    let (flap_s1, flap_s2, flap_c) = (1.3, 3.6, 0.78);
    let cut = |s: f32, c: f32| { let w = wing_at(s); Station { s, le: w.le, chord: w.chord - c } };
    let wing_st = [
        wa, wing_at(flap_s1 - 0.01), cut(flap_s1, flap_c), cut(wb.s, flap_c), cut(flap_s2, flap_c), wing_at(flap_s2 + 0.01),
        wing_at(ail_s1 - 0.01), cut(ail_s1, ail_c), cut(ail_s2, ail_c), wing_at(ail_s2 + 0.01), wf,
    ];
    let surface = |s1: f32, s2: f32, c: f32| -> [Station; 2] {
        [s1 + 0.005, s2 - 0.005].map(|s| { let w = wing_at(s); Station { s, le: w.le + w.chord - c + 0.02, chord: c - 0.02 } })
    };
    for side in [-1.0f32, 1.0] {
        let map = wing_map(side);
        b.buf(root, airfoil_surface(&wing_st, 0.05, map), &skin_flat);
        let st = surface(ail_s1, ail_s2, ail_c);
        b.hinged(root, airfoil_surface(&st, 0.11, map), map(st[0].s, st[0].le, 0.0), map(st[1].s, st[1].le, 0.0), &skin_flat, false, Part::Aileron(side));
        let st = surface(flap_s1, flap_s2, flap_c);
        b.hinged(root, airfoil_surface(&st, 0.1, map), map(st[0].s, st[0].le, 0.0), map(st[1].s, st[1].le, 0.0), &skin_flat, false, Part::Flap);
    }

    /* wingtip rails and missiles */
    let mut navs: Vec<(Vec3, Handle<StandardMaterial>, bool)> = vec![];
    for side in [-1.0f32, 1.0] {
        let (x, y) = (side * 6.26, -0.27);
        b.put(root, Cuboid::new(0.1, 0.12, 2.6).into(), &skin_flat, Transform::from_xyz(x, y, 2.5));
        b.put(root, Cylinder::new(0.064, 2.8).mesh().resolution(12).build(), &white, Transform::from_xyz(x, y - 0.12, 2.1).with_rotation(Quat::from_rotation_x(FRAC_PI_2)));
        b.put(root, cone_z(0.064, 0.32, 12).into_mesh(), &dark, Transform::from_xyz(x, y - 0.12, 0.7).with_rotation(Quat::from_rotation_y(PI)));
        for k in 0..4 {
            let a = k as f32 * FRAC_PI_2 + PI / 4.0;
            let rot = Quat::from_rotation_z(a - FRAC_PI_2);
            b.put(root, Cuboid::new(0.01, 0.2, 0.3).into(), &white, Transform::from_xyz(x + a.cos() * 0.11, y - 0.12 + a.sin() * 0.11, 3.3).with_rotation(rot));
            b.put(root, Cuboid::new(0.01, 0.14, 0.12).into(), &white, Transform::from_xyz(x + a.cos() * 0.09, y - 0.12 + a.sin() * 0.09, 1.0).with_rotation(rot));
        }
        navs.push((Vec3::new(side * 6.2, -0.2, 1.9), if side < 0.0 { nav_red.clone() } else { nav_green.clone() }, false));
    }

    /* centreline fuel tank */
    let tank: Vec<Vec<Vec3>> = [[-2.4, 0.02], [-1.9, 0.24], [-1.0, 0.36], [1.6, 0.36], [2.8, 0.2], [3.3, 0.02]]
        .iter()
        .map(|&[z, r]| section(z, r, r, r, -1.1, 2.0, 20))
        .collect();
    b.buf(root, loft(&tank, true, true), &skin_flat);
    b.put(root, Cuboid::new(0.08, 0.35, 1.6).into(), &skin_flat, Transform::from_xyz(0.0, -0.78, 0.4));

    /* twin vertical tails, canted out 20° */
    for side in [-1.0f32, 1.0] {
        let g = b.group(root, Transform::from_xyz(side * 0.72, 0.42, 0.0).with_rotation(Quat::from_rotation_z(-side * 0.35)));
        let (f0, f1, f2) = (Station { s: 0.0, le: 3.4, chord: 3.8 }, Station { s: 1.5, le: 4.45, chord: 2.7 }, Station { s: 3.0, le: 5.5, chord: 1.45 });
        let fin_at = |s: f32| if s <= f1.s { lerp_st(f0, f1, s / f1.s, s) } else { lerp_st(f1, f2, (s - f1.s) / (f2.s - f1.s), s) };
        let (r_s1, r_s2, r_c) = (0.3, 1.8, 0.7);
        let rcut = |s: f32| { let w = fin_at(s); Station { s, le: w.le, chord: w.chord - r_c } };
        let fin_map = |s: f32, z: f32, t: f32| Vec3::new(t, s, z);
        b.buf(g, airfoil_surface(&[f0, fin_at(r_s1 - 0.01), rcut(r_s1), rcut(f1.s), rcut(r_s2), fin_at(r_s2 + 0.01), f2], 0.045, fin_map), &skin_flat);
        let rst = [r_s1 + 0.005, r_s2 - 0.005].map(|s| { let w = fin_at(s); Station { s, le: w.le + w.chord - r_c + 0.02, chord: r_c - 0.02 } });
        b.hinged(g, airfoil_surface(&rst, 0.1, fin_map), fin_map(rst[0].s, rst[0].le, 0.0), fin_map(rst[1].s, rst[1].le, 0.0), &skin_flat, true, Part::Rudder);
        navs.push((Vec3::new(side * 0.72 + side * 1.05, 0.42 + 2.85, 6.9), nav_white.clone(), true));
    }

    /* stabilators on pivots */
    for side in [-1.0f32, 1.0] {
        let pivot = b.commands.spawn((Transform::from_xyz(side * 1.1, -0.05, 6.6), Visibility::default(), ChildOf(root), Hinge(Quat::IDENTITY), Part::Stab(side), PartOf(root))).id();
        let st = [Station { s: 0.0, le: -1.3, chord: 2.8 }, Station { s: 2.45, le: 0.95, chord: 1.1 }];
        b.buf(pivot, airfoil_surface(&st, 0.04, |s, z, t| Vec3::new(side * s, t - s * 0.02, z)), &skin_flat);
    }

    /* engine nozzles and afterburner flames */
    for side in [-1.0f32, 1.0] {
        let x = side * 0.5;
        let along = Quat::from_rotation_x(FRAC_PI_2);
        b.put(root, tube(0.4, 0.45, 0.95, 20).into_mesh(), &metal, Transform::from_xyz(x, -0.02, 8.45).with_rotation(along));
        b.put(root, tube(0.435, 0.465, 0.96, 12).into_mesh(), &metal, Transform::from_xyz(x, -0.02, 8.44).with_rotation(along));
        b.put(root, Cylinder::new(0.39, 0.01).mesh().resolution(20).build(), &burner, Transform::from_xyz(x, -0.02, 8.2).with_rotation(along));
        let fg = b.group(root, Transform::from_xyz(x, -0.02, 8.9));
        spawn_flame(b.commands, b.meshes, fg, root, 0.38, &glow);
    }

    /* canopy */
    let canopy = b.group(root, Transform::from_xyz(0.0, 0.52, -2.2));
    let bubble = b.put(canopy, hemisphere(40, 20).into_mesh(), &glass, Transform::from_xyz(0.0, 0.0, -1.6).with_scale(Vec3::new(0.56, 0.68, 1.6)));
    b.commands.entity(bubble).insert(NotShadowCaster);
    b.put(canopy, Torus { minor_radius: 0.03, major_radius: 1.0 }.into(), &frame, Transform::from_xyz(0.0, 0.01, -1.6).with_scale(Vec3::new(0.56, 1.0, 1.6)));

    /* pilot */
    b.put(root, Cuboid::new(0.7, 0.1, 0.45).into(), &pit, Transform::from_xyz(0.0, 0.76, -4.75));
    b.put(root, Cuboid::new(0.5, 0.5, 0.25).into(), &pit, Transform::from_xyz(0.0, 0.85, -3.55));
    b.put(root, Sphere::new(0.15).mesh().uv(16, 12), &helmet, Transform::from_xyz(0.0, 1.0, -3.85));
    b.put(root, Sphere::new(0.1).mesh().uv(16, 12), &visor, Transform::from_xyz(0.0, 0.99, -3.93).with_scale(Vec3::new(1.25, 0.7, 0.8)));
    b.put(root, Cuboid::new(0.45, 0.35, 0.3).into(), &suit, Transform::from_xyz(0.0, 0.75, -3.8));

    /* landing gear */
    let gear = b.group(root, Transform::default());
    b.commands.entity(gear).insert((Part::Gear, PartOf(root)));
    b.strut(gear, Vec3::new(0.0, -0.4, -5.0), Vec3::new(0.0, -1.34, -5.12), 0.07, &strut_m);
    b.wheel(gear, Vec3::new(-0.17, -1.35, -5.12), 0.25, 0.16, &tyre, &hub);
    b.wheel(gear, Vec3::new(0.17, -1.35, -5.12), 0.25, 0.16, &tyre, &hub);
    b.strut(gear, Vec3::new(0.0, -1.2, -5.1), Vec3::new(0.0, -1.4, -5.7), 0.03, &strut_m);
    b.put(gear, Cuboid::new(0.03, 0.55, 1.1).into(), &skin_flat, Transform::from_xyz(0.3, -0.62, -5.0));
    for s in [-1.0f32, 1.0] {
        b.strut(gear, Vec3::new(s, -0.42, 1.0), Vec3::new(s * 1.55, -1.22, 1.3), 0.08, &strut_m);
        b.strut(gear, Vec3::new(s, -0.42, 2.0), Vec3::new(s * 1.52, -1.1, 1.35), 0.045, &strut_m);
        b.wheel(gear, Vec3::new(s * 1.62, -1.22, 1.3), 0.38, 0.26, &tyre, &hub);
        b.put(gear, Cuboid::new(0.03, 0.62, 1.2).into(), &skin_flat, Transform::from_xyz(s * 1.3, -0.75, 1.5).with_rotation(Quat::from_rotation_z(s * 0.25)));
    }

    /* arresting hook: stowed flat, swings down ~30° */
    let hook = b.commands.spawn((Transform::from_xyz(0.0, -0.45, 6.0), Visibility::default(), ChildOf(root), Hinge(Quat::IDENTITY), Part::Hook, PartOf(root))).id();
    b.strut(hook, Vec3::ZERO, Vec3::new(0.0, -0.85, 2.1), 0.05, &dark);
    b.put(hook, Cuboid::new(0.14, 0.1, 0.26).into(), &dark, Transform::from_xyz(0.0, -0.88, 2.16));
    b.put(hook, Cuboid::new(0.15, 0.05, 0.08).into(), &yellow, Transform::from_xyz(0.0, -0.84, 1.9));

    /* navigation lights and strobes */
    for (p, m, strobe) in navs {
        let e = b.put(root, Sphere::new(0.05).mesh().uv(8, 6), &m, Transform::from_translation(p));
        b.commands.entity(e).insert(NotShadowCaster);
        if strobe {
            b.commands.entity(e).insert((Part::Strobe, PartOf(root)));
        }
    }

    root
}

fn place(origin: Res<RenderOrigin>, mut q: Query<(&Pose, &mut Transform), With<JetRoot>>) {
    for (pose, mut t) in &mut q {
        t.translation = origin.local(pose.pos);
        t.rotation = origin.local_rot(pose.q);
    }
}

fn animate(
    time: Res<Time>,
    mut mats: ResMut<Assets<StandardMaterial>>,
    mut crafts: Query<(&Anim, &mut Glow)>,
    mut parts: Query<(&PartOf, &Part, &mut Transform, &mut Visibility, Option<&Hinge>)>,
) {
    let t = time.elapsed_secs();
    let flick = 0.92 + 0.16 * (t * 37.0).sin().abs();
    let strobe = t % 1.2 < 0.06;
    for (of, part, mut tf, mut vis, hinge) in &mut parts {
        let Ok((a, _)) = crafts.get(of.0) else { continue };
        let (elev, ail, rud, th, ab) = (a.elev, a.ail, a.rud, a.thrust, a.burner);
        let base = hinge.map(|h| h.0).unwrap_or(Quat::IDENTITY);
        match *part {
            Part::Stab(side) => tf.rotation = base * Quat::from_rotation_x(-elev * 0.3 + side * -ail * 0.15),
            Part::Aileron(side) => tf.rotation = base * Quat::from_rotation_x(-side * ail * 0.38),
            Part::Flap => tf.rotation = base * Quat::from_rotation_x(a.flap_deg.to_radians()),
            Part::Rudder => tf.rotation = base * Quat::from_rotation_x(rud * 0.45),
            Part::Hook => tf.rotation = base * Quat::from_rotation_x(-0.38 + a.hook * 0.52),
            Part::Gear => {
                let g = a.gear;
                *vis = if g > 0.03 { Visibility::Inherited } else { Visibility::Hidden };
                tf.scale.y = 0.04 + 0.96 * g;
            }
            Part::Flame { core } => {
                *vis = if th > 0.03 { Visibility::Inherited } else { Visibility::Hidden };
                let len = if core { (0.5 + th * 1.2 + ab * 1.6) * flick } else { (0.6 + th * 1.6 + ab * 3.2) * flick };
                let w = if core { 1.0 } else { 0.8 + ab * 0.25 };
                tf.scale = Vec3::new(w, w, len);
            }
            Part::Diamond { k, r } => {
                // standing shocks in the burner's plume, evenly spaced and fading downstream
                *vis = if ab > 0.05 { Visibility::Inherited } else { Visibility::Hidden };
                let k = k as f32;
                let size = r * (0.42 - 0.07 * k) * (0.6 + 0.4 * ab) * (0.95 + 0.1 * (t * 41.0 + k).sin());
                tf.translation = Vec3::Z * r * (1.0 + 1.35 * k) * (0.8 + 0.4 * ab);
                tf.scale = Vec3::new(size, size, size * 1.5);
            }
            Part::Strobe => *vis = if strobe { Visibility::Inherited } else { Visibility::Hidden },
            // idle about 1.5 turns a second, full power about 9: fast enough to blur at a glance
            Part::Prop => tf.rotation = Quat::from_rotation_z(t * (9.0 + 50.0 * th)),
        }
    }
    for (a, mut glow) in &mut crafts {
        let (th, ab) = (a.thrust, a.burner);
        if !glow.stale(th, ab) {
            continue;
        }
        if let Some(mut m) = mats.get_mut(&glow.burner) {
            m.emissive = LinearRgba::new(1.0, 0.35, 0.1, 1.0) * (th * 1.5 + ab * 2.0) * 4.0;
        }
        // dry thrust shows as little more than heat; the burner lights a long flame
        if let Some(mut m) = mats.get_mut(&glow.flame_outer) {
            m.base_color = LinearRgba::new(4.0, if ab > 0.0 { 1.5 } else { 1.1 }, 0.3, 0.04 + th * 0.08 + ab * 0.5).into();
        }
        if let Some(mut m) = mats.get_mut(&glow.flame_core) {
            m.base_color = LinearRgba::new(1.6, 2.4, 4.0, 0.06 + th * 0.14 + ab * 0.55).into();
        }
        if let Some(mut m) = mats.get_mut(&glow.diamond) {
            m.base_color = LinearRgba::new(6.0, 3.6, 2.4, ab * 0.8).into();
        }
    }
}

#[cfg(test)]
mod tests {
    use bevy::ecs::system::RunSystemOnce;

    use super::*;

    #[test]
    fn each_aircraft_moves_only_its_own_parts() {
        let mut world = World::new();
        world.insert_resource(Time::<()>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        let glow = Glow::default;
        let down = world.spawn((Anim { gear: 1.0, ail: 0.5, ..default() }, glow())).id();
        let up = world.spawn((Anim { gear: 0.0, ..default() }, glow())).id();
        let part = |world: &mut World, part: Part, of: Entity| world.spawn((part, PartOf(of), Transform::default(), Visibility::default())).id();
        let (gear_down, gear_up) = (part(&mut world, Part::Gear, down), part(&mut world, Part::Gear, up));
        let (ail_down, ail_up) = (part(&mut world, Part::Aileron(1.0), down), part(&mut world, Part::Aileron(1.0), up));
        world.run_system_once(animate).unwrap();

        assert_eq!(world.get::<Visibility>(gear_down), Some(&Visibility::Inherited));
        assert_eq!(world.get::<Transform>(gear_down).unwrap().scale.y, 1.0);
        assert_eq!(world.get::<Visibility>(gear_up), Some(&Visibility::Hidden));
        assert!(world.get::<Transform>(ail_down).unwrap().rotation.angle_between(Quat::IDENTITY) > 0.1);
        assert_eq!(world.get::<Transform>(ail_up).unwrap().rotation, Quat::IDENTITY);
    }

    #[test]
    fn glow_only_changes_when_the_throttle_does() {
        let mut g = Glow::default();
        assert!(g.stale(0.5, 0.0), "first frame sets the materials");
        assert!(!g.stale(0.5, 0.0));
        assert!(g.stale(0.6, 0.0));
        assert!(g.stale(0.6, 0.2));
        assert!(!g.stale(0.6, 0.2));
    }

    #[test]
    fn each_look_gets_its_model_and_the_prop_has_a_propeller() {
        let mut world = World::new();
        world.insert_resource(Assets::<Mesh>::default());
        world.insert_resource(Assets::<StandardMaterial>::default());
        let spawn = |world: &mut World, look: Look| {
            world
                .run_system_once(move |mut commands: Commands, mut meshes: ResMut<Assets<Mesh>>, mut mats: ResMut<Assets<StandardMaterial>>| {
                    let mut kit = JetKit::new(&mut mats);
                    spawn_craft(&mut commands, &mut meshes, &mut mats, &mut kit, look, Pose { pos: bevy::math::DVec3::ZERO, q: bevy::math::DQuat::IDENTITY }, Anim::default())
                })
                .unwrap()
        };
        let prop = spawn(&mut world, Look::Light);
        let jet = spawn(&mut world, Look::Hornet);
        let viper = spawn(&mut world, Look::Viper);
        let rhino = spawn(&mut world, Look::SuperHornet);
        assert_eq!(world.get::<Model>(prop), Some(&Model(Look::Light)));
        assert_eq!(world.get::<Model>(jet), Some(&Model(Look::Hornet)));
        assert_eq!(world.get::<Model>(viper), Some(&Model(Look::Viper)));
        assert_eq!(world.get::<Model>(rhino), Some(&Model(Look::SuperHornet)));
        let mut parts = world.query::<(&Part, &PartOf)>();
        let mut of = |world: &mut World, root: Entity, f: fn(&Part) -> bool| parts.iter(world).filter(|(p, o)| o.0 == root && f(p)).count();
        assert_eq!(of(&mut world, prop, |p| matches!(p, Part::Prop)), 1);
        assert_eq!(of(&mut world, prop, |p| matches!(p, Part::Flame { .. })), 0);
        assert_eq!(of(&mut world, prop, |p| matches!(p, Part::Aileron(_))), 2);
        assert_eq!(of(&mut world, prop, |p| matches!(p, Part::Rudder)), 1);
        assert_eq!(of(&mut world, jet, |p| matches!(p, Part::Prop)), 0);
        assert_eq!(of(&mut world, viper, |p| matches!(p, Part::Flame { .. })), 2, "one nozzle: outer flame and core");
        assert_eq!(of(&mut world, rhino, |p| matches!(p, Part::Flame { .. })), 4, "two nozzles");
        assert_eq!(of(&mut world, jet, |p| matches!(p, Part::Diamond { .. })), 2 * DIAMONDS as usize, "shock diamonds in both plumes");
        assert_eq!(of(&mut world, rhino, |p| matches!(p, Part::Diamond { .. })), 2 * DIAMONDS as usize);
        assert_eq!(of(&mut world, prop, |p| matches!(p, Part::Diamond { .. })), 0);
    }

    #[test]
    fn each_type_has_its_look() {
        assert_eq!(Look::of(&aircraft::F18), Look::Hornet);
        assert_eq!(Look::of(&aircraft::F16), Look::Viper);
        assert_eq!(Look::of(&aircraft::F18F), Look::SuperHornet);
        assert_eq!(Look::of(&aircraft::C172), Look::Light);
        assert_eq!(Look::of(&aircraft::DA40), Look::Light);
    }
}
