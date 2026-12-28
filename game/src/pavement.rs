//! Pavement material: the airport meshes' vertex colours with procedural surface detail on top, so runways,
//! taxiways and aprons stop looking like flat plastic. Asphalt gets aggregate grain, paving seams, cut repairs, sealed cracks
//! and tyre rubber streaked along the runway; concrete gets slab joints and per-slab tint and stains; paint
//! gets scuffed and worn through. Every layer fades out as its scale drops below a pixel, so nothing shimmers
//! at a distance.

use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, ShaderType};
use bevy::shader::ShaderRef;

pub type PavementMaterial = ExtendedMaterial<StandardMaterial, PavementExt>;

/// Which surface a pavement mesh is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Finish {
    Asphalt,
    Concrete,
    Paint,
    /// Walls, roofs, doors and windows (airports.rs `Skin`).
    Building,
}

#[derive(ShaderType, Debug, Clone, Copy, Default)]
pub struct PavementParams {
    /// x: the finish (0 asphalt, 1 concrete, 2 paint, 3 building); y: detail strength; z: concrete slab size (m).
    pub kind: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct PavementExt {
    #[uniform(100)]
    pub params: PavementParams,
}

impl MaterialExtension for PavementExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/pavement.wgsl".into()
    }
}

pub fn material(base: StandardMaterial, finish: Finish) -> PavementMaterial {
    let kind = match finish {
        Finish::Asphalt => 0.0,
        Finish::Concrete => 1.0,
        Finish::Paint => 2.0,
        Finish::Building => 3.0,
    };
    ExtendedMaterial { base, extension: PavementExt { params: PavementParams { kind: Vec4::new(kind, 1.0, 7.5, 0.0) } } }
}

pub struct PavementPlugin;

impl Plugin for PavementPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<PavementMaterial>::default());
    }
}
