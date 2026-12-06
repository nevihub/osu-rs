//! The key configuration sub-panel ("Configure..." of the Input section): the osu! left and right button of the ruleset's key bindings.
//!
//! lazer: osu.Game/Overlays/KeyBinding/KeyBindingPanel.cs, KeyBindingRow.cs (one row per binding: the action name and the key, a click
//! on the key waits for the next key press, the revert button puts the default back).
//!
//! shortcut: only the two osu! gameplay buttons are listed (the only key settings osu-rs has); the panel has no scroll, no section list
//! and no "Reset all": each row's own revert button puts its default back. A key that does not map to a physical key (`key_resolver`
//! returns `None`) is ignored.

use super::form::*;
use super::model::{KeyChoice, SettingsModel};
use crate::hover::{add_hover_sounds, HoverSampleSet};
use crate::song_select::ui::*;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

fn pad(top: f32, right: f32, bottom: f32, left: f32) -> MarginPadding {
    MarginPadding { top, right, bottom, left }
}

/// Maps a framework key to the physical key the app binds (scan code and label); `None` when it cannot be bound.
pub type KeyResolver = Rc<dyn Fn(&Key) -> Option<KeyChoice>>;

pub struct KeyPanel {
    pub root: NodeId,
    shown: Rc<Cell<bool>>,
    listening: Rc<Cell<Option<bool>>>,
}

impl KeyPanel {
    pub fn is_shown(&self) -> bool {
        self.shown.get()
    }

    /// A key row waits for the next key press.
    pub fn is_listening(&self) -> bool {
        self.listening.get().is_some()
    }

    /// `KeyBindingPanel.Show`
    pub fn show(&self, tree: &mut Tree) {
        self.shown.set(true);
        // lazer shows its key binding overlay above the settings; here the panel is a child of the content, so it moves to the end of the
        // children (drawn last) once it is wanted. (Hidden at the build it keeps the child index lazer's tree has.)
        tree.change_child_depth(self.root, -1.0);
        tree.apply_op(self.root, Op::FadeIn { duration: 200.0, easing: Easing::OutQuint });
    }

