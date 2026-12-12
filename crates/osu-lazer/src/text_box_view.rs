//! The nodes and the drawing behaviour of lazer's `OsuTextBox` (the background, the `TextContainer` with its placeholder, `OsuCaret` and the
//! character flow of `FallingDownContainer`s), driven by the editing model of `text_edit.rs`. The mod search box and the settings' number box
//! are built on it.
//!
//! lazer: osu.Game/Graphics/UserInterface/OsuTextBox.cs (`OsuCaret`, `PlayFeedbackSample`, `GetDrawableCharacter`), osu-framework
//! TextBox.cs (`AddCharacterToFlow`, `removeCharacters`, `updateCursorAndLayout`, `updateCaretVisibility`, `getPositionAt`), BasicTextBox.cs
//! (`FallingDownContainer`, `NotifyInputError`, `OnTextCommitted`, the focus fades of the background)
//!
//! shortcut: the `OsuCaret`'s `CaretBeatSyncedContainer` beats at the oracle's default timing point (a beat every 1000 ms from 0, as
//! `BeatSyncedContainer` finds it with no track), when a map's own timing matters.
//!
//! IME composition characters are inserted with the framework's creation-time `Alpha = 0.6` (spelled here as a fade to
//! 0.6-alpha white, the same mechanism the falling-in fade uses) and faded back to white on the result
//! (`CompositionFinalized`); the framework has no separate underline drawable — the IME's selection range is the caret
//! selection the layout already draws.

use crate::report::{Reporter, SamplePlay};
use crate::rng;
use std::cell::RefCell;
use std::rc::Rc;
use crate::song_select::ui::*;
use crate::text_edit::{Effect, EditKey, Feedback, KeyMods, TextEdit};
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
pub const LEFT_RIGHT_PADDING: f32 = 10.0;
pub const CARET_WIDTH: f32 = 3.0;
pub const CARET_MOVE_TIME: f64 = 60.0;
/// lazer: `OsuTextBox.sampleLastPlaybackTime` guard
const SAMPLE_GUARD_MS: f64 = 15.0;
/// lazer: `BeatSyncedContainer` at the oracle's default control point
const BEAT_LENGTH: f64 = 1000.0;

/// lazer: OsuTextBox.PlayFeedbackSample (`Schedule`d, with the 15 ms guard and a pitch of `0.98 + RNG.NextDouble(0.04)`); `last` is the
/// box's `sampleLastPlaybackTime`.
pub fn play_feedback_sample(kind: Feedback, fraction: f64, now: f64, last: &mut f64, to: &mut dyn Reporter) {
    if now < *last + SAMPLE_GUARD_MS {
        return;
    }
    // `samples[RNG.Next(0, samples.Length)]`: four for a character, one for the rest (`Next(0, 1)` still draws)
    let names = kind.sample_names();
    let name = names[rng::next_int(names.len() as i32) as usize];
    let mut play = SamplePlay::new(name);
    let mut pitch = 0.98 + rng::next_double_max(0.04);
    if kind == Feedback::SelectCharacter {
        // `((double)SelectedText.Length / Math.Max(1, Text.Length)) * 0.15f`
        pitch += fraction * f64::from(0.15f32);
    }
    play.frequency = pitch;
    play.report(to);
    *last = now;
}

/// Reports nothing. Used only for the focus-loss finalize, which queues no sample (framework: `onImeResult(false, _)`
/// with a non-disabled box plays nothing): its effects are the composition fade and a layout invalidation.
struct DiscardReporter;

impl Reporter for DiscardReporter {
    fn report(&mut self, _kind: &str, _event: &str, _details: &[(&str, String)]) {}
}

/// How a box differs from the next one.
pub struct TextBoxCfg {
    /// `OsuTextBox.Font`: the font of every character
    pub font: FontUsage,
    /// `FontSize`: the height of the caret (`TextContainer.DrawSize.Y`)
    pub font_size: f32,
    /// the box's own height, to place `TextContainer` (`Height = 0.5`)
    pub background: Color4,
    pub background_focused: Color4,
    pub selection_colour: Color4,
    /// `OsuTextBox.BackgroundCommit` (`Highlight1`)
    pub commit_colour: Color4,
    pub placeholder_text: String,
    pub placeholder_font: FontUsage,
    pub placeholder_colour: Color4,
    /// `Margin.Left` of the placeholder
    pub placeholder_margin: f32,
    /// the placeholder's `type_name` (lazer: `SearchPlaceholder`)
    pub placeholder_type: Option<&'static str>,
    /// `ShearedSearchTextBox.SearchPlaceholder`: `Show` / `Hide` tween the position and the alpha (a plain placeholder switches at once)
    pub placeholder_tween: bool,
    /// the box has the focus when it is built (`TakeFocus`)
    pub focused: bool,
    /// the shear a sheared parent puts on the text (`-SHEAR`)
    pub text_shear: f32,
    /// the caret's width when the box has no focus (`Caret.Width` before the first `DisplayAt`)
    pub caret_start_width: f32,
}

