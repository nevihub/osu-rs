//! `ShearedSearchTextBox` with its `InnerSearchTextBox` (an `OsuTextBox` through `FocusedTextBox` and `SearchTextBox`): the characters that
//! fall in and out, the caret, the placeholder and the focus, as the mod select overlay uses it.
//!
//! lazer: osu.Game/Graphics/UserInterface/ShearedSearchTextBox.cs, SearchTextBox.cs, FocusedTextBox.cs, OsuTextBox.cs (`OsuCaret`),
//! osu-framework TextBox.cs (`addCharacter`, `removeCharacters`, `updateCursorAndLayout`, `updateCaretVisibility`), BasicTextBox.cs
//! (`FallingDownContainer`)
//!
//! shortcut: the text only grows and shrinks at its end and is selected all or not at all (a search box takes no arrow keys, no mouse
//! selection and no clipboard here); a click in the box does not move the caret; the `OsuCaret`'s `CaretBeatSyncedContainer` beats at
//! the oracle's default timing point (a beat every 1000 ms from 0, as `BeatSyncedContainer` finds it with no track), when a map's own timing
//! matters.

use super::parts::{PANEL_CORNER_RADIUS, SHEAR};
use crate::report::Reporter;
use crate::rng;
use crate::song_select::theme::OverlayColourProvider;
use crate::song_select::ui::*;
use osu_ui::*;

fn at(tree: &mut Tree, n: NodeId, a: Anchor) -> NodeId {
    tree.set_anchor(n, a);
    tree.set_origin(n, a);
    n
}

fn col(c: Color4) -> ColourInfo {
    ColourInfo::from_color4(c)
}

/// lazer: `OsuTextBox.LeftRightPadding`, `CaretWidth`, `caret_move_time`
const LEFT_RIGHT_PADDING: f32 = 10.0;
const CARET_WIDTH: f32 = 3.0;
const CARET_MOVE_TIME: f64 = 60.0;
/// lazer: `OsuTextBox.sampleLastPlaybackTime` guard
const SAMPLE_GUARD_MS: f64 = 15.0;
/// lazer: `BeatSyncedContainer` at the oracle's default control point
const BEAT_LENGTH: f64 = 1000.0;

pub struct SearchBox {
    /// `ShearedSearchTextBox`
    pub root: NodeId,
    text_box: NodeId,
    text_container: NodeId,
    placeholder: NodeId,
    caret: NodeId,
    beat: NodeId,
    flow: NodeId,
    selection_colour: Color4,
    text: String,
    chars: Vec<NodeId>,
    focused: bool,
    /// the whole text is selected
    selected: bool,
    /// `CaretBeatSyncedContainer.hasSelection`: what the last `DisplayAt` told it
    beat_has_selection: bool,
    caret_visible: bool,
    /// `cursorAndLayout` is invalid
    layout_dirty: bool,
    text_at_last_layout: usize,
    text_container_pos_x: f32,
    placeholder_text: String,
    last_beat: i64,
    sample_last_playback: f64,
    now: f64,
}

