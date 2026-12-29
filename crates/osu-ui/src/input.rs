//! Input: the part of osu-framework's input system that lazer's UI uses, driving the drawables of a `Tree`.
//!
//! - `InputManager` (framework: Input/InputManager.cs, MouseButtonEventManager.cs, KeyEventManager.cs, ButtonEventManager.cs,
//!   StateChanges/*): takes scripted `Input`s (mouse position, buttons, keys, scroll), builds the positional and non-positional
//!   input queues from the tree (`Drawable.BuildPositionalInputQueue`, `CompositeDrawable.ReceivePositionalInputAtSubTree`, masking),
//!   and sends hover, mouse, click, double-click, drag, scroll, focus and key events in the framework's order, with its blocking rule
//!   (the first drawable that returns `true` takes the event).
//! - `KeyBindingSet` (framework: Input/Bindings/KeyBindingContainer.cs, KeyCombination.cs): a node with a set of bindings turns key
//!   and mouse presses into actions (a caller-chosen `u32` per action), offered as `KeyBindingPress` / `KeyBindingRelease` /
//!   `KeyBindingScroll` events to the drawables below it that are marked `key_binding_handler`.
//!
//! A drawable's `On...` overrides are a closure per node (`InputManager::set_handler`): `FnMut(&mut Tree, &mut HandlerCtx,
//! &UiEvent) -> bool`, returning the framework's handled flag (events that return nothing in the framework ignore it). What a drawable
//! takes part in (`HandlePositionalInput`, `RequestsFocus`, ...) is `Node::input` (`InputProps`): the framework derives most of it
//! from which methods a class overrides, here the caller says.
//!
//! Event sink: `InputManager::set_sink` receives a `TraceEvent` for every event a closure or key binding is offered, and anything a
//! screen reports itself (`HandlerCtx::report`, `InputManager::report`), so a screen can say which sample it played or which action it
//! ran. The same shape is what the oracle's `framework-fixtures` writes under `events` for the input fixtures (one JSON object per
//! entry: `{"kind", "target", "event", "handled", ...details}`).
//!
//! Text input from the OS keyboard (IME composition and results) arrives as `ImeEvent` and is turned into framework-shaped
//! `ImeUpdate`s by `ImeTranslator` (framework: `TextInputSource` behind `SDLWindowTextInput`); `InputManager::handle_ime`
//! offers them to the focused drawable as `ImeComposition`/`ImeResult` events. Whether the window allows IME at all, and
//! where the candidate window sits, is the window owner's job (`set_ime_allowed`/`set_ime_cursor_area` in winit terms).
//!
//! Not ported (and `todo!` where reachable): touch, tablet, joystick, MIDI, `PassThroughInputManager`, `IsMaskedAway`
//! culling (`shortcut:` positional input already stops at masking containers; it only differs for drawables outside the window),
//! `IRequireHighFrequencyMousePosition`.

use crate::math::Vec2;
use crate::node::*;
use crate::tree::Tree;
use std::collections::HashMap;

// ---- keys and buttons ----

/// framework: osuTK.Input.MouseButton
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum MouseButton {
    Left,
    Middle,
    Right,
    Button1,
    Button2,
}

impl MouseButton {
    pub const ALL: [MouseButton; 5] = [MouseButton::Left, MouseButton::Middle, MouseButton::Right, MouseButton::Button1, MouseButton::Button2];

    pub fn name(self) -> &'static str {
        match self {
            MouseButton::Left => "Left",
            MouseButton::Middle => "Middle",
            MouseButton::Right => "Right",
            MouseButton::Button1 => "Button1",
            MouseButton::Button2 => "Button2",
        }
    }

    pub fn parse(s: &str) -> MouseButton {
        MouseButton::ALL.into_iter().find(|b| b.name() == s).unwrap_or_else(|| panic!("unknown mouse button {s:?}"))
    }
}

const KEY_NAMES: &[&str] = &[
    "Unknown", "ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "WinLeft", "WinRight", "Escape", "Enter", "Space", "Tab", "BackSpace", "Up", "Down", "Left",
    "Right", "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O",
    "P", "Q", "R", "S", "T", "U", "V", "W", "X", "Y", "Z", "Number0", "Number1", "Number2", "Number3", "Number4", "Number5", "Number6", "Number7", "Number8",
    "Number9", "PageUp", "PageDown",
];

/// framework: osuTK.Input.Key (the keys lazer's screens use; the names are the framework's).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub struct Key(pub u16);

impl Key {
    pub const LSHIFT: Key = Key(1);
    pub const RSHIFT: Key = Key(2);
    pub const LCONTROL: Key = Key(3);
    pub const RCONTROL: Key = Key(4);
    pub const LALT: Key = Key(5);
    pub const RALT: Key = Key(6);
    pub const LWIN: Key = Key(7);
    pub const RWIN: Key = Key(8);
    pub const ESCAPE: Key = Key(9);
    pub const ENTER: Key = Key(10);
    pub const SPACE: Key = Key(11);
    pub const TAB: Key = Key(12);

    /// The key called `name` (`"A"`, `"Number1"`, `"Escape"`, `"LShift"`, ...).
    pub fn parse(name: &str) -> Key {
        // the framework's enum has the old osuTK names as aliases (`LShift` is `ShiftLeft`); a key prints as the first of them
        let name = match name {
            "LShift" => "ShiftLeft",
            "RShift" => "ShiftRight",
            "LControl" => "ControlLeft",
            "RControl" => "ControlRight",
            "LAlt" => "AltLeft",
            "RAlt" => "AltRight",
            "LWin" => "WinLeft",
            "RWin" => "WinRight",
            other => other,
        };
        match KEY_NAMES.iter().position(|n| *n == name) {
            Some(i) => Key(i as u16),
            None => panic!("unknown key {name:?}"),
        }
    }

    pub fn name(self) -> &'static str {
        KEY_NAMES.get(self.0 as usize).copied().unwrap_or("Unknown")
    }

    /// framework: InputManager.isModifierKey
    pub fn is_modifier(self) -> bool {
        (1..=8).contains(&self.0)
    }

    fn is_shift(self) -> bool {
        self == Key::LSHIFT || self == Key::RSHIFT
    }
}

/// framework: Input/Bindings/InputKey.cs (what a binding combines: keys, mouse buttons, wheel directions, and the virtual modifiers
/// that stand for both of their physical keys).
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, PartialOrd, Ord)]
pub enum InputKey {
    None,
    Shift,
    Control,
    Alt,
    Super,
    Key(Key),
    Mouse(MouseButton),
    WheelUp,
    WheelDown,
    WheelLeft,
    WheelRight,
}

impl InputKey {
    /// framework: KeyCombination.IsModifierKey
    pub fn is_modifier(self) -> bool {
        match self {
            InputKey::Shift | InputKey::Control | InputKey::Alt | InputKey::Super => true,
            InputKey::Key(k) => k.is_modifier(),
            _ => false,
        }
    }

    fn is_virtual(self) -> bool {
        matches!(self, InputKey::Shift | InputKey::Control | InputKey::Alt | InputKey::Super)
    }

    /// framework: InputKey.GetVirtualKey
    fn virtual_key(self) -> Option<InputKey> {
        match self {
            InputKey::Key(k) => match k {
                Key::LSHIFT | Key::RSHIFT => Some(InputKey::Shift),
                Key::LCONTROL | Key::RCONTROL => Some(InputKey::Control),
                Key::LALT | Key::RALT => Some(InputKey::Alt),
                Key::LWIN | Key::RWIN => Some(InputKey::Super),
                _ => None,
            },
            _ => None,
        }
    }

    /// The key called `name` in the framework's `InputKey` enum (`"Control"`, `"A"`, `"LShift"`, `"MouseLeft"`, `"MouseWheelUp"`, ...).
    pub fn parse(name: &str) -> InputKey {
        match name {
            "None" => InputKey::None,
            "Shift" => InputKey::Shift,
            "Control" => InputKey::Control,
            "Alt" => InputKey::Alt,
            "Super" => InputKey::Super,
            "MouseWheelUp" => InputKey::WheelUp,
            "MouseWheelDown" => InputKey::WheelDown,
            "MouseWheelLeft" => InputKey::WheelLeft,
            "MouseWheelRight" => InputKey::WheelRight,
            n => match n.strip_prefix("Mouse") {
                Some(b) => InputKey::Mouse(MouseButton::parse(b)),
                None => InputKey::Key(Key::parse(match n {
                    "LSuper" => "WinLeft",
                    "RSuper" => "WinRight",
                    other => other,
                })),
            },
        }
    }

    pub fn name(self) -> String {
        match self {
            InputKey::None => "None".into(),
            InputKey::Shift => "Shift".into(),
            InputKey::Control => "Control".into(),
            InputKey::Alt => "Alt".into(),
            InputKey::Super => "Super".into(),
            InputKey::Key(k) => k.name().into(),
            InputKey::Mouse(b) => format!("Mouse{}", b.name()),
            InputKey::WheelUp => "MouseWheelUp".into(),
            InputKey::WheelDown => "MouseWheelDown".into(),
            InputKey::WheelLeft => "MouseWheelLeft".into(),
            InputKey::WheelRight => "MouseWheelRight".into(),
        }
    }
}

/// framework: KeyCombinationMatchingMode
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum KeyCombinationMatchingMode {
    #[default]
    Any,
    Exact,
    Modifiers,
}

/// framework: SimultaneousBindingMode
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum SimultaneousBindingMode {
    #[default]
    None,
    Unique,
    All,
}

