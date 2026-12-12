//! The editing behaviour of osu-framework's `TextBox` (caret, selection, deletion, clipboard, word jumps, the length limit, the input
//! filter) and the sounds of `OsuTextBox`, without any drawing: the views (the mod search box, the settings' number box) apply the
//! `Effect`s it queues to their own nodes.
//!
//! lazer: osu.Framework/Graphics/UserInterface/TextBox.cs (`OnPressed`, `moveSelection`, `MoveCursorBy`, `ExpandSelectionBy`, `DeleteBy`,
//! `removeCharacters`, `insertString`, `findNextWord`, `Commit`), osu.Framework/Platform/GameHost.cs (`PlatformKeyBindings`, the Windows
//! bindings of `PlatformAction`); lazer: osu.Game/Graphics/UserInterface/OsuTextBox.cs (`OnUserTextAdded`, `OnUserTextRemoved`,
//! `NotifyInputError`, `OnTextCommitted`, `OnCaretMoved`, `OnTextSelectionChanged`, `OnTextDeselected`, `FeedbackSampleType`).
//!
//! The mouse is ported too (`OnMouseDown`, `OnDragStart`, `OnDrag`, `OnDoubleClick`, `OnMouseUp`, `findSeparatorIndex`): a click
//! places the caret at the character index the view resolved the pointer to (`getCharacterClosestTo`), Shift-click extends the
//! selection, dragging selects (a word at a time after a double-click), a double-click selects the word and a third click
//! within `DoubleClickTime` selects all.
//!
//! The IME composition is ported too (`handleImeComposition`, `handleImeResult`, `onImeComposition`, `onImeResult`,
//! `FinalizeImeComposition`, `CancelImeComposition`, `sanitizeComposition`, `matchBeginningEnd`): the composition text sits in
//! the text at `ime_composition_start` with the IME's selection as the selection, common editing actions are swallowed while
//! it is active, and the mouse handlers finalize it first. lazer: `OsuTextBox.OnImeComposition`/`OnImeResult` (the sounds).

use crate::clipboard;

/// framework: `PlatformAction` (the ones a `TextBox` handles)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PlatformAction {
    Cut,
    Copy,
    Paste,
    SelectAll,
    MoveBackwardChar,
    MoveForwardChar,
    MoveBackwardWord,
    MoveForwardWord,
    MoveBackwardLine,
    MoveForwardLine,
    DeleteBackwardChar,
    DeleteForwardChar,
    DeleteBackwardWord,
    DeleteForwardWord,
    SelectBackwardChar,
    SelectForwardChar,
    SelectBackwardWord,
    SelectForwardWord,
    SelectBackwardLine,
    SelectForwardLine,
}

/// The keys that make a `PlatformAction` (`osuTK.Input.Key` names).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum EditKey {
    Left,
    Right,
    Home,
    End,
    BackSpace,
    Delete,
    Insert,
    A,
    C,
    V,
    X,
}

impl EditKey {
    /// The key called `name` in a script (`"Left"`, `"Home"`, `"BackSpace"`, ...).
    pub fn parse(name: &str) -> Option<EditKey> {
        Some(match name {
            "Left" => EditKey::Left,
            "Right" => EditKey::Right,
            "Home" => EditKey::Home,
            "End" => EditKey::End,
            "BackSpace" => EditKey::BackSpace,
            "Delete" => EditKey::Delete,
            "Insert" => EditKey::Insert,
            "A" => EditKey::A,
            "C" => EditKey::C,
            "V" => EditKey::V,
            "X" => EditKey::X,
            _ => return None,
        })
    }
}

/// The modifier keys held with a key press.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct KeyMods {
    pub shift: bool,
    pub ctrl: bool,
    pub alt: bool,
}

/// framework: `GameHost.PlatformKeyBindings` (Windows and Linux), matched with `KeyCombinationMatchingMode.Modifiers`: the modifiers held are
/// exactly the binding's.
pub fn platform_action(key: EditKey, mods: KeyMods) -> Option<PlatformAction> {
    use EditKey::*;
    use PlatformAction as P;
    if mods.alt {
        return None;
    }
    let (s, c) = (mods.shift, mods.ctrl);
    Some(match (key, c, s) {
        (X, true, false) => P::Cut,
        (C, true, false) => P::Copy,
        (V, true, false) => P::Paste,
        (Delete, false, true) => P::Cut,
        (Insert, true, false) => P::Copy,
        (Insert, false, true) => P::Paste,
        (A, true, false) => P::SelectAll,
        (Left, false, false) => P::MoveBackwardChar,
        (Right, false, false) => P::MoveForwardChar,
        (BackSpace, false, false) => P::DeleteBackwardChar,
        (Delete, false, false) => P::DeleteForwardChar,
        (Left, false, true) => P::SelectBackwardChar,
        (Right, false, true) => P::SelectForwardChar,
        (BackSpace, false, true) => P::DeleteBackwardChar,
        (Left, true, false) => P::MoveBackwardWord,
        (Right, true, false) => P::MoveForwardWord,
        (BackSpace, true, false) => P::DeleteBackwardWord,
        (Delete, true, false) => P::DeleteForwardWord,
        (Left, true, true) => P::SelectBackwardWord,
        (Right, true, true) => P::SelectForwardWord,
        (Home, false, false) => P::MoveBackwardLine,
        (End, false, false) => P::MoveForwardLine,
        (Home, false, true) => P::SelectBackwardLine,
        (End, false, true) => P::SelectForwardLine,
        _ => return None,
    })
}

/// lazer: `OsuTextBox.FeedbackSampleType`
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feedback {
    TextAdd,
    TextAddCaps,
    TextRemove,
    TextConfirm,
    TextInvalid,
    CaretMove,
    SelectCharacter,
    SelectWord,
    SelectAll,
    Deselect,
}

impl Feedback {
    /// The samples `OsuTextBox.load` maps the type to (`Keyboard/...`); the first type has four, the framework picks one at random.
    pub fn sample_names(self) -> &'static [&'static str] {
        match self {
            Feedback::TextAdd => &["Keyboard/key-press-1", "Keyboard/key-press-2", "Keyboard/key-press-3", "Keyboard/key-press-4"],
            Feedback::TextAddCaps => &["Keyboard/key-caps"],
            Feedback::TextRemove => &["Keyboard/key-delete"],
            Feedback::TextConfirm => &["Keyboard/key-confirm"],
            Feedback::TextInvalid => &["Keyboard/key-invalid"],
            Feedback::CaretMove => &["Keyboard/key-movement"],
            Feedback::SelectCharacter => &["Keyboard/select-char"],
            Feedback::SelectWord => &["Keyboard/select-word"],
            Feedback::SelectAll => &["Keyboard/select-all"],
            Feedback::Deselect => &["Keyboard/deselect"],
        }
    }
}

/// What a view does after an edit, in order.
#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    /// a character was added at `index` (`AddCharacterToFlow`, then `Show`); `instant`: `FinishTransforms` follows (`Text = ...`);
    /// `composition`: an IME composition character (its drawable's `Alpha` is set to 0.6 on creation)
    Insert { index: usize, ch: char, instant: bool, composition: bool },
    /// `onImeResult`: the composition characters at `index..index + count` fade to full alpha (`FadeTo(1, 200, Easing.Out)`)
    CompositionFinalized { index: usize, count: usize },
    /// the characters `index..index + chars.len()` were removed (`removeCharacters`: they fall and expire; `instant`: `TextFlow.Clear()`)
    Remove { index: usize, chars: Vec<char>, instant: bool },
    /// `Current.Value = Text` (the end of a text change)
    TextChanged,
    /// a sample of `OsuTextBox.PlayFeedbackSample`; `fraction` is `SelectedText.Length / Math.Max(1, Text.Length)` at that time
    Feedback { kind: Feedback, fraction: f64 },
    /// `NotifyInputError`: the background flashes red (the sample is a `Feedback` effect)
    InputError,
    /// `OnTextCommitted`: the background flashes (the sample is a `Feedback` effect)
    Committed { text_changed: bool },
    /// `cursorAndLayout.Invalidate()`
    Layout,
}

