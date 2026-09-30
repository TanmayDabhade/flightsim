//! Terrain material: the tile's aerial image as base colour, CC0 detail textures blended in near the camera
//! (ground on gentle slopes, rock on steep ones), and a water surface wherever the tile's water mask says so.

use bevy::asset::RenderAssetUsages;
use bevy::image::{ImageAddressMode, ImageFilterMode, ImageSampler, ImageSamplerDescriptor};
use bevy::pbr::{ExtendedMaterial, MaterialExtension};
use bevy::prelude::*;
use bevy::render::render_resource::{AsBindGroup, Extent3d, ShaderType, TextureDimension, TextureFormat};
use bevy::shader::ShaderRef;

use crate::tiles::key::TileKey;

pub type TerrainMaterial = ExtendedMaterial<StandardMaterial, TerrainExt>;

#[derive(ShaderType, Debug, Clone, Copy, Default)]
pub struct TerrainParams {
    /// Where this tile sits in the water mask it uses: (u0, v0, scale, scale).
    pub water_rect: Vec4,
    /// x: detail strength, y/z: distance (m) where detail starts and finishes fading out.
    pub detail: Vec4,
    /// x/y: mean luminance of the ground and rock detail textures (so they modulate around 1).
    pub means: Vec4,
    /// Repeat lengths in metres: x fine ground, y coarse ground, z rock. Each must divide DETAIL_PERIOD.
    pub scales: Vec4,
}

#[derive(Asset, TypePath, AsBindGroup, Debug, Clone)]
pub struct TerrainExt {
    #[uniform(100)]
    pub params: TerrainParams,
    #[texture(101)]
    #[sampler(102)]
    pub water: Handle<Image>,
    #[texture(103)]
    #[sampler(104)]
    pub ground: Handle<Image>,
    #[texture(105)]
    #[sampler(106)]
    pub ground_normal: Handle<Image>,
    #[texture(107)]
    #[sampler(108)]
    pub rock: Handle<Image>,
    #[texture(109)]
    #[sampler(110)]
    pub rock_normal: Handle<Image>,
}

impl MaterialExtension for TerrainExt {
    fn fragment_shader() -> ShaderRef {
        "shaders/terrain.wgsl".into()
    }
}

#[derive(Resource)]
pub struct DetailTextures {
    pub ground: Handle<Image>,
    pub ground_normal: Handle<Image>,
    pub rock: Handle<Image>,
    pub rock_normal: Handle<Image>,
    pub params: TerrainParams,
}

pub struct TerrainPlugin;

impl Plugin for TerrainPlugin {
    fn build(&self, app: &mut App) {
        app.add_plugins(MaterialPlugin::<TerrainMaterial>::default());
        let detail = {
            let mut images = app.world_mut().resource_mut::<Assets<Image>>();
            load_detail(&mut images)
        };
        app.insert_resource(detail);
    }
}

pub fn base_material(image: Handle<Image>) -> StandardMaterial {
    StandardMaterial {
        base_color_texture: Some(image),
        perceptual_roughness: 0.92,
        reflectance: 0.3,
        cull_mode: None,
        double_sided: true,
        ..default()
    }
}

fn sampler(repeat: bool) -> ImageSampler {
    let mode = if repeat { ImageAddressMode::Repeat } else { ImageAddressMode::ClampToEdge };
    ImageSampler::Descriptor(ImageSamplerDescriptor {
        address_mode_u: mode,
        address_mode_v: mode,
        address_mode_w: mode,
        mag_filter: ImageFilterMode::Linear,
        min_filter: ImageFilterMode::Linear,
        mipmap_filter: ImageFilterMode::Linear,
        anisotropy_clamp: 8,
        ..default()
    })
}

/// Box-filtered mip chain for `c`-channel 8-bit pixels; returns all levels concatenated and the level count.
pub fn mip_chain(mut level: Vec<u8>, mut w: u32, mut h: u32, c: usize) -> (Vec<u8>, u32) {
    let mut out = level.clone();
    let mut count = 1;
    while w > 1 || h > 1 {
        let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
        let mut next = vec![0u8; (nw * nh) as usize * c];
        for y in 0..nh {
            for x in 0..nw {
                for k in 0..c {
                    let mut s = 0u32;
                    for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                        let sx = (x * 2 + dx).min(w - 1);
                        let sy = (y * 2 + dy).min(h - 1);
                        s += level[((sy * w + sx) as usize) * c + k] as u32;
                    }
                    next[((y * nw + x) as usize) * c + k] = ((s + 2) / 4) as u8;
                }
            }
        }
        out.extend_from_slice(&next);
        level = next;
        w = nw;
        h = nh;
        count += 1;
    }
    (out, count)
}

