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
    /// lazer: `DropdownSearchBar.SearchTerm` (what is typed into the open menu)
    search: RefCell<String>,
    /// the text of each row (`DrawableMenuItem.FilterTerms`)
    labels: RefCell<Vec<String>>,
    /// lazer: `DrawableDropdownMenuItem.MatchingFilter` of each row; empty = every row
    matching: RefCell<Vec<bool>>,
    /// the search term or the rows changed since the owner last laid the rows out (`SearchContainer.Filter`)
    filter_changed: Cell<bool>,
    /// the row `PreselectItem` moved to, for the owner to scroll into view (`ContentContainer.ScrollIntoView`)
    scroll_to: Cell<Option<usize>>,
    /// lazer: `DrawableCollectionMenuItem.addOrRemoveButton` clicks (row indices; only the collection dropdown has them)
    collection_toggles: RefCell<Vec<usize>>,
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
    /// The rows' texts: also the number of rows (`Items`). Clears the filter.
    pub fn set_labels(&self, labels: &[String]) {
        self.count.set(labels.len());
        *self.labels.borrow_mut() = labels.to_vec();
        self.matching.borrow_mut().clear();
        self.search.borrow_mut().clear();
        self.filter_changed.set(true);
    }

    /// The search term (`DropdownSearchBar.SearchTerm`).
    pub fn search_text(&self) -> String {
        self.search.borrow().clone()
    }

    /// lazer: `Dropdown.Header.SearchTerm` -> `Menu.SearchTerm` -> `SearchContainer.performFilter`: every space separated word has to be in
    /// the text of the row (`string.Contains`, ordinal, ignoring case), then `Dropdown.filterCompleted`: a term preselects the first visible
    /// row, no term clears the preselection.
    // shortcut: `SearchContainer` filters on its next `Update`; this filters at once, so a key and its filter land in the same frame
    pub fn set_search(&self, term: &str) {
        if *self.search.borrow() == term {
            return;
        }
        *self.search.borrow_mut() = term.to_string();
        let words: Vec<String> = term.split(' ').filter(|w| !w.is_empty()).map(str::to_lowercase).collect();
        let matching: Vec<bool> = if words.is_empty() {
            Vec::new()
        } else {
            self.labels.borrow().iter().map(|l| {
                let l = l.to_lowercase();
                words.iter().all(|w| l.contains(w.as_str()))
            }).collect()
        };
        *self.matching.borrow_mut() = matching;
        self.filter_changed.set(true);
        if term.is_empty() {
            self.preselected.set(None);
        } else {
            self.preselect(0);
        }
    }

    /// `Dropdown.Back`: the search term is cleared first. Returns whether it was.
    pub fn clear_search(&self) -> bool {
        if self.search.borrow().is_empty() {
            return false;
        }
        self.set_search("");
        true
    }

    /// Whether row `i` passes the search (`MatchingFilter`).
    pub fn is_visible(&self, i: usize) -> bool {
        self.matching.borrow().get(i).copied().unwrap_or(true)
    }

    /// The rows that pass the search, in order (`DropdownMenu.VisibleMenuItems`).
    pub fn visible_rows(&self) -> Vec<usize> {
        (0..self.count.get()).filter(|&i| self.is_visible(i)).collect()
    }

    /// Takes the "filter changed" flag.
    pub fn take_filter_changed(&self) -> bool {
        self.filter_changed.replace(false)
    }

    /// The row to scroll into view since the last call.
    pub fn take_scroll_to(&self) -> Option<usize> {
        self.scroll_to.take()
    }

    /// A click on a collection row's +/- button (`NoFocusChangeIconButton.Action`).
    pub fn push_collection_toggle(&self, row: usize) {
        self.collection_toggles.borrow_mut().push(row);
    }

    /// The +/- clicks since the last call, oldest first.
    pub fn take_collection_toggles(&self) -> Vec<usize> {
        std::mem::take(&mut *self.collection_toggles.borrow_mut())
    }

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
        // `DropdownSearchBar.onMenuStateChanged`: the search term is reset when the menu closes
        if !self.search.borrow().is_empty() {
            *self.search.borrow_mut() = String::new();
            self.matching.borrow_mut().clear();
            self.filter_changed.set(true);
        }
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
        self.preselect_row(i);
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
        self.select_row(i);
        self.close();
        changed
    }

    /// `DropdownMenu.PreselectedItem`: the visible row that is preselected, else the visible one that is selected.
    pub fn preselected_or_selected(&self) -> Option<usize> {
        self.preselected.get().filter(|&i| self.is_visible(i)).or_else(|| Some(self.selected.get()).filter(|&i| self.is_visible(i)))
    }

    /// `DropdownMenu.PreselectItem(int index)`: `index` counts the visible rows, clamped to them; no visible row clears the preselection.
    pub fn preselect(&self, index: i64) {
        let vis = self.visible_rows();
        match vis.len() {
            0 => self.preselected.set(None),
            n => {
                let row = vis[index.clamp(0, n as i64 - 1) as usize];
                self.preselect_row(row);
            }
        }
    }

    /// `DropdownMenu.PreselectItem(item)`: the owner scrolls a newly preselected row into view.
    pub fn preselect_row(&self, row: usize) {
        if self.preselected.get() != Some(row) {
            self.scroll_to.set(Some(row));
        }
        self.preselected.set(Some(row));
    }

    /// `IDropdown.CommitPreselection`: the preselected row becomes the value.
    pub fn commit_preselection(&self) -> bool {
        let Some(i) = self.preselected_or_selected() else { return false };
        if self.is_disabled(i) {
            return false;
        }
        let changed = self.selected.get() != i;
        self.select_row(i);
        changed
    }

    /// `DropdownMenu.SelectItem`: the row that becomes the selected one is scrolled into view.
    fn select_row(&self, i: usize) {
        if self.selected.get() != i {
            self.scroll_to.set(Some(i));
        }
        self.selected.set(i);
        self.changed.set(true);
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

    /// A key while the menu is open. Returns whether it was handled (PageUp, PageDown, Home and End are the owner's: they scroll).
    ///
    /// lazer: `OsuDropdownMenu.OnPressed(GlobalAction.SelectPrevious / SelectNext)`: the moves count the visible rows, and `IndexOf(null)`
    /// is -1 when the preselected and the selected row are both filtered away.
    pub fn key(&self, key: NavKey) -> bool {
        let vis = self.visible_rows();
        let n = vis.len() as i64;
        let at = self.preselected_or_selected().and_then(|r| vis.iter().position(|&v| v == r)).map_or(-1, |p| p as i64);
        let moves = n > 0;
        match key {
            NavKey::Up if moves => self.preselect(at - 1),
            NavKey::Down if moves => self.preselect(at + 1),
            NavKey::Enter => {
                self.commit_preselection();
                self.close();
            }
            // `Dropdown.Back`: the search term first, then the menu
            NavKey::Escape => {
                if !self.clear_search() {
                    self.close();
                }
            }
            NavKey::Up | NavKey::Down => {}
            // the menu's `OsuScrollContainer` takes these first: `ScrollContainer.OnKeyDown` (PageUp, PageDown: one page) and the
            // `PlatformAction`s `MoveBackwardLine` / `MoveForwardLine` (Home, End: `ScrollToStart` / `ScrollToEnd`); the owner scrolls
            // (PROVEN: reference/golden/ui/events/song-select-dropdown.json, the trace of PageDown and End)
            NavKey::PageUp | NavKey::PageDown | NavKey::Home | NavKey::End => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn three() -> DropState {
        let s = DropState::default();
        s.set_labels(&["Alpha".to_string(), "Beta".to_string(), "Gamma".to_string()]);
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

    #[test]
    fn typing_filters_the_rows_and_preselects_the_first() {
        let s = three();
        s.open();
        s.set_search("a");
        assert_eq!(s.visible_rows(), vec![0, 1, 2]);
        s.set_search("et");
        assert_eq!(s.visible_rows(), vec![1]);
        assert_eq!(s.preselected.get(), Some(1));
        s.set_search("m b");
        assert!(s.visible_rows().is_empty());
        s.set_search("AMM");
        assert_eq!(s.visible_rows(), vec![2]);
        s.key(NavKey::Enter);
        assert_eq!(s.selected.get(), 2);
        assert!(s.search_text().is_empty(), "closing resets the search");
        assert_eq!(s.visible_rows().len(), 3);
    }

    #[test]
    fn keys_move_over_the_visible_rows_and_escape_clears_the_search_first() {
        let s = three();
        s.open();
        s.set_search("m");
        assert_eq!(s.visible_rows(), vec![2]);
        s.key(NavKey::Up);
        assert_eq!(s.preselected.get(), Some(2));
        s.set_search("a");
        s.key(NavKey::Down);
        assert_eq!(s.preselected.get(), Some(1));
        assert!(s.key(NavKey::Escape));
        assert!(s.open.get(), "the first Escape clears the term");
        assert!(s.search_text().is_empty());
        s.key(NavKey::Escape);
        assert!(!s.open.get());
    }
}
