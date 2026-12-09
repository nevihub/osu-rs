//! lazer's FPS counter (the box in the bottom right corner) and its tooltip, ported onto osu-ui.
//!
//! lazer: osu.Game/Graphics/UserInterface/FPSCounter.cs FPSCounter (load, Update, requestDisplay, updateFpsDisplay, updateFrameTimeDisplay, getColour)
//! lazer: osu.Game/Graphics/UserInterface/FPSCounterTooltip.cs FPSCounterTooltip (load)
//!
//! The counter shows the update frame time over the draw rate, each coloured by how far it is below the rate the frame limiter aims at.
//! lazer reads the numbers from the host's threads; here the owner passes them each frame in an [`FpsFrame`]. The tooltip lists the threads
//! with their rates; osu-rs shows its own rows (frame times, audio and input delays) in the same two columns.
//!
//! PROVEN by `fps_counter_oracle.rs` (the oracle's `fps-counter` target, `FpsCounterCommand.cs`) for the tree, and unit-tested below for
//! the numbers and colours. shortcut: the pointer does not reach the counter's background (no hover fade to alpha 1, `OnHover`); the
//! owner passes `FpsFrame::hovered` and shows the tooltip only while it is set.

use crate::colour::from_hex;
use crate::song_select::ui::{fill_box, fill_container, named};
use crate::text::{add_osu_sprite_text, add_osu_text_flow, font_with_weight, osu_text_flow_add_text};
use osu_ui::colour::lerp_color4;
use osu_ui::*;

/// lazer: FPSCounter.min_time_between_updates
const MIN_TIME_BETWEEN_UPDATES: f64 = 10.0;
/// lazer: FPSCounter.spike_time_ms
const SPIKE_TIME_MS: f64 = 20.0;
/// lazer: FPSCounter.idle_background_alpha
const IDLE_BACKGROUND_ALPHA: f32 = 0.4;
/// lazer: FPSCounter.Update `damp_time`
const DAMP_TIME: f64 = 100.0;

/// What `FPSCounter.Update` reads from the host's clocks in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FpsFrame {
    /// `Time.Current` (ms)
    pub time: f64,
    /// `Time.Elapsed`
    pub elapsed: f64,
    /// `updateClock.ElapsedFrameTime`
    pub update_elapsed: f64,
    /// `drawClock.ElapsedFrameTime`
    pub draw_elapsed: f64,
    /// `drawClock.FramesPerSecond`
    pub draw_fps: f64,
    /// `drawClock.MaximumUpdateHz` (the rate the frame limiter aims at)
    pub aim_draw_fps: f64,
    /// `updateClock.MaximumUpdateHz`
    pub aim_update_fps: f64,
    /// the pointer is over the counter (`IsHovered`)
    pub hovered: bool,
}

/// `FPSCounter`.
pub struct FpsCounter {
    pub root: NodeId,
    main_content: NodeId,
    background: NodeId,
    counters: NodeId,
    counter_update_frame_time: NodeId,
    counter_draw_fps: NodeId,
    displayed_fps_count: f64,
    displayed_frame_time: f64,
    is_displayed: bool,
    aim_draw_fps: f64,
    aim_update_fps: f64,
    last_update: f64,
    last_display_required_time: f64,
}

