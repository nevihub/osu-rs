//! lazer's osu!standard playfield with the Argon skin, on `osu-ui`: the layers of `OsuPlayfield`, the hit objects (circle, slider,
//! spinner), follow points, judgements and the cursor, driven by the results of `osu-judge`.
//!
//! lazer: osu.Game.Rulesets.Osu/UI/OsuPlayfield.cs, osu.Game/Rulesets/UI/HitObjectContainer.cs,
//! osu.Game/Rulesets/Objects/Drawables/DrawableHitObject.cs.
//!
//! Time is the gameplay clock's: the caller moves the clock to the time of a pass (`Playfield::frame`), hands over what the judge
//! said at that time, and the playfield applies the results, creates the objects whose lifetime has begun, runs the tree's
//! transforms and the objects' `Update` / `UpdateAfterChildren` work.

pub mod capture;
pub mod cursor;
pub mod dho;
pub mod follow_points;
pub mod judgement;
pub mod nested;
pub mod slider;
pub mod spinner;

use crate::argon::circle::HitResult as CircleResult;
use crate::argon::colour::accent_colour;
use crate::argon::{ArgonSkin, DrawableHitCircle, Stage};
use osu_core::{HitObject, HitObjectKind, NestedKind as CoreNested};
use osu_judge::{HitResult as JResult, Judge, Judgement};
use osu_render::FontStore;
use osu_ui::{ClockId, NodeId, Texture, TextureStore, Tree};
use cursor::Cursor;
use follow_points::FollowPointRenderer;
use judgement::{Judged, Judgements};
use slider::DrawableSlider;
use spinner::DrawableSpinner;
use std::path::Path;

/// The pictures the playfield needs beyond the hit circle's: FontAwesome glyphs (`SpriteIcon`s) and lazer's resource textures.
pub struct PlayfieldAssets {
    /// `FontAwesome.Solid.AngleRight` (the slider ball's icon)
    pub angle_right: Texture,
    /// `FontAwesome.Solid.AngleDoubleRight` (the reverse arrow)
    pub angle_double_right: Texture,
    /// `Gameplay/osu/repeat-edge-piece`
    pub repeat_edge_piece: Texture,
    /// `FontAwesome.Solid.ChevronRight` (the Argon follow point)
    pub chevron_right: Texture,
}

impl PlayfieldAssets {
    /// `framework_fonts`: `reference/upstream/osu-framework/osu.Framework/Resources/Fonts/FontAwesome5` (read only).
    pub fn load(textures: &mut TextureStore, framework_fonts: &Path) -> Result<PlayfieldAssets, String> {
        let bin = std::fs::read(framework_fonts.join("FontAwesome-Solid.fnt")).map_err(|e| format!("FontAwesome-Solid.fnt: {e}"))?;
        let mut pages = Vec::new();
        for p in 0..9 {
            match std::fs::read(framework_fonts.join(format!("FontAwesome-Solid_{p}.png"))) {
                Ok(b) => pages.push(b),
                Err(_) => break,
            }
        }
        let refs: Vec<&[u8]> = pages.iter().map(Vec::as_slice).collect();
        let mut store = FontStore::new(100.0);
        store.add_font("Fonts/FontAwesome5/FontAwesome-Solid", &bin, &refs).map_err(|e| e.to_string())?;
        let mut glyph = |name: &str, ch: char| -> Result<Texture, String> {
            let g = store.get("FontAwesome-Solid", ch).ok_or_else(|| format!("FontAwesome-Solid has no glyph {ch:?}"))?;
            let image = g.texture.ok_or_else(|| format!("glyph {ch:?} has no pixels"))?;
            // the glyph bitmap's size in pixels (`Texture.Width`): the store's scale is 1 / 100
            Ok(Texture::from_image(name, "fonts", image, (g.width * 100.0).round() as u32, (g.height * 100.0).round() as u32, 100.0))
        };
        Ok(PlayfieldAssets {
            angle_right: glyph("FontAwesome-Solid/angle-right", '\u{f105}')?,
            angle_double_right: glyph("FontAwesome-Solid/angle-double-right", '\u{f101}')?,
            chevron_right: glyph("FontAwesome-Solid/chevron-right", osu_ui::icons::fa::CHEVRON_RIGHT)?,
            repeat_edge_piece: textures.get("Gameplay/osu/repeat-edge-piece").ok_or("Gameplay/osu/repeat-edge-piece missing in .assets/lazer")?,
        })
    }
}

