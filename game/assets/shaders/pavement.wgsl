// Pavement: the mesh's vertex colour with procedural asphalt, concrete or worn paint on top. Forward pass only.
//
// in.uv   : airport-frame metres (x east, y north)
// in.uv_b : lane coordinates, x metres along the strip, y across it (-1..1 on the strip, 9 off any strip)
// in.color.a : tyre rubber laid down here (runway touchdown zones), 0..1

#import bevy_pbr::{
    pbr_fragment::pbr_input_from_standard_material,
    pbr_functions::{apply_pbr_lighting, main_pass_post_lighting_processing},
    forward_io::{VertexOutput, FragmentOutput},
}

struct PavementParams {
    kind: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> params: PavementParams;

fn hash(i: vec2<i32>) -> f32 {
    var h = (bitcast<u32>(i.x) * 0x8da6b343u) ^ (bitcast<u32>(i.y) * 0xd8163841u);
    h = (h ^ (h >> 13u)) * 0x5bd1e995u;
    h = h ^ (h >> 15u);
    return f32(h) * (1.0 / 4294967295.0);
}

// Smooth value noise, 0..1.
fn vnoise(p: vec2<f32>) -> f32 {
    let i = vec2<i32>(floor(p));
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2<i32>(1, 0));
    let c = hash(i + vec2<i32>(0, 1));
    let d = hash(i + vec2<i32>(1, 1));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

// How much of a feature `wavelength` metres across survives a pixel `footprint` metres wide: 1 when it spans
// several pixels, 0 once it would alias.
fn keep(wavelength: f32, footprint: f32) -> f32 {
    return smoothstep(1.5, 4.0, wavelength / max(footprint, 1e-4));
}

// Fractal noise centred on 0 (about -0.5..0.5), octaves from `wavelength` down, each faded by the footprint.
fn fbm(p: vec2<f32>, wavelength: f32, octaves: i32, footprint: f32) -> f32 {
    var sum = 0.0;
    var amp = 0.5;
    var wl = wavelength;
    var q = p / wavelength;
    for (var o = 0; o < octaves; o = o + 1) {
        sum = sum + (vnoise(q) - 0.5) * amp * keep(wl, footprint);
        q = q * 2.03 + vec2<f32>(17.1, 9.7);
        wl = wl * 0.5;
        amp = amp * 0.5;
    }
    return sum * 2.0;
}

// Thin dark lines where a noise field crosses its midpoint (sealed cracks), faded when they'd alias.
fn cracks(p: vec2<f32>, scale: f32, width: f32, footprint: f32) -> f32 {
    let n = vnoise(p / scale) + 0.35 * vnoise(p / (scale * 0.37) + vec2<f32>(5.2, 1.3));
    let d = abs(n - 0.68);
    let line = 1.0 - smoothstep(width * 0.5, width, d);
    // only some stretches are cracked
    let zone = smoothstep(0.55, 0.75, vnoise(p / (scale * 3.0) + vec2<f32>(31.0, 7.0)));
    return line * zone * keep(scale * width * 6.0, footprint);
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    var pbr_input = pbr_input_from_standard_material(in, is_front);
    let base = pbr_input.material.base_color.rgb;
    let uvm = in.uv;
    let lane = in.uv_b;
    let rubber = in.color.a;
    let footprint = max(length(dpdx(uvm)), length(dpdy(uvm)));
    let kind = params.kind.x;
    let strength = params.kind.y;

    var color = base;
    var rough = pbr_input.material.perceptual_roughness;

    // shared: broad tone variation (weathering, resurfacing) and fine aggregate grain
    let broad = fbm(uvm, 40.0, 3, footprint);
    let grain = fbm(uvm, 0.35, 4, footprint);

    if kind < 0.5 {
        // asphalt
        var k = 1.0 + broad * 0.16 + grain * 0.14;
        // patched / resealed blotches: a touch darker and smoother
        let repair = smoothstep(0.62, 0.68, vnoise(uvm / 14.0 + vec2<f32>(3.0, 8.0))) * keep(6.0, footprint);
        k = k * (1.0 - repair * 0.22);
        rough = rough - repair * 0.08;
        // sealed cracks: tar lines, darker than the surface
        k = k * (1.0 - cracks(uvm, 9.0, 0.035, footprint) * 0.45);
        // on a strip: wear and polish along the middle, where the wheels run
        let on_lane = 1.0 - step(1.5, abs(lane.y));
        let mid = exp(-(lane.y * lane.y) / (0.18 * 0.18)) * on_lane;
        k = k * (1.0 - mid * 0.07);
        // tyre rubber: long dark streaks along the runway, laid where the vertex alpha says touchdowns happen
        let streak = vnoise(vec2<f32>(lane.x / 35.0, lane.y * 26.0)) * 0.6
            + vnoise(vec2<f32>(lane.x / 9.0, lane.y * 70.0 + 4.0)) * 0.4;
        let streak_keep = keep(0.5, footprint * 2.0);
        let r = rubber * on_lane * mix(0.6, smoothstep(0.25, 0.85, streak) * 1.4, streak_keep);
        k = k * (1.0 - clamp(r, 0.0, 1.0) * 0.55);
        rough = rough - clamp(r, 0.0, 1.0) * 0.18;
        color = base * mix(1.0, k, strength);
    } else if kind < 1.5 {
        // concrete: slabs with joints, each slab a slightly different tone, stains here and there
        let slab = params.kind.z;
        let cell = floor(uvm / slab);
        let tone = 0.92 + 0.14 * hash(vec2<i32>(cell));
        let f = fract(uvm / slab);
        let edge = min(min(f.x, 1.0 - f.x), min(f.y, 1.0 - f.y)) * slab; // metres to the nearest joint
        let joint = (1.0 - smoothstep(0.03, 0.07, edge)) * keep(0.4, footprint);
        let stain = smoothstep(0.58, 0.8, vnoise(uvm / 7.0 + vec2<f32>(11.0, 2.0)) + broad * 0.2);
        var k = tone * (1.0 + broad * 0.10 + grain * 0.10);
        k = k * (1.0 - joint * 0.5) * (1.0 - stain * 0.35 * keep(3.0, footprint));
        k = k * (1.0 - cracks(uvm, 11.0, 0.03, footprint) * 0.3);
        color = base * mix(1.0, k, strength);
        rough = rough - stain * 0.1;
    } else {
        // paint: scuffed, and worn through to the dark surface underneath in patches
        let wear = fbm(uvm, 2.5, 4, footprint) + grain * 0.5;
        let worn = smoothstep(0.18, 0.42, wear) * keep(1.0, footprint);
        let under = vec3<f32>(0.035, 0.035, 0.037);
        let scuff = 1.0 + broad * 0.12 + grain * 0.10;
        color = mix(base * scuff, under, worn * 0.75 * strength);
        rough = mix(rough, 0.88, worn);
    }

    pbr_input.material.base_color = vec4<f32>(max(color, vec3<f32>(0.0)), 1.0);
    pbr_input.material.perceptual_roughness = clamp(rough, 0.3, 1.0);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