impl FpsCounter {
    /// `new FPSCounter()` loaded, in `parent`, with `ShowFpsDisplay` on (visible).
    pub fn build(tree: &mut Tree, parent: NodeId) -> FpsCounter {
        // AutoSizeAxes = Both; a VisibilityContainer starts Hidden (alpha 0) and PopIn fades it in over 100 ms
        let root = named(tree, parent, "FPSCounter");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_alpha(root, 0.0);
        // mainContent: Alpha = 0, Height = 26
        let main_content = named(tree, root, "Container");
        tree.set_alpha(main_content, 0.0);
        tree.set_height(main_content, 26.0);
        // background: RelativeSizeAxes Both, CornerRadius 5, CornerExponent 5, Masking, Alpha idle_background_alpha, a Gray0 box
        let background = fill_container(tree, main_content);
        tree.set_type_name(background, "Container");
        tree.set_corner_radius(background, 5.0);
        tree.set_corner_exponent(background, 5.0);
        tree.set_masking(background, true);
        tree.set_alpha(background, IDLE_BACKGROUND_ALPHA);
        let b = fill_box(tree, background);
        tree.set_colour(b, ColourInfo::from_color4(from_hex("000")));
        // counters: TopRight anchor and origin, AutoSizeAxes Both
        let counters = named(tree, main_content, "Container");
        tree.set_anchor(counters, Anchor::TOP_RIGHT);
        tree.set_origin(counters, Anchor::TOP_RIGHT);
        tree.set_auto_size_axes(counters, Axes::BOTH);
        let default = OsuFont::default_font();
        let counter_update_frame_time = add_osu_sprite_text(tree, counters);
        tree.set_anchor(counter_update_frame_time, Anchor::TOP_RIGHT);
        tree.set_origin(counter_update_frame_time, Anchor::TOP_RIGHT);
        tree.set_margin(counter_update_frame_time, MarginPadding::all(1.0));
        tree.set_font(counter_update_frame_time, font_with_weight(&default, FontWeight::SemiBold).with_size(16.0).with_fixed_width(true));
        tree.set_spacing(counter_update_frame_time, v2(-1.0, -1.0));
        tree.set_y(counter_update_frame_time, -2.0);
        let counter_draw_fps = add_osu_sprite_text(tree, counters);
        tree.set_anchor(counter_draw_fps, Anchor::TOP_RIGHT);
        tree.set_origin(counter_draw_fps, Anchor::TOP_RIGHT);
        tree.set_margin(counter_draw_fps, MarginPadding::all(2.0));
        tree.set_font(counter_draw_fps, font_with_weight(&default, FontWeight::SemiBold).with_size(13.0).with_fixed_width(true));
        tree.set_spacing(counter_draw_fps, v2(-2.0, -2.0));
        tree.set_y(counter_draw_fps, 10.0);
        let mut c = FpsCounter {
            root,
            main_content,
            background,
            counters,
            counter_update_frame_time,
            counter_draw_fps,
            displayed_fps_count: 0.0,
            displayed_frame_time: 0.0,
            is_displayed: false,
            aim_draw_fps: 0.0,
            aim_update_fps: 0.0,
            last_update: 0.0,
            last_display_required_time: 0.0,
        };
        // LoadComplete: requestDisplay(), and the bindable being true pops the root in (`FadeIn(100)`)
        c.request_display(tree, 0.0);
        tree.apply_op(c.root, Op::FadeIn { duration: 100.0, easing: Easing::OutQuad });
        c
    }

    /// `FPSCounter.Update`.
    pub fn update(&mut self, tree: &mut Tree, f: &FpsFrame) {
        // If the game goes into a suspended state we want to ignore really long periods of no processing.
        if f.update_elapsed > 10000.0 {
            return;
        }
        let width = tree.node(self.main_content).size.x.max(tree.draw_size(self.counters).x);
        tree.set_width(self.main_content, width);
        // updateAimFPS(): the rates changed (the frame limiter, or the window became inactive)
        let aim_rates_changed = self.aim_draw_fps != f.aim_draw_fps || self.aim_update_fps != f.aim_update_fps;
        self.aim_draw_fps = f.aim_draw_fps;
        self.aim_update_fps = f.aim_update_fps;
        let has_update_spike = self.displayed_frame_time < SPIKE_TIME_MS && f.update_elapsed > SPIKE_TIME_MS;
        // use elapsed frame time rather then FramesPerSecond to better catch stutter frames
        let has_draw_spike = self.displayed_fps_count > (1000.0 / SPIKE_TIME_MS) && f.draw_elapsed > SPIKE_TIME_MS;
        self.displayed_frame_time = damp_continuously(self.displayed_frame_time, f.update_elapsed, if has_update_spike { 0.0 } else { DAMP_TIME }, f.update_elapsed);
        if has_draw_spike {
            // show spike time using raw elapsed value, to account for `FramesPerSecond` being so averaged spike frames don't show
            self.displayed_fps_count = 1000.0 / f.draw_elapsed;
        } else {
            self.displayed_fps_count = damp_continuously(self.displayed_fps_count, f.draw_fps, DAMP_TIME, f.elapsed);
        }
        if f.time - self.last_update > MIN_TIME_BETWEEN_UPDATES {
            self.update_fps_display(tree);
            self.update_frame_time_display(tree);
            self.last_update = f.time;
        }
        let has_significant_changes = aim_rates_changed
            || has_draw_spike
            || has_update_spike
            || self.displayed_fps_count < self.aim_draw_fps * 0.8
            || 1000.0 / self.displayed_frame_time < self.aim_update_fps * 0.8;
        if has_significant_changes {
            self.request_display(tree, f.time);
        } else if self.is_displayed && f.time - self.last_display_required_time > 2000.0 && !f.hovered {
            tree.apply_op(self.main_content, Op::FadeTo { alpha: 0.7, duration: 300.0, easing: Easing::OutQuint });
            self.is_displayed = false;
        }
    }

    /// `FPSCounter.requestDisplay`
    fn request_display(&mut self, tree: &mut Tree, time: f64) {
        self.last_display_required_time = time;
        if !self.is_displayed {
            tree.apply_op(self.main_content, Op::FadeTo { alpha: 1.0, duration: 300.0, easing: Easing::OutQuint });
            self.is_displayed = true;
        }
    }

