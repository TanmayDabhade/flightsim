//! Floating render origin. Everything that matters lives in 64-bit ECEF; Bevy renders in f32 in the local
//! frame of a render origin (+X east, +Y up, -Z north). When the focus (the jet) drifts more than
//! `REBASE_DISTANCE` from the origin, the origin jumps to it and every anchored transform is recomputed.

use bevy::math::{DMat3, DQuat, DVec3};
use bevy::prelude::*;

use crate::geo::{self, Geo};

pub const REBASE_DISTANCE: f64 = 5_000.0;

/// Per-frame ordering in `Update`: read input, work out where things are in ECEF, move the origin, then write
/// render transforms and pick terrain tiles.
#[derive(SystemSet, Debug, Clone, PartialEq, Eq, Hash)]
pub enum Frame {
    Input,
    Follow,
    Rebase,
    Place,
}

#[derive(Resource, Clone)]
pub struct RenderOrigin {
    pub ecef: DVec3,
    pub geo: Geo,
    pub to_local: DMat3,
    /// ECEF -> local, as a rotation for transforms of things modelled in ECEF axes.
    pub rot: Quat,
}

impl RenderOrigin {
    pub fn at(ecef: DVec3) -> Self {
        let g = geo::from_ecef(ecef);
        let m = geo::ecef_to_local(g.lat, g.lon);
        Self { ecef, geo: g, to_local: m, rot: DQuat::from_mat3(&m).as_quat() }
    }
    pub fn local(&self, p: DVec3) -> Vec3 {
        (self.to_local * (p - self.ecef)).as_vec3()
    }
    pub fn local_dir(&self, v: DVec3) -> Vec3 {
        (self.to_local * v).as_vec3()
    }
    /// ECEF-orientation quaternion (body -> ECEF) to a local-frame rotation.
    pub fn local_rot(&self, q: DQuat) -> Quat {
        (DQuat::from_mat3(&self.to_local) * q).as_quat()
    }
}

/// The point the origin follows (the jet).
#[derive(Resource, Clone, Copy)]
pub struct Focus(pub DVec3);

/// A mesh modelled in ECEF axes around this ECEF point.
#[derive(Component, Clone, Copy)]
pub struct EcefAnchor(pub DVec3);

pub struct OriginPlugin;

impl Plugin for OriginPlugin {
    fn build(&self, app: &mut App) {
        app.configure_sets(Update, (Frame::Input, Frame::Follow, Frame::Rebase, Frame::Place).chain())
            .add_systems(Update, rebase.in_set(Frame::Rebase))
            // after everything in Update has spawned: a mesh drawn before it is placed shows for one frame at the
            // origin, turned the wrong way, which for a ground tile is a wall across the whole view
            .add_systems(PostUpdate, place_anchored.before(TransformSystems::Propagate));
    }
}

fn rebase(focus: Res<Focus>, mut origin: ResMut<RenderOrigin>) {
    if focus.0.distance(origin.ecef) > REBASE_DISTANCE {
        *origin = RenderOrigin::at(focus.0);
    }
}

fn place_anchored(origin: Res<RenderOrigin>, mut q: Query<(Ref<EcefAnchor>, &mut Transform)>) {
    let all = origin.is_changed();
    for (anchor, mut t) in &mut q {
        if all || anchor.is_added() {
            t.translation = origin.local(anchor.0);
            t.rotation = origin.rot;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn anchored_things_are_placed_in_the_frame_they_spawn() {
        let origin = RenderOrigin::at(geo::to_ecef(0.3, -150.5, 50.0));
        let at = geo::to_ecef(0.31, -150.5, 0.0);
        let mut app = App::new();
        app.insert_resource(Focus(origin.ecef)).insert_resource(origin.clone()).add_plugins(OriginPlugin);
        // from the last set of the frame and from outside the sets, as the ground and the taxi lights do
        app.add_systems(Update, (move |mut c: Commands| drop(c.spawn((EcefAnchor(at), Transform::default())))).in_set(Frame::Place));
        app.add_systems(Update, move |mut c: Commands| drop(c.spawn((EcefAnchor(at), Transform::default()))));
        app.update();
        let mut q = app.world_mut().query::<(&EcefAnchor, &Transform)>();
        let placed: Vec<Transform> = q.iter(app.world()).map(|(_, t)| *t).collect();
        assert_eq!(placed.len(), 2);
        for t in placed {
            assert_eq!(t.rotation, origin.rot);
            assert!(t.translation.distance(origin.local(at)) < 1e-3);
        }
    }
}
