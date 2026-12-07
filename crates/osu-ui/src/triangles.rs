//! `TrianglesV2`: lazer's drifting outlined triangles (a `Drawable` that draws one quad per particle with the `TriangleBorder` shader).
//!
//! lazer: osu.Game/Graphics/Backgrounds/TrianglesV2.cs TrianglesV2
//!
//! The particles live in the node (`TrianglesState`); `Tree::update` runs `TrianglesV2.Update` for a present node (`update_subtree`) and
//! `LoadComplete` (`Reset`) on its first update. The draw is `TrianglesDrawNode.Draw`: `triangle_quads_into` makes the
//! `osu_render::UiQuad`s from the node's `DrawInfo` and `DrawColourInfo` (they are cached in `Node::triangles`, refreshed with the
//! geometry caches). The random numbers come from `rng` (the caller's `RNG.NextSingle` or a seeded `Random.NextDouble` cast to float).

use crate::colour::{ColourInfo, DrawColourInfo};
use crate::Color4;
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
    /// Set for lazer's older `Triangles` (`Tree::set_triangles_legacy`): its particles and settings, which the V2 fields above do not
    /// have. The fields `spawn_ratio`, `clamp_axes`, `velocity`, `create_new_triangles`, `aim_count`, `rng` and `started` are shared.
    pub legacy: Option<Box<LegacyTriangles>>,
}

/// `Triangles.TriangleParticle`
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LegacyParticle {
    /// The position of the top vertex of the triangle (relative to the node's draw size).
    pub position: Vec2,
    pub scale: f32,
    /// `ColourShade`
    pub colour_shade: f32,
    pub colour: Color4,
}

/// The properties and particles of lazer's `Triangles` (osu.Game/Graphics/Backgrounds/Triangles.cs), the older class the osu! hit
/// circle's `TrianglesPiece` derives from.
pub struct LegacyTriangles {
    /// `TriangleScale`
    pub triangle_scale: f32,
    /// `ColourLight` / `ColourDark`
    pub colour_light: Color4,
    pub colour_dark: Color4,
    /// `HideAlphaDiscrepancies`
    pub hide_alpha_discrepancies: bool,
    pub parts: Vec<LegacyParticle>,
}

impl LegacyTriangles {
    /// `Triangles` as constructed: `TriangleScale = 1`, light white, dark black, `HideAlphaDiscrepancies = true`.
    pub fn new() -> LegacyTriangles {
        LegacyTriangles { triangle_scale: 1.0, colour_light: Color4::WHITE, colour_dark: Color4::BLACK, hide_alpha_discrepancies: true, parts: Vec::new() }
    }
}

impl Default for LegacyTriangles {
    fn default() -> Self {
        Self::new()
    }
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
            legacy: None,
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

/// lazer: osu.Game/Graphics/Backgrounds/Triangles.cs (the older class; `TrianglesV2` is above). Random numbers are the state's `rng`.
impl TrianglesState {
    /// lazer: Triangles.getRandomPosition
    fn legacy_random_position(&mut self, random_y: bool, scale: f32, draw_height: f32) -> Vec2 {
        let mut y = 1.0f32;
        if random_y {
            // since triangles are drawn from the top - allow them to be positioned a bit above the screen
            let max_offset = TRIANGLE_SIZE * scale * EQUILATERAL_TRIANGLE_RATIO / draw_height;
            // Interpolation.ValueAt(nextRandom(), -maxOffset, 1f, 0f, 1f): the float overload computes in double
            let time = self.next_random() as f64;
            let (v1, v2_) = (-max_offset as f64, 1.0f64);
            y = (v1 + time * (v2_ - v1)) as f32;
        }
        v2(self.next_random(), y)
    }

    /// lazer: Triangles.CreateTriangle (the scale) and createTriangle
    fn legacy_create_triangle(&mut self, random_y: bool, draw_height: f32) -> LegacyParticle {
        const STD_DEV: f32 = 0.16;
        const MEAN: f32 = 0.5;
        let triangle_scale = self.legacy.as_ref().expect("legacy triangles").triangle_scale;
        let u1 = 1.0 - self.next_random(); // uniform(0,1] random floats
        let u2 = 1.0 - self.next_random();
        let rand_std_normal = ((-2.0 * (u1 as f64).ln()).sqrt() * (2.0 * std::f64::consts::PI * u2 as f64).sin()) as f32; // random normal(0,1)
        let scale = (triangle_scale * (MEAN + STD_DEV * rand_std_normal)).max(0.1); // random normal(mean,stdDev^2)
        let position = self.legacy_random_position(random_y, scale, draw_height);
        let colour_shade = self.next_random();
        let lg = self.legacy.as_ref().expect("legacy triangles");
        // CreateTriangleShade: Interpolation.ValueAt(shade, colourDark, colourLight, 0, 1)
        let colour = crate::colour::lerp_color4(colour_shade as f64, lg.colour_dark, lg.colour_light, 0.0, 1.0, |x| x);
        LegacyParticle { position, scale, colour_shade, colour }
    }

