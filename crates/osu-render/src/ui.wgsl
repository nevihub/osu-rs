// UI quad shader: a port of osu-framework's Texture2D vertex shader, Texture fragment shader and the masking header.
//
// framework: osu.Framework/Resources/Shaders/sh_Texture2D.vs, sh_Texture.fs, sh_Masking.h, sh_TextureWrapping.h,
//            sh_Utils.h (blend), Graphics/Veldrid/VeldridIndexBuffer.cs (quad triangulation).
//
// One instance is one `IRenderer.DrawQuad` call: four screen-space corners, four vertex colours, texture
// coordinates, the texture rectangle, the blend range, and the index of a masking record. The instance is expanded to
// two triangles with the framework's index order (0 1 3, 2 3 1 over BL BR TR TL), so the colour interpolation of a
// quad with four different corner colours is the framework's (per triangle, in the stored colour values, no
// conversion to linear light). Output is straight alpha; the pipeline's blend state is the framework's
// `BlendingParameters.Mixture` or `.Additive`.
//
// What differs from the framework: the masking position is computed per fragment from the pixel centre instead of
// being interpolated from the vertices (the same value, the transform is affine); the scissor rectangle of the masking
// stack is tested per fragment instead of set as a hardware scissor (same pixels, one draw call). Mipmap level
// selection is computed by hand (`textureSampleLevel`), because the page is chosen in a branch.

struct Globals {
    vp_off: vec4<f32>, // viewport.xy, playfield offset.xy
    misc: vec4<f32>,
};
@group(0) @binding(0) var<uniform> g: Globals;

// The pass the quads are drawn in: the window, or a buffered container's frame buffer (framework: BufferedDrawNode.Draw, which
// pushes the projection of the container's screen-space rectangle and a viewport of the buffer's size). Positions stay in window
// pixels; the vertex stage maps them with the origin and scale, the fragment stage maps the pixel back for the masks.
struct PassParams {
    origin: vec2<f32>, // the window position of the target's top-left corner
    scale: vec2<f32>,  // target pixels per window pixel
    size: vec2<f32>,   // the target's size in pixels
    pad: vec2<f32>,    // the window pass: the viewport's offset in the surface (`Scene::view`); fragment positions are surface pixels
};
@group(3) @binding(0) var<uniform> pass_p: PassParams;

@group(1) @binding(0) var ui_sampler: sampler;
@group(1) @binding(1) var ui0: texture_2d<f32>;
@group(1) @binding(2) var ui1: texture_2d<f32>;
@group(1) @binding(3) var ui2: texture_2d<f32>;
@group(1) @binding(4) var ui3: texture_2d<f32>;
@group(1) @binding(5) var ui4: texture_2d<f32>;
@group(1) @binding(6) var ui5: texture_2d<f32>;
@group(1) @binding(7) var ui6: texture_2d<f32>;
@group(1) @binding(8) var ui7: texture_2d<f32>;

// One masking record: the fields of the framework's global uniform block that describe the current masking info,
// plus the scissor rectangle the masking stack ended with.
struct Mask {
    row0: vec4<f32>,    // g_ToMaskingSpace rows (a position is a row vector, as osuTK's Matrix3)
    row1: vec4<f32>,
    row2: vec4<f32>,
    rect: vec4<f32>,    // g_MaskingRect: left, top, right, bottom
    scissor: vec4<f32>, // x0, y0, x1, y1 in whole pixels (x1, y1 exclusive)
    p0: vec4<f32>,      // g_CornerRadius, g_CornerExponent, g_BorderThickness (already / blend range), g_MaskingBlendRange
    p1: vec4<f32>,      // g_AlphaExponent, g_EdgeOffset.xy, g_InnerCornerRadius
    p2: vec4<f32>,      // g_IsMasking, g_DiscardInner, 0, 0
    border: array<vec4<f32>, 4>, // g_BorderColour columns: top left, bottom left, top right, bottom right
};
@group(2) @binding(0) var<storage, read> masks: array<Mask>;

const UI_PAGE_SIZE: f32 = 1024.0;
const MAX_MIP: f32 = 3.0;
const LOD_BIAS: f32 = -0.9;

struct VIn {
    @location(0) pa: vec4<f32>,      // bottom left, bottom right
    @location(1) pb: vec4<f32>,      // top right, top left
    @location(2) c_bl: vec4<f32>,
    @location(3) c_br: vec4<f32>,
    @location(4) c_tr: vec4<f32>,
    @location(5) c_tl: vec4<f32>,
    @location(6) coord: vec4<f32>,   // left, top, right, bottom of the (inflated) texture coordinates
    @location(7) tex_rect: vec4<f32>,// left, top, right, bottom of the texture in its page
    @location(8) misc: vec4<f32>,    // blend range xy, triangle/shader block
    @location(9) ids: u32,           // bits 0..16 mask, 16..20 slot (15: white), 20..22 wrap S, 22..24 wrap T, 24..31 shader flags
};

struct VOut {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) tex_rect: vec4<f32>,
    @location(3) @interpolate(flat) blend_range: vec2<f32>,
    @location(4) @interpolate(flat) ids: u32,
    @location(5) @interpolate(flat) triangle: vec2<f32>,
    // The quad's masking record, read once per vertex instead of once per pixel (a storage-buffer load per field per pixel was the
    // largest cost of the shader). The w of the first two rows carry g_IsMasking and g_DiscardInner.
    @location(6) @interpolate(flat) m_row0: vec4<f32>,
    @location(7) @interpolate(flat) m_row1: vec4<f32>,
    @location(8) @interpolate(flat) m_row2: vec4<f32>,
    @location(9) @interpolate(flat) m_rect: vec4<f32>,
    @location(10) @interpolate(flat) m_scissor: vec4<f32>,
    @location(11) @interpolate(flat) m_p0: vec4<f32>,
    @location(12) @interpolate(flat) m_p1: vec4<f32>,
    // The page size in texels (.xy) and vertex-computed mip LOD (.z), asked in the vertex stage so
    // the fragment stage never switches over `textureDimensions` or computes `dpdx`/`dpdy`/`log2` per pixel.
    @location(13) @interpolate(flat) page_px: vec3<f32>,
};

// The masking record of the fragment being shaded (see `VOut`), set at the top of each fragment entry point.
struct MaskV {
    row0: vec3<f32>,
    row1: vec3<f32>,
    row2: vec3<f32>,
    rect: vec4<f32>,
    scissor: vec4<f32>,
    p0: vec4<f32>,
    p1: vec4<f32>,
    is_masking: bool,
    discard_inner: bool,
};
var<private> cur: MaskV;

fn load_mask(i: VOut) {
    cur = MaskV(i.m_row0.xyz, i.m_row1.xyz, i.m_row2.xyz, i.m_rect, i.m_scissor, i.m_p0, i.m_p1, i.m_row0.w > 0.5, i.m_row1.w > 0.5);
}

