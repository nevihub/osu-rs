// Slider body. Every pixel is shaded exactly once per slider: a depth pre-pass keeps the fragment
// with the smallest distance from the path centre line, the colour pass only passes that fragment.
// Each slider owns a slice of the depth range so a later slider always draws over an earlier one.

struct Globals {
    vp_off: vec4<f32>, // viewport.xy, playfield offset.xy
    misc: vec4<f32>,   // playfield scale, ...
};
@group(0) @binding(0) var<uniform> g: Globals;

const AA_PAD_PX: f32 = 1.5;

struct VIn {
    @location(0) p: vec2<f32>,
    @location(1) a: vec2<f32>,
    @location(2) q: vec2<f32>,
    @location(3) arc: f32,
    @location(4) color: vec4<f32>,
    @location(5) head: vec2<f32>,
    @location(6) tail: vec2<f32>,
    @location(7) arcs: vec2<f32>,
    @location(8) misc: vec4<f32>, // radius, depth base, depth scale, border fraction
    @location(9) body: vec4<f32>,
    @location(10) inner: vec4<f32>,
    @location(11) ramp: vec4<f32>,
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) q: vec2<f32>,
    @location(1) arc: f32,
    @location(2) w: vec2<f32>,
    @location(3) @interpolate(flat) color: vec4<f32>,
    @location(4) @interpolate(flat) head: vec2<f32>,
    @location(5) @interpolate(flat) tail: vec2<f32>,
    @location(6) @interpolate(flat) arcs: vec2<f32>,
    @location(7) @interpolate(flat) misc: vec4<f32>,
    @location(8) @interpolate(flat) body: vec4<f32>,
    @location(9) @interpolate(flat) inner: vec4<f32>,
    @location(10) @interpolate(flat) ramp: vec4<f32>,
};

@vertex
fn vs_main(i: VIn) -> VOut {
    let scale = g.misc.x;
    let rad = i.misc.x;
    let rp = rad + AA_PAD_PX / scale;
    // Cap discs carry an arc sentinel and are centred on the head or tail point of the instance.
    var p = i.p;
    if (i.arc > 2e30) {
        p = i.head;
    } else if (i.arc < -2e30) {
        p = i.tail;
    }
    let w = p + i.a * rp;
    let s = g.vp_off.zw + w * scale;
    var o: VOut;
    o.clip = vec4<f32>(s.x / g.vp_off.x * 2.0 - 1.0, 1.0 - s.y / g.vp_off.y * 2.0, 0.0, 1.0);
    o.q = i.q * (rp / rad);
    o.arc = i.arc;
    o.w = w;
    o.color = i.color;
    o.head = i.head;
    o.tail = i.tail;
    o.arcs = i.arcs;
    o.misc = i.misc;
    o.body = i.body;
    o.inner = i.inner;
    o.ramp = i.ramp;
    return o;
}

// lazer: LegacySliderBody.LegacyDrawableSliderPath.ColourAt. `p` is 0 at the outer edge of the path and 1 on the
// centre line. The colours are interpolated directly in the (gamma) values, as LegacyUtils.InterpolateNonLinear does.
fn legacy_colour(p: f32, i: VOut) -> vec4<f32> {
    let shadow = i.ramp.x;
    let border = i.ramp.y;
    if (p <= shadow) {
        return vec4<f32>(0.0, 0.0, 0.0, i.ramp.z * (p / shadow));
    }
    if (p <= border) {
        return i.color;
    }
    return mix(i.body, i.inner, (p - border) / (1.0 - border));
}

// lazer: SmoothPath.validateTexture stores `ColourAt(i / (w - 1))` in `w` texels and the draw samples them with linear filtering and
// clamping (texel centres at `(i + 0.5) / w`), so a step in `ColourAt` (the border's edge) is spread over one texel.
fn legacy_texel_colour(u: f32, i: VOut) -> vec4<f32> {
    let w = 2.0 * floor(max(i.misc.x, 1.0));
    let t = clamp(u * w - 0.5, 0.0, w - 1.0);
    let k = min(floor(t), w - 2.0);
    let c0 = legacy_colour(k / (w - 1.0), i);
    let c1 = legacy_colour((k + 1.0) / (w - 1.0), i);
    return mix(c0, c1, t - k);
}

fn dist_norm(i: VOut) -> f32 {
    var d = length(i.q);
    // Outside the visible arc range the body ends in a round cap around the head or tail point.
    if (i.arc < i.arcs.x) {
        d = length(i.w - i.tail) / i.misc.x;
    } else if (i.arc > i.arcs.y) {
        d = length(i.w - i.head) / i.misc.x;
    }
    return d;
}