pub struct TextBoxView {
    pub root: NodeId,
    pub background: NodeId,
    pub text_container: NodeId,
    pub placeholder: NodeId,
    caret: NodeId,
    beat: NodeId,
    flow: NodeId,
    cfg_selection_colour: Color4,
    cfg_commit_colour: Color4,
    cfg_font: FontUsage,
    bg_unfocused: Color4,
    bg_focused: Color4,
    placeholder_tween: bool,
    pub edit: TextEdit,
    text: String,
    /// `OsuTextBox.LeftRightPadding` (10, or item_height/2 for a collection row's box)
    left_right_padding: f32,
    /// `OsuTextBox.DrawBorder` (the border shows while focused, in `BorderColour`)
    border_colour: Option<Color4>,
    chars: Vec<NodeId>,
    focused: bool,
    /// `CaretBeatSyncedContainer.hasSelection`: what the last `DisplayAt` told it
    beat_has_selection: bool,
    caret_visible: bool,
    /// the beat container's fade was frozen (the caret hid): cleared when the box takes focus again
    beat_frozen: bool,
    /// when the caret's fade-out ends (a beat at or after it does not fire: the caret is gone by then)
    caret_hide_at: Option<f64>,
    /// `cursorAndLayout` is invalid
    layout_dirty: bool,
    /// the box's and the flow's width at the last layout: a change invalidates it (`cursorAndLayout` is invalidated with the draw size)
    last_layout_widths: (f32, f32),
    text_at_last_layout: usize,
    text_container_pos_x: f32,
    placeholder_text: String,
    last_beat: i64,
    sample_last_playback: f64,
    now: f64,
    /// `Current.Value` after each change since the last `take_changes`
    changes: Vec<String>,
    /// `OnCommit` since the last `take_commits`
    commits: u32,
    /// framework: the `TextInputSource` bound to this box while it has focus (winit events in, framework updates out)
    ime_translator: ImeTranslator,
    /// lazer: `FocusedTextBox.HoldFocus` (`RequestsFocus`): the box retakes the focus whenever nothing has it
    hold_focus: bool,
    /// Whether `update` keeps this node's input-manager focus flags in step with the view-side focus (the dropdown
    /// search boxes opt out: their parent menu owns the focus, here the menu root, and closes on its loss)
    sync_input_focus: bool,
    /// lazer: `SettingsSearchTextBox` under `SettingsPanel`, whose `PopIn` sets `HoldFocus = true` and whose
    /// `PopOut` clears it (the panel's shown state decides here, from its root's position)
    settings_search: bool,
}

