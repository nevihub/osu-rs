//! `SelectionCycleFillFlowContainer<DialogButton>`: a vertical flow of buttons with one selected, cycled with next/previous and
//! following the buttons' own `State`.
//!
//! lazer: osu.Game/Graphics/Containers/SelectionCycleFillFlowContainer.cs SelectionCycleFillFlowContainer

use crate::button::{DialogButton, SelectionState};
use osu_ui::*;
use std::cell::RefCell;
use std::rc::Rc;

struct Inner {
    node: NodeId,
    buttons: Vec<DialogButton>,
    selected_index: Option<usize>,
}

/// A selection cycle container in the tree. Cloning gives another handle to the same container.
#[derive(Clone)]
pub struct SelectionCycle {
    inner: Rc<RefCell<Inner>>,
}

impl SelectionCycle {
    /// Wraps the flow node `node` (the caller sets its layout properties).
    pub fn new(node: NodeId) -> SelectionCycle {
        SelectionCycle { inner: Rc::new(RefCell::new(Inner { node, buttons: Vec::new(), selected_index: None })) }
    }

    pub fn node(&self) -> NodeId {
        self.inner.borrow().node
    }

    /// `Count`
    pub fn count(&self) -> usize {
        self.inner.borrow().buttons.len()
    }

    /// `this[index]`
    pub fn button(&self, index: usize) -> DialogButton {
        self.inner.borrow().buttons[index].clone()
    }

    /// `Selected`: the selected button, if the index is valid.
    pub fn selected(&self) -> Option<DialogButton> {
        let i = self.inner.borrow();
        i.selected_index.filter(|s| *s < i.buttons.len()).map(|s| i.buttons[s].clone())
    }

    /// The index of the selected button, `-1` for none (the oracle's `selected_button` probe).
    pub fn selected_index(&self) -> i32 {
        self.inner.borrow().selected_index.map_or(-1, |i| i as i32)
    }

    /// `Add(drawable)`: the button is a child of the flow already (the caller added it with the flow as parent); this subscribes the
    /// container to its `StateChanged`.
    pub fn add(&self, button: DialogButton) {
        self.inner.borrow_mut().buttons.push(button.clone());
        let me = self.clone();
        let b = button.clone();
        button.subscribe(move |tree, state| me.selection_changed(tree, &b, state));
    }

    fn index_of(&self, b: &DialogButton) -> Option<usize> {
        self.inner.borrow().buttons.iter().position(|x| x.node() == b.node())
    }

    /// `SelectNext`
    pub fn select_next(&self, tree: &mut Tree) {
        let (sel, count) = {
            let i = self.inner.borrow();
            (i.selected_index, i.buttons.len())
        };
        match sel {
            Some(s) if s != count - 1 => self.set_selected(tree, Some(s + 1)),
            _ => self.set_selected(tree, Some(0)),
        }
    }

    /// `SelectPrevious`
    pub fn select_previous(&self, tree: &mut Tree) {
        let (sel, count) = {
            let i = self.inner.borrow();
            (i.selected_index, i.buttons.len())
        };
        match sel {
            Some(s) if s != 0 => self.set_selected(tree, Some(s - 1)),
            _ => self.set_selected(tree, Some(count - 1)),
        }
    }

    /// `Deselect`
    pub fn deselect(&self, tree: &mut Tree) {
        self.set_selected(tree, None);
    }

    /// `Select(item)`
    pub fn select(&self, tree: &mut Tree, item: &DialogButton) {
        match self.index_of(item) {
            Some(i) => self.set_selected(tree, Some(i)),
            None => self.set_selected(tree, None),
        }
    }

    fn set_selected(&self, tree: &mut Tree, value: Option<usize>) {
        let previous = self.inner.borrow().selected_index;
        if previous == value {
            return;
        }
        // Deselect the previously-selected button
        if let Some(p) = previous {
            let b = self.button(p);
            b.set_state(tree, SelectionState::NotSelected);
        }
        self.inner.borrow_mut().selected_index = value;
        // Select the newly-selected button
        if let Some(v) = value {
            let b = self.button(v);
            b.set_state(tree, SelectionState::Selected);
        }
    }

    fn selection_changed(&self, tree: &mut Tree, drawable: &DialogButton, state: SelectionState) {
        if state == SelectionState::NotSelected {
            self.deselect(tree);
        } else {
            self.select(tree, drawable);
        }
    }
}
