// The frame buffer effects of osu-framework's `BufferedContainer`: `sh_Blur.fs` (one direction per pass) and `sh_Grayscale.fs`.
//
// framework: osu.Framework/Resources/Shaders/sh_Blur.fs, sh_Grayscale.fs; Graphics/Containers/BufferedContainer.DrawNode.cs
// (drawBlurredFrameBuffer, drawGrayscaleFrameBuffer: the source buffer is drawn over a quad of its own size into the next buffer
// with blending off, so a pixel's texture coordinate is its centre over the buffer's size).

struct Params {
    tex_size: vec2<f32>,
    radius: i32,
    taps: i32,
    sigma: f32,
    center: f32,
    direction: vec2<f32>,
    strength: f32,
    total: f32,
    // The Gaussian weights of the taps, precomputed by the CPU (`builder::blur_weights`): tap `t` (at `x = 1.5 + 2t`)
    // is `weights[t / 4][t % 4]`, so no `exp()` runs per tap per pixel.
    weights: array<vec4<f32>, 25>,
};
@group(0) @binding(0) var<uniform> p: Params;
@group(1) @binding(0) var src: texture_2d<f32>;
@group(1) @binding(1) var smp: sampler;

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VOut {
    // one triangle over the whole target
    let uv = vec2<f32>(f32((vi << 1u) & 2u), f32(vi & 2u));
    var o: VOut;
    o.clip = vec4<f32>(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0);
    o.uv = uv;
    return o;
}

@fragment
fn fs_blur(i: VOut) -> @location(0) vec4<f32> {
    // sh_Blur.fs: the centre tap, then pairs at x = 1.5, 3.5, .. up to the radius, all normalised by the total.
    var sum = textureSampleLevel(src, smp, i.uv, 0.0) * p.center;
    for (var t = 0; t < p.taps; t += 1) {
        let x = f32(t) * 2.0 + 1.5;
        let factor = p.weights[t >> 2][t & 3];
        let off = p.direction * x / p.tex_size;
        sum += textureSampleLevel(src, smp, i.uv + off, 0.0) * factor;
        sum += textureSampleLevel(src, smp, i.uv - off, 0.0) * factor;
    }
    // `g_BackbufferDraw ? 0 : 1`: these passes draw into frame buffers, so the factor is 1
    return sum / p.total;
}

@fragment
fn fs_gray(i: VOut) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(src, smp, i.uv, 0.0);
    let gray = dot(colour.rgb, vec3<f32>(0.299, 0.587, 0.114));
    return vec4<f32>(mix(colour.rgb, vec3<f32>(gray), p.strength), colour.a);
}