    /// lazer: Triangles.Reset(seed); `seeded` is the `stableRandom` of a new seed.
    fn legacy_reset(&mut self, draw_size: Vec2, seeded: Option<Box<dyn FnMut() -> f32>>) {
        if let Some(r) = seeded {
            self.rng = r;
        }
        // Limited by the maximum size of QuadVertexBuffer for safety.
        let triangle_scale = self.legacy.as_ref().expect("legacy triangles").triangle_scale;
        let aim = (MAX_TRIANGLES as f32).min(draw_size.x * draw_size.y * 0.002 / (triangle_scale * triangle_scale) * self.spawn_ratio);
        self.aim_count = aim as i32;
        let current = self.legacy.as_ref().expect("legacy triangles").parts.len() as i32;
        if current == self.aim_count {
            for i in 0..current as usize {
                let scale = self.legacy.as_ref().expect("legacy triangles").parts[i].scale;
                let p = self.legacy_random_position(true, scale, draw_size.y);
                self.legacy.as_mut().expect("legacy triangles").parts[i].position = p;
            }
        } else {
            self.legacy.as_mut().expect("legacy triangles").parts.clear();
            for _ in 0..self.aim_count {
                let p = self.legacy_create_triangle(true, draw_size.y);
                self.legacy.as_mut().expect("legacy triangles").parts.push(p);
            }
            // parts.Sort(Comparer<TriangleParticle>.Default): `other.Scale.CompareTo(Scale)`, largest first. (.NET's introsort is an
            // insertion sort below 17 elements, which is stable, as `sort_by` is; ties of larger lists may differ.)
            self.legacy.as_mut().expect("legacy triangles").parts.sort_by(|a, b| b.scale.total_cmp(&a.scale));
        }
    }

