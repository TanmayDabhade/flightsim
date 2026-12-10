// One sheet of the cumulus stack (see clouds.rs). Shades itself: no PBR, its own sun, sky light and haze.
//
// in.uv: metres east / north of the sheet's centre (under the camera).

#import bevy_pbr::{
    forward_io::{VertexOutput, FragmentOutput},
    mesh_view_bindings::view,
}

struct CloudParams {
    offset: vec4<f32>,
    sun: vec4<f32>,
    sun_lux: vec4<f32>,
    shape: vec4<f32>,
}

@group(#{MATERIAL_BIND_GROUP}) @binding(100) var<uniform> p: CloudParams;
@group(#{MATERIAL_BIND_GROUP}) @binding(101) var noise_tex: texture_2d<f32>;
@group(#{MATERIAL_BIND_GROUP}) @binding(102) var noise_smp: sampler;

const P0: f32 = 16384.0;
const P1: f32 = 4096.0;
const P2: f32 = 1024.0;
const PI: f32 = 3.14159265;

// The cloud field, about 0..1, at `m` metres (east, north) from the sheet centre.
fn field(m: vec2<f32>) -> f32 {
    let a = textureSample(noise_tex, noise_smp, (m + p.offset.xy) / P0).r;
    let b = textureSample(noise_tex, noise_smp, (m + p.offset.zw) / P1).g;
    let c = textureSample(noise_tex, noise_smp, (m + p.offset.zw) / P2 + vec2<f32>(0.31, 0.67)).r;
    return a * 0.58 + b * 0.30 + c * 0.12;
}

@fragment
fn fragment(in: VertexOutput, @builtin(front_facing) is_front: bool) -> FragmentOutput {
    let h = p.sun.w; // this sheet, 0 base .. 1 top
    let sun = normalize(p.sun.xyz);
    let thick = p.shape.y;
    let m = in.uv;

    // where the sun comes from, in east/north; the shadow sample looks that way through the cloud above
    let sun_en = vec2<f32>(sun.x, -sun.z);
    let shift = sun_en / max(sun.y, 0.25) * thick * (1.0 - h) * 0.6;

    let f = field(m);
    let f_sun = field(m + shift);

    // coverage sets the threshold; tops are narrower than bases, so the stack tapers into domes
    let cov = p.sun_lux.w;
    let thr = mix(0.66, 0.40, cov) + 0.11 * h * h;
    let dens = smoothstep(thr, thr + 0.09, f);
    let shadow = smoothstep(thr - 0.02, thr + 0.16, f_sun);

    let to_frag = in.world_position.xyz - view.world_position;
    let dist = length(to_frag);
    let flat_dist = length(to_frag.xz);
    let view_dir = to_frag / max(dist, 1e-3);

    // light, in exposed units: sunlight on a white diffuser, brighter toward the tops and where nothing above
    // shades it, with forward scattering lighting thin edges when looking toward the sun
    let e = view.exposure;
    let sun_l = p.sun_lux.rgb * e / PI * 0.9;
    let cos_t = dot(view_dir, sun);
    let silver = pow(max(cos_t, 0.0), 10.0) * 2.2 * (1.0 - dens * 0.75);
    let direct = sun_l * (0.30 + 0.70 * h) * (1.0 - 0.72 * shadow) * (0.85 + silver);
    let sky = vec3<f32>(0.55, 0.68, 1.0) * p.sun_lux.g * 0.2 * e / PI * 0.9 * (0.55 + 0.45 * h);
    var color = direct + sky;

    // haze toward the horizon (the atmosphere pass ran before us), and fade out before the rim
    let haze_col = vec3<f32>(0.70, 0.78, 0.92) * p.sun_lux.g * e * 0.075;
    let hz = 1.0 - exp(-flat_dist / 32000.0);
    color = mix(color, haze_col, hz * 0.8);
    var alpha = dens * p.shape.z;
    alpha = alpha * (1.0 - smoothstep(p.shape.x * 0.6, p.shape.x * 0.97, flat_dist));
    alpha = alpha * mix(1.0, 0.55, hz);
    // a sheet right at the camera would smear across the whole view: let it go as we pass through
    alpha = alpha * smoothstep(15.0, 140.0, dist);

    var out: FragmentOutput;
    out.color = vec4<f32>(color, clamp(alpha, 0.0, 1.0));
    return out;
}