/// What lazer's `TextBox.TextSelectionType` is
#[derive(Clone, Copy, PartialEq, Eq)]
enum SelectionType {
    Character,
    Word,
    All,
}

/// `CanAddCharacter` of the box
pub type CharFilter = fn(char, usize) -> bool;

fn any_char(_: char, _: usize) -> bool {
    true
}

/// lazer: `OutlinedNumberBox` (`TextInputType.Number`): an ASCII digit, or the minus sign at the start (`selectionLeft == 0`)
pub fn number_filter(c: char, selection_left: usize) -> bool {
    c.is_ascii_digit() || (selection_left == 0 && c == '-')
}

/// framework: `MouseButtonEventManager.DoubleClickTime` (the triple-click window of `TextBox.OnMouseDown` is the same)
pub const DOUBLE_CLICK_TIME: f64 = 250.0;

pub struct TextEdit {
    text: Vec<char>,
    selection_start: usize,
    selection_end: usize,
    /// framework: `TextBox.doubleClickWord` (the word a double-click selected, kept while the button is held)
    double_click_word: Option<(usize, usize)>,
    /// framework: `TextBox.lastDoubleClickTime`
    last_double_click_time: Option<f64>,
    /// framework: `TextBox.tripleClickOngoing`
    triple_click_ongoing: bool,
    /// framework: `TextBox.ignoreOngoingDragSelection` (set by typing, cleared by `OnDragStart`)
    ignore_ongoing_drag_selection: bool,
    /// framework: `TextBox.AllowClipboardExport` (false selects all on a double-click)
    allow_clipboard_export: bool,
    /// lazer: `OsuTextBox.LengthLimit = 1000`
    length_limit: usize,
    can_add: CharFilter,
    /// `Current.Disabled`
    pub disabled: bool,
    last_commit: String,
    /// lazer: `OsuTextBox.selectionStarted`
    selection_started: bool,
    effects: Vec<Effect>,
    /// `textChanging`
    text_changing: bool,
    /// framework: `TextBox.imeCompositionStart` (index of the first composition character)
    ime_composition_start: usize,
    /// framework: `TextBox.imeCompositionLength` (the count of `imeCompositionDrawables`)
    ime_composition_length: usize,
    /// framework: `TextInputSource.ImeActive` (the last composition event was non-empty)
    ime_source_active: bool,
}

impl Default for TextEdit {
    fn default() -> Self {
        Self::new()
    }
}

impl TextEdit {
    pub fn new() -> TextEdit {
        TextEdit {
            text: Vec::new(),
            selection_start: 0,
            selection_end: 0,
            double_click_word: None,
            last_double_click_time: None,
            triple_click_ongoing: false,
            ignore_ongoing_drag_selection: false,
            allow_clipboard_export: true,
            length_limit: 1000,
            can_add: any_char,
            disabled: false,
            last_commit: String::new(),
            selection_started: false,
            effects: Vec::new(),
            text_changing: false,
            ime_composition_start: 0,
            ime_composition_length: 0,
            ime_source_active: false,
        }
    }

    pub fn with_filter(mut self, f: CharFilter) -> TextEdit {
        self.can_add = f;
        self
    }

    pub fn with_length_limit(mut self, n: usize) -> TextEdit {
        self.length_limit = n;
        self
    }

    pub fn text(&self) -> String {
        self.text.iter().collect()
    }

    pub fn len(&self) -> usize {
        self.text.len()
    }

    pub fn is_empty(&self) -> bool {
        self.text.is_empty()
    }

    pub fn selection_start(&self) -> usize {
        self.selection_start
    }

    pub fn selection_end(&self) -> usize {
        self.selection_end
    }

    pub fn selection_left(&self) -> usize {
        self.selection_start.min(self.selection_end)
    }

    pub fn selection_right(&self) -> usize {
        self.selection_start.max(self.selection_end)
    }

    pub fn selection_length(&self) -> usize {
        self.selection_start.abs_diff(self.selection_end)
    }

    pub fn has_selection(&self) -> bool {
        self.selection_start != self.selection_end
    }

    /// framework: `TextBox.SelectedText`
    pub fn selected_text(&self) -> String {
        self.text[self.selection_left()..self.selection_right()].iter().collect()
    }

    /// The effects queued since the last call.
    pub fn take_effects(&mut self) -> Vec<Effect> {
        std::mem::take(&mut self.effects)
    }

    fn feedback(&mut self, kind: Feedback) {
        let fraction = self.selection_length() as f64 / self.text.len().max(1) as f64;
        self.effects.push(Effect::Feedback { kind, fraction });
    }

    fn invalidate(&mut self) {
        self.effects.push(Effect::Layout);
    }

    fn begin_text_change(&mut self) -> bool {
        if self.text_changing {
            return false;
        }
        self.text_changing = true;
        true
    }

    fn end_text_change(&mut self, started: bool) {
        if !started {
            return;
        }
        self.effects.push(Effect::TextChanged);
        self.text_changing = false;
    }

    /// framework: `TextBox.Text = value` (`setText`): replaces the text, the characters appear at once.
    pub fn set_text(&mut self, value: &str) {
        let began = self.begin_text_change();
        // framework: `setText` finalizes any active composition first (`IsLoaded` is always true here)
        self.finalize_ime_composition(false);
        if !self.text.is_empty() {
            let chars = std::mem::take(&mut self.text);
            // `TextFlow.Clear()`: the characters go without falling
            self.effects.push(Effect::Remove { index: 0, chars, instant: true });
        }
        self.selection_start = 0;
        self.selection_end = 0;
        self.insert_string_inner(value, true);
        self.end_text_change(began);
        self.invalidate();
    }

    /// framework: `TextBox.SelectAll` (the caller checks the focus): no sample.
    pub fn select_all(&mut self) {
        self.selection_start = 0;
        self.selection_end = self.text.len();
        self.invalidate();
    }

    /// `PlatformAction` with the keys of the host.
    pub fn on_key(&mut self, key: EditKey, mods: KeyMods) -> bool {
        match platform_action(key, mods) {
            Some(a) => self.on_pressed(a),
            None => false,
        }
    }

    /// framework: `PlatformActionExtensions.IsCommonTextEditingAction` (every action this box handles is one)
    fn is_common_text_editing_action(_action: PlatformAction) -> bool {
        true
    }

