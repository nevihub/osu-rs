//! The per-frame walk that turns the tree into `osu_render::Scene` commands (window pixels, drawn in tree order), through the
//! framework's own drawing contract: `DrawQuad` for sprites and boxes, masking with edge effects for masking composites, glyph quads
//! for text.
//!
//! framework: osu.Framework/Graphics/Containers/CompositeDrawable.cs CompositeDrawable.BuildDrawNodeTree (what is drawn, in which order),
//! CompositeDrawable.DrawNode.cs (masking and edge effect), Sprites/SpriteDrawNode.cs (`Blit`), Sprites/SpriteText.DrawNode.cs
//! (`Draw`, `updateScreenSpaceCharacters`); Drawable.DrawColourInfo for the colour. Nothing here allocates once the `Scene` has grown to
//! its working size.
//!
//! `Emitter::emit` draws from the caches `Tree::refresh` keeps (`cache.rs`): a walk over the alive, present nodes that pushes each
//! leaf's ready record. `Emitter::emit_reference` computes everything from the properties as the framework does; the two draw the
//! same (tests compare them command for command).
//!
//! A `BufferedContainer` (`Node::buffered`) goes through `Sink::begin_buffered` / `end_buffered`: its children are drawn into its
//! frame buffer and the result is blitted (`osu-render`'s `buffered.rs`).
//!
//! Not drawn: blending other than `Mixture` and `Additive` (the `Scene` has these two); in
//! strict mode (`EmitOptions::strict`) the walk stops with `todo!` there, otherwise it draws with `Mixture` and counts the loss.

use crate::cache::*;
use crate::colour::{BlendFactor, BlendingParameters, Color4, ColourInfo, DrawColourInfo, SrgbColour};
use crate::math::*;
use crate::node::*;
use crate::shader::QuadShaders;
use crate::text::TextBuilderGlyph;
use crate::tree::Tree;
use osu_render::{Blend, BufferedBegin, CompositeMasking, Corners, EdgeEffectKind, Layout, Scene, SliderId, SpriteTextPart, UiQuad, UiTexture};

#[derive(Clone, Copy, Debug, Default)]
pub struct EmitOptions {
    /// Stop with `todo!` at anything the `Scene` can not draw, instead of drawing an approximation.
    pub strict: bool,
}

/// What one walk drew and what it could not draw exactly.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct EmitStats {
    /// `Box` and `Sprite` quads.
    pub quads: u32,
    /// `SpriteText` runs.
    pub texts: u32,
    pub containers_visited: u32,
    /// Masking composites (a `PushMaskingInfo` each).
    pub masks: u32,
    /// Masking composites with an edge effect.
    pub edge_effects: u32,
    /// Leaves whose blending is neither `Mixture` nor `Additive`, drawn with `Mixture`.
    pub blend_approximated: u32,
    /// Buffered containers (`BufferedBegin` each).
    pub buffered: u32,
}

/// Where an emit walk puts what it draws. `Scene` goes through `SceneSink`; tests record the calls.
pub trait Sink {
    /// `IRenderer.DrawQuad` of a sprite or box.
    fn quad(&mut self, q: &UiQuad);
    /// A run of sprites (`Node::sprite_run`): the same as a `quad` call for each of its quads, in order. A sink that can draw them
    /// in one go overrides this.
    fn sprite_run(&mut self, run: &osu_render::UiSpriteRun) {
        for q in run.quads() {
            self.quad(&q);
        }
    }
    /// `CompositeDrawableDrawNode.Draw` up to the children: edge effect, then `PushMaskingInfo`.
    fn begin_masking(&mut self, c: &CompositeMasking);
    /// `PopMaskingInfo` after the children.
    fn end_masking(&mut self);
    /// `SpriteTextDrawNode.Draw`: the glyph quads of one run, in front of their shadow if there is one.
    fn text(&mut self, parts: &[SpriteTextPart], colour: Corners<[f32; 4]>, shadow: Option<(Corners<[f32; 4]>, [f32; 2])>, blend: Blend);
    /// A `Path` (a slider body): drawn by the renderer's slider mesh. Tests that record calls may ignore it.
    fn path(&mut self, _p: &PathDraw) {}
    /// A `CircularProgress`: a ring arc (`Scene::arc`). Tests that record calls may ignore it.
    fn progress(&mut self, _p: &ProgressDraw) {}
    /// `BufferedDrawNode.Draw`: what follows, up to `end_buffered`, is the container's content (drawn into its frame buffer).
    /// Tests that record calls may ignore it.
    fn begin_buffered(&mut self, _b: &BufferedBegin) {}
    fn end_buffered(&mut self) {}
}

/// What a `CircularProgress` leaf hands to `Sink::progress`.
pub struct ProgressDraw {
    pub matrix: Matrix3,
    /// the node's draw size (the arc fills its square)
    pub size: Vec2,
    pub progress: f64,
    pub inner_radius: f32,
    pub rounded_caps: bool,
    /// the node's draw colour (single colour: the top-left one)
    pub colour: [f32; 4],
    /// the node's draw colour at the four corners of its square (a gradient: lazer's accuracy ring)
    pub corners: Corners<[f32; 4]>,
    pub blend: Blend,
    /// the glow drawn after the arc (`ArgonSpinnerProgressArc.ProgressFill`)
    pub glow: Option<ProgressGlowDraw>,
}

/// What a `ProgressFill`'s glow is drawn with.
pub struct ProgressGlowDraw {
    pub texture: osu_render::UiImage,
    /// the draw colour with `GlowColour` applied (`ColourInfo.ApplyChild`)
    pub colour: [f32; 4],
    /// `glowSize` in the node's own units
    pub size: f32,
}