/// framework: KeyBinding (a combination and an action)
#[derive(Clone, PartialEq, Debug)]
pub struct KeyBinding {
    pub keys: Vec<InputKey>,
    pub action: u32,
}

impl KeyBinding {
    pub fn new(keys: &[InputKey], action: u32) -> KeyBinding {
        let mut k: Vec<InputKey> = Vec::new();
        for key in keys {
            if !k.contains(key) {
                k.push(*key);
            }
        }
        k.sort();
        KeyBinding { keys: k, action }
    }

    /// framework: KeyCombination.IsPressed / ContainsAll
    fn is_pressed(&self, pressed: &[InputKey], mode: KeyCombinationMatchingMode) -> bool {
        if self.keys == [InputKey::None] {
            return false;
        }
        for k in &self.keys {
            let down = if k.is_virtual() { pressed.iter().any(|p| p.virtual_key() == Some(*k)) } else { pressed.contains(k) };
            if !down {
                return false;
            }
        }
        let contains = |p: &InputKey| self.keys.contains(p) || p.virtual_key().is_some_and(|v| self.keys.contains(&v));
        match mode {
            KeyCombinationMatchingMode::Exact => pressed.iter().all(contains),
            KeyCombinationMatchingMode::Modifiers => pressed.iter().all(|p| !p.is_modifier() || contains(p)),
            KeyCombinationMatchingMode::Any => true,
        }
    }
}

/// The state of a `KeyBindingContainer` (put on a node with `Tree::set_key_bindings`).
#[derive(Clone, Debug)]
pub struct KeyBindingSet {
    pub bindings: Vec<KeyBinding>,
    pub simultaneous: SimultaneousBindingMode,
    pub matching: KeyCombinationMatchingMode,
    /// `KeyBindingContainer.HandleRepeats`
    pub handle_repeats: bool,
    /// `KeyBindingContainer.Prioritised`: the container is offered input before its children (it moves itself to the end of the
    /// back-to-front input queues).
    pub prioritised: bool,
    pressed_bindings: Vec<usize>,
    pressed_actions: Vec<u32>,
    initiating_keys: Vec<InputKey>,
    pressed_input_keys: Vec<InputKey>,
    /// `keyBindingQueues`, per binding
    queues: HashMap<usize, Vec<NodeId>>,
    repeat_queue: Vec<NodeId>,
}

impl KeyBindingSet {
    pub fn new(bindings: Vec<KeyBinding>, simultaneous: SimultaneousBindingMode, matching: KeyCombinationMatchingMode) -> KeyBindingSet {
        KeyBindingSet {
            bindings,
            simultaneous,
            matching,
            handle_repeats: true,
            prioritised: false,
            pressed_bindings: Vec::new(),
            pressed_actions: Vec::new(),
            initiating_keys: Vec::new(),
            pressed_input_keys: Vec::new(),
            queues: HashMap::new(),
            repeat_queue: Vec::new(),
        }
    }

    /// `KeyBindingContainer<T>.PressedActions`
    pub fn pressed_actions(&self) -> &[u32] {
        &self.pressed_actions
    }
}

// ---- inputs, state, events ----

/// One input of a device (framework: `IInput`), in the form scripts give it.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Input {
    /// `MousePositionAbsoluteInput`
    MouseMove(Vec2),
    /// `MouseButtonInput`
    MouseButton(MouseButton, bool),
    /// `KeyboardKeyInput`
    Key(Key, bool),
    /// `MouseScrollRelativeInput`
    Scroll { delta: Vec2, precise: bool },
    /// The cursor left the window (winit `CursorLeft`): framework `MouseState.IsPositionValid = false` /
    /// `UserInputManager.HandleHoverEvents => Host.Window?.CursorInWindow.Value` going false.
    CursorLeft,
}

/// One IME event from the window (winit `WindowEvent::Ime`), in this crate's words. The window only sends these while IME
/// is allowed (`Window::set_ime_allowed`); the cursor range of a `Preedit` is byte-indexed into `text` (winit's contract).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeEvent {
    /// winit `Ime::Enabled` (a composition session started)
    Enabled,
    /// winit `Ime::Disabled` (the session ended; no more preedit/commit until the next `Enabled`)
    Disabled,
    /// winit `Ime::Preedit(text, cursor)`: the whole composing text, with the IME's selection as byte indices.
    /// An empty `text` means the preedit was cleared (cancelled, or winit's synthetic clear right before a `Commit`).
    Preedit { text: String, cursor: Option<(usize, usize)> },
    /// winit `Ime::Commit(text)`: the confirmed result text.
    Commit(String),
}

/// One IME update in framework shape (`TextInputSource`'s `OnImeComposition`/`OnImeResult`, framework
/// `SDLWindowTextInput.handleTextEditing`/`handleTextInput`): a composition's whole text with its selection in
/// *character* indices, or a result. `ImeTranslator` produces these from `ImeEvent`s.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImeUpdate {
    Enabled,
    Disabled,
    Composition { text: String, selection_start: usize, selection_length: usize },
    Result(String),
}

/// framework: `TextInputSource` (the SDL/winit-facing part): tracks `ImeActive` and turns platform IME events into the
/// framework's composition/result calls. winit sends a synthetic empty `Preedit` immediately before every `Commit`, which
/// the framework's SDL path does not produce (a commit arrives as a result), so an empty preedit is held back: a following
/// `Commit` drops it, anything else flushes it as the cancellation it is.
#[derive(Clone, Debug, Default)]
pub struct ImeTranslator {
    /// framework: `TextInputSource.ImeActive`
    active: bool,
    pending_empty_preedit: bool,
}

impl ImeTranslator {
    pub fn new() -> ImeTranslator {
        ImeTranslator::default()
    }

    /// framework: `TextInputSource.ImeActive`
    pub fn ime_active(&self) -> bool {
        self.active
    }

    /// framework: `TextInputSource.ResetIme` (clears the active flag and any held-back empty preedit)
    pub fn reset_ime(&mut self) {
        self.active = false;
        self.pending_empty_preedit = false;
    }

    /// One platform event in, the framework updates out (usually one; an empty preedit followed by anything but a commit
    /// yields the cancellation and that event).
    pub fn push(&mut self, event: ImeEvent) -> Vec<ImeUpdate> {
        let mut out = Vec::new();
        if self.pending_empty_preedit && !matches!(event, ImeEvent::Commit(_)) {
            self.pending_empty_preedit = false;
            out.push(ImeUpdate::Composition { text: String::new(), selection_start: 0, selection_length: 0 });
        }
        match event {
            ImeEvent::Enabled => out.push(ImeUpdate::Enabled),
            ImeEvent::Disabled => {
                self.active = false;
                out.push(ImeUpdate::Disabled);
            }
            ImeEvent::Preedit { text, cursor } => {
                if text.is_empty() {
                    // framework: `TriggerImeComposition` sets `ImeActive = false` for empty text, before invoking
                    self.active = false;
                    self.pending_empty_preedit = true;
                } else {
                    self.active = true;
                    let (selection_start, selection_length) = match cursor {
                        Some((start, end)) => {
                            let start = byte_to_char_index(&text, start);
                            let end = byte_to_char_index(&text, end);
                            (start, end.saturating_sub(start))
                        }
                        None => (text.chars().count(), 0),
                    };
                    out.push(ImeUpdate::Composition { text, selection_start, selection_length });
                }
            }
            ImeEvent::Commit(text) => {
                // the held-back synthetic empty preedit is dropped: this is a result, not a cancellation
                self.pending_empty_preedit = false;
                self.active = false;
                out.push(ImeUpdate::Result(text));
            }
        }
        out
    }

    /// Flushes a held-back empty preedit (a cancellation) if one is waiting.
    pub fn flush(&mut self) -> Vec<ImeUpdate> {
        if self.pending_empty_preedit {
            self.pending_empty_preedit = false;
            vec![ImeUpdate::Composition { text: String::new(), selection_start: 0, selection_length: 0 }]
        } else {
            Vec::new()
        }
    }
}

fn byte_to_char_index(text: &str, byte: usize) -> usize {
    let mut byte = byte.min(text.len());
    while byte > 0 && !text.is_char_boundary(byte) {
        byte -= 1;
    }
    text[..byte].chars().count()
}

/// framework: InputState (the mouse and keyboard parts)
#[derive(Clone, Debug)]
pub struct InputState {
    pub mouse_position: Vec2,
    pub mouse_position_valid: bool,
    /// framework: `UserInputManager.HandleHoverEvents => Host.Window?.CursorInWindow.Value` (true until the cursor leaves)
    pub cursor_in_window: bool,
    pub mouse_buttons: Vec<MouseButton>,
    pub scroll: Vec2,
    pub keys: Vec<Key>,
}

impl InputState {
    fn new() -> InputState {
        InputState { mouse_position: Vec2::ZERO, mouse_position_valid: false, cursor_in_window: true, mouse_buttons: Vec::new(), scroll: Vec2::ZERO, keys: Vec::new() }
    }

    pub fn is_pressed(&self, b: MouseButton) -> bool {
        self.mouse_buttons.contains(&b)
    }

    fn shift_pressed(&self) -> bool {
        self.keys.iter().any(|k| k.is_shift())
    }
}