    /// `FPSCounter.updateFpsDisplay`
    fn update_fps_display(&self, tree: &mut Tree) {
        tree.set_colour(self.counter_draw_fps, ColourInfo::from_color4(get_colour(self.displayed_fps_count / self.aim_draw_fps)));
        tree.set_text(self.counter_draw_fps, &fps_text(self.displayed_fps_count));
    }

    /// `FPSCounter.updateFrameTimeDisplay`
    fn update_frame_time_display(&self, tree: &mut Tree) {
        tree.set_text(self.counter_update_frame_time, &frame_time_text(self.displayed_frame_time));
        tree.set_colour(self.counter_update_frame_time, ColourInfo::from_color4(get_colour((1000.0 / self.displayed_frame_time) / self.aim_update_fps)));
    }

    /// The text of the two counters now: the frame time over the rate.
    pub fn texts(&self, tree: &Tree) -> (String, String) {
        let text = |id: NodeId| tree.node(id).text.as_ref().map(|t| t.text.clone()).unwrap_or_default();
        (text(self.counter_update_frame_time), text(self.counter_draw_fps))
    }

    /// The alpha of the box's background (`idle_background_alpha`: nothing hovers it here).
    pub fn background_alpha(&self, tree: &Tree) -> f32 {
        tree.node(self.background).alpha
    }
}

/// `$"{displayedFpsCount:#,0} fps"`
pub fn fps_text(fps: f64) -> String {
    format!("{} fps", format_grouped(fps, 0))
}

/// `displayedFrameTime < 5 ? $"{t:N1} ms" : $"{t:N0} ms"`
pub fn frame_time_text(ms: f64) -> String {
    if ms < 5.0 { format!("{} ms", format_grouped(ms, 1)) } else { format!("{} ms", format_grouped(ms, 0)) }
}

/// .NET's `N<digits>` / `#,0`: `digits` decimals (midpoint away from zero) and `,` between thousands.
fn format_grouped(v: f64, digits: usize) -> String {
    let scale = 10f64.powi(digits as i32);
    let scaled = (v.abs() * scale).round();
    let int = (scaled / scale).floor();
    let frac = scaled - int * scale;
    let digits_of = format!("{int:.0}");
    let mut grouped = String::new();
    for (i, ch) in digits_of.chars().enumerate() {
        if i > 0 && (digits_of.len() - i).is_multiple_of(3) {
            grouped.push(',');
        }
        grouped.push(ch);
    }
    let sign = if v < 0.0 && scaled > 0.0 { "-" } else { "" };
    if digits == 0 { format!("{sign}{grouped}") } else { format!("{sign}{grouped}.{:0width$}", frac as u64, width = digits) }
}

/// `FPSCounter.getColour`: red to orange to lime as the rate nears the aim (an `ColourInfo` of one colour).
pub fn get_colour(performance_ratio: f64) -> Color4 {
    let red = from_hex("ed1121");
    let orange2 = from_hex("ebc247");
    let lime0 = from_hex("ccff99");
    if performance_ratio < f64::from(0.5f32) {
        return lerp_color4(performance_ratio, red, orange2, 0.0, 0.5, |t| t);
    }
    lerp_color4(performance_ratio, orange2, lime0, 0.5, 0.9, |t| t)
}

/// `Interpolation.DampContinuously`
fn damp_continuously(current: f64, target: f64, half_time: f64, elapsed: f64) -> f64 {
    crate::argon::spinner::damp_continuously(current, target, half_time, elapsed)
}

/// `FPSCounterTooltip`: a box with a column of names and a column of right-aligned fixed-width numbers.
pub struct FpsTooltip {
    pub root: NodeId,
    names: TextFlow,
    text_flow: TextFlow,
    last: Vec<(String, String)>,
}