@vertex
fn vs_main(@builtin(vertex_index) vi: u32, i: VIn) -> VOut {
    // Corner of each of the six vertices: 0 BL, 1 BR, 2 TR, 3 TL; triangles (BL BR TL) and (TR TL BR).
    var order = array<u32, 6>(0u, 1u, 3u, 2u, 3u, 1u);
    var pos: vec2<f32>;
    var col: vec4<f32>;
    var uv: vec2<f32>;
    switch order[vi] {
        case 0u: { pos = i.pa.xy; col = i.c_bl; uv = vec2<f32>(i.coord.x, i.coord.w); }
        case 1u: { pos = i.pa.zw; col = i.c_br; uv = vec2<f32>(i.coord.z, i.coord.w); }
        case 2u: { pos = i.pb.xy; col = i.c_tr; uv = vec2<f32>(i.coord.z, i.coord.y); }
        default: { pos = i.pb.zw; col = i.c_tl; uv = vec2<f32>(i.coord.x, i.coord.y); }
    }
    var o: VOut;
    let tp = (pos - pass_p.origin) * pass_p.scale;
    o.clip = vec4<f32>(tp.x / pass_p.size.x * 2.0 - 1.0, 1.0 - tp.y / pass_p.size.y * 2.0, 0.0, 1.0);
    // RGB_UNIT in builder.rs reserves headroom above white. Alpha uses the full range.
    o.colour = vec4<f32>(col.rgb * (65535.0 / 32640.0), col.a);
    o.uv = uv;
    o.tex_rect = i.tex_rect;
    o.blend_range = i.misc.xy;
    o.triangle = i.misc.zw;
    o.ids = i.ids;
    let mk = masks[i.ids & 0xFFFFu];
    o.m_row0 = vec4<f32>(mk.row0.xyz, mk.p2.x);
    o.m_row1 = vec4<f32>(mk.row1.xyz, mk.p2.y);
    o.m_row2 = mk.row2;
    o.m_rect = mk.rect;
    o.m_scissor = mk.scissor;
    o.m_p0 = mk.p0;
    o.m_p1 = mk.p1;
    let px = page_px((i.ids >> 16u) & 0xFu);
    o.page_px = vec3<f32>(px, quad_lod(i, px));
    return o;
}

// framework: sh_Utils.h blend
fn blend_colours(src: vec4<f32>, dst: vec4<f32>) -> vec4<f32> {
    let final_alpha = src.a + dst.a * (1.0 - src.a);
    if (final_alpha == 0.0) {
        return vec4<f32>(0.0);
    }
    return vec4<f32>((src.rgb * src.a + dst.rgb * dst.a * (1.0 - src.a)) / final_alpha, final_alpha);
}

// framework: sh_Masking.h distanceFromRoundedRect
fn distance_from_rounded_rect(mi: u32, masking_pos: vec2<f32>, offset: vec2<f32>, radius: f32) -> f32 {
    let masking_position = masking_pos + offset;
    let top_left_offset = cur.rect.xy - masking_position;
    let bottom_right_offset = masking_position - cur.rect.zw;
    var distance_from_shrunk_rect = max(bottom_right_offset + vec2<f32>(radius), top_left_offset + vec2<f32>(radius));
    let max_dist = max(distance_from_shrunk_rect.x, distance_from_shrunk_rect.y);
    if (max_dist <= 0.0) {
        return max_dist;
    }
    distance_from_shrunk_rect = max(vec2<f32>(0.0), distance_from_shrunk_rect);
    let e = cur.p0.y;
    // e == 2 is sqrt(x*x + y*y) exactly; the pow form costs two pow calls per fragment.
    if (e == 2.0) {
        return sqrt(dot(distance_from_shrunk_rect, distance_from_shrunk_rect));
    }
    return pow(pow(distance_from_shrunk_rect.x, e) + pow(distance_from_shrunk_rect.y, e), 1.0 / e);
}

// framework: sh_Masking.h distanceFromDrawingRect
fn distance_from_drawing_rect(tex_rect: vec4<f32>, blend_range: vec2<f32>, tex_coord: vec2<f32>) -> f32 {
    var top_left_offset = tex_rect.xy - tex_coord;
    top_left_offset = vec2<f32>(
        select(0.0, top_left_offset.x / blend_range.x, blend_range.x > 0.0),
        select(0.0, top_left_offset.y / blend_range.y, blend_range.y > 0.0));
    var bottom_right_offset = tex_coord - tex_rect.zw;
    bottom_right_offset = vec2<f32>(
        select(0.0, bottom_right_offset.x / blend_range.x, blend_range.x > 0.0),
        select(0.0, bottom_right_offset.y / blend_range.y, blend_range.y > 0.0));
    let xy_distance = max(top_left_offset, bottom_right_offset);
    return max(xy_distance.x, xy_distance.y);
}

// framework: sh_Masking.h getBorderColour
fn get_border_colour(mi: u32, masking_pos: vec2<f32>) -> vec4<f32> {
    let relative_tex_coord = masking_pos / (cur.rect.zw - cur.rect.xy);
    let top = mix(masks[mi].border[0], masks[mi].border[2], relative_tex_coord.x);
    let bottom = mix(masks[mi].border[1], masks[mi].border[3], relative_tex_coord.x);
    return mix(top, bottom, relative_tex_coord.y);
}

