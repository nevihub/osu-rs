//! The key configuration sub-panel ("Configure..." of the Input section): lazer's `KeyBindingPanel`.
//!
//! lazer: osu.Game/Overlays/Settings/Sections/Input/KeyBindingPanel.cs, KeyBindingsSubsection.cs, KeyBindingRow.cs,
//! KeyBindingRow.KeyButton.cs, KeyBindingConflictPopover.cs (one row per action: its name and its key; a click on the key waits for the
//! next key press, "Clear binding" and the revert button).
//!
//! The panel lists the rows lazer shows for an offline client, in lazer's sections. Only the two osu! hit keys
//! (`OsuAction.LeftButton`, `OsuAction.RightButton`) can be changed: they are the app's own settings (`key_left`, `key_right`), so this
//! panel and the Stable-look options panel show and change the same two keys. A conflict between the two hit keys is asked about as
//! lazer's `KeyBindingConflictPopover` does (keep the existing binding / apply the new one, which clears the other).
//!
//! shortcut: only the hit keys can be rebound (user decision 2026-12-08), the other rows are read-only text with lazer's default
//! binding; the Editor sections are left out (the editor is out of scope), and so is "Reset all" of a section.

use super::form::*;
use super::model::{KeyChoice, SettingsModel};
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::results::scroll::{Scroll, ScrollCmd};
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

/// One of the two hit keys: `true` is `OsuAction.LeftButton`.
type Side = bool;

/// A key the player pressed that conflicts with the other hit key, waiting for the choice.
///
/// lazer: KeyBindingRow.KeyBindingConflictInfo
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub side: Side,
    pub new: KeyChoice,
}

/// The rows lazer shows that osu-rs does not let the player change: (section, subsection, [(action, default bindings)]).
/// The default bindings are lazer's, in `ReadableKeyCombinationProvider` form.
///
/// lazer: osu.Game/Input/Bindings/GlobalActionContainer.cs (`DefaultKeyBindings`), GlobalActionKeyBindingStrings.cs
type Rows = &'static [(&'static str, &'static [&'static str])];
const GLOBAL_GENERAL: Rows = &[
    ("Previous selection", &["Up"]),
    ("Next selection", &["Down"]),
    ("Select", &["Space", "Enter", "NumpadEnter"]),
    ("Back", &["Esc", "M4"]),
    ("Home", &["Alt-Home"]),
    ("Toggle FPS counter", &[]),
    ("Toggle toolbar", &["Ctrl-T"]),
    ("Toggle skin editor", &["Ctrl-Shift-S"]),
    ("Reset input settings", &["Ctrl-Alt-R"]),
    ("Random skin", &["Ctrl-Shift-R"]),
    ("Previous skin", &["Ctrl-Shift-E"]),
    ("Next skin", &["Ctrl-Shift-T"]),
    ("Toggle gameplay mouse buttons", &["F10"]),
    ("Take screenshot", &["F12"]),
    ("Take and upload screenshot", &["Shift-F12"]),
];
const GLOBAL_AUDIO: Rows = &[
    ("Increase volume", &["Alt-Up"]),
    ("Decrease volume", &["Alt-Down"]),
    ("Previous volume meter", &["Alt-Left"]),
    ("Next volume meter", &["Alt-Right"]),
    ("Toggle mute", &["Ctrl-F4"]),
    ("Previous track", &["Media Previous", "F1"]),
    ("Next track", &["Media Next", "F5"]),
    ("Play / pause", &["Media Play", "F3"]),
];
const GLOBAL_OVERLAYS: Rows = &[
    ("Toggle chat overlay", &["F8"]),
    ("Toggle now playing overlay", &["F6"]),
    ("Toggle social overlay", &["F9"]),
    ("Toggle beatmap listing", &["Ctrl-B"]),
    ("Toggle settings", &["Ctrl-O"]),
    ("Toggle notifications", &["Ctrl-N"]),
    ("Toggle profile", &["Ctrl-P"]),
];
const GAMEPLAY_GENERAL: Rows = &[
    ("Skip cutscene", &["Space", "M5"]),
    ("Quick retry (hold)", &["~", "Ctrl-R"]),
    ("Quick exit (hold)", &["Ctrl-~"]),
    ("Decrease scroll speed", &["F3"]),
    ("Increase scroll speed", &["F4"]),
    ("Toggle in-game interface", &["Shift-Tab"]),
    ("Toggle in-game leaderboard", &["Tab"]),
    ("Pause / resume gameplay", &["M3"]),
    ("Hold for HUD", &["Ctrl"]),
    ("Toggle chat focus", &["Enter"]),
    ("Save replay", &["F1"]),
    ("Export replay", &["F2"]),
    ("Increase offset", &["Plus"]),
    ("Decrease offset", &["Minus"]),
];
const GAMEPLAY_REPLAY: Rows = &[
    ("Pause / resume replay", &["Space", "M3"]),
    ("Fast forward replay", &["Shift"]),
    ("Seek replay backward", &["Left"]),
    ("Seek replay forward", &["Right"]),
    ("Step replay backward one frame", &[","]),
    ("Step replay forward one frame", &["."]),
    ("Toggle replay settings", &["Ctrl-H"]),
];
const SONG_SELECT: Rows = &[
    ("Activate previous set", &["Left"]),
    ("Activate next set", &["Right"]),
    ("Expand previous group", &["Shift-Left"]),
    ("Expand next group", &["Shift-Right"]),
    ("Toggle expansion of current group", &["Shift-Enter"]),
    ("Toggle mod select", &["F1"]),
    ("Random", &["F2"]),
    ("Rewind", &["Shift-F2"]),
    ("Beatmap Options", &["F3"]),
    ("Deselect all mods", &["Backsp"]),
    ("Increase mod speed", &["Ctrl-Up"]),
    ("Decrease mod speed", &["Ctrl-Down"]),
    ("Absolute scroll song list", &[]),
];

