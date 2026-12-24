//! Where the carousel keeps its search index: a play lets it go, the menu makes it again off the window thread.
//! Whoever asks for it gets one made from the carousel's own sets, however far that work is.

use super::data::SetInfo;
use super::filter::SearchIndex;
use std::sync::Arc;
use std::thread::{Builder, JoinHandle};

/// At most one of the two is there; neither while the index is let go. A rebuild belongs to the slot that started it, so a
/// release or a new library (a new carousel) forgets it and its result can never be taken for other sets.
pub(super) struct IndexSlot {
    ready: Option<SearchIndex>,
    building: Option<JoinHandle<SearchIndex>>,
}

impl IndexSlot {
    pub fn new(sets: &[SetInfo]) -> IndexSlot {
        IndexSlot { ready: Some(SearchIndex::new(sets)), building: None }
    }

    /// The index of `sets`: waits for a rebuild that is under way, and builds here when there is none (or it failed).
    pub fn get(&mut self, sets: &[SetInfo]) -> &mut SearchIndex {
        let building = &mut self.building;
        self.ready.get_or_insert_with(|| building.take().and_then(|b| b.join().ok()).unwrap_or_else(|| SearchIndex::new(sets)))
    }

    /// Lets the index go.
    pub fn release(&mut self) {
        (self.ready, self.building) = (None, None);
    }

    pub fn wanted(&self) -> bool {
        self.ready.is_some() || self.building.is_some()
    }

    /// Starts making a released index again. Nothing to do when it is there or on its way.
    pub fn rebuild(&mut self, sets: &[SetInfo]) {
        if !self.wanted() {
            let sets: Vec<_> = sets.iter().map(|s| Arc::clone(&s.info)).collect();
            // without a thread the next `get` builds it
            self.building = Builder::new().name("search-index".into()).spawn(move || SearchIndex::new(&sets)).ok();
        }
    }
}

#[cfg(test)]
#[path = "../../tests/it/search_index_slot.rs"]
mod tests;