// framework: sh_Masking.h getRoundedColor
fn get_rounded_color(mi: u32, masking_pos: vec2<f32>, colour: vec4<f32>, tex_rect: vec4<f32>, blend_range: vec2<f32>, texel: vec4<f32>, tex_coord: vec2<f32>) -> vec4<f32> {
    let corner_radius = cur.p0.x;
    let border_thickness = cur.p0.z;
    let masking_blend_range = cur.p0.w;
    let alpha_exponent = cur.p1.x;
    let edge_offset = cur.p1.yz;
    let inner_corner_radius = cur.p1.w;
    let is_masking = cur.is_masking;
    let discard_inner = cur.discard_inner;

    if (!is_masking && blend_range.x == 0.0 && blend_range.y == 0.0) {
        return colour * texel;
    }

    var dist = distance_from_rounded_rect(mi, masking_pos, vec2<f32>(0.0), corner_radius);
    var alpha_factor = 1.0;

    // Discard inner pixels
    if (discard_inner) {
        var inner_dist = dist;
        if (!(edge_offset.x == 0.0 && edge_offset.y == 0.0 && inner_corner_radius == corner_radius)) {
            inner_dist = distance_from_rounded_rect(mi, masking_pos, edge_offset, inner_corner_radius);
        }
        // blend_range is set from outside in a hacky way to tell us the g_MaskingBlendRange used for the rounded
        // corners of the edge effect container itself.
        let inner_blend_factor = (inner_corner_radius - masking_blend_range - inner_dist) / blend_range.x;
        if (inner_blend_factor > 1.0) {
            return vec4<f32>(0.0);
        }
        alpha_factor = pow(min(1.0 - inner_blend_factor, 1.0), 1.0 / alpha_exponent);
    }

    dist = dist / masking_blend_range;

    // This correction is needed to avoid fading of the alpha value for radii below 1px.
    let radius_correction = select(max(0.0, masking_blend_range - corner_radius), masking_blend_range, corner_radius <= 0.0);
    let fade_start = (corner_radius + radius_correction) / masking_blend_range;
    alpha_factor = alpha_factor * min(fade_start - dist, 1.0);

    if (blend_range.x > 0.0 || blend_range.y > 0.0) {
        alpha_factor = alpha_factor * clamp(1.0 - distance_from_drawing_rect(tex_rect, blend_range, tex_coord), 0.0, 1.0);
    }

    if (alpha_factor <= 0.0) {
        return vec4<f32>(0.0);
    }

    // This ends up softening glow without negatively affecting edge smoothness much.
    alpha_factor = pow(alpha_factor, alpha_exponent);

    let border_start = 1.0 + fade_start - border_thickness;
    let colour_weight = min(border_start - dist, 1.0);

    var content_colour = colour * texel;

    if (colour_weight == 1.0) {
        return vec4<f32>(content_colour.rgb, content_colour.a * alpha_factor);
    }

    var border_colour = get_border_colour(mi, masking_pos);

    if (colour_weight <= 0.0) {
        return vec4<f32>(border_colour.rgb, border_colour.a * alpha_factor);
    }

    content_colour.a = content_colour.a * alpha_factor;
    border_colour.a = border_colour.a * (1.0 - colour_weight);
    return blend_colours(border_colour, content_colour);
}

fn sample_ui(slot: u32, uv: vec2<f32>, lod: f32) -> vec4<f32> {
    switch slot {
        case 0u: { return textureSampleLevel(ui0, ui_sampler, uv, lod); }
        case 1u: { return textureSampleLevel(ui1, ui_sampler, uv, lod); }
        case 2u: { return textureSampleLevel(ui2, ui_sampler, uv, lod); }
        case 3u: { return textureSampleLevel(ui3, ui_sampler, uv, lod); }
        case 4u: { return textureSampleLevel(ui4, ui_sampler, uv, lod); }
        case 5u: { return textureSampleLevel(ui5, ui_sampler, uv, lod); }
        case 6u: { return textureSampleLevel(ui6, ui_sampler, uv, lod); }
        case 7u: { return textureSampleLevel(ui7, ui_sampler, uv, lod); }
        default: { return vec4<f32>(1.0); } // the white pixel
    }
}

// The size of the texture in `slot` in texels: 1024 for an atlas page, the picture's own size for a picture that has a texture of its own.
// Asked in the vertex stage (see `VOut.page_px`) so the fragment stage never switches over `textureDimensions` per pixel.
fn page_px(slot: u32) -> vec2<f32> {
    switch slot {
        case 0u: { return vec2<f32>(textureDimensions(ui0)); }
        case 1u: { return vec2<f32>(textureDimensions(ui1)); }
        case 2u: { return vec2<f32>(textureDimensions(ui2)); }
        case 3u: { return vec2<f32>(textureDimensions(ui3)); }
        case 4u: { return vec2<f32>(textureDimensions(ui4)); }
        case 5u: { return vec2<f32>(textureDimensions(ui5)); }
        case 6u: { return vec2<f32>(textureDimensions(ui6)); }
        case 7u: { return vec2<f32>(textureDimensions(ui7)); }
        default: { return vec2<f32>(UI_PAGE_SIZE); }
    }
}

// Every UI quad is a 2D affine parallelogram, so screen-space UV derivatives and mip LOD are constant
// across the whole quad. Computing them once per vertex removes per-pixel dpdx/dpdy/length/log2.
fn quad_lod(i: VIn, px: vec2<f32>) -> f32 {
    if (((i.ids >> 16u) & 0xFu) == 15u) {
        return 0.0;
    }
    let eu = (i.pa.zw - i.pa.xy) * pass_p.scale; // BR - BL -> du = coord.z - coord.x
    let ev = (i.pa.xy - i.pb.zw) * pass_p.scale; // BL - TL -> dv = coord.w - coord.y
    let det = eu.x * ev.y - eu.y * ev.x;
    if (abs(det) < 1e-12) {
        return 0.0;
    }
    let inv_det = 1.0 / det;
    let du = (i.coord.z - i.coord.x) * px.x;
    let dv = (i.coord.w - i.coord.y) * px.y;
    let ddx = vec2<f32>(du * ev.y, -dv * eu.y) * inv_det;
    let ddy = vec2<f32>(-du * ev.x, dv * eu.x) * inv_det;
    let rho = max(length(ddx), length(ddy));
    return clamp(log2(rho) + LOD_BIAS, 0.0, MAX_MIP);
}

// framework: sh_TextureWrapping.h wrap
fn wrap1(coord: f32, mode: u32, range_min: f32, range_max: f32) -> f32 {
    if (mode == 1u) {
        return clamp(coord, range_min, range_max);
    } else if (mode == 3u) {
        let len = range_max - range_min;
        let x = coord - range_min;
        return (x - len * floor(x / len)) + range_min;
    }
    return coord;
}

// lazer: osu.Game.Resources Shaders/sh_TriangleBorder.fs dstToSideLine (the line from (0, 1) to (0.5, 0))
fn dst_to_side_line(pixel_pos: vec2<f32>) -> f32 {
    let v = vec2<f32>(0.4472, -0.8944);
    let r = vec2<f32>(pixel_pos.x, pixel_pos.y - 1.0);
    return abs(v.x * r.y - v.y * r.x);
}


// lazer: Shaders/sh_ArgonBarPathUtils.h (the health bar's path distance), ported function by function.
const PI: f32 = 3.1415926536;
const HALF_PI: f32 = 1.57079632679;
const TWO_PI: f32 = 6.28318530718;

fn dst_to_line(start: vec2<f32>, end: vec2<f32>, pixel_pos: vec2<f32>) -> f32 {
    let line_length = distance(end, start);
    // one exit: FXC (DX12 without dxcompiler.dll) compiles a chain of early returns very slowly
    var r = distance(pixel_pos, start);
    if (line_length >= 0.001) {
        let a = (end - start) / line_length;
        let closest = clamp(dot(a, pixel_pos - start), 0.0, distance(end, start)) * a + start;
        r = distance(closest, pixel_pos);
    }
    return r;
}

