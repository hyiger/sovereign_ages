// Terrain (vertex colour + noise detail, slope rock, underwater tint, territory
// borders, fog of war, shadows, haze) and the animated water surface.

struct TIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

struct TOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
};

@vertex
fn vs_terrain(v: TIn) -> TOut {
    var o: TOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.world = v.pos;
    o.normal = v.normal;
    o.color = v.color;
    return o;
}

fn owner_at(t: vec2<i32>) -> vec4<f32> {
    let sz = vec2<i32>(i32(g.map.x), i32(g.map.y));
    if (t.x < 0 || t.y < 0 || t.x >= sz.x || t.y >= sz.y) {
        return vec4<f32>(0.0);
    }
    return textureLoad(terr_tex, t, 0);
}

fn same_owner(a: vec4<f32>, b: vec4<f32>) -> bool {
    return all(abs(a - b) < vec4<f32>(0.01));
}

@fragment
fn fs_terrain(i: TOut) -> @location(0) vec4<f32> {
    let n = normalize(i.normal);
    let inside = i.world.x >= 0.0 && i.world.z >= 0.0 && i.world.x <= g.map.x && i.world.z <= g.map.y;
    var base = i.color;

    // painted-board detail: two octaves of value noise
    let nz = vnoise(i.world.xz * 0.37) * 0.6 + vnoise(i.world.xz * 2.1) * 0.4;
    base *= 0.86 + nz * 0.28;

    // exposed rock on steep slopes
    let steep = smoothstep(0.42, 0.72, 1.0 - n.y);
    base = mix(base, vec3<f32>(0.24, 0.21, 0.18) * (0.85 + nz * 0.3), steep);

    // sea bed darkens and turns blue-green with depth
    let depth = -i.world.y;
    if (depth > 0.0) {
        let k = smoothstep(0.0, 1.4, depth);
        base = mix(base, base * vec3<f32>(0.30, 0.48, 0.52), k);
    }

    var col = shade(base, n, i.world, 1.0);

    // territory tint and borders
    if (inside && n.y > 0.2) {
        let uv = i.world.xz;
        let tile = vec2<i32>(floor(uv));
        let own = owner_at(tile);
        if (own.a > 0.5) {
            col = mix(col, own.rgb * 0.6, 0.10);
            let f = fract(uv);
            var dmin = 1.0;
            if (!same_owner(owner_at(tile + vec2<i32>(-1, 0)), own)) { dmin = min(dmin, f.x); }
            if (!same_owner(owner_at(tile + vec2<i32>(1, 0)), own)) { dmin = min(dmin, 1.0 - f.x); }
            if (!same_owner(owner_at(tile + vec2<i32>(0, -1)), own)) { dmin = min(dmin, f.y); }
            if (!same_owner(owner_at(tile + vec2<i32>(0, 1)), own)) { dmin = min(dmin, 1.0 - f.y); }
            if (!same_owner(owner_at(tile + vec2<i32>(-1, -1)), own)) { dmin = min(dmin, length(f)); }
            if (!same_owner(owner_at(tile + vec2<i32>(1, -1)), own)) { dmin = min(dmin, length(vec2<f32>(1.0 - f.x, f.y))); }
            if (!same_owner(owner_at(tile + vec2<i32>(-1, 1)), own)) { dmin = min(dmin, length(vec2<f32>(f.x, 1.0 - f.y))); }
            if (!same_owner(owner_at(tile + vec2<i32>(1, 1)), own)) { dmin = min(dmin, length(1.0 - f)); }
            let line = 1.0 - smoothstep(0.07, 0.13, dmin);
            let glow = (1.0 - smoothstep(0.0, 0.45, dmin)) * 0.25;
            col = mix(col, own.rgb * 1.1 + vec3<f32>(0.03), clamp(line * 0.9 + glow, 0.0, 1.0));
        }
    }

    if (inside) {
        col = apply_fog(col, i.world.xz);
    } else {
        col *= 0.6;
    }
    col = apply_haze(col, i.world);
    return out_color(tonemap(col), 1.0);
}