    /// framework: `TextBox.OnPressed` (the box has the focus). Returns whether the action was handled.
    pub fn on_pressed(&mut self, action: PlatformAction) -> bool {
        use PlatformAction::*;
        // framework: common editing actions are swallowed while a composition is active (the IME owns them)
        if Self::is_common_text_editing_action(action) && self.ime_composition_active() {
            return true;
        }
        let last = self.bounds();
        match action {
            Cut | Copy => {
                if self.has_selection() {
                    clipboard::set_clipboard_text(&self.selected_text());
                    if action == Cut {
                        self.delete_by(0);
                    }
                }
                true
            }
            Paste => {
                if let Some(t) = clipboard::clipboard_text() {
                    self.insert_string(&t);
                }
                true
            }
            SelectAll => {
                self.select_all();
                self.on_text_selection_changed(SelectionType::All, last);
                true
            }
            MoveBackwardChar => {
                let by = if self.has_selection() { self.selection_left() as i64 - self.selection_end as i64 } else { -1 };
                self.move_cursor_by(by);
                true
            }
            MoveForwardChar => {
                let by = if self.has_selection() { self.selection_right() as i64 - self.selection_end as i64 } else { 1 };
                self.move_cursor_by(by);
                true
            }
            MoveBackwardWord => {
                let by = if self.has_selection() { self.selection_left() as i64 - self.selection_end as i64 } else { self.backward_word_amount() };
                self.move_cursor_by(by);
                true
            }
            MoveForwardWord => {
                let by = if self.has_selection() { self.selection_right() as i64 - self.selection_end as i64 } else { self.forward_word_amount() };
                self.move_cursor_by(by);
                true
            }
            MoveBackwardLine => {
                self.move_cursor_by(-(self.text.len() as i64));
                true
            }
            MoveForwardLine => {
                self.move_cursor_by(self.text.len() as i64);
                true
            }
            DeleteBackwardChar => {
                self.delete_by(-1);
                true
            }
            DeleteForwardChar => {
                self.delete_by(1);
                true
            }
            DeleteBackwardWord => {
                let by = self.backward_word_amount();
                self.delete_by(by);
                true
            }
            DeleteForwardWord => {
                let by = self.forward_word_amount();
                self.delete_by(by);
                true
            }
            SelectBackwardChar => {
                self.expand_selection_by(-1);
                self.on_text_selection_changed(SelectionType::Character, last);
                true
            }
            SelectForwardChar => {
                self.expand_selection_by(1);
                self.on_text_selection_changed(SelectionType::Character, last);
                true
            }
            SelectBackwardWord => {
                let by = self.backward_word_amount();
                self.expand_selection_by(by);
                self.on_text_selection_changed(SelectionType::Word, last);
                true
            }
            SelectForwardWord => {
                let by = self.forward_word_amount();
                self.expand_selection_by(by);
                self.on_text_selection_changed(SelectionType::Word, last);
                true
            }
            SelectBackwardLine => {
                self.expand_selection_by(-(self.text.len() as i64));
                self.on_text_selection_changed(SelectionType::All, last);
                true
            }
            SelectForwardLine => {
                self.expand_selection_by(self.text.len() as i64);
                self.on_text_selection_changed(SelectionType::All, last);
                true
            }
        }
    }

    fn bounds(&self) -> (usize, usize) {
        (self.selection_start, self.selection_end)
    }

    /// framework: `TextBox.GetBackwardWordAmount`
    fn backward_word_amount(&self) -> i64 {
        find_next_word(&self.text, self.selection_end, -1) as i64 - self.selection_end as i64
    }

    /// framework: `TextBox.GetForwardWordAmount`
    fn forward_word_amount(&self) -> i64 {
        find_next_word(&self.text, self.selection_end, 1) as i64 - self.selection_end as i64
    }

    /// framework: `TextBox.MoveCursorBy`
    fn move_cursor_by(&mut self, amount: i64) {
        let last = self.bounds();
        self.selection_start = self.selection_end;
        self.invalidate();
        self.move_selection(amount, false);
        self.on_text_deselected(last);
    }

    /// framework: `TextBox.ExpandSelectionBy`
    fn expand_selection_by(&mut self, amount: i64) {
        self.move_selection(amount, true);
    }

    fn clamp_len(&self, v: i64) -> usize {
        v.clamp(0, self.text.len() as i64) as usize
    }

    /// framework: `TextBox.moveSelection`
    fn move_selection(&mut self, offset: i64, expand: bool) {
        // framework: the caret does not move while the IME is composing
        if self.ime_source_active {
            return;
        }
        let (old_start, old_end) = self.bounds();
        if expand {
            self.selection_end = self.clamp_len(self.selection_end as i64 + offset);
        } else if self.has_selection() && offset.abs() <= 1 {
            // "removing" a selection sets the new location without moving it
            let at = if offset > 0 { self.selection_right() } else { self.selection_left() };
            self.selection_end = at;
            self.selection_start = at;
        } else {
            let base = if offset > 0 { self.selection_right() } else { self.selection_left() };
            let at = self.clamp_len(base as i64 + offset);
            self.selection_end = at;
            self.selection_start = at;
        }
        if old_start != self.selection_start || old_end != self.selection_end {
            // lazer: OsuTextBox.OnCaretMoved
            if !expand {
                self.feedback(Feedback::CaretMove);
            }
            self.invalidate();
        }
    }

    /// framework: `TextBox.DeleteBy`
    fn delete_by(&mut self, amount: i64) {
        if self.selection_length() == 0 {
            self.selection_end = self.clamp_len(self.selection_start as i64 + amount);
        }
        if self.has_selection() {
            self.remove_selection();
            // lazer: OsuTextBox.OnUserTextRemoved
            self.feedback(Feedback::TextRemove);
        }
    }

    fn remove_selection(&mut self) -> Vec<char> {
        self.remove_characters(self.selection_length())
    }

    /// framework: `TextBox.removeCharacters`
    fn remove_characters(&mut self, number: usize) -> Vec<char> {
        if self.disabled || self.text.is_empty() {
            return Vec::new();
        }
        let right = self.selection_right();
        let remove_start = right.saturating_sub(number);
        let count = right - remove_start;
        if count == 0 {
            return Vec::new();
        }
        let began = self.begin_text_change();
        let removed: Vec<char> = self.text.drain(remove_start..remove_start + count).collect();
        self.effects.push(Effect::Remove { index: remove_start, chars: removed.clone(), instant: false });
        self.selection_start = remove_start;
        self.selection_end = remove_start;
        self.end_text_change(began);
        self.invalidate();
        removed
    }

    fn can_add_character(&self, c: char) -> bool {
        // framework: `canAddCharacter` (`CanAddCharacter`, and no control characters)
        !(c.is_control()) && (self.can_add)(c, self.selection_left())
    }

    /// framework: `TextBox.InsertString` (finalizes a composition first, then the private `insertString`)
    pub fn insert_string(&mut self, value: &str) {
        self.finalize_ime_composition(false);
        self.insert_string_inner(value, false);
    }

    fn insert_string_inner(&mut self, value: &str, instant: bool) {
        if value.is_empty() {
            return;
        }
        self.insert_chars_inner(&value.chars().collect::<Vec<_>>(), instant, false);
    }

    /// framework: `TextBox.insertString` with its drawable-creation callback (the composition inserts); returns how
    /// many characters were actually added.
    fn insert_chars_inner(&mut self, value: &[char], instant: bool, composition: bool) -> usize {
        if value.is_empty() {
            return 0;
        }
        if self.disabled {
            self.notify_input_error();
            return 0;
        }
        let began = self.begin_text_change();
        let mut added = 0;
        for &c in value {
            if !self.can_add_character(c) {
                self.notify_input_error();
                continue;
            }
            if self.has_selection() {
                self.remove_selection();
            }
            if self.text.len() + 1 > self.length_limit {
                self.notify_input_error();
                break;
            }
            let at = self.selection_left();
            self.text.insert(at, c);
            self.effects.push(Effect::Insert { index: at, ch: c, instant, composition });
            self.selection_start = at + 1;
            self.selection_end = at + 1;
            // framework: typing stops an ongoing drag selection (`insertString`)
            self.ignore_ongoing_drag_selection = true;
            self.invalidate();
            added += 1;
        }
        self.end_text_change(began);
        added
    }

    /// lazer: `OsuTextBox.NotifyInputError`
    pub fn notify_input_error(&mut self) {
        self.effects.push(Effect::InputError);
        self.feedback(Feedback::TextInvalid);
    }

