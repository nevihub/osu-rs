//! `SkipOverlay` (the "skip intro" button and its remaining-time bar).
//!
//! lazer: osu.Game/Screens/Play/SkipOverlay.cs SkipOverlay, SkipOverlay.FadeContainer, SkipOverlay.ButtonContainer, SkipOverlay.Button,
//! osu.Game/Screens/Ranking/AspectContainer.cs, osu.Game/Screens/Play/Player.cs (`CreateSkipOverlay(DrawableRuleset.GameplayStartTime)`)
//!
//! Shortcuts: no pointer or key input reaches the HUD yet (hover, click, the `SkipCutscene` key, `SkipWhenReady`, the hover and press
//! animations of the button and the hover-keeps-visible rule of `FadeContainer` are not modelled; `HoverClickSounds` is a node without a
//! handler), the chevron glyphs are not drawn (`SpriteIcon`), and the outro overlay (`GameplayState.Storyboard.LatestEventTime` is
//! absent offline, so it expires at once) is not built. Upgrade with input.

use super::util::*;
use osu_ui::*;

/// `MasterGameplayClockContainer.MINIMUM_SKIP_TIME`
const MINIMUM_SKIP_TIME: f64 = 1000.0;
const FADE_TIME: f64 = 300.0;

pub struct SkipOverlay {
    pub root: NodeId,
    button_container: NodeId,
    fading_content: NodeId,
    remaining_time_box: NodeId,
    aspect: NodeId,
    start_time: f64,
    display_time: f64,
    next_hide_time: Option<f64>,
    in_skip_period: Option<bool>,
}

fn colour_normal() -> Color4 {
    // OsuColour.Orange3
    hex("cca633")
}

/// `Color4Extensions.Lighten`: `Multiply(colour, 1 + amount)`, clamped.
fn lighten(c: Color4, amount: f32) -> Color4 {
    let f = 1.0 + amount;
    Color4::new((c.r * f).clamp(0.0, 1.0), (c.g * f).clamp(0.0, 1.0), (c.b * f).clamp(0.0, 1.0), c.a)
}

