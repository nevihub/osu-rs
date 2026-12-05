// The frame buffer effects of osu-framework's `BufferedContainer`: `sh_Blur.fs` (one direction per pass) and `sh_Grayscale.fs`.
//
// framework: osu.Framework/Resources/Shaders/sh_Blur.fs, sh_Grayscale.fs; Graphics/Containers/BufferedContainer.DrawNode.cs
// (drawBlurredFrameBuffer, drawGrayscaleFrameBuffer: the source buffer is drawn over a quad of its own size into the next buffer
// with blending off, so a pixel's texture coordinate is its centre over the buffer's size).

struct Params {
    tex_size: vec2<f32>,
    radius: i32,
    sigma: f32,
    direction: vec2<f32>,
    strength: f32,
    pad: f32,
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

// sh_Blur.fs: INV_SQRT_2PI is redefined to 0.39894
fn compute_gauss(x: f32, sigma: f32) -> f32 {
    return 0.39894 * exp(-0.5 * x * x / (sigma * sigma)) / sigma;
}

@fragment
fn fs_blur(i: VOut) -> @location(0) vec4<f32> {
    var factor = compute_gauss(0.0, p.sigma);
    var sum = textureSampleLevel(src, smp, i.uv, 0.0) * factor;
    var total_factor = factor;
    for (var k = 2; k <= 200; k += 2) {
        let x = f32(k) - 0.5;
        factor = compute_gauss(x, p.sigma) * 2.0;
        total_factor += 2.0 * factor;
        sum += textureSampleLevel(src, smp, i.uv + p.direction * x / p.tex_size, 0.0) * factor;
        sum += textureSampleLevel(src, smp, i.uv - p.direction * x / p.tex_size, 0.0) * factor;
        if (k >= p.radius) {
            break;
        }
    }
    // `g_BackbufferDraw ? 0 : 1`: these passes draw into frame buffers, so the factor is 1
    return sum / total_factor;
}

@fragment
fn fs_gray(i: VOut) -> @location(0) vec4<f32> {
    let colour = textureSampleLevel(src, smp, i.uv, 0.0);
    let gray = dot(colour.rgb, vec3<f32>(0.299, 0.587, 0.114));
    return vec4<f32>(mix(colour.rgb, vec3<f32>(gray), p.strength), colour.a);
}