// framework: sh_CircularProgressUtils.h dstToLine (the circular progress' own, not the Argon bar's)
fn cp_dst_to_line(start: vec2<f32>, end: vec2<f32>, pixel_pos: vec2<f32>) -> f32 {
    let dir = end - start;
    let line_length_squared = dir.x * dir.x + dir.y * dir.y;
    if (line_length_squared < 0.000001) {
        return distance(pixel_pos, start);
    }
    let dir2 = pixel_pos - start;
    let t = clamp(dot(dir2, dir), 0.0, line_length_squared) / line_length_squared;
    return distance(pixel_pos, start + dir * t);
}

// framework: sh_CircularProgressUtils.h distanceToProgress (distance to the closest pixel of the progress shape's border)
fn distance_to_progress(pixel_pos: vec2<f32>, progress: f32, inner_radius: f32, rounded_caps: bool, texel_size: f32) -> f32 {
    // the angle of the current pixel in the (0, 2 * PI) range
    var pixel_angle = atan2(0.5 - pixel_pos.y, 0.5 - pixel_pos.x) - HALF_PI;
    if (pixel_angle < 0.0) {
        pixel_angle += TWO_PI;
    }
    let progress_angle = TWO_PI * progress;
    let path_radius = 0.25 * inner_radius;
    let half_texel = texel_size * 0.5;

    if (progress >= 1.0 || pixel_angle < progress_angle) {
        return abs(distance(pixel_pos, vec2<f32>(0.5)) - (0.5 - path_radius - half_texel)) - path_radius + half_texel;
    }

    let cs = vec2<f32>(cos(progress_angle - HALF_PI), sin(progress_angle - HALF_PI));

    if (rounded_caps) {
        let arc_start = vec2<f32>(0.5, path_radius + half_texel);
        let arc_end = vec2<f32>(0.5) + cs * vec2<f32>(0.5 - path_radius - half_texel);
        return min(distance(pixel_pos, arc_start), distance(pixel_pos, arc_end)) + half_texel - path_radius;
    }

    let dst_to_idle_edge = cp_dst_to_line(vec2<f32>(0.5, texel_size), vec2<f32>(0.5, 2.0 * path_radius), pixel_pos);
    let rotating_edge_top = vec2<f32>(0.5) + cs * vec2<f32>(0.5 - texel_size);
    let rotating_edge_bottom = vec2<f32>(0.5) + cs * vec2<f32>(0.5 - 2.0 * path_radius);
    let dst_to_rotating_edge = cp_dst_to_line(rotating_edge_top, rotating_edge_bottom, pixel_pos);
    return min(dst_to_idle_edge, dst_to_rotating_edge);
}

// GLSL's smoothstep(edge0, edge1, x) written out: WGSL leaves edge0 > edge1 open, the framework's shaders use it that way
fn smooth_step(edge0: f32, edge1: f32, x: f32) -> f32 {
    let t = clamp((x - edge0) / (edge1 - edge0), 0.0, 1.0);
    return t * t * (3.0 - 2.0 * t);
}

// framework: sh_CircularProgressUtils.h progressAlphaAt, given the distance `distance_to_progress` found (with the radius max(inner_radius_in, 2 texels))
fn progress_alpha_from(dst: f32, inner_radius_in: f32, texel_size: f32) -> f32 {
    // a progress thinner than a texel is made more transparent, with its thickness kept
    let sub_aa_multiplier = clamp(inner_radius_in / (texel_size * 2.0), 0.1, 1.0);
    return smooth_step(texel_size, 0.0, dst) * sub_aa_multiplier;
}


fn dst_to_arc(arc_pos: vec2<f32>, radius: f32, angle: f32, pixel_pos_in: vec2<f32>, rotation: f32) -> f32 {
    var pixel_pos = pixel_pos_in - arc_pos;
    var pixel_angle = atan2(-pixel_pos.y, -pixel_pos.x) - HALF_PI + rotation;
    pixel_angle += select(0.0, 1.0, pixel_angle < 0.0) * TWO_PI;
    let cs = vec2<f32>(cos(pixel_angle - HALF_PI), sin(pixel_angle - HALF_PI));
    pixel_pos = cs * vec2<f32>(distance(pixel_pos, vec2<f32>(0.0)));
    pixel_pos.x = abs(pixel_pos.x);
    let sc = vec2<f32>(sin(angle * 0.5), cos(angle * 0.5));
    if (sc.y * pixel_pos.x > sc.x * pixel_pos.y) {
        return length(pixel_pos - sc * radius);
    }
    return abs(length(pixel_pos) - radius);
}

fn dst_to_top_line(progress_range: vec2<f32>, p1: vec2<f32>, arc1_start: vec2<f32>, progress_arc1_start: f32, pixel_abs: vec2<f32>) -> f32 {
    var r = 1000.0;
    if (progress_range.x <= progress_arc1_start) {
        if (progress_arc1_start < 0.001) {
            r = distance(pixel_abs, arc1_start);
        } else {
            let range_y = min(progress_range.y, progress_arc1_start);
            let start_pos = mix(p1, arc1_start, progress_range.x / progress_arc1_start);
            let end_pos = mix(p1, arc1_start, range_y / progress_arc1_start);
            r = dst_to_line(start_pos, end_pos, pixel_abs);
        }
    }
    return r;
}

fn dst_to_top_arc(progress_range: vec2<f32>, radius: f32, progress_arc1_start: f32, progress_arc1_end: f32, arc_centre: vec2<f32>, slash_angle: f32, full_arc_angle: f32, pixel_abs: vec2<f32>) -> f32 {
    var r = 1000.0;
    if (!(progress_range.x > progress_arc1_end || progress_range.y < progress_arc1_start)) {
        if (progress_arc1_end - progress_arc1_start < 0.001) {
            r = distance(pixel_abs, vec2<f32>(arc_centre.x, arc_centre.y - radius));
        } else {
            let rx = max(progress_range.x, progress_arc1_start);
            let ry = min(progress_range.y, progress_arc1_end);
            let current_arc_angle = full_arc_angle * (ry - rx) / (progress_arc1_end - progress_arc1_start);
            let rotation_offset = full_arc_angle * (rx - progress_arc1_start) / (progress_arc1_end - progress_arc1_start);
            r = dst_to_arc(arc_centre, radius, current_arc_angle, pixel_abs, HALF_PI + (slash_angle + full_arc_angle - current_arc_angle) * 0.5 - rotation_offset);
        }
    }
    return r;
}

fn dst_to_slash(progress_range: vec2<f32>, arc1_end: vec2<f32>, arc2_start: vec2<f32>, progress_arc1_end: f32, progress_arc2_start: f32, pixel_abs: vec2<f32>) -> f32 {
    var r = 1000.0;
    if (!(progress_range.x > progress_arc2_start || progress_range.y < progress_arc1_end)) {
        let rx = max(progress_range.x, progress_arc1_end);
        let ry = min(progress_range.y, progress_arc2_start);
        let start_pos = mix(arc1_end, arc2_start, (rx - progress_arc1_end) / (progress_arc2_start - progress_arc1_end));
        let end_pos = mix(arc1_end, arc2_start, (ry - progress_arc1_end) / (progress_arc2_start - progress_arc1_end));
        r = dst_to_line(start_pos, end_pos, pixel_abs);
    }
    return r;
}