/// What happened (framework: Input/Events/*).
#[derive(Clone, PartialEq, Debug)]
pub enum EventKind {
    MouseMove { last: Vec2 },
    Hover,
    HoverLost,
    MouseDown { button: MouseButton, down_position: Option<Vec2> },
    MouseUp { button: MouseButton, down_position: Option<Vec2> },
    Click { button: MouseButton, down_position: Option<Vec2> },
    DoubleClick { button: MouseButton, down_position: Option<Vec2> },
    DragStart { button: MouseButton, down_position: Option<Vec2> },
    Drag { button: MouseButton, down_position: Option<Vec2>, last: Vec2 },
    DragEnd { button: MouseButton, down_position: Option<Vec2> },
    Scroll { delta: Vec2, precise: bool },
    Focus { previous: Option<NodeId> },
    FocusLost { next: Option<NodeId> },
    KeyDown { key: Key, repeat: bool },
    KeyUp { key: Key },
    /// `KeyBindingPressEvent<T>` (the action is the caller's number)
    KeyBindingPress { action: u32, repeat: bool },
    KeyBindingRelease { action: u32 },
    /// `KeyBindingScrollEvent<T>`
    KeyBindingScroll { action: u32, amount: f32, precise: bool },
    /// framework: `TextBox`'s IME composition callback (the whole composing text and its selection, in characters)
    ImeComposition { text: String, selection_start: usize, selection_length: usize },
    /// framework: `TextBox`'s IME result callback (the confirmed text)
    ImeResult { text: String },
}

impl EventKind {
    pub fn name(&self) -> &'static str {
        match self {
            EventKind::MouseMove { .. } => "MouseMove",
            EventKind::Hover => "Hover",
            EventKind::HoverLost => "HoverLost",
            EventKind::MouseDown { .. } => "MouseDown",
            EventKind::MouseUp { .. } => "MouseUp",
            EventKind::Click { .. } => "Click",
            EventKind::DoubleClick { .. } => "DoubleClick",
            EventKind::DragStart { .. } => "DragStart",
            EventKind::Drag { .. } => "Drag",
            EventKind::DragEnd { .. } => "DragEnd",
            EventKind::Scroll { .. } => "Scroll",
            EventKind::Focus { .. } => "Focus",
            EventKind::FocusLost { .. } => "FocusLost",
            EventKind::KeyDown { .. } => "KeyDown",
            EventKind::KeyUp { .. } => "KeyUp",
            EventKind::KeyBindingPress { .. } => "KeyBindingPress",
            EventKind::KeyBindingRelease { .. } => "KeyBindingRelease",
            EventKind::KeyBindingScroll { .. } => "KeyBindingScroll",
            EventKind::ImeComposition { .. } => "ImeComposition",
            EventKind::ImeResult { .. } => "ImeResult",
        }
    }

    /// Does the framework's `TriggerEvent` return the handler's answer (else it returns `false` whatever the handler says)?
    pub fn blocks(&self) -> bool {
        matches!(
            self,
            EventKind::MouseMove { .. }
                | EventKind::Hover
                | EventKind::MouseDown { .. }
                | EventKind::Click { .. }
                | EventKind::DoubleClick { .. }
                | EventKind::DragStart { .. }
                | EventKind::Scroll { .. }
                | EventKind::KeyDown { .. }
                | EventKind::KeyBindingPress { .. }
                | EventKind::KeyBindingScroll { .. }
                | EventKind::ImeComposition { .. }
                | EventKind::ImeResult { .. }
        )
    }
}

/// A `UIEvent` offered to a drawable.
#[derive(Clone, Debug)]
pub struct UiEvent {
    pub target: NodeId,
    pub kind: EventKind,
    /// `CurrentState.Mouse.Position`
    pub mouse_position: Vec2,
    /// `CurrentState.Mouse.Buttons`
    pub mouse_buttons: Vec<MouseButton>,
    /// `CurrentState.Keyboard.Keys`
    pub keys: Vec<Key>,
    /// The time of the frame (ms).
    pub time: f64,
}

/// One entry of the event sink.
#[derive(Clone, Debug, PartialEq)]
pub struct TraceEvent {
    /// `"event"` (a framework event offered to a drawable), `"sample"`, `"action"` or anything else a screen reports.
    pub kind: String,
    /// The drawable's `Name` (empty when it has none).
    pub target: String,
    pub node: Option<NodeId>,
    /// The event's name (`Hover`, `Click`, ...) or the sample / action's name.
    pub event: String,
    pub handled: bool,
    /// Further `(field, value)` pairs, values already formatted as JSON.
    pub details: Vec<(String, String)>,
    pub time: f64,
    /// Where the entry sits in the order events started (`seq`, then `sub`): a framework event is written when it is handled, but
    /// belongs where it started, before what its handler reported (samples). Sort by `(seq, sub)` for that order.
    pub seq: u64,
    pub sub: u32,
}

/// What a handler can ask for besides its answer.
#[derive(Default)]
pub struct HandlerCtx {
    focus: Option<Option<NodeId>>,
    triggers: Vec<(NodeId, EventKind)>,
    reports: Vec<TraceEvent>,
    time: f64,
    node: Option<NodeId>,
    name: String,
    seq: u64,
}

impl HandlerCtx {
    /// `target.TriggerEvent(...)` (`TriggerClick()` and the like): the event is triggered, not routed, after the handler returns.
    pub fn trigger(&mut self, target: NodeId, kind: EventKind) {
        self.triggers.push((target, kind));
    }

    /// `GetContainingFocusManager().ChangeFocus(target)`: applied when the handler returns.
    pub fn change_focus(&mut self, target: Option<NodeId>) {
        self.focus = Some(target);
    }

    /// Reports something to the event sink (a sample played, an action run): `kind` is `"sample"`, `"action"`, ...
    pub fn report(&mut self, kind: &str, event: &str, details: &[(&str, String)]) {
        self.reports.push(TraceEvent {
            kind: kind.to_string(),
            target: self.name.clone(),
            node: self.node,
            event: event.to_string(),
            handled: true,
            details: details.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            time: self.time,
            seq: self.seq,
            sub: self.reports.len() as u32 + 1,
        });
    }
}

/// The `On...` methods of one drawable.
pub type Handler = Box<dyn FnMut(&mut Tree, &mut HandlerCtx, &UiEvent) -> bool>;

type Sink = Box<dyn FnMut(&TraceEvent)>;

// ---- the manager ----

#[derive(Default)]
struct ButtonMgr {
    /// `ButtonDownInputQueue`
    down_queue: Option<Vec<NodeId>>,
    /// The tree and generation at press time, before a handler can replace a queued node.
    down_tree: (u64, u64),
    // mouse only
    mouse_down_position: Option<Vec2>,
    last_click_time: Option<f64>,
    clicked: Option<NodeId>,
    drag_started: bool,
    dragged: Option<NodeId>,
    block_next_click: bool,
}

impl ButtonMgr {
    fn retains_target(&self, tree: &Tree, id: NodeId) -> bool {
        self.down_tree.0 == tree.input_id && tree.is_rooted(id) && tree.node(id).input_birth <= self.down_tree.1
    }
}

const DOUBLE_CLICK_TIME: f64 = 250.0;
pub const CLICK_DRAG_DISTANCE: f32 = 10.0;
const REPEAT_INITIAL_DELAY: f64 = 250.0;
const REPEAT_TICK_RATE: f64 = 70.0;

/// framework: InputManager (+ the button event managers). Owns the input state, focus, hover and drag bookkeeping and the closures
/// of the drawables; the tree is passed to every call.
pub struct InputManager {
    handlers: Vec<Option<Handler>>,
    pub state: InputState,
    focused: Option<NodeId>,
    focused_this_click: Option<NodeId>,
    hovered: Vec<NodeId>,
    hover_scratch: Vec<NodeId>,
    positional: Vec<NodeId>,
    positional_key: Option<(u64, u64, Vec2)>,
    focus_scratch: Vec<NodeId>,
    hover_handled: Option<NodeId>,
    mouse: [ButtonMgr; 5],
    keys: HashMap<Key, ButtonMgr>,
    repeat_key: Option<Key>,
    repeat_time: f64,
    time: f64,
    last_time: Option<f64>,
    started: bool,
    hover_updated: bool,
    sink: Option<Sink>,
    seq: u64,
    /// framework: the bound `TextInputSource` (one per window in practice)
    ime_translator: ImeTranslator,
    /// Write the events a handler-less key binding container takes to the sink too (off: only drawables with a handler are traced).
    pub trace_binding_containers: bool,
}

impl Default for InputManager {
    fn default() -> Self {
        InputManager::new()
    }
}

impl InputManager {
    pub fn new() -> InputManager {
        InputManager {
            handlers: Vec::new(),
            state: InputState::new(),
            focused: None,
            focused_this_click: None,
            hovered: Vec::new(),
            hover_scratch: Vec::new(),
            positional: Vec::new(),
            positional_key: None,
            focus_scratch: Vec::new(),
            hover_handled: None,
            mouse: Default::default(),
            keys: HashMap::new(),
            repeat_key: None,
            repeat_time: 0.0,
            time: 0.0,
            last_time: None,
            started: false,
            hover_updated: false,
            sink: None,
            seq: 0,
            ime_translator: ImeTranslator::new(),
            trace_binding_containers: false,
        }
    }

    /// The `On...` methods of `id` (replaces the previous closure).
    pub fn set_handler(&mut self, id: NodeId, h: Handler) {
        let i = id.0 as usize;
        if self.handlers.len() <= i {
            self.handlers.resize_with(i + 1, || None);
        }
        self.handlers[i] = Some(h);
    }

    pub fn clear_handler(&mut self, id: NodeId) {
        if let Some(h) = self.handlers.get_mut(id.0 as usize) {
            *h = None;
        }
    }