    /// lazer: Triangles.Update with `Time.Elapsed` in milliseconds.
    fn legacy_update(&mut self, draw_size: Vec2, elapsed: f64, average_alpha: f32) {
        let (hide, triangle_scale) = {
            let lg = self.legacy.as_ref().expect("legacy triangles");
            (lg.hide_alpha_discrepancies, lg.triangle_scale)
        };
        // MathF.Pow(DrawColourInfo.Colour.AverageColour.Linear.A, 3) (Linear leaves the alpha alone)
        let adjusted_alpha = if hide { average_alpha.powi(3) } else { 1.0f32 };
        let elapsed_seconds = (elapsed as f32) / 1000.0;
        if elapsed_seconds == 0.0 {
            return;
        }
        // Since position is relative, the velocity needs to scale inversely with DrawHeight.
        // Since we will later multiply by the scale of individual triangles we normalize by dividing by triangleScale.
        let moved_distance = -elapsed_seconds * self.velocity * BASE_VELOCITY / (draw_size.y * triangle_scale);
        let mut i = self.legacy.as_ref().expect("legacy triangles").parts.len() as i32 - 1;
        while i >= 0 {
            let mut particle = self.legacy.as_ref().expect("legacy triangles").parts[i as usize];
            // Scale moved distance by the size of the triangle. Smaller triangles should move more slowly.
            let new_y = particle.position.y + 0.5f32.max(particle.scale) * moved_distance;
            let bottom_y = new_y + TRIANGLE_SIZE * particle.scale * EQUILATERAL_TRIANGLE_RATIO / draw_size.y;
            if bottom_y < 0.0 {
                if !self.create_new_triangles {
                    self.legacy.as_mut().expect("legacy triangles").parts.remove(i as usize);
                    i -= 1;
                    continue;
                }
                particle.position = self.legacy_random_position(false, particle.scale, draw_size.y);
            } else {
                particle.position.y = new_y;
            }
            particle.colour.a = adjusted_alpha;
            self.legacy.as_mut().expect("legacy triangles").parts[i as usize] = particle;
            i -= 1;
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

    /// Makes a `Kind::Triangles` node lazer's older `Triangles` (what `TrianglesPiece` derives from) with the properties its
    /// constructor sets: `triangle_scale`, `spawn_ratio`, `hide_alpha_discrepancies`, `clamp_axes`, and `create_new_triangles`
    /// (`CreateNewTriangles`, a virtual property). `rng` is `nextRandom` (`RNG.NextSingle()` or a seeded `NextDouble` as `float`).
    #[allow(clippy::too_many_arguments)]
    pub fn set_triangles_legacy(&mut self, id: NodeId, triangle_scale: f32, spawn_ratio: f32, hide_alpha_discrepancies: bool, clamp_axes: Axes, create_new_triangles: bool, rng: Box<dyn FnMut() -> f32>) {
        let st = self.triangles_mut(id);
        let mut lg = LegacyTriangles::new();
        lg.triangle_scale = triangle_scale;
        lg.hide_alpha_discrepancies = hide_alpha_discrepancies;
        st.legacy = Some(Box::new(lg));
        st.spawn_ratio = spawn_ratio;
        st.clamp_axes = clamp_axes;
        st.create_new_triangles = create_new_triangles;
        st.rng = rng;
    }

    /// lazer: Triangles.Reset(seed) for a legacy node: `seeded` is the new `stableRandom` (`new Random(seed)`'s `NextDouble` as
    /// `float`), `None` for `Reset()`. The draw size is the node's now (`DrawWidth`, `DrawHeight`).
    pub fn triangles_legacy_reset(&mut self, id: NodeId, seeded: Option<Box<dyn FnMut() -> f32>>) {
        let ds = self.draw_size(id);
        let st = self.triangles_mut(id);
        assert!(st.legacy.is_some(), "not a legacy Triangles");
        st.legacy_reset(ds, seeded);
        self.inv_geo(id);
    }

    /// The particles of a legacy node as they are now (what a pooled drawable keeps when it goes back to its pool).
    pub fn triangles_legacy_parts(&self, id: NodeId) -> &[LegacyParticle] {
        let n = self.node(id);
        assert!(n.kind == Kind::Triangles, "not a Triangles");
        match n.triangles.as_ref().and_then(|t| t.legacy.as_ref()) {
            Some(lg) => &lg.parts,
            None => &[],
        }
    }

    /// A legacy node whose `LoadComplete` already ran when it holds `parts` (a drawable out of a pool: loaded at size zero, so its
    /// `Reset()` made no particles, or used before, so it keeps the particles it had). The next `Reset(seed)` sees them.
    pub fn triangles_legacy_load(&mut self, id: NodeId, parts: &[LegacyParticle]) {
        let st = self.triangles_mut(id);
        let lg = st.legacy.as_mut().expect("not a legacy Triangles");
        lg.parts.clear();
        lg.parts.extend_from_slice(parts);
        st.started = true;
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
        if !self.triangles_mut(id).started {
            self.settle_auto_sizes_above(id);
        }
        let ds = self.draw_size(id);
        let st = self.triangles_mut(id);
        if st.legacy.is_some() {
            if !st.started {
                st.started = true;
                // LoadComplete: triangleScale.BindValueChanged(_ => Reset(), true)
                st.legacy_reset(ds, None);
            }
            let hide = st.legacy.as_ref().is_some_and(|l| l.hide_alpha_discrepancies);
            let average_alpha = if hide {
                // lazer: ColourInfo.AverageColour
                let c = self.draw_colour_info(id).colour;
                if c.has_single_colour { c.tl.alpha() } else { (c.tl.alpha() + c.tr.alpha() + c.bl.alpha() + c.br.alpha()) / 4.0 }
            } else {
                1.0
            };
            self.triangles_mut(id).legacy_update(ds, elapsed, average_alpha);
            self.inv_geo(id);
            return;
        }
        if !st.started {
            st.started = true;
            // LoadComplete: spawnRatio.BindValueChanged(_ => Reset(), true)
            st.reset(ds);
        }
        st.update(ds, elapsed);
        self.inv_geo(id);
    }
}

impl Tree {
    /// framework: the `Width` / `Height` / `Size` getters of an `AutoSizeAxes` composite run `updateChildrenSizeDependencies` first, so
    /// `LoadComplete` of a drawable inside one (`TrianglesV2` resets from `DrawSize` there) sees the size the children ask for, not the
    /// zero of a frame that has not run `UpdateAfterChildren` yet. Settles the stale auto sizes on the way up, outermost first, each one
    /// with the stale auto sizes below it, children first.
    // shortcut: only `update_triangles` asks (the framework does it on every size read); upgrade when another drawable reads its size in `LoadComplete`.
    fn settle_auto_sizes_above(&mut self, id: NodeId) {
        let mut chain = Vec::new();
        let mut at = self.nodes[id.0 as usize].parent;
        while let Some(a) = at {
            chain.push(a);
            at = self.nodes[a.0 as usize].parent;
        }
        for &a in chain.iter().rev() {
            if self.nodes[a.0 as usize].auto_size_axes != Axes::NONE && self.nodes[a.0 as usize].autosize_dirty {
                self.settle_auto_sizes_below(a);
            }
        }
    }

    fn settle_auto_sizes_below(&mut self, id: NodeId) {
        let mut i = 0;
        while i < self.nodes[id.0 as usize].alive.len() {
            let c = self.nodes[id.0 as usize].alive[i];
            i += 1;
            let n = &self.nodes[c.0 as usize];
            if n.kind.is_composite() && n.is_present() && n.autosize_dirty {
                self.settle_auto_sizes_below(c);
            }
        }
        self.update_auto_size(id);
        self.nodes[id.0 as usize].autosize_dirty = false;
        self.sync_busy(id);
    }
}

/// lazer: TrianglesV2.TrianglesDrawNode.ApplyState / Draw: the quads of one frame, in draw order.
pub(crate) fn triangle_quads_into(tree: &Tree, id: NodeId, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool, out: &mut Vec<UiQuad>) {
    out.clear();
    let n = tree.node(id);
    let Some(st) = n.triangles.as_deref() else { return };
    if let Some(lg) = st.legacy.as_deref() {
        legacy_quads_into(tree, id, st, lg, di, ci, strict, approx, out);
        return;
    }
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

/// lazer: Triangles.TrianglesDrawNode.ApplyState / Draw: the quads of one frame, in draw order.
#[allow(clippy::too_many_arguments)]
fn legacy_quads_into(tree: &Tree, id: NodeId, st: &TrianglesState, lg: &LegacyTriangles, di: &DrawInfo, ci: &DrawColourInfo, strict: bool, approx: &mut bool, out: &mut Vec<UiQuad>) {
    // fill = 1, TexelSize = 0 (see the comment in `Draw`)
    const FILL: f32 = 1.0;
    let n = tree.node(id);
    let size = tree.draw_size(id);
    let triangle_size = v2(1.0, EQUILATERAL_TRIANGLE_RATIO) * TRIANGLE_SIZE;
    let m = &di.matrix;
    let (blend, approximated) = blend_of(&ci.blending, strict, &n.name);
    *approx |= approximated;
    for p in &lg.parts {
        let relative_size = v2(triangle_size.x * p.scale / size.x, triangle_size.y * p.scale / size.y);
        let top_left = p.position - v2(relative_size.x * 0.5, 0.0);
        let (cl_tl, cl_size) = clamped_quad(st.clamp_axes, top_left, relative_size);
        let quad = Quad::from_rect(RectF::new(cl_tl.x, cl_tl.y, cl_size.x, cl_size.y));
        let draw_quad = Quad {
            tl: m.transform(quad.tl * size),
            tr: m.transform(quad.tr * size),
            bl: m.transform(quad.bl * size),
            br: m.transform(quad.br * size),
        };
        let coords = [(quad.tl.x - top_left.x) / relative_size.x, (quad.tl.y - top_left.y) / relative_size.y, quad.width() / relative_size.x, quad.height() / relative_size.y];
        // ColourInfo colourInfo = DrawColourInfo.Colour; colourInfo.ApplyChild(particle.Colour);
        let mut colour = ci.colour;
        colour.apply_child(ColourInfo::from_color4(p.colour));
        let mut q = UiQuad::new(
            UiTexture::White,
            Corners { tl: [draw_quad.tl.x, draw_quad.tl.y], tr: [draw_quad.tr.x, draw_quad.tr.y], bl: [draw_quad.bl.x, draw_quad.bl.y], br: [draw_quad.br.x, draw_quad.br.y] },
            corners(&colour),
        );
        q.texture_coords = Some(coords);
        q.blend = blend;
        q.triangle = Some([FILL, 0.0]);
        out.push(q);
    }
}