/// What a `Path` leaf hands to `Sink::path`.
pub struct PathDraw<'a> {
    /// the renderer's mesh id of `full` (changes with the window's layout in `SceneSink`)
    pub id: u64,
    /// the whole polyline in the path's vertex coordinates
    pub full: &'a [Vec2],
    /// the path's `vertexBounds.TopLeft`: a vertex's place in the node is `vertex - origin`
    pub origin: Vec2,
    pub matrix: Matrix3,
    pub layout: Layout,
    pub radius: f32,
    pub border: [f32; 4],
    pub body: [f32; 4],
    /// a gradient body's colour on the centre line (`PathState::inner_colour`)
    pub inner: Option<[f32; 4]>,
    pub border_portion: f32,
    /// the shadow ring (`PathState::shadow`)
    pub shadow: Option<(f32, f32)>,
    /// the node's draw colour (single colour: the top-left one)
    pub colour: [f32; 4],
    pub range: [f32; 2],
}

struct SceneSink<'a>(&'a mut Scene, &'a mut Vec<[f32; 2]>, &'a mut std::collections::HashSet<u64>);

impl Sink for SceneSink<'_> {
    #[inline]
    fn quad(&mut self, q: &UiQuad) {
        self.0.ui_quad(q);
    }
    #[inline]
    fn sprite_run(&mut self, run: &osu_render::UiSpriteRun) {
        self.0.ui_sprite_run(run);
    }
    #[inline]
    fn begin_masking(&mut self, c: &CompositeMasking) {
        self.0.composite_masking_begin(c);
    }
    #[inline]
    fn end_masking(&mut self) {
        self.0.composite_masking_end();
    }
    #[inline]
    fn text(&mut self, parts: &[SpriteTextPart], colour: Corners<[f32; 4]>, shadow: Option<(Corners<[f32; 4]>, [f32; 2])>, blend: Blend) {
        self.0.ui_sprite_text(parts, colour, shadow, blend);
    }
    fn begin_buffered(&mut self, b: &BufferedBegin) {
        self.0.buffered_begin(b);
    }
    #[inline]
    fn end_buffered(&mut self) {
        self.0.buffered_end();
    }
    fn progress(&mut self, p: &ProgressDraw) {
        // framework: CircularProgressDrawNode.Blit, `sh_CircularProgress`: the framework triangulates a ring around the arc (or draws the
        // whole quad for an inner radius over 0.95) and the shader gives each pixel its coverage; the triangles only leave out pixels whose
        // coverage is zero, so the shader runs over the node's whole rectangle here.
        let draw_quad = Quad::from_rect(RectF::new(0.0, 0.0, p.size.x, p.size.y)).mul(&p.matrix);
        // `TexelSize = 1.5f / ScreenSpaceDrawQuad.Size.X`
        let texel_size = 1.5 / draw_quad.width();
        let progress = (p.progress as f32).abs();
        if !(p.inner_radius == 0.0 || (!p.rounded_caps && progress == 0.0)) {
            let mut q = UiQuad::new(UiTexture::White, quad_corners(&draw_quad), p.corners);
            q.blend = p.blend;
            q.shader = Some(osu_render::UiShader::CircularProgress { inner_radius: p.inner_radius, progress, texel_size, rounded_caps: p.rounded_caps });
            self.0.ui_quad(&q);
        }
        if let Some(g) = &p.glow {
            // lazer: ArgonSpinnerProgressArc.ProgressFill.ProgressFillDrawNode.drawGlow: additive, the quad inflated by the glow size
            let glow_quad = Quad::from_rect(RectF::new(-g.size, -g.size, p.size.x + 2.0 * g.size, p.size.y + 2.0 * g.size)).mul(&p.matrix);
            let mut q = UiQuad::new(UiTexture::Image(g.texture), quad_corners(&glow_quad), Corners::splat(g.colour));
            q.blend = Blend::Additive;
            q.shader = Some(osu_render::UiShader::SpinnerGlow { inner_radius: p.inner_radius, progress, texel_size, glow_size: g.size / p.size.x });
            self.0.ui_quad(&q);
        }
    }
    fn path(&mut self, p: &PathDraw) {
        let o = p.matrix.transform(Vec2::ZERO);
        let ex = p.matrix.transform(v2(1.0, 0.0));
        let unit = ((ex.x - o.x) * (ex.x - o.x) + (ex.y - o.y) * (ex.y - o.y)).sqrt();
        let radius = p.radius * unit / p.layout.scale;
        let c = p.colour;
        let tint = |t: [f32; 4]| [t[0] * c[0], t[1] * c[1], t[2] * c[2], t[3]];
        let alpha = c[3];
        // one mesh per slider and layout
        let id = p.id ^ (u64::from(p.layout.scale.to_bits()) << 32) ^ u64::from(p.layout.offset[0].to_bits()) ^ (u64::from(p.layout.offset[1].to_bits()) << 16);
        // lazer's `SmoothPath` texture: the path's flat or gradient colours with its own edge ramp
        if self.2.contains(&id) {
            // This id+layout was drawn before: the renderer keeps the first points it was given for
            // an id (and reuses them), so re-transforming and re-copying every vertex each frame
            // only to have them ignored is wasted O(V) work. Send no points (the mesh is reused)
            // with the same colours/ramp: `slider_body_lazer` with empty points, not
            // `slider_body_cached`, whose flat variant drops the gradient ramp (inner colour,
            // shadow ring, lazer edge) and would change pixels.
            self.0.slider_body_lazer(SliderId(id), &[], radius, tint(p.border), tint(p.body), p.inner.map(tint), p.border_portion, p.shadow, alpha, p.range[0], p.range[1]);
            return;
        }
        // the node's vertices to the renderer's playfield space (window pixels through the node's matrix, then the layout's inverse)
        self.1.clear();
        for v in p.full {
            let s = p.matrix.transform(*v - p.origin);
            self.1.push(p.layout.to_playfield([s.x, s.y]));
        }
        if self.2.len() >= 16384 {
            // Bound the set over a long session; clearing only costs one re-send of points.
            self.2.clear();
        }
        self.2.insert(id);
        self.0.slider_body_lazer(SliderId(id), self.1, radius, tint(p.border), tint(p.body), p.inner.map(tint), p.border_portion, p.shadow, alpha, p.range[0], p.range[1]);
    }
}