    /// Where events (and what screens report) are written; see the module docs.
    pub fn set_sink(&mut self, sink: impl FnMut(&TraceEvent) + 'static) {
        self.sink = Some(Box::new(sink));
    }

    /// A screen reports something itself (a sample it played, an action it ran): written to the sink as `kind` / `event`.
    pub fn report(&mut self, tree: &Tree, node: Option<NodeId>, kind: &str, event: &str, details: &[(&str, String)]) {
        let t = TraceEvent {
            kind: kind.to_string(),
            target: node.map(|n| tree.node(n).name.clone()).unwrap_or_default(),
            node,
            event: event.to_string(),
            handled: true,
            details: details.iter().map(|(k, v)| (k.to_string(), v.clone())).collect(),
            time: self.time,
            seq: self.next_seq(),
            sub: 0,
        };
        if let Some(s) = self.sink.as_mut() {
            s(&t);
        }
    }

    fn next_seq(&mut self) -> u64 {
        self.seq += 1;
        self.seq
    }

    /// `InputManager.FocusedDrawable`
    pub fn focused(&self) -> Option<NodeId> {
        self.focused
    }

    /// `InputManager.DraggedDrawable`
    pub fn dragged(&self) -> Option<NodeId> {
        self.mouse[0].dragged
    }

    /// `InputManager.HoveredDrawables`
    pub fn hovered(&self) -> &[NodeId] {
        &self.hovered
    }

    /// `InputManager.ChangeFocus` (used by code outside handlers).
    pub fn change_focus(&mut self, tree: &mut Tree, target: Option<NodeId>) -> bool {
        self.change_focus_inner(tree, target)
    }

    /// framework: `TextInputSource` events reaching the bound `TextBox`: the updates are offered to the focused
    /// drawable (the one that activated text input) as `ImeComposition`/`ImeResult` events. Returns whether the
    /// focused drawable handled any of them. `Enabled`/`Disabled` alone are not offered (the framework has no
    /// such drawable event; a `Disabled` still flushes a held-back cancellation composition first).
    pub fn handle_ime(&mut self, tree: &mut Tree, event: ImeEvent) -> bool {
        let updates = self.ime_translator.push(event);
        let mut handled = false;
        for update in updates {
            let kind = match update {
                ImeUpdate::Composition { text, selection_start, selection_length } => Some(EventKind::ImeComposition { text, selection_start, selection_length }),
                ImeUpdate::Result(text) => Some(EventKind::ImeResult { text }),
                ImeUpdate::Enabled | ImeUpdate::Disabled => None,
            };
            if let (Some(kind), Some(focused)) = (kind, self.focused) {
                handled |= self.trigger(tree, focused, kind);
            }
        }
        handled
    }

    /// framework: `TextInputSource.ImeActive`
    pub fn ime_active(&self) -> bool {
        self.ime_translator.ime_active()
    }

    /// True if any key is currently tracked as pressed.
    pub fn has_any_key_down(&self) -> bool {
        !self.state.keys.is_empty()
    }

    /// Drop held keys, including keyboard repeat, without running a repeat tick during the releases.
    // lazer: PassThroughInputManager.cs syncReleasedInputs
    pub fn release_all_keys(&mut self, tree: &mut Tree, time: f64) {
        self.time = time;
        while let Some(&key) = self.state.keys.last() {
            self.apply(tree, Input::Key(key, false));
        }
    }

    /// Releases any mouse buttons currently tracked as pressed without firing click events (e.g. on focus loss).
    pub fn cancel_all_mouse_buttons(&mut self, tree: &mut Tree, time: f64) {
        self.release_mouse_buttons(tree, time, false);
    }

    fn release_mouse_buttons(&mut self, tree: &mut Tree, time: f64, allow_click: bool) {
        if self.state.mouse_buttons.is_empty() {
            return;
        }
        for b in MouseButton::ALL {
            if self.state.mouse_buttons.contains(&b) {
                if !allow_click {
                    self.mouse[b as usize].block_next_click = true;
                }
                self.update(tree, time, &[Input::MouseButton(b, false)]);
                self.mouse[b as usize].block_next_click = false;
            }
        }
    }

    /// framework: InputManager.Update. Call once per frame, before `Tree::update` (the framework's root manager runs its `Update`
    /// before its children's). `time` is the frame's time (ms); `inputs` are applied in order.
    pub fn update(&mut self, tree: &mut Tree, time: f64, inputs: &[Input]) {
        let elapsed = self.last_time.map_or(0.0, |l| time - l);
        self.last_time = Some(time);
        self.time = time;
        if !self.started {
            // LoadComplete: the mouse starts at the manager's origin
            self.started = true;
            self.state.mouse_position = tree.to_screen_space(tree.root(), Vec2::ZERO);
        }
        self.unfocus_if_no_longer_valid(tree);
        self.hover_updated = false;
        for input in inputs {
            self.apply(tree, *input);
        }
        self.update_key_repeat(tree, elapsed);
        if !self.hover_updated {
            self.update_hover_events(tree);
        }
        if self.focused.is_none() && tree.focus_requests != 0 {
            self.focus_top_most_requesting(tree);
        }
    }

    // ---- applying inputs (framework: StateChanges/*.Apply and InputManager.HandleInputStateChange) ----

    fn apply(&mut self, tree: &mut Tree, input: Input) {
        match input {
            Input::MouseMove(p) => {
                self.state.cursor_in_window = true;
                if !self.state.mouse_position_valid || self.state.mouse_position != p {
                    let last = if self.state.mouse_position_valid { self.state.mouse_position } else { p };
                    self.state.mouse_position_valid = true;
                    self.state.mouse_position = p;
                    self.handle_mouse_position_change(tree, last);
                }
            }
            Input::MouseButton(b, down) => {
                let present = self.state.mouse_buttons.contains(&b);
                if down == present {
                    return;
                }
                if down {
                    self.state.mouse_buttons.push(b);
                } else {
                    self.state.mouse_buttons.retain(|x| *x != b);
                }
                self.button_state_change(tree, Some(b), None, down);
            }
            Input::Key(k, down) => {
                let present = self.state.keys.contains(&k);
                if down == present {
                    return;
                }
                if down {
                    self.state.keys.push(k);
                } else {
                    self.state.keys.retain(|x| *x != k);
                }
                self.handle_key_change(tree, k, down);
            }
            Input::CursorLeft => {
                // framework: `CursorInWindow` false: the position stops being valid and hover is cleared
                // (`InputManager.updateHoverEvents` hovers nothing new; everything hovered loses hover)
                if self.state.cursor_in_window || self.state.mouse_position_valid {
                    self.state.cursor_in_window = false;
                    self.state.mouse_position_valid = false;
                    self.update_hover_events(tree);
                }
            }
            Input::Scroll { mut delta, precise } => {
                if delta != Vec2::ZERO {
                    if !precise && delta.x == 0.0 && self.state.shift_pressed() {
                        delta = Vec2 { x: delta.y, y: 0.0 };
                    }
                    let last = self.state.scroll;
                    self.state.scroll = self.state.scroll + delta;
                    let d = self.state.scroll - last;
                    let q = self.positional_queue_vec(tree);
                    self.propagate_blockable(tree, &q, || EventKind::Scroll { delta: d, precise });
                }
            }
        }
    }

    fn handle_mouse_position_change(&mut self, tree: &mut Tree, last: Vec2) {
        // handleMouseMove
        let q = self.positional_queue_vec(tree);
        self.propagate_blockable(tree, &q, || EventKind::MouseMove { last });
        for b in MouseButton::ALL {
            self.mouse_position_change(tree, b, last);
        }
        self.update_hover_events(tree);
    }

    fn button_state_change(&mut self, tree: &mut Tree, mouse: Option<MouseButton>, key: Option<Key>, down: bool) {
        if let Some(b) = mouse {
            if down {
                self.button_down(tree, Some(b), None);
            } else {
                self.button_up(tree, Some(b), None);
            }
        } else if let Some(k) = key {
            if down {
                self.button_down(tree, None, Some(k));
            } else {
                self.button_up(tree, None, Some(k));
            }
        }
    }

    fn handle_key_change(&mut self, tree: &mut Tree, key: Key, down: bool) {
        self.button_state_change(tree, None, Some(key), down);
        if down {
            if !key.is_modifier() {
                self.repeat_key = Some(key);
                self.repeat_time = REPEAT_INITIAL_DELAY;
            }
        } else if self.repeat_key == Some(key) {
            self.repeat_key = None;
            self.repeat_time = 0.0;
        }
    }

    fn update_key_repeat(&mut self, tree: &mut Tree, elapsed: f64) {
        let Some(key) = self.repeat_key else { return };
        self.repeat_time -= elapsed;
        while self.repeat_time < 0.0 {
            // KeyEventManager.HandleRepeat: only drawables that can still handle input
            let current = self.non_positional_queue_vec(tree);
            let targets: Vec<NodeId> = self.keys.get(&key).into_iter().flat_map(|mgr| {
                mgr.down_queue.iter().flatten().copied().filter(|d| mgr.retains_target(tree, *d) && current.contains(d))
            }).collect();
            self.propagate_button(tree, &targets, || EventKind::KeyDown { key, repeat: true });
            self.repeat_time += REPEAT_TICK_RATE;
        }
    }

    // ---- button event managers ----

    fn mgr(&mut self, mouse: Option<MouseButton>, key: Option<Key>) -> &mut ButtonMgr {
        match (mouse, key) {
            (Some(b), _) => &mut self.mouse[b as usize],
            (None, Some(k)) => self.keys.entry(k).or_default(),
            _ => unreachable!("a button is a mouse button or a key"),
        }
    }

