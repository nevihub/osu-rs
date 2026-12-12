//! IME routing of the mod select overlay (`TextBox` composition/result callbacks): one IME event goes to the box
//! that `text_input` would give typed text to — the open preset popover's focused field, the focused seed
//! (number) box, the open dropdown's search bar, else the search box. Kept out of `overlay.rs` (the line limit).

use super::overlay::{ModSelect, PresetPopover};
use crate::report::Reporter;
use osu_ui::{ImeEvent, Tree, Vec2};

impl ModSelect {
    /// One IME event while the overlay is open, routed like `text_input`.
    pub fn ime(&mut self, tree: &mut Tree, event: &ImeEvent, to: &mut dyn Reporter) {
        match self.preset_popover.clone() {
            Some(PresetPopover::Add(ui)) => {
                ui.ime(tree, event, to);
                return;
            }
            Some(PresetPopover::Edit(ui)) => {
                ui.ime(tree, event, to);
                return;
            }
            None => {}
        }
        let seed = self.custom.seed_focus.borrow().clone();
        if let Some(sb) = seed {
            sb.ime(tree, event, to);
            return;
        }
        if let Some(dd) = self.open_dropdown() {
            dd.ime(tree, event, to);
            return;
        }
        let before = self.search.text();
        self.search.ime(tree, event, to);
        if self.search.text() != before {
            self.apply_search_term(tree);
        }
    }

    /// The IME candidate-window rectangle of the box that would take IME events, if it has the focus.
    pub fn ime_rect(&self, tree: &Tree) -> Option<(Vec2, Vec2)> {
        match &self.preset_popover {
            Some(PresetPopover::Add(ui)) => return ui.ime_rect(tree),
            Some(PresetPopover::Edit(ui)) => return ui.ime_rect(tree),
            None => {}
        }
        if let Some(sb) = self.custom.seed_focus.borrow().clone() {
            return sb.ime_rect(tree);
        }
        if let Some(dd) = self.open_dropdown() {
            return dd.ime_rect(tree);
        }
        self.search.ime_rect(tree)
    }
}
