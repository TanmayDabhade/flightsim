// Terrain: aerial imagery, CC0 detail near the camera, water where the mask says so. Forward pass only.

#import bevy_pbr::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::{view, globals},
}

struct TerrainParams {
    water_rect: vec4<f32>,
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
    let fade = (1.0 - smoothstep(params.detail.y, params.detail.z, dist)) * params.detail.x;
    let rock_w = smoothstep(0.22, 0.42, 1.0 - clamp(n0.y, 0.0, 1.0));
    let g1 = textureSample(ground_tex, ground_smp, uvm / params.scales.x).rgb;
    let g2 = textureSample(ground_tex, ground_smp, uvm / params.scales.y + vec2(0.37, 0.61)).rgb;
    let r1 = textureSample(rock_tex, rock_smp, uvm / params.scales.z).rgb;
    let g_mod = (lum(g1) / params.means.x) * mix(1.0, lum(g2) / params.means.x, 0.5);
    let r_mod = lum(r1) / params.means.y;
    let m = clamp(mix(g_mod, r_mod, rock_w), 0.3, 2.2);
    var color = base * mix(1.0, m, fade);

    let gn = textureSample(ground_n_tex, ground_n_smp, uvm / params.scales.x).xyz * 2.0 - 1.0;
    let rn = textureSample(rock_n_tex, rock_n_smp, uvm / params.scales.z).xyz * 2.0 - 1.0;
    let dn = normalize(mix(gn, rn, rock_w));
    let nd = normalize(t * dn.x + b * dn.y + n0 * dn.z);
    var n = normalize(mix(pbr_input.N, nd, fade));

    // water
    let wuv = in.uv * params.water_rect.zw + params.water_rect.xy;
    let w = smoothstep(0.35, 0.65, textureSample(water_tex, water_smp, wuv).r);
    let tm = globals.time;
    let w1 = ripples(uvm, 512.0, vec2<f32>(0.0049, 0.0018), tm, 0.55);
    let w2 = ripples(uvm, 128.0, vec2<f32>(-0.0041, 0.0093), tm, 0.8);
    let w3 = ripples(uvm, 32.0, vec2<f32>(0.0215, -0.0068), tm, 0.6);
    let s = w1.xy + w2.xy + w3.xy;
    let nw = normalize(n0 - t * s.x + b * s.y);
    n = normalize(mix(n, nw, w));
    // turbid bay water: mostly a deep blue-green, keeping a little of the photo's tone so channels still read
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