    /// framework: ButtonEventManager.handleButtonDown
    fn button_down(&mut self, tree: &mut Tree, mouse: Option<MouseButton>, key: Option<Key>) {
        let mut queue = if mouse.is_some() { self.positional_queue_vec(tree) } else { self.non_positional_queue_vec(tree) };
        let down_tree = (tree.input_id, tree.input_generation);
        let handled_by = if let Some(b) = mouse { self.mouse_button_down(tree, b, &queue) } else { self.propagate_button(tree, &queue, || EventKind::KeyDown { key: key.expect("key"), repeat: false }) };
        if let Some(h) = handled_by {
            // only drawables up to the one that handled the press handle the release
            if let Some(i) = queue.iter().position(|d| *d == h) {
                queue.truncate(i + 1);
            }
        }
        let mgr = self.mgr(mouse, key);
        mgr.down_queue = Some(queue);
        mgr.down_tree = down_tree;
    }

    /// framework: ButtonEventManager.handleButtonUp
    fn button_up(&mut self, tree: &mut Tree, mouse: Option<MouseButton>, key: Option<Key>) {
        let mgr = self.mgr(mouse, key);
        let Some(queue) = mgr.down_queue.take() else { return };
        let targets: Vec<NodeId> = queue.into_iter().filter(|d| mgr.retains_target(tree, *d)).collect();
        if let Some(b) = mouse {
            self.mouse_button_up(tree, b, targets);
        } else {
            let k = key.expect("key");
            self.propagate_button(tree, &targets, || EventKind::KeyUp { key: k });
        }
    }

    /// framework: MouseButtonEventManager.HandleButtonDown
    fn mouse_button_down(&mut self, tree: &mut Tree, button: MouseButton, targets: &[NodeId]) -> Option<NodeId> {
        if self.state.mouse_position_valid {
            self.mouse[button as usize].mouse_down_position = Some(self.state.mouse_position);
        }
        let down_position = self.mouse[button as usize].mouse_down_position;
        let handled_by = self.propagate_button(tree, targets, || EventKind::MouseDown { button, down_position });
        let m = &self.mouse[button as usize];
        if m.last_click_time.is_some_and(|t| self.time - t < DOUBLE_CLICK_TIME) {
            // handleDoubleClick
            let handled = match m.clicked {
                Some(c) if targets.contains(&c) => self.propagate_button(tree, &[c], || EventKind::DoubleClick { button, down_position }).is_some(),
                _ => false,
            };
            if handled {
                // when we handle a double-click we want to block a normal click from firing
                let m = &mut self.mouse[button as usize];
                m.block_next_click = true;
                m.last_click_time = None;
            }
        }
        handled_by
    }

    /// framework: MouseButtonEventManager.HandleButtonUp
    fn mouse_button_up(&mut self, tree: &mut Tree, button: MouseButton, targets: Vec<NodeId>) {
        let down_position = self.mouse[button as usize].mouse_down_position;
        self.propagate_button(tree, &targets, || EventKind::MouseUp { button, down_position });
        let (enable_click, enable_drag) = (button == MouseButton::Left, button == MouseButton::Left);
        let mgr = &self.mouse[button as usize];
        let dragged = mgr.dragged.filter(|d| mgr.retains_target(tree, *d));
        if enable_click && dragged.is_none_or(|d| !tree.node(d).input.drag_blocks_click) && !self.mouse[button as usize].block_next_click {
            self.mouse[button as usize].last_click_time = Some(self.time);
            self.handle_click(tree, button, &targets);
        }
        self.mouse[button as usize].block_next_click = false;
        if enable_drag {
            self.mouse[button as usize].drag_started = false;
            self.handle_drag_drawable_end(tree, button, true);
        }
        self.mouse[button as usize].mouse_down_position = None;
    }

    fn handle_click(&mut self, tree: &mut Tree, button: MouseButton, targets: &[NodeId]) {
        let down_position = self.mouse[button as usize].mouse_down_position;
        // targets.Intersect(InputQueue).Where(alive && present && ReceivePositionalInputAt), lazily
        let queue = self.positional_queue_vec(tree);
        self.focused_this_click = None;
        let mut clicked = None;
        for t in targets {
            if !queue.contains(t) || !self.mouse[button as usize].retains_target(tree, *t) {
                continue;
            }
            let n = tree.node(*t);
            if !(n.is_alive && n.is_present() && tree.receive_positional_input_at(*t, self.state.mouse_position)) {
                continue;
            }
            if self.trigger(tree, *t, EventKind::Click { button, down_position }) {
                clicked = Some(*t);
                break;
            }
        }
        self.mouse[button as usize].clicked = clicked;
        // Focus shall only change if it wasn't explicitly changed during the click
        if self.focused_this_click.is_none() && button == MouseButton::Left && clicked.is_none_or(|c| tree.node(c).input.change_focus_on_click) {
            self.change_focus_from_click(tree, clicked);
        }
        self.focused_this_click = None;
    }

    /// framework: MouseButtonEventManager.HandlePositionChange
    fn mouse_position_change(&mut self, tree: &mut Tree, button: MouseButton, last: Vec2) {
        if button != MouseButton::Left {
            return;
        }
        let m = &self.mouse[button as usize];
        if !m.drag_started {
            let pos = self.state.mouse_position;
            if self.state.is_pressed(button) && m.mouse_down_position.unwrap_or(pos).distance(pos) > CLICK_DRAG_DISTANCE {
                self.handle_drag_start(tree, button);
            }
        }
        if self.mouse[button as usize].drag_started {
            // handleDrag
            let mgr = &self.mouse[button as usize];
            if let Some(d) = mgr.dragged.filter(|d| mgr.retains_target(tree, *d)) {
                let down_position = mgr.mouse_down_position;
                self.propagate_button(tree, &[d], || EventKind::Drag { button, down_position, last });
            }
        }
    }

    fn handle_drag_start(&mut self, tree: &mut Tree, button: MouseButton) {
        let down_position = self.mouse[button as usize].mouse_down_position;
        assert!(self.mouse[button as usize].dragged.is_none(), "The DraggedDrawable was not set to null by handleDragDrawableEnd.");
        assert!(down_position.is_some());
        self.mouse[button as usize].drag_started = true;
        let mgr = &self.mouse[button as usize];
        let drawables: Vec<NodeId> = mgr.down_queue.iter().flatten().copied().filter(|d| mgr.retains_target(tree, *d)).collect();
        if let Some(d) = self.propagate_button(tree, &drawables, || EventKind::DragStart { button, down_position }) {
            self.mouse[button as usize].dragged = Some(d);
            tree.n(d).input.is_dragged = true;
        }
    }

    fn handle_drag_drawable_end(&mut self, tree: &mut Tree, button: MouseButton, send: bool) {
        let mgr = &mut self.mouse[button as usize];
        let Some(prev) = mgr.dragged.take() else { return };
        if mgr.down_tree.0 != tree.input_id || tree.node(prev).input_birth > mgr.down_tree.1 {
            return;
        }
        tree.n(prev).input.is_dragged = false;
        if send {
            let down_position = self.mouse[button as usize].mouse_down_position;
            self.propagate_button(tree, &[prev], || EventKind::DragEnd { button, down_position });
        }
    }

    // ---- queues ----

    fn refresh_positional_queue(&mut self, tree: &Tree) {
        let key = (tree.input_id, tree.input_generation, self.state.mouse_position);
        if self.positional_key != Some(key) {
            let cacheable = tree.fill_positional_input_queue(self.state.mouse_position, &mut self.positional);
            self.positional_key = cacheable.then_some(key);
        }
    }

    fn positional_queue_vec(&mut self, tree: &Tree) -> Vec<NodeId> {
        self.refresh_positional_queue(tree);
        self.positional.clone()
    }

    fn non_positional_queue_vec(&mut self, tree: &mut Tree) -> Vec<NodeId> {
        let mut q = Vec::new();
        tree.build_non_positional_children(tree.root(), &mut q);
        if !self.unfocus_if_no_longer_valid(tree) {
            let f = self.focused.expect("focused");
            q.retain(|d| *d != f);
            q.push(f);
        }
        q.reverse();
        q
    }

    // ---- hover ----

    /// framework: InputManager.updateHoverEvents. New drawables are not hovered while the cursor is out of the window
    /// (`HandleHoverEvents` false: `CursorInWindow` false). Before the first move the position counts as valid, as in
    /// the framework (its `MouseState` starts valid at the manager's origin; the framework fixtures' hover at t=0).
    fn update_hover_events(&mut self, tree: &mut Tree) {
        let last_handled = self.hover_handled;
        self.hover_handled = None;
        std::mem::swap(&mut self.hovered, &mut self.hover_scratch);
        if self.state.cursor_in_window {
            self.refresh_positional_queue(tree);
            for i in 0..self.positional.len() {
                let d = self.positional[i];
                self.hovered.push(d);
                self.hover_scratch.retain(|x| *x != d);
                if tree.node(d).input.is_hovered {
                    if Some(d) == last_handled {
                        self.hover_handled = last_handled;
                        break;
                    }
                    continue;
                }
                tree.n(d).input.is_hovered = true;
                if self.trigger(tree, d, EventKind::Hover) {
                    self.hover_handled = Some(d);
                    break;
                }
            }
        }
        for i in 0..self.hover_scratch.len() {
            let d = self.hover_scratch[i];
            tree.n(d).input.is_hovered = false;
            self.trigger(tree, d, EventKind::HoverLost);
        }
        self.hover_scratch.clear();
        self.hover_updated = true;
    }

