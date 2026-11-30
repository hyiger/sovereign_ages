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

// One travelling ripple: slope (d/dx, d/dz) of a sine wave along `dir` with
// wavenumber `k` and slope amplitude `amp`, faded out once a wavelength covers
// fewer than ~12 pixels (`fw` = world units per pixel): it would alias, and
// distant regular ripples read as stripes in the sun's reflection.
fn ripple(p: vec2<f32>, t: f32, dir: vec2<f32>, k: f32, speed: f32, amp: f32, fw: f32) -> vec2<f32> {
    let wl = 6.2832 / k;
    let fade = 1.0 - smoothstep(wl / 16.0, wl / 8.0, fw);
    return dir * (cos(dot(dir, p) * k + t * speed) * amp * fade);
}

@fragment
fn fs_water(i: WOut) -> @location(0) vec4<f32> {
    let t = g.eye.w;
    let p = i.world.xz;
    let depth = i.info.x;
    let outside = i.info.y > 0.5;
    // world units covered by one pixel (taken before any discard: derivatives need uniform flow)
    let fw = length(fwidth(p));
    if (depth <= -0.02) {
        discard;
    }

    // ripple normal: five waves in different directions with non-harmonic
    // wavelengths (quasi-periodic, so the glint never forms a regular lattice)
    var d = ripple(p, t, vec2<f32>(0.94, 0.34), 0.90, 1.0, 0.030, fw);
    d += ripple(p, t, vec2<f32>(-0.42, 0.91), 1.37, 1.3, 0.024, fw);
    d += ripple(p, t, vec2<f32>(0.62, -0.78), 2.13, 1.7, 0.018, fw);
    d += ripple(p, t, vec2<f32>(-0.87, -0.49), 3.31, 2.2, 0.013, fw);
    d += ripple(p, t, vec2<f32>(0.17, 0.98), 4.70, 2.8, 0.010, fw);
    // far away the sea calms down: regular ripples would read as a lattice in the sun's reflection
    d *= 1.0 - smoothstep(70.0, 150.0, distance(i.world, g.eye.xyz));
    let dx = d.x;
    let dz = d.y;
    let n = normalize(vec3<f32>(-dx, 1.0, -dz));
    let v = normalize(g.eye.xyz - i.world);
    let l = g.light_dir.xyz;

    let shallow = vec3<f32>(0.07, 0.34, 0.40);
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
    // sun glint: tight on resolvable ripples, a broad dim sheen where the
    // water is too far away for ripples (a tight lobe on flat water would be one hot spot)
    let rough = smoothstep(0.08, 0.8, fw);
    let spec = pow(max(dot(n, h), 0.0), mix(180.0, 40.0, rough)) * mix(0.3, 0.08, rough) * sh;
    var col = water * (g.sun.rgb * (0.25 + 0.45 * ndl) * mix(0.6, 1.0, sh) + g.sky.rgb * 0.6);
    col += g.sky.rgb * fres * 0.6 + g.sun.rgb * spec;

    // shoreline foam
    var foam = 0.0;
    if (!outside) {
        let wob = (vnoise(p * 3.0 + vec2<f32>(t * 0.35, -t * 0.2)) - 0.5) * 0.12;
        let band = 1.0 - smoothstep(0.0, 0.16, depth + wob);
        let pulse = 0.55 + 0.45 * sin(t * 1.8 - depth * 30.0 + vnoise(p * 1.3) * 6.0);
        foam = band * pulse;
        col = mix(col, vec3<f32>(0.85, 0.92, 0.95), foam * 0.85);
    }

    var alpha = clamp(mix(0.5, 1.0, smoothstep(0.0, 1.0, depth)) + fres * 0.25 + foam * 0.6, 0.0, 1.0);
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
