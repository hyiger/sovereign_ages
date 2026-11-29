// Overlays: ground decals (selection rings, blob shadows, placement tiles,
// ripples, rally dots), camera-facing billboards (health bars, particles) and
// velocity-aligned streaks (tracers). Output is premultiplied alpha.

struct OIn {
    @builtin(vertex_index) vi: u32,
    @location(0) pos_kind: vec4<f32>,  // xyz centre, w = kind
    @location(1) size: vec4<f32>,      // x,y = half extents, z = rotation, w = param
    @location(2) color: vec4<f32>,     // straight-alpha colour
    @location(3) extra: vec4<f32>,     // kind specific
};

struct OOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec4<f32>,
    @location(2) extra: vec4<f32>,
    @location(3) @interpolate(flat) kp: vec4<f32>,   // kind, param, half w, half h
    @location(4) world: vec3<f32>,
};

const K_RING: f32 = 0.0;
const K_DISC: f32 = 1.0;
const K_TILE: f32 = 2.0;
const K_BAR: f32 = 3.0;
const K_SMOKE: f32 = 4.0;
const K_GLOW: f32 = 5.0;
const K_STREAK: f32 = 6.0;
const K_RIPPLE: f32 = 7.0;
const K_DOT: f32 = 8.0;
const K_DEBRIS: f32 = 9.0;

fn corner(i: u32) -> vec2<f32> {
    var c = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, 1.0), vec2<f32>(-1.0, 1.0),
    );
    return c[i];
}

@vertex
fn vs_overlay(v: OIn) -> OOut {
    var o: OOut;
    let kind = v.pos_kind.w;
    let c = corner(v.vi % 6u);
    let center = v.pos_kind.xyz;
    let rot = v.size.z;
    let cr = cos(rot);
    let sr = sin(rot);
    let rc = vec2<f32>(c.x * cr - c.y * sr, c.x * sr + c.y * cr);
    var wp: vec3<f32>;
    if (kind == K_RING || kind == K_DISC || kind == K_TILE || kind == K_RIPPLE || kind == K_DOT) {
        // lies on the ground plane (XZ)
        wp = center + vec3<f32>(rc.x * v.size.x, 0.0, rc.y * v.size.y);
    } else if (kind == K_STREAK) {
        let dir = normalize(v.extra.xyz);
        let to_eye = normalize(g.eye.xyz - center);
        var side = cross(dir, to_eye);
        if (length(side) < 1e-4) {
            side = g.cam_right.xyz;
        }
        side = normalize(side);
        wp = center + dir * c.x * v.size.x + side * c.y * v.size.y;
    } else {
        // camera-facing billboard
        wp = center + g.cam_right.xyz * rc.x * v.size.x + g.cam_up.xyz * rc.y * v.size.y;
    }
    o.clip = g.view_proj * vec4<f32>(wp, 1.0);
    o.uv = c;
    o.color = v.color;
    o.extra = v.extra;
    o.kp = vec4<f32>(kind, v.size.w, v.size.x, v.size.y);
    o.world = wp;
    return o;
}

fn aa_step(edge: f32, x: f32, w: f32) -> f32 {
    return clamp((x - edge) / max(w, 1e-4) + 0.5, 0.0, 1.0);
}