    /// framework: `TextBox.handleTextInput`: typed text (`insertString`, then `OsuTextBox.OnUserTextAdded`).
    pub fn on_text_input(&mut self, s: &str) {
        self.insert_string_inner(s, false);
        if s.chars().any(|c| (self.can_add)(c, self.selection_left())) {
            let caps = s.chars().any(|c| c.is_uppercase());
            self.feedback(if caps { Feedback::TextAddCaps } else { Feedback::TextAdd });
        }
    }

    /// framework: `TextBox.Commit` (the focus handling is the view's)
    pub fn commit(&mut self) {
        // framework: `Commit` finalizes any active composition first
        self.finalize_ime_composition(false);
        let text = self.text();
        let is_new = text != self.last_commit;
        self.last_commit = text;
        // lazer: OsuTextBox.OnTextCommitted
        self.feedback(Feedback::TextConfirm);
        self.effects.push(Effect::Committed { text_changed: is_new });
    }

    /// framework: `TextBox.AllowClipboardExport`
    pub fn set_allow_clipboard_export(&mut self, v: bool) {
        self.allow_clipboard_export = v;
    }

    /// framework: `TextBox.OnMouseDown` with the character index `getCharacterClosestTo` resolved for the pointer.
    /// A third click within `DOUBLE_CLICK_TIME` of a double-click selects all; Shift extends the selection from its anchor;
    /// a plain click puts the caret at `index` and deselects. Returns whether the event is handled (lazers `true` for the
    /// triple-click and Shift cases, `false` for a plain click, so the click still reaches the focus handling).
    pub fn on_mouse_down(&mut self, index: usize, shift: bool, now: f64) -> bool {
        if self.disabled {
            // framework: `ReadOnly` (our `disabled` is the nearest state the views have)
            return true;
        }
        // framework: `OnMouseDown` finalizes the composition (a user event)
        self.finalize_ime_composition(true);
        let last = self.bounds();
        let last_length = self.selection_length();
        if self.last_double_click_time.is_some_and(|t| now - t < DOUBLE_CLICK_TIME) {
            self.last_double_click_time = None;
            self.select_all();
            self.on_text_selection_changed(SelectionType::All, last);
            self.triple_click_ongoing = true;
            return true;
        }
        if shift {
            self.selection_end = self.clamp_len(index as i64);
            self.invalidate();
            let delta = last_length.abs_diff(self.selection_length());
            self.on_text_selection_changed(if delta > 1 { SelectionType::Word } else { SelectionType::Character }, last);
            return true;
        }
        let at = self.clamp_len(index as i64);
        self.selection_start = at;
        self.selection_end = at;
        self.invalidate();
        self.on_text_deselected(last);
        false
    }

    /// framework: `TextBox.OnDragStart`'s flag reset (the handled answer needs the focus and the pointer, so it is the view's).
    pub fn drag_started(&mut self) {
        self.ignore_ongoing_drag_selection = false;
    }

    /// framework: `TextBox.OnDrag`: extend the selection to `index` — a word at a time while a double-click word is held,
    /// a character at a time otherwise. Typing during the drag, and a triple-click in progress, stop it.
    pub fn on_drag(&mut self, index: usize) {
        if self.disabled {
            return;
        }
        // framework: `OnDrag` finalizes the composition (a user event)
        self.finalize_ime_composition(true);
        if self.ignore_ongoing_drag_selection || self.triple_click_ongoing {
            return;
        }
        let last = self.bounds();
        let index = self.clamp_len(index as i64);
        if let Some(word) = self.double_click_word {
            if index > word.1 {
                self.selection_start = word.0;
                self.selection_end = find_separator_index(&self.text, index - 1, 1).unwrap_or(self.text.len());
            } else if index < word.0 {
                self.selection_start = word.1;
                self.selection_end = find_separator_index(&self.text, index, -1).map_or(0, |i| i + 1);
            } else {
                self.selection_start = word.0;
                self.selection_end = word.1;
            }
        } else {
            if self.text.is_empty() {
                return;
            }
            self.selection_end = index;
        }
        self.invalidate();
        self.on_text_selection_changed(if self.double_click_word.is_some() { SelectionType::Word } else { SelectionType::Character }, last);
    }

    /// framework: `TextBox.OnDoubleClick`: select the word (separator to separator, by letter-or-digit-ness) at `index`,
    /// or everything when clipboard export is not allowed, and remember it for the drag that may follow.
    pub fn on_double_click(&mut self, index: usize, now: f64) -> bool {
        self.last_double_click_time = Some(now);
        // framework: `OnDoubleClick` finalizes the composition (a user event)
        self.finalize_ime_composition(true);
        if self.text.is_empty() {
            return true;
        }
        let last = self.bounds();
        if self.allow_clipboard_export {
            let hover = index.min(self.text.len() - 1);
            let last_sep = find_separator_index(&self.text, hover, -1);
            let next_sep = find_separator_index(&self.text, hover, 1);
            self.selection_start = last_sep.map_or(0, |i| i + 1);
            self.selection_end = next_sep.unwrap_or(self.text.len());
        } else {
            self.selection_start = 0;
            self.selection_end = self.text.len();
        }
        self.double_click_word = Some((self.selection_start, self.selection_end));
        self.invalidate();
        self.on_text_selection_changed(SelectionType::Word, last);
        true
    }

    /// framework: `TextBox.OnMouseUp`
    pub fn on_mouse_up(&mut self) {
        self.double_click_word = None;
        self.triple_click_ongoing = false;
    }

    // ---- IME composition (framework: `TextBox` native text handling) ----

    /// framework: `TextBox.ImeCompositionActive`
    pub fn ime_composition_active(&self) -> bool {
        self.ime_source_active || self.ime_composition_length > 0
    }

    /// framework: `TextInputSource.ImeActive`
    pub fn ime_source_active(&self) -> bool {
        self.ime_source_active
    }

    /// framework: `TextInputSource.ResetIme`
    pub fn reset_ime(&mut self) {
        self.ime_source_active = false;
    }

    /// framework: `TextBox.imeCompositionStart`
    pub fn ime_composition_start(&self) -> usize {
        self.ime_composition_start
    }

    /// framework: `TextBox.imeCompositionLength`
    pub fn ime_composition_len(&self) -> usize {
        self.ime_composition_length
    }

    /// The composition text currently in the box (framework: `Text.Substring(imeCompositionStart, imeCompositionLength)`)
    pub fn ime_composition_text(&self) -> String {
        self.text[self.ime_composition_start..self.ime_composition_start + self.ime_composition_length].iter().collect()
    }

    /// framework: `TextBox.handleImeComposition` (a user event): `TriggerImeComposition` sets `ImeActive` from the text first.
    pub fn handle_ime_composition(&mut self, composition: &str, selection_start: usize, selection_length: usize) {
        self.ime_source_active = !composition.is_empty();
        self.on_ime_composition(composition, selection_start, selection_length, true);
    }

    /// framework: `TextBox.handleImeResult`: replaces the composition with the result, then finalizes it as successful.
    pub fn handle_ime_result(&mut self, result: &str) {
        // framework: `TriggerImeResult` clears `ImeActive`
        self.ime_source_active = false;
        self.on_ime_composition(result, result.chars().count(), 0, false);
        self.on_ime_result(true, true);
    }

    /// framework: `TextBox.FinalizeImeComposition`
    pub fn finalize_ime_composition(&mut self, user_event: bool) {
        if !self.ime_composition_active() {
            return;
        }
        // framework: `textInput.ResetIme()`, then the scheduled `onImeResult` runs at once
        self.ime_source_active = false;
        self.on_ime_result(user_event, false);
    }