impl TextBoxView {
    /// The nodes of an `OsuTextBox` under `root` (which the caller made and sized): the background, then the `TextContainer`.
    pub fn build(tree: &mut Tree, root: NodeId, cfg: TextBoxCfg) -> TextBoxView {
        let bg = fill_box(tree, root);
        tree.set_colour(bg, col(if cfg.focused { cfg.background_focused } else { cfg.background }));
        // TextContainer: Height 0.5, AutoSizeAxes X, Position (LeftRightPadding, 0)
        let tc = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(tc, Axes::Y);
        tree.set_auto_size_axes(tc, Axes::X);
        tree.set_height(tc, 0.5);
        at(tree, tc, Anchor::CENTRE_LEFT);
        tree.set_position(tc, v2(LEFT_RIGHT_PADDING, 0.0));
        if cfg.text_shear != 0.0 {
            tree.set_shear(tc, v2(cfg.text_shear, 0.0));
        }
        let placeholder = text(tree, tc, &cfg.placeholder_text, cfg.placeholder_font);
        if let Some(t) = cfg.placeholder_type {
            tree.set_type_name(placeholder, t);
        }
        at(tree, placeholder, Anchor::CENTRE_LEFT);
        tree.set_colour(placeholder, col(cfg.placeholder_colour));
        if cfg.placeholder_margin != 0.0 {
            tree.set_margin(placeholder, MarginPadding { left: cfg.placeholder_margin, ..MarginPadding::ZERO });
        }
        tree.set_shadow(placeholder, false);
        let caret = named(tree, tc, "OsuCaret");
        at(tree, caret, Anchor::CENTRE_LEFT);
        tree.set_size(caret, v2(if cfg.focused { CARET_WIDTH } else { cfg.caret_start_width }, cfg.font_size));
        if cfg.focused {
            tree.set_position(caret, v2(-CARET_WIDTH / 2.0, 0.0));
        } else {
            // Caret.Hide: `FadeOut(200)` (invisible from the start)
            tree.set_alpha(caret, 0.0);
            // shortcut: `OsuCaret` loads with a transparent colour (the oracle's first `DisplayAt` fades it in over 200 ms), when its source line is found
            tree.set_colour(caret, col(Color4::new(1.0, 1.0, 1.0, 0.0)));
        }
        let beat = named(tree, caret, "CaretBeatSyncedContainer");
        tree.set_relative_size_axes(beat, Axes::BOTH);
        tree.set_width(beat, 1.0);
        tree.set_height(beat, 0.9);
        at(tree, beat, Anchor::CENTRE_LEFT);
        tree.set_masking(beat, true);
        tree.set_corner_radius(beat, 1.0);
        let _ = fill_box(tree, beat);
        let flow = tree.add(tc, Kind::FillFlow);
        at(tree, flow, Anchor::CENTRE_LEFT);
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        TextBoxView {
            root,
            background: bg,
            text_container: tc,
            placeholder,
            caret,
            beat,
            flow,
            cfg_selection_colour: cfg.selection_colour,
            cfg_commit_colour: cfg.commit_colour,
            cfg_font: cfg.font,
            bg_unfocused: cfg.background,
            bg_focused: cfg.background_focused,
            placeholder_tween: cfg.placeholder_tween,
            edit: TextEdit::new(),
            text: String::new(),
            left_right_padding: LEFT_RIGHT_PADDING,
            border_colour: None,
            chars: Vec::new(),
            focused: cfg.focused,
            beat_has_selection: false,
            beat_frozen: false,
            caret_hide_at: None,
            caret_visible: cfg.focused,
            layout_dirty: false,
            last_layout_widths: (f32::NAN, f32::NAN),
            text_at_last_layout: 0,
            text_container_pos_x: 0.0,
            placeholder_text: cfg.placeholder_text,
            last_beat: -1,
            sample_last_playback: f64::MIN,
            now: 0.0,
            changes: Vec::new(),
            commits: 0,
            ime_translator: ImeTranslator::new(),
            hold_focus: false,
            sync_input_focus: true,
            settings_search: tree.node(root).type_name == Some("SettingsSearchTextBox"),
        }
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// `OsuTextBox.DrawBorder` with its `BorderColour`: the border (thickness 3) shows only while focused.
    pub fn set_border(&mut self, tree: &mut Tree, colour: Color4) {
        self.border_colour = Some(colour);
        tree.set_border_colour(self.root, ColourInfo::from_color4(colour));
    }

    /// `LeftRightPadding = ...`: the text container's resting x, and the layout's padding arithmetic follow it.
    pub fn set_left_right_padding(&mut self, tree: &mut Tree, v: f32) {
        self.left_right_padding = v;
        tree.set_x(self.text_container, v);
        self.layout_dirty = true;
    }

    /// The characters flow (`TextFlow`): `BasicSearchTextBox` pads it on the right for its icon.
    pub fn flow(&self) -> NodeId {
        self.flow
    }

    /// The clock of the box without its `Update` (the 15 ms sample guard reads it).
    pub fn set_clock(&mut self, now: f64) {
        self.now = now;
    }

    /// The caret's beat box before its `LoadComplete` has run (a box that was never shown: `Alpha` is the default 1 and it is empty).
    pub fn set_unloaded_caret(&self, tree: &mut Tree) {
        tree.set_alpha(self.beat, 1.0);
    }

    pub fn has_focus(&self) -> bool {
        self.focused
    }

    /// lazer: `FocusedTextBox.HoldFocus = true` (the song-select search box, the collections search box; the
    /// settings search box's is set by its panel, see [`Self::settings_search`])
    pub fn set_hold_focus(&mut self, hold: bool) {
        self.hold_focus = hold;
    }

    /// Stops `update` from mirroring the view-side focus onto this node's input-manager flags (the dropdown
    /// search boxes: their menu owns the focus, and the box loses it when the menu closes, in `update`)
    pub fn set_sync_input_focus(&mut self, sync: bool) {
        self.sync_input_focus = sync;
    }

    /// framework: `TextBox.AcceptsFocus` is true and `FocusedTextBox.RequestsFocus` is `HoldFocus`. Owners model
    /// the focus view-side (`take_focus`/`kill_focus` above), so this keeps the node's input-manager flags in step
    /// each frame: accepting focus always (a click outside then reaches the box as `FocusLost`, which finalizes an
    /// IME composition, `TextBox.OnFocusLost`), requesting it while held (the box retakes it at once, as lazer's
    /// `focusTopMostRequestingDrawable` does) or while the view has it but the input manager does not yet (an
    /// owner-modelled `TakeFocus`). The settings search box requests it only while its panel is shown
    /// (lazer: `SettingsPanel.PopIn`/`PopOut`).
    fn sync_input_props(&mut self, tree: &mut Tree) {
        if !self.sync_input_focus {
            return;
        }
        let mut props = tree.node(self.root).input;
        let shown = !self.settings_search || self.settings_panel_shown(tree);
        let want_requests = shown && (self.hold_focus || self.settings_search || (self.focused && !props.has_focus));
        if props.accepts_focus && props.requests_focus == want_requests {
            return;
        }
        props.accepts_focus = true;
        props.requests_focus = want_requests;
        tree.set_input(self.root, props);
    }

    /// The settings panel's root (`OracleSettingsPanel`) is on screen: `PopIn` moves it to x 0, `PopOut` to -width.
    fn settings_panel_shown(&self, tree: &Tree) -> bool {
        let mut next = tree.node(self.root).parent;
        while let Some(p) = next {
            let n = tree.node(p);
            if n.type_name == Some("OracleSettingsPanel") {
                return n.position.x > -1.0;
            }
            next = n.parent;
        }
        true
    }

    pub fn has_selection(&self) -> bool {
        self.edit.has_selection()
    }

    /// `Current.Value` of every change since the last call.
    pub fn take_changes(&mut self) -> Vec<String> {
        std::mem::take(&mut self.changes)
    }

    /// `OnCommit` invocations since the last call.
    pub fn take_commits(&mut self) -> u32 {
        std::mem::take(&mut self.commits)
    }

    /// `TakeFocus` (`FocusManager.ChangeFocus(this)`): the caret shows, the background fades to its focused colour.
    pub fn take_focus(&mut self, tree: &mut Tree) {
        if self.focused {
            return;
        }
        self.focused = true;
        // framework: `bindInput` on focus (a held-back empty preedit from a previous focus must not cancel later)
        self.ime_translator.reset_ime();
        // lazer: OsuTextBox.OnFocus (DrawBorder boxes only; FocusedTextBox resets it to 0 and never sets one)
        if self.border_colour.is_some() {
            tree.set_border_thickness(self.root, 3.0);
        }
        self.on_focus_background(tree);
        self.update_caret_visibility(tree);
    }

    /// `KillFocus`
    pub fn kill_focus(&mut self, tree: &mut Tree) {
        // lazer: OsuTextBox.OnFocusLost
        if self.border_colour.is_some() {
            tree.set_border_thickness(self.root, 0.0);
        }
        if !self.focused {
            return;
        }
        self.focused = false;
        // framework: `TextBox.OnFocusLost` finalizes the composition (not a user event) and unbinds text input
        self.ime_translator.reset_ime();
        self.edit.finalize_ime_composition(false);
        self.apply_effects(tree, &mut DiscardReporter);
        // BasicTextBox.OnFocusLost
        if self.bg_focused != self.bg_unfocused {
            tree.clear_transforms(self.background, None);
            tree.set_colour(self.background, col(self.bg_focused));
            tree.apply_op(self.background, Op::FadeColour { colour: col(self.bg_unfocused), duration: 200.0, easing: Easing::OutExpo });
        }
        self.update_caret_visibility(tree);
    }

    /// BasicTextBox.OnFocus
    fn on_focus_background(&mut self, tree: &mut Tree) {
        if self.bg_focused != self.bg_unfocused {
            tree.clear_transforms(self.background, None);
            tree.set_colour(self.background, col(self.bg_unfocused));
            tree.apply_op(self.background, Op::FadeColour { colour: col(self.bg_focused), duration: 200.0, easing: Easing::Out });
        }
    }

    /// lazer: TextBox.updateCaretVisibility (`isActive` is true: the window has focus)
    fn update_caret_visibility(&mut self, tree: &mut Tree) {
        // importantly, the caret stays visible when there is a selection
        let visible = self.focused;
        if self.caret_visible != visible {
            self.caret_visible = visible;
            if visible {
                // Drawable.Show: `this.FadeIn()`
                self.caret_hide_at = None;
                tree.apply_op(self.caret, Op::FadeIn { duration: 0.0, easing: Easing::None });
            } else {
                tree.apply_op(self.caret, Op::FadeOut { duration: 200.0, easing: Easing::None });
                self.caret_hide_at = Some(self.now + 200.0);
            }
            self.layout_dirty = true;
        }
    }

    /// lazer: TextBox `SelectAll` (public; it needs the focus and plays no sample)
    pub fn select_all(&mut self) -> bool {
        if !self.focused {
            return false;
        }
        self.edit.select_all();
        self.layout_dirty = true;
        true
    }

    /// `TextBox.handleTextInput` for text typed while focused. Returns whether the text changed.
    pub fn insert(&mut self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) -> bool {
        if !self.focused || s.is_empty() {
            return false;
        }
        let before = self.text.clone();
        self.edit.on_text_input(s);
        self.apply_effects(tree, to);
        self.text != before
    }

    /// One platform IME event (`ImeEvent`) for this box: translated to framework updates (`TextInputSource`) and applied.
    /// Returns whether the box has the focus (the only time IME events can arrive for it).
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) -> bool {
        if !self.focused {
            return false;
        }
        for update in self.ime_translator.push(event.clone()) {
            self.ime_update(tree, &update, to);
        }
        true
    }