enum Slot {
    /// Not created yet (before `StartTime - TimePreempt`).
    Pending,
    Circle(Box<DrawableHitCircle>),
    Slider(Box<DrawableSlider>),
    Spinner(Box<DrawableSpinner>),
    /// Created and gone (its lifetime ended and the tree removed it).
    Dead,
}

/// The playfield: layers, objects and the per-frame work.
pub struct Playfield {
    pub stage: Stage,
    follow_points: FollowPointRenderer,
    skin: ArgonSkin,
    assets: PlayfieldAssets,
    clock: ClockId,
    objects: Vec<HitObject>,
    slots: Vec<Slot>,
    time: f64,
    last_time: f64,
    /// the tracking each slider saw in the pass before (`SliderInputManager` updates after the slider's own `Update`)
    seen_tracking: Vec<bool>,
    /// finished `DrawableSlider`s waiting in the pool (the next slider created reuses one)
    free_sliders: usize,
    /// the number of the current pass, and the pass each object was created in
    pass: u64,
    born: Vec<u64>,
    /// the last pass in which an object was created or removed
    structure_pass: u64,
    /// path rebuilds of sliders that are gone
    dead_rebuilds: u64,
    /// each object's `ProxyDrawable` in the approach circle or spinner layer (lazer: `OsuPlayfield.onDrawableHitObjectLoaded`)
    proxies: Vec<Option<NodeId>>,
    /// the judgements on screen (lazer: `OsuPlayfield.judgementLayer` and `judgementAboveHitObjectLayer`)
    judgements: Judgements,
    /// results raised in this pass whose judgement is added when the pass's hit objects are done (`OsuPlayfield.onNewResult` runs in
    /// their update, after the judgement layer's)
    queued: Vec<Judged>,
    cursor: Cursor,
}

impl Playfield {
    pub fn new(tree: &mut Tree, parent: NodeId, clock: ClockId, objects: &[HitObject], skin: ArgonSkin, assets: PlayfieldAssets) -> Playfield {
        let stage = Stage::new(tree, parent);
        let follow_points = FollowPointRenderer::new(tree, stage.follow_points, objects, assets.chevron_right.clone());
        let slots = objects.iter().map(|_| Slot::Pending).collect();
        // OsuPlayfield: the cursor container is added after the layers (`Playfield.Cursor`), in front of them
        let cursor = Cursor::add(tree, stage.playfield);
        Playfield { stage, follow_points, skin, assets, clock, objects: objects.to_vec(), slots, time: f64::MIN, last_time: f64::MIN, seen_tracking: vec![false; objects.len()], free_sliders: 0, pass: 0, born: vec![u64::MAX; objects.len()], structure_pass: 0, dead_rebuilds: 0, proxies: vec![None; objects.len()], judgements: Judgements::default(), queued: Vec::new(), cursor }
    }

    /// The replay's input of the pass (the cursor's position and keys), at the clock's time: the input phase of the frame.
    pub fn set_input(&mut self, tree: &mut Tree, x: f32, y: f32, left: bool, right: bool) {
        self.cursor.set_input(tree, x, y, left, right);
    }

    pub fn objects(&self) -> &[HitObject] {
        &self.objects
    }

    /// Whether the last pass or the one before created or removed a hit object or changed a slider's tracking. Such a pass builds transforms, and in the pass after it
    /// the `CircularContainer`s get their corner radius and so their first masking record (a `Box`), so both may allocate.
    pub fn structure_changed(&self) -> bool {
        self.structure_pass + 1 >= self.pass
    }

