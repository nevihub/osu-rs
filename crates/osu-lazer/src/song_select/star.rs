//! `StarRatingDisplay` (the coloured star pill with the rating) and `StarCounter` / `DefaultStar` (the row of ten stars).
//!
//! lazer: osu.Game/Beatmaps/Drawables/StarRatingDisplay.cs StarRatingDisplay
//! lazer: osu.Game/Graphics/UserInterface/StarCounter.cs StarCounter, StarCounter.DefaultStar

use super::theme::{for_star_difficulty, for_star_difficulty_text};
use super::ui::*;
use osu_ui::*;

/// lazer: StarRatingDisplaySize
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum StarRatingDisplaySize {
    Small,
    Range,
    Regular,
}

/// A bindable double changed over time (`TransformBindableTo`): `Interpolation.ValueAt(double)` with an easing.
#[derive(Clone, Copy, Debug)]
struct Tween {
    start: f64,
    duration: f64,
    from: f64,
    to: f64,
    easing: Easing,
}

impl Tween {
    fn value_at(&self, time: f64) -> f64 {
        if time >= self.start + self.duration {
            return self.to;
        }
        let current = time - self.start;
        if self.from == self.to || current <= 0.0 {
            return self.from;
        }
        let t = self.easing.apply(current / self.duration);
        self.from + t * (self.to - self.from)
    }

    fn done(&self, time: f64) -> bool {
        time >= self.start + self.duration
    }
}

/// `new StarRatingDisplay(default, size, animated)`
pub struct StarRatingDisplay {
    pub root: NodeId,
    background: NodeId,
    star_icon: NodeId,
    stars_text: NodeId,
    animated: bool,
    current: f64,
    displayed: f64,
    shown_once: bool,
    tween: Option<Tween>,
    background_colour: Color4,
    text_colour: Color4,
}

impl StarRatingDisplay {
    pub fn new(tree: &mut Tree, parent: NodeId, glyphs: &Glyphs, circulars: &Circulars, size: StarRatingDisplaySize, animated: bool) -> StarRatingDisplay {
        let root = named(tree, parent, "StarRatingDisplay");
        StarRatingDisplay::init(tree, root, glyphs, circulars, size, animated)
    }

    /// `new StarRatingDisplay(...)` on a node that already exists (a grid cell's content, say).
    pub fn init(tree: &mut Tree, root: NodeId, glyphs: &Glyphs, circulars: &Circulars, size: StarRatingDisplaySize, animated: bool) -> StarRatingDisplay {
        let margin = match size {
            StarRatingDisplaySize::Small => MarginPadding { left: 7.0, right: 7.0, top: 0.0, bottom: 0.0 },
            StarRatingDisplaySize::Range => MarginPadding { left: 8.0, right: 8.0, top: 0.0, bottom: 0.0 },
            StarRatingDisplaySize::Regular => MarginPadding { left: 8.0, right: 8.0, top: 2.0, bottom: 2.0 },
        };
        tree.set_type_name(root, "StarRatingDisplay");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let circular = named(tree, root, "CircularContainer");
        tree.set_masking(circular, true);
        tree.set_auto_size_axes(circular, Axes::BOTH);
        circulars.add(circular);
        let background = fill_box(tree, circular);

        let grid = tree.add(circular, Kind::Grid);
        tree.set_anchor(grid, Anchor::CENTRE);
        tree.set_origin(grid, Anchor::CENTRE);
        tree.set_auto_size_axes(grid, Axes::BOTH);
        tree.set_margin(grid, margin);
        tree.set_grid_dimensions(
            grid,
            &[Dimension::new(GridSizeMode::AutoSize, 0.0, 0.0, f32::MAX)],
            &[Dimension::new(GridSizeMode::AutoSize, 0.0, 0.0, f32::MAX), Dimension::new(GridSizeMode::Absolute, 3.0, 0.0, f32::MAX), Dimension::new(GridSizeMode::AutoSize, 0.0, 25.0, f32::MAX)],
        );
        let star_icon = tree.add_grid_cell(grid, 0, 0, Kind::Sprite);
        osu_ui::icons::init_sprite_icon(tree, star_icon, glyphs.star.clone());
        tree.set_anchor(star_icon, Anchor::CENTRE);
        tree.set_origin(star_icon, Anchor::CENTRE);
        tree.set_size(star_icon, v2(8.0, 8.0));
        let empty = tree.add_grid_cell(grid, 0, 1, Kind::Container);
        tree.set_type_name(empty, "EmptyDrawable");
        let stars_text = tree.add_grid_cell(grid, 0, 2, Kind::Text);
        crate::text::init_osu_sprite_text(tree, stars_text);
        tree.set_anchor(stars_text, Anchor::CENTRE);
        tree.set_origin(stars_text, Anchor::CENTRE);
        tree.set_margin(stars_text, MarginPadding { left: 0.0, right: 0.0, top: 0.0, bottom: 1.5 });
        tree.set_spacing(stars_text, v2(-1.4, -1.4));
        tree.set_font(stars_text, OsuFont::get_font(Typeface::Torus, 14.4, FontWeight::Bold, false, true));
        tree.set_shadow(stars_text, false);
        let mut s = StarRatingDisplay {
            root,
            background,
            star_icon,
            stars_text,
            animated,
            current: 0.0,
            displayed: f64::NAN,
            shown_once: false,
            tween: None,
            background_colour: Color4::WHITE,
            text_colour: Color4::WHITE,
        };
        // LoadComplete: `displayedStars.Value = Current.Value.Stars` (the value changed callback runs once, `true`)
        s.set_displayed(tree, 0.0);
        s
    }

