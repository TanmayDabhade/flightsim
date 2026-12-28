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

// A line `width` metres wide where `d` (metres) is 0, faded when it would alias; `footprint` is a pixel's size
// measured across the line, which at a low angle is far smaller than along it.
fn line(d: f32, width: f32, footprint: f32) -> f32 {
    let edge = max(footprint * 0.7, 0.01);
    return (1.0 - smoothstep(width * 0.5, width * 0.5 + edge, abs(d))) * keep(width * 14.0, footprint);
}

// What paving crews leave on a strip: x darkens (seams, cracks, tar), y is fresh asphalt (0..1).
// `along` is metres down the strip, `lane` -1..1 across it; the paver laid it in six passes, each a sixth of the width.
fn paving(uvm: vec2<f32>, along: f32, lane: f32, footprint: f32) -> vec2<f32> {
    let across = (lane + 1.0) * 3.0;
    let foot_along = fwidth(along);
    // passes per metre: how fast `across` changes over the ground, from how both change over the screen
    let ux = dpdx(uvm);
    let uy = dpdy(uvm);
    let ax = dpdx(across);
    let ay = dpdy(across);
    let det = ux.x * uy.y - ux.y * uy.x;
    let slope = vec2<f32>(ax * uy.y - ay * ux.y, ay * ux.x - ax * uy.x) / select(det, 1e-9, abs(det) < 1e-9);
    let per_m = clamp(length(slope), 0.1, 0.5);
    let foot_across = fwidth(across) / per_m;
    let pass_no = clamp(floor(across), 0.0, 5.0);
    let wobble = (vnoise(vec2<f32>(along / 3.0, pass_no * 7.0)) - 0.5) * 0.05;
    let to_seam = (abs(fract(across + 0.5) - 0.5)) / per_m + wobble;
    let inner = step(0.5, across) * step(across, 5.5); // the outside edges aren't seams
    var dark = line(to_seam, 0.035, foot_across) * 0.35 * inner;

    // cracks straight across a pass or two, sealed with tar; the older ones are longer
    let cell = floor(along / 11.0);
    let at = (cell + 0.2 + 0.6 * hash(vec2<i32>(i32(cell), 11))) * 11.0;
    let bend = (vnoise(vec2<f32>(across * 2.3, cell * 5.1)) - 0.5) * 0.7 + (vnoise(vec2<f32>(across * 9.0, cell * 3.7)) - 0.5) * 0.12;
    let first = floor(hash(vec2<i32>(i32(cell), 23)) * 6.0);
    let last = first + 1.0 + floor(hash(vec2<i32>(i32(cell), 37)) * 3.0);
    let there = step(0.35, hash(vec2<i32>(i32(cell), 41))) * step(first, across) * step(across, last);
    dark = dark + line(along - at - bend, 0.045, foot_along) * 0.5 * there;

    // repairs: a rectangle cut out of one pass and filled with newer, darker asphalt, tarred round the edge
    let block = vec2<i32>(i32(floor(along / 26.0)), i32(pass_no) + 100);
    let len = 2.5 + 9.0 * hash(block + vec2<i32>(0, 50));
    let from_start = fract(along / 26.0) * 26.0 - 3.0 - 10.0 * hash(block + vec2<i32>(0, 90));
    let side = (0.5 - abs(fract(across) - 0.5)) / per_m - 0.12;
    let inside = min(min(from_start, len - from_start), side);
    let has = step(0.86, hash(block));
    let fresh = has * smoothstep(0.0, 0.04 + max(foot_along, foot_across), inside) * keep(3.0, footprint);
    dark = dark + has * line(inside, 0.05, max(foot_along, foot_across)) * 0.4;
    return vec2<f32>(dark, fresh);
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
        // asphalt: stones of every size in a darker binder, bleached a little unevenly by the weather
        let stones = fbm(uvm, 0.09, 2, footprint);
        var k = 1.0 + broad * 0.10 + grain * 0.24 + stones * 0.22;
        let strip = paving(uvm, lane.x, clamp(lane.y, -1.0, 1.0), footprint) * (1.0 - step(1.5, abs(lane.y)));
        k = k * (1.0 - strip.y * 0.2) * (1.0 - clamp(strip.x, 0.0, 0.8));
        rough = rough - strip.y * 0.05 - strip.x * 0.15;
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
        color = base * mix(1.0, k, strength);
        rough = rough - stain * 0.1;
    } else {
        // paint: scuffed, and worn through to the dark surface underneath in patches
        // in chips and scrapes no bigger than a hand, more of them in some places than others
        let wear = fbm(uvm, 0.22, 3, footprint) + broad * 0.35;
        let worn = smoothstep(0.16, 0.34, wear) * keep(0.12, footprint);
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
