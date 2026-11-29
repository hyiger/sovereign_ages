// Terrain: per-vertex colour + normal lighting, fog-of-war and territory overlays.

struct Globals {
    view_proj: mat4x4<f32>,
    light_dir: vec4<f32>,      // xyz = direction toward the light
    map_size: vec4<f32>,       // x = width, y = height (tiles), z = time (s), w = reveal-all flag
    eye: vec4<f32>,
};

@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var fog_tex: texture_2d<f32>;       // r = visibility (0, 0.5, 1)
@group(0) @binding(2) var terr_tex: texture_2d<f32>;      // rgba = owner colour, a = owned flag
@group(0) @binding(3) var samp: sampler;

struct VIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

@vertex
fn vs_main(v: VIn) -> VOut {
    var o: VOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.world = v.pos;
    o.normal = v.normal;
    o.color = v.color;
    return o;
}

fn owner_at(t: vec2<i32>) -> vec4<f32> {
    let sz = vec2<i32>(i32(g.map_size.x), i32(g.map_size.y));
    let c = clamp(t, vec2<i32>(0, 0), sz - vec2<i32>(1, 1));
    return textureLoad(terr_tex, c, 0);
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let n = normalize(i.normal);
    let l = normalize(g.light_dir.xyz);
    let diffuse = max(dot(n, l), 0.0);
    var col = i.color * (0.42 + 0.68 * diffuse);

    // territory tint and borders
    let uv = i.world.xz;
    let tile = vec2<i32>(floor(uv));
    let own = owner_at(tile);
    if (own.a > 0.5) {
        col = mix(col, own.rgb, 0.10);
        let f = fract(uv);
        let edge = 0.12;
        var border = false;
        if (f.x < edge && any(owner_at(tile + vec2<i32>(-1, 0)) != own)) { border = true; }
        if (f.x > 1.0 - edge && any(owner_at(tile + vec2<i32>(1, 0)) != own)) { border = true; }
        if (f.y < edge && any(owner_at(tile + vec2<i32>(0, -1)) != own)) { border = true; }
        if (f.y > 1.0 - edge && any(owner_at(tile + vec2<i32>(0, 1)) != own)) { border = true; }
        if (border) {
            col = mix(col, own.rgb, 0.85);
        }
    }

    // fog of war (bilinear-filtered for soft edges)
    if (g.map_size.w < 0.5) {
        let fuv = uv / g.map_size.xy;
        let v = textureSampleLevel(fog_tex, samp, fuv, 0.0).r;
        let k = select(0.0, mix(0.45, 1.0, (v - 0.5) * 2.0), v >= 0.5);
        let k2 = select(k, v * 0.9, v < 0.5);
        col = col * max(k2, 0.0);
    }
    return vec4<f32>(col, 1.0);
}
