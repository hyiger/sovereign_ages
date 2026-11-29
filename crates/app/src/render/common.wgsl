// Shared scene uniforms, bindings and lighting helpers (prepended to every scene shader).

struct Globals {
    view_proj: mat4x4<f32>,
    light_vp: mat4x4<f32>,
    eye: vec4<f32>,        // xyz eye position, w = real time (s)
    light_dir: vec4<f32>,  // xyz direction toward the sun, w = shadows enabled
    sun: vec4<f32>,        // rgb sun radiance, w = world size of one shadow texel
    sky: vec4<f32>,        // rgb ambient from above, w = haze start distance
    ground: vec4<f32>,     // rgb ambient from below, w = exposure
    haze: vec4<f32>,       // rgb haze colour, w = density
    map: vec4<f32>,        // x,y = map size (tiles), z = game time (s), w = reveal-all
    cam_right: vec4<f32>,  // xyz camera right, w = 1 if the target needs manual gamma
    cam_up: vec4<f32>,     // xyz camera up, w = pixels per world unit at the target distance
    screen: vec4<f32>,     // px width, height, 1/w, 1/h
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var fog_tex: texture_2d<f32>;       // r = visibility (0, 0.5, 1)
@group(0) @binding(2) var terr_tex: texture_2d<f32>;      // rgb = owner colour (sRGB-decoded), a = owned
@group(0) @binding(3) var lin_samp: sampler;
@group(0) @binding(4) var shadow_tex: texture_depth_2d;
@group(0) @binding(5) var shadow_samp: sampler_comparison;

const SHADOW_SIZE: f32 = 2048.0;

// Fog-of-war brightness at a ground position: 1 visible, ~0.5 explored, 0 unexplored.
fn fog_vis(xz: vec2<f32>) -> f32 {
    if (g.map.w > 0.5) {
        return 1.0;
    }
    let v = textureSampleLevel(fog_tex, lin_samp, xz / g.map.xy, 0.0).r;
    return select(v * 1.0, mix(0.5, 1.0, (v - 0.5) * 2.0), v >= 0.5);
}

// Apply fog of war: explored-but-unseen land is dimmed and desaturated (the
// "remembered" map), unexplored land fades to a deep slate rather than pure black.
fn apply_fog(col: vec3<f32>, xz: vec2<f32>) -> vec3<f32> {
    let v = fog_vis(xz);
    let slate = vec3<f32>(0.010, 0.013, 0.020);
    let lum = dot(col, vec3<f32>(0.2126, 0.7152, 0.0722));
    let remembered = mix(vec3<f32>(lum), col, 0.5) * 0.4 + slate * 0.3;
    if (v >= 0.5) {
        return mix(remembered, col, (v - 0.5) * 2.0);
    }
    return mix(slate, remembered, v * 2.0);
}

// Shadow factor (1 = lit) with a 3x3 PCF kernel.
fn shadow_at(world: vec3<f32>, n: vec3<f32>) -> f32 {
    if (g.light_dir.w < 0.5) {
        return 1.0;
    }
    let p = g.light_vp * vec4<f32>(world + n * (g.sun.w * 1.5), 1.0);
    let ndc = p.xyz / p.w;
    let uv = vec2<f32>(ndc.x * 0.5 + 0.5, -ndc.y * 0.5 + 0.5);
    if (uv.x <= 0.0 || uv.x >= 1.0 || uv.y <= 0.0 || uv.y >= 1.0 || ndc.z >= 1.0) {
        return 1.0;
    }
    let d = ndc.z - 0.0008;
    let k = 1.0 / SHADOW_SIZE;
    var s = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            s += textureSampleCompareLevel(shadow_tex, shadow_samp, uv + vec2<f32>(f32(x), f32(y)) * k, d);
        }
    }
    return s / 9.0;
}

// Sun + hemispheric ambient.
fn shade(base: vec3<f32>, n: vec3<f32>, world: vec3<f32>, ao: f32) -> vec3<f32> {
    let l = g.light_dir.xyz;
    let ndl = max(dot(n, l), 0.0);
    var sh = 1.0;
    if (ndl > 0.0) {
        sh = shadow_at(world, n);
    }
    let hemi = mix(g.ground.rgb, g.sky.rgb, n.y * 0.5 + 0.5);
    return base * (g.sun.rgb * ndl * sh + hemi * ao);
}

// Distance haze toward the horizon colour.
fn apply_haze(col: vec3<f32>, world: vec3<f32>) -> vec3<f32> {
    let d = distance(world, g.eye.xyz);
    let f = 1.0 - exp(-max(d - g.sky.w, 0.0) * g.haze.w);
    return mix(col, g.haze.rgb, clamp(f, 0.0, 0.9));
}

// Gentle filmic shoulder so bright surfaces do not clip harshly.
fn tonemap(c: vec3<f32>) -> vec3<f32> {
    let x = max(c * g.ground.w, vec3<f32>(0.0));
    let k = 0.72;
    let s = k + (1.0 - k) * (1.0 - exp(-(x - k) / (1.0 - k)));
    return select(x, s, x > vec3<f32>(k));
}

fn out_color(c: vec3<f32>, a: f32) -> vec4<f32> {
    var col = c;
    if (g.cam_right.w > 0.5) {
        col = pow(max(col, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.2));
    }
    return vec4<f32>(col, a);
}

fn hash12(p: vec2<f32>) -> f32 {
    var p3 = fract(vec3<f32>(p.xyx) * 0.1031);
    p3 += dot(p3, p3.yzx + 33.33);
    return fract((p3.x + p3.y) * p3.z);
}

fn vnoise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash12(i);
    let b = hash12(i + vec2<f32>(1.0, 0.0));
    let c = hash12(i + vec2<f32>(0.0, 1.0));
    let d = hash12(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}
