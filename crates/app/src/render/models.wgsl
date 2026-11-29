// Instanced low-poly models: units, buildings, trees, deposits, projectiles.

struct MIn {
    @location(0) pos: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) team: f32,
    @location(4) i_pos: vec4<f32>,     // xyz world position, w = yaw
    @location(5) i_xf: vec4<f32>,      // x = horizontal scale, y = vertical scale, z = pitch, w = roll
    @location(6) i_color: vec4<f32>,   // rgb team colour (linear), a = highlight
    @location(7) i_params: vec4<f32>,  // x = build clip height (<0 none), y = brightness, z = sway, w = mode
};

struct MOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) world: vec3<f32>,
    @location(1) normal: vec3<f32>,
    @location(2) color: vec3<f32>,
    @location(3) local_y: f32,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) highlight: f32,
    @location(6) emis: f32,
};

const MODE_NORMAL: f32 = 0.0;
const MODE_GHOST_OK: f32 = 1.0;
const MODE_GHOST_BAD: f32 = 2.0;
const MODE_FOLIAGE: f32 = 3.0;
const MODE_GLINT: f32 = 4.0;
const MODE_EMISSIVE: f32 = 5.0;

fn rotate_model(p: vec3<f32>, xf: vec4<f32>, yaw: f32) -> vec3<f32> {
    var q = p;
    // roll about the forward (X) axis
    let cr = cos(xf.w);
    let sr = sin(xf.w);
    q = vec3<f32>(q.x, q.y * cr - q.z * sr, q.y * sr + q.z * cr);
    // pitch about Z (positive raises the nose)
    let cp = cos(xf.z);
    let sp = sin(xf.z);
    q = vec3<f32>(q.x * cp - q.y * sp, q.x * sp + q.y * cp, q.z);
    // yaw about Y
    let cy = cos(yaw);
    let sy = sin(yaw);
    return vec3<f32>(cy * q.x + sy * q.z, q.y, -sy * q.x + cy * q.z);
}

fn model_world(v: MIn) -> vec3<f32> {
    var p = v.pos * vec3<f32>(v.i_xf.x, v.i_xf.y, v.i_xf.x);
    if (v.i_params.z > 0.0) {
        // wind sway, stronger toward the top
        let ph = v.i_pos.x * 0.73 + v.i_pos.z * 0.41;
        let k = v.i_params.z * max(p.y, 0.0) * max(p.y, 0.0) * 0.035;
        p.x += sin(g.eye.w * 1.6 + ph) * k;
        p.z += cos(g.eye.w * 1.3 + ph * 1.7) * k * 0.7;
    }
    return rotate_model(p, v.i_xf, v.i_pos.w) + v.i_pos.xyz;
}

// Never-explored ground hides everything standing on it: decorations are drawn
// for the whole map, and their silhouettes would otherwise give away forests and
// deposits in unexplored land. Placement ghosts are exempt.
fn hidden_by_fog(v: MIn) -> bool {
    if (g.map.w > 0.5 || v.i_params.w == MODE_GHOST_OK || v.i_params.w == MODE_GHOST_BAD) {
        return false;
    }
    let sz = vec2<i32>(i32(g.map.x), i32(g.map.y));
    let t = clamp(vec2<i32>(floor(v.i_pos.xz)), vec2<i32>(0), sz - vec2<i32>(1));
    return textureLoad(fog_tex, t, 0).r < 0.25;
}

// Degenerate clip position: every vertex of the instance collapses outside the clip volume.
const CULLED: vec4<f32> = vec4<f32>(0.0, 0.0, 2.0, 1.0);

@vertex
fn vs_model(v: MIn) -> MOut {
    var o: MOut;
    let wp = model_world(v);
    o.clip = g.view_proj * vec4<f32>(wp, 1.0);
    if (hidden_by_fog(v)) {
        o.clip = CULLED;
    }
    o.world = wp;
    let ns = v.normal / vec3<f32>(v.i_xf.x, v.i_xf.y, v.i_xf.x);
    o.normal = normalize(rotate_model(ns, v.i_xf, v.i_pos.w));
    o.color = mix(v.color, v.i_color.rgb, max(v.team, 0.0));
    o.emis = max(-v.team, 0.0);
    o.local_y = v.pos.y;
    o.params = v.i_params;
    o.highlight = v.i_color.a;
    return o;
}

@fragment
fn fs_model(i: MOut, @builtin(front_facing) front: bool) -> @location(0) vec4<f32> {
    var n = normalize(i.normal);
    if (!front) {
        n = -n;
    }
    let mode = i.params.w;
    var base = i.color;
    var alpha = 1.0;
    var emissive = vec3<f32>(0.0);

    // construction: solid below the build line, striped scaffold above
    if (i.params.x >= 0.0 && i.local_y > i.params.x) {
        let s = fract((i.world.x + i.world.z) * 1.6 + i.world.y * 2.2);
        if (s > 0.38) {
            discard;
        }
        base = vec3<f32>(0.55, 0.40, 0.22);
    } else if (i.params.x >= 0.0 && i.local_y > i.params.x - 0.06) {
        emissive = vec3<f32>(0.35, 0.28, 0.12);
    }

    // contact darkening near the ground
    let ao = mix(0.55, 1.0, clamp(i.local_y * 3.0 + 0.2, 0.0, 1.0));
    var col: vec3<f32>;
    if (mode == MODE_EMISSIVE) {
        col = base * 2.0;
    } else {
        col = shade(base, n, i.world, ao);
        // soft rim light to separate miniatures from the ground
        let v = normalize(g.eye.xyz - i.world);
        let rim = pow(1.0 - max(dot(n, v), 0.0), 3.0);
        col += base * g.sky.rgb * rim * 0.35;
    }
    col += emissive;
    col = mix(col, base * 2.2, i.emis);

    var hl = i.highlight;
    if (mode == MODE_GLINT) {
        let ph = i.world.x * 1.7 + i.world.z * 2.3;
        hl = pow(max(sin(g.eye.w * 2.6 + ph), 0.0), 12.0) * 1.2;
    }
    col += vec3<f32>(hl * 0.22);

    if (mode == MODE_GHOST_OK || mode == MODE_GHOST_BAD) {
        let tint = select(vec3<f32>(1.0, 0.25, 0.2), vec3<f32>(0.35, 1.0, 0.45), mode == MODE_GHOST_OK);
        col = mix(col, tint, 0.45);
        alpha = 0.55;
    } else {
        col = apply_fog(col * i.params.y, i.world.xz);
    }
    col = apply_haze(col, i.world);
    return out_color(tonemap(col), alpha);
}

// ----- shadow pass -----------------------------------------------------------

@vertex
fn vs_shadow(v: MIn) -> @builtin(position) vec4<f32> {
    if (hidden_by_fog(v)) {
        return CULLED;
    }
    // foundations cast the shadow of the part built so far (the scaffold above is see-through)
    var m = v;
    if (v.i_params.x >= 0.0) {
        m.pos.y = min(m.pos.y, v.i_params.x);
    }
    let wp = model_world(m);
    return g.light_vp * vec4<f32>(wp, 1.0);
}
