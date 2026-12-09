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

struct HoverSession {
    time: Box<dyn Fn() -> f64>,
    last_playback: Cell<Option<f64>>,
}

thread_local! {
    static SESSION: std::cell::RefCell<Option<HoverSession>> = const { std::cell::RefCell::new(None) };
}

/// Runs the window's input trees with one hover timestamp and a common monotonic clock.
pub fn with_hover_session<R>(run: impl FnOnce() -> R) -> R {
    let start = std::time::Instant::now();
    with_session_clock(move || start.elapsed().as_secs_f64() * 1000.0, run)
}

fn with_session_clock<R>(time: impl Fn() -> f64 + 'static, run: impl FnOnce() -> R) -> R {
    struct Reset(Option<HoverSession>);
    impl Drop for Reset {
        fn drop(&mut self) {
            SESSION.replace(self.0.take());
        }
    }
    let _reset = Reset(SESSION.replace(Some(HoverSession { time: Box::new(time), last_playback: Cell::new(None) })));
    run()
}

fn claim_hover(time: f64, last_playback: &Cell<Option<f64>>) -> bool {
    if last_playback.get().is_some_and(|last| time - last < SAMPLE_DEBOUNCE_TIME) {
        return false;
    }
    last_playback.set(Some(time));
    true
}

/// `enabled` is `HoverSounds.Enabled`: the debounce slot is taken either way, a disabled component only plays nothing.
pub(crate) fn play_hover_sample(ctx: &mut dyn crate::report::Reporter, time: f64, last_playback: &LastHoverPlayback, sample_set: HoverSampleSet, enabled: bool) {
    let set = sample_set.resource_name();
    // lazer: osu.Game/Graphics/UserInterface/HoverSampleDebounceComponent.cs HoverSampleDebounceComponent.load
    let claimed = SESSION.with_borrow(|session| match session {
        Some(session) => claim_hover((session.time)(), &session.last_playback),
        None => claim_hover(time, last_playback),
    });
    // lazer: HoverSounds.PlayHoverSample (`if (!Enabled.Value) return;` runs after the debounce has taken its slot)
    if claimed && enabled {
        // lazer: HoverSounds.load gets `UI/{set}-hover` and falls back to `UI/default-hover` when the set has no file; the
        // dialog-ok, dialog-cancel, menu-open and tabselect hover files are not in lazer's resources (PROVEN by the oracle
        // dialog trace: hovering the Ok button plays `UI/default-hover`), so those sets play the default. Their select files
        // exist. shortcut: a user skin's own `dialog-ok-hover` etc. is not looked up first (that needs the name chain in the
        // app's sample resolution); upgrade when a skin provides one.
        let hover_set = match sample_set {
            HoverSampleSet::DialogOk | HoverSampleSet::DialogCancel | HoverSampleSet::MenuOpen | HoverSampleSet::TabSelect => "default",
            _ => set,
        };
        play_with_random_pitch(&format!("UI/{hover_set}-hover"), 0.02, ctx);
    }
}

pub(crate) fn play_click_sample(ctx: &mut dyn crate::report::Reporter, sample_set: HoverSampleSet, enabled: bool) {
    let set = sample_set.resource_name();
    let name = if enabled { format!("UI/{set}-select") } else { format!("UI/{set}-select-disabled") };
    play_with_random_pitch(&name, 0.01, ctx);
}

/// Adds a `HoverClickSounds` (`click` true) or `HoverSounds` to `parent` and gives it its handler.
///
/// The sample files exist in `Resources/Samples/UI`; the trace only names them (`UI/{set}-hover`, `-select`, `-select-disabled`). A
/// set without its own hover file falls back to `default` in lazer (modelled in `play_hover_sample`); a skin's own file for such
/// a set is a `shortcut:` there.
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
                    play_hover_sample(ctx, ev.time, &last_playback, sample_set, enabled.get());
                    false
                }
                // lazer: HoverClickSounds.OnClick (left button only)
                EventKind::Click { button, .. } if click => {
                    if *button == MouseButton::Left {
                        play_click_sample(ctx, sample_set, enabled.get());
                    }
                    false
                }
                _ => false,
            }
        }),
    );
    id
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_session_debounces_across_input_trees() {
        let now = Rc::new(Cell::new(100.0));
        let clock = now.clone();
        with_session_clock(move || clock.get(), || {
            let samples = Rc::new(Cell::new(0));
            for (session_time, tree_time) in [(100.0, 500.0), (110.0, 150.0), (120.0, 10.0)] {
                let mut tree = Tree::new();
                let mut input = InputManager::new();
                let root = tree.root();
                tree.set_size(root, Vec2::splat(100.0));
                add_hover_sounds(&mut tree, &mut input, root, HoverSampleSet::Default, false, LastHoverPlayback::default(), Rc::new(Cell::new(true)));
                tree.update();
                let count = samples.clone();
                input.set_sink(move |trace| {
                    if trace.kind == "sample" {
                        count.set(count.get() + 1);
                    }
                });
                now.set(session_time);
                input.update(&mut tree, tree_time, &[Input::MouseMove(Vec2::splat(10.0))]);
                assert_eq!(samples.get(), if session_time < 120.0 { 1 } else { 2 });
            }
        });
    }

    /// lazer: HoverSampleDebounceComponent.OnHover takes the debounce slot before `HoverSounds.PlayHoverSample` checks `Enabled`: a disabled
    /// component's hover still blocks an enabled one 20 ms after it, on the same playback record.
    #[test]
    fn a_disabled_hover_takes_the_debounce_slot() {
        let last = LastHoverPlayback::default();
        let mut p = crate::report::Pending::default();
        play_hover_sample(&mut p, 100.0, &last, HoverSampleSet::Default, false);
        assert!(p.0.is_empty(), "a disabled hover plays nothing");
        play_hover_sample(&mut p, 110.0, &last, HoverSampleSet::Default, true);
        assert!(p.0.is_empty(), "an enabled hover 10 ms later is debounced");
        play_hover_sample(&mut p, 130.0, &last, HoverSampleSet::Default, true);
        assert_eq!(p.0.len(), 1);
    }
}