    /// How many times the sliders' body paths were rebuilt so far. A rebuild calls `SliderPath::path_to_progress_into` on a reused buffer
    /// and does not allocate in steady state; the count shows how often it ran.
    pub fn path_rebuilds(&self) -> u64 {
        self.slots.iter().map(|s| if let Slot::Slider(s) = s { s.path_rebuilds() } else { 0 }).sum::<u64>() + self.dead_rebuilds
    }

    pub fn time(&self) -> f64 {
        self.time
    }

    /// Moves the gameplay clock to `time` (ms) and creates the objects whose lifetime has begun
    /// (`HitObjectContainer` adding an entry that became alive).
    pub fn set_clock(&mut self, tree: &mut Tree, time: f64) {
        self.last_time = self.time;
        self.time = time;
        self.pass += 1;
        tree.set_clock_time(self.clock, time);
    }

    pub fn create_due(&mut self, tree: &mut Tree) {
        let time = self.time;
        let container = self.stage.hit_object_container;
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Slot::Pending = slot {
                let o = &self.objects[i];
                if time >= o.start_time - o.time_preempt {
                    // HitObjectContainer.Compare: later hit objects are earlier in the list (drawn behind)
                    let depth = o.start_time as f32;
                    self.born[i] = self.pass;
                    self.structure_pass = self.pass;
                    *slot = match &o.kind {
                        HitObjectKind::Circle => {
                            let c = DrawableHitCircle::add(tree, container, o, &self.skin, depth);
                            // lazer: OsuPlayfield.onDrawableHitObjectLoaded: `approachCircles.Add(hitCircle.ProxiedLayer.CreateProxy())`
                            self.proxies[i] = Some(tree.create_proxy(self.stage.approach_proxies, c.approach_circle));
                            Slot::Circle(Box::new(c))
                        }
                        HitObjectKind::Slider(_) => {
                            // DrawablePool<DrawableSlider>.Get: a finished slider's drawable is reused when there is one
                            let recycled = self.free_sliders > 0;
                            self.free_sliders = self.free_sliders.saturating_sub(1);
                            let s = DrawableSlider::add(tree, container, o, &self.skin, &self.assets, depth, i as u64 + 1, recycled);
                            // the slider head's approach circle (`DrawableSliderHead` is a `DrawableHitCircle`)
                            self.proxies[i] = Some(tree.create_proxy(self.stage.approach_proxies, s.head.approach_circle));
                            Slot::Slider(Box::new(s))
                        }
                        HitObjectKind::Spinner(_) => {
                            let s = DrawableSpinner::add(tree, container, o, &self.skin, depth);
                            // lazer: `spinnerProxies.Add(drawable.CreateProxy())`
                            self.proxies[i] = Some(tree.create_proxy(self.stage.spinner_proxies, s.root));
                            Slot::Spinner(Box::new(s))
                        }
                    };
                }
            }
        }
    }

    /// Applies one judgement the judge raised in the pass at the current time.
    pub fn apply_judgement(&mut self, tree: &mut Tree, j: &Judgement) {
        let o = &self.objects[j.index];
        match j.nested {
            None => {
                let abs = o.end_time + j.time_offset;
                match &mut self.slots[j.index] {
                    Slot::Circle(c) => c.apply_result(tree, circle_result(j.result), abs),
                    Slot::Slider(s) => s.apply_result(tree, j.result, abs),
                    // a spinner's results are applied after the tree's update (`UpdateAfterChildren`): see `begin_frame`
                    Slot::Spinner(_) => panic!("a spinner's judgement goes through begin_frame"),
                    Slot::Dead => {}
                    Slot::Pending => panic!("a judgement for object {} that has no drawable yet", j.index),
                }
            }
            Some(_) => {
                let k = j.nested_index.expect("a nested judgement has its index");
                let HitObjectKind::Slider(sl) = &o.kind else { return };
                let abs = sl.nested[k].start_time + j.time_offset;
                match &mut self.slots[j.index] {
                    Slot::Slider(s) => s.apply_nested_result(tree, k, j.result, abs),
                    Slot::Dead => {}
                    _ => panic!("a nested judgement for object {} without a slider drawable", j.index),
                }
            }
        }
    }

    /// lazer: OsuPlayfield.onNewResult: the judgement of a displayed result.
    fn show_judgement(&mut self, j: &Judgement) {
        let o = &self.objects[j.index];
        // judgementPooler.Get returns null for a result without a pool
        if !judgement::is_pooled(j.result) {
            return;
        }
        let (position, time) = match (&o.kind, j.nested_index) {
            // DrawableSlider.DisplayResult is `ClassicSliderBehaviour`
            (HitObjectKind::Slider(_), None) => return,
            // DrawableSpinnerTick.DisplayResult is false
            (HitObjectKind::Spinner(_), Some(_)) => return,
            (HitObjectKind::Slider(sl), Some(k)) => (sl.nested[k].position + o.stack_offset(), sl.nested[k].start_time + j.time_offset),
            (_, _) => (o.stacked_position(), o.end_time + j.time_offset),
        };
        let accent = accent_colour(&self.skin.combo_colours, o.combo_index, self.skin.combo_colour_normalisation);
        let judged = Judged { result: j.result, time, position, scale: o.scale, accent };
        self.queued.push(judged);
    }

    fn is_slider_head(&self, j: &Judgement) -> bool {
        match (&self.objects[j.index].kind, j.nested_index) {
            (HitObjectKind::Slider(sl), Some(k)) => sl.nested[k].kind == CoreNested::Head,
            _ => false,
        }
    }

    /// Adds the judgements of the results queued in this pass.
    fn flush_judgements(&mut self, tree: &mut Tree) {
        for judged in std::mem::take(&mut self.queued) {
            self.judgements.show(tree, self.stage.judgement_layer, self.stage.judgement_above, self.pass, &judged);
        }
    }

    /// One pass at the clock's time. The caller has called `set_clock`; `judgements` are what `judge.update` raised in this pass.
    /// Runs the part of the frame that is the update thread's: after this, `finish_frame`, then emit.
    pub fn begin_frame(&mut self, tree: &mut Tree, judge: &Judge, judgements: &[Judgement]) {
        let time = self.time;
        let elapsed = if self.last_time == f64::MIN { 0.0 } else { time - self.last_time };
        // lazer: the judgement layer's update, which loads the judgements added in the pass before, comes before the hit objects'
        // A press that hits a circle or a slider head is a result of the input phase, before the frame's update: its judgement is loaded in
        // this very update. Every other result comes from a hit object's `Update`, after the layer's.
        for j in judgements {
            if j.result != JResult::Miss && (matches!(self.objects[j.index].kind, HitObjectKind::Circle) && j.nested.is_none() || self.is_slider_head(j)) {
                self.show_judgement(j);
            }
        }
        self.flush_judgements(tree);
        self.judgements.start_pending(tree);
        self.create_due(tree);
        // lazer: PooledDrawableWithLifetimeContainer.CheckChildrenLife of the `FollowPointRenderer`, at the start of its update
        self.follow_points.update(tree, &self.objects, time);
        // lazer: SliderInputManager.PostProcessHeadJudgement: a head that is hit in the input phase of a pass updates the tracking at
        // once, so the slider's `Update` of this very pass already sees it (a position-driven change only reaches it a pass later).
        for j in judgements {
            let Some(k) = j.nested_index else { continue };
            if let HitObjectKind::Slider(sl) = &self.objects[j.index].kind
                && sl.nested[k].kind == CoreNested::Head
                && j.result != JResult::Miss
                && let Some(t) = judge.slider_tracking(j.index)
            {
                self.seen_tracking[j.index] = t;
            }
        }
        // DrawableSlider.Update: `Tracking.Value = SliderInputManager.Tracking` (what the manager held after the previous frame)
        for (i, slot) in self.slots.iter_mut().enumerate() {
            if let Slot::Slider(s) = slot {
                let tracking = self.seen_tracking[i];
                if s.set_tracking(tree, tracking, time) {
                    self.structure_pass = self.pass;
                }
            }
        }
        for j in judgements {
            // lazer: DrawableSpinner results come from `CheckForResult` in `UpdateAfterChildren`, after the tree's update
            if matches!(self.slots[j.index], Slot::Spinner(_)) {
                continue;
            }
            self.apply_judgement(tree, j);
            let input_phase = j.result != JResult::Miss && (matches!(self.objects[j.index].kind, HitObjectKind::Circle) && j.nested.is_none() || self.is_slider_head(j));
            if !input_phase {
                self.show_judgement(j);
            }
        }
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match slot {
                Slot::Slider(s) => s.load_complete_nested(tree),
                Slot::Spinner(s) => {
                    if let Some(view) = judge.spinner_view(i) {
                        s.update(tree, time, elapsed, &view);
                    }
                }
                _ => {}
            }
        }
        tree.update();
        self.judgements.prune(tree);
        self.flush_judgements(tree);
        for (i, slot) in self.slots.iter_mut().enumerate() {
            match slot {
                Slot::Circle(c) => {
                    if tree.node(c.root).type_name != Some("DrawableHitCircle") {
                        if let Some(p) = self.proxies[i].take() {
                            tree.remove(p);
                        }
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        continue;
                    }
                    c.update_flash(tree);
                }
                Slot::Slider(s) => {
                    if tree.node(s.root).type_name != Some("DrawableSlider") {
                        if let Some(p) = self.proxies[i].take() {
                            tree.remove(p);
                        }
                        self.dead_rebuilds += s.path_rebuilds();
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        self.free_sliders += 1;
                        continue;
                    }
                    s.update_after_children(tree, time, elapsed);
                }
                Slot::Spinner(s) => {
                    if tree.node(s.root).type_name != Some("DrawableSpinner") {
                        if let Some(p) = self.proxies[i].take() {
                            tree.remove(p);
                        }
                        *slot = Slot::Dead;
                        self.structure_pass = self.pass;
                        continue;
                    }
                    if let Some(view) = judge.spinner_view(i) {
                        s.update_after_children(tree, i, time, &view, judgements);
                    }
                }
                _ => {}
            }
            let _ = i;
        }
        // lazer: a spinner's results come from `CheckForResult` in `UpdateAfterChildren`, after the tree's update
        for j in judgements {
            if self.objects[j.index].is_spinner() {
                self.show_judgement(j);
            }
        }
        self.flush_judgements(tree);
        for (i, tracking) in self.seen_tracking.iter_mut().enumerate() {
            if let Some(t) = judge.slider_tracking(i) {
                *tracking = t;
            }
        }
    }

    /// The draw thread's part: every `CircularContainer` takes its corner radius from its size, then `Tree::refresh`.
    pub fn finish_frame(&mut self, tree: &mut Tree) {
        for (i, slot) in self.slots.iter_mut().enumerate() {
            // PROVEN (oracle repeat_sliders.osu at 408.1 ms: the slider created in the pass at 407.0 has radius 0 on its ArgonSliderBall
            // although its alpha is already 1): an object added in this pass is not visited by the draw tree generation of this pass.
            if self.born[i] == self.pass {
                continue;
            }
            match slot {
                Slot::Circle(c) => c.update_circulars(tree),
                Slot::Slider(s) => s.update_circulars(tree),
                Slot::Spinner(s) => s.update_circulars(tree),
                _ => {}
            }
        }
        // SpriteText.Size computes the characters when it is read (the draw and anything that reads a size afterwards): a text that changed in
        // `UpdateAfterChildren` is laid out here
        self.judgements.update_circulars(tree, self.pass);
        self.cursor.update_circulars(tree);
        tree.flush_text();
        tree.refresh();
    }
}

fn circle_result(r: JResult) -> CircleResult {
    match r {
        JResult::Great => CircleResult::Great,
        JResult::Ok => CircleResult::Ok,
        JResult::Meh => CircleResult::Meh,
        JResult::Miss => CircleResult::Miss,
        other => panic!("a hit circle with the result {}", other.name()),
    }
}

#[allow(dead_code)]
fn _kinds(_: CoreNested) {}