/// What a section of the panel holds: read-only rows, or the osu! ruleset's two hit keys.
enum Block {
    Fixed(Rows),
    HitKeys,
}

/// lazer: KeyBindingPanel.CreateSections: Global (General, Audio, Overlays), Gameplay (General, Replay), the ruleset, Song Select.
const SECTIONS: &[(&str, &[(&str, Block)])] = &[
    ("Global", &[("General", Block::Fixed(GLOBAL_GENERAL)), ("Audio", Block::Fixed(GLOBAL_AUDIO)), ("Overlays", Block::Fixed(GLOBAL_OVERLAYS))]),
    ("Gameplay", &[("General", Block::Fixed(GAMEPLAY_GENERAL)), ("Replay", Block::Fixed(GAMEPLAY_REPLAY))]),
    // lazer: VariantBindingsSubsection's header is `GetVariantName(0)`, which is empty for osu!
    ("osu!", &[("", Block::HitKeys)]),
    ("Song Select", &[("General", Block::Fixed(SONG_SELECT))]),
];

/// The name `ReadableKeyCombinationProvider.GetReadableKey` gives the key whose label the app stores (a winit key name such as
/// `Semicolon`, `Digit1`... the Stable panel's own labels).
///
/// framework: osu.Framework/Input/ReadableKeyCombinationProvider.cs
pub fn readable_key(label: &str) -> String {
    let fixed = match label {
        "Semicolon" => ";",
        "Quote" => "\"",
        "Comma" => ",",
        "Period" => ".",
        "Slash" => "/",
        "Backslash" | "IntlBackslash" => "\\",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backquote" => "~",
        "Minus" => "Minus",
        "Equal" => "Plus",
        "Escape" => "Esc",
        "Backspace" => "Backsp",
        "Insert" => "Ins",
        "Delete" => "Del",
        "PageUp" => "PgUp",
        "PageDown" => "PgDn",
        "CapsLock" => "Caps",
        "ShiftLeft" => "LShift",
        "ShiftRight" => "RShift",
        "ControlLeft" => "LCtrl",
        "ControlRight" => "RCtrl",
        "AltLeft" => "LAlt",
        "AltRight" => "RAlt",
        "SuperLeft" => "LWin",
        "SuperRight" => "RWin",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "NumpadAdd" => "NumpadPlus",
        "NumpadSubtract" => "NumpadMinus",
        _ => return label.to_string(),
    };
    fixed.to_string()
}

/// A press of the panel's key row, waiting for the host: where the panel keeps what it needs.
pub struct KeyPanel {
    pub root: NodeId,
    shown: Rc<Cell<bool>>,
    listening: Rc<Cell<Option<Side>>>,
    pending: Rc<RefCell<Option<Conflict>>>,
    message: Rc<RefCell<String>>,
    model: Rc<SettingsModel>,
    scroll: Rc<RefCell<Scroll>>,
}