/// `ColourInfo` as the `Scene`'s four vertex colours (`ColourInfo.*.SRGB`).
pub(crate) fn corners(c: &ColourInfo) -> Corners<[f32; 4]> {
    Corners { tl: c.tl.0.to_array(), tr: c.tr.0.to_array(), bl: c.bl.0.to_array(), br: c.br.0.to_array() }
}

/// What a leaf draws, ready to push into a scene.
pub(crate) fn blend_of(b: &BlendingParameters, strict: bool, name: &str) -> (Blend, bool) {
    if b.source == BlendFactor::One && b.destination == BlendFactor::Zero && b.source_alpha == BlendFactor::One && b.destination_alpha == BlendFactor::Zero {
        // framework: BlendingParameters.None (the quad replaces what is under it)
        (Blend::None, false)
    } else if b.destination == BlendFactor::One {
        (Blend::Additive, false)
    } else if b.destination == BlendFactor::OneMinusSrcAlpha {
        (Blend::Alpha, false)
    } else {
        if strict {
            todo!("osu-render: blending {b:?} (only Mixture, Additive and None exist) on node {name:?}");
        }
        (Blend::Alpha, true)
    }
}

fn quad_corners(q: &Quad) -> Corners<[f32; 2]> {
    Corners { tl: [q.tl.x, q.tl.y], tr: [q.tr.x, q.tr.y], bl: [q.bl.x, q.bl.y], br: [q.br.x, q.br.y] }
}

/// `Quad.AABB`
pub(crate) fn quad_aabb(q: &Quad) -> [i32; 4] {
    let min_x = q.tl.x.min(q.tr.x).min(q.bl.x).min(q.br.x).floor() as i32;
    let min_y = q.tl.y.min(q.tr.y).min(q.bl.y).min(q.br.y).floor() as i32;
    let max_x = q.tl.x.max(q.tr.x).max(q.bl.x).max(q.br.x).ceil() as i32;
    let max_y = q.tl.y.max(q.tr.y).max(q.bl.y).max(q.br.y).ceil() as i32;
    [min_x, min_y, max_x - min_x, max_y - min_y]
}

/// What a text leaf hands to `Sink::text` besides the glyph quads.
#[derive(Clone, Copy, Debug)]
pub(crate) struct TextRec {
    pub colour: Corners<[f32; 4]>,
    pub shadow: Option<(Corners<[f32; 4]>, [f32; 2])>,
    pub blend: Blend,
}