    /// framework: `TextBox.CancelImeComposition` (removes the composition from the text)
    pub fn cancel_ime_composition(&mut self) {
        if !self.ime_composition_active() {
            return;
        }
        self.ime_source_active = false;
        self.on_ime_composition("", 0, 0, false);
    }

    /// framework: `TextBox.onImeComposition`
    fn on_ime_composition(&mut self, new_composition: &str, new_selection_start: usize, new_selection_length: usize, user_event: bool) {
        if self.disabled {
            // don't raise error if the composition text is empty (it can be generated indirectly, eg. an IME reset)
            if user_event && !new_composition.is_empty() {
                self.notify_input_error();
                // framework: reset the IME so it does not falsely report an active composition
                self.reset_ime();
            }
            return;
        }

        let old_start = self.selection_start;
        let old_end = self.selection_end;
        let mut new_composition: Vec<char> = new_composition.chars().collect();
        let mut new_selection_start = new_selection_start;
        let mut new_selection_length = new_selection_length;

        if self.ime_composition_length == 0 {
            // the start of a new composition
            self.ime_composition_start = self.selection_left();
            if new_composition.is_empty() {
                // an empty event when the IME first activates or changes mode: no selection is removed yet
                // (the framework only updates the IME window position here; the view recomputes it from the selection)
                self.invalidate();
                return;
            }
            if self.has_selection() {
                self.remove_selection();
            }
        }

        let began = self.begin_text_change();

        if self.sanitize_composition(&mut new_composition, &mut new_selection_start, &mut new_selection_length) {
            self.notify_input_error();
        }

        let old_composition: Vec<char> = self.text[self.ime_composition_start..self.ime_composition_start + self.ime_composition_length].to_vec();
        let (match_beginning, match_end) = match_beginning_end(&old_composition, &new_composition);

        // how many characters have been removed, starting from `matchBeginning`
        let remove_count = old_composition.len() - match_end - match_beginning;
        if remove_count > 0 {
            self.selection_start = self.ime_composition_start + match_beginning;
            self.selection_end = self.selection_start + remove_count;
            self.remove_selection();
            self.ime_composition_length -= remove_count;
        }

        // how many characters have been added, starting from `matchBeginning`
        let add_count = new_composition.len() - match_end - match_beginning;
        if add_count > 0 {
            let added: Vec<char> = new_composition[match_beginning..match_beginning + add_count].to_vec();
            // set up selection for `insertString`
            self.selection_start = self.ime_composition_start + match_beginning;
            self.selection_end = self.selection_start;
            let inserted = self.insert_chars_inner(&added, false, true);
            self.ime_composition_length += inserted;
        }

        // the selection the IME asked for (a hint to the user; not used in the compositing logic)
        self.selection_start = self.ime_composition_start + new_selection_start;
        self.selection_end = self.selection_start + new_selection_length;

        if user_event {
            let moved = old_start != self.selection_start || old_end != self.selection_end;
            self.on_ime_composition_sound(&new_composition.iter().collect::<String>(), remove_count, add_count, moved);
        }

        self.end_text_change(began);
        self.invalidate();
    }

    /// framework: `TextBox.onImeResult`
    fn on_ime_result(&mut self, user_event: bool, successful: bool) {
        if self.disabled && user_event {
            self.notify_input_error();
            // framework: no return here, so a composition is still finalized when the box was disabled
        }
        if self.ime_composition_length > 0 {
            self.effects.push(Effect::CompositionFinalized { index: self.ime_composition_start, count: self.ime_composition_length });
            // move the cursor to the end of the finalized composition
            self.selection_start = self.ime_composition_start + self.ime_composition_length;
            self.selection_end = self.selection_start;
            if user_event {
                // lazer: `OsuTextBox.OnImeResult` (both the successful and the premature branch play TextConfirm)
                let _ = successful;
                self.feedback(Feedback::TextConfirm);
            }
        }
        self.ime_composition_length = 0;
        self.invalidate();
    }

    /// framework: `TextBox.sanitizeComposition`
    fn sanitize_composition(&mut self, composition: &mut Vec<char>, selection_start: &mut usize, selection_length: &mut usize) -> bool {
        let mut sanitized = false;
        let mut index = 0;
        while index < composition.len() {
            if !self.can_add_character(composition[index]) {
                composition.remove(index);
                sanitized = true;
                if index < *selection_start {
                    *selection_start -= 1;
                } else if index < *selection_start + *selection_length {
                    *selection_length -= 1;
                }
                // do not advance: the next character moved into this index
            } else {
                index += 1;
            }
        }

        // trim the composition if it goes beyond the length limit
        let length_without_composition = self.text.len() - self.ime_composition_length;
        if length_without_composition + composition.len() > self.length_limit {
            // shortcut: `length_limit - length_without_composition` cannot go negative here (`LengthLimit` is at least
            // the text without composition in every box); saturating keeps a lowered limit from panicking.
            composition.truncate(self.length_limit.saturating_sub(length_without_composition));
            sanitized = true;
        }

        // keep the selection within bounds
        if *selection_start > composition.len() {
            *selection_start = composition.len();
            sanitized = true;
        }
        if *selection_start + *selection_length > composition.len() {
            *selection_length = composition.len() - *selection_start;
            sanitized = true;
        }
        sanitized
    }

    /// lazer: `OsuTextBox.OnImeComposition` (the sounds)
    fn on_ime_composition_sound(&mut self, new_composition: &str, removed: usize, added: usize, caret_moved: bool) {
        if new_composition.is_empty() {
            // 0 removed: nothing changed, no sample; otherwise the composition ended (backspace or cancel)
            if removed > 0 {
                self.feedback(Feedback::TextRemove);
            }
            return;
        }
        if added > 0 {
            self.feedback(Feedback::TextAdd);
        } else if removed > 0 {
            self.feedback(Feedback::TextRemove);
        } else if caret_moved {
            self.feedback(Feedback::CaretMove);
        }
    }

    /// framework: `TextBox.onTextSelectionChanged` with lazer's `OsuTextBox` sounds.
    fn on_text_selection_changed(&mut self, kind: SelectionType, last: (usize, usize)) {
        if last == self.bounds() {
            return;
        }
        if self.has_selection() {
            let sample = match kind {
                SelectionType::Character => Feedback::SelectCharacter,
                SelectionType::Word => {
                    if self.selection_started {
                        Feedback::SelectCharacter
                    } else {
                        Feedback::SelectWord
                    }
                }
                SelectionType::All => Feedback::SelectAll,
            };
            self.feedback(sample);
            self.selection_started = true;
        } else {
            self.on_text_deselected(last);
        }
    }

    /// framework: `TextBox.onTextDeselected` with lazer's `OsuTextBox.OnTextDeselected`
    fn on_text_deselected(&mut self, last: (usize, usize)) {
        if last == self.bounds() {
            return;
        }
        if last.0 != last.1 && self.selection_started {
            self.feedback(Feedback::Deselect);
            self.selection_started = false;
        }
    }
}

/// framework: `TextBox.matchBeginningEnd`: how many characters match from the beginning and from the end
/// (characters matched from the beginning will not match from the end).
fn match_beginning_end(a: &[char], b: &[char]) -> (usize, usize) {
    let min_length = a.len().min(b.len());
    let mut match_beginning = 0;
    for i in 0..min_length {
        if a[i] == b[i] {
            match_beginning = i + 1;
        } else {
            break;
        }
    }
    let mut match_end = 0;
    for i in 1..=(min_length - match_beginning) {
        if a[a.len() - i] == b[b.len() - i] {
            match_end = i;
        } else {
            break;
        }
    }
    (match_beginning, match_end)
}