    /// `Current.Value.Stars`
    pub fn current(&self) -> f64 {
        self.current
    }

    /// `Current.Value = new StarDifficulty(stars, ...)`; animated displays move there over `min(1000, 100 + 80 * |delta|)` ms (OutQuint).
    pub fn set_current(&mut self, tree: &mut Tree, stars: f64, now: f64) {
        let old = self.current;
        self.current = stars;
        if self.animated {
            let from = self.displayed;
            self.tween = Some(Tween { start: now, duration: 1000.0f64.min(100.0 + 80.0 * (stars - old).abs()), from, to: stars, easing: Easing::OutQuint });
        } else {
            self.tween = None;
            self.set_displayed(tree, stars);
        }
    }

    /// Advances the displayed value (the transform on the bindable).
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        if let Some(t) = self.tween {
            let v = t.value_at(now);
            if t.done(now) {
                self.tween = None;
            }
            if v != self.displayed {
                self.set_displayed(tree, v);
            }
        }
    }

    fn set_displayed(&mut self, tree: &mut Tree, stars: f64) {
        self.displayed = stars;
        self.shown_once = true;
        // starsText.Text = s.NewValue < 0 ? "-" : s.NewValue.FormatStarRating();
        if stars < 0.0 {
            tree.set_text(self.stars_text, "-");
        } else {
            tree.set_text_fmt(self.stars_text, format_args!("{:.2}", floor_to_decimal_digits(stars, 2)));
        }
        self.background_colour = for_star_difficulty(stars);
        self.text_colour = for_star_difficulty_text(stars);
        tree.set_colour(self.background, ColourInfo::from_color4(self.background_colour));
        tree.set_colour(self.star_icon, ColourInfo::from_color4(self.text_colour));
        tree.set_colour(self.stars_text, ColourInfo::from_color4(self.text_colour));
    }

    /// `DisplayedDifficultyColour`
    pub fn displayed_difficulty_colour(&self) -> Color4 {
        self.background_colour
    }

    /// `DisplayedDifficultyTextColour`
    pub fn displayed_difficulty_text_colour(&self) -> Color4 {
        self.text_colour
    }

    pub fn displayed_stars(&self) -> f64 {
        self.displayed
    }
}

/// lazer: FormatUtils.FloorToDecimalDigits (`FormatStarRating`: a 6.9999 never shows as 7.00)
fn floor_to_decimal_digits(value: f64, digits: i32) -> f64 {
    let base10 = 10f64.powi(digits);
    (value * base10).floor() / base10
}

