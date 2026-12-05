// Instanced shape shader: one quad per instance, the shape is drawn by maths in the fragment stage.
//
// All geometry (params, aux, local) is in "space units": osu pixels for playfield shapes, window pixels for
// HUD shapes. `rot.z` is the number of screen pixels per space unit, so one pixel is 1 / unit units.
// Kinds: 0 gradient disc, 1 gradient ring, 2 chevron, 4 solid rect, 5 textured sprite or glyph, 6 soft
// glow, 7 ring arc with round caps, 8 rounded box with border and glow, 9 pie slice.
//
// Output is premultiplied alpha (blend state One, OneMinusSrcAlpha). Additive shapes output alpha 0, so
// the framebuffer gets dst + colour * alpha, osu-framework's additive blending.

struct Globals {
    vp_off: vec4<f32>, // viewport.xy, playfield offset.xy
    misc: vec4<f32>,   // playfield scale, ...
};
@group(0) @binding(0) var<uniform> g: Globals;
@group(0) @binding(1) var atlas: texture_2d<f32>;
@group(0) @binding(2) var atlas_sampler: sampler;
// Image pages 1..7 of the bind group (the renderer binds a 1x1 picture for pages that do not exist).
@group(0) @binding(3) var page1: texture_2d<f32>;
@group(0) @binding(4) var page2: texture_2d<f32>;
@group(0) @binding(5) var page3: texture_2d<f32>;
@group(0) @binding(6) var page4: texture_2d<f32>;
@group(0) @binding(7) var page5: texture_2d<f32>;
@group(0) @binding(8) var page6: texture_2d<f32>;
@group(0) @binding(9) var page7: texture_2d<f32>;

// Explicit-LOD sampling needs no derivatives, so it is valid in the non-uniform branches that choose the texture.
fn sample_slot(slot: u32, uv: vec2<f32>) -> vec4<f32> {
    switch slot {
        case 1u: { return textureSampleLevel(page1, atlas_sampler, uv, 0.0); }
        case 2u: { return textureSampleLevel(page2, atlas_sampler, uv, 0.0); }
        case 3u: { return textureSampleLevel(page3, atlas_sampler, uv, 0.0); }
        case 4u: { return textureSampleLevel(page4, atlas_sampler, uv, 0.0); }
        case 5u: { return textureSampleLevel(page5, atlas_sampler, uv, 0.0); }
        case 6u: { return textureSampleLevel(page6, atlas_sampler, uv, 0.0); }
        case 7u: { return textureSampleLevel(page7, atlas_sampler, uv, 0.0); }
        default: { return textureSampleLevel(atlas, atlas_sampler, uv, 0.0); }
    }
}

struct VIn {
    @builtin(vertex_index) vi: u32,
    @location(0) pos: vec2<f32>,
    @location(1) half_size: vec2<f32>,
    @location(2) color: vec4<f32>,
    @location(3) color2: vec4<f32>,
    @location(4) params: vec4<f32>,
    @location(5) aux: vec4<f32>,
    @location(6) rot: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) local: vec2<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) color: vec4<f32>,
    @location(3) @interpolate(flat) color2: vec4<f32>,
    @location(4) @interpolate(flat) params: vec4<f32>,
    @location(5) @interpolate(flat) aux: vec4<f32>,
    @location(6) @interpolate(flat) unit: f32,
};

@vertex
fn vs_main(i: VIn) -> VOut {
    let corner = vec2<f32>(f32(i.vi & 1u) * 2.0 - 1.0, f32(i.vi >> 1u) * 2.0 - 1.0);
    let local = corner * i.half_size;
    let off = local * i.rot.z;
    let s = i.pos + vec2<f32>(i.rot.x * off.x - i.rot.y * off.y, i.rot.y * off.x + i.rot.x * off.y);
    var o: VOut;
    o.clip = vec4<f32>(s.x / g.vp_off.x * 2.0 - 1.0, 1.0 - s.y / g.vp_off.y * 2.0, 0.0, 1.0);
    o.local = local;
    let t = corner * 0.5 + vec2<f32>(0.5);
    o.uv = mix(i.color2.xy, i.color2.zw, t);
    o.color = i.color;
    o.color2 = i.color2;
    o.params = i.params;
    o.aux = i.aux;
    o.unit = i.rot.z;
    return o;
}

fn seg_dist(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ba = b - a;
    let h = clamp(dot(pa, ba) / dot(ba, ba), 0.0, 1.0);
    return length(pa - ba * h);
}