fn dst_to_bottom_arc(progress_range: vec2<f32>, radius: f32, progress_arc2_start: f32, progress_arc2_end: f32, arc_centre: vec2<f32>, slash_angle: f32, full_arc_angle: f32, pixel_abs: vec2<f32>) -> f32 {
    var r = 1000.0;
    if (!(progress_range.x > progress_arc2_end || progress_range.y < progress_arc2_start)) {
        if (progress_arc2_end - progress_arc2_start < 0.001) {
            r = distance(pixel_abs, vec2<f32>(arc_centre.x, arc_centre.y + radius));
        } else {
            let rx = max(progress_range.x, progress_arc2_start);
            let ry = min(progress_range.y, progress_arc2_end);
            let current_arc_angle = full_arc_angle * (ry - rx) / (progress_arc2_end - progress_arc2_start);
            let rotation_offset = full_arc_angle * (rx - progress_arc2_start) / (progress_arc2_end - progress_arc2_start);
            r = dst_to_arc(arc_centre, radius, current_arc_angle, pixel_abs, PI + HALF_PI + (slash_angle - full_arc_angle + current_arc_angle) * 0.5 + rotation_offset);
        }
    }
    return r;
}

fn dst_to_bottom_line(progress_range: vec2<f32>, arc2_end: vec2<f32>, p4: vec2<f32>, progress_arc2_end: f32, pixel_abs: vec2<f32>) -> f32 {
    var r = 1000.0;
    if (progress_range.y >= progress_arc2_end) {
        if (1.0 - progress_arc2_end < 0.001) {
            r = distance(pixel_abs, arc2_end);
        } else {
            let rx = max(progress_range.x, progress_arc2_end);
            let start_pos = mix(arc2_end, p4, (rx - progress_arc2_end) / (1.0 - progress_arc2_end));
            let end_pos = mix(arc2_end, p4, (progress_range.y - progress_arc2_end) / (1.0 - progress_arc2_end));
            r = dst_to_line(start_pos, end_pos, pixel_abs);
        }
    }
    return r;
}

fn get_bar_texture_position(size: vec2<f32>, progress_range: vec2<f32>, path_radius: f32, pixel_abs: vec2<f32>) -> f32 {
    let p1 = vec2<f32>(min(path_radius, size.x * 0.5), min(path_radius, size.y * 0.5));
    let p4 = vec2<f32>(max(size.x - path_radius, size.x * 0.5), max(size.y - path_radius, size.y * 0.5));

    if (p4.y == p1.y) {
        return dst_to_line(vec2<f32>(p1.x + progress_range.x * (p4.x - p1.x), p1.y), vec2<f32>(p1.x + progress_range.y * (p4.x - p1.x), p1.y), pixel_abs);
    }

    let curve_start_offset = 70.0;
    let curve_end_offset = 40.0;
    let curve_smoothness = 10.0;

    var top_width = max(size.x - path_radius - curve_start_offset, p1.x) - p1.x;
    var bottom_width = p4.x - max(size.x - path_radius - curve_end_offset, p1.x);

    if (top_width < bottom_width) {
        let new_width = (top_width + bottom_width) * 0.5;
        top_width = new_width;
        bottom_width = new_width;
    }

    let p2 = vec2<f32>(p1.x + top_width, p1.y);
    let p3 = vec2<f32>(p4.x - bottom_width, p4.y);

    let slash_length = distance(p2, p3);
    let round_offset = min(min(top_width, slash_length * 0.5), curve_smoothness);

    let arc1_start = vec2<f32>(p2.x - round_offset, p2.y);
    let arc1_end = mix(p2, p3, round_offset / slash_length);
    let arc2_start = mix(p2, p3, 1.0 - round_offset / slash_length);
    let arc2_end = vec2<f32>(p3.x + round_offset, p3.y);

    var slash_angle = atan2(p2.y - p3.y, p2.x - p3.x) - HALF_PI;
    slash_angle += select(0.0, 1.0, slash_angle < 0.0) * TWO_PI;
    slash_angle = TWO_PI - HALF_PI - slash_angle;

    let arc_angle = (HALF_PI - slash_angle * 0.5) * 2.0;
    let arc_radius = round_offset * tan(slash_angle * 0.5);
    let arc_length = arc_angle * arc_radius;

    let length1 = arc1_start.x - p1.x;
    let length2 = distance(arc1_end, arc2_start);
    let length3 = p4.x - arc2_end.x;

    let total_length = length1 + length2 + length3 + arc_length * 2.0;

    let progress_arc1_start = length1 / total_length;
    let progress_arc1_end = (length1 + arc_length) / total_length;
    let progress_arc2_start = (length1 + arc_length + length2) / total_length;
    let progress_arc2_end = (length1 + length2 + arc_length * 2.0) / total_length;
    let arc1_centre = vec2<f32>(p2.x - round_offset, p2.y + arc_radius);
    let arc2_centre = vec2<f32>(p3.x + round_offset, p3.y - arc_radius);

    var min_dst = dst_to_top_line(progress_range, p1, arc1_start, progress_arc1_start, pixel_abs);
    min_dst = min(min_dst, dst_to_top_arc(progress_range, arc_radius, progress_arc1_start, progress_arc1_end, arc1_centre, slash_angle, arc_angle, pixel_abs));
    min_dst = min(min_dst, dst_to_slash(progress_range, arc1_end, arc2_start, progress_arc1_end, progress_arc2_start, pixel_abs));
    min_dst = min(min_dst, dst_to_bottom_arc(progress_range, arc_radius, progress_arc2_start, progress_arc2_end, arc2_centre, slash_angle, arc_angle, pixel_abs));
    min_dst = min(min_dst, dst_to_bottom_line(progress_range, arc2_end, p4, progress_arc2_end, pixel_abs));
    return min_dst;
}

// lazer: Shaders/sh_ArgonBarPath.fs getColour (uniforms: bar, glow colour, path radius, glow portion)
fn argon_bar_colour(bar: vec4<f32>, glow: vec4<f32>, path_radius: f32, glow_portion: f32, texture_pos_in: f32) -> vec4<f32> {
    let absolute_glow_portion = path_radius * glow_portion;
    let texture_pos = clamp(texture_pos_in, 0.0, path_radius);
    if (texture_pos < path_radius - absolute_glow_portion - 1.0) {
        return bar;
    }
    if (texture_pos < path_radius - absolute_glow_portion) {
        return mix(glow, bar, path_radius - absolute_glow_portion - texture_pos);
    }
    // glowColAt: 8 multiplications stand in for InQuint
    var mix_value = 1.0 - (texture_pos - path_radius + absolute_glow_portion) / absolute_glow_portion;
    mix_value *= mix_value;
    mix_value *= mix_value;
    mix_value *= mix_value;
    return vec4<f32>(glow.rgb, glow.a * mix_value);
}