impl SkipOverlay {
    /// `CreateSkipOverlay(startTime)` loaded at the clock time `display_time` (`SkipOverlay.LoadComplete`), in `parent`. `None` when there is
    /// no empty time to skip (the overlay expires).
    pub fn add(tree: &mut Tree, parent: NodeId, start_time: f64, display_time: f64, clock: ClockId, circulars: &mut Vec<NodeId>) -> Option<SkipOverlay> {
        // skip is not required if there is no extra "empty" time to skip.
        if start_time - MINIMUM_SKIP_TIME <= display_time {
            return None;
        }
        let root = composite(tree, parent, "SkipOverlay");
        tree.set_clock(root, Some(clock));
        let button_container = composite(tree, root, "ButtonContainer");
        let fading_content = composite(tree, button_container, "FadeContainer");

        // button = CreateButton(inSkipPeriod): the `Button` (an OsuClickableContainer: HoverClickSounds and `content`)
        let button = composite(tree, fading_content, "Button");
        let sounds = composite(tree, button, "HoverClickSounds");
        fill_parent(tree, sounds);
        let content = composite(tree, button, "Container");
        let background = box_node(tree, content);
        fill_parent(tree, background);
        tree.set_colour(background, col(Color4::BLACK));
        tree.set_alpha(background, 0.2);
        let aspect = composite(tree, content, "AspectContainer");
        let normal = colour_normal();
        let boxed = box_node(tree, aspect);
        fill_parent(tree, boxed);
        tree.set_colour(boxed, col(normal));
        let triangles = tree.add(aspect, Kind::Triangles);
        fill_parent(tree, triangles);
        tree.set_triangles_rng(triangles, Box::new(crate::rng::next_single));
        tree.set_colour(triangles, ColourInfo::gradient_vertical(SrgbColour(lighten(normal, 0.2)), SrgbColour(normal)));
        let flow = tree.add(aspect, Kind::FillFlow);
        for _ in 0..3 {
            sprite_icon(tree, flow, 15.0, Icon::ChevronRight);
        }
        tree.set_anchor(flow, Anchor::TOP_CENTRE);
        tree.set_relative_position_axes(flow, Axes::Y);
        tree.set_y(flow, 0.4);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        tree.set_origin(flow, Anchor::CENTRE);
        tree.set_direction(flow, FillDirection::Horizontal);
        let skip = osu_text(tree, aspect, "SKIP", OsuFont::get_font(Typeface::Torus, 12.0, FontWeight::Bold, false, false));
        tree.set_anchor(skip, Anchor::TOP_CENTRE);
        tree.set_relative_position_axes(skip, Axes::Y);
        tree.set_y(skip, 0.7);
        tree.set_origin(skip, Anchor::CENTRE);
        tree.set_anchor(aspect, Anchor::CENTRE);
        tree.set_origin(aspect, Anchor::CENTRE);
        tree.set_relative_size_axes(aspect, Axes::Y);
        tree.set_height(aspect, 0.6);
        tree.set_masking(aspect, true);
        tree.set_corner_radius(aspect, 15.0);
        fill_parent(tree, content);
        tree.set_anchor(button, Anchor::CENTRE);
        tree.set_origin(button, Anchor::CENTRE);
        fill_parent(tree, button);

        // RemainingTimeBox = new Circle { Height = 5, Anchor = BottomCentre, Origin = BottomCentre, Colour = Orange3, RelativeSizeAxes = X }
        let remaining_time_box = circle(tree, fading_content, circulars);
        tree.set_anchor(remaining_time_box, Anchor::BOTTOM_CENTRE);
        tree.set_origin(remaining_time_box, Anchor::BOTTOM_CENTRE);
        tree.set_colour(remaining_time_box, col(normal));
        tree.set_relative_size_axes(remaining_time_box, Axes::X);
        tree.set_height(remaining_time_box, 5.0);
        fill_parent(tree, fading_content);
        fill_parent(tree, button_container);

        // VisibilityContainer.LoadAsyncComplete (`StartHidden`): `PopOut(); FinishTransforms(true)`: hidden at first
        tree.set_alpha(button_container, 0.0);

        // SkipOverlay(): RelativePositionAxes = Both, RelativeSizeAxes = X, Position = (0.5, 0.7), Size = (1, 100), Origin = Centre
        tree.set_relative_position_axes(root, Axes::BOTH);
        tree.set_relative_size_axes(root, Axes::X);
        tree.set_position(root, v2(0.5, 0.7));
        tree.set_size(root, v2(1.0, 100.0));
        tree.set_origin(root, Anchor::CENTRE);

        // LoadComplete: `FadingContent.TriggerShow()` (`Show()`: FadeIn(500, OutExpo); not hovered: hide in a second); `FadeContainer.LoadComplete`
        // shows it too
        tree.apply_op(fading_content, Op::FadeIn { duration: 500.0, easing: Easing::OutExpo });
        Some(SkipOverlay {
            root,
            button_container,
            fading_content,
            remaining_time_box,
            aspect,
            start_time,
            display_time,
            // shortcut: `FadeContainer.TriggerShow` stores `Time.Current + 1000` of the overlay's own clock at load, which stands about 26 ms
            // before the gameplay clock's start in gameplay time (PROVEN to within one 4 ms frame by the oracle's FadeContainer alpha at
            // 1744 ms, which has faded for 768 ms); upgrade when the host's clocks are modelled.
            next_hide_time: Some(display_time - 26.0 + 1000.0),
            in_skip_period: None,
        })
    }

    /// `SkipOverlay.Update` and `FadeContainer.Update`, before `Tree::update`.
    // lazer: SkipOverlay.Update, SkipOverlay.FadeContainer.Update
    pub fn pre_update(&mut self, tree: &mut Tree, now: f64, elapsed: f64) {
        if let Some(t) = self.next_hide_time
            && t <= now
        {
            // FadeContainer.Hide: `State = Hidden` -> `FadeOut(1000, OutExpo)`
            tree.apply_op(self.fading_content, Op::FadeOut { duration: 1000.0, easing: Easing::OutExpo });
            self.next_hide_time = None;
        }
        let fade_out_begin_time = self.start_time - MINIMUM_SKIP_TIME;
        let progress = (1.0 - (now - self.display_time) / (fade_out_begin_time - self.display_time)).max(0.0);
        let w = f64::from(tree.node(self.remaining_time_box).size.x);
        tree.set_width(self.remaining_time_box, damp_continuously(w, progress, 40.0, elapsed.abs()) as f32);
        let in_skip_period = progress > 0.0;
        if self.in_skip_period != Some(in_skip_period) {
            self.in_skip_period = Some(in_skip_period);
            // ButtonContainer.PopIn / PopOut
            let op = if in_skip_period { Op::FadeIn { duration: FADE_TIME, easing: Easing::None } } else { Op::FadeOut { duration: FADE_TIME, easing: Easing::None } };
            tree.apply_op(self.button_container, op);
        }
    }

    /// `AspectContainer.Update`: `Width = DrawHeight`, after `Tree::update`. Returns whether width changed.
    pub fn post_update(&mut self, tree: &mut Tree) -> bool {
        let h = tree.draw_size(self.aspect).y;
        if tree.node(self.aspect).size.x == h {
            return false;
        }
        tree.set_width(self.aspect, h);
        true
    }
}