    /// One framework IME update for this box. `Disabled` cancels a composition that is still marked active (winit ends
    /// some compositions with `Disabled` alone; a commit or empty preedit has already cleared it by then).
    pub fn ime_update(&mut self, tree: &mut Tree, update: &ImeUpdate, to: &mut dyn Reporter) {
        if !self.focused {
            return;
        }
        match update {
            ImeUpdate::Composition { text, selection_start, selection_length } => {
                self.edit.handle_ime_composition(text, *selection_start, *selection_length);
            }
            ImeUpdate::Result(text) => {
                self.edit.handle_ime_result(text);
            }
            ImeUpdate::Disabled => {
                self.edit.cancel_ime_composition();
            }
            ImeUpdate::Enabled => {}
        }
        self.apply_effects(tree, to);
    }

    /// Whether an IME composition is active in this box (`TextBox.ImeCompositionActive`).
    pub fn ime_composition_active(&self) -> bool {
        self.focused && self.edit.ime_composition_active()
    }

    /// framework: `TextBox.updateImeWindowPosition`: the screen-space rectangle (logical position and size) the IME
    /// candidate window should sit at — the composition range while composing, else the selection range. `None` while
    /// the box has no focus (text input is not bound then).
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        if !self.focused {
            return None;
        }
        let (start, end) = if self.edit.ime_composition_len() > 0 {
            (self.edit.ime_composition_start(), self.edit.ime_composition_start() + self.edit.ime_composition_len())
        } else {
            (self.edit.selection_left(), self.edit.selection_right())
        };
        let flow_x = tree.draw_position(self.flow).x;
        let pos_at = |index: usize| -> f32 {
            if index > 0 {
                if index < self.chars.len() {
                    return tree.draw_position(self.chars[index]).x + flow_x;
                }
                let d = self.chars[index - 1];
                return tree.draw_position(d).x + tree.draw_size(d).x + flow_x;
            }
            0.0
        };
        let draw_width = tree.draw_size(self.root).x;
        let draw_height = tree.draw_size(self.root).y;
        let (mut start_x, mut end_x) = (
            pos_at(start) - self.text_container_pos_x + self.left_right_padding,
            pos_at(end) - self.text_container_pos_x + self.left_right_padding,
        );
        if self.left_right_padding <= draw_width - self.left_right_padding {
            start_x = start_x.clamp(self.left_right_padding, draw_width - self.left_right_padding);
            end_x = end_x.clamp(self.left_right_padding, draw_width - self.left_right_padding);
        } else {
            // DrawWidth is probably zero/invalid; the framework's sane fallback
            start_x = 0.0;
            end_x = 0.0;
        }
        let pos = tree.to_screen_space(self.root, v2(start_x, 0.0));
        Some((pos, v2(end_x - start_x, draw_height)))
    }

    /// A key that makes a `PlatformAction` while the box has the focus (`TextBox.OnPressed`). Returns `(handled, text changed)`.
    pub fn edit_key(&mut self, tree: &mut Tree, key: EditKey, mods: KeyMods, to: &mut dyn Reporter) -> (bool, bool) {
        if !self.focused {
            return (false, false);
        }
        let before = self.text.clone();
        let handled = self.edit.on_key(key, mods);
        self.apply_effects(tree, to);
        (handled, self.text != before)
    }

    /// framework: `TextBox.getCharacterClosestTo`: how many characters end (at their centre) at or before the pointer's x.
    /// Compared in screen space (the characters' top-edge centres), which for this single-line horizontal flow is the same
    /// answer the flow-space conversion gives.
    pub fn character_index_at(&self, tree: &Tree, screen_pos: Vec2) -> usize {
        let mut i = 0;
        for &ch in &self.chars {
            let q = tree.screen_space_draw_quad(ch);
            let centre_x = (q.tl.x + q.tr.x) / 2.0;
            if centre_x > screen_pos.x {
                break;
            }
            i += 1;
        }
        i
    }

    /// framework: `TextBox.OnMouseDown` (the pointer, in screen space; `shift` extends the selection).
    /// Returns whether the event is handled.
    pub fn mouse_down(&mut self, tree: &mut Tree, screen_pos: Vec2, shift: bool, now: f64, to: &mut dyn Reporter) -> bool {
        let index = self.character_index_at(tree, screen_pos);
        let handled = self.edit.on_mouse_down(index, shift, now);
        self.apply_effects(tree, to);
        handled
    }

    /// framework: `TextBox.OnDragStart`: with the focus the drag always selects in this box; without it, only a mostly
    /// horizontal drag does (`|down - current| x` grows faster than `y`).
    pub fn drag_start(&mut self, down_pos: Vec2, screen_pos: Vec2) -> bool {
        self.edit.drag_started();
        if self.focused {
            return true;
        }
        let d = down_pos - screen_pos;
        d.x.abs() > d.y.abs()
    }

    /// framework: `TextBox.OnDrag` (the pointer, in screen space).
    pub fn drag(&mut self, tree: &mut Tree, screen_pos: Vec2, to: &mut dyn Reporter) {
        if self.edit.is_empty() {
            return;
        }
        let index = self.character_index_at(tree, screen_pos);
        self.edit.on_drag(index);
        self.apply_effects(tree, to);
    }

    /// framework: `TextBox.OnDoubleClick` (the pointer, in screen space): selects the word under it.
    pub fn double_click(&mut self, tree: &mut Tree, screen_pos: Vec2, now: f64, to: &mut dyn Reporter) -> bool {
        let index = self.character_index_at(tree, screen_pos);
        let handled = self.edit.on_double_click(index, now);
        self.apply_effects(tree, to);
        handled
    }

    /// framework: `TextBox.OnMouseUp`: forgets the double-click word and the triple-click.
    pub fn mouse_up(&mut self) {
        self.edit.on_mouse_up();
    }

    /// `TextBox.Commit` (Enter): `OnTextCommitted` and `OnCommit`; the focus stays with the caller (`ReleaseFocusOnCommit`).
    pub fn commit(&mut self, tree: &mut Tree, to: &mut dyn Reporter) {
        self.edit.commit();
        self.apply_effects(tree, to);
        self.commits += 1;
    }

    /// `Text = value`: replaces the text, the characters appear at once. Returns whether it changed.
    pub fn set_text(&mut self, tree: &mut Tree, s: &str, to: &mut dyn Reporter) -> bool {
        if self.text == s {
            return false;
        }
        self.edit.set_text(s);
        self.apply_effects(tree, to);
        true
    }

    /// `NotifyInputError` from outside (`OutlinedNumberBox`: a number that is not an `int`).
    pub fn notify_input_error(&mut self, tree: &mut Tree, to: &mut dyn Reporter) {
        self.edit.notify_input_error();
        self.apply_effects(tree, to);
    }

    /// Plays a sample of the box as `PlayFeedbackSample` does (used by owners that react to a key themselves).
    pub fn feedback(&mut self, kind: Feedback, to: &mut dyn Reporter) {
        self.play_feedback(kind, 0.0, to);
    }

    /// Replaces the placeholder's text (`PlaceholderText = ...`).
    pub fn set_placeholder(&mut self, tree: &mut Tree, s: &str) {
        if self.placeholder_text != s {
            self.placeholder_text = s.to_string();
            tree.set_text(self.placeholder, s);
        }
    }

    /// Everything the edit queued, applied to the nodes in order.
    fn apply_effects(&mut self, tree: &mut Tree, to: &mut dyn Reporter) {
        for e in self.edit.take_effects() {
            match e {
                Effect::Insert { index, ch, instant, composition } => self.add_character(tree, index, ch, instant, composition),
                Effect::CompositionFinalized { index, count } => {
                    // framework: `onImeResult`: `d.FadeTo(1, 200, Easing.Out)` for every composition drawable
                    for &ch in self.chars.iter().skip(index).take(count) {
                        tree.apply_op(ch, Op::FadeColour { colour: col(Color4::WHITE), duration: 200.0, easing: Easing::Out });
                    }
                }
                Effect::Remove { index, chars, instant } => self.remove_characters(tree, index, &chars, instant),
                Effect::TextChanged => {
                    self.text = self.edit.text();
                    self.changes.push(self.text.clone());
                }
                Effect::Feedback { kind, fraction } => self.play_feedback(kind, fraction, to),
                Effect::InputError => {
                    // BasicTextBox.NotifyInputError: `background.FlashColour(Color4.Red, 200)`
                    tree.apply_op(self.background, Op::FlashColour { colour: col(Color4::new(1.0, 0.0, 0.0, 1.0)), duration: 200.0, easing: Easing::None });
                }
                Effect::Committed { .. } => {
                    // BasicTextBox.OnTextCommitted (`ReleaseFocusOnCommit` is true: the unfocused colour)
                    tree.set_colour(self.background, col(self.bg_unfocused));
                    tree.clear_transforms(self.background, None);
                    tree.apply_op(self.background, Op::FlashColour { colour: col(self.cfg_commit_colour), duration: 400.0, easing: Easing::None });
                }
                Effect::Layout => self.layout_dirty = true,
            }
        }
        self.text = self.edit.text();
    }

    /// lazer: TextBox.AddCharacterToFlow + `Show` (a `FallingDownContainer`); a composition character also gets the
    /// creation-time `Alpha = 0.6` (here: the Show fade targets 0.6-alpha white instead of white).
    fn add_character(&mut self, tree: &mut Tree, index: usize, c: char, instant: bool, composition: bool) {
        // remove all characters to the right, give them the depth that makes room, add the new one, then add them back: the flow orders its
        // children by child id, so this is what puts the new character in the middle
        let right: Vec<NodeId> = self.chars[index..].to_vec();
        for &c in &right {
            tree.detach(c);
        }
        for (k, &c) in right.iter().enumerate() {
            tree.set_detached_depth(c, -((index + k + 1) as f32));
        }
        let ch = tree.add_with_depth(self.flow, Kind::Container, -(index as f32));
        tree.set_type_name(ch, "FallingDownContainer");
        tree.set_auto_size_axes(ch, Axes::BOTH);
        let _ = text(tree, ch, &c.to_string(), self.cfg_font.clone());
        // FallingDownContainer.Show: `this.FadeColour(col.Opacity(0)).FadeColour(col, caret_move_time * 2, Easing.Out)`
        let s = tree.delay(ch, 0.0);
        tree.seq_append_op(s, Op::FadeColour { colour: col(Color4::new(1.0, 1.0, 1.0, 0.0)), duration: 0.0, easing: Easing::None });
        let shown = if composition { Color4::new(1.0, 1.0, 1.0, 0.6) } else { Color4::WHITE };
        tree.seq_append_op(s, Op::FadeColour { colour: col(shown), duration: CARET_MOVE_TIME * 2.0, easing: Easing::Out });
        if instant {
            // `d => d.FinishTransforms()`
            tree.finish_transforms(ch, None);
        }
        for &c in &right {
            tree.attach(self.flow, c);
        }
        self.chars.insert(index, ch);
    }

    /// lazer: TextBox.removeCharacters: each character leaves the flow for the text container, falls and expires.
    fn remove_characters(&mut self, tree: &mut Tree, index: usize, removed: &[char], instant: bool) {
        let count = removed.len();
        let flow_pos = tree.draw_position(self.flow);
        let nodes: Vec<NodeId> = self.chars.drain(index..index + count).collect();
        // positions first: taking a character out lays the flow out again
        let places: Vec<(f32, f32)> = nodes.iter().map(|n| (tree.draw_position(*n).x + flow_pos.x, tree.draw_size(*n).y)).collect();
        for (k, ch) in nodes.into_iter().enumerate() {
            tree.remove(ch);
            if instant {
                continue;
            }
            let (x, height) = places[k];
            let ghost = tree.add_with_depth(self.text_container, Kind::Container, -((index + k) as f32));
            tree.set_type_name(ghost, "FallingDownContainer");
            tree.set_auto_size_axes(ghost, Axes::BOTH);
            let _ = text(tree, ghost, &removed[k].to_string(), self.cfg_font.clone());
            tree.set_position(ghost, v2(x, flow_pos.y));
            // FallingDownContainer.Hide: `this.FadeOut(200); this.MoveToY(DrawSize.Y, 200, Easing.InQuad)`, then `Expire()`
            tree.apply_op(ghost, Op::FadeOut { duration: 200.0, easing: Easing::None });
            tree.apply_op(ghost, Op::MoveToY { y: height, duration: 200.0, easing: Easing::InQuad });
            tree.expire(ghost, false);
        }
        // reorder the depth of the characters after the removal
        for (i, &c) in self.chars.iter().enumerate().skip(index) {
            tree.change_child_depth(c, -(i as f32));
        }
    }

    /// lazer: OsuTextBox.PlayFeedbackSample (`Schedule`d, with the 15 ms guard and a pitch of `0.98 + RNG.NextDouble(0.04)`)
    fn play_feedback(&mut self, kind: Feedback, fraction: f64, to: &mut dyn Reporter) {
        play_feedback_sample(kind, fraction, self.now, &mut self.sample_last_playback, to);
    }

    /// `Update`: the caret's beat. `now` is the frame's time.
    pub fn update(&mut self, tree: &mut Tree, now: f64) {
        self.sync_input_props(tree);
        self.now = now;
        // OsuCaret.CaretBeatSyncedContainer.OnNewBeat (`MinimumBeatLength = 300`: the control point's 1000 ms qualifies).
        // The beat container is reached only while the caret is present (focused, or fading out after focus
        // loss): a beat inside the fade-out still flashes, then its fade freezes where the caret hid.
        let caret_alpha = tree.node(self.caret).alpha;
        // becoming reached again mid-beat reapplies that beat's envelope (BeatSyncedContainer from the clock)
        if now > 0.0 && self.focused && self.beat_frozen {
            self.beat_frozen = false;
            let k = (now / BEAT_LENGTH).floor() as i64;
            if k > 0 {
                self.last_beat = k;
                if !self.beat_has_selection {
                    let s = tree.delay(self.beat, k as f64 * BEAT_LENGTH - now);
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.7, duration: 0.0, easing: Easing::None });
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.4, duration: BEAT_LENGTH, easing: Easing::InOutSine });
                }
            }
        }
        if now > 0.0 && (self.focused || caret_alpha > 0.0001) {
            let k = (now / BEAT_LENGTH).floor() as i64;
            if k > self.last_beat {
                // a beat at or after the caret's fade-out end does not fire (the caret is gone by then); it
                // stays pending and fires (as its past envelope) when the box is reached again
                let beat_time = k as f64 * BEAT_LENGTH;
                let allowed = self.focused || self.caret_hide_at.is_some_and(|h| beat_time < h);
                if allowed {
                    self.last_beat = k;
                }
                if allowed && !self.beat_has_selection {
                    let delay = k as f64 * BEAT_LENGTH - now;
                    let s = tree.delay(self.beat, delay);
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.7, duration: 0.0, easing: Easing::None });
                    tree.seq_append_op(s, Op::FadeTo { alpha: 0.4, duration: BEAT_LENGTH, easing: Easing::InOutSine });
                }
            }
        } else if caret_alpha <= 0.0001 && !self.beat_frozen {
            // the caret is hidden: the framework no longer reaches the beat container, freezing its fade
            tree.clear_transforms(self.beat, None);
            self.beat_frozen = true;
        }
    }

    /// `UpdateAfterChildren`: `updateCursorAndLayout` once the characters are laid out.
    pub fn update_after_children(&mut self, tree: &mut Tree) {
        let widths = (tree.draw_size(self.root).x, tree.draw_size(self.flow).x);
        if !self.layout_dirty && widths == self.last_layout_widths {
            return;
        }
        self.layout_dirty = false;
        self.last_layout_widths = widths;
        let count = self.chars.len();
        let flow_x = tree.draw_position(self.flow).x;
        let pos_at = |tree: &Tree, chars: &[NodeId], index: usize| -> f32 {
            if index > 0 {
                if index < chars.len() {
                    return tree.draw_position(chars[index]).x + flow_x;
                }
                let d = chars[index - 1];
                return tree.draw_position(d).x + tree.draw_size(d).x + flow_x;
            }
            0.0
        };
        let left = self.edit.selection_left();
        let cursor_pos = if count > 0 { pos_at(tree, &self.chars, left) } else { 0.0 };
        let cursor_pos_end = pos_at(tree, &self.chars, self.edit.selection_end());
        let selection_width = self.edit.has_selection().then(|| pos_at(tree, &self.chars, self.edit.selection_right()) - cursor_pos);
        let draw_width = tree.draw_size(self.root).x;
        let rel = (cursor_pos_end - self.text_container_pos_x) / (draw_width - 2.0 * self.left_right_padding);
        if !(0.1..=0.9).contains(&rel) {
            self.text_container_pos_x = cursor_pos_end - draw_width / 2.0 + self.left_right_padding * 2.0;
        }
        let flow_w = tree.draw_size(self.flow).x;
        self.text_container_pos_x = self.text_container_pos_x.clamp(0.0, (flow_w - draw_width + self.left_right_padding * 2.0).max(0.0));
        let x = self.left_right_padding - self.text_container_pos_x;
        if (tree.node(self.text_container).position.x - x).abs() > f32::EPSILON {
            tree.apply_op(self.text_container, Op::MoveToX { x, duration: 300.0, easing: Easing::OutExpo });
        }
        if self.caret_visible {
            self.display_at(tree, cursor_pos, selection_width);
        }
        if self.text_at_last_layout == 0 || count == 0 {
            if count == 0 {
                // Placeholder.Show
                if self.placeholder_tween {
                    tree.apply_op(self.placeholder, Op::MoveToY { y: 0.0, duration: 250.0, easing: Easing::OutQuint });
                    tree.apply_op(self.placeholder, Op::FadeIn { duration: 250.0, easing: Easing::OutQuint });
                } else {
                    tree.apply_op(self.placeholder, Op::FadeIn { duration: 0.0, easing: Easing::None });
                }
            } else if self.placeholder_tween {
                // Placeholder.Hide
                tree.apply_op(self.placeholder, Op::MoveToY { y: 3.0, duration: 250.0, easing: Easing::OutQuint });
                tree.apply_op(self.placeholder, Op::FadeOut { duration: 250.0, easing: Easing::OutQuint });
            } else {
                tree.apply_op(self.placeholder, Op::FadeOut { duration: 0.0, easing: Easing::None });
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
                tree.apply_op(self.caret, Op::FadeColour { colour: col(self.cfg_selection_colour), duration: 200.0, easing: Easing::Out });
            }
            None => {
                tree.apply_op(self.caret, Op::MoveTo { position: v2(x - CARET_WIDTH / 2.0, 0.0), duration: 60.0, easing: Easing::Out });
                tree.apply_op(self.caret, Op::ResizeWidthTo { width: CARET_WIDTH, duration: CARET_MOVE_TIME, easing: Easing::Out });
                tree.apply_op(self.caret, Op::FadeColour { colour: col(Color4::WHITE), duration: 200.0, easing: Easing::Out });
            }
        }
    }
}