impl SearchBox {
    /// `new ShearedSearchTextBox { Width = 300 }`, loaded and in the state `TakeFocus` leaves it in (the overlay's `PopIn` focuses it).
    pub fn build(tree: &mut Tree, parent: NodeId, search_icon: Option<Texture>, p: OverlayColourProvider) -> SearchBox {
        // ShearedSearchTextBox: Width 300, `HEIGHT = 42`, `Shear = SHEAR`
        let root = named(tree, parent, "ShearedSearchTextBox");
        tree.set_shear(root, v2(SHEAR, 0.0));
        tree.set_size(root, v2(300.0, 42.0));
        tree.set_masking(root, true);
        tree.set_corner_radius(root, PANEL_CORNER_RADIUS);
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(p.background3()));
        let grid = tree.add(root, Kind::Grid);
        tree.set_relative_size_axes(grid, Axes::BOTH);
        tree.set_width(grid, 1.0);
        tree.set_height(grid, 1.0);
        tree.set_grid_dimensions(grid, &[], &[Dimension::DISTRIBUTED, Dimension::with_mode(GridSizeMode::Absolute, 50.0)]);
        let text_box = tree.add_grid_cell(grid, 0, 0, Kind::Container);
        tree.set_type_name(text_box, "InnerSearchTextBox");
        tree.set_relative_size_axes(text_box, Axes::BOTH);
        tree.set_width(text_box, 1.0);
        tree.set_height(text_box, 1.0);
        at(tree, text_box, Anchor::CENTRE_LEFT);
        tree.set_masking(text_box, true);
        tree.set_corner_radius(text_box, PANEL_CORNER_RADIUS);
        let tb = fill_box(tree, text_box);
        tree.set_colour(tb, col(p.background4()));
        // TextContainer: Height 0.5, AutoSizeAxes X, Position (LeftRightPadding, 0), Shear -SHEAR
        let tc = tree.add(text_box, Kind::Container);
        tree.set_relative_size_axes(tc, Axes::Y);
        tree.set_auto_size_axes(tc, Axes::X);
        tree.set_height(tc, 0.5);
        at(tree, tc, Anchor::CENTRE_LEFT);
        tree.set_position(tc, v2(LEFT_RIGHT_PADDING, 0.0));
        tree.set_shear(tc, v2(-SHEAR, 0.0));
        let placeholder = text(tree, tc, "search...", font(Typeface::Torus, 21.0, FontWeight::SemiBold));
        tree.set_type_name(placeholder, "SearchPlaceholder");
        at(tree, placeholder, Anchor::CENTRE_LEFT);
        tree.set_colour(placeholder, col(p.foreground1()));
        tree.set_shadow(placeholder, false);
        let caret = named(tree, tc, "OsuCaret");
        at(tree, caret, Anchor::CENTRE_LEFT);
        tree.set_size(caret, v2(CARET_WIDTH, 21.0));
        tree.set_position(caret, v2(-CARET_WIDTH / 2.0, 0.0));
        let beat = named(tree, caret, "CaretBeatSyncedContainer");
        tree.set_relative_size_axes(beat, Axes::BOTH);
        tree.set_width(beat, 1.0);
        tree.set_height(beat, 0.9);
        at(tree, beat, Anchor::CENTRE_LEFT);
        tree.set_masking(beat, true);
        tree.set_corner_radius(beat, 1.0);
        tree.set_alpha(beat, 0.7);
        let _ = fill_box(tree, beat);
        let flow = tree.add(tc, Kind::FillFlow);
        at(tree, flow, Anchor::CENTRE_LEFT);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        let icon = tree.add_grid_cell(grid, 0, 1, Kind::Sprite);
        osu_ui::icons::init_sprite_icon(tree, icon, search_icon);
        tree.set_size(icon, v2(16.0, 16.0));
        at(tree, icon, Anchor::CENTRE);
        tree.set_shear(icon, v2(-SHEAR, 0.0));
        SearchBox {
            root,
            text_box,
            text_container: tc,
            placeholder,
            caret,
            beat,
            flow,
            selection_colour: p.background1(),
            text: String::new(),
            chars: Vec::new(),
            focused: true,
            selected: false,
            beat_has_selection: false,
            caret_visible: true,
            layout_dirty: false,
            text_at_last_layout: 0,
            text_container_pos_x: 0.0,
            placeholder_text: "search...".to_string(),
            last_beat: -1,
            sample_last_playback: f64::MIN,
            now: 0.0,
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// `SearchTextBox.HasFocus`
    pub fn has_focus(&self) -> bool {
        self.focused
    }

    pub fn has_selection(&self) -> bool {
        self.selected
    }

    /// `TakeFocus` (`FocusManager.ChangeFocus(this)`): the caret shows.
    pub fn take_focus(&mut self, tree: &mut Tree) {
        if self.focused {
            return;
        }
        self.focused = true;
        self.update_caret_visibility(tree);
    }

    /// `KillFocus`
    pub fn kill_focus(&mut self, tree: &mut Tree) {
        if !self.focused {
            return;
        }
        self.focused = false;
        self.update_caret_visibility(tree);
    }

    /// lazer: TextBox.updateCaretVisibility (`isActive` is true: the window has focus)
    fn update_caret_visibility(&mut self, tree: &mut Tree) {
        let visible = self.focused;
        if self.caret_visible != visible {
            self.caret_visible = visible;
            if visible {
                // Drawable.Show: `this.FadeIn()`
                tree.apply_op(self.caret, Op::FadeIn { duration: 0.0, easing: Easing::None });
            } else {
                tree.apply_op(self.caret, Op::FadeOut { duration: 200.0, easing: Easing::None });
            }
            self.layout_dirty = true;
        }
    }

    /// lazer: TextBox `SelectAll` (public; it needs the focus and plays no sample)
    pub fn select_all(&mut self) -> bool {
        if !self.focused {
            return false;
        }
        self.selected = !self.text.is_empty();
        self.layout_dirty = true;
        true
    }

    /// `TextBox.OnTextInput` for text typed while focused: replaces a selection, adds the characters at the end and plays the sample.
    /// Returns whether the text changed.
    pub fn insert(&mut self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) -> bool {
        if !self.focused || s.is_empty() {
            return false;
        }
        if self.selected {
            self.remove_selection(tree);
        }
        for c in s.chars() {
            self.add_character(tree, c);
        }
        self.layout_dirty = true;
        // OsuTextBox.OnUserTextAdded: `added.Any(char.IsUpper)` plays the caps sample
        let caps = s.chars().any(|c| c.is_uppercase());
        self.play_feedback(if caps { Feedback::AddCaps } else { Feedback::Add }, to);
        true
    }

    /// `PlatformAction.DeleteBackwardChar`: removes the selection, or the last character. Returns whether the text changed.
    pub fn backspace(&mut self, tree: &mut Tree, to: &mut dyn Reporter) -> bool {
        if !self.focused || self.text.is_empty() {
            return false;
        }
        if self.selected {
            self.remove_selection(tree);
        } else {
            self.remove_last(tree);
        }
        self.layout_dirty = true;
        self.play_feedback(Feedback::Remove, to);
        true
    }

    /// `FocusedTextBox.OnPressed(Back)`: with text, clears it (handled); without, not handled.
    pub fn back_pressed(&mut self, tree: &mut Tree, to: &mut dyn Reporter) -> bool {
        if !self.focused {
            return false;
        }
        if !self.text.is_empty() {
            self.set_text(tree, "");
            self.play_feedback(Feedback::Remove, to);
            return true;
        }
        false
    }

    /// `Text = value` (also `SearchTextBox.Current.Value = string.Empty` on hide): replaces all characters. Returns whether it changed.
    pub fn set_text(&mut self, tree: &mut Tree, s: &str) -> bool {
        if self.text == s {
            return false;
        }
        // TextBox.Text setter: `TextFlow.Clear()`, the characters go at once (only `removeCharacters` lets them fall)
        for ch in self.chars.drain(..) {
            tree.remove(ch);
        }
        self.text.clear();
        for c in s.chars() {
            self.add_character(tree, c);
        }
        self.selected = false;
        self.layout_dirty = true;
        true
    }

    fn remove_selection(&mut self, tree: &mut Tree) {
        while !self.chars.is_empty() {
            self.remove_last(tree);
        }
        self.selected = false;
    }

    /// lazer: TextBox.addCharacter / AddCharacterToFlow + `Show`
    fn add_character(&mut self, tree: &mut Tree, c: char) {
        let index = self.chars.len();
        let ch = tree.add_with_depth(self.flow, Kind::Container, -(index as f32));
        tree.set_type_name(ch, "FallingDownContainer");
        tree.set_auto_size_axes(ch, Axes::BOTH);
        let t = text(tree, ch, &c.to_string(), font(Typeface::Torus, 20.0, FontWeight::SemiBold));
        let _ = t;
        // FallingDownContainer.Show: `this.FadeColour(col.Opacity(0)).FadeColour(col, caret_move_time * 2, Easing.Out)`
        let s = tree.delay(ch, 0.0);
        tree.seq_append_op(s, Op::FadeColour { colour: col(Color4::new(1.0, 1.0, 1.0, 0.0)), duration: 0.0, easing: Easing::None });
        tree.seq_append_op(s, Op::FadeColour { colour: col(Color4::WHITE), duration: CARET_MOVE_TIME * 2.0, easing: Easing::Out });
        self.chars.push(ch);
        self.text.push(c);
    }

    /// lazer: TextBox.removeCharacters(1): the character leaves the flow for the text container, falls and expires.
    fn remove_last(&mut self, tree: &mut Tree) {
        let Some(ch) = self.chars.pop() else { return };
        let index = self.chars.len();
        let x = tree.draw_position(ch).x + tree.draw_position(self.flow).x;
        let y = tree.draw_position(self.flow).y;
        let height = tree.draw_size(ch).y;
        let glyph = self.text.pop().unwrap_or(' ');
        tree.remove(ch);
        let ghost = tree.add_with_depth(self.text_container, Kind::Container, -(index as f32));
        tree.set_type_name(ghost, "FallingDownContainer");
        tree.set_auto_size_axes(ghost, Axes::BOTH);
        let _ = text(tree, ghost, &glyph.to_string(), font(Typeface::Torus, 20.0, FontWeight::SemiBold));
        tree.set_position(ghost, v2(x, y));
        // FallingDownContainer.Hide: `this.FadeOut(200); this.MoveToY(DrawSize.Y, 200, Easing.InQuad)`, then `Expire()`
        tree.apply_op(ghost, Op::FadeOut { duration: 200.0, easing: Easing::None });
        tree.apply_op(ghost, Op::MoveToY { y: height, duration: 200.0, easing: Easing::InQuad });
        tree.expire(ghost, false);
    }

    /// lazer: OsuTextBox.PlayFeedbackSample (`Schedule`d, with the 15 ms guard and a pitch of `0.98 + RNG.NextDouble(0.04)`)
    fn play_feedback(&mut self, kind: Feedback, to: &mut dyn Reporter) {
        if self.now < self.sample_last_playback + SAMPLE_GUARD_MS {
            return;
        }
        let name = match kind {
            // `samples[RNG.Next(0, samples.Length)]`: four for a character, one for the rest
            Feedback::Add => format!("Keyboard/key-press-{}", 1 + rng::next_int(4)),
            Feedback::AddCaps => "Keyboard/key-caps".to_string(),
            Feedback::Remove => "Keyboard/key-delete".to_string(),
        };
        if !matches!(kind, Feedback::Add) {
            // `RNG.Next(0, 1)` still draws
            let _ = rng::next_int(1);
        }
        let mut play = crate::report::SamplePlay::new(&name);
        play.frequency = 0.98 + rng::next_double_max(0.04);
        play.report(to);
        self.sample_last_playback = self.now;
    }

    /// `Update`: the placeholder text, the caret's beat. `now` is the frame's time.
    pub fn update(&mut self, tree: &mut Tree, now: f64, tab_to_search: &str, search: &str) {
        self.now = now;
        // ModSelectOverlay.Update: `SearchTextBox.PlaceholderText = HasFocus ? input_search_placeholder : tab_to_search_placeholder`
        let want = if self.focused { search } else { tab_to_search };
        if self.placeholder_text != want {
            self.placeholder_text = want.to_string();
            tree.set_text(self.placeholder, want);
        }
        // OsuCaret.CaretBeatSyncedContainer.OnNewBeat (`MinimumBeatLength = 300`: the control point's 1000 ms qualifies)
        if now > 0.0 {
            let k = (now / BEAT_LENGTH).floor() as i64;
            if k > self.last_beat {
                self.last_beat = k;
                if !self.beat_has_selection {
                    let delay = k as f64 * BEAT_LENGTH - now;
                    let s = tree.delay(self.beat, delay);
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.7, duration: 0.0, easing: Easing::None });
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.4, duration: BEAT_LENGTH, easing: Easing::InOutSine });
                }
            }
        }
    }

    /// `UpdateAfterChildren`: `updateCursorAndLayout` once the characters are laid out.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        if !self.layout_dirty {
            return;
        }
        self.layout_dirty = false;
        let count = self.chars.len();
        let pos_at = |tree: &Tree, chars: &[NodeId], index: usize| -> f32 {
            if index > 0 {
                if index < chars.len() {
                    return tree.draw_position(chars[index]).x + tree.draw_position(self.flow).x;
                }
                let d = chars[index - 1];
                return tree.draw_position(d).x + tree.draw_size(d).x + tree.draw_position(self.flow).x;
            }
            0.0
        };
        let selection_left = if self.selected { 0 } else { count };
        let selection_end = count;
        let cursor_pos = if count > 0 { pos_at(tree, &self.chars, selection_left) } else { 0.0 };
        let cursor_pos_end = pos_at(tree, &self.chars, selection_end);
        let selection_width = if self.selected { Some(pos_at(tree, &self.chars, count) - cursor_pos) } else { None };
        let draw_width = tree.draw_size(self.text_box).x;
        let rel = (cursor_pos_end - self.text_container_pos_x) / (draw_width - 2.0 * LEFT_RIGHT_PADDING);
        if !(0.1..=0.9).contains(&rel) {
            self.text_container_pos_x = cursor_pos_end - draw_width / 2.0 + LEFT_RIGHT_PADDING * 2.0;
        }
        let flow_w = tree.draw_size(self.flow).x;
        self.text_container_pos_x = self.text_container_pos_x.clamp(0.0, (flow_w - draw_width + LEFT_RIGHT_PADDING * 2.0).max(0.0));
        let x = LEFT_RIGHT_PADDING - self.text_container_pos_x;
        if (tree.node(self.text_container).position.x - x).abs() > f32::EPSILON {
            tree.apply_op(self.text_container, Op::MoveToX { x, duration: 300.0, easing: Easing::OutExpo });
        }
        if self.caret_visible {
            self.display_at(tree, cursor_pos, selection_width);
        }
        if self.text_at_last_layout == 0 || count == 0 {
            if count == 0 {
                // SearchPlaceholder.Show
                tree.apply_op(self.placeholder, Op::MoveToY { y: 0.0, duration: 250.0, easing: Easing::OutQuint });
                tree.apply_op(self.placeholder, Op::FadeIn { duration: 250.0, easing: Easing::OutQuint });
            } else {
                // SearchPlaceholder.Hide
                tree.apply_op(self.placeholder, Op::MoveToY { y: 3.0, duration: 250.0, easing: Easing::OutQuint });
                tree.apply_op(self.placeholder, Op::FadeOut { duration: 250.0, easing: Easing::OutQuint });
            }
        }
        self.text_at_last_layout = count;
    }

    /// lazer: OsuCaret.DisplayAt
    fn display_at(&mut self, tree: &mut Tree, x: f32, selection_width: Option<f32>) {
        // CaretBeatSyncedContainer.HasSelection
        self.beat_has_selection = selection_width.is_some();
        if selection_width.is_some() {
            tree.apply_op(self.beat, Op::FadeTo { alpha: 0.5, duration: 200.0, easing: Easing::Out });
        }
        match selection_width {
            Some(w) => {
                tree.apply_op(self.caret, Op::MoveTo { position: v2(x, 0.0), duration: 60.0, easing: Easing::Out });
                tree.apply_op(self.caret, Op::ResizeWidthTo { width: w + CARET_WIDTH / 2.0, duration: CARET_MOVE_TIME, easing: Easing::Out });
                tree.apply_op(self.caret, Op::FadeColour { colour: col(self.selection_colour), duration: 200.0, easing: Easing::Out });
            }
            None => {
                tree.apply_op(self.caret, Op::MoveTo { position: v2(x - CARET_WIDTH / 2.0, 0.0), duration: 60.0, easing: Easing::Out });
                tree.apply_op(self.caret, Op::ResizeWidthTo { width: CARET_WIDTH, duration: CARET_MOVE_TIME, easing: Easing::Out });
                tree.apply_op(self.caret, Op::FadeColour { colour: col(Color4::WHITE), duration: 200.0, easing: Easing::Out });
            }
        }
    }
}

#[derive(Clone, Copy)]
enum Feedback {
    Add,
    AddCaps,
    Remove,
}
