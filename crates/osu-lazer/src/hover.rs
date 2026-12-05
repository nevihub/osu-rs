//! `HoverSounds` and `HoverClickSounds`: a component that plays a sample when the mouse enters its parent (debounced across the whole
//! game) and, for `HoverClickSounds`, when it is clicked. They draw nothing; their trace entries are the samples they play.
//!
//! lazer: osu.Game/Graphics/UserInterface/HoverSounds.cs HoverSounds
//! lazer: osu.Game/Graphics/UserInterface/HoverClickSounds.cs HoverClickSounds
//! lazer: osu.Game/Graphics/UserInterface/HoverSampleDebounceComponent.cs HoverSampleDebounceComponent.OnHover
//! lazer: osu.Game/Graphics/UserInterface/HoverSampleSet.cs HoverSampleSet.GetResourceName

use crate::report::play_with_random_pitch;
use osu_ui::*;
use std::cell::Cell;
use std::rc::Rc;

/// lazer: OsuGameBase.SAMPLE_DEBOUNCE_TIME
pub const SAMPLE_DEBOUNCE_TIME: f64 = 20.0;

/// lazer: HoverSampleSet
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum HoverSampleSet {
    Default,
    Button,
    ButtonSidebar,
    TabSelect,
    DialogCancel,
    DialogOk,
    MenuOpen,
}

impl HoverSampleSet {
    /// lazer: HoverSampleSetExtensions.GetResourceName
    pub fn resource_name(self) -> &'static str {
        match self {
            HoverSampleSet::Default => "default",
            HoverSampleSet::Button => "button",
            HoverSampleSet::ButtonSidebar => "button-sidebar",
            HoverSampleSet::TabSelect => "tabselect",
            HoverSampleSet::DialogCancel => "dialog-cancel",
            HoverSampleSet::DialogOk => "dialog-ok",
            HoverSampleSet::MenuOpen => "menu-open",
        }
    }
}

/// `SessionStatics` `Static.LastHoverSoundPlaybackTime`: shared by every hover sound of the game.
pub type LastHoverPlayback = Rc<Cell<Option<f64>>>;

/// Adds a `HoverClickSounds` (`click` true) or `HoverSounds` to `parent` and gives it its handler.
///
/// The sample files exist in `Resources/Samples/UI`; the trace only names them (`UI/{set}-hover`, `-select`, `-select-disabled`). A
/// set without its own files falls back to `default` in lazer; every set used by the slice has files, so the fallback is not modelled
/// (`shortcut:` add it when a screen uses a set without files, the oracle's `sample` name shows which store entry played).
///
/// `enabled` is the `Enabled` bindable (bound to the button's); a disabled component plays no hover sample and the `-select-disabled`
/// click sample.
pub fn add_hover_sounds(tree: &mut Tree, input: &mut InputManager, parent: NodeId, sample_set: HoverSampleSet, click: bool, last_playback: LastHoverPlayback, enabled: Rc<Cell<bool>>) -> NodeId {
    // HoverSounds: RelativeSizeAxes = Axes.Both
    let id = tree.add(parent, Kind::Container);
    tree.set_type_name(id, if click { "HoverClickSounds" } else { "HoverSounds" });
    tree.set_relative_size_axes(id, Axes::BOTH);
    tree.set_width(id, 1.0);
    tree.set_height(id, 1.0);
    tree.set_input(id, InputProps { handle_positional_input: true, ..InputProps::DEFAULT });
    let set = sample_set.resource_name();
    input.set_handler(
        id,
        Box::new(move |_tree, ctx, ev| {
            match &ev.kind {
                // lazer: HoverSampleDebounceComponent.OnHover
                EventKind::Hover => {
                    // hover sounds shouldn't be played during scroll operations.
                    if !ev.mouse_buttons.is_empty() {
                        return false;
                    }
                    let enough_time_passed = match last_playback.get() {
                        None => true,
                        Some(last) => ev.time - last >= SAMPLE_DEBOUNCE_TIME,
                    };
                    if enough_time_passed {
                        // lazer: HoverSounds.PlayHoverSample
                        if enabled.get() {
                            play_with_random_pitch(&format!("UI/{set}-hover"), 0.02, ctx);
                        }
                        last_playback.set(Some(ev.time));
                    }
                    false
                }
                // lazer: HoverClickSounds.OnClick (left button only)
                EventKind::Click { button, .. } if click => {
                    if *button == MouseButton::Left {
                        // PlayClickSample
                        let name = if enabled.get() { format!("UI/{set}-select") } else { format!("UI/{set}-select-disabled") };
                        play_with_random_pitch(&name, 0.01, ctx);
                    }
                    false
                }
                _ => false,
            }
        }),
    );
    id
}