/// framework: `TextBox.findSeparatorIndex`: from `pos` towards `direction`, the first character whose
/// letter-or-digit-ness differs from the one at `pos` (`None` past the end of the text).
/// shortcut: framework indexes by UTF-16 code unit; this model is char-indexed throughout, which differs only for
/// characters outside the BMP. Upgrade with a UTF-16 index mapping if such text ever needs exactness.
fn find_separator_index(text: &[char], pos: usize, direction: i64) -> Option<usize> {
    if pos >= text.len() {
        return None;
    }
    let is_letter_or_digit = text[pos].is_alphanumeric();
    let mut i = pos as i64;
    while (0..text.len() as i64).contains(&i) {
        if text[i as usize].is_alphanumeric() != is_letter_or_digit {
            return Some(i as usize);
        }
        i += direction;
    }
    None
}

/// framework: `TextBox.findNextWord`
fn find_next_word(text: &[char], position: usize, direction: i64) -> usize {
    #[derive(PartialEq)]
    enum Step {
        Whitespace,
        Symbol,
        LetterOrDigit,
    }
    let mut position = position as i64;
    // going backwards the position starts at the character of the last word
    if direction == -1 {
        position -= 1;
    }
    let mut step = Step::Whitespace;
    loop {
        if position < 0 {
            return 0;
        }
        if position >= text.len() as i64 {
            return text.len();
        }
        let c = text[position as usize];
        match step {
            Step::Whitespace => {
                if c.is_whitespace() {
                    position += direction;
                } else if c.is_alphanumeric() {
                    step = Step::LetterOrDigit;
                } else {
                    step = Step::Symbol;
                }
                continue;
            }
            Step::Symbol => {
                if c.is_alphanumeric() {
                    step = Step::LetterOrDigit;
                } else if c.is_whitespace() {
                    break;
                }
                position += direction;
                continue;
            }
            Step::LetterOrDigit => {
                if c.is_alphanumeric() {
                    position += direction;
                    continue;
                }
                break;
            }
        }
    }
    // going backwards the position is the last character of the previous word
    if direction == -1 {
        position += 1;
    }
    position as usize
}

#[cfg(test)]
mod tests {
    use super::*;

    fn typed(s: &str) -> TextEdit {
        let mut t = TextEdit::new();
        t.on_text_input(s);
        t.take_effects();
        t
    }

    fn kinds(t: &mut TextEdit) -> Vec<Feedback> {
        t.take_effects().into_iter().filter_map(|e| if let Effect::Feedback { kind, .. } = e { Some(kind) } else { None }).collect()
    }

    const NONE: KeyMods = KeyMods { shift: false, ctrl: false, alt: false };
    const SHIFT: KeyMods = KeyMods { shift: true, ctrl: false, alt: false };
    const CTRL: KeyMods = KeyMods { shift: false, ctrl: true, alt: false };
    const CTRL_SHIFT: KeyMods = KeyMods { shift: true, ctrl: true, alt: false };

    #[test]
    fn caret_moves_and_inserts_in_the_middle() {
        let mut t = typed("abcd");
        assert_eq!(t.selection_end(), 4);
        t.on_key(EditKey::Left, NONE);
        t.on_key(EditKey::Left, NONE);
        assert_eq!((t.selection_start(), t.selection_end()), (2, 2));
        t.on_text_input("X");
        assert_eq!(t.text(), "abXcd");
        assert_eq!(t.selection_end(), 3);
        t.on_key(EditKey::Home, NONE);
        assert_eq!(t.selection_end(), 0);
        t.on_key(EditKey::End, NONE);
        assert_eq!(t.selection_end(), 5);
    }

    #[test]
    fn shift_selection_then_arrow_collapses_without_moving() {
        let mut t = typed("hello");
        t.on_key(EditKey::Left, SHIFT);
        t.on_key(EditKey::Left, SHIFT);
        assert_eq!((t.selection_start(), t.selection_end()), (5, 3));
        assert_eq!(t.selected_text(), "lo");
        // left with a selection goes to the left edge of it
        t.on_key(EditKey::Left, NONE);
        assert_eq!((t.selection_start(), t.selection_end()), (3, 3));
    }

    #[test]
    fn word_jumps_follow_find_next_word() {
        let mut t = typed("foo  bar.baz");
        t.on_key(EditKey::Left, CTRL);
        assert_eq!(t.selection_end(), 9);
        t.on_key(EditKey::Left, CTRL);
        assert_eq!(t.selection_end(), 5);
        t.on_key(EditKey::Left, CTRL);
        assert_eq!(t.selection_end(), 0);
        t.on_key(EditKey::Home, NONE);
        t.on_key(EditKey::Right, CTRL);
        assert_eq!(t.selection_end(), 3);
        t.on_key(EditKey::Right, CTRL_SHIFT);
        assert_eq!((t.selection_start(), t.selection_end()), (3, 8));
    }

    #[test]
    fn delete_keys() {
        let mut t = typed("ab cd");
        t.on_key(EditKey::BackSpace, CTRL);
        assert_eq!(t.text(), "ab ");
        t.on_key(EditKey::BackSpace, NONE);
        assert_eq!(t.text(), "ab");
        t.on_key(EditKey::Home, NONE);
        t.on_key(EditKey::Delete, NONE);
        assert_eq!(t.text(), "b");
    }

    #[test]
    fn clipboard_actions() {
        clipboard::set_clipboard(std::rc::Rc::new(clipboard::MemoryClipboard::default()));
        let mut t = typed("abc");
        t.on_key(EditKey::A, CTRL);
        t.on_key(EditKey::C, CTRL);
        assert_eq!(clipboard::clipboard_text().as_deref(), Some("abc"));
        t.on_key(EditKey::X, CTRL);
        assert_eq!(t.text(), "");
        t.on_key(EditKey::V, CTRL);
        t.on_key(EditKey::V, CTRL);
        assert_eq!(t.text(), "abcabc");
    }

    #[test]
    fn sounds_follow_osu_text_box() {
        let mut t = TextEdit::new();
        t.on_text_input("a");
        assert_eq!(kinds(&mut t), vec![Feedback::TextAdd]);
        t.on_text_input("B");
        assert_eq!(kinds(&mut t), vec![Feedback::TextAddCaps]);
        t.on_key(EditKey::Left, NONE);
        assert_eq!(kinds(&mut t), vec![Feedback::CaretMove]);
        t.on_key(EditKey::Left, SHIFT);
        assert_eq!(kinds(&mut t), vec![Feedback::SelectCharacter]);
        t.on_key(EditKey::Right, NONE);
        assert_eq!(kinds(&mut t), vec![Feedback::CaretMove, Feedback::Deselect]);
        t.on_key(EditKey::A, CTRL);
        assert_eq!(kinds(&mut t), vec![Feedback::SelectAll]);
        t.on_key(EditKey::BackSpace, NONE);
        assert_eq!(kinds(&mut t), vec![Feedback::TextRemove]);
    }

    #[test]
    fn number_filter_and_error() {
        let mut t = TextEdit::new().with_filter(number_filter);
        t.on_text_input("1x2");
        let fx = t.take_effects();
        assert_eq!(t.text(), "12");
        assert!(fx.contains(&Effect::InputError));
        assert!(fx.iter().any(|e| matches!(e, Effect::Feedback { kind: Feedback::TextInvalid, .. })));
        // a minus sign only at the start
        t.on_text_input("-");
        assert_eq!(t.text(), "12");
        t.on_key(EditKey::Home, NONE);
        t.on_text_input("-");
        assert_eq!(t.text(), "-12");
    }

