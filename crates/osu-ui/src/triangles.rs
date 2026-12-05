//! `TrianglesV2`: lazer's drifting outlined triangles (a `Drawable` that draws one quad per particle with the `TriangleBorder` shader).
//!
//! lazer: osu.Game/Graphics/Backgrounds/TrianglesV2.cs TrianglesV2
//!
//! The particles live in the node (`TrianglesState`); `Tree::update` runs `TrianglesV2.Update` for a present node (`update_subtree`) and
//! `LoadComplete` (`Reset`) on its first update. The draw is `TrianglesDrawNode.Draw`: `triangle_quads_into` makes the
//! `osu_render::UiQuad`s from the node's `DrawInfo` and `DrawColourInfo` (they are cached in `Node::triangles`, refreshed with the
//! geometry caches). The random numbers come from `rng` (the caller's `RNG.NextSingle` or a seeded `Random.NextDouble` cast to float).

use crate::colour::{ColourInfo, DrawColourInfo};
use crate::emit::{blend_of, corners};
use crate::math::*;
use crate::node::*;
use crate::tree::Tree;
use osu_render::{Corners, UiQuad, UiTexture};

const TRIANGLE_SIZE: f32 = 100.0;
const BASE_VELOCITY: f32 = 50.0;
/// sqrt(3) / 2
const EQUILATERAL_TRIANGLE_RATIO: f32 = 0.866;
/// `ushort.MaxValue / (IRenderer.VERTICES_PER_QUAD + 2)`
const MAX_TRIANGLES: i32 = 65535 / 6;

/// `TrianglesV2.TriangleParticle`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TriangleParticle {
    /// The position of the top vertex of the triangle (relative to the node's draw size).
    pub position: Vec2,
    pub speed_multiplier: f32,
}

/// The properties and particles of a `TrianglesV2`.
pub struct TrianglesState {
    /// `Thickness`
    pub thickness: f32,
    /// `ScaleAdjust`
    pub scale_adjust: f32,
    /// `ClampAxes`
    pub clamp_axes: Axes,
    /// `SpawnRatio`
    pub spawn_ratio: f32,
    /// `Velocity`
    pub velocity: f32,
    /// `CreateNewTriangles`
    pub create_new_triangles: bool,
    /// `AimCount`
    pub aim_count: i32,
    pub parts: Vec<TriangleParticle>,
    /// `nextRandom`: `RNG.NextSingle()` or `(float)stableRandom.NextDouble()`.
    pub rng: Box<dyn FnMut() -> f32>,
    /// `LoadComplete` has run (`Reset` at the first update).
    pub(crate) started: bool,
    /// What `Draw` hands to the renderer, valid with the geometry caches.
    pub(crate) quads: Vec<UiQuad>,
}

impl Default for TrianglesState {
    fn default() -> Self {
        TrianglesState {
            thickness: 0.02,
            scale_adjust: 1.0,
            clamp_axes: Axes::BOTH,
            spawn_ratio: 1.0,
            velocity: 1.0,
            create_new_triangles: true,
            aim_count: 0,
            parts: Vec::new(),
            rng: Box::new(|| panic!("TrianglesV2 needs a random source: call Tree::set_triangles_rng")),
            started: false,
            quads: Vec::new(),
        }
    }
}

impl TrianglesState {
    fn next_random(&mut self) -> f32 {
        (self.rng)()
    }

    /// lazer: TrianglesV2.CreateTriangle
    fn create_particle_speed(&mut self) -> f32 {
        const STD_DEV: f32 = 0.16;
        const MEAN: f32 = 0.5;
        let u1 = 1.0 - self.next_random(); // uniform(0,1] random floats
        let u2 = 1.0 - self.next_random();
        let rand_std_normal = ((-2.0 * (u1 as f64).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2 as f64).sin()) as f32; // random normal(0,1)
        (MEAN + STD_DEV * rand_std_normal).max(0.1) // random normal(mean,stdDev^2)
    }

