// Terrain: the tile's colour picture, CC0 detail near the camera, water where the mask says so. Forward pass only.

#import bevy_pbr::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{view, globals},
}

struct TerrainParams {
    detail: vec4<f32>,
    means: vec4<f32>,
    scales: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> params: TerrainParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(101) var water_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(102) var water_smp: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(103) var ground_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(104) var ground_smp: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(105) var ground_n_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(106) var ground_n_smp: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(107) var rock_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(108) var rock_smp: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(109) var rock_n_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(110) var rock_n_smp: sampler;
@group(#{MATERIAL_BIND_GROUP}) @binding(111) var water_n_tex: texture_2d<f32>;

fn lum(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

// Detail coordinates repeat every PERIOD metres (mesh.rs). Turning a texture by whole numbers of repeats across and
// down that period keeps it seamless there: each layer is (repeats east, repeats south), at any angle that gives.
const PERIOD: f32 = 4096.0;
const LAY1: vec2<f32> = vec2<f32>(1003.0, 207.0); // 4 m
const LAY2: vec2<f32> = vec2<f32>(269.0, -251.0); // 11 m
const LAY3: vec2<f32> = vec2<f32>(41.0, 67.0); // 52 m

fn laid(uvm: vec2<f32>, lay: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(uvm.x * lay.x - uvm.y * lay.y, uvm.x * lay.y + uvm.y * lay.x) / PERIOD;
}

// The sideways lean (east, north) of a normal read through `laid`, turned back to the ground and scaled by `k`.
fn laid_normal(n: vec3<f32>, lay: vec2<f32>, k: f32) -> vec2<f32> {
    let d = lay / length(lay);
    let s = n.xy / max(n.z, 0.3) * k;
    return vec2<f32>(s.x * d.x - s.y * d.y, s.x * d.y + s.y * d.x);
}

fn hash(i: vec2<i32>, seed: u32) -> f32 {
    var h = (bitcast<u32>(i.x) * 0x8da6b343u) ^ (bitcast<u32>(i.y) * 0xd8163841u) ^ seed;
    h = (h ^ (h >> 13u)) * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h) * (1.0 / 4294967295.0);
}

// Smooth noise, about -0.5..0.5, with blobs `size` metres across (a power of two, so it repeats with PERIOD), gone
// once they are too small for a pixel `foot` metres wide.
fn patches(uvm: vec2<f32>, size: f32, foot: f32) -> f32 {
    let p = uvm / size;
    let wrap = i32(PERIOD / size) - 1;
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let seed = u32(size) * 0x9e3779b1u;
    let a = hash(i & vec2<i32>(wrap), seed);
    let b = hash((i + vec2<i32>(1, 0)) & vec2<i32>(wrap), seed);
    let c = hash((i + vec2<i32>(0, 1)) & vec2<i32>(wrap), seed);
    let d = hash((i + vec2<i32>(1, 1)) & vec2<i32>(wrap), seed);
    return (mix(mix(a, b, u.x), mix(c, d, u.x), u.y) - 0.5) * smoothstep(1.5, 4.0, size / max(foot, 1e-4));
}

// One layer of ripples: the generated normal map, repeating every `period` metres (a power of two, so it lines
// up across tiles) and drifting with `drift` (tile lengths per second). Returns the slope (d/deast, d/dsouth)
// scaled by `k` in xy, and in z the slope variance the mip chain averaged away (a shortened normal), which
// becomes roughness instead of disappearing.
fn ripples(uvm: vec2<f32>, period: f32, drift: vec2<f32>, t: f32, k: f32) -> vec3<f32> {
    let uv = uvm / period + fract(drift * t);
    let n = textureSample(water_n_tex, ground_n_smp, uv).xyz * 2.0 - 1.0;
    let len = max(length(n), 0.05);
    let slope = n.xy / max(n.z, 0.2);
    let lost = max(1.0 - len - 0.008, 0.0) / len; // 0.008: 8-bit quantisation, not real averaging
    return vec3<f32>(slope * k, lost * k * k);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color.rgb;
    let dist = length(view.world_position - in.world_position.xyz);
    let n0 = pbr_input.world_normal;
    // surface frame: east is +X and north is -Z in the render frame (true near the camera, where it matters)
    let t = normalize(vec3<f32>(1.0, 0.0, 0.0) - n0 * n0.x);
    let b = normalize(cross(n0, t));
    let uvm = in.uv_b; // metres: u east, v south

    // detail (sampled unconditionally: texture sampling needs uniform control flow)
    let near = params.detail.x;
    let fade = (1.0 - smoothstep(params.detail.y, params.detail.z, dist)) * near;
    let rock_w = smoothstep(0.22, 0.42, 1.0 - clamp(n0.y, 0.0, 1.0));
    // three layers of ground, each handing over to the next before its repeats start to show
    let f1 = 1.0 - smoothstep(25.0, 160.0, dist);
    let f2 = 1.0 - smoothstep(120.0, 700.0, dist);
    let g1 = lum(textureSample(ground_tex, ground_smp, laid(uvm, LAY1)).rgb) / params.means.x;
    let g2 = lum(textureSample(ground_tex, ground_smp, laid(uvm, LAY2)).rgb) / params.means.x;
    let g3 = lum(textureSample(ground_tex, ground_smp, laid(uvm, LAY3)).rgb) / params.means.x;
    let r1 = lum(textureSample(rock_tex, rock_smp, uvm / params.scales.x).rgb) / params.means.y;
    // tufts, patches and swathes that never repeat within the period
    let foot = max(length(dpdx(uvm)), length(dpdy(uvm)));
    let p8 = patches(uvm, 8.0, foot);
    let p32 = patches(uvm, 32.0, foot);
    let p128 = patches(uvm, 128.0, foot);
    let g_mod = mix(1.0, g1, 0.75 * f1) * mix(1.0, g2, 0.65 * f2) * mix(1.0, g3, 0.45)
        * (1.0 + 0.30 * p8 + 0.34 * p32 + 0.26 * p128);
    let m = clamp(mix(g_mod, r1 * (1.0 + 0.3 * p32), rock_w), 0.35, 2.0);
    // some patches dry to straw, others stay lush; only where the ground is green to begin with
    let green = clamp((base.g - max(base.r, base.b)) * 14.0 + 0.35, 0.0, 1.0) * (1.0 - rock_w);
    let dry = clamp(p32 * 0.9 + p128 * 0.8 + (g2 - 1.0) * 0.35 * f2, -1.0, 1.0) * green * fade;
    let tint = mix(vec3<f32>(1.0), select(vec3<f32>(0.80, 1.04, 0.72), vec3<f32>(1.30, 1.10, 0.86), dry > 0.0), abs(dry));
    var color = base * tint * mix(1.0, m, fade);

    let gn = laid_normal(textureSample(ground_n_tex, ground_n_smp, laid(uvm, LAY1)).xyz * 2.0 - 1.0, LAY1, f1)
        + laid_normal(textureSample(ground_n_tex, ground_n_smp, laid(uvm, LAY2)).xyz * 2.0 - 1.0, LAY2, f2);
    let rn = textureSample(rock_n_tex, rock_n_smp, uvm / params.scales.x).xyz * 2.0 - 1.0;
    let dn = normalize(mix(vec3<f32>(gn, 1.0), rn, rock_w));
    let nd = normalize(t * dn.x + b * dn.y + n0 * dn.z);
    var n = normalize(mix(pbr_input.N, nd, fade));

    // water
    let w = smoothstep(0.35, 0.65, textureSample(water_tex, water_smp, in.uv).r);
    let tm = globals.time;
    let w1 = ripples(uvm, 512.0, vec2<f32>(0.0049, 0.0018), tm, 0.55);
    let w2 = ripples(uvm, 128.0, vec2<f32>(-0.0041, 0.0093), tm, 0.8);
    let w3 = ripples(uvm, 32.0, vec2<f32>(0.0215, -0.0068), tm, 0.6);
    let s = w1.xy + w2.xy + w3.xy;
    let nw = normalize(n0 - t * s.x + b * s.y);
    n = normalize(mix(n, nw, w));
    // mostly a deep blue-green, keeping some of the tile's own colour so shallows still read
    color = mix(color, mix(vec3<f32>(0.012, 0.032, 0.04), base * 0.5, 0.3), w);
    // roughness: glassy up close; far away the ripples the mips averaged out widen the sun's glint instead
    let a0 = 0.05 * 0.05;
    let wr = sqrt(sqrt(a0 * a0 + 2.0 * (w1.z + w2.z + w3.z)));

    pbr_input.N = n;
    pbr_input.material.base_color = vec4<f32>(color, 1.0);
    pbr_input.material.perceptual_roughness = mix(pbr_input.material.perceptual_roughness, clamp(wr, 0.05, 0.6), w);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