    #[test]
    fn click_places_the_caret_and_deselects() {
        let mut t = typed("hello world");
        t.on_key(EditKey::A, CTRL);
        t.take_effects();
        // a plain click in the middle of the second word: caret there, selection gone, Deselect sample
        assert!(!t.on_mouse_down(8, false, 1000.0));
        assert_eq!((t.selection_start(), t.selection_end()), (8, 8));
        assert_eq!(kinds(&mut t), vec![Feedback::Deselect]);
        // typing lands at the click
        t.on_text_input("X");
        assert_eq!(t.text(), "hello woXrld");
        // an index past the end clamps to the end
        t.on_mouse_down(999, false, 2000.0);
        assert_eq!(t.selection_end(), t.len());
    }

    #[test]
    fn shift_click_extends_from_the_anchor() {
        let mut t = typed("hello world");
        t.on_mouse_down(2, false, 1000.0);
        t.take_effects();
        // one char: Character sample; more than one: Word (framework's selection-length delta rule)
        assert!(!t.on_mouse_down(3, false, 1100.0));
        assert!(t.on_mouse_down(4, true, 1200.0));
        assert_eq!((t.selection_start(), t.selection_end()), (3, 4));
        assert_eq!(kinds(&mut t), vec![Feedback::SelectCharacter]);
        assert!(t.on_mouse_down(9, true, 1300.0));
        assert_eq!((t.selection_start(), t.selection_end()), (3, 9));
        assert_eq!(kinds(&mut t), vec![Feedback::SelectCharacter]);
    }

    #[test]
    fn drag_selects_by_character() {
        let mut t = typed("hello world");
        t.on_mouse_down(0, false, 1000.0);
        t.drag_started();
        t.on_drag(5);
        assert_eq!((t.selection_start(), t.selection_end()), (0, 5));
        assert_eq!(t.selected_text(), "hello");
        t.on_drag(2);
        assert_eq!((t.selection_start(), t.selection_end()), (0, 2));
        // typing during the drag stops it until the next drag start (the typed X replaced "he": caret at 1)
        t.on_text_input("X");
        t.on_drag(8);
        assert_eq!(t.selection_end(), 1);
        t.drag_started();
        t.on_drag(4);
        assert_eq!((t.selection_start(), t.selection_end()), (1, 4));
    }

    #[test]
    fn double_click_selects_the_word() {
        let mut t = typed("foo  bar.baz2");
        t.on_mouse_down(6, false, 1000.0);
        assert!(t.on_double_click(6, 1100.0));
        assert_eq!((t.selection_start(), t.selection_end()), (5, 8));
        assert_eq!(t.selected_text(), "bar");
        assert_eq!(kinds(&mut t), vec![Feedback::SelectWord]);
        // on the separator itself: the separator run is its own "word"
        t.on_mouse_up();
        t.on_mouse_down(8, false, 2000.0);
        t.on_double_click(8, 2100.0);
        assert_eq!((t.selection_start(), t.selection_end()), (8, 9));
        // at the very end the hover clamps into the text
        t.on_mouse_up();
        t.on_double_click(999, 2200.0);
        assert_eq!(t.selected_text(), "baz2");
        // empty text: handled, nothing selected
        let mut e = TextEdit::new();
        assert!(e.on_double_click(0, 100.0));
        assert!(!e.has_selection());
    }

    #[test]
    fn double_click_without_clipboard_export_selects_all() {
        let mut t = typed("some text");
        t.set_allow_clipboard_export(false);
        t.on_double_click(2, 1000.0);
        assert_eq!((t.selection_start(), t.selection_end()), (0, 9));
    }

    #[test]
    fn dragging_after_a_double_click_moves_by_words() {
        let mut t = typed("foo bar baz");
        t.on_mouse_down(5, false, 1000.0);
        t.on_double_click(5, 1100.0);
        assert_eq!((t.selection_start(), t.selection_end()), (4, 7));
        t.drag_started();
        // past the word: extends to the next separator
        t.on_drag(9);
        assert_eq!((t.selection_start(), t.selection_end()), (4, 11));
        // before the word: the anchor flips to the word's right edge
        t.on_drag(1);
        assert_eq!((t.selection_start(), t.selection_end()), (7, 0));
        assert_eq!(t.selected_text(), "foo bar");
        // back inside: the word again
        t.on_drag(5);
        assert_eq!((t.selection_start(), t.selection_end()), (4, 7));
        // mouse up forgets the word: the next drag is by character
        t.on_mouse_up();
        t.drag_started();
        t.on_drag(6);
        assert_eq!((t.selection_start(), t.selection_end()), (4, 6));
    }

    #[test]
    fn third_click_within_the_window_selects_all() {
        let mut t = typed("foo bar baz");
        t.on_double_click(5, 1000.0);
        t.on_mouse_up();
        t.take_effects();
        // a click 200 ms after the double-click: select all, and handled
        assert!(t.on_mouse_down(2, false, 1200.0));
        assert_eq!((t.selection_start(), t.selection_end()), (0, 11));
        assert_eq!(kinds(&mut t), vec![Feedback::SelectAll]);
        // the drag after a triple-click does nothing (tripleClickOngoing)
        t.drag_started();
        t.on_drag(3);
        assert_eq!((t.selection_start(), t.selection_end()), (0, 11));
        t.on_mouse_up();
        // 300 ms after a fresh double-click is too late: a plain click
        t.on_double_click(5, 2000.0);
        t.on_mouse_up();
        assert!(!t.on_mouse_down(1, false, 2300.0));
        assert_eq!((t.selection_start(), t.selection_end()), (1, 1));
    }

    #[test]
    fn length_limit_errors() {
        let mut t = TextEdit::new().with_length_limit(2);
        t.on_text_input("abc");
        assert_eq!(t.text(), "ab");
        assert!(t.take_effects().contains(&Effect::InputError));
    }

    // IME composition tests: STRONG (read from the framework source and its TestSceneTextBoxEvents; no oracle
    // capture yet — a `framework-fixtures` text-box fixture driven with TriggerImeComposition/TriggerImeResult
    // would make these PROVEN).

    #[test]
    fn ime_composition_step_by_step_then_commit() {
        // composing "にほんご" the way Windows IME reports it: a changing preedit and cursor range per keystroke
        let mut t = TextEdit::new();
        t.handle_ime_composition("にほ", 2, 0);
        assert_eq!(t.text(), "にほ");
        assert_eq!(t.ime_composition_text(), "にほ");
        assert!(t.ime_composition_active() && t.ime_source_active());
        assert_eq!(kinds(&mut t), vec![Feedback::TextAdd]);
        t.handle_ime_composition("にほん", 3, 0);
        assert_eq!(t.text(), "にほん");
        assert_eq!(kinds(&mut t), vec![Feedback::TextAdd]);
        t.handle_ime_composition("にほんご", 4, 0);
        assert_eq!((t.ime_composition_start(), t.ime_composition_len()), (0, 4));
        // the IME selection is the hint the IME gave (here: caret at the end, nothing selected)
        assert_eq!((t.selection_start(), t.selection_end()), (4, 4));
        t.take_effects();
        // confirming: the result replaces the composition and finalizes it (caret after it, TextConfirm)
        t.handle_ime_result("にほんご");
        assert_eq!(t.text(), "にほんご");
        assert!(!t.ime_composition_active());
        assert_eq!((t.selection_start(), t.selection_end()), (4, 4));
        assert_eq!(kinds(&mut t), vec![Feedback::TextConfirm]);
        // plain typing works again from there
        t.on_text_input("!");
        assert_eq!(t.text(), "にほんご!");
    }

