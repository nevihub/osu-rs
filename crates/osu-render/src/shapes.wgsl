// Instanced shape shader: one quad per instance, the shape is drawn by maths in the fragment stage.
// Kinds: 0 disc with border, 1 ring, 2 chevron arrow, 3 spinner, 4 solid rect, 5 textured (glyphs, skin
// sprites later), 6 soft glow.

struct Globals {
    vp_off: vec4<f32>, // viewport.xy, playfield offset.xy
    misc: vec4<f32>,   // playfield scale, ...
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;

struct VIn {
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) color2: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) rot: vec2<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) color2: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
};

@vertex
fn vs_main(i: VIn) -> VOut {
    let corner = vec2<f32>(f32(i.vi & 1u) * 2.0 - 1.0, f32(i.vi >> 1u) * 2.0 - 1.0);
    let local = corner * i.half_size;
    let s = i.pos + vec2<f32>(i.rot.x * local.x - i.rot.y * local.y, i.rot.y * local.x + i.rot.x * local.y);
    var o: VOut;
    o.clip = vec4<f32>(s.x / g.vp_off.x * 2.0 - 1.0, 1.0 - s.y / g.vp_off.y * 2.0, 0.0, 1.0);
    o.local = local;
    let t = corner * 0.5 + vec2<f32>(0.5);
    o.uv = mix(i.color2.xy, i.color2.zw, t);
    o.color = i.color;
    o.color2 = i.color2;
    o.params = i.params;
    return o;
}

fn seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    // Sampled unconditionally: sampling inside non-uniform branches is invalid.
    let tex = textureSampleLevel(atlas, atlas_sampler, i.uv, 0.0);
    let kind = u32(i.params.x + 0.5);
    let r = length(i.local);

    if (kind == 0u) {
        let rad = i.params.y;
        let border = i.params.z;
        let grad = i.params.w;
        let outer = clamp(rad - r + 0.5, 0.0, 1.0);
        let inner = clamp(rad - border - r + 0.5, 0.0, 1.0);
        let fill = clamp(i.color.rgb * (1.0 + grad * (0.5 - r / rad)), vec3<f32>(0.0), vec3<f32>(1.0));
        let rgb = mix(i.color2.rgb, fill, inner);
        let a = mix(i.color2.a, i.color.a, inner) * outer;
        return vec4<f32>(rgb, a);
    }
    if (kind == 1u) {
        let rad = i.params.y;
        let thick = i.params.z;
        let outer = clamp(rad - r + 0.5, 0.0, 1.0);
        let ring = outer * clamp(r - (rad - thick) + 0.5, 0.0, 1.0);
        let fill = outer * i.params.w;
        return vec4<f32>(i.color.rgb, max(ring, fill) * i.color.a);
    }
    if (kind == 2u) {
        let s = i.params.y;
        let a = vec2<f32>(-0.35, -0.55) * s;
        let b = vec2<f32>(0.35, 0.0) * s;
        let c = vec2<f32>(-0.35, 0.55) * s;
        let sd = min(seg_dist(i.local, a, b), seg_dist(i.local, c, b)) - 0.13 * s;
        return vec4<f32>(i.color.rgb, clamp(0.5 - sd, 0.0, 1.0) * i.color.a);
    }
    if (kind == 3u) {
        let rad = i.params.y;
        let prog = i.params.z;
        let outer = clamp(rad - r + 0.5, 0.0, 1.0);
        let ring = outer * clamp(r - (rad - 4.0) + 0.5, 0.0, 1.0);
        let fill = clamp(rad * prog - r + 0.5, 0.0, 1.0) * 0.45;
        let ang = atan2(i.local.y, i.local.x);
        let k = ang / 0.7853982;
        let f = abs(fract(k + 0.5) - 0.5) * 0.7853982 * r;
        let band = clamp(r - 0.78 * rad + 0.5, 0.0, 1.0) * clamp(0.93 * rad - r + 0.5, 0.0, 1.0);
        let tick = clamp(2.5 - f, 0.0, 1.0) * band;
        let marker = clamp(4.5 - abs(i.local.y), 0.0, 1.0) * step(0.0, i.local.x)
            * clamp(r - 0.55 * rad + 0.5, 0.0, 1.0) * clamp(0.93 * rad - r + 0.5, 0.0, 1.0);
        let line = max(ring, max(tick, marker));
        let rgb = mix(i.color.rgb, vec3<f32>(1.0), line);
        return vec4<f32>(rgb, max(fill, line) * i.color.a);
    }
    if (kind == 4u) {
        return i.color;
    }
    if (kind == 5u) {
        return vec4<f32>(i.color.rgb * tex.rgb, i.color.a * tex.a);
    }
    // kind 6: soft glow
    let t = clamp(1.0 - r / i.params.y, 0.0, 1.0);
    return vec4<f32>(i.color.rgb, i.color.a * t * t * (3.0 - 2.0 * t));
}
