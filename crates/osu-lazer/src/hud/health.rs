//! `ArgonHealthDisplay` and its base `HealthDisplay`: the initial fill, the damped bar values, the miss display.
//!
//! lazer: osu.Game/Screens/Play/HUD/HealthDisplay.cs, osu.Game/Screens/Play/HUD/ArgonHealthDisplay.cs,
//! osu.Game/Screens/Play/HUD/ArgonHealthDisplayParts/{ArgonHealthDisplayBar, ArgonHealthDisplayBackground}.cs
//!
//! The bars are drawables with their own shaders (`ArgonBarPath`); here they are Box nodes with the bar's tree properties
//! (size, blending, colour, alpha) and the values a renderer needs in [`HealthBar`].

use super::feed::*;
use super::util::*;
use osu_judge::HitResult;
use osu_render::UiShader;
use osu_ui::*;

pub const MAIN_PATH_RADIUS: f32 = 10.0;
const PADDING: f32 = MAIN_PATH_RADIUS * 2.0;
const GLOW_PATH_RADIUS: f32 = 40.0;
const MAIN_PATH_GLOW_PORTION: f32 = 0.6;

fn main_bar_colour() -> Color4 {
    Color4::WHITE
}

fn main_bar_glow_colour() -> Color4 {
    with_alpha(hex("7ED7FD"), 0.5)
}

/// `ArgonHealthDisplayBar`: what its draw node reads.
pub struct HealthBar {
    pub node: NodeId,
    /// `ProgressRange`
    pub progress_range: (f32, f32),
    pub path_radius: f32,
    pub glow_portion: f32,
    pub bar_colour: ColourAnim,
    pub glow_colour: ColourAnim,
}

pub struct HealthDisplay {
    pub root: NodeId,
    pub content: NodeId,
    pub background: NodeId,
    pub glow_bar: HealthBar,
    pub main_bar: HealthBar,
    /// `BarHeight`
    pub bar_height: f32,
    content_width: f32,
    // HealthDisplay
    loaded: bool,
    last_time: f64,
    pub current: f64,
    last_value: f64,
    initial_health: f64,
    /// The repeating `initialIncrease` task's next execution time.
    initial_next: Option<f64>,
    current_tween: ScalarTween,
    /// `Scheduler.AddOnce(Flash)` from an initial-animation step: runs on the next frame's scheduler pass.
    flash_queued: bool,
    /// A hit judgement this frame asked for `Flash` (run this frame).
    flash_judgement: bool,
    // ArgonHealthDisplay
    health_bar_value: f64,
    glow_bar_value: f64,
    health_tween: ScalarTween,
    glow_tween: ScalarTween,
    pending_miss: bool,
    /// `resetMissBarDelegate`'s execution time (`displayingMiss`).
    miss_reset_at: Option<f64>,
    /// The draw sizes `set_shaders` read (background, glow bar, main bar) and the `Tree::size_epoch` they were read at.
    shader_sizes: std::cell::Cell<Option<(u64, [Vec2; 3])>>,
}

