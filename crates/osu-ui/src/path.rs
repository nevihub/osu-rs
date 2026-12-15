//! osu-framework's `Path` (the base of lazer's `DrawableSliderPath`): vertices and a path radius, drawn as a thick polyline.
//!
//! framework: osu.Framework/Graphics/Lines/Path.cs (`Vertices`, `PathRadius`, `vertexBounds`, `PositionInBoundingBox`),
//! osu.Framework/Graphics/Lines/SmoothPath.cs (the 1D colour texture), osu.Game.Rulesets.Osu/Skinning/Default/DrawableSliderPath.cs.
//!
//! What the node keeps: the vertices as lazer sets them (what the oracle dumps as `path_vertices`), the radius, and the colours of
//! the 1D texture (`ColourAt`: the border colour up to `border_portion` of the radius from the edge, the body colour inside). The
//! node's `Size` is set by its owner, as `SnakingSliderBody` does (it fixes the size of the finished path).
//!
//! Drawing goes through `osu-render`'s slider mesh (`Scene::slider_body`), which shades each pixel once from the centre line, as
//! lazer's `PathPrepass` does. A snaking path draws the same full polyline with a visible range (`range`, fractions of its length)
//! instead of building a new mesh per frame: `full` is the full vertex list, `id` names it for the renderer's mesh cache.
//! The colours here are the texture's as lazer builds it with a draw colour of white; the node's draw colour multiplies them
//! (`Path.DrawColourInfo` is white and the buffered node is drawn with the real colour, so the result is the same product).
//!
//! The shadow ring of a legacy body is a `shadow` field next to the gradient: the renderer's slider shader keeps one ramp for it.
//!
//! shortcut: the 1D colour texture is analytic (a hard border/body switch plus the renderer's own edge coverage), where lazer
//! samples `2 * radius` texels with `aa_portion` 0.02; compare by pixels and tighten when they differ.

use crate::math::*;
use crate::node::*;
use crate::tree::Tree;
use crate::colour::Color4;
use std::sync::Arc;

#[derive(Clone, Debug)]
pub struct PathState {
    /// `Path.Vertices`
    pub vertices: Vec<Vec2>,
    /// `Path.PathRadius`
    pub path_radius: f32,
    /// the texture colour for positions up to `border_portion` (`DrawableSliderPath.ColourAt`)
    pub border_colour: Color4,
    /// the texture colour inside the border
    pub body_colour: Color4,
    /// With a gradient body (`set_path_gradient`): the texture colour on the centre line. The colour then runs linearly from
    /// `body_colour` at the border to this one at the centre line (lazer: `SliderBody.DefaultDrawableSliderPath.ColourAt`).
    pub inner_colour: Option<Color4>,
    /// `CalculatedBorderPortion`
    pub border_portion: f32,
    /// A shadow ring on a gradient body: (portion of the radius, alpha at its inner end). Black fades in from alpha 0 at the outer edge
    /// (`LegacyDrawableSliderPath.ColourAt`'s `shadow_portion` and `shadow`).
    pub shadow: Option<(f32, f32)>,
    /// the polyline to draw (the whole path), in the same coordinates as `vertices`
    pub full: Option<Arc<[Vec2]>>,
    /// Snaked view into `full`: `(start_pt, lo, hi, end_pt)` stands for `[start_pt] ++ full[lo..hi] ++ [end_pt]`.
    pub slice: Option<(Vec2, usize, usize, Vec2)>,
    /// the visible part of `full` as fractions of its length
    pub range: [f32; 2],
    /// the renderer's mesh id of `full`
    pub id: u64,
    /// `vertex_bounds` cache; invalidated by `set_path_vertices`/`set_path_radius` (the only writers of
    /// `vertices`/`path_radius`). Interior mutability because readers hold `&PathState`.
    pub(crate) bounds_cache: std::cell::Cell<Option<RectF>>,
}

impl Default for PathState {
    fn default() -> Self {
        PathState {
            vertices: Vec::new(),
            path_radius: 10.0,
            border_colour: Color4::WHITE,
            body_colour: Color4::WHITE,
            inner_colour: None,
            border_portion: 0.0,
            shadow: None,
            full: None,
            slice: None,
            range: [0.0, 1.0],
            id: 0,
            bounds_cache: std::cell::Cell::new(None),
        }
    }
}