impl KeyPanel {
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// A key row waits for the next key press, or a binding conflict waits for its choice (the panel takes every key).
    pub fn is_listening(&self) -> bool {
        self.listening.get().is_some() || self.pending.borrow().is_some()
    }

    /// A key row waits for the next key press (no conflict question open).
    pub fn is_waiting_for_key(&self) -> bool {
        self.listening.get().is_some()
    }

    /// The conflict that waits for the player's choice.
    pub fn conflict(&self) -> Option<Conflict> {
        self.pending.borrow().clone()
    }

    /// Escape: stops waiting for a key, or dismisses the conflict question (the existing binding stays). Returns true when it did.
    pub fn cancel(&self) -> bool {
        let had = self.is_listening();
        self.listening.set(None);
        *self.pending.borrow_mut() = None;
        had
    }

    /// The host says the key the player pressed cannot be a hit key: the row goes on waiting and the panel says why.
    pub fn reject(&self, why: &str) {
        *self.message.borrow_mut() = why.to_string();
    }

    /// The host gives the key the player pressed while a row waits (`KeyBindingRow.OnKeyDown`). Returns false when no row waits.
    ///
    /// A key the other hit key already has opens lazer's conflict question; any other key is the new binding.
    pub fn press(&self, choice: KeyChoice) -> bool {
        let Some(side) = self.listening.get() else { return false };
        self.listening.set(None);
        self.message.borrow_mut().clear();
        let other = if side { self.model.key_right.borrow().clone() } else { self.model.key_left.borrow().clone() };
        if !choice.is_none() && choice.scan == other.scan {
            *self.pending.borrow_mut() = Some(Conflict { side, new: choice });
        } else {
            self.model.push_key_change(side, choice);
        }
        true
    }

    /// The conflict question's two answers: `apply` puts the new key on the row and clears the other hit key.
    ///
    /// lazer: KeyBindingConflictPopover (`Existing` gets `CombinationWhenNotChosen`, `None`; `New` gets the pressed combination)
    pub fn resolve_conflict(&self, apply: bool) {
        let Some(c) = self.pending.borrow_mut().take() else { return };
        if apply {
            self.model.push_key_change(!c.side, KeyChoice::none());
            self.model.push_key_change(c.side, c.new);
        }
    }

    /// `KeyBindingRow`'s clear button on the row that waits: the row has no key.
    pub fn clear_waiting(&self) {
        if let Some(side) = self.listening.replace(None) {
            self.model.push_key_change(side, KeyChoice::none());
        }
    }

    /// The key row `side` starts waiting for a key.
    pub fn listen(&self, side: Side) {
        self.listening.set(Some(side));
        self.message.borrow_mut().clear();
    }

    /// `KeyBindingPanel.Show`
    pub fn show(&self, tree: &mut Tree) {
        self.shown.set(true);
        // lazer shows its key binding overlay above the settings; here the panel is a child of the content, so it moves to the end of the
        // children (drawn last) once it is wanted. (Hidden at the build it keeps the child index lazer's tree has.)
        tree.change_child_depth(self.root, -1.0);
        tree.apply_op(self.root, Op::FadeIn { duration: crate::fast_mode::duration(200.0), easing: Easing::OutQuint });
    }

    pub fn hide(&self, tree: &mut Tree) {
        self.shown.set(false);
        self.cancel();
        tree.apply_op(self.root, Op::FadeOut { duration: crate::fast_mode::duration(200.0), easing: Easing::OutQuint });
    }

    /// `ScrollContainer.UpdateAfterChildren` of the rows.
    pub fn update_after_children(&self, tree: &mut Tree, elapsed: f64) -> bool {
        if !self.shown.get() {
            return false;
        }
        self.scroll.borrow_mut().update_after_children(tree, elapsed)
    }
}