    pub fn hide(&self, tree: &mut Tree) {
        self.shown.set(false);
        self.listening.set(None);
        tree.apply_op(self.root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
    }
}

pub fn build_key_panel(tree: &mut Tree, input: &mut InputManager, sx: &Sx, parent: NodeId, model: &Rc<SettingsModel>, resolver: KeyResolver) -> KeyPanel {
    let root = named(tree, parent, "KeyBindingPanel");
    tree.set_relative_size_axes(root, Axes::BOTH);
    tree.set_width(root, 1.0);
    tree.set_height(root, 1.0);
    tree.set_alpha(root, 0.0);
    tree.set_input(root, InputProps { handle_positional_input: true, handle_non_positional_input: true, accepts_focus: true, ..InputProps::DEFAULT });
    let bg = fill_box(tree, root);
    tree.set_colour(bg, col(sx.p.background4()));
    let col_flow = vflow(tree, root);
    tree.set_padding(col_flow, pad(20.0, 22.0, 20.0, 12.0));
    tree.set_spacing(col_flow, v2(0.0, 8.0));
    let title = text(tree, col_flow, "Key configuration", font(Typeface::TorusAlternate, 30.0, FontWeight::Regular));
    let _ = title;
    let hint = text(tree, col_flow, "Click a key, then press the new one. Escape cancels.", font(Typeface::Torus, 14.0, FontWeight::Regular));
    tree.set_colour(hint, col(sx.p.content2()));
    let listening: Rc<Cell<Option<bool>>> = Rc::new(Cell::new(None));
    let shown = Rc::new(Cell::new(false));
    let panel = KeyPanel { root, shown: shown.clone(), listening: listening.clone() };

    for (left, label) in [(true, "osu! left button"), (false, "osu! right button")] {
        let row = named(tree, col_flow, "KeyBindingRow");
        tree.set_relative_size_axes(row, Axes::X);
        tree.set_width(row, 1.0);
        tree.set_height(row, 40.0);
        let rb = fill_box(tree, row);
        tree.set_colour(rb, col(sx.p.background5()));
        let name = text(tree, row, label, font(Typeface::Torus, 16.0, FontWeight::Regular));
        anchor_origin(tree, name, Anchor::CENTRE_LEFT);
        tree.set_x(name, 10.0);
        // the key button
        let key = named(tree, row, "KeyButton");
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
        {
            let (l, m, res) = (listening.clone(), model.clone(), resolver.clone());
            input.set_handler(
                key,
                Box::new(move |tree, ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        l.set(Some(left));
                        ctx.change_focus(Some(key));
                        let _ = tree;
                        true
                    }
                    EventKind::KeyDown { key: k, repeat: false } if l.get() == Some(left) => {
                        if k.name() == "Escape" {
                            l.set(None);
                            return true;
                        }
                        if let Some(choice) = res(k) {
                            m.push_key_change(left, choice);
                            l.set(None);
                        }
                        true
                    }
                    EventKind::FocusLost { .. } => {
                        if l.get() == Some(left) {
                            l.set(None);
                        }
                        false
                    }
                    _ => false,
                }),
            );
        }
        // the revert button of the row
        let rev = named(tree, row, "RevertToDefaultButton");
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
            let m = model.clone();
            input.set_handler(
                rev,
                Box::new(move |_tree, _ctx, ev| match &ev.kind {
                    EventKind::Click { button: MouseButton::Left, .. } => {
                        let d = if left { m.default_keys().0.clone() } else { m.default_keys().1.clone() };
                        m.push_key_change(left, d);
                        true
                    }
                    _ => false,
                }),
            );
        }
        let (l, m) = (listening.clone(), model.clone());
        let last: RefCell<Option<(KeyChoice, bool)>> = RefCell::new(None);
        sx.poll(move |tree| {
            let k = (if left { m.key_left.borrow().clone() } else { m.key_right.borrow().clone() }, l.get() == Some(left));
            if last.borrow().as_ref() == Some(&k) {
                return;
            }
            tree.set_text(kt, if k.1 { "Press a key..." } else { &k.0.label });
            let default = if left { &m.default_keys().0 } else { &m.default_keys().1 };
            tree.set_alpha(rev, if &k.0 == default { 0.0 } else { 1.0 });
            tree.set_colour(kb, col(if k.1 { sx_p_highlight() } else { Color4::new(0.0, 0.0, 0.0, 0.0) }));
            *last.borrow_mut() = Some(k);
        });
    }
    // the back button
    let back = named(tree, col_flow, "BackButton");
    tree.set_size(back, v2(120.0, 36.0));
    tree.set_masking(back, true);
    tree.set_corner_radius(back, 5.0);
    let bb = fill_box(tree, back);
    tree.set_colour(bb, col(sx.p.highlight2()));
    let bt = text(tree, back, "Back", font(Typeface::Torus, 16.0, FontWeight::SemiBold));
    anchor_origin(tree, bt, Anchor::CENTRE);
    tree.set_input(back, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    add_hover_sounds(tree, input, back, HoverSampleSet::Button, true, sx.playback.clone(), Rc::new(Cell::new(true)));
    let (l2, sh2) = (listening.clone(), shown.clone());
    input.set_handler(
        back,
        Box::new(move |tree, _ctx, ev| match &ev.kind {
            EventKind::Click { button: MouseButton::Left, .. } => {
                l2.set(None);
                sh2.set(false);
                tree.apply_op(root, Op::FadeOut { duration: 200.0, easing: Easing::OutQuint });
                true
            }
            _ => false,
        }),
    );
    panel
}

fn sx_p_highlight() -> Color4 {
    Color4::new(0.4, 0.3, 0.7, 1.0)
}