    /// lazer: TrianglesV2.createTriangle
    fn create_triangle(&mut self, random_y: bool, draw_height: f32) -> TriangleParticle {
        let speed_multiplier = self.create_particle_speed();
        let mut y = 1.0f32;
        if random_y {
            // since triangles are drawn from the top - allow them to be positioned a bit above the screen
            let max_offset = TRIANGLE_SIZE * self.scale_adjust * EQUILATERAL_TRIANGLE_RATIO / draw_height;
            // Interpolation.ValueAt(time, -maxOffset, 1f, 0f, 1f) is computed in double
            let time = self.next_random() as f64;
            let (v1, v2_) = (-max_offset as f64, 1.0f64);
            // val1 == val2 or current == 0 gives val1, which the formula gives too
            y = (v1 + time * (v2_ - v1)) as f32;
        }
        let x = self.next_random();
        TriangleParticle { position: v2(x, y), speed_multiplier }
    }

    /// lazer: TrianglesV2.addTriangles
    fn add_triangles(&mut self, random_y: bool, draw_size: Vec2) {
        self.aim_count = (draw_size.x * 0.02 * self.spawn_ratio).clamp(1.0, MAX_TRIANGLES as f32) as i32;
        let current = self.parts.len() as i32;
        if self.aim_count - current == 0 {
            return;
        }
        let mut i = 0;
        while i < self.aim_count - current {
            let p = self.create_triangle(random_y, draw_size.y);
            self.parts.push(p);
            i += 1;
        }
    }

    /// lazer: TrianglesV2.Reset
    fn reset(&mut self, draw_size: Vec2) {
        self.parts.clear();
        self.add_triangles(true, draw_size);
    }

    /// lazer: TrianglesV2.Update with `Time.Elapsed` in milliseconds. Returns whether anything may have changed what is drawn.
    fn update(&mut self, draw_size: Vec2, elapsed: f64) {
        if self.create_new_triangles {
            self.add_triangles(false, draw_size);
        }
        let elapsed_seconds = (elapsed as f32) / 1000.0;
        if elapsed_seconds == 0.0 {
            return;
        }
        // Since position is relative, the velocity needs to scale inversely with DrawHeight.
        let moved_distance = -elapsed_seconds * self.velocity * BASE_VELOCITY / draw_size.y;
        let mut i = 0;
        // the C# loop skips the element after a removed one (`RemoveAt(i)` then `i++`); kept
        while i < self.parts.len() {
            let mut p = self.parts[i];
            p.position.y += 0.5f32.max(self.parts[i].speed_multiplier) * moved_distance;
            self.parts[i] = p;
            let bottom_pos = self.parts[i].position.y + TRIANGLE_SIZE * self.scale_adjust * EQUILATERAL_TRIANGLE_RATIO / draw_size.y;
            if bottom_pos < 0.0 {
                self.parts.remove(i);
            }
            i += 1;
        }
    }
}

impl Tree {
    /// Gives a `Kind::Triangles` node its random source (`RNG.NextSingle`, or a seeded generator's `NextDouble` as `float`).
    pub fn set_triangles_rng(&mut self, id: NodeId, rng: Box<dyn FnMut() -> f32>) {
        self.triangles_mut(id).rng = rng;
    }

    /// The state of a `Kind::Triangles` node. Properties set through it before the first update take effect at `LoadComplete`; call
    /// `Tree::triangles_changed` after changing a drawing property later.
    pub fn triangles_mut(&mut self, id: NodeId) -> &mut TrianglesState {
        let n = self.n(id);
        assert!(n.kind == Kind::Triangles, "not a TrianglesV2");
        n.triangles.get_or_insert_with(Default::default)
    }

    /// A drawing property of the triangles (`Thickness`, `ScaleAdjust`, `ClampAxes`) changed.
    pub fn triangles_changed(&mut self, id: NodeId) {
        self.inv_geo(id);
    }

    /// `TrianglesV2.SpawnRatio`: setting it after load resets the particles (`spawnRatio.BindValueChanged(_ => Reset())`).
    pub fn set_triangles_spawn_ratio(&mut self, id: NodeId, ratio: f32) {
        let ds = self.draw_size(id);
        let st = self.triangles_mut(id);
        if st.spawn_ratio != ratio {
            st.spawn_ratio = ratio;
            if st.started {
                st.reset(ds);
                self.inv_geo(id);
            }
        }
    }