    // ---- focus ----

    fn is_valid_for_focus(tree: &Tree, d: NodeId) -> bool {
        let n = tree.node(d);
        if !(n.is_alive && n.is_present() && n.parent.is_some()) {
            return false;
        }
        let mut p = n.parent;
        while let Some(c) = p {
            let pn = tree.node(c);
            if !pn.is_present() || (!pn.is_alive && pn.parent.is_some()) {
                return false;
            }
            p = pn.parent;
        }
        true
    }

    fn unfocus_if_no_longer_valid(&mut self, tree: &mut Tree) -> bool {
        match self.focused {
            None => true,
            Some(f) => {
                if Self::is_valid_for_focus(tree, f) {
                    false
                } else {
                    self.change_focus_inner(tree, None);
                    true
                }
            }
        }
    }

    /// framework: InputManager.ChangeFocus
    fn change_focus_inner(&mut self, tree: &mut Tree, target: Option<NodeId>) -> bool {
        if target == self.focused {
            self.focused_this_click = self.focused;
            return true;
        }
        if let Some(t) = target
            && (!Self::is_valid_for_focus(tree, t) || !tree.node(t).input.accepts_focus)
        {
            return false;
        }
        let previous = self.focused.take();
        if let Some(p) = previous {
            tree.n(p).input.has_focus = false;
            self.trigger(tree, p, EventKind::FocusLost { next: target });
            assert!(self.focused.is_none(), "Focus cannot be changed inside OnFocusLost");
        }
        self.focused = target;
        if let Some(f) = target {
            tree.n(f).input.has_focus = true;
            self.trigger(tree, f, EventKind::Focus { previous });
        }
        self.focused_this_click = self.focused;
        true
    }

    /// framework: InputManager.ChangeFocusFromClick
    fn change_focus_from_click(&mut self, tree: &mut Tree, clicked: Option<NodeId>) {
        let mut target = None;
        if let Some(c) = clicked {
            target = Some(c);
            if !tree.node(c).input.accepts_focus {
                // search upwards from the clicked drawable until we find something to handle focus
                let previous = self.focused;
                while let Some(t) = target {
                    if tree.node(t).input.accepts_focus {
                        break;
                    }
                    target = tree.node(t).parent;
                }
                if let (Some(t), Some(prev)) = (target, previous) {
                    // we found a focusable target above us: is it a common parent of the previously focused one?
                    let mut search = Some(prev);
                    while let Some(s) = search {
                        if s == t {
                            break;
                        }
                        search = tree.node(s).parent;
                    }
                    if search == Some(t) {
                        target = Some(prev);
                    }
                }
            }
        }
        self.change_focus_inner(tree, target);
    }

    fn focus_top_most_requesting(&mut self, tree: &mut Tree) {
        // Called only when there is no focused drawable to move to the front.
        self.focus_scratch.clear();
        tree.build_non_positional_children(tree.root(), &mut self.focus_scratch);
        let target = self.focus_scratch.iter().rev().copied().find(|&id| tree.node(id).input.requests_focus);
        self.change_focus_inner(tree, target);
    }

    // ---- event delivery ----

    fn propagate_blockable(&mut self, tree: &mut Tree, drawables: &[NodeId], kind: impl Fn() -> EventKind) -> bool {
        for d in drawables {
            if self.trigger(tree, *d, kind()) {
                return true;
            }
        }
        false
    }

    /// framework: ButtonEventManager.PropagateButtonEvent
    fn propagate_button(&mut self, tree: &mut Tree, drawables: &[NodeId], kind: impl Fn() -> EventKind) -> Option<NodeId> {
        for d in drawables {
            if self.trigger(tree, *d, kind()) {
                return Some(*d);
            }
        }
        None
    }

    fn event(&self, target: NodeId, kind: EventKind) -> UiEvent {
        UiEvent { target, kind, mouse_position: self.state.mouse_position, mouse_buttons: self.state.mouse_buttons.clone(), keys: self.state.keys.clone(), time: self.time }
    }

    /// framework: Drawable.TriggerEvent
    pub fn trigger(&mut self, tree: &mut Tree, target: NodeId, kind: EventKind) -> bool {
        let ev = self.event(target, kind);
        self.trigger_event(tree, &ev)
    }

    fn trigger_event(&mut self, tree: &mut Tree, ev: &UiEvent) -> bool {
        let target = ev.target;
        let mut handled = false;
        let seq = self.next_seq();
        let mut ctx = HandlerCtx { time: self.time, node: Some(target), name: tree.node(target).name.clone(), seq, ..Default::default() };
        let mut has_handler = false;
        let i = target.0 as usize;
        // a key binding event only goes to drawables that are handlers
        let kb_event = matches!(ev.kind, EventKind::KeyBindingPress { .. } | EventKind::KeyBindingRelease { .. } | EventKind::KeyBindingScroll { .. });
        if (!kb_event || tree.node(target).input.key_binding_handler)
            && let Some(Some(mut h)) = self.handlers.get_mut(i).map(Option::take)
        {
            has_handler = true;
            handled = h(tree, &mut ctx, ev);
            if let Some(slot) = self.handlers.get_mut(i)
                && slot.is_none()
            {
                *slot = Some(h);
            }
        }
        if !has_handler && !kb_event && tree.node(target).key_bindings.is_some() {
            handled = self.key_binding_handle(tree, ev);
        }
        let handled = handled && ev.kind.blocks();
        for r in std::mem::take(&mut ctx.reports) {
            if let Some(s) = self.sink.as_mut() {
                s(&r);
            }
        }
        if let Some(f) = ctx.focus.take() {
            self.change_focus_inner(tree, f);
        }
        for (t, k) in std::mem::take(&mut ctx.triggers) {
            self.trigger(tree, t, k);
        }
        // `trace_binding_containers`: a key binding container without a handler of its own is a drawable that took the event too (the
        // oracle's game capture traces its `KeyDownEvent`; its framework fixtures only trace the probes)
        if self.sink.is_some()
            && (has_handler || kb_event && tree.node(target).input.key_binding_handler || self.trace_binding_containers && !kb_event && tree.node(target).key_bindings.is_some())
        {
            let mut t = trace_of(tree, ev, handled);
            t.seq = seq;
            if let Some(s) = self.sink.as_mut() {
                s(&t);
            }
        }
        handled
    }

    // ---- key bindings (framework: KeyBindingContainer<T>) ----

    fn key_binding_input_queue(&self, tree: &Tree, container: NodeId) -> Vec<NodeId> {
        // BuildNonPositionalInputQueue(queue, false) on the container itself, then reversed
        let mut q = Vec::new();
        tree.build_non_positional(container, &mut q);
        q.reverse();
        q
    }

    /// `KeyBindingContainer.Handle`
    fn key_binding_handle(&mut self, tree: &mut Tree, ev: &UiEvent) -> bool {
        let c = ev.target;
        match ev.kind {
            EventKind::MouseDown { button, .. } => self.kb_new_pressed(tree, c, InputKey::Mouse(button), None, false),
            EventKind::MouseUp { button, .. } => {
                self.kb_new_released(tree, c, InputKey::Mouse(button));
                false
            }
            EventKind::KeyDown { key, repeat } => {
                if repeat {
                    self.kb_repeat(tree, c)
                } else {
                    self.kb_new_pressed(tree, c, InputKey::Key(key), None, false)
                }
            }
            EventKind::KeyUp { key } => {
                self.kb_new_released(tree, c, InputKey::Key(key));
                false
            }
            EventKind::Scroll { delta, precise } => {
                let mut keys = Vec::new();
                if delta.y > 0.0 {
                    keys.push(InputKey::WheelUp);
                }
                if delta.y < 0.0 {
                    keys.push(InputKey::WheelDown);
                }
                if delta.x > 0.0 {
                    keys.push(InputKey::WheelLeft);
                }
                if delta.x < 0.0 {
                    keys.push(InputKey::WheelRight);
                }
                let mut handled = false;
                for k in keys {
                    handled |= self.kb_new_pressed(tree, c, k, Some(delta), precise);
                    self.kb_new_released(tree, c, k);
                }
                handled
            }
            _ => false,
        }
    }

    fn kb(tree: &mut Tree, c: NodeId) -> &mut KeyBindingSet {
        tree.n(c).key_bindings.as_deref_mut().expect("a key binding container")
    }

    fn kb_repeat(&mut self, tree: &mut Tree, c: NodeId) -> bool {
        let k = Self::kb(tree, c);
        if !k.handle_repeats || k.pressed_actions.is_empty() {
            return false;
        }
        // the last binding to trigger is the one and only action to repeat
        let action = *k.pressed_actions.last().expect("pressed");
        let repeat_queue = k.repeat_queue.clone();
        let current = self.key_binding_input_queue(tree, c);
        for d in repeat_queue.into_iter().filter(|d| current.contains(d)) {
            let n = tree.node(d);
            if !(n.is_alive && n.is_present()) {
                continue;
            }
            if self.trigger(tree, d, EventKind::KeyBindingPress { action, repeat: true }) {
                return true;
            }
        }
        false
    }