impl FpsTooltip {
    /// `FPSCounterTooltip.load`, in `parent`.
    pub fn build(tree: &mut Tree, parent: NodeId) -> FpsTooltip {
        // AutoSizeAxes = Both, CornerRadius = 15, Masking = true
        let root = named(tree, parent, "FPSCounterTooltip");
        tree.set_auto_size_axes(root, Axes::BOTH);
        tree.set_corner_radius(root, 15.0);
        tree.set_masking(root, true);
        // Box: Gray1, Alpha 1, RelativeSizeAxes Both
        let b = fill_box(tree, root);
        tree.set_colour(b, ColourInfo::from_color4(from_hex("111")));
        // the names: `OsuTextFlowContainer(cp => cp.Font = OsuFont.Default.With(weight: SemiBold))`
        let names = add_osu_text_flow(tree, root);
        tree.set_text_flow_auto_size_axes(names, Axes::BOTH);
        tree.set_text_anchor(names, Anchor::TOP_RIGHT);
        tree.set_margin(names.outer, MarginPadding { left: 5.0, right: 0.0, top: 10.0, bottom: 10.0 });
        tree.set_text_flow_spacing(names, 0.0, 0.0, 0.0, 0.0);
        // the numbers: fixed width Regular, `Spacing = (-1, 0)`; Width = 190, AutoSizeAxes = Y
        let text_flow = add_osu_text_flow(tree, root);
        tree.set_width(text_flow.outer, 190.0);
        tree.set_auto_size_axes(text_flow.outer, Axes::Y);
        tree.set_text_flow_sizing(text_flow);
        tree.set_text_anchor(text_flow, Anchor::TOP_RIGHT);
        tree.set_margin(text_flow.outer, MarginPadding { left: 35.0, right: 10.0, top: 10.0, bottom: 10.0 });
        tree.set_text_flow_spacing(text_flow, 0.0, 0.0, 0.0, 0.0);
        FpsTooltip { root, names, text_flow, last: Vec::new() }
    }

    /// Fills the rows (a name and its numbers) when they changed: `FPSCounterTooltip.Update` does the same once a tenth of a second.
    /// Rows with no numbers yet (lazer's load state: the thread names are set, the numbers wait for the first update) fill only the names.
    pub fn set_rows(&mut self, tree: &mut Tree, rows: &[(String, String)]) {
        if self.last == rows {
            return;
        }
        self.last = rows.to_vec();
        tree.text_flow_clear(self.names);
        tree.text_flow_clear(self.text_flow);
        if rows.iter().all(|r| r.1.is_empty()) {
            let name_font = font_with_weight(&OsuFont::default_font(), FontWeight::SemiBold);
            for (i, (name, _)) in rows.iter().enumerate() {
                if i > 0 {
                    tree.text_flow_new_line(self.names, true);
                }
                osu_text_flow_add_text(tree, self.names, name, &name_font, None);
            }
            return;
        }
        let name_font = font_with_weight(&OsuFont::default_font(), FontWeight::SemiBold);
        let number_font = OsuFont::default_font().with_fixed_width(true);
        for (i, (name, value)) in rows.iter().enumerate() {
            if i > 0 {
                tree.text_flow_new_line(self.names, true);
            }
            // lazer: `textFlow.AddParagraph(...)` puts a paragraph break before every row, the first included
            tree.text_flow_new_line(self.text_flow, true);
            osu_text_flow_add_text(tree, self.names, name, &name_font, None);
            let words = osu_text_flow_add_text(tree, self.text_flow, value, &number_font, Some(FontWeight::Regular));
            for w in words {
                tree.set_spacing(w, v2(-1.0, 0.0));
            }
        }
    }

    /// The numbers' column starts after the widest name (lazer's names are short thread names; osu-rs's rows are longer).
    pub fn fit_columns(&self, tree: &mut Tree) {
        let names_w = tree.draw_size(self.names.outer).x;
        let left = 5.0 + names_w + 20.0;
        let m = tree.node(self.text_flow.outer).margin;
        if (m.left - left).abs() > 0.01 {
            tree.set_margin(self.text_flow.outer, MarginPadding { left, ..m });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_formatted_like_net() {
        assert_eq!(fps_text(812.4), "812 fps");
        assert_eq!(fps_text(1234.5), "1,235 fps");
        assert_eq!(frame_time_text(1.64), "1.6 ms");
        assert_eq!(frame_time_text(4.96), "5.0 ms");
        assert_eq!(frame_time_text(5.0), "5 ms");
        assert_eq!(frame_time_text(16.67), "17 ms");
        assert_eq!(frame_time_text(1234.0), "1,234 ms");
    }

    #[test]
    fn colour_runs_from_red_through_orange_to_lime() {
        let (red, orange, lime) = (from_hex("ed1121"), from_hex("ebc247"), from_hex("ccff99"));
        let near = |a: Color4, b: Color4| (a.r - b.r).abs() < 1e-4 && (a.g - b.g).abs() < 1e-4 && (a.b - b.b).abs() < 1e-4;
        assert!(near(get_colour(0.0), red));
        assert!(near(get_colour(0.5), orange));
        assert!(near(get_colour(0.9), lime));
        // at or above the aim it stays lime, far below it is red
        assert!(near(get_colour(1.0), lime));
        assert!(near(get_colour(3.0), lime));
        let mid = get_colour(0.25);
        assert!(mid.r > orange.r - 0.2 && mid.g > red.g && mid.g < orange.g, "{mid:?}");
    }
}