    /// `LoadComplete` and `Update` of a present `TrianglesV2` (called by `update_subtree`).
    pub(crate) fn update_triangles(&mut self, id: NodeId, elapsed: f64) {
        let ds = self.draw_size(id);
        let st = self.triangles_mut(id);
        if !st.started {
            st.started = true;
            // LoadComplete: spawnRatio.BindValueChanged(_ => Reset(), true)
            st.reset(ds);
        }
        st.update(ds, elapsed);
        self.inv_geo(id);
    }
}

/// lazer: TrianglesV2.TrianglesDrawNode.ApplyState / Draw: the quads of one frame, in draw order.
pub(crate) fn triangle_quads_into(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool, out: &mut Vec<UiQuad>) {
    out.clear();
    let n = tree.node(id);
    let Some(st) = n.triangles.as_deref() else { return };
    if st.aim_count == 0 || st.thickness == 0.0 {
        return;
    }
    let size = tree.draw_size(id);
    let triangle_size = v2(1.0, EQUILATERAL_TRIANGLE_RATIO) * TRIANGLE_SIZE * st.scale_adjust;
    let m = &di.matrix;
    let tq = Quad { tl: m.transform(Vec2::ZERO), tr: m.transform(v2(TRIANGLE_SIZE, 0.0)), bl: m.transform(v2(0.0, triangle_size.y)), br: m.transform(triangle_size) };
    let texel_size = 1.5 / tq.height();
    let (blend, approximated) = blend_of(&ci.blending, strict, &n.name);
    *approx |= approximated;
    let relative_size = v2(triangle_size.x / size.x, triangle_size.y / size.y);
    for p in &st.parts {
        let top_left = p.position - v2(relative_size.x * 0.5, 0.0);
        let (cl_tl, cl_size) = clamped_quad(st.clamp_axes, top_left, relative_size);
        let quad = Quad::from_rect(RectF::new(cl_tl.x, cl_tl.y, cl_size.x, cl_size.y));
        let draw_quad = Quad {
            tl: m.transform(quad.tl * size),
            tr: m.transform(quad.tr * size),
            bl: m.transform(quad.bl * size),
            br: m.transform(quad.br * size),
        };
        // RectangleF(quad.TopLeft.X - topLeft.X, quad.TopLeft.Y - topLeft.Y, quad.Width, quad.Height) / relativeSize
        let coords = [(quad.tl.x - top_left.x) / relative_size.x, (quad.tl.y - top_left.y) / relative_size.y, quad.width() / relative_size.x, quad.height() / relative_size.y];
        let colour = interpolate_quad(&ci.colour, &quad);
        let mut q = UiQuad::new(
            UiTexture::White,
            Corners { tl: [draw_quad.tl.x, draw_quad.tl.y], tr: [draw_quad.tr.x, draw_quad.tr.y], bl: [draw_quad.bl.x, draw_quad.bl.y], br: [draw_quad.br.x, draw_quad.br.y] },
            corners(&colour),
        );
        q.texture_coords = Some(coords);
        q.blend = blend;
        q.triangle = Some([st.thickness, texel_size]);
        out.push(q);
    }
}

/// lazer: TrianglesV2.TrianglesDrawNode.getClampedQuad: the clamped top-left and size.
fn clamped_quad(clamp_axes: Axes, top_left: Vec2, mut size: Vec2) -> (Vec2, Vec2) {
    let mut clamped = top_left;
    if clamp_axes == Axes::X || clamp_axes == Axes::BOTH {
        clamped.x = top_left.x.clamp(0.0, 1.0);
        size.x = (top_left.x + size.x).clamp(0.0, 1.0) - clamped.x;
    }
    if clamp_axes == Axes::Y || clamp_axes == Axes::BOTH {
        clamped.y = top_left.y.clamp(0.0, 1.0);
        size.y = (top_left.y + size.y).clamp(0.0, 1.0) - clamped.y;
    }
    (clamped, size)
}

/// framework: ColourInfo.Interpolate(Quad)
fn interpolate_quad(c: &ColourInfo, q: &Quad) -> ColourInfo {
    if c.has_single_colour {
        return *c;
    }
    ColourInfo { tl: c.interpolate_at(q.tl), tr: c.interpolate_at(q.tr), bl: c.interpolate_at(q.bl), br: c.interpolate_at(q.br), has_single_colour: false }
}
