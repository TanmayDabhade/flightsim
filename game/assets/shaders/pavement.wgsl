// Pavement: the mesh's vertex colour with procedural asphalt, concrete or worn paint on top. Forward pass only.
//
// in.uv   : airport-frame metres (x east, y north)
// in.uv_b : lane coordinates, x metres along the strip, y across it (-1..1 on the strip, 9 off any strip)
//           : on buildings, uv is metres along and up the face, uv_b its material and width, color.a its height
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

// 1 inside a shape whose signed distance is `d` metres (negative inside), softened over a pixel.
fn within(d: f32, footprint: f32) -> f32 {
    return clamp(0.5 - d / max(footprint, 0.004), 0.0, 1.0);
}

// Signed distance to a box `half` metres from its middle each way.
fn slab(p: vec2<f32>, half: vec2<f32>) -> f32 {
    let d = abs(p) - half;
    return max(d.x, d.y);
}

struct Opening {
    // 1 in the pane, 1 on its frame, and a number of its own, 0..1
    pane: f32,
    frame: f32,
    id: f32,
}

// Evenly spaced windows or doors on a face `width` x `top` metres: `pitch` apart, `half` their half size, the first row's
// middle `sill` metres up. Too far off to draw one by one, they blend into their share of the wall.
fn openings(uv: vec2<f32>, width: f32, top: f32, pitch: vec2<f32>, half: vec2<f32>, sill: f32, footprint: f32) -> Opening {
    let count = max(floor((width - 0.8) / pitch.x), 1.0);
    let rows = max(floor((top - sill - half.y - 0.3) / pitch.y) + 1.0, 1.0);
    let x = (uv.x - (width - count * pitch.x) * 0.5) / pitch.x;
    let y = (uv.y - sill) / pitch.y + 0.5;
    let on = step(0.0, x) * step(x, count) * step(0.0, y) * step(y, rows);
    let p = (vec2<f32>(fract(x), fract(y)) - 0.5) * pitch;
    let d = slab(p, half);
    let near = keep(min(half.x, half.y) * 2.0, footprint);
    let share = 4.0 * half.x * half.y / (pitch.x * pitch.y);
    var o: Opening;
    o.pane = on * mix(share, within(d, footprint), near);
    o.frame = on * near * within(d - 0.12, footprint) * (1.0 - within(d, footprint));
    o.id = mix(0.5, hash(vec2<i32>(i32(floor(x)) + i32(width * 7.0), i32(floor(y)))), near);
    return o;
}

// Ribs of pressed sheet `pitch` metres apart: -1..1, 0 once they are too fine to see.
fn ribs(x: f32, pitch: f32, footprint: f32) -> f32 {
    return sin(x / pitch * 6.2832) * keep(pitch, footprint);
}