impl HealthDisplay {
    /// `new ArgonHealthDisplay()` (with `load`): the children, before the skin's layout.
    pub fn add(tree: &mut Tree, parent: NodeId) -> HealthDisplay {
        let root = composite(tree, parent, "ArgonHealthDisplay");
        // `Width = 0.98f` is replaced by the skin (`UseRelativeSize = false`, `Width = 300`); the layout sets both.
        tree.set_auto_size_axes(root, Axes::Y);
        let content = composite(tree, root, "Container");
        let background = tree.add(content, Kind::Box);
        tree.set_type_name(background, "ArgonHealthDisplayBackground");
        fill_parent(tree, background);

        let glow_holder = composite(tree, content, "Container");
        fill_parent(tree, glow_holder);
        let glow = tree.add(glow_holder, Kind::Box);
        tree.set_type_name(glow, "ArgonHealthDisplayBar");
        fill_parent(tree, glow);
        // the child is built (relative) before the container's initializer sets the padding
        tree.set_padding(glow_holder, MarginPadding::all(MAIN_PATH_RADIUS - GLOW_PATH_RADIUS));
        tree.set_blending(glow, BlendingParameters::ADDITIVE);
        tree.set_colour(glow, ColourInfo::gradient_horizontal(SrgbColour(with_alpha(Color4::WHITE, 0.8)), SrgbColour(Color4::WHITE)));
        let main = tree.add(content, Kind::Box);
        tree.set_type_name(main, "ArgonHealthDisplayBar");
        fill_parent(tree, main);
        tree.set_blending(main, BlendingParameters::ADDITIVE);

        let glow_bar = HealthBar {
            node: glow,
            progress_range: (0.0, 1.0),
            path_radius: GLOW_PATH_RADIUS,
            glow_portion: (GLOW_PATH_RADIUS - MAIN_PATH_RADIUS * (1.0 - MAIN_PATH_GLOW_PORTION)) / GLOW_PATH_RADIUS,
            bar_colour: ColourAnim::new(Color4::WHITE),
            glow_colour: ColourAnim::new(main_bar_glow_colour()),
        };
        let main_bar = HealthBar {
            node: main,
            progress_range: (0.0, 1.0),
            path_radius: MAIN_PATH_RADIUS,
            glow_portion: MAIN_PATH_GLOW_PORTION,
            bar_colour: ColourAnim::new(main_bar_colour()),
            glow_colour: ColourAnim::new(main_bar_glow_colour()),
        };
        HealthDisplay {
            root,
            content,
            background,
            glow_bar,
            main_bar,
            bar_height: 20.0,
            content_width: f32::NAN,
            loaded: false,
            last_time: 0.0,
            current: 0.0,
            last_value: 0.0,
            initial_health: 0.0,
            initial_next: None,
            current_tween: ScalarTween::default(),
            flash_queued: false,
            flash_judgement: false,
            health_bar_value: 0.0,
            glow_bar_value: 0.0,
            health_tween: ScalarTween::default(),
            glow_tween: ScalarTween::default(),
            pending_miss: false,
            miss_reset_at: None,
            shader_sizes: std::cell::Cell::new(None),
        }
    }

    /// The uniform blocks of the three shader nodes, as `ArgonHealthDisplayBar.ArgonBarPathDrawNode.ApplyState` and
    /// `ArgonHealthDisplayBackground`'s read them. Call after `Tree::update`, before the emit walk.
    pub fn set_shaders(&self, tree: &Tree, shaders: &mut QuadShaders) {
        // the draw sizes are read again only after something that can change one has changed
        let epoch = tree.size_epoch();
        let sizes = match self.shader_sizes.get() {
            Some((e, sizes)) if e == epoch => sizes,
            _ => {
                let sizes = [tree.draw_size(self.background), tree.draw_size(self.glow_bar.node), tree.draw_size(self.main_bar.node)];
                self.shader_sizes.set(Some((epoch, sizes)));
                sizes
            }
        };
        let size = sizes[0];
        shaders.set(self.background, Some(UiShader::ArgonBarBackground { size: [size.x, size.y] }));
        for (bar, size) in [(&self.glow_bar, sizes[1]), (&self.main_bar, sizes[2])] {
            // lazer: ArgonHealthDisplayBar.ApplyState `progressRange = (Min(X, Y), Y)`
            let (x, y) = bar.progress_range;
            shaders.set(
                bar.node,
                Some(UiShader::ArgonBar {
                    size: [size.x, size.y],
                    progress_range: [x.min(y), y],
                    path_radius: bar.path_radius,
                    glow_portion: bar.glow_portion,
                    bar_colour: bar.bar_colour.value.to_array(),
                    glow_colour: bar.glow_colour.value.to_array(),
                }),
            );
        }
    }