/// A rounded button of the panel: `label`, the colour of its box, and what a click does.
#[allow(clippy::too_many_arguments)]
fn button(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, label: &str, size: Vec2, colour: Color4, on_click: Rc<dyn Fn(&mut Tree)>) -> NodeId {
    let b = named(tree, parent, "PanelButton");
    tree.set_size(b, size);
    tree.set_masking(b, true);
    tree.set_corner_radius(b, 5.0);
    let bb = fill_box(tree, b);
    tree.set_colour(bb, col(colour));
    let t = text(tree, b, label, font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    anchor_origin(tree, t, Anchor::CENTRE);
    tree.set_input(b, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    add_hover_sounds(tree, input, b, HoverSampleSet::Button, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    input.set_handler(
        b,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Click { button: MouseButton::Left, .. } => {
                on_click(tree);
                true
            }
            _ => false,
        }),
    );
    b
}

/// A row of the panel: a box with the action's name on the left.
fn row(tree: &mut Tree, sx: &Sx, parent: NodeId, name: &str) -> NodeId {
    let row = named(tree, parent, "KeyBindingRow");
    tree.set_relative_size_axes(row, Axes::X);
    tree.set_width(row, 1.0);
    tree.set_height(row, 40.0);
    let rb = fill_box(tree, row);
    tree.set_colour(rb, col(sx.p.background5()));
    let label = text(tree, row, name, font(Typeface::Torus, 16.0, FontWeight::Regular));
    anchor_origin(tree, label, Anchor::CENTRE_LEFT);
    tree.set_x(label, 10.0);
    row
}

/// A read-only row of the panel: the action's name and its (readable) default bindings, or "None" when it has none.
fn fixed_row(tree: &mut Tree, sx: &Sx, parent: NodeId, name: &str, bindings: &[&str]) {
    let r = row(tree, sx, parent, name);
    let shown_text = if bindings.is_empty() { "None".to_string() } else { bindings.join("   ") };
    let t = text(tree, r, &shown_text, font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    anchor_origin(tree, t, Anchor::CENTRE_RIGHT);
    tree.set_x(t, -40.0);
    tree.set_colour(t, col(sx.p.content2()));
}

/// The panel's read-only rows as `(section, subsection, action name, readable default bindings)`, in panel order: the fixed rows
/// and the Smoke row. The two hit keys are not here (their keys come from the model); tests compare this list with the oracle's
/// default bindings (`settings-b`).
pub fn read_only_rows() -> Vec<(&'static str, &'static str, &'static str, &'static [&'static str])> {
    let mut out = Vec::new();
    for (section, subsections) in SECTIONS {
        for (sub, block) in *subsections {
            match block {
                Block::Fixed(rows) => {
                    for (action, bindings) in *rows {
                        out.push((*section, *sub, *action, *bindings));
                    }
                }
                Block::HitKeys => out.push((*section, *sub, "Smoke", &["C"])),
            }
        }
    }
    out
}

pub fn build_key_panel(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, model: &Rc<SettingsModel>) -> KeyPanel {
    let root = named(tree, parent, "KeyBindingPanel");
    tree.set_relative_size_axes(root, Axes::BOTH);
    tree.set_width(root, 1.0);
    tree.set_height(root, 1.0);
    tree.set_alpha(root, 0.0);
    tree.set_input(root, InputProps { handle_positional_input: true, handle_non_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    let bg = fill_box(tree, root);
    tree.set_colour(bg, col(sx.p.background4()));

    let scroll = Scroll::new(tree, input, root, "OsuScrollContainer", false);
    tree.set_relative_size_axes(scroll.root, Axes::BOTH);
    tree.set_width(scroll.root, 1.0);
    tree.set_height(scroll.root, 1.0);
    {
        let drag = scroll.handle.clone();
        tree.set_input(scroll.root, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
        input.set_handler(
            scroll.root,
            Box::new(move |tree, _ctx, ev| match ev.kind {
                EventKind::Scroll { delta, precise } => {
                    let d = if delta.y != 0.0 { delta.y } else { delta.x };
                    drag.push(ScrollCmd::Wheel { delta: d, precise });
                    true
                }
                _ => drag.handle(tree, ev),
            }),
        );
    }
    let col_flow = vflow(tree, scroll.content);
    tree.set_padding(col_flow, pad(20.0, 22.0, 20.0, 12.0));
    tree.set_spacing(col_flow, v2(0.0, 8.0));
    text(tree, col_flow, "Key configuration", font(Typeface::TorusAlternate, 30.0, FontWeight::Regular));
    let hint = text(tree, col_flow, "Click a key, then press the new one. Escape cancels.", font(Typeface::Torus, 14.0, FontWeight::Regular));
    tree.set_colour(hint, col(sx.p.content2()));
    let message_line = text(tree, col_flow, "", font(Typeface::Torus, 14.0, FontWeight::SemiBold));
    tree.set_colour(message_line, col(Color4::new(1.0, 0.4, 0.4, 1.0)));

    let listening: Rc<Cell<Option<Side>>> = Rc::new(Cell::new(None));
    let pending: Rc<RefCell<Option<Conflict>>> = Rc::new(RefCell::new(None));
    let message: Rc<RefCell<String>> = Rc::new(RefCell::new(String::new()));
    let shown = Rc::new(Cell::new(false));
    let scroll = Rc::new(RefCell::new(scroll));
    let panel = KeyPanel { root, shown: shown.clone(), listening: listening.clone(), pending: pending.clone(), message: message.clone(), model: model.clone(), scroll: scroll.clone() };
    {
        let (message, last) = (message.clone(), RefCell::new(String::new()));
        sx.poll(move |tree| {
            let m = message.borrow().clone();
            if *last.borrow() != m {
                tree.set_text(message_line, &m);
                *last.borrow_mut() = m;
            }
        });
    }

    for (section, subsections) in SECTIONS {
        let head = text(tree, col_flow, section, font(Typeface::TorusAlternate, 24.0, FontWeight::SemiBold));
        tree.set_margin(head, pad(14.0, 0.0, 0.0, 0.0));
        for (sub, block) in *subsections {
            if !sub.is_empty() {
                let sub_head = text(tree, col_flow, sub, font(Typeface::Torus, 18.0, FontWeight::SemiBold));
                tree.set_colour(sub_head, col(sx.p.light1()));
            }
            match block {
                Block::Fixed(rows) => {
                    for (action, bindings) in *rows {
                        fixed_row(tree, sx, col_flow, action, bindings);
                    }
                }
                Block::HitKeys => {
                    for (side, label) in [(true, "Left button"), (false, "Right button")] {
                        hit_key_row(tree, input, sx, col_flow, model, &listening, &pending, side, label);
                    }
                    // lazer: OsuAction.Smoke's default binding (read-only here, like the other rows)
                    fixed_row(tree, sx, col_flow, "Smoke", &["C"]);
                }
            }
        }
    }
    // the way back: always in reach, over the scrolled rows
    let back = button(
        tree,
        input,
        sx,
        root,
        "Back",
        v2(90.0, 32.0),
        sx.p.highlight2(),
        Rc::new({
            let (l, p, sh) = (listening.clone(), pending.clone(), shown.clone());
            move |tree: &mut Tree| {
                l.set(None);
                *p.borrow_mut() = None;
                sh.set(false);
                tree.apply_op(root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
            }
        }),
    );
    anchor_origin(tree, back, Anchor::TOP_RIGHT);
    tree.set_position(back, v2(-30.0, 14.0));
    build_conflict_popover(tree, input, sx, root, &panel);
    panel
}

/// A row of one of the two hit keys: the key button (click, then press), the clear and the revert buttons.
#[allow(clippy::too_many_arguments)]
fn hit_key_row(
    tree: &mut Tree,
    input: &mut InputManager,
    sx: &Sx,
    parent: NodeId,
    model: &Rc<SettingsModel>,
    listening: &Rc<Cell<Option<Side>>>,
    pending: &Rc<RefCell<Option<Conflict>>>,
    side: Side,
    label: &str,
) {
    let r = row(tree, sx, parent, label);
    // the key button
    let key = named(tree, r, "KeyButton");
    anchor_origin(tree, key, Anchor::CENTRE_RIGHT);
    tree.set_size(key, v2(150.0, 30.0));
    tree.set_x(key, -40.0);
    tree.set_masking(key, true);
    tree.set_corner_radius(key, 5.0);
    let kb = fill_box(tree, key);
    tree.set_colour(kb, col(sx.p.background3()));
    let kt = text(tree, key, "", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    anchor_origin(tree, kt, Anchor::CENTRE);
    tree.set_input(key, InputProps { handle_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    add_hover_sounds(tree, input, key, HoverSampleSet::Default, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    // the clear button: shown while the row waits for a key (`cancelAndClearButtons`)
    let clear_id: Rc<Cell<Option<NodeId>>> = Rc::new(Cell::new(None));
    {
        let (l, ci) = (listening.clone(), clear_id.clone());
        input.set_handler(
            key,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                EventKind::Click { button: MouseButton::Left, .. } => {
                    l.set(Some(side));
                    ctx.change_focus(Some(key));
                    let _ = tree;
                    true
                }
                EventKind::FocusLost { next } => {
                    // a click on the clear button takes the focus on its way; the row keeps waiting until that click is handled
                    if l.get() == Some(side) && *next != ci.get() {
                        l.set(None);
                    }
                    false
                }
                _ => false,
            }),
        );
    }
    let clear = {
        let m = model.clone();
        let l = listening.clone();
        button(
            tree,
            input,
            sx,
            r,
            "Clear binding",
            v2(110.0, 30.0),
            sx.p.background3(),
            Rc::new(move |_tree: &mut Tree| {
                if l.replace(None) == Some(side) {
                    m.push_key_change(side, KeyChoice::none());
                }
            }),
        )
    };
    clear_id.set(Some(clear));
    anchor_origin(tree, clear, Anchor::CENTRE_RIGHT);
    tree.set_x(clear, -200.0);
    tree.set_alpha(clear, 0.0);
    // the revert button of the row
    let rev = named(tree, r, "RevertToDefaultButton");
    anchor_origin(tree, rev, Anchor::CENTRE_RIGHT);
    tree.set_size(rev, v2(28.0, 30.0));
    tree.set_x(rev, -8.0);
    tree.set_masking(rev, true);
    tree.set_corner_radius(rev, 5.0);
    let rbx = fill_box(tree, rev);
    tree.set_colour(rbx, col(sx.p.background3()));
    let icon = sprite_icon(tree, rev, sx.glyphs.undo.clone(), 10.0);
    anchor_origin(tree, icon, Anchor::CENTRE);
    tree.set_colour(icon, col(sx.p.light1()));
    tree.set_input(rev, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    add_hover_sounds(tree, input, rev, HoverSampleSet::Default, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    {
        let (m, l, p) = (model.clone(), listening.clone(), pending.clone());
        input.set_handler(
            rev,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Click { button: MouseButton::Left, .. } => {
                    l.set(None);
                    let d = if side { m.default_keys().0.clone() } else { m.default_keys().1.clone() };
                    // lazer: KeyBindingRow (revert): a default the other hit key holds goes through the conflict question
                    let other = if side { m.key_right.borrow().clone() } else { m.key_left.borrow().clone() };
                    if d.scan == other.scan {
                        *p.borrow_mut() = Some(Conflict { side, new: d });
                        return true;
                    }
                    m.push_key_change(side, d);
                    true
                }
                _ => false,
            }),
        );
    }
    let (l, m) = (listening.clone(), model.clone());
    let last: RefCell<Option<(KeyChoice, bool)>> = RefCell::new(None);
    sx.poll(move |tree| {
        let k = (if side { m.key_left.borrow().clone() } else { m.key_right.borrow().clone() }, l.get() == Some(side));
        if last.borrow().as_ref() == Some(&k) {
            return;
        }
        let shown_text = if k.1 {
            "Press a key...".to_string()
        } else if k.0.is_none() {
            "None".to_string()
        } else {
            readable_key(&k.0.label)
        };
        tree.set_text(kt, &shown_text);
        let default = if side { &m.default_keys().0 } else { &m.default_keys().1 };
        tree.set_alpha(rev, if &k.0 == default { 0.0 } else { 1.0 });
        tree.set_alpha(clear, if k.1 { 1.0 } else { 0.0 });
        tree.set_colour(kb, col(if k.1 { sx_p_highlight() } else { Color4::new(0.0, 0.0, 0.0, 0.0) }));
        *last.borrow_mut() = Some(k);
    });
}

/// `KeyBindingConflictPopover`: the two bindings and the choice, over the panel.
fn build_conflict_popover(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, panel: &KeyPanel) {
    let pop = named(tree, parent, "KeyBindingConflictPopover");
    tree.set_relative_size_axes(pop, Axes::BOTH);
    tree.set_width(pop, 1.0);
    tree.set_height(pop, 1.0);
    tree.set_alpha(pop, 0.0);
    // it takes the pointer while it is up: a click outside the card keeps the existing binding
    tree.set_input(pop, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let dim = fill_box(tree, pop);
    tree.set_colour(dim, col(black_a(0.5)));
    {
        let pending = panel.pending.clone();
        input.set_handler(
            pop,
            Box::new(move |_tree, _ctx, ev| match &ev.kind {
                EventKind::Click { .. } => {
                    *pending.borrow_mut() = None;
                    true
                }
                EventKind::MouseDown { .. } | EventKind::MouseUp { .. } | EventKind::Scroll { .. } | EventKind::DragStart { .. } => true,
                _ => false,
            }),
        );
    }
    let card = named(tree, pop, "KeyBindingConflictCard");
    anchor_origin(tree, card, Anchor::CENTRE);
    tree.set_size(card, v2(420.0, 170.0));
    tree.set_masking(card, true);
    tree.set_corner_radius(card, 10.0);
    tree.set_input(card, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    input.set_handler(card, Box::new(|_t, _c, ev| matches!(ev.kind, EventKind::Click { .. } | EventKind::MouseDown { .. } | EventKind::MouseUp { .. })));
    let cb = fill_box(tree, card);
    tree.set_colour(cb, col(sx.p.background3()));
    let title = text(tree, card, "The binding you've selected conflicts with another existing binding.", font(Typeface::Torus, 15.0, FontWeight::SemiBold));
    tree.set_position(title, v2(16.0, 14.0));
    let detail = text(tree, card, "", font(Typeface::Torus, 15.0, FontWeight::Regular));
    tree.set_position(detail, v2(16.0, 64.0));
    tree.set_colour(detail, col(sx.p.content2()));
    let keep = {
        let p = panel_handle(panel);
        button(tree, input, sx, card, "Keep existing", v2(180.0, 36.0), sx.p.background5(), Rc::new(move |_t: &mut Tree| p.resolve_conflict(false)))
    };
    tree.set_anchor(keep, Anchor::BOTTOM_LEFT);
    tree.set_origin(keep, Anchor::BOTTOM_LEFT);
    tree.set_position(keep, v2(16.0, -14.0));
    let apply = {
        let p = panel_handle(panel);
        button(tree, input, sx, card, "Apply new", v2(180.0, 36.0), sx.p.highlight2(), Rc::new(move |_t: &mut Tree| p.resolve_conflict(true)))
    };
    tree.set_anchor(apply, Anchor::BOTTOM_RIGHT);
    tree.set_origin(apply, Anchor::BOTTOM_RIGHT);
    tree.set_position(apply, v2(-16.0, -14.0));
    let (p, last) = (panel_handle(panel), RefCell::new(None::<Option<Conflict>>));
    sx.poll(move |tree| {
        let c = p.conflict();
        if last.borrow().as_ref() == Some(&c) {
            return;
        }
        match &c {
            Some(c) => {
                let (other, name) = if c.side { (p.model.key_right.borrow().clone(), "Left button") } else { (p.model.key_left.borrow().clone(), "Right button") };
                let other_name = if c.side { "Right button" } else { "Left button" };
                tree.set_text(detail, &format!("{other_name}: {} -> none\n{name}: {}", readable_key(&other.label), readable_key(&c.new.label)));
                tree.set_alpha(pop, 1.0);
            }
            None => tree.set_alpha(pop, 0.0),
        }
        *last.borrow_mut() = Some(c);
    });
}

/// A second handle on the panel's shared state, for the closures of its buttons.
fn panel_handle(p: &KeyPanel) -> KeyPanel {
    KeyPanel { root: p.root, shown: p.shown.clone(), listening: p.listening.clone(), pending: p.pending.clone(), message: p.message.clone(), model: p.model.clone(), scroll: p.scroll.clone() }
}

fn sx_p_highlight() -> Color4 {
    Color4::new(0.4, 0.3, 0.7, 1.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readable_names_follow_the_framework() {
        assert_eq!(readable_key("Z"), "Z");
        assert_eq!(readable_key("Semicolon"), ";");
        assert_eq!(readable_key("Backslash"), "\\");
        assert_eq!(readable_key("IntlBackslash"), "\\");
        assert_eq!(readable_key("Escape"), "Esc");
        assert_eq!(readable_key("Space"), "Space");
        assert_eq!(readable_key("1"), "1");
    }
}