/// Registers the box's mouse handling (`TextBox.OnMouseDown` / `OnDragStart` / `OnDrag` / `OnDoubleClick` / `OnMouseUp`) on
/// `node`, serving the view in `view`. The node must already take positional input (`set_input` with
/// `handle_positional_input`); this replaces any handler the node had, so call it where the node has none, or extend the
/// existing handler with the same match arms instead.
pub fn install_mouse_handler(input: &mut InputManager, node: NodeId, view: Rc<RefCell<TextBoxView>>) {
    input.set_handler(
        node,
        Box::new(move |tree, ctx, ev| {
            let mut view = view.borrow_mut();
            match &ev.kind {
                // framework: `TextBox.OnClick` returns `!ReadOnly`: handling the click is also what lets the input manager
                // fire a following `DoubleClick` at this box
                EventKind::Click { button: MouseButton::Left, .. } => true,
                // framework: `MouseDownEvent` (ShiftPressed is in the event's keyboard state)
                EventKind::MouseDown { button: MouseButton::Left, .. } => {
                    let shift = ev.keys.iter().any(|k| *k == Key::LSHIFT || *k == Key::RSHIFT);
                    view.mouse_down(tree, ev.mouse_position, shift, ev.time, ctx)
                }
                EventKind::DragStart { button: MouseButton::Left, down_position } => {
                    let down = down_position.unwrap_or(ev.mouse_position);
                    view.drag_start(down, ev.mouse_position)
                }
                EventKind::Drag { button: MouseButton::Left, .. } => {
                    view.drag(tree, ev.mouse_position, ctx);
                    true
                }
                EventKind::DoubleClick { button: MouseButton::Left, .. } => view.double_click(tree, ev.mouse_position, ev.time, ctx),
                EventKind::MouseUp { button: MouseButton::Left, .. } => {
                    view.mouse_up();
                    false
                }
                // framework: `TextBox.OnFocus`/`OnFocusLost` (the focus loss finalizes a composition, not a user event)
                EventKind::Focus { .. } => {
                    view.take_focus(tree);
                    false
                }
                EventKind::FocusLost { .. } => {
                    view.kill_focus(tree);
                    false
                }
                // framework: the IME callbacks reach the bound box directly (`handleImeComposition`/`handleImeResult`)
                EventKind::ImeComposition { text, selection_start, selection_length } => {
                    view.ime_update(tree, &ImeUpdate::Composition { text: text.clone(), selection_start: *selection_start, selection_length: *selection_length }, ctx);
                    true
                }
                EventKind::ImeResult { text } => {
                    view.ime_update(tree, &ImeUpdate::Result(text.clone()), ctx);
                    true
                }
                _ => false,
            }
        }),
    );
}