    /// The skin's `health.UseRelativeSize.Value = false; health.Width = 300; health.BarHeight.Value = 30` and the position.
    pub fn apply_layout(&mut self, tree: &mut Tree, width: f32, bar_height: f32, position: Vec2) {
        let r = self.root;
        tree.set_anchor(r, Anchor::TOP_LEFT);
        tree.set_origin(r, Anchor::TOP_LEFT);
        tree.set_relative_size_axes(r, Axes::NONE);
        tree.set_width(r, width);
        self.bar_height = bar_height;
        tree.set_position(r, position);
        self.update_content_size(tree, width);
    }

    fn displaying_miss(&self) -> bool {
        self.miss_reset_at.is_some()
    }

    // lazer: ArgonHealthDisplay.updateContentSize
    fn update_content_size(&mut self, tree: &mut Tree, draw_width: f32) {
        self.content_width = draw_width;
        tree.set_size(self.content, v2(draw_width, self.bar_height + PADDING));
        self.update_path_progress();
    }

    // lazer: ArgonHealthDisplay.updatePathProgress
    fn update_path_progress(&mut self) {
        self.main_bar.progress_range = (0.0, self.health_bar_value as f32);
        self.glow_bar.progress_range = (self.health_bar_value as f32, self.glow_bar_value.max(self.health_bar_value) as f32);
    }

    /// `HealthDisplay.Update` and `ArgonHealthDisplay.Update`, with the scheduler and transforms that run before them.
    pub fn update(&mut self, tree: &mut Tree, frame: &HudFrame) {
        let now = frame.time;
        let health = frame.state.health;
        if !self.loaded {
            // HealthDisplay.LoadComplete
            self.loaded = true;
            self.last_time = now;
            self.initial_health = health;
            // startInitialAnimation: `Current.Value >= health.Value` is false for a play that starts below full health
            if self.current < health {
                self.initial_next = Some(now + INCREASE_DELAY);
            } else {
                self.current = health;
            }
        }
        let elapsed = now - self.last_time;
        self.last_time = now;

        // UpdateSubTree: `UpdateTransforms()` first, then the scheduler, then `Update()`
        if let Some(v) = self.current_tween.value(now) {
            self.current = v;
        }
        if let Some(v) = self.health_tween.value(now) {
            self.health_bar_value = v;
        }
        if let Some(v) = self.glow_tween.value(now) {
            self.glow_bar_value = v;
        }
        for c in [&mut self.main_bar.bar_colour, &mut self.main_bar.glow_colour, &mut self.glow_bar.bar_colour, &mut self.glow_bar.glow_colour] {
            c.update(now);
        }

        // The initial step's `Scheduler.AddOnce(Flash)` from the previous frame runs in this frame's scheduler pass
        // (framework: an `AddOnce` queued while `Scheduler.Update` is running executes on the next one); a judgement's
        // `AddOnce(Flash)` queues before this pass and runs this frame
        let flash_now = std::mem::take(&mut self.flash_queued);

        // HealthDisplay.onNewJudgement and ArgonHealthDisplay.onNewJudgement
        for j in frame.judgements {
            if j.result.is_hit() && j.result != HitResult::IgnoreHit {
                self.flash_judgement = true;
            }
            self.pending_miss |= !j.result.is_hit() && j.health_change < 0.0;
        }

        // the scheduler
        if let Some(t) = self.initial_next
            && t <= now
        {
            let mut next = t + INCREASE_DELAY;
            if next < now {
                next = now + INCREASE_DELAY;
            }
            self.initial_next = Some(next);
            // lazer: HealthDisplay.startInitialAnimation
            let new_value = (self.current + 0.05f32 as f64).min(health);
            self.current_tween.start_deferred(now, self.current, new_value, INCREASE_DELAY, Easing::None);
            self.flash_queued = true;
            if new_value >= health {
                self.finish_initial_animation(now, health);
            }
        }
        if let Some(t) = self.miss_reset_at
            && t <= now
        {
            self.glow_tween.start(now, self.glow_bar_value, self.current, 300.0, Easing::OutQuint);
            self.finish_miss_display(now);
        }
        if flash_now || self.flash_judgement {
            self.flash_judgement = false;
            self.flash(now);
        }

        // HealthDisplay.Update
        if self.initial_next.is_none() || health != self.initial_health {
            self.current = health;
            if self.initial_next.is_some() {
                self.finish_initial_animation(now, self.current);
            }
        }
        if (self.last_value - self.current).abs() > 0.001 {
            let increase = self.current > self.last_value;
            self.health_changed(now, increase);
            self.last_value = self.current;
        }

        // ArgonHealthDisplay.Update
        self.health_bar_value = damp_continuously(self.health_bar_value, self.current, 50.0, elapsed);
        if !self.displaying_miss() {
            self.glow_bar_value = damp_continuously(self.glow_bar_value, self.current, 50.0, elapsed);
        }
        let main_alpha = damp_continuously(tree.node(self.main_bar.node).alpha as f64, if self.current > 0.0 { 1.0 } else { 0.0 }, 40.0, elapsed) as f32;
        tree.set_alpha(self.main_bar.node, main_alpha);
        let glow_alpha = damp_continuously(tree.node(self.glow_bar.node).alpha as f64, if self.glow_bar_value > 0.0 { 1.0 } else { 0.0 }, 40.0, elapsed) as f32;
        tree.set_alpha(self.glow_bar.node, glow_alpha);
        self.update_path_progress();
    }

