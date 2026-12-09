// One mip level of a UI atlas page from the level above it: the average of the four texels of its 2x2 cell, with the rounding
// Direct3D11's GenerateMips follows (`avg4` in ui_atlas.rs; PROVEN on an RTX 2060 by `lazer-oracle atlas-mip-probe`). The pass
// draws one big triangle into the level; a scissor rectangle keeps it to the cells that changed.

@group(0) @binding(0) var above: texture_2d<f32>;

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let x = f32((i << 1u) & 2u);
    let y = f32(i & 2u);
    return vec4<f32>(x * 2.0 - 1.0, 1.0 - y * 2.0, 0.0, 1.0);
}

fn avg4(a: vec4<u32>, b: vec4<u32>, c: vec4<u32>, d: vec4<u32>) -> vec4<u32> {
    let sum = a + b + c + d;
    let k = sum >> vec4<u32>(2u);
    let rest = sum & vec4<u32>(3u);
    // a rest of 2 is an exact tie: down, except for the values 15, 31, ..., 111 (below 127), which go up
    let tie_up = (k < vec4<u32>(127u)) & ((k % vec4<u32>(16u)) == vec4<u32>(15u));
    let up = (rest == vec4<u32>(3u)) | ((rest == vec4<u32>(2u)) & tie_up);
    return k + select(vec4<u32>(0u), vec4<u32>(1u), up);
}

fn texel(at: vec2<i32>) -> vec4<u32> {
    return vec4<u32>(round(textureLoad(above, at, 0) * 255.0));
}

@fragment
fn fs_main(@builtin(position) p: vec4<f32>) -> @location(0) vec4<f32> {
    let s = vec2<i32>(p.xy) * 2;
    let v = avg4(texel(s), texel(s + vec2<i32>(1, 0)), texel(s + vec2<i32>(0, 1)), texel(s + vec2<i32>(1, 1)));
    return vec4<f32>(v) / 255.0;
}