    fn kb_new_pressed(&mut self, tree: &mut Tree, c: NodeId, new_key: InputKey, scroll_delta: Option<Vec2>, precise: bool) -> bool {
        let k = Self::kb(tree, c);
        if !k.pressed_input_keys.contains(&new_key) {
            k.pressed_input_keys.push(new_key);
        }
        let scroll_amount = match (new_key, scroll_delta) {
            (InputKey::WheelUp, Some(d)) => d.y,
            (InputKey::WheelDown, Some(d)) => -d.y,
            (InputKey::WheelRight, Some(d)) => d.x,
            (InputKey::WheelLeft, Some(d)) => -d.x,
            _ => 0.0,
        };
        let pressed = k.pressed_input_keys.clone();
        let mut newly: Vec<usize> = Vec::new();
        for (i, b) in k.bindings.iter().enumerate() {
            if k.pressed_bindings.contains(&i) {
                continue;
            }
            // Don't allow a binding to fire if any of its non-modifier keys were already consumed by a previous binding that hasn't been
            // fully released yet
            if b.keys.iter().any(|key| !key.is_modifier() && k.initiating_keys.contains(key)) {
                continue;
            }
            if b.is_pressed(&pressed, k.matching) {
                newly.push(i);
            }
        }
        if new_key.is_modifier() {
            // if the current key pressed was a modifier, only handle modifier-only bindings
            newly.retain(|i| k.bindings[*i].keys.iter().all(|key| key.is_modifier()));
        }
        // we want to always handle bindings with more keys before bindings with less
        newly.sort_by(|a, b| k.bindings[*b].keys.len().cmp(&k.bindings[*a].keys.len()));
        k.pressed_bindings.extend(newly.iter().copied());
        let (simultaneous, matching) = (k.simultaneous, k.matching);
        // exact matching may result in no pressed (new or old) bindings, in which case we want to trigger releases for existing actions
        if simultaneous == SimultaneousBindingMode::None
            && matches!(matching, KeyCombinationMatchingMode::Exact | KeyCombinationMatchingMode::Modifiers)
            && !k.pressed_bindings.is_empty()
            && !k.pressed_bindings.iter().any(|i| k.bindings[*i].is_pressed(&pressed, matching))
        {
            self.kb_release_pressed_actions(tree, c);
        }
        let mut handled = false;
        for b in newly {
            // we handled a new binding and there is an existing one. if we don't want concurrency, let's propagate a released event.
            if simultaneous == SimultaneousBindingMode::None {
                self.kb_release_pressed_actions(tree, c);
            }
            let mut queue = self.kb_binding_queue(tree, c, b, true);
            let action = Self::kb(tree, c).bindings[b].action;
            let handled_by = self.kb_propagate_pressed(tree, c, &queue, action, scroll_amount, precise, false);
            if let Some(h) = handled_by {
                let keys = Self::kb(tree, c).bindings[b].keys.clone();
                if keys.iter().any(|key| key.is_modifier()) {
                    let kk = Self::kb(tree, c);
                    for key in keys {
                        if !key.is_modifier() && !kk.initiating_keys.contains(&key) {
                            kk.initiating_keys.push(key);
                        }
                    }
                }
                // only drawables up to the one that handled the press should handle the release
                if let Some(i) = queue.iter().position(|d| *d == h) {
                    queue.truncate(i + 1);
                }
                Self::kb(tree, c).queues.insert(b, queue.clone());
                handled = true;
            }
            Self::kb(tree, c).repeat_queue = queue;
            // we only want to handle the first valid binding (the one with the most keys) in non-simultaneous mode
            if simultaneous == SimultaneousBindingMode::None && handled {
                break;
            }
        }
        handled
    }

    fn kb_binding_queue(&mut self, tree: &mut Tree, c: NodeId, binding: usize, rebuild_if_empty: bool) -> Vec<NodeId> {
        let empty = Self::kb(tree, c).queues.get(&binding).is_none_or(|q| q.is_empty());
        if rebuild_if_empty && empty {
            let q = self.key_binding_input_queue(tree, c);
            Self::kb(tree, c).queues.insert(binding, q);
        }
        Self::kb(tree, c).queues.get(&binding).cloned().unwrap_or_default()
    }

    #[allow(clippy::too_many_arguments)]
    fn kb_propagate_pressed(&mut self, tree: &mut Tree, c: NodeId, drawables: &[NodeId], action: u32, scroll_amount: f32, precise: bool, repeat: bool) -> Option<NodeId> {
        let k = Self::kb(tree, c);
        let mut handled = None;
        // only handle if we are a new non-pressed action (or a concurrency mode that supports multiple simultaneous triggers)
        if k.simultaneous == SimultaneousBindingMode::All || !k.pressed_actions.contains(&action) {
            k.pressed_actions.push(action);
            if scroll_amount != 0.0 {
                handled = drawables.iter().copied().find(|d| self.trigger(tree, *d, EventKind::KeyBindingScroll { action, amount: scroll_amount, precise }));
            }
            if handled.is_none() {
                handled = drawables.iter().copied().find(|d| self.trigger(tree, *d, EventKind::KeyBindingPress { action, repeat }));
            }
        }
        handled
    }

    fn kb_release_pressed_actions(&mut self, tree: &mut Tree, c: NodeId) {
        let actions = Self::kb(tree, c).pressed_actions.clone();
        for action in actions {
            let queues: Vec<Vec<NodeId>> = {
                let k = Self::kb(tree, c);
                let mut idx: Vec<usize> = k.queues.keys().copied().filter(|i| k.bindings[*i].action == action).collect();
                idx.sort_unstable();
                idx.iter().map(|i| k.queues[i].clone()).collect()
            };
            for q in queues {
                for d in q {
                    self.trigger(tree, d, EventKind::KeyBindingRelease { action });
                }
            }
        }
        Self::kb(tree, c).pressed_actions.clear();
    }

    fn kb_new_released(&mut self, tree: &mut Tree, c: NodeId, released: InputKey) {
        let k = Self::kb(tree, c);
        k.pressed_input_keys.retain(|x| *x != released);
        k.initiating_keys.retain(|x| *x != released);
        if k.pressed_bindings.is_empty() {
            return;
        }
        // we don't want to consider exact matching here as we are dealing with bindings, not actions
        let pressed = k.pressed_input_keys.clone();
        let mut i = 0;
        while i < Self::kb(tree, c).pressed_bindings.len() {
            let k = Self::kb(tree, c);
            let b = k.pressed_bindings[i];
            if pressed.is_empty() || !k.bindings[b].is_pressed(&pressed, KeyCombinationMatchingMode::Any) {
                k.pressed_bindings.remove(i);
                let queue: Vec<NodeId> = self.kb_binding_queue(tree, c, b, false).into_iter().filter(|d| tree.is_rooted_at(*d, c)).collect();
                let action = Self::kb(tree, c).bindings[b].action;
                self.kb_propagate_released(tree, c, &queue, action);
                Self::kb(tree, c).queues.entry(b).or_default().clear();
            } else {
                i += 1;
            }
        }
    }

    fn kb_propagate_released(&mut self, tree: &mut Tree, c: NodeId, drawables: &[NodeId], released: u32) {
        let k = Self::kb(tree, c);
        // we either want multiple release events due to the simultaneous mode, or we only want one when we were pressed (as an action)
        // and are the last pressed binding with this action
        let last = k.pressed_bindings.iter().all(|i| k.bindings[*i].action != released);
        if k.simultaneous == SimultaneousBindingMode::All || (k.pressed_actions.contains(&released) && last) {
            for d in drawables {
                if tree.node(*d).input.key_binding_handler {
                    self.trigger(tree, *d, EventKind::KeyBindingRelease { action: released });
                }
            }
            Self::kb(tree, c).pressed_actions.retain(|a| *a != released);
        }
    }

}

fn f32s(v: f32) -> String {
    format!("{}", v as f64)
}

fn vec_s(v: Vec2) -> String {
    format!("[{},{}]", f32s(v.x), f32s(v.y))
}

/// The trace entry of an event offered to a drawable (the shape the oracle's input fixtures write).
fn trace_of(tree: &Tree, ev: &UiEvent, handled: bool) -> TraceEvent {
    let mut d: Vec<(String, String)> = Vec::new();
    let pos = vec_s(ev.mouse_position);
    match &ev.kind {
        EventKind::MouseMove { last } => {
            d.push(("pos".into(), pos));
            d.push(("last".into(), vec_s(*last)));
        }
        EventKind::Hover | EventKind::HoverLost => d.push(("pos".into(), pos)),
        EventKind::MouseDown { button, down_position }
        | EventKind::MouseUp { button, down_position }
        | EventKind::Click { button, down_position }
        | EventKind::DoubleClick { button, down_position }
        | EventKind::DragStart { button, down_position }
        | EventKind::DragEnd { button, down_position } => {
            d.push(("button".into(), format!("\"{}\"", button.name())));
            d.push(("pos".into(), pos));
            // MouseButtonEvent.ScreenSpaceMouseDownPosition: the position of the press, else the current one
            d.push(("down_pos".into(), vec_s(down_position.unwrap_or(ev.mouse_position))));
        }
        EventKind::Drag { button, down_position, last } => {
            d.push(("button".into(), format!("\"{}\"", button.name())));
            d.push(("pos".into(), pos));
            d.push(("down_pos".into(), vec_s(down_position.unwrap_or(ev.mouse_position))));
            d.push(("last".into(), vec_s(*last)));
        }
        EventKind::Scroll { delta, precise } => {
            d.push(("delta".into(), vec_s(*delta)));
            d.push(("precise".into(), precise.to_string()));
        }
        EventKind::Focus { previous } => d.push(("other".into(), name_of(tree, *previous))),
        EventKind::FocusLost { next } => d.push(("other".into(), name_of(tree, *next))),
        EventKind::KeyDown { key, repeat } => {
            d.push(("key".into(), format!("\"{}\"", key.name())));
            d.push(("repeat".into(), repeat.to_string()));
        }
        EventKind::KeyUp { key } => d.push(("key".into(), format!("\"{}\"", key.name()))),
        EventKind::KeyBindingPress { action, repeat } => {
            d.push(("action".into(), action.to_string()));
            d.push(("repeat".into(), repeat.to_string()));
        }
        EventKind::KeyBindingRelease { action } => d.push(("action".into(), action.to_string())),
        EventKind::KeyBindingScroll { action, amount, precise } => {
            d.push(("action".into(), action.to_string()));
            d.push(("amount".into(), f32s(*amount)));
            d.push(("precise".into(), precise.to_string()));
        }
        EventKind::ImeComposition { text, selection_start, selection_length } => {
            d.push(("text".into(), json_string(text)));
            d.push(("selection_start".into(), selection_start.to_string()));
            d.push(("selection_length".into(), selection_length.to_string()));
        }
        EventKind::ImeResult { text } => {
            d.push(("text".into(), json_string(text)));
        }
    }
    TraceEvent { kind: "event".into(), target: tree.node(ev.target).name.clone(), node: Some(ev.target), event: ev.kind.name().into(), handled, details: d, time: ev.time, seq: 0, sub: 0 }
}