@fragment
fn fs_overlay(i: OOut) -> @location(0) vec4<f32> {
    let kind = i.kp.x;
    let param = i.kp.y;
    let uv = i.uv;
    var col = i.color.rgb;
    var a = i.color.a;
    var additive = 0.0;
    // derivatives must be taken in uniform control flow
    let r_round = length(uv);
    let r_sq = pow(pow(abs(uv.x), 6.0) + pow(abs(uv.y), 6.0), 1.0 / 6.0);
    let r_ring = mix(r_round, r_sq, i.extra.x);
    let e_box = max(abs(uv.x), abs(uv.y));
    let w_ring = fwidth(r_ring);
    let w_round = fwidth(r_round);
    let w_box = fwidth(e_box);
    let px = fwidth(uv);

    if (kind == K_RING) {
        // ring (param = inner radius fraction); extra.x = squareness
        let r = r_ring;
        let outer = 1.0 - aa_step(0.96, r, w_ring);
        let inner = aa_step(param, r, w_ring);
        a *= outer * inner;
        // soft inner glow
        a += i.color.a * 0.18 * (1.0 - smoothstep(0.0, param, r)) * outer;
    } else if (kind == K_DISC) {
        let r = length(uv);
        a *= pow(clamp(1.0 - r * r, 0.0, 1.0), 1.5);
    } else if (kind == K_TILE) {
        let e = e_box;
        let border = aa_step(0.82, e, w_box) * (1.0 - aa_step(0.98, e, w_box));
        a *= 0.35 + border * 0.6;
    } else if (kind == K_DOT) {
        a *= 1.0 - aa_step(0.9, r_round, w_round);
    } else if (kind == K_RIPPLE) {
        // expanding rings (extra.x = phase)
        let t = g.eye.w * 0.45 + i.extra.x;
        let r = length(uv);
        var s = 0.0;
        for (var k = 0; k < 2; k++) {
            let ph = fract(t + f32(k) * 0.5);
            let d = abs(r - ph);
            s += (1.0 - smoothstep(0.0, 0.06, d)) * (1.0 - ph);
        }
        a *= s * (1.0 - smoothstep(0.85, 1.0, r));
        a *= fog_vis(i.world.xz);
    } else if (kind == K_BAR) {
        // health / progress bar: extra.x = fill, extra.yzw = background colour
        let inner = abs(uv.x) < 1.0 - px.x * 1.5 && abs(uv.y) < 1.0 - px.y * 1.5;
        let fill = (uv.x * 0.5 + 0.5) <= i.extra.x;
        if (!inner) {
            col = vec3<f32>(0.02, 0.02, 0.02);
            a = 0.9;
        } else if (fill) {
            // subtle top highlight
            col = col * (1.0 + 0.25 * step(0.2, uv.y));
            a = 1.0;
        } else {
            col = i.extra.yzw;
            a = 0.75;
        }
    } else if (kind == K_SMOKE || kind == K_DEBRIS) {
        let r = length(uv);
        var shape = clamp(1.0 - r, 0.0, 1.0);
        if (kind == K_SMOKE) {
            // billowy edge + self-shadowed underside so puffs read as volumes
            let n = vnoise(uv * 2.2 + vec2<f32>(param * 7.0, param * 3.0)) * 0.6 + vnoise(uv * 5.0 + param * 13.0) * 0.4;
            shape = smoothstep(0.0, 0.85, shape * (0.55 + n * 0.9));
            col *= mix(0.62, 1.12, clamp(uv.y * 0.5 + 0.5 + (n - 0.5) * 0.4, 0.0, 1.0));
        } else {
            shape = 1.0 - aa_step(0.75, e_box, w_box);
        }
        a *= shape;
        col *= 0.8 + 0.3 * max(g.light_dir.y, 0.0);
        a *= clamp(fog_vis(i.world.xz) * 1.5 - 0.5, 0.0, 1.0);
    } else if (kind == K_GLOW) {
        let r = length(uv);
        let core = pow(clamp(1.0 - r, 0.0, 1.0), 2.0);
        a *= core;
        additive = 0.6;
        a *= clamp(fog_vis(i.world.xz) * 1.5 - 0.5, 0.0, 1.0);
    } else if (kind == K_STREAK) {
        let fx = 1.0 - abs(uv.y);
        let fl = smoothstep(-1.0, 0.6, uv.x);
        a *= pow(clamp(fx, 0.0, 1.0), 1.5) * fl;
        additive = 0.7;
        a *= clamp(fog_vis(i.world.xz) * 1.5 - 0.5, 0.0, 1.0);
    }

    a = clamp(a, 0.0, 1.0);
    var o = out_color(col, 1.0);
    // premultiplied; `additive` lowers coverage so glows add light
    return vec4<f32>(o.rgb * a, a * (1.0 - additive));
}
