//! `GlobalAction` (the subset the ported components use) and the default bindings of `GlobalActionContainer` that reach them.
//!
//! lazer: osu.Game/Input/Bindings/GlobalActionContainer.cs GlobalActionContainer.globalKeyBindings / inGameKeyBindings, GlobalAction

use osu_ui::*;

/// lazer: GlobalAction (only these; the numbers are this crate's)
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum GlobalAction {
    SelectPrevious,
    SelectNext,
    Select,
    Back,
    PauseGameplay,
}

impl GlobalAction {
    pub const ALL: [GlobalAction; 5] = [GlobalAction::SelectPrevious, GlobalAction::SelectNext, GlobalAction::Select, GlobalAction::Back, GlobalAction::PauseGameplay];

    pub fn id(self) -> u32 {
        self as u32
    }

    pub fn from_id(id: u32) -> GlobalAction {
        GlobalAction::ALL.into_iter().find(|a| a.id() == id).unwrap_or_else(|| panic!("unknown GlobalAction {id}"))
    }

    /// `GlobalAction.ToString()`
    pub fn name(self) -> &'static str {
        match self {
            GlobalAction::SelectPrevious => "SelectPrevious",
            GlobalAction::SelectNext => "SelectNext",
            GlobalAction::Select => "Select",
            GlobalAction::Back => "Back",
            GlobalAction::PauseGameplay => "PauseGameplay",
        }
    }
}

/// The bindings of a `GlobalActionContainer` (`matchingMode: KeyCombinationMatchingMode.Modifiers`), highest priority first. Only the
/// bindings of the keys these actions use; `shortcut:` the rest of `DefaultKeyBindings` is added when a screen needs it.
pub fn global_action_bindings() -> KeyBindingSet {
    let key = |name: &str| InputKey::Key(Key::parse(name));
    let b = |keys: &[InputKey], a: GlobalAction| KeyBinding::new(keys, a.id());
    let mut set = KeyBindingSet::new(
        vec![
            // globalKeyBindings
            b(&[key("Up")], GlobalAction::SelectPrevious),
            b(&[key("Down")], GlobalAction::SelectNext),
            b(&[key("Space")], GlobalAction::Select),
            b(&[key("Enter")], GlobalAction::Select),
            b(&[key("Escape")], GlobalAction::Back),
            // inGameKeyBindings
            b(&[InputKey::Mouse(MouseButton::Middle)], GlobalAction::PauseGameplay),
        ],
        SimultaneousBindingMode::None,
        KeyCombinationMatchingMode::Modifiers,
    );
    // lazer: GlobalActionContainer.Prioritised => true
    set.prioritised = true;
    set
}