impl PathState {
    /// framework: Path.vertexBounds (the box always includes the origin).
    pub fn vertex_bounds(&self) -> RectF {
        if let Some(b) = self.bounds_cache.get() { return b; }
        let (r, mut x0, mut y0, mut x1, mut y1) = (self.path_radius, 0.0f32, 0.0f32, 0.0f32, 0.0f32);
        let mut add = |v: Vec2| { (x0, y0, x1, y1) = (x0.min(v.x - r), y0.min(v.y - r), x1.max(v.x + r), y1.max(v.y + r)); };
        if let (Some((s, lo, hi, e)), Some(full)) = (self.slice, self.full.as_deref()) {
            add(s); for &v in &full[lo..hi] { add(v); } add(e);
        } else {
            for &v in &self.vertices { add(v); }
        }
        let b = RectF::new(x0, y0, x1 - x0, y1 - y0);
        self.bounds_cache.set(Some(b));
        b
    }

    /// framework: Path.PositionInBoundingBox
    pub fn position_in_bounding_box(&self, pos: Vec2) -> Vec2 {
        let b = self.vertex_bounds();
        pos - v2(b.x, b.y)
    }
}

impl Tree {
    fn path_state(&mut self, id: NodeId) -> &mut PathState {
        let n = &mut self.nodes[id.0 as usize];
        assert!(n.kind == Kind::Path, "not a Path");
        n.path.get_or_insert_with(Default::default)
    }

    /// `Path.Vertices = ...`
    pub fn set_path_vertices(&mut self, id: NodeId, vertices: &[Vec2]) {
        let p = self.path_state(id);
        p.slice = None;
        p.bounds_cache.set(None);
        p.vertices.clear();
        p.vertices.extend_from_slice(vertices);
        self.inv_geo(id);
    }

    /// Snaked `Path.Vertices` as `[start] ++ full[range] ++ [end]` with precomputed `bounds` (zero copies).
    pub fn set_path_slice(&mut self, id: NodeId, start: Vec2, range: std::ops::Range<usize>, end: Vec2, bounds: RectF) {
        let p = self.path_state(id);
        p.slice = Some((start, range.start, range.end, end));
        p.bounds_cache.set(Some(bounds));
        self.inv_geo(id);
    }

    /// Makes room for `n` vertices, so later `set_path_vertices` calls up to that length do not allocate.
    pub fn reserve_path_vertices(&mut self, id: NodeId, n: usize) {
        let p = self.path_state(id);
        p.vertices.reserve(n.saturating_sub(p.vertices.len()));
    }

    /// `Path.PathRadius = ...`
    pub fn set_path_radius(&mut self, id: NodeId, radius: f32) {
        let p = self.path_state(id);
        if p.path_radius == radius {
            return;
        }
        p.bounds_cache.set(None);
        p.path_radius = radius;
        self.inv_geo(id);
    }

    /// The colours `ColourAt` gives: the border up to `border_portion`, the body inside.
    pub fn set_path_colours(&mut self, id: NodeId, border: Color4, body: Color4, border_portion: f32) {
        let p = self.path_state(id);
        if p.border_colour == border && p.body_colour == body && p.inner_colour.is_none() && p.border_portion == border_portion {
            return;
        }
        p.border_colour = border;
        p.body_colour = body;
        p.inner_colour = None;
        p.border_portion = border_portion;
        self.inv_geo(id);
    }

    /// The colours of a gradient body: the border up to `border_portion`, then a straight ramp from `body` (at the border) to `inner`
    /// (on the centre line), as `DefaultDrawableSliderPath.ColourAt` gives (`opacity_at_edge` to `opacity_at_centre` over `GRADIENT_PORTION`).
    pub fn set_path_gradient(&mut self, id: NodeId, border: Color4, body: Color4, inner: Color4, border_portion: f32) {
        let p = self.path_state(id);
        if p.border_colour == border && p.body_colour == body && p.inner_colour == Some(inner) && p.border_portion == border_portion {
            return;
        }
        p.border_colour = border;
        p.body_colour = body;
        p.inner_colour = Some(inner);
        p.border_portion = border_portion;
        self.inv_geo(id);
    }

    /// Sets the shadow ring of a gradient body (see `PathState::shadow`); `None` removes it.
    pub fn set_path_shadow(&mut self, id: NodeId, shadow: Option<(f32, f32)>) {
        let p = self.path_state(id);
        if p.shadow == shadow {
            return;
        }
        p.shadow = shadow;
        self.inv_geo(id);
    }

    /// The polyline the renderer draws and the visible part of it (see the module docs).
    pub fn set_path_render(&mut self, id: NodeId, full: Arc<[Vec2]>, id_for_mesh: u64) {
        let p = self.path_state(id);
        p.full = Some(full);
        p.id = id_for_mesh;
        self.inv_geo(id);
    }

    pub fn set_path_range(&mut self, id: NodeId, start: f32, end: f32) {
        let p = self.path_state(id);
        if p.range == [start, end] {
            return;
        }
        p.range = [start, end];
        self.inv_geo(id);
    }

    pub fn path(&self, id: NodeId) -> Option<&PathState> {
        self.nodes[id.0 as usize].path.as_deref()
    }
}