// lazer: Shaders/sh_ArgonBarPathBackground.fs getColour
fn argon_bar_background_colour(texture_pos: f32, path_radius: f32) -> vec4<f32> {
    if (texture_pos > path_radius - 1.0) {
        return mix(vec4<f32>(1.0), vec4<f32>(1.0, 1.0, 1.0, 0.0), texture_pos - (path_radius - 1.0));
    }
    let relative = clamp(texture_pos / path_radius, 0.0, 1.5);
    let bg = mix(vec4<f32>(0.0, 0.0, 0.0, 0.2), vec4<f32>(1.0, 1.0, 1.0, 0.8), relative / 1.5);
    if (texture_pos > path_radius - 2.0) {
        return mix(bg, vec4<f32>(1.0), texture_pos - (path_radius - 2.0));
    }
    return bg;
}

// The texture (wrapped, at the vertex-computed mip level) times the vertex colour, through the masking.
fn shade_plain(i: VOut, mask_idx: u32, masking_pos: vec2<f32>) -> vec4<f32> {
    let slot = (i.ids >> 16u) & 0xFu;
    let wrap_s = (i.ids >> 20u) & 3u;
    let wrap_t = (i.ids >> 22u) & 3u;
    let wrapped = vec2<f32>(
        wrap1(i.uv.x, wrap_s, i.tex_rect.x, i.tex_rect.z),
        wrap1(i.uv.y, wrap_t, i.tex_rect.y, i.tex_rect.w));

    var texel = vec4<f32>(0.0);
    let outside_border = (wrap_s == 2u && (wrapped.x < i.tex_rect.x || wrapped.x > i.tex_rect.z))
        || (wrap_t == 2u && (wrapped.y < i.tex_rect.y || wrapped.y > i.tex_rect.w));
    if (!outside_border) {
        texel = select(sample_ui(slot, wrapped, i.page_px.z), vec4<f32>(1.0), slot == 15u);
    }
    return get_rounded_color(mask_idx, masking_pos, i.colour, i.tex_rect, i.blend_range, texel, wrapped);
}