    #[test]
    fn ime_composition_changes_only_the_changed_part() {
        // the candidate replaces the middle: matching head and tail stay, only the middle is removed and added
        let mut t = typed("ab");
        t.handle_ime_composition("にほん", 3, 0);
        t.take_effects();
        t.handle_ime_composition("に日本語ん", 5, 0);
        assert_eq!(t.text(), "abに日本語ん");
        assert_eq!(t.ime_composition_text(), "に日本語ん");
        t.take_effects();
        // a caret move inside the composition (left arrow in the IME) only moves the IME selection
        t.handle_ime_composition("に日本語ん", 2, 0);
        assert_eq!((t.selection_start(), t.selection_end()), (4, 4));
        assert_eq!(kinds(&mut t), vec![Feedback::CaretMove]);
        // backspace inside the composition removes a composition character, with the TextRemove sample
        t.handle_ime_composition("に日本ん", 2, 0);
        assert_eq!(t.text(), "abに日本ん");
        assert_eq!(kinds(&mut t), vec![Feedback::TextRemove]);
    }

    #[test]
    fn ime_composition_cancelled_by_empty_preedit() {
        // Escape in the IME cancels: an empty preedit removes the composition, focus and plain text survive
        let mut t = typed("x");
        t.handle_ime_composition("にほ", 2, 0);
        t.take_effects();
        t.handle_ime_composition("", 0, 0);
        assert_eq!(t.text(), "x");
        assert!(!t.ime_composition_active());
        assert_eq!((t.selection_start(), t.selection_end()), (1, 1));
        assert_eq!(kinds(&mut t), vec![Feedback::TextRemove]);
        t.on_text_input("W");
        assert_eq!(t.text(), "xW");
        // CancelImeComposition (no user event) removes silently
        t.handle_ime_composition("にほ", 2, 0);
        t.take_effects();
        t.cancel_ime_composition();
        assert_eq!(t.text(), "xW");
        assert!(kinds(&mut t).is_empty());
    }

    #[test]
    fn ime_starting_removes_the_selection() {
        // framework TestStartingCompositionRemovesSelection: no TextRemove sample for the removed selection
        let mut t = typed("default");
        t.on_key(EditKey::A, CTRL);
        t.take_effects();
        t.handle_ime_composition("にほんご", 4, 0);
        assert_eq!(t.text(), "にほんご");
        assert!(!kinds(&mut t).contains(&Feedback::TextRemove));
    }

    #[test]
    fn ime_empty_preedit_at_start_removes_nothing() {
        // an empty preedit before any text (IME activation/mode change) must not remove the selection
        let mut t = typed("abc");
        t.on_key(EditKey::A, CTRL);
        t.take_effects();
        t.handle_ime_composition("", 0, 0);
        assert_eq!(t.text(), "abc");
        assert_eq!(t.selected_text(), "abc");
        assert!(!t.ime_composition_active());
        assert!(t.take_effects().iter().all(|e| !matches!(e, Effect::Feedback { .. })));
    }

    #[test]
    fn ime_common_actions_are_swallowed_while_composing() {
        let mut t = typed("ab");
        t.handle_ime_composition("に", 1, 0);
        t.take_effects();
        // left, backspace, select-all and paste are the IME's while composing: handled, but nothing happens
        assert!(t.on_key(EditKey::Left, NONE));
        assert!(t.on_key(EditKey::BackSpace, NONE));
        assert!(t.on_key(EditKey::A, CTRL));
        assert_eq!(t.text(), "abに");
        assert_eq!((t.selection_start(), t.selection_end()), (3, 3));
        assert!(t.take_effects().iter().all(|e| !matches!(e, Effect::Feedback { .. })));
    }

    #[test]
    fn ime_finalize_by_click_keeps_the_composition_text() {
        let mut t = typed("ab");
        t.handle_ime_composition("にほ", 2, 0);
        t.take_effects();
        // a mouse down finalizes (user event: TextConfirm) and then places the caret where clicked
        t.on_mouse_down(1, false, 1000.0);
        assert_eq!(t.text(), "abにほ");
        assert!(!t.ime_composition_active());
        assert_eq!((t.selection_start(), t.selection_end()), (1, 1));
        assert_eq!(kinds(&mut t), vec![Feedback::TextConfirm]);
    }

    #[test]
    fn ime_focus_loss_finalizes_without_a_sample() {
        // framework OnFocusLost: FinalizeImeComposition(false) — the text stays, no sound
        let mut t = TextEdit::new();
        t.handle_ime_composition("にほ", 2, 0);
        t.take_effects();
        t.finalize_ime_composition(false);
        assert_eq!(t.text(), "にほ");
        assert_eq!((t.selection_start(), t.selection_end()), (2, 2));
        assert!(t.take_effects().iter().all(|e| !matches!(e, Effect::Feedback { .. })));
        // finalizing with nothing active is a no-op
        t.finalize_ime_composition(true);
        assert!(t.take_effects().is_empty());
    }

    #[test]
    fn ime_invalid_selection_is_clamped_with_input_error() {
        // framework TestInvalidCompositionInvokesInputError
        let mut t = TextEdit::new();
        t.handle_ime_composition("abcd", 5, 0);
        assert_eq!(t.text(), "abcd");
        assert_eq!((t.selection_start(), t.selection_end()), (4, 4));
        assert!(t.take_effects().contains(&Effect::InputError));
        t.handle_ime_composition("abcd", 3, 2);
        assert_eq!((t.selection_start(), t.selection_end()), (3, 4));
        assert!(t.take_effects().contains(&Effect::InputError));
    }

    #[test]
    fn ime_invalid_characters_are_removed_from_the_composition() {
        let mut t = TextEdit::new();
        t.handle_ime_composition("12\t34", 5, 0);
        assert_eq!(t.text(), "1234");
        assert_eq!(t.ime_composition_text(), "1234");
        assert!(t.take_effects().contains(&Effect::InputError));
    }

    #[test]
    fn ime_length_limit_truncates_the_composition() {
        // framework TestLengthLimitTruncatesComposition
        let mut t = typed("default").with_length_limit(7 + 4 - 1);
        t.handle_ime_composition("にほんご", 4, 0);
        assert_eq!(t.text(), "defaultにほん");
        assert_eq!(t.ime_composition_len(), 3);
        assert!(t.take_effects().contains(&Effect::InputError));
    }

    #[test]
    fn ime_setting_text_finalizes_the_composition() {
        let mut t = TextEdit::new();
        t.handle_ime_composition("にほ", 2, 0);
        t.take_effects();
        t.set_text("some new text");
        assert_eq!(t.text(), "some new text");
        assert!(!t.ime_composition_active());
    }

    #[test]
    fn ime_disabled_box_rejects_the_composition() {
        // framework TestDisablingCurrentStopsComposition: finalize(false) on disable keeps the text;
        // a later user composition is an input error and resets the IME
        let mut t = TextEdit::new();
        t.handle_ime_composition("にほ", 2, 0);
        t.disabled = true;
        t.finalize_ime_composition(false);
        assert_eq!(t.text(), "にほ");
        t.take_effects();
        t.handle_ime_composition("にほん", 3, 0);
        assert_eq!(t.text(), "にほ");
        assert!(!t.ime_source_active());
        assert!(t.take_effects().contains(&Effect::InputError));
    }

    #[test]
    fn ime_result_without_a_composition_inserts_the_result() {
        // a commit with no preedit (some IMEs): the result is inserted and confirmed
        let mut t = typed("ab");
        t.handle_ime_result("にほ");
        assert_eq!(t.text(), "abにほ");
        assert_eq!((t.selection_start(), t.selection_end()), (4, 4));
        assert_eq!(kinds(&mut t), vec![Feedback::TextConfirm]);
    }
}
