//! The state machine both of lazer's dropdowns (the song select's `ShearedDropdown`, the mod customisation's `ModSettingsEnumDropdown`, both an
//! `OsuDropdown`) share: the menu is open or closed, one row is selected, one is preselected (the one the keyboard moves and a hover
//! sets), rows can be disabled, and what the user did since the owner last looked.
//!
//! lazer: osu-framework Graphics/UserInterface/Dropdown.cs (`DropdownMenu.PreselectItem`, `OnKeyDown`, `CommitPreselection`,
//! `selectionKeyPressed`, `Back`), Menu.cs (`Toggle`, `State`)
//!
//! The owners draw (they differ in how); this is what they agree on.

use std::cell::{Cell, RefCell};

/// What a dropdown's pointer and keyboard leave for its owner.
#[derive(Default)]
pub struct DropState {
    pub open: Cell<bool>,
    /// the user opened, hovered or chose something: until then a menu keeps the look the oracle shows for the unopened one
    pub touched: Cell<bool>,
    pub selected: Cell<usize>,
    /// the row under the pointer
    pub hovered: Cell<Option<usize>>,
    /// lazer: `DropdownMenu.PreselectedItem` (a hover and the Up and Down keys set it; closing the menu clears it)
    pub preselected: Cell<Option<usize>>,
    pub changed: Cell<bool>,
    /// rows greyed out: they show but cannot be chosen
    pub disabled: RefCell<Vec<bool>>,
    /// the number of rows
    pub count: Cell<usize>,
    /// lazer: `OsuDropdownMenu.AnimateOpen` / `AnimateClose` play a sample; the owner that wants them sets this, and takes them with
    /// `take_samples` after each input
    pub report_samples: Cell<bool>,
    samples: RefCell<Vec<&'static str>>,
}

/// The keys a dropdown takes while its menu is open (`DropdownMenu.OnKeyDown`, the search bar's commit, `Back`).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NavKey {
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    /// the search box's `OnCommit`: `CommitPreselection`, then `CloseMenu`
    Enter,
    /// `Back`: the open menu closes
    Escape,
}

impl DropState {
    pub fn is_disabled(&self, i: usize) -> bool {
        self.disabled.borrow().get(i).copied().unwrap_or(false)
    }

    /// `Menu.Toggle`
    pub fn toggle(&self) {
        if self.open.get() {
            self.close();
        } else {
            self.open();
        }
    }

    /// `Menu.State = Open`
    pub fn open(&self) {
        let was = self.open.replace(true);
        self.touched.set(true);
        if !was && self.report_samples.get() {
            self.samples.borrow_mut().push("UI/dropdown-open");
        }
    }

    /// `Menu.State = Closed` (`clearPreselection`)
    pub fn close(&self) {
        let was = self.open.replace(false);
        self.touched.set(true);
        self.preselected.set(None);
        if was && self.report_samples.get() {
            self.samples.borrow_mut().push("UI/dropdown-close");
        }
    }

    /// The samples the menu played since the last call (`UI/dropdown-open`, `UI/dropdown-close`), if `report_samples` is on.
    pub fn take_samples(&self) -> Vec<&'static str> {
        std::mem::take(&mut *self.samples.borrow_mut())
    }

    /// `DrawableDropdownMenuItem.OnHover`: `PreselectionRequested`
    pub fn row_hover(&self, i: usize) {
        self.hovered.set(Some(i));
        self.touched.set(true);
        self.preselected.set(Some(i));
    }

    pub fn row_hover_lost(&self, i: usize) {
        if self.hovered.get() == Some(i) {
            self.hovered.set(None);
        }
    }

    /// A click on row `i`: chooses it and closes the menu, unless the row is disabled. Returns whether the value changed.
    pub fn row_click(&self, i: usize) -> bool {
        if self.is_disabled(i) {
            return false;
        }
        let changed = self.selected.get() != i;
        self.selected.set(i);
        self.changed.set(true);
        self.close();
        changed
    }

    /// `DropdownMenu.PreselectedItem`: the preselected row, or the selected one
    pub fn preselected_or_selected(&self) -> usize {
        self.preselected.get().unwrap_or(self.selected.get())
    }

    /// `DropdownMenu.PreselectItem(int index)`: clamped to the rows.
    pub fn preselect(&self, index: i64) {
        let n = self.count.get() as i64;
        if n == 0 {
            return;
        }
        self.preselected.set(Some(index.clamp(0, n - 1) as usize));
    }

    /// `IDropdown.CommitPreselection`: the preselected row becomes the value.
    pub fn commit_preselection(&self) -> bool {
        if self.count.get() == 0 {
            return false;
        }
        let i = self.preselected_or_selected();
        if self.is_disabled(i) {
            return false;
        }
        let changed = self.selected.get() != i;
        self.selected.set(i);
        self.changed.set(true);
        changed
    }

    /// `Dropdown.selectionKeyPressed`: the header's Up and Down (with the pointer over it, the menu closed) move the value one row.
    pub fn step_selection(&self, by: i64) {
        let n = self.count.get() as i64;
        if n == 0 {
            return;
        }
        let at = (self.selected.get() as i64 + by).clamp(0, n - 1) as usize;
        if !self.is_disabled(at) && at != self.selected.get() {
            self.selected.set(at);
            self.changed.set(true);
            self.touched.set(true);
        }
    }

    /// A key while the menu is open. Returns whether it was handled.
    pub fn key(&self, key: NavKey) -> bool {
        let n = self.count.get() as i64;
        let at = self.preselected_or_selected() as i64;
        match key {
            NavKey::Up => {
                self.preselect(at - 1);
                true
            }
            NavKey::Down => {
                self.preselect(at + 1);
                true
            }
            NavKey::PageUp => {
                if at == 0 {
                    self.preselect(at - n);
                } else {
                    self.preselect(0);
                }
                true
            }
            NavKey::PageDown => {
                if at == n - 1 {
                    self.preselect(at + n);
                } else {
                    self.preselect(n - 1);
                }
                true
            }
            NavKey::Home => {
                self.preselect(0);
                true
            }
            NavKey::End => {
                self.preselect(n - 1);
                true
            }
            NavKey::Enter => {
                self.commit_preselection();
                self.close();
                true
            }
            NavKey::Escape => {
                self.close();
                true
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> DropState {
        let s = DropState::default();
        s.count.set(3);
        s
    }

    #[test]
    fn keys_move_the_preselection_and_enter_commits() {
        let s = three();
        s.open();
        s.key(NavKey::Down);
        assert_eq!(s.preselected.get(), Some(1));
        s.key(NavKey::Down);
        s.key(NavKey::Down);
        assert_eq!(s.preselected.get(), Some(2));
        s.key(NavKey::Enter);
        assert_eq!(s.selected.get(), 2);
        assert!(!s.open.get());
        assert_eq!(s.preselected.get(), None);
        assert!(s.changed.get());
    }

    #[test]
    fn hover_preselects_and_a_disabled_row_cannot_be_chosen() {
        let s = three();
        *s.disabled.borrow_mut() = vec![false, true, false];
        s.open();
        s.row_hover(1);
        assert_eq!(s.preselected.get(), Some(1));
        assert!(!s.row_click(1));
        assert!(s.open.get());
        assert!(s.row_click(2));
        assert_eq!(s.selected.get(), 2);
    }

    #[test]
    fn header_arrows_step_the_value() {
        let s = three();
        s.step_selection(1);
        s.step_selection(1);
        s.step_selection(1);
        assert_eq!(s.selected.get(), 2);
        s.step_selection(-1);
        assert_eq!(s.selected.get(), 1);
    }
}