fn eval_main(i: VOut) -> vec4<f32> {
    // the fragment position (pixel centre) in window pixels
    let frag = vec4<f32>((i.clip.xy - pass_p.pad) / pass_p.scale + pass_p.origin, i.clip.zw);
    load_mask(i);
    // Derivatives first, while the control flow is still uniform.
    let ddx = dpdx(i.uv);
    let ddy = dpdy(i.uv);

    let mask_idx = i.ids & 0xFFFFu;
    let slot = (i.ids >> 16u) & 0xFu;
    let flags = (i.ids >> 24u) & 0x7Fu;

    // The scissor of the masking stack, as the hardware scissor of the framework (whole pixels).
    let px = floor(frag.xy);
    if (px.x < cur.scissor.x || px.y < cur.scissor.y || px.x >= cur.scissor.z || px.y >= cur.scissor.w) {
        discard;
    }

    // v_MaskingPosition: the pixel's position in masking space.
    let mp = cur.row0 * frag.x + cur.row1 * frag.y + cur.row2;
    let masking_pos = mp.xy / mp.z;

    // One path through the shader, not one early-returning branch per special case: FXC (the DX12 compiler the players have, as
    // there is no dxcompiler.dll) compiled every inlined copy of `get_rounded_color`, `sample_ui`, `page_px`,
    // `distance_to_progress` and `get_bar_texture_position` separately, 1.75 s for the whole shader on a T480s. Each case below
    // only prepares its texel, and the cases that need the masking share one `get_rounded_color` call at the end.
    // kind: 1 spinner glow (flag bit 6 = 64), 2 logo animation (bit 3 = 8), 3 flashlight (bit 4 = 16), 4 Argon bar path (bits 1, 2 = 6),
    // 5 triangle border (bit 0 = 1), 0 the plain quad (with the circular progress's bit 5 = 32).
    var kind = 0u;
    if ((flags & 64u) != 0u) {
        kind = 1u;
    } else if ((flags & 8u) != 0u) {
        kind = 2u;
    } else if ((flags & 16u) != 0u) {
        kind = 3u;
    } else if ((flags & 6u) != 0u) {
        kind = 4u;
    } else if ((flags & 1u) != 0u) {
        kind = 5u;
    }
    // the block of the mask table (every special case but the triangle border reads one, through the quad's `triangle.x`; the
    // triangle border's `triangle.x` is its thickness, not an index)
    var b: Mask;
    if (flags != 0u && kind != 5u) {
        b = masks[u32(i.triangle.x)];
    }
    let resolution = i.tex_rect.zw - i.tex_rect.xy;
    let pp = i.page_px.xy;

    // The spinner glow and the circular progress share one call of `distance_to_progress`.
    var cp_dst = 0.0;
    if (kind == 1u || (kind == 0u && (flags & 32u) != 0u)) {
        let spin = kind == 1u;
        let glow_size = b.row0.w;
        let unit_pos = (i.uv - i.tex_rect.xy) / resolution;
        // spinner glow: inflate the coordinate space, so it is (-glowSize -> 0 -> 1 -> glowSize): everything stays in place while the quad is inflated
        let pixel_pos = select(unit_pos, unit_pos * (vec2<f32>(1.0) + glow_size * 2.0) - glow_size, spin);
        // circular progress: progressAlphaAt thickens a progress thinner than two texels
        let radius = select(max(b.row0.x, b.row0.z * 2.0), b.row0.x, spin);
        cp_dst = distance_to_progress(pixel_pos, b.row0.y, radius, spin || b.row0.w > 0.5, b.row0.z);
    }

    // What the one texture sample reads: the plain quad's wrapped position, the glow's and the logo's own.
    let wrap_s = (i.ids >> 20u) & 3u;
    let wrap_t = (i.ids >> 22u) & 3u;
    let wrapped = vec2<f32>(
        wrap1(i.uv.x, wrap_s, i.tex_rect.x, i.tex_rect.z),
        wrap1(i.uv.y, wrap_t, i.tex_rect.y, i.tex_rect.w));
    var sample_uv = wrapped;
    var rho = max(length(ddx * pp), length(ddy * pp));
    var do_sample = kind == 0u || kind == 2u;
    var mask_uv = i.uv;
    var clear = false;
    if (kind == 0u) {
        mask_uv = wrapped;
        // outside the border of a clamp-to-border wrap: no texel at all
        if ((wrap_s == 2u && (wrapped.x < i.tex_rect.x || wrapped.x > i.tex_rect.z))
            || (wrap_t == 2u && (wrapped.y < i.tex_rect.y || wrapped.y > i.tex_rect.w))) {
            do_sample = false;
        }
    } else if (kind == 2u) {
        sample_uv = i.uv;
    }

    // lazer: Shaders/sh_SpinnerGlow.fs main; the block's row 0 is (innerRadius, progress, texelSize, glowSize)
    if (kind == 1u) {
        let inner_radius = b.row0.x;
        let glow_size = b.row0.w;
        let progress_thickness = inner_radius * 0.25;
        let relative_texture_height = glow_size + progress_thickness;
        clear = cp_dst > relative_texture_height;
        let texture_y = 1.0 - (cp_dst / relative_texture_height);
        sample_uv = i.tex_rect.xy + vec2<f32>(0.0, texture_y) * resolution;
        // the texture's rows per pixel of the screen: the distance moves by at most the gradient of the position, mapped onto the texture's height
        let per_pixel = max(length(ddx / resolution), length(ddy / resolution)) * (1.0 + glow_size * 2.0);
        rho = resolution.y * pp.y * per_pixel / relative_texture_height;
        do_sample = !clear;
    }

    var texel = vec4<f32>(0.0);
    if (do_sample) {
        let lod = clamp(log2(rho) + LOD_BIAS, 0.0, MAX_MIP);
        texel = sample_ui(slot, sample_uv, lod);
    }

    // lazer: Shaders/sh_LogoAnimation.fs main: the texel's red channel is the time a pixel appears, its green channel the
    // alpha; the block's `progress` is the first number of row 2
    if (kind == 2u) {
        if (texel.r < b.row2.x) {
            return vec4<f32>(i.colour.rgb, i.colour.a * texel.g);
        }
        return vec4<f32>(0.0);
    }

    // lazer: Shaders/sh_CircularFlashlight.fs getColourAt and sh_Flashlight.h main: the block is (row0: position (window pixels),
    // radius = length(flashlightSize), dim; row1.x: smoothness)
    var cover = 1.0;
    if (kind == 3u) {
        texel = vec4<f32>(1.0);
        let radius = b.row0.z;
        if (radius > 0.0) {
            cover = smoothstep(radius, radius * b.row1.x, length(b.row0.xy - frag.xy));
        }
    }

    // lazer: Shaders/sh_ArgonBarPath.fs and sh_ArgonBarPathBackground.fs main
    if (kind == 4u) {
        let pixel_pos = (i.uv - i.tex_rect.xy) / resolution;
        let size = b.row2.xy;
        // one call of the path maths for both shaders
        let is_bar = (flags & 2u) != 0u;
        let tex_pos = get_bar_texture_position(size, select(vec2<f32>(0.0, 1.0), b.row2.zw, is_bar), select(10.0, b.rect.x, is_bar), size * pixel_pos);
        if (is_bar) {
            texel = argon_bar_colour(b.row0, b.row1, b.rect.x, b.rect.y, tex_pos);
        } else {
            texel = argon_bar_background_colour(tex_pos, 10.0);
        }
    }

    // lazer: Shaders/sh_TriangleBorder.fs main
    var tri_alpha = 1.0;
    if (kind == 5u) {
        texel = vec4<f32>(1.0);
        let thickness = i.triangle.x;
        let texel_size = i.triangle.y;
        var pixel_pos = i.uv / resolution;
        pixel_pos.x = 0.5 - abs(pixel_pos.x - 0.5);
        if (pixel_pos.y < 1.0 - 2.0 * pixel_pos.x) {
            clear = true;
        }
        let dst = min(1.0 - pixel_pos.y, dst_to_side_line(pixel_pos));
        if (texel_size == 0.0) {
            tri_alpha = step(dst, thickness);
        } else if (dst < texel_size) {
            tri_alpha = smoothstep(0.0, texel_size, dst);
        } else {
            tri_alpha = smoothstep(texel_size, 0.0, dst - thickness);
        }
    }

    if (clear) {
        return vec4<f32>(0.0);
    }
    var col = get_rounded_color(mask_idx, masking_pos, i.colour, i.tex_rect, i.blend_range, texel, mask_uv);
    if (kind == 3u) {
        col = mix(col * vec4<f32>(1.0, 1.0, 1.0, cover), vec4<f32>(0.0, 0.0, 0.0, col.a), b.row0.w);
    } else if (kind == 5u) {
        col = vec4<f32>(col.rgb, col.a * tri_alpha);
    } else if (kind == 0u && (flags & 32u) != 0u) {
        // framework: sh_CircularProgress.fs main (flag bit 5 = 32): the texel as drawn, its alpha times the progress' coverage of the quad's own position
        col.a = col.a * progress_alpha_from(cp_dst, b.row0.x, b.row0.z);
    }
    return col;
}

@fragment
fn fs_main(i: VOut) -> @location(0) vec4<f32> {
    return eval_main(i);
}

// The quads that have none of the special cases above (no flag bit set): the same as the end of `fs_main`, in a pipeline of its own.
// A fragment shader has the register count of its most demanding path, so keeping the health bar's path maths and the rest out of
// this entry point lets more pixels run at once.
fn eval_plain(i: VOut) -> vec4<f32> {
    load_mask(i);
    let frag = vec4<f32>((i.clip.xy - pass_p.pad) / pass_p.scale + pass_p.origin, i.clip.zw);
    let mask_idx = i.ids & 0xFFFFu;
    let px = floor(frag.xy);
    if (px.x < cur.scissor.x || px.y < cur.scissor.y || px.x >= cur.scissor.z || px.y >= cur.scissor.w) {
        discard;
    }
    let mp = cur.row0 * frag.x + cur.row1 * frag.y + cur.row2;
    return shade_plain(i, mask_idx, mp.xy / mp.z);
}

@fragment
fn fs_plain(i: VOut) -> @location(0) vec4<f32> {
    return eval_plain(i);
}

// Premultiplied output for the unified Mixture + Additive main-pass pipeline (dst_factor = OneMinusSrcAlpha).
// Bit 31 of `ids` marks Additive: outputting alpha 0 turns (1 - src.a) into 1, matching BlendFactor::One
// while leaving an opaque main target's alpha at 1.0. Clamping before premultiplying matches fixed-function
// unorm8 blending for overbright combo colours (RGB_UNIT headroom).
fn premul(col: vec4<f32>, ids: u32) -> vec4<f32> {
    let rgb = clamp(col.rgb, vec3<f32>(0.0), vec3<f32>(1.0));
    let a = clamp(col.a, 0.0, 1.0);
    return vec4<f32>(rgb * a, select(a, 0.0, (ids & 0x80000000u) != 0u));
}

@fragment
fn fs_plain_pm(i: VOut) -> @location(0) vec4<f32> {
    return premul(eval_plain(i), i.ids);
}