    /// After the layout: `drawSizeLayout` invalid -> `updateContentSize`. Returns whether width changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let w = tree.draw_size(self.root).x;
        if w != self.content_width {
            self.update_content_size(tree, w);
            return true;
        }
        false
    }

    // lazer: ArgonHealthDisplay.HealthChanged
    fn health_changed(&mut self, now: f64, _increase: bool) {
        if self.current >= self.glow_bar_value {
            self.finish_miss_display(now);
        }
        if self.pending_miss {
            self.trigger_miss_display(now);
            self.pending_miss = false;
        }
    }

    // lazer: HealthDisplay.FinishInitialAnimation + ArgonHealthDisplay.FinishInitialAnimation
    fn finish_initial_animation(&mut self, now: f64, value: f64) {
        if self.initial_next.is_none() {
            return;
        }
        self.initial_next = None;
        self.health_tween.start(now, self.health_bar_value, value, 500.0, Easing::OutQuint);
        self.glow_tween.start(now, self.glow_bar_value, value, 250.0, Easing::OutQuint);
        // FinishTransforms(Current.Value): the running `Current` transform plays out fully
        if let Some(v) = self.current_tween.finish() {
            self.current = v;
        }
    }

    // lazer: ArgonHealthDisplay.Flash
    fn flash(&mut self, now: f64) {
        if !self.displaying_miss() {
            self.glow_bar.glow_colour.set(now, Color4::WHITE, 30.0, Easing::OutQuint);
            self.glow_bar.glow_colour.then(main_bar_glow_colour(), 300.0, Easing::OutQuint);
        }
    }

    // lazer: ArgonHealthDisplay.triggerMissDisplay
    fn trigger_miss_display(&mut self, now: f64) {
        self.miss_reset_at = Some(now + 500.0);
        self.glow_bar.bar_colour.set(now, rgba(255, 147, 147, 255), 100.0, Easing::OutQuint);
        self.glow_bar.bar_colour.then(rgba(255, 93, 93, 255), 800.0, Easing::OutQuint);
        // both `TransformTo(GlowColour, ...)` calls start now; the second replaces the first
        self.glow_bar.glow_colour.set(now, rgba(253, 0, 0, 255), 800.0, Easing::OutQuint);
    }

    // lazer: ArgonHealthDisplay.finishMissDisplay
    fn finish_miss_display(&mut self, now: f64) {
        if !self.displaying_miss() {
            return;
        }
        if self.current > 0.0 {
            self.glow_bar.bar_colour.set(now, main_bar_colour(), 300.0, Easing::In);
            self.glow_bar.glow_colour.set(now, main_bar_glow_colour(), 300.0, Easing::In);
        }
        self.miss_reset_at = None;
    }
}

/// lazer: HealthDisplay.startInitialAnimation `increase_delay`
const INCREASE_DELAY: f64 = 150.0;