// ---------------------------------------------------------------------------
// Water
// ---------------------------------------------------------------------------

struct WIn {
    @location(0) pos: vec3<f32>,
    @location(1) info: vec2<f32>,
};

struct WOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) info: vec2<f32>,
};

@vertex
fn vs_water(v: WIn) -> WOut {
    var o: WOut;
    o.clip = g.view_proj * vec4<f32>(v.pos, 1.0);
    o.world = v.pos;
    o.info = v.info;
    return o;
}

@fragment
fn fs_water(i: WOut) -> @location(0) vec4<f32> {
    let t = g.eye.w;
    let p = i.world.xz;
    let depth = i.info.x;
    let outside = i.info.y > 0.5;
    if (depth <= -0.02) {
        discard;
    }

    // gentle wave normal from a few travelling sines
    let a1 = p.x * 1.10 + p.y * 0.35 + t * 1.15;
    let a2 = p.y * 1.45 - p.x * 0.55 - t * 0.95;
    let a3 = (p.x + p.y) * 3.1 + t * 2.1;
    let dx = cos(a1) * 1.10 * 0.05 - cos(a2) * 0.55 * 0.04 + cos(a3) * 3.1 * 0.012;
    let dz = cos(a1) * 0.35 * 0.05 + cos(a2) * 1.45 * 0.04 + cos(a3) * 3.1 * 0.012;
    let n = normalize(vec3<f32>(-dx, 1.0, -dz));
    let v = normalize(g.eye.xyz - i.world);
    let l = g.light_dir.xyz;

    let shallow = vec3<f32>(0.10, 0.42, 0.45);
    let deep = vec3<f32>(0.015, 0.09, 0.20);
    var water = mix(shallow, deep, smoothstep(0.05, 1.1, depth));
    if (outside) {
        let dout = max(max(-p.x, p.x - g.map.x), max(-p.y, p.y - g.map.y));
        water = mix(deep, deep * 0.6, smoothstep(6.0, 60.0, dout));
    }

    let sh = shadow_at(i.world, vec3<f32>(0.0, 1.0, 0.0));
    let ndl = max(dot(n, l), 0.0);
    let fres = pow(1.0 - max(dot(n, v), 0.0), 4.0);
    let h = normalize(l + v);
    let spec = pow(max(dot(n, h), 0.0), 120.0) * 1.6 * sh;
    var col = water * (g.sun.rgb * (0.25 + 0.45 * ndl) * mix(0.6, 1.0, sh) + g.sky.rgb * 0.6);
    col += g.sky.rgb * fres * 0.9 + g.sun.rgb * spec;

    // shoreline foam
    var foam = 0.0;
    if (!outside) {
        let wob = (vnoise(p * 3.0 + vec2<f32>(t * 0.35, -t * 0.2)) - 0.5) * 0.12;
        let band = 1.0 - smoothstep(0.0, 0.16, depth + wob);
        let pulse = 0.55 + 0.45 * sin(t * 1.8 - depth * 30.0 + vnoise(p * 1.3) * 6.0);
        foam = band * pulse;
        col = mix(col, vec3<f32>(0.85, 0.92, 0.95), foam * 0.85);
    }

    var alpha = clamp(mix(0.35, 0.93, smoothstep(0.0, 1.3, depth)) + fres * 0.25 + foam * 0.6, 0.0, 1.0);
    // fade in at the waterline to hide the hard intersection
    alpha *= smoothstep(-0.02, 0.05, depth);
    if (outside) {
        alpha = 1.0;
    } else {
        col = apply_fog(col, p);
    }
    col = apply_haze(col, i.world);
    let o = out_color(tonemap(col), alpha);
    return vec4<f32>(o.rgb * alpha, alpha);
}