fn json_string(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c.is_control() => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

fn name_of(tree: &Tree, n: Option<NodeId>) -> String {
    match n {
        Some(n) => format!("{:?}", tree.node(n).name),
        None => "null".to_string(),
    }
}

// ---- queues over the tree ----

impl Tree {
    // ---- hit testing ----

    /// framework: Drawable.ToLocalSpace(Vector2)
    pub fn to_local_space(&self, id: NodeId, screen: Vec2) -> Vec2 {
        self.draw_info(id).inverse.transform(screen)
    }

    /// framework: Drawable.ToScreenSpace(Vector2)
    pub fn to_screen_space(&self, id: NodeId, local: Vec2) -> Vec2 {
        self.draw_info(id).matrix.transform(local)
    }

    /// framework: Drawable.Contains / CompositeDrawable.Contains (rounded corners)
    pub fn contains(&self, id: NodeId, screen: Vec2) -> bool {
        let n = &self.nodes[id.0 as usize];
        let c_radius = if n.kind.is_composite() { n.corner_radius * 0.8 * n.corner_exponent / 2.0 + 0.2 * n.corner_radius } else { 0.0 };
        let local = self.to_local_space(id, screen);
        if c_radius == 0.0 {
            return self.draw_rectangle(id).contains(local);
        }
        self.draw_rectangle(id).shrink(c_radius).distance_exponentiated(local, n.corner_exponent) <= c_radius.powf(n.corner_exponent)
    }

    /// framework: Drawable.ReceivePositionalInputAt (the default: `Contains`; a node's `HitTest` stands for an override)
    pub fn receive_positional_input_at(&self, id: NodeId, screen: Vec2) -> bool {
        let n = &self.nodes[id.0 as usize];
        if n.input.receive_positional_everywhere {
            return true;
        }
        match n.hit_test {
            HitTest::Contains => self.contains(id, screen),
            HitTest::Delegate(other) => self.receive_positional_input_at(other, screen),
            HitTest::Inflated { target, margin } => {
                let t = target.unwrap_or(id);
                self.draw_rectangle(t).inflate_mp(margin).contains(self.to_local_space(t, screen))
            }
            HitTest::Custom(f) => (self.hit_fns[f.0 as usize])(self, id, screen),
        }
    }

    /// Sets what `ReceivePositionalInputAt` does for `id` (the default is `Contains`). Cheap: call it whenever the margin changes.
    pub fn set_hit_test(&mut self, id: NodeId, hit_test: HitTest) {
        if self.node(id).hit_test != hit_test {
            self.input_generation += 1;
            self.n(id).hit_test = hit_test;
        }
    }

    /// Registers an owner-supplied `ReceivePositionalInputAt` for `HitTest::Custom`.
    pub fn register_hit_fn(&mut self, f: impl Fn(&Tree, NodeId, Vec2) -> bool + 'static) -> HitFnId {
        self.hit_fns.push(Box::new(f));
        HitFnId(self.hit_fns.len() as u32 - 1)
    }

    /// `Drawable.HandlePositionalInput` of a node, with the key binding container's own `Handle` override.
    fn handles_positional(n: &Node) -> bool {
        n.input.handle_positional_input || n.key_bindings.is_some()
    }

    fn handles_non_positional(n: &Node) -> bool {
        n.input.handle_non_positional_input || n.key_bindings.is_some()
    }

    /// Is `id` below the root (`Drawable.IsRootedAt(InputManager)`)?
    pub fn is_rooted(&self, id: NodeId) -> bool {
        self.is_rooted_at(id, self.root())
    }

    /// Is `id` the node `ancestor` or below it?
    pub fn is_rooted_at(&self, id: NodeId, ancestor: NodeId) -> bool {
        let mut cur = Some(id);
        while let Some(c) = cur {
            if c == ancestor {
                return true;
            }
            cur = self.node(c).parent;
        }
        false
    }

    /// framework: InputManager.buildPositionalInputQueue (+ Drawable/CompositeDrawable.BuildPositionalInputQueue). Fills `queue` with the
    /// drawables that handle positional input and contain `screen`, topmost first (the order input is offered in).
    pub fn positional_input_queue(&self, screen: Vec2, queue: &mut Vec<NodeId>) {
        self.fill_positional_input_queue(screen, queue);
    }

    fn fill_positional_input_queue(&self, screen: Vec2, queue: &mut Vec<NodeId>) -> bool {
        queue.clear();
        let mut cacheable = true;
        for c in &self.node(self.root()).alive {
            if self.node(*c).loaded() {
                self.build_positional_queue(*c, screen, queue, &mut cacheable);
            }
        }
        queue.reverse();
        cacheable
    }

    fn positional_hit_is_cacheable(&self, id: NodeId) -> bool {
        let node = self.node(id);
        node.input.receive_positional_everywhere || match node.hit_test {
            crate::HitTest::Custom(_) => false, // The closure may read state outside the tree.
            crate::HitTest::Delegate(target) => self.positional_hit_is_cacheable(target),
            _ => true,
        }
    }

    fn build_positional_queue(&self, id: NodeId, screen: Vec2, queue: &mut Vec<NodeId>, cacheable: &mut bool) {
        let n = self.node(id);
        if !n.is_present() || !n.input.propagate_input {
            return;
        }
        let positional = Self::handles_positional(n);
        let masked = n.kind.is_composite() && n.masking;
        if (positional || masked) && *cacheable {
            *cacheable = self.positional_hit_is_cacheable(id);
        }
        if positional && self.receive_positional_input_at(id, screen) {
            queue.push(id);
        }
        if n.kind.is_composite() {
            // framework: CompositeDrawable.BuildPositionalInputQueue returns false here (`!ReceivePositionalInputAtSubTree`),
            // so the node's children are not considered (the node itself was queued above)
            if n.input.block_positional_subtree {
                return;
            }
            if masked && !self.receive_positional_input_at(id, screen) {
                return;
            }
            for c in &n.alive {
                if self.node(*c).loaded() {
                    self.build_positional_queue(*c, screen, queue, cacheable);
                }
            }
        }
        // KeyBindingContainer.BuildPositionalInputQueue: `if (Prioritised) { queue.Remove(this); queue.Add(this); }`
        if n.key_bindings.as_ref().is_some_and(|k| k.prioritised) {
            if let Some(i) = queue.iter().position(|q| *q == id) {
                queue.remove(i);
            }
            queue.push(id);
        }
    }

    /// The children of `id`, as `InputManager.buildNonPositionalInputQueue` visits them (back to front, not reversed).
    pub(crate) fn build_non_positional_children(&self, id: NodeId, queue: &mut Vec<NodeId>) {
        for c in &self.node(id).alive {
            if self.node(*c).loaded() {
                self.build_non_positional(*c, queue);
            }
        }
    }

    /// framework: Drawable/CompositeDrawable.BuildNonPositionalInputQueue
    pub(crate) fn build_non_positional(&self, id: NodeId, queue: &mut Vec<NodeId>) -> bool {
        let n = self.node(id);
        if !n.is_present() || !n.input.propagate_input {
            return false;
        }
        if Self::handles_non_positional(n) {
            queue.push(id);
        }
        if n.kind.is_composite() {
            self.build_non_positional_children(id, queue);
        }
        // KeyBindingContainer.BuildNonPositionalInputQueue
        if n.key_bindings.as_ref().is_some_and(|k| k.prioritised) {
            if let Some(i) = queue.iter().position(|q| *q == id) {
                queue.remove(i);
            }
            queue.push(id);
        }
        true
    }

    /// Puts a `KeyBindingContainer`'s bindings on a container.
    pub fn set_key_bindings(&mut self, id: NodeId, set: Option<KeyBindingSet>) {
        assert!(self.node(id).kind.is_composite(), "only containers can have key bindings");
        self.input_generation += 1;
        self.n(id).key_bindings = set.map(Box::new);
    }

    /// Input properties of a node (`HandlePositionalInput`, `RequestsFocus`, ...).
    pub fn set_input(&mut self, id: NodeId, input: InputProps) {
        let old = self.node(id).input;
        if old != input {
            self.focus_requests = self.focus_requests + usize::from(input.requests_focus && input.propagate_input) - usize::from(old.requests_focus && old.propagate_input);
            self.input_generation += 1;
            self.n(id).input = input;
        }
    }
}
