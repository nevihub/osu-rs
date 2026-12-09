//! `GlobalAction` (the subset the ported components use) and the default bindings of `GlobalActionContainer` that reach them.
//!
//! lazer: osu.Game/Input/Bindings/GlobalActionContainer.cs GlobalActionContainer.globalKeyBindings / inGameKeyBindings, GlobalAction

use crate::song_select::carousel::Action;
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

// ---- the song select's table (the numbers are the song select's own: they index `SONG_SELECT_ACTIONS`) ----

/// lazer: the `GlobalAction`s of the keys the song select uses (the numbers are this slice's; `GlobalActionContainer` binds Right and Left to the editor
/// and replay seeks before the carousel's `ActivateNextSet` / `ActivatePreviousSet`).
pub const SONG_SELECT_ACTIONS: [(&str, Option<Action>); 15] = [
    ("SelectPrevious", Some(Action::SelectPrevious)),
    ("SelectNext", Some(Action::SelectNext)),
    ("Select", Some(Action::Select)),
    ("Back", None),
    ("ActivateNextSet", Some(Action::ActivateNextSet)),
    ("ActivatePreviousSet", Some(Action::ActivatePreviousSet)),
    ("EditorSeekForwards", None),
    ("SeekReplayForward", None),
    ("EditorSeekBackwards", None),
    ("SeekReplayBackward", None),
    // lazer: GlobalActionContainer.songSelectKeyBindings (appended: the indices above are stored ids too)
    ("ExpandPreviousGroup", Some(Action::ExpandPreviousGroup)),
    ("ExpandNextGroup", Some(Action::ExpandNextGroup)),
    ("ToggleCurrentGroup", Some(Action::ToggleCurrentGroup)),
    ("IncreaseModSpeed", Some(Action::IncreaseModSpeed)),
    ("DecreaseModSpeed", Some(Action::DecreaseModSpeed)),
];

pub fn song_select_action_name(id: u32) -> &'static str {
    SONG_SELECT_ACTIONS[id as usize].0
}

pub fn song_select_action_of(id: u32) -> Option<Action> {
    SONG_SELECT_ACTIONS[id as usize].1
}

/// The bindings of the `GlobalActionContainer` that reach the song select, highest priority first.
/// shortcut: only the keys of the navigation script; the rest of `DefaultKeyBindings` is added when the app wires more keys.
pub fn song_select_bindings() -> KeyBindingSet {
    let key = |name: &str| InputKey::Key(Key::parse(name));
    let b = |name: &str, a: u32| KeyBinding::new(&[key(name)], a);
    // lazer: GlobalActionContainer.songSelectKeyBindings (Shift+arrows and Control+arrows combinations)
    let with = |modifier: InputKey, name: &str, a: u32| KeyBinding::new(&[modifier, key(name)], a);
    let mut set = KeyBindingSet::new(
        vec![
            b("Up", 0),
            b("Down", 1),
            b("Space", 2),
            b("Enter", 2),
            b("Escape", 3),
            b("Right", 6),
            b("Right", 7),
            b("Right", 4),
            with(InputKey::Shift, "Right", 11),
            b("Left", 8),
            b("Left", 9),
            b("Left", 5),
            with(InputKey::Shift, "Left", 10),
            with(InputKey::Shift, "Enter", 12),
            with(InputKey::Control, "Up", 13),
            with(InputKey::Control, "Down", 14),
        ],
        SimultaneousBindingMode::None,
        KeyCombinationMatchingMode::Modifiers,
    );
    set.prioritised = true;
    set
}