const STAR_SIZE: f32 = 20.0;
const MIN_STAR_SCALE: f32 = 0.4;

/// `new StarCounter()` (ten `DefaultStar`s).
pub struct StarCounter {
    pub root: NodeId,
    flow: NodeId,
    stars: Vec<(NodeId, NodeId)>,
    current: f32,
}

impl StarCounter {
    pub const STAR_COUNT: usize = 10;

    pub fn new(tree: &mut Tree, parent: NodeId, glyphs: &Glyphs) -> StarCounter {
        let root = named(tree, parent, "StarCounter");
        tree.set_auto_size_axes(root, Axes::BOTH);
        let flow = tree.add(root, Kind::FillFlow);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_spacing(flow, v2(4.0, 4.0));
        let mut stars = Vec::new();
        for _ in 0..Self::STAR_COUNT {
            // DefaultStar: Size = 20, InternalChild = Icon (SpriteIcon, size 20, centred)
            let star = named(tree, flow, "DefaultStar");
            tree.set_size(star, v2(STAR_SIZE, STAR_SIZE));
            let icon = sprite_icon(tree, star, glyphs.star.clone(), STAR_SIZE);
            tree.set_anchor(icon, Anchor::CENTRE);
            tree.set_origin(icon, Anchor::CENTRE);
            stars.push((star, icon));
        }
        let mut c = StarCounter { root, flow, stars, current: 0.0 };
        // LoadComplete: `ReplayAnimation()` from zero
        c.replay_animation(tree);
        c
    }

    pub fn flow(&self) -> NodeId {
        self.flow
    }

    /// `Current = value`
    pub fn set_current(&mut self, tree: &mut Tree, value: f32) {
        if self.current == value {
            return;
        }
        self.animate(tree, value);
        self.current = value;
    }

    fn replay_animation(&mut self, tree: &mut Tree) {
        let t = self.current;
        // ResetCount: current = 0; StopAnimation
        self.current = 0.0;
        self.stop_animation(tree);
        self.set_current(tree, t);
    }

    fn stop_animation(&mut self, tree: &mut Tree) {
        self.animate(tree, self.current);
        for &(star, icon) in &self.stars {
            tree.finish_transforms(star, None);
            tree.finish_transforms(icon, None);
        }
    }

    fn star_scale(i: usize, value: f32) -> f32 {
        // i + 1 <= value ? 1.0f : Interpolation.ValueAt(value, 0, 1.0f, i, i + 1)
        if (i + 1) as f32 <= value {
            1.0
        } else {
            let (v, a, b) = (value as f64, i as f64, (i + 1) as f64);
            // Interpolation.ValueAt(double time, float val1, float val2, double start, double end): val1 + t * (val2 - val1), t = (time - start) / (end - start)
            let t = (v - a) / (b - a);
            (0.0f64 + t * (1.0 - 0.0)) as f32
        }
    }

    fn animate(&mut self, tree: &mut Tree, new_value: f32) {
        let count = self.stars.len();
        for i in 0..count {
            let (star, icon) = self.stars[i];
            // star.ClearTransforms(true)
            tree.clear_transforms(star, None);
            tree.clear_transforms(icon, None);
            let delay_n = if self.current <= new_value { i as f32 - self.current } else { self.current.min(count as f32) - 1.0 - i as f32 };
            let delay = (delay_n.max(0.0) as f64) * 80.0;
            // using (star.BeginDelayedSequence(delay)) star.DisplayAt(...)
            tree.begin_delayed_sequence(star, delay, true);
            // DefaultStar.DisplayAt
            let scale = Self::star_scale(i, new_value).clamp(0.0, 1.0);
            let scale = (MIN_STAR_SCALE as f64 + (1.0 - MIN_STAR_SCALE as f64) * scale as f64) as f32;
            tree.apply_op(star, Op::FadeTo { alpha: scale, duration: 100.0, easing: Easing::None });
            tree.apply_op(icon, Op::ScaleTo { scale: v2(scale, scale), duration: 1000.0, easing: Easing::OutElasticHalf });
            tree.end_delayed_sequence(star, delay, true);
        }
    }
}