fn image_with_mips(data: Vec<u8>, w: u32, h: u32, format: TextureFormat, c: usize, repeat: bool) -> Image {
    let (all, levels) = mip_chain(data.clone(), w, h, c);
    let mut img = Image::new(
        Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        format,
        RenderAssetUsages::RENDER_WORLD,
    );
    img.data = Some(all);
    img.texture_descriptor.mip_level_count = levels;
    img.sampler = sampler(repeat);
    img
}

/// RGBA8 sRGB colour texture with mips.
pub fn color_image(rgba: Vec<u8>, w: u32, h: u32, repeat: bool) -> Image {
    image_with_mips(rgba, w, h, TextureFormat::Rgba8UnormSrgb, 4, repeat)
}

/// RGBA8 linear texture (normal maps) with mips.
pub fn linear_image(rgba: Vec<u8>, w: u32, h: u32, repeat: bool) -> Image {
    image_with_mips(rgba, w, h, TextureFormat::Rgba8Unorm, 4, repeat)
}

/// Water fraction mask, `m` x `m`, 0 land .. 255 water.
pub fn water_image(water: &[u8], m: usize) -> Image {
    image_with_mips(water.to_vec(), m as u32, m as u32, TextureFormat::R8Unorm, 1, false)
}

/// Stand-in imagery when no tiles exist: land-ish colours, tinted by level so the LOD is visible.
pub fn placeholder_image(k: TileKey) -> Image {
    let shade = if (k.x + k.y) % 2 == 0 { 0 } else { 14 };
    let tint = (k.z as u32 * 23 % 40) as u8;
    let px = [70 + tint + shade, 96 + shade, 58 + tint / 2, 255];
    color_image(px.repeat(4), 2, 2, false)
}

fn load_rgba(name: &str) -> Option<(Vec<u8>, u32, u32)> {
    let p = format!("{}/assets/textures/{name}", env!("CARGO_MANIFEST_DIR"));
    let bytes = std::fs::read(&p).ok()?;
    let img = image::load_from_memory(&bytes).ok()?.to_rgba8();
    let (w, h) = img.dimensions();
    Some((img.into_raw(), w, h))
}

fn mean_luminance(rgba: &[u8]) -> f32 {
    // in linear light, to match what the shader sees after sRGB decoding
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let n = rgba.len() / 4;
    let s: f32 = rgba.chunks_exact(4).map(|p| 0.2126 * lin(p[0]) + 0.7152 * lin(p[1]) + 0.0722 * lin(p[2])).sum();
    (s / n.max(1) as f32).max(1e-3)
}

fn load_detail(images: &mut Assets<Image>) -> DetailTextures {
    let flat_n = || linear_image(vec![128, 128, 255, 255], 1, 1, true);
    let grey = || color_image(vec![128, 128, 128, 255], 1, 1, true);
    let mut color = |name: &str| match load_rgba(name) {
        Some((d, w, h)) => (mean_luminance(&d), images.add(color_image(d, w, h, true))),
        None => {
            warn!("missing detail texture {name}; run tools/fetch_textures.py");
            (mean_luminance(&[128, 128, 128, 255]), images.add(grey()))
        }
    };
    let (g_mean, ground) = color("ground_color.jpg");
    let (r_mean, rock) = color("rock_color.jpg");
    let mut normal = |name: &str| match load_rgba(name) {
        Some((d, w, h)) => images.add(linear_image(d, w, h, true)),
        None => images.add(flat_n()),
    };
    let ground_normal = normal("ground_normal.jpg");
    let rock_normal = normal("rock_normal.jpg");
    DetailTextures {
        ground,
        ground_normal,
        rock,
        rock_normal,
        params: TerrainParams {
            water_rect: Vec4::new(0.0, 0.0, 1.0, 1.0),
            detail: Vec4::new(0.85, 150.0, 2500.0, 0.0),
            means: Vec4::new(g_mean, r_mean, 0.0, 0.0),
            scales: Vec4::new(4.0, 32.0, 8.0, 0.0),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mips_go_down_to_one_pixel() {
        let (all, levels) = mip_chain(vec![200; 8 * 4 * 4], 8, 4, 4);
        assert_eq!(levels, 4); // 8x4, 4x2, 2x1, 1x1
        assert_eq!(all.len(), (32 + 8 + 2 + 1) * 4);
        assert!(all.iter().all(|&v| v == 200));
    }
}