// Straight-alpha "a over b".
fn over(a: vec4<f32>, b: vec4<f32>) -> vec4<f32> {
    let oa = a.a + b.a * (1.0 - a.a);
    if (oa <= 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>((a.rgb * a.a + b.rgb * b.a * (1.0 - a.a)) / oa, oa);
}

fn finish(c: vec4<f32>, additive: bool) -> vec4<f32> {
    return vec4<f32>(c.rgb * c.a, select(c.a, 0.0, additive));
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    let kind = u32(i.params.x + 0.5);
    let additive = i.aux.w > 0.5;
    let px = 1.0 / i.unit;
    // Coverage of a signed distance (negative inside).
    // 1 px wide linear edge, centred on the shape's edge.

    if (kind == 0u) {
        let r = length(i.local);
        let rad = i.params.y;
        let cov = clamp(0.5 - (r - rad) / px, 0.0, 1.0);
        let t = clamp(0.5 + i.local.y / (2.0 * rad), 0.0, 1.0);
        let c = mix(i.color, i.color2, t);
        return finish(vec4<f32>(c.rgb, c.a * cov), additive);
    }
    if (kind == 1u) {
        let r = length(i.local);
        let rad = i.params.y;
        let thick = i.params.z;
        let fill = i.params.w;
        let outer = clamp(0.5 - (r - rad) / px, 0.0, 1.0);
        let inside_inner = clamp(0.5 - (r - (rad - thick)) / px, 0.0, 1.0);
        let cov = outer * max(1.0 - inside_inner, fill * inside_inner);
        let t = clamp(0.5 + i.local.y / (2.0 * rad), 0.0, 1.0);
        let c = mix(i.color, i.color2, t);
        return finish(vec4<f32>(c.rgb, c.a * cov), additive);
    }
    if (kind == 2u) {
        let s = i.params.y;
        let a = vec2<f32>(-0.5, -1.0) * s;
        let b = vec2<f32>(0.5, 0.0) * s;
        let c = vec2<f32>(-0.5, 1.0) * s;
        let sd = min(seg_dist(i.local, a, b), seg_dist(i.local, c, b)) - i.params.z * 0.5;
        return finish(vec4<f32>(i.color.rgb, i.color.a * clamp(0.5 - sd / px, 0.0, 1.0)), additive);
    }
    if (kind == 4u) {
        // Axis-aligned rect: aux.yz is its half size. The quad is padded for anti-aliasing, so cover only the
        // rect itself (a pixel whose centre is inside it is fully covered).
        let q = abs(i.local) - i.aux.yz;
        let cov = clamp(0.5 - max(q.x, q.y) / px, 0.0, 1.0);
        return finish(vec4<f32>(i.color.rgb, i.color.a * cov), additive);
    }
    if (kind == 5u) {
        // aux.x chooses the texture: 0 the glyph atlas, 1..7 an image page.
        let tex = sample_slot(u32(i.aux.x + 0.5), i.uv);
        return finish(vec4<f32>(i.color.rgb * tex.rgb, i.color.a * tex.a), additive);
    }
    if (kind == 6u) {
        let r = length(i.local);
        let rad = i.params.y;
        let reach = max(i.params.z, 1e-3);
        let d = max(r - rad, 0.0);
        let k = clamp(1.0 - d / reach, 0.0, 1.0);
        return finish(vec4<f32>(i.color.rgb, i.color.a * k * k), additive);
    }
    if (kind == 7u) {
        let r = length(i.local);
        let rad = i.params.y;
        let thick = i.params.z;
        let half_ang = i.params.w;
        let soft = i.aux.x;
        let mid = rad - thick * 0.5;
        let ang = abs(atan2(i.local.y, i.local.x));
        var sd: f32;
        if (ang <= half_ang) {
            sd = abs(r - mid) - thick * 0.5;
        } else {
            // Round cap: distance to the cap centre point at the arc's end.
            let cap = vec2<f32>(cos(half_ang), sin(half_ang)) * mid;
            let p = vec2<f32>(i.local.x, abs(i.local.y));
            sd = length(p - cap) - thick * 0.5;
        }
        var cov = clamp(0.5 - sd / px, 0.0, 1.0);
        if (soft > 0.0) {
            let k = clamp(1.0 - max(sd, 0.0) / soft, 0.0, 1.0);
            cov = select(k * k, 1.0, sd <= 0.0);
        }
        return finish(vec4<f32>(i.color.rgb, i.color.a * cov), additive);
    }
    if (kind == 9u) {
        // Pie slice: params.y radius, params.w half angle; local x is along the slice's middle.
        let rad = i.params.y;
        let h = i.params.w;
        let r = length(i.local);
        let ang = abs(atan2(i.local.y, i.local.x));
        var sd: f32;
        if (ang <= h) {
            sd = r - rad;
        } else {
            let d = vec2<f32>(cos(h), sin(h));
            let q = vec2<f32>(i.local.x, abs(i.local.y));
            sd = length(q - d * clamp(dot(q, d), 0.0, rad));
        }
        return finish(vec4<f32>(i.color.rgb, i.color.a * clamp(0.5 - sd / px, 0.0, 1.0)), additive);
    }
    // kind 8: rounded box with fill, border and glow.
    let r = length(i.local);
    let hs = i.aux.yz;
    let corner = i.params.y;
    let border = i.params.z;
    let glow = i.params.w;
    let q = abs(i.local) - (hs - vec2<f32>(corner));
    let sd = length(max(q, vec2<f32>(0.0))) + min(max(q.x, q.y), 0.0) - corner;
    let cov = clamp(0.5 - sd / px, 0.0, 1.0);
    let in_inner = clamp(0.5 - (sd + border) / px, 0.0, 1.0);
    var res = vec4<f32>(0.0);
    if (glow > 0.0) {
        let k = clamp(1.0 - max(sd, 0.0) / glow, 0.0, 1.0);
        res = vec4<f32>(i.color.rgb, i.color.a * i.aux.x * select(k * k, 1.0, sd <= 0.0));
    }
    let fillc = vec4<f32>(i.color2.rgb, i.color2.a * cov);
    res = over(fillc, res);
    if (border > 0.0) {
        res = over(vec4<f32>(i.color.rgb, i.color.a * cov * (1.0 - in_inner)), res);
    }
    return finish(res, additive);
}