// `mode` is `ramp.w`: 1 radial ramp, 2 lazer's path texture edge, 3 both. lazer's triangles stop at the path's edge (no
// coverage outside the radius, the fragment is a hit at its pixel centre); the edge's softness is the texture's own alpha ramp
// (`lazer_texture_alpha`).
fn coverage(d: f32, rad: f32, mode: f32) -> f32 {
    let from_edge = (1.0 - d) * rad * g.misc.x;
    if (mode > 1.5) {
        return select(0.0, 1.0, from_edge > 0.0);
    }
    return clamp(from_edge + 0.5, 0.0, 1.0);
}

// lazer: osu-framework SmoothPath.validateTexture: a 1D texture of `w = 2 * (int)max(PathRadius, 1)` texels, texel `i` at position
// `i / (w - 1)` (0 at the outer edge, 1 on the centre line) with alpha `min(position / aa_portion, 1)`, aa_portion 0.02, sampled
// with linear filtering and clamping at the ends (texel centres at `(i + 0.5) / w`). `u` is the position, `rad` the PathRadius.
fn lazer_texture_alpha(u: f32, rad: f32) -> f32 {
    let w = 2.0 * floor(max(rad, 1.0));
    let k = 1.0 / (0.02 * (w - 1.0));
    let t = u * w - 0.5;
    if (t <= 0.0) {
        return 0.0;
    }
    let i = floor(t);
    return mix(min(i * k, 1.0), min((i + 1.0) * k, 1.0), t - i);
}

fn depth_of(d: f32, misc: vec4<f32>) -> f32 {
    return misc.y + clamp(d, 0.0, 1.0) * misc.z;
}

// The cap discs share a draw call with the body and come first in it. All fragments of the anti-aliasing
// fringe (d > 1) have the same depth, and among equal depths the fragment drawn first wins. A cap fragment is
// therefore pushed back by two thousandths of the slider's depth slice (the gap between two slices is larger), so
// the body wins those ties and a cap shows only where it is the nearest, as when the caps were drawn after the
// body.
fn cap_bias(arc: f32, misc: vec4<f32>) -> f32 {
    return select(0.0, misc.z * 2e-3, abs(arc) > 2e30);
}

struct DepthOut {
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_depth(i: VOut) -> DepthOut {
    let d = dist_norm(i);
    if (coverage(d, i.misc.x, i.ramp.w) <= 0.0) {
        discard;
    }
    var o: DepthOut;
    o.depth = depth_of(d, i.misc) + cap_bias(i.arc, i.misc);
    return o;
}

struct ColorOut {
    @location(0) color: vec4<f32>,
    @builtin(frag_depth) depth: f32,
};

@fragment
fn fs_color(i: VOut) -> ColorOut {
    let d = dist_norm(i);
    let cov = coverage(d, i.misc.x, i.ramp.w);
    if (cov <= 0.0) {
        // Outside the body: transparent black at the far depth fails LessEqual against any pre-pass depth
        // (every slider slice ends below 1.0), so the fragment blends nothing and marks no stencil, exactly
        // like the discard it replaces, while letting the hardware early-z the pixel instead of killing it late.
        var o: ColorOut;
        o.color = vec4<f32>(0.0);
        o.depth = 1.0;
        return o;
    }
    // lazer: ArgonSliderBody / DrawableSliderPath.ColourAt: the outer `border fraction` of the radius is
    // the border colour, the rest the body colour. One pixel of blend between the two.
    let edge = (1.0 - d) * i.misc.x * g.misc.x; // screen pixels from the outer edge
    let to_body = clamp((edge - i.misc.w * i.misc.x * g.misc.x) + 0.5, 0.0, 1.0);
    var c = mix(i.color, i.body, to_body);
    if (i.ramp.w == 1.0) {
        c = legacy_colour(clamp(1.0 - d, 0.0, 1.0), i);
    } else if (i.ramp.w == 3.0) {
        c = legacy_texel_colour(clamp(1.0 - d, 0.0, 1.0), i);
    }
    let rgb = c.rgb;
    var a = c.a * cov;
    if (i.ramp.w > 1.5) {
        a = a * lazer_texture_alpha(clamp(1.0 - d, 0.0, 1.0), i.misc.x);
    }
    var o: ColorOut;
    o.color = vec4<f32>(rgb, a);
    // Slightly nearer than the pre-pass value so the winning fragment passes LessEqual.
    // A cap fragment (bias 2e-3) passes against its own pre-pass value with a margin of 1e-4, a body fragment 1e-3.
    let margin = i.misc.z * select(1e-3, 1e-4, abs(i.arc) > 2e30);
    // lazer: Path.DrawNode.Draw takes the closest segment at a join (max of
    // the distance-from-edge field). The Classic ramp can change by a whole
    // colour in one texel. A radius-relative slack of 0.001 lets the first
    // segment hide the closer one. Allow two depth24 steps for rounding.
    let tolerance = select(margin, min(margin, 2.0 / 16777215.0), i.ramp.w == 3.0);
    o.depth = max(0.0, depth_of(d, i.misc) + cap_bias(i.arc, i.misc) - tolerance);
    return o;
}