// A building face: xyz its colour, w its roughness. `skin` is airports.rs `Skin`.
fn building(base: vec3<f32>, uv: vec2<f32>, skin: i32, width: f32, top: f32, footprint: f32) -> vec4<f32> {
    let stain = fbm(uv + vec2<f32>(width * 3.0, top), 9.0, 3, footprint);
    let fine = fbm(uv, 0.5, 3, footprint);
    // rain runs down walls in streaks, and splashes dirt on the bottom metre
    let runs = (vnoise(vec2<f32>(uv.x * 1.7 + width, uv.y * 0.12)) - 0.5) * keep(0.6, footprint);
    let splash = 1.0 - 0.28 * (1.0 - smoothstep(0.2, 1.6, uv.y + stain));
    let glass = vec3<f32>(0.022, 0.034, 0.045);
    let trim = vec3<f32>(0.62, 0.62, 0.60);
    var c = base * (1.0 + stain * 0.16 + fine * 0.08);
    var rough = 0.85;
    switch skin {
        case 1, 4: {
            // sheet walls, with sliding doors in the front of a hangar
            c = c * (1.0 + ribs(uv.x, 0.45, footprint) * 0.10 + runs * 0.22) * splash;
            c = c * (1.0 - line(uv.y - 6.0, 0.06, footprint) * 0.3);
            rough = 0.6;
            if skin == 4 {
                let half = width * 0.41;
                let high = top * 0.56;
                let x = uv.x - width * 0.5;
                let leaf = half / 3.0;
                let in_leaf = fract(x / leaf + 8.0) * leaf;
                let door = within(slab(vec2<f32>(x, uv.y), vec2<f32>(half, high)), footprint);
                let lintel = within(slab(vec2<f32>(x, uv.y - high - 0.5), vec2<f32>(half + 0.6, 0.5)), footprint);
                var d = base * vec3<f32>(0.62, 0.70, 0.78) * (1.0 + ribs(uv.x, 0.9, footprint) * 0.06 + runs * 0.3 + stain * 0.15) * splash;
                // every other leaf hangs on the inner rail, in the shade of its neighbours
                d = d * (1.0 - 0.16 * step(0.5, fract(floor(x / leaf + 8.0) * 0.5)));
                d = d * (1.0 - 0.75 * line(min(in_leaf, leaf - in_leaf), 0.22, footprint));
                let panes = openings(vec2<f32>(in_leaf, uv.y), leaf, high, vec2<f32>(2.0, 40.0), vec2<f32>(0.8, 0.55), high * 0.72, footprint);
                d = mix(d, glass * 2.0, panes.pane);
                c = mix(c, d, door);
                c = mix(c, base * 0.35, lintel * (1.0 - door));
                rough = mix(rough, 0.25, panes.pane * door);
            }
        }
        case 2: {
            // rendered offices: rows of wide windows over a darker plinth
            let w = openings(uv, width, top - 0.7, vec2<f32>(3.2, 3.6), vec2<f32>(1.15, 0.8), 2.0, footprint);
            c = c * (1.0 + runs * 0.16) * splash * (1.0 - 0.2 * within(uv.y - 0.6, footprint));
            c = mix(c, trim, w.frame);
            c = mix(c, mix(glass, vec3<f32>(0.30, 0.29, 0.26), step(0.72, w.id) * 0.7), w.pane);
            c = mix(c, base * 0.6, within(abs(uv.y - top + 0.25) - 0.25, footprint));
            rough = mix(rough, 0.18, w.pane);
        }
        case 3: {
            // brick, with small windows
            let row = floor(uv.y / 0.075);
            let brick = vec2<i32>(i32(floor(uv.x / 0.23 + 0.5 * fract(row * 0.5) * 2.0)), i32(row));
            c = c * (1.0 + (hash(brick) - 0.5) * 0.4 * keep(0.16, footprint));
            let joint = abs(fract(uv.y / 0.075) - 0.5) * 0.075;
            c = mix(c, vec3<f32>(0.45, 0.42, 0.38), line(0.0375 - joint, 0.012, footprint) * 0.6 * keep(0.075, footprint));
            c = c * splash;
            let w = openings(uv, width, top * 0.7, vec2<f32>(3.0, 3.1), vec2<f32>(0.6, 0.75), 1.9, footprint);
            c = mix(c, trim, w.frame);
            c = mix(c, mix(glass, vec3<f32>(0.35, 0.33, 0.28), step(0.65, w.id) * 0.6), w.pane);
            rough = mix(0.92, 0.2, w.pane);
        }
        case 5: {
            // roof sheets, ribbed up the slope and lapped every few metres, with a clear one here and there
            let lap = fract(uv.y / 6.0) * 6.0;
            c = c * (1.0 + ribs(uv.x, 0.5, footprint) * 0.10 - line(min(lap, 6.0 - lap), 0.08, footprint) * 0.3);
            c = c * (1.0 + (vnoise(vec2<f32>(uv.x * 0.9, uv.y * 0.15)) - 0.5) * 0.25 * keep(1.0, footprint));
            let light = openings(uv, width, 400.0, vec2<f32>(9.0, 12.0), vec2<f32>(0.6, 2.6), 6.0, footprint);
            c = mix(c, vec3<f32>(0.50, 0.55, 0.55), light.pane * 0.7);
            rough = 0.55;
        }
        case 6: {
            // a wall of glass in a light frame
            let w = openings(uv, width, top - 0.9, vec2<f32>(2.4, 3.4), vec2<f32>(1.12, 1.58), 1.75, footprint);
            c = mix(c, mix(glass * 1.4, glass * 3.2, w.id), w.pane);
            rough = mix(0.5, 0.12, w.pane);
        }
        case 7, 14: {
            // cast concrete: boards' marks, stains, and the dark mouth of a shelter
            let lift = fract(uv.y / 2.4) * 2.4;
            let bay = fract(uv.x / 3.6) * 3.6;
            c = c * (1.0 - 0.25 * line(min(lift, 2.4 - lift), 0.04, footprint) - 0.2 * line(min(bay, 3.6 - bay), 0.04, footprint));
            c = c * (1.0 + runs * 0.4 + stain * 0.2) * splash;
            if skin == 14 {
                let x = (uv.x / width - 0.5) / 0.43;
                let arch = top * (0.22 + 0.62 * sqrt(max(1.0 - x * x, 0.0)));
                let side = (abs(x) - 1.0) * 0.43 * width;
                let mouth = max(uv.y - arch, side);
                c = mix(c, c * 0.6, within(mouth - 0.5, footprint));
                let leaf = abs(uv.x - width * 0.5);
                let steel = base * vec3<f32>(0.42, 0.46, 0.42) * (1.0 + stain * 0.2 + runs * 0.3) * (1.0 - 0.7 * line(leaf, 0.2, footprint))
                    * (1.0 - 0.25 * line(fract(uv.y / 2.0) * 2.0 - 1.0, 0.12, footprint));
                c = mix(c, steel, within(mouth, footprint));
            }
            rough = 0.93;
        }
        case 8: {
            // turf
            c = c * (1.0 + fbm(uv, 2.5, 4, footprint) * 0.7);
            rough = 1.0;
        }
        case 9: {
            // tiles in courses
            let course = floor(uv.y / 0.32);
            let tile = vec2<i32>(i32(floor(uv.x / 0.26 + 0.5 * fract(course * 0.5) * 2.0)), i32(course));
            c = c * (1.0 + (hash(tile) - 0.5) * 0.35 * keep(0.26, footprint));
            c = c * (1.0 - 0.4 * line(fract(uv.y / 0.32) * 0.32, 0.05, footprint));
            rough = 0.9;
        }
        case 10: {
            // felt in strips under gravel
            let strip = fract(uv.x / 2.0) * 2.0;
            c = c * (1.0 + stain * 0.08 + fbm(uv, 0.2, 2, footprint) * 0.3 - 0.2 * line(min(strip, 2.0 - strip), 0.05, footprint));
            rough = 0.95;
        }
        case 11: {
            // welded steel rings, rusting at the seams
            let ring = fract(uv.y / 2.2) * 2.2;
            let seam = line(min(ring, 2.2 - ring), 0.05, footprint);
            c = c * (1.0 - seam * 0.3 + runs * 0.18) * splash;
            c = mix(c, vec3<f32>(0.20, 0.09, 0.04), smoothstep(0.62, 0.9, vnoise(vec2<f32>(uv.x * 1.4 + width, uv.y * 0.4))) * 0.35 * keep(1.0, footprint));
            rough = 0.5;
        }
        case 12: {
            // roller doors along a sheet wall
            c = c * (1.0 + ribs(uv.x, 0.45, footprint) * 0.08 + runs * 0.22) * splash;
            let high = min(top - 1.4, 4.6) * 0.5;
            let w = openings(uv, width, high * 2.0, vec2<f32>(7.5, 50.0), vec2<f32>(2.3, high), high, footprint);
            let slats = 1.0 + ribs(uv.y, 0.3, footprint) * 0.12;
            c = mix(c, trim * 0.8, w.frame);
            c = mix(c, vec3<f32>(0.36, 0.38, 0.39) * slats * (0.85 + 0.3 * w.id) * splash, w.pane);
            rough = 0.6;
        }
        case 13: {
            // the tower's cab: glass between thin posts
            let post = min(uv.x, width - uv.x);
            c = mix(glass * 1.8, trim * 0.6, line(post, 0.3, footprint));
            rough = 0.1;
        }
        default: {
            rough = 0.6;
        }
    }
    return vec4<f32>(c, rough);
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
        // oil spots a hand to a metre across, in some bays more than others, and a faint overall weathering
        let spots = vnoise(uvm / 0.9 + vec2<f32>(11.0, 2.0)) * 0.7 + vnoise(uvm / 0.3) * 0.3;
        let stain = smoothstep(0.72, 0.95, spots + (vnoise(uvm / 14.0) - 0.5) * 0.3) * keep(0.9, footprint);
        var k = tone * (1.0 + broad * 0.10 + grain * 0.10);
        k = k * (1.0 - joint * 0.5) * (1.0 - stain * 0.22);
        color = base * mix(1.0, k, strength);
        rough = rough - stain * 0.1;
    } else if kind > 2.5 {
        let face = building(base, uvm, i32(round(lane.x)), lane.y, rubber, footprint);
        color = face.xyz;
        rough = face.w;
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
    pbr_input.material.perceptual_roughness = clamp(rough, 0.1, 1.0);

    var out: FragmentOutput;
    out.color = apply_pbr_lighting(pbr_input);
    out.color = main_pass_post_lighting_processing(pbr_input, out.color);
    return out;
}