@fragment
fn fs_main_pm(i: VOut) -> @location(0) vec4<f32> {
    return premul(eval_main(i), i.ids);
}

// The quads drawn with the root mask, no blend range and no wrapping (resolved CPU-side in `push_ui`): the masking
// record is the window's, so `get_rounded_color` takes its `colour * texel` early-out and the scissor is the window
// rectangle (the pass size). This entry point skips the 28-float mask varyings, the mask table read of `vs_main`,
// the masking-space divide and the masking maths; it is what almost every UI quad draws with.
struct VOutNomask {
    @builtin(position) clip: vec4<f32>,
    @location(0) colour: vec4<f32>,
    @location(1) uv: vec2<f32>,
    @location(2) @interpolate(flat) ids: u32,
    @location(3) @interpolate(flat) lod: f32,
};

@vertex
fn vs_nomask(@builtin(vertex_index) vi: u32, i: VIn) -> VOutNomask {
    var order = array<u32, 6>(0u, 1u, 3u, 2u, 3u, 1u);
    var pos: vec2<f32>;
    var col: vec4<f32>;
    var uv: vec2<f32>;
    switch order[vi] {
        case 0u: { pos = i.pa.xy; col = i.c_bl; uv = vec2<f32>(i.coord.x, i.coord.w); }
        case 1u: { pos = i.pa.zw; col = i.c_br; uv = vec2<f32>(i.coord.z, i.coord.w); }
        case 2u: { pos = i.pb.xy; col = i.c_tr; uv = vec2<f32>(i.coord.z, i.coord.y); }
        default: { pos = i.pb.zw; col = i.c_tl; uv = vec2<f32>(i.coord.x, i.coord.y); }
    }
    var o: VOutNomask;
    let tp = (pos - pass_p.origin) * pass_p.scale;
    o.clip = vec4<f32>(tp.x / pass_p.size.x * 2.0 - 1.0, 1.0 - tp.y / pass_p.size.y * 2.0, 0.0, 1.0);
    // Same RGB headroom as `vs_main` (RGB_UNIT in builder.rs).
    o.colour = vec4<f32>(col.rgb * (65535.0 / 32640.0), col.a);
    o.uv = uv;
    o.ids = i.ids;
    let slot = (i.ids >> 16u) & 0xFu;
    o.lod = quad_lod(i, page_px(slot));
    return o;
}

fn eval_nomask(i: VOutNomask) -> vec4<f32> {
    let frag = (i.clip.xy - pass_p.pad) / pass_p.scale + pass_p.origin;
    let px = floor(frag);
    if (px.x < 0.0 || px.y < 0.0 || px.x >= pass_p.size.x || px.y >= pass_p.size.y) {
        discard;
    }
    let slot = (i.ids >> 16u) & 0xFu;
    if (slot == 15u) {
        return i.colour;
    }
    return i.colour * sample_ui(slot, i.uv, i.lod);
}

@fragment
fn fs_nomask(i: VOutNomask) -> @location(0) vec4<f32> {
    return eval_nomask(i);
}

@fragment
fn fs_nomask_pm(i: VOutNomask) -> @location(0) vec4<f32> {
    return premul(eval_nomask(i), i.ids);
}

// Compact 24-byte instance for UiSpriteRun (CursorTrail): 5x smaller upload than UiInst (120 bytes).
// Per-run transform, UV rect, colour and ids live in one Mask block in `masks[i.hdr_idx]`.
struct SpriteIn {
    @location(0) pos: vec2<f32>,
    @location(1) scale: vec2<f32>,
    @location(2) fade: f32,
    @location(3) hdr_idx: u32,
};

@vertex
fn vs_sprite_run(@builtin(vertex_index) vi: u32, i: SpriteIn) -> VOutNomask {
    let h = masks[i.hdr_idx];
    let m0 = h.row0.xy;
    let m1 = h.row0.zw;
    let m2 = h.row1.xy;
    let sc = h.row1.zw; // sin, cos
    let sz = h.row2.xy * i.scale;
    let org = h.row2.zw;
    let left = i.pos.x - sz.x * org.x;
    let right = i.pos.x + sz.x * (1.0 - org.x);
    let bottom = i.pos.y + sz.y * (1.0 - org.y);
    let top = i.pos.y - sz.y * org.y;
    var order = array<u32, 6>(0u, 1u, 3u, 2u, 3u, 1u);
    var lp: vec2<f32>;
    var uv: vec2<f32>;
    switch order[vi] {
        case 0u: { lp = vec2<f32>(left, bottom); uv = vec2<f32>(h.rect.x, h.rect.w); }
        case 1u: { lp = vec2<f32>(right, bottom); uv = vec2<f32>(h.rect.z, h.rect.w); }
        case 2u: { lp = vec2<f32>(right, top); uv = vec2<f32>(h.rect.z, h.rect.y); }
        default: { lp = vec2<f32>(left, top); uv = vec2<f32>(h.rect.x, h.rect.y); }
    }
    let t = lp - i.pos;
    let rot = vec2<f32>(t.x * sc.y - t.y * sc.x, t.x * sc.x + t.y * sc.y) + i.pos;
    let pos = m0 * rot.x + m1 * rot.y + m2;
    let tp = (pos - pass_p.origin) * pass_p.scale;
    var o: VOutNomask;
    o.clip = vec4<f32>(tp.x / pass_p.size.x * 2.0 - 1.0, 1.0 - tp.y / pass_p.size.y * 2.0, 0.0, 1.0);
    o.colour = vec4<f32>(h.scissor.rgb, h.scissor.a * i.fade);
    o.uv = uv;
    let slot = u32(h.p0.x + 0.5) & 0xFu;
    let is_add = select(0u, 0x80000000u, h.p0.y > 0.5);
    o.ids = (slot << 16u) | is_add;
    if (slot == 15u) {
        o.lod = 0.0;
    } else {
        let eu = (m0 * sc.y + m1 * sc.x) * sz.x * pass_p.scale;
        let ev = (-m0 * sc.x + m1 * sc.y) * sz.y * pass_p.scale;
        let det = eu.x * ev.y - eu.y * ev.x;
        if (abs(det) < 1e-12) {
            o.lod = 0.0;
        } else {
            let inv_det = 1.0 / det;
            let px = page_px(slot);
            let du = (h.rect.z - h.rect.x) * px.x;
            let dv = (h.rect.w - h.rect.y) * px.y;
            let ddx = vec2<f32>(du * ev.y, -dv * eu.y) * inv_det;
            let ddy = vec2<f32>(-du * ev.x, dv * eu.x) * inv_det;
            o.lod = clamp(log2(max(length(ddx), length(ddy))) + LOD_BIAS, 0.0, MAX_MIP);
        }
    }
    return o;
}