/// A leaf's record: what it draws, or nothing.
#[derive(Clone, Copy, Debug)]
// (the shadowed icon is two quads inline: a record stays `Copy`, and a boxed pair would not)
#[allow(clippy::large_enum_variant)]
pub(crate) enum Rec {
    /// Draws nothing (no texture, an empty rectangle, or not computed yet).
    None,
    Quad(UiQuad),
    /// A `SpriteIcon` with `Shadow`: the shadow's quad, then the glyph's.
    ShadowedQuad(UiQuad, UiQuad),
    Text(TextRec),
    /// A `TrianglesV2`: its quads are the node's own (`TrianglesState::quads`).
    Triangles,
    /// A `Kind::Quads` leaf: its quads are the node's own (`Node::quads`).
    Quads,
    /// A `Path`: its vertices are the node's own; this is what the cache keeps of the draw matrix and colour.
    Path(PathRec),
    /// A `CircularProgress`: its arc is the node's own (`Node::circular`); this is the draw matrix, size, colour and blending.
    Progress(ProgressRec),
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct ProgressRec {
    pub matrix: Matrix3,
    pub size: Vec2,
    pub colour: [f32; 4],
    pub corners: Corners<[f32; 4]>,
    pub blend: Blend,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct PathRec {
    pub matrix: Matrix3,
    pub colour: [f32; 4],
}

/// framework: Sprite.DrawTextureRectangle
pub(crate) fn draw_texture_rectangle(sp: &SpriteState, draw_size: Vec2) -> RectF {
    let mut r = sp.texture_rectangle;
    if sp.texture_relative_size_axes != Axes::NONE {
        if sp.texture_relative_size_axes.has(Axes::X) {
            r.x *= draw_size.x;
            r.w *= draw_size.x;
        }
        if sp.texture_relative_size_axes.has(Axes::Y) {
            r.y *= draw_size.y;
            r.h *= draw_size.y;
        }
    }
    r
}

/// framework: RectangleF.RelativeIn
fn relative_in(a: RectF, other: RectF) -> RectF {
    let (sx, sy) = (a.w / other.w, a.h / other.h);
    RectF::new((a.x - other.x) / other.w, (a.y - other.y) / other.h, sx, sy)
}

/// framework: SpriteDrawNode.Blit through `RendererExtensions.DrawQuad` for a `Sprite` or a `Box`.
pub(crate) fn sprite_rec(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool) -> Rec {
    let n = tree.node(id);
    let default_state = SpriteState::default();
    let sp = n.sprite.as_deref().unwrap_or(&default_state);
    let (texture, white) = match (&sp.texture, n.kind) {
        (Some(t), _) => (UiTexture::Image(t.image()), false),
        (None, Kind::Box) => (UiTexture::White, true),
        // `Texture?.Available != true`: nothing is drawn
        (None, _) => return Rec::None,
    };
    let draw_size = tree.draw_size(id);
    let draw_rect = RectF::new(0.0, 0.0, draw_size.x, draw_size.y);
    if draw_rect.w == 0.0 || draw_rect.h == 0.0 {
        return Rec::None;
    }
    if sp.icon {
        // framework: SpriteIcon.SpriteIconDrawNode.ApplyState: scale the texture to fit the draw rectangle, centred in it
        let t = sp.texture.as_ref().expect("an icon has its texture");
        let scale = (draw_rect.w / t.width() as f32).min(draw_rect.h / t.height() as f32);
        let (w, h) = (t.width() as f32 * scale, t.height() as f32 * scale);
        let fitted = RectF::new((draw_rect.w - w) * 0.5, (draw_rect.h - h) * 0.5, w, h);
        let quad = Quad::from_rect(fitted).mul(&di.matrix);
        let (blend, approximated) = blend_of(&ci.blending, strict, &n.name);
        *approx |= approximated;
        let mut q = UiQuad::new(UiTexture::Image(t.image()), quad_corners(&quad), corners(&ci.colour));
        q.blend = blend;
        if sp.icon_shadow {
            // framework: SpriteIcon.SpriteIconDrawNode.ApplyState: the shadow is the glyph's rectangle moved by `ShadowOffset`, coloured by the
            // draw colour with the shadow colour applied as a child
            let mut offset_rect = fitted;
            offset_rect.x += sp.icon_shadow_offset.x;
            offset_rect.y += sp.icon_shadow_offset.y;
            let shadow_quad = Quad::from_rect(offset_rect).mul(&di.matrix);
            let mut c = ci.colour;
            c.apply_child(ColourInfo::from_color4(sp.icon_shadow_colour).multiply_alpha(shadow_alpha(&ci.colour)));
            let mut s = UiQuad::new(UiTexture::Image(t.image()), quad_corners(&shadow_quad), corners(&c));
            s.blend = blend;
            return Rec::ShadowedQuad(s, q);
        }
        return Rec::Quad(q);
    }
    // InflationAmount, ComputeScreenSpaceDrawQuad
    let (inflation, quad) = if sp.edge_smoothness == Vec2::ZERO {
        (Vec2::ZERO, Quad::from_rect(draw_rect).mul(&di.matrix))
    } else {
        let s = di.inverse.extract_scale();
        let infl = v2(s[0], s[1]) * sp.edge_smoothness;
        (infl, Quad::from_rect(draw_rect.inflate(infl)).mul(&di.matrix))
    };
    // TextureCoords = DrawRectangle.RelativeIn(DrawTextureRectangle) * (DisplayWidth, DisplayHeight), then Texture.GetTextureRect
    let mut coords = relative_in(draw_rect, draw_texture_rectangle(sp, draw_size));
    if let Some(t) = &sp.texture {
        let (dw, dh) = (t.display_width(), t.display_height());
        coords = RectF::new(coords.x * dw, coords.y * dh, coords.w * dw, coords.h * dh);
        let (fx, fy) = (t.scale_adjust() / t.width() as f32, t.scale_adjust() / t.height() as f32);
        coords = RectF::new(coords.x * fx, coords.y * fy, coords.w * fx, coords.h * fy);
    }
    let (blend, approximated) = blend_of(&ci.blending, strict, &n.name);
    *approx |= approximated;
    if sp.triangle {
        // framework: Triangle.TriangleDrawNode.Blit through `RendererExtensions.DrawTriangle`: the triangle (top-centre, bottom-left,
        // bottom-right) is a quad whose top corners are its apex; the apex takes the mean of the two top colours
        let qc = quad_corners(&quad);
        let apex = [(qc.tl[0] + qc.tr[0]) / 2.0, (qc.tl[1] + qc.tr[1]) / 2.0];
        let c = corners(&ci.colour);
        let top = [(c.tl[0] + c.tr[0]) / 2.0, (c.tl[1] + c.tr[1]) / 2.0, (c.tl[2] + c.tr[2]) / 2.0, (c.tl[3] + c.tr[3]) / 2.0];
        let mut q = UiQuad::new(texture, Corners { tl: apex, tr: apex, bl: qc.bl, br: qc.br }, Corners { tl: top, tr: top, bl: c.bl, br: c.br });
        q.texture_coords = if white && coords == RectF::new(0.0, 0.0, 1.0, 1.0) { None } else { Some([coords.x, coords.y, coords.w, coords.h]) };
        q.inflation_percentage = [inflation.x / draw_rect.w, inflation.y / draw_rect.h];
        q.blend = blend;
        return Rec::Quad(q);
    }
    let mut q = UiQuad::new(texture, quad_corners(&quad), corners(&ci.colour));
    if let Some(progress) = sp.logo_progress {
        q.shader = Some(osu_render::UiShader::LogoAnimation { progress });
    }
    q.texture_coords = if white && coords == RectF::new(0.0, 0.0, 1.0, 1.0) { None } else { Some([coords.x, coords.y, coords.w, coords.h]) };
    q.inflation_percentage = [inflation.x / draw_rect.w, inflation.y / draw_rect.h];
    q.blend = blend;
    Rec::Quad(q)
}

/// framework: SpriteText.DrawNode.cs `updateScreenSpaceCharacters`: the characters' quads in screen space.
pub(crate) fn text_parts_into(chars: &[TextBuilderGlyph], di: &DrawInfo, out: &mut Vec<SpriteTextPart>) {
    out.clear();
    let s = di.inverse.extract_scale();
    let inflation = v2(s[0], s[1]);
    for c in chars {
        let Some(texture) = c.glyph.texture else { continue };
        let r = c.draw_rectangle;
        out.push(SpriteTextPart {
            quad: quad_corners(&Quad::from_rect(r.inflate(inflation)).mul(&di.matrix)),
            inflation_percentage: [if r.w == 0.0 { 0.0 } else { inflation.x / r.w }, if r.h == 0.0 { 0.0 } else { inflation.y / r.h }],
            texture,
        });
    }
}

/// The shadow's alpha factor of a text or icon: the squared highest component of the average colour, to avoid a muddy shadow of a dark
/// glyph (SpriteText.DrawNode.cs `Draw`, SpriteIcon.cs `ApplyState`).
fn shadow_alpha(colour: &ColourInfo) -> f32 {
    let avg = if colour.has_single_colour {
        colour.tl.0.to_array()
    } else {
        let (a, b, c, d) = (colour.tl.to_vector(), colour.tr.to_vector(), colour.bl.to_vector(), colour.br.to_vector());
        [(a[0] + b[0] + c[0] + d[0]) / 4.0, (a[1] + b[1] + c[1] + d[1]) / 4.0, (a[2] + b[2] + c[2] + d[2]) / 4.0, (a[3] + b[3] + c[3] + d[3]) / 4.0]
    };
    avg[0].max(avg[1]).max(avg[2]).powi(2)
}

/// framework: SpriteText.DrawNode.cs `Draw`: the colours, the shadow and the blending of a run.
pub(crate) fn text_rec(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool) -> TextRec {
    let n = tree.node(id);
    let st = n.text.as_deref().expect("a text node has text state");
    let (blend, approximated) = blend_of(&ci.blending, strict, &n.name);
    *approx |= approximated;
    let shadow = if st.shadow {
        let shadow_alpha = shadow_alpha(&ci.colour);
        let mut c = ci.colour;
        c.apply_child(ColourInfo::from_color4(st.shadow_colour).multiply_alpha(shadow_alpha));
        // premultipliedShadowOffset = ToScreenSpace(shadowOffset * Font.Size) - ToScreenSpace(Vector2.Zero)
        let o = di.matrix.transform(st.shadow_offset * st.font.size) - di.matrix.transform(Vec2::ZERO);
        Some((corners(&c), [o.x, o.y]))
    } else {
        None
    };
    TextRec { colour: corners(&ci.colour), shadow, blend }
}

/// A leaf's record from the properties.
pub(crate) fn leaf_rec(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool) -> Rec {
    match tree.node(id).kind {
        Kind::Box | Kind::Sprite => sprite_rec(tree, id, di, ci, strict, approx),
        Kind::Text => Rec::Text(text_rec(tree, id, di, ci, strict, approx)),
        Kind::Triangles => Rec::Triangles,
        Kind::Quads => Rec::Quads,
        Kind::Path => Rec::Path(PathRec { matrix: di.matrix, colour: ci.colour.tl.0.to_array() }),
        Kind::CircularProgress => {
            let (blend, approximated) = blend_of(&ci.blending, strict, &tree.node(id).name);
            *approx |= approximated;
            Rec::Progress(ProgressRec { matrix: di.matrix, size: tree.draw_size(id), colour: ci.colour.tl.0.to_array(), corners: corners(&ci.colour), blend })
        }
        Kind::Container | Kind::FillFlow | Kind::Grid => unreachable!("composites are walked, not drawn"),
    }
}

/// framework: CompositeDrawableDrawNode.ApplyState (what `Scene::composite_masking_begin` takes). `None` when the composite does not
/// mask. Panics as the framework does when an edge effect or a border is set without masking.
pub(crate) fn composite_masking(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo) -> Option<CompositeMasking> {
    let n = tree.node(id);
    let e = n.edge_effect();
    if !n.masking {
        assert!(!(n.border_thickness != 0.0 || e.kind != EdgeEffectType::None), "Can not have border effects/edge effects if masking is disabled. ({:?} {:?} {:?} {} {:?})", n.name, n.type_name, id, n.border_thickness, e.kind);
        return None;
    }
    let ds = tree.draw_size(id);
    let rect = RectF::new(0.0, 0.0, ds.x, ds.y);
    Some(CompositeMasking {
        draw_rectangle: [rect.x, rect.y, rect.w, rect.h],
        matrix: di.matrix.r,
        matrix_inverse: di.inverse.r,
        screen_space_aabb: quad_aabb(&Quad::from_rect(rect).mul(&di.matrix)),
        corner_radius: n.corner_radius,
        corner_exponent: n.corner_exponent,
        border_thickness: n.border_thickness,
        border_colour: corners(&n.border_colour()),
        masking_smoothness: n.masking_smoothness,
        edge_effect: osu_render::EdgeEffect {
            kind: match e.kind {
                EdgeEffectType::None => EdgeEffectKind::None,
                EdgeEffectType::Shadow => EdgeEffectKind::Shadow,
                EdgeEffectType::Glow => EdgeEffectKind::Glow,
            },
            colour: e.colour.to_array(),
            offset: [e.offset.x, e.offset.y],
            roundness: e.roundness,
            radius: e.radius,
            hollow: e.hollow,
        },
        draw_colour: corners(&ci.colour),
    })
}

/// framework: Drawable.DrawColourInfo of a `BufferedContainer` as `FrameBufferDrawColour` (`base.DrawColourInfo`): the colour the frame
/// buffer is blitted with. The container's cached `DrawColourInfo` is the one its children get (white); this is the ordinary one.
pub(crate) fn frame_buffer_draw_colour(tree: &Tree, id: NodeId, pci: &DrawColourInfo, pdi: &DrawInfo, di: &DrawInfo) -> DrawColourInfo {
    let n = tree.node(id);
    let mut ci = *pci;
    let mut local = n.blending;
    if n.parent.is_some() {
        local.copy_from_parent(&ci.blending);
    }
    local.apply_default_to_inherited();
    ci.blending = local;
    let our = if n.alpha != 1.0 { n.colour.multiply_alpha(n.alpha) } else { n.colour };
    if ci.colour.has_single_colour {
        ci.colour.apply_child(our);
    } else {
        let parent = n.parent.expect("a gradient colour needs a parent");
        let interp = Quad::from_rect(tree.draw_rectangle(id)).mul(&di.matrix.mul(&pdi.inverse));
        let ps = tree.draw_size(parent);
        ci.colour.apply_child_quad(our, [interp.tl / ps, interp.tr / ps, interp.bl / ps, interp.br / ps]);
    }
    ci
}

/// framework: BufferedDrawNode.ApplyState and BufferedContainerDrawNode.ApplyState: what `Scene::buffered_begin` takes. `pdi` and `pci`
/// are the parent's `DrawInfo` and `DrawColourInfo`, `di` the container's own.
pub(crate) fn buffered_begin_of(tree: &Tree, id: NodeId, pdi: &DrawInfo, pci: &DrawColourInfo, di: &DrawInfo, strict: bool, approx: &mut bool) -> BufferedBegin {
    let n = tree.node(id);
    let b = n.buffered.as_ref().expect("a buffered container");
    // screenSpaceDrawRectangle = Source.ScreenSpaceDrawQuad.AABBFloat, clipped to the root node unless the frame buffer is cached
    let mut rect = tree.screen_space_draw_quad_with(id, di).aabb_float();
    if !b.cached {
        let root = tree.screen_space_draw_quad(tree.root());
        rect = RectF::intersect(rect, RectF::new(root.tl.x, root.tl.y, root.width(), root.height()));
    }
    let true_ci = frame_buffer_draw_colour(tree, id, pci, pdi, di);
    // DrawColourInfo.Colour.ApplyChild(effectColour)
    let mut effect = true_ci.colour;
    effect.apply_child(b.effect_colour);
    // the blit's own blending: `DrawNode.Draw` sets the container's `DrawColourInfo.Blending` (its own, defaults applied)
    let mut own = n.blending;
    own.apply_default_to_inherited();
    let (blend, a1) = blend_of(&own, strict, &n.name);
    // DrawEffectBlending
    let mut eb = b.effect_blending;
    eb.copy_from_parent(&n.blending);
    eb.apply_default_to_inherited();
    let (effect_blend, a2) = blend_of(&eb, strict, &n.name);
    *approx |= a1 | a2;
    let radius = [crate::tree::blur_kernel_size(b.blur_sigma.x), crate::tree::blur_kernel_size(b.blur_sigma.y)];
    BufferedBegin {
        id: u64::from(id.0),
        rect: [rect.x, rect.y, rect.w, rect.h],
        background: b.background_colour.to_array(),
        frame_buffer_scale: [b.frame_buffer_scale.x, b.frame_buffer_scale.y],
        blur_sigma: [b.blur_sigma.x, b.blur_sigma.y],
        blur_radius: radius,
        blur_rotation: b.blur_rotation,
        grayscale: b.grayscale,
        draw_original: b.draw_original,
        effect_in_front: b.effect_in_front,
        colour: corners(&true_ci.colour),
        blend,
        effect_colour: corners(&effect),
        effect_blend,
        cached: b.cached,
    }
}

/// lazer: SegmentedGraphDrawNode.Draw: the quads of a `SegmentedGraph` node (a childless container with `Node::segmented`).
/// `parent` is the parent's `DrawInfo` and `DrawColourInfo`, `di` the graph's own.
fn emit_segments(tree: &Tree, sink: &mut impl Sink, id: NodeId, parent: (&DrawInfo, &DrawColourInfo), di: &DrawInfo, strict: bool, stats: &mut EmitStats) {
    let (pdi, pci) = parent;
    let node = tree.node(id);
    let Some(st) = node.segmented.as_deref() else { return };
    let own = frame_buffer_draw_colour(tree, id, pci, pdi, di);
    let (blend, approx) = blend_of(&own.blending, strict, &node.name);
    stats.blend_approximated += approx as u32;
    crate::segmented::draw_segments(st, tree.draw_size(id), &di.matrix, &own, blend, |q| {
        stats.quads += 1;
        sink.quad(q);
    });
}

fn put(sink: &mut impl Sink, tree: &Tree, id: NodeId, rec: &Rec, stats: &mut EmitStats, layout: Layout, shaders: Option<&QuadShaders>) {
    match rec {
        Rec::None => {}
        Rec::Quad(q) => {
            stats.quads += 1;
            // `shaders` is `None` for a whole walk with no custom-shader nodes (resolved once at
            // the walk's start), so the common case skips the per-quad lookup entirely.
            match shaders.and_then(|s| s.get(id)) {
                Some(sh) => {
                    let mut q = *q;
                    q.shader = Some(sh);
                    sink.quad(&q);
                }
                None => sink.quad(q),
            }
        }
        Rec::ShadowedQuad(shadow, glyph) => {
            stats.quads += 2;
            sink.quad(shadow);
            sink.quad(glyph);
        }
        Rec::Text(t) => {
            stats.texts += 1;
            if let Some(text) = tree.node(id).text.as_deref() {
                sink.text(&text.parts, t.colour, t.shadow, t.blend);
            }
        }
        Rec::Path(r) => {
            if let Some(p) = tree.node(id).path.as_deref() {
                let Some(full) = p.full.as_deref() else { return };
                if full.is_empty() {
                    return;
                }
                stats.quads += 1;
                // one scan: both coordinates come from this single `vertex_bounds` (the empty-vertices box is all zeros)
                let bounds = p.vertex_bounds();
                sink.path(&PathDraw {
                    id: p.id,
                    full,
                    origin: v2(bounds.x, bounds.y),
                    matrix: r.matrix,
                    layout,
                    radius: p.path_radius,
                    border: p.border_colour.to_array(),
                    body: p.body_colour.to_array(),
                    inner: p.inner_colour.map(|c| c.to_array()),
                    border_portion: p.border_portion,
                    shadow: p.shadow,
                    colour: r.colour,
                    range: p.range,
                });
            }
        }
        Rec::Progress(r) => {
            let node = tree.node(id);
            if let Some(c) = node.circular.as_deref() {
                stats.quads += 1;
                let glow = node.progress_glow.as_deref().map(|g| ProgressGlowDraw {
                    texture: g.texture.image(),
                    colour: SrgbColour(Color4::new(r.colour[0], r.colour[1], r.colour[2], r.colour[3])).mul(SrgbColour(g.colour)).to_vector(),
                    size: g.size,
                });
                sink.progress(&ProgressDraw { matrix: r.matrix, size: r.size, progress: c.progress, inner_radius: c.inner_radius, rounded_caps: c.rounded_caps, colour: r.colour, corners: r.corners, blend: r.blend, glow });
            }
        }
        Rec::Quads => {
            let node = tree.node(id);
            if let Some(quads) = node.quads.as_deref() {
                for q in quads {
                    stats.quads += 1;
                    sink.quad(q);
                }
            }
            if let Some(run) = &node.sprite_run {
                stats.quads += run.parts.len() as u32;
                sink.sprite_run(run);
            }
        }
        Rec::Triangles => {
            if let Some(st) = tree.node(id).triangles.as_deref() {
                for q in &st.quads {
                    stats.quads += 1;
                    sink.quad(q);
                }
            }
        }
    }
}

#[derive(Default)]
pub struct Emitter {
    /// Nodes drawn by one of lazer's own shaders (see `shader.rs`); the owner sets them each frame.
    pub shaders: QuadShaders,
    stats: EmitStats,
    /// Slider mesh ids (with layout mixed in, as `SceneSink::path` makes them) already sent with
    /// points to a `Scene`; later frames send none. Cleared when the layout changes.
    seen_paths: std::collections::HashSet<u64>,
    seen_layout: Option<Layout>,
    /// Whether `shaders` was non-empty at the reference walk's start (resolved once per walk).
    shaders_active: bool,
    /// the renderer's playfield layout for the root's size (where a `Path` goes)
    layout: Option<Layout>,
    /// vertex scratch of `SceneSink::path`
    scratch: Vec<[f32; 2]>,
    /// reusable scratch buffers for `walk_child` (reference walk)
    text_scratch: Vec<SpriteTextPart>,
    quad_scratch: Vec<UiQuad>,
}

/// The renderer's layout for a window of the root node's size.
fn layout_of(tree: &Tree) -> Layout {
    let s = tree.node(tree.root()).size;
    Layout::for_window(s.x, s.y)
}

impl Emitter {
    pub fn new() -> Emitter {
        Emitter::default()
    }

    /// Appends the tree's drawing to `scene` (which the caller clears per frame). Everything is in window pixels.
    ///
    /// Draws from the tree's caches (a walk over the alive, present nodes; no geometry is computed), so `Tree::update` (or
    /// `Tree::refresh`) must have run since the last property change. If it has not, or in strict mode, this falls back to
    /// `emit_reference`, which computes everything from the properties.
    /// A layout change mixes into every slider mesh id, so the seen set starts over.
    fn sync_seen_layout(&mut self, tree: &Tree) {
        let layout = layout_of(tree);
        if self.seen_layout != Some(layout) {
            self.seen_paths.clear();
            self.seen_layout = Some(layout);
        }
    }

    pub fn emit(&mut self, tree: &Tree, scene: &mut Scene, options: EmitOptions) -> EmitStats {
        if options.strict || !tree.is_refreshed() {
            return self.emit_reference(tree, scene, options);
        }
        self.sync_seen_layout(tree);
        let mut scratch = std::mem::take(&mut self.scratch);
        let mut seen = std::mem::take(&mut self.seen_paths);
        let stats = self.emit_cached_to(tree, &mut SceneSink(scene, &mut scratch, &mut seen));
        self.scratch = scratch;
        self.seen_paths = seen;
        stats
    }

    /// As `emit`, but computes every quad and colour from the properties as the framework does, without any cache.
    pub fn emit_reference(&mut self, tree: &Tree, scene: &mut Scene, options: EmitOptions) -> EmitStats {
        self.sync_seen_layout(tree);
        let mut scratch = std::mem::take(&mut self.scratch);
        let mut seen = std::mem::take(&mut self.seen_paths);
        let stats = self.emit_reference_to(tree, &mut SceneSink(scene, &mut scratch, &mut seen), options);
        self.scratch = scratch;
        self.seen_paths = seen;
        stats
    }

    /// `emit` into any `Sink` (test hook).
    pub fn emit_cached_to<S: Sink>(&mut self, tree: &Tree, sink: &mut S) -> EmitStats {
        let mut stats = EmitStats::default();
        let root = tree.root();
        if tree.hot[root.0 as usize].present() {
            // Resolved once here: `None` when no node has a custom shader this walk.
            let shaders = if self.shaders.is_empty() { None } else { Some(&self.shaders) };
            walk_cached(tree, sink, root, &mut stats, layout_of(tree), shaders);
        }
        self.stats = stats;
        stats
    }

    /// `emit_reference` into any `Sink` (test hook).
    pub fn emit_reference_to<S: Sink>(&mut self, tree: &Tree, sink: &mut S, options: EmitOptions) -> EmitStats {
        self.stats = EmitStats::default();
        self.shaders_active = !self.shaders.is_empty();
        self.layout = Some(layout_of(tree));
        let root = tree.root();
        let n = tree.node(root);
        let di = tree.child_draw_info(root, &DrawInfo::IDENTITY);
        let ci = tree.child_draw_colour_info(root, &DrawColourInfo::ROOT, &DrawInfo::IDENTITY, &di);
        if n.is_present() {
            self.walk_composite(tree, sink, options, root, &di, &ci);
        }
        self.stats
    }

    fn walk_composite<S: Sink>(&mut self, tree: &Tree, sink: &mut S, o: EmitOptions, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo) {
        let n = tree.node(id);
        self.stats.containers_visited += 1;
        if n.buffered.is_some() {
            let (pdi, pci) = match n.parent {
                Some(p) => (tree.draw_info(p), tree.draw_colour_info(p)),
                None => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
            };
            let mut approx = false;
            let b = buffered_begin_of(tree, id, &pdi, &pci, di, o.strict, &mut approx);
            self.stats.blend_approximated += approx as u32;
            self.stats.buffered += 1;
            sink.begin_buffered(&b);
        }
        if n.segmented.is_some() {
            let (pdi, pci) = match n.parent {
                Some(p) => (tree.draw_info(p), tree.draw_colour_info(p)),
                None => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
            };
            emit_segments(tree, sink, id, (&pdi, &pci), di, o.strict, &mut self.stats);
        }
        let mask = composite_masking(tree, id, di, ci);
        if let Some(m) = &mask {
            self.stats.masks += 1;
            self.stats.edge_effects += (m.edge_effect.kind != EdgeEffectKind::None) as u32;
            sink.begin_masking(m);
        }
        for c in &n.alive {
            let child = tree.node(*c);
            if let Some(original) = child.proxy_of {
                // lazer: ProxyDrawNode draws the original's draw node here (see `proxy.rs`)
                if tree.proxy_original_drawn(original) {
                    let odi = tree.draw_info(original);
                    let oci = tree.draw_colour_info(original);
                    self.walk_child(tree, sink, o, original, &odi, &oci);
                }
                continue;
            }
            if !child.is_present() || child.proxied {
                continue;
            }
            let cdi = tree.child_draw_info(*c, di);
            let cci = tree.child_draw_colour_info(*c, ci, di, &cdi);
            self.walk_child(tree, sink, o, *c, &cdi, &cci);
        }
        if mask.is_some() {
            sink.end_masking();
        }
        if n.buffered.is_some() {
            sink.end_buffered();
        }
    }

    /// One drawn child of `walk_composite` (or the original of a proxy), with its own `DrawInfo` and `DrawColourInfo`.
    fn walk_child<S: Sink>(&mut self, tree: &Tree, sink: &mut S, o: EmitOptions, c: NodeId, cdi: &DrawInfo, cci: &DrawColourInfo) {
        let child = tree.node(c);
        if child.kind.is_composite() {
            self.walk_composite(tree, sink, o, c, cdi, cci);
            return;
        }
        let mut approx = false;
        if child.kind == Kind::Text {
            self.text_scratch.clear();
            text_parts_into(&child.text.as_deref().expect("text state").characters, cdi, &mut self.text_scratch);
        }
        let rec = leaf_rec(tree, c, cdi, cci, o.strict, &mut approx);
        if child.kind == Kind::Triangles {
            self.quad_scratch.clear();
            crate::triangles::triangle_quads_into(tree, c, cdi, cci, o.strict, &mut approx, &mut self.quad_scratch);
            for q in &self.quad_scratch {
                self.stats.quads += 1;
                sink.quad(q);
            }
            self.stats.blend_approximated += approx as u32;
            return;
        }
        self.stats.blend_approximated += approx as u32;
        // `put` draws a text node's own parts; the reference walk has computed them fresh into `self.text_scratch`
        match &rec {
            Rec::Text(t) => {
                self.stats.texts += 1;
                sink.text(&self.text_scratch, t.colour, t.shadow, t.blend);
            }
            other => {
                let shaders = if self.shaders_active { Some(&self.shaders) } else { None };
                put(sink, tree, c, other, &mut self.stats, self.layout.expect("layout set by the walk start"), shaders)
            }
        }
    }
}

fn walk_cached<S: Sink>(tree: &Tree, sink: &mut S, id: NodeId, stats: &mut EmitStats, layout: Layout, shaders: Option<&QuadShaders>) {
    stats.containers_visited += 1;
    let ch = tree.hot[id.0 as usize];
    let cflags = ch.cflags;
    let masking = cflags & CF_MASKING != 0;
    let buffered = cflags & CF_BUFFERED != 0;
    let segmented = cflags & CF_SEGMENTED != 0;
    if buffered {
        let (pdi, pci) = match ch.parent {
            NO_PARENT => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
            p => {
                let dc = tree.draw_cache[p as usize];
                (dc.di, dc.ci)
            }
        };
        let mut approx = false;
        let b = buffered_begin_of(tree, id, &pdi, &pci, &tree.draw_cache[id.0 as usize].di, false, &mut approx);
        stats.blend_approximated += approx as u32;
        stats.buffered += 1;
        sink.begin_buffered(&b);
    }
    if segmented {
        let (pdi, pci) = match ch.parent {
            NO_PARENT => (DrawInfo::IDENTITY, DrawColourInfo::ROOT),
            p => {
                let dc = tree.draw_cache[p as usize];
                (dc.di, dc.ci)
            }
        };
        emit_segments(tree, sink, id, (&pdi, &pci), &tree.draw_cache[id.0 as usize].di, false, stats);
    }
    let node = tree.node(id);
    if masking {
        let m = node.cmask.as_deref().expect("a drawn masking composite has its masking record");
        stats.masks += 1;
        stats.edge_effects += (m.edge_effect.kind != EdgeEffectKind::None) as u32;
        sink.begin_masking(m);
    }
    for &c in &node.alive {
        let h = tree.hot[c.0 as usize];
        if h.cflags & CF_PROXY != 0 {
            // lazer: ProxyDrawNode draws the original's draw node here (see `proxy.rs`)
            if let Some(original) = tree.node(c).proxy_of
                && tree.proxy_original_drawn(original)
            {
                let oh = tree.hot[original.0 as usize];
                if oh.leaf() {
                    put(sink, tree, original, &tree.recs[original.0 as usize], stats, layout, shaders);
                    stats.blend_approximated += oh.approx as u32;
                } else {
                    walk_cached(tree, sink, original, stats, layout, shaders);
                }
            }
            continue;
        }
        if !h.present() || h.cflags & CF_PROXIED != 0 {
            continue;
        }
        if h.leaf() {
            put(sink, tree, c, &tree.recs[c.0 as usize], stats, layout, shaders);
            stats.blend_approximated += h.approx as u32;
        } else {
            walk_cached(tree, sink, c, stats, layout, shaders);
        }
    }
    if masking {
        sink.end_masking();
    }
    if buffered {
        sink.end_buffered();
    }
}
