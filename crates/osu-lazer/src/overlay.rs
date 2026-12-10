//! `GameplayMenuOverlay` and its `PauseOverlay`: the pause menu of a play (a dimmed screen with a header, the Continue / Retry / Quit
//! buttons and the play's retry count, progress and accuracy).
//!
//! lazer: osu.Game/Screens/Play/GameplayMenuOverlay.cs GameplayMenuOverlay
//! lazer: osu.Game/Screens/Play/PauseOverlay.cs PauseOverlay
//! lazer: osu.Game/Screens/Play/FailOverlay.cs FailOverlay
//! framework: osu.Framework/Graphics/Containers/VisibilityContainer.cs, OverlayContainer.cs
//!
//! Not modelled: the failed score's save button is a picture only (`SaveFailedScoreButton`: this client saves no replays, lazer shows
//! it disabled as "replay unavailable" when the play has no `SaveReplay`), localisation (the English strings), `windowActive` (always active:
//! the pause loop's target volume is 1 while visible), and the sample volume transform (only its completion matters: the loop stops
//! then, and until then the overlay is present). Scrolling over the overlay (`Handle(ScrollEvent)`) goes to the global action container, which here has no scroll handler: unhandled.

use crate::actions::GlobalAction;
use crate::button::{add_dialog_button, ButtonAction, ButtonKind, DialogButton};
use crate::colour::{color4_bytes, OsuColour};
use crate::hover::{HoverSampleSet, LastHoverPlayback};
use crate::report::{Reporter, SamplePlay};
use crate::selection::SelectionCycle;
use crate::sound::{add_skinnable_sound, SkinnableSound};
use crate::text::{init_osu_sprite_text, osu_text_flow_add_text};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

const TRANSITION_DURATION: f64 = 200.0;
const BUTTON_HEIGHT: f32 = 80.0;
const BACKGROUND_ALPHA: f32 = 0.75;

/// What `GameplayMenuOverlay.updateInfoText` reads from the play (`IGameplayClock`, `GameplayState`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PlayInfo {
    /// `getSongProgress()`: `None` without a gameplay clock or state.
    pub progress: Option<i32>,
    /// `gameplayState.ScoreProcessor.Accuracy.Value` (0..1): `None` without a gameplay state.
    pub accuracy: Option<f64>,
}

/// `OnResume`, `OnRetry`, `OnQuit`: what the buttons do (besides hiding the overlay).
pub type MenuAction = Box<dyn FnMut(&mut Tree, &mut dyn Reporter)>;

#[derive(Default)]
pub struct MenuActions {
    /// `FailOverlay` footer: the glyph of the save button (`FontAwesome.Solid.Download`, U+F019).
    pub footer_icon: Option<Texture>,
    pub on_resume: Option<MenuAction>,
    pub on_retry: Option<MenuAction>,
    pub on_quit: Option<MenuAction>,
}

struct Inner {
    node: NodeId,
    buttons: SelectionCycle,
    info_flow: TextFlow,
    pause_loop: SkinnableSound,
    /// `State.Value == Visibility.Visible`
    visible: Cell<bool>,
    /// `LoadComplete` has run
    loaded: Cell<bool>,
    retries: Cell<i32>,
    play_info: RefCell<Box<dyn FnMut() -> PlayInfo>>,
    /// `pauseLoop.IsPlaying`
    pause_loop_playing: Cell<bool>,
    /// `PauseOverlay.BackAction` (the first button) or `GameplayMenuOverlay.BackAction` (the last)
    back_triggers_first: bool,
    /// `PauseOverlay.OnPressed` also takes `PauseGameplay`
    pause_gameplay_clicks_first: bool,
}

/// A `GameplayMenuOverlay` in the tree. Cloning gives another handle to the same overlay.
#[derive(Clone)]
pub struct GameplayMenuOverlay {
    i: Rc<Inner>,
}

/// Which overlay: the pause overlay differs in its header, its back action and the `PauseGameplay` action.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum MenuKind {
    Pause,
    Fail,
}

impl GameplayMenuOverlay {
    /// The overlay's root node.
    pub fn node(&self) -> NodeId {
        self.i.node
    }

    pub fn buttons(&self) -> &SelectionCycle {
        &self.i.buttons
    }

    /// `State.Value == Visible`
    pub fn is_visible(&self) -> bool {
        self.i.visible.get()
    }

    /// `pauseLoop.IsPlaying`
    pub fn pause_loop_playing(&self) -> bool {
        self.i.pause_loop_playing.get()
    }

    /// `Retries = value`
    pub fn set_retries(&self, tree: &mut Tree, value: i32) {
        if value == self.i.retries.get() {
            return;
        }
        self.i.retries.set(value);
        if self.i.loaded.get() {
            self.update_info_text(tree);
        }
    }

    /// `State.Value = value` (`Show()` / `Hide()`): `GameplayMenuOverlay.load` subscribed `InternalButtons.Deselect()`, and once
    /// loaded `VisibilityContainer.UpdateState` (`PopIn` / `PopOut`) and the trace's overlay hook follow, in that order.
    pub fn set_visible(&self, tree: &mut Tree, value: bool, rep: &mut dyn Reporter) {
        if self.i.visible.get() == value {
            return;
        }
        self.i.visible.set(value);
        // OverlayContainer (VisibilityContainer): hidden overlays take no input
        let mut input = tree.node(self.i.node).input;
        input.propagate_input = value;
        tree.set_input(self.i.node, input);
        self.i.buttons.deselect(tree);
        if self.i.loaded.get() {
            self.update_state(tree, value, rep);
            rep.report("overlay", if value { "visible" } else { "hidden" }, &[("node", self.i.node.0.to_string())]);
        }
    }

    pub fn show(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.set_visible(tree, true, rep);
    }

    pub fn hide(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        self.set_visible(tree, false, rep);
    }

    /// `VisibilityContainer.LoadComplete`: `State.BindValueChanged(UpdateState, State.Value == Visible || !didInitialHide)`. The overlay
    /// starts hidden (`LoadAsyncComplete` did `PopOut` and `FinishTransforms`), so only a visible state runs `UpdateState` now.
    pub fn load_complete(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        if self.i.loaded.get() {
            return;
        }
        self.i.loaded.set(true);
        // the children complete loading before their parent
        for i in 0..self.i.buttons.count() {
            self.i.buttons.button(i).load_complete(tree);
        }
        if self.i.visible.get() {
            self.update_state(tree, true, rep);
            // the trace hook runs after LoadComplete and reports a visible container
            rep.report("overlay", "visible", &[("node", self.i.node.0.to_string())]);
        }
    }

    fn update_state(&self, tree: &mut Tree, visible: bool, rep: &mut dyn Reporter) {
        if visible {
            self.pop_in(tree, rep);
        } else {
            self.pop_out(tree);
        }
    }

    /// lazer: GameplayMenuOverlay.PopIn
    fn pop_in(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        tree.apply_op(self.i.node, Op::FadeIn { duration: crate::fast_mode::duration(TRANSITION_DURATION), easing: Easing::In });
        self.update_info_text(tree);
        // startPauseLoop: pauseLoop.VolumeTo(targetVolume, ...); pauseLoop.Play()
        let mut p = SamplePlay::new("Gameplay/pause-loop");
        p.looping = true;
        p.report(rep);
        self.i.pause_loop_playing.set(true);
        // IsPresent => base.IsPresent || pauseLoop.IsPlaying
        tree.set_always_present(self.i.node, true);
    }

    /// lazer: GameplayMenuOverlay.PopOut
    fn pop_out(&self, tree: &mut Tree) {
        tree.apply_op(self.i.node, Op::FadeOut { duration: crate::fast_mode::duration(TRANSITION_DURATION), easing: Easing::In });
        // stopPauseLoop: pauseLoop.VolumeTo(targetVolume, 200, OutQuad).Finally(_ => pauseLoop.Stop())
        // shortcut: the volume has no drawable member here; the transform that matters is its end, modelled as an alpha transform of the
        // sound node to its current value (1). Finally also fires on abort: not modelled, nothing aborts it in the slice.
        let alpha = tree.node(self.i.pause_loop.node).alpha;
        let s = tree.apply_op(self.i.pause_loop.node, Op::FadeTo { alpha, duration: crate::fast_mode::duration(TRANSITION_DURATION), easing: Easing::OutQuad });
        let me = self.clone();
        tree.seq_on_complete(s, move |tree, _| {
            me.i.pause_loop_playing.set(false);
            tree.set_always_present(me.i.node, false);
        });
    }

    /// lazer: GameplayMenuOverlay.updateInfoText
    fn update_info_text(&self, tree: &mut Tree) {
        let flow = self.i.info_flow;
        tree.text_flow_clear(flow);
        let font = OsuFont::get_font(Typeface::Torus, 18.0, FontWeight::Medium, false, false);
        osu_text_flow_add_text(tree, flow, "Retry count: ", &font, None);
        osu_text_flow_add_text(tree, flow, &self.i.retries.get().to_string(), &font, Some(FontWeight::Bold));
        let info = (*self.i.play_info.borrow_mut())();
        if let Some(progress) = info.progress {
            tree.text_flow_new_line(flow, false);
            osu_text_flow_add_text(tree, flow, "Song progress: ", &font, None);
            osu_text_flow_add_text(tree, flow, &format!("{progress}%"), &font, Some(FontWeight::Bold));
        }
        if let Some(accuracy) = info.accuracy {
            tree.text_flow_new_line(flow, false);
            osu_text_flow_add_text(tree, flow, "Accuracy", &font, None);
            osu_text_flow_add_text(tree, flow, ": ", &font, None);
            osu_text_flow_add_text(tree, flow, &format_accuracy(accuracy), &font, Some(FontWeight::Bold));
        }
    }

    /// lazer: GameplayMenuOverlay.OnPressed (+ PauseOverlay.OnPressed). `Back` triggers a click on a button, which the manager runs
    /// after the handler.
    fn on_pressed(&self, tree: &mut Tree, ctx: &mut HandlerCtx, action: GlobalAction) -> bool {
        let click = |ctx: &mut HandlerCtx, b: &DialogButton| ctx.trigger(b.node(), EventKind::Click { button: MouseButton::Left, down_position: None });
        let b = &self.i.buttons;
        if action == GlobalAction::PauseGameplay && self.i.pause_gameplay_clicks_first {
            click(ctx, &b.button(0));
            return true;
        }
        match action {
            GlobalAction::SelectPrevious => {
                b.select_previous(tree);
                true
            }
            GlobalAction::SelectNext => {
                b.select_next(tree);
                true
            }
            GlobalAction::Back => {
                // BackAction: the first (pause) or last button's click
                if b.count() > 0 {
                    let target = if self.i.back_triggers_first { b.button(0) } else { b.button(b.count() - 1) };
                    click(ctx, &target);
                }
                true
            }
            GlobalAction::Select => {
                // SelectAction: InternalButtons.Selected?.TriggerClick()
                if let Some(sel) = b.selected() {
                    click(ctx, &sel);
                }
                true
            }
            GlobalAction::PauseGameplay => false,
        }
    }
}

/// lazer: `double.FormatAccuracy()` = `ToLocalisableString("0.00%")`
pub fn format_accuracy(accuracy: f64) -> String {
    crate::hud::util::format_accuracy(accuracy)
}

/// `new FailOverlay { OnRetry, OnQuit }` (`Header` is `GameplayMenuOverlayStrings.FailedHeader`, "failed"): no Continue button, `Back` presses the
/// last button, and the footer holds the failed score's save button.
pub fn add_fail_overlay(tree: &mut Tree, input: &mut InputManager, parent: NodeId, actions: MenuActions, last_hover_playback: LastHoverPlayback, play_info: impl FnMut() -> PlayInfo + 'static) -> GameplayMenuOverlay {
    add_menu_overlay(tree, input, parent, MenuKind::Fail, "FailOverlay", "failed", actions, last_hover_playback, Box::new(play_info))
}

/// lazer: FailOverlay.load: the footer's grey bar with the `SaveFailedScoreButton`.
// shortcut: the button is its picture (`DownloadButton`'s nodes that are present, in lazer's order) and does nothing: no replay is
// saved by this client. Upgrade when failed plays are kept as local scores.
fn add_fail_footer(tree: &mut Tree, footer: NodeId, icon: Option<Texture>) {
    let bar = tree.add(footer, Kind::Container);
    tree.set_anchor(bar, Anchor::BOTTOM_LEFT);
    tree.set_origin(bar, Anchor::BOTTOM_LEFT);
    tree.set_relative_size_axes(bar, Axes::X);
    tree.set_width(bar, 1.0);
    // TwoLayerButton.SIZE_EXTENDED.Y
    tree.set_height(bar, 50.0);
    let bg = tree.add(bar, Kind::Box);
    tree.set_relative_size_axes(bg, Axes::BOTH);
    tree.set_width(bg, 1.0);
    tree.set_height(bg, 1.0);
    tree.set_colour(bg, ColourInfo::from_color4(color4_bytes(0x33, 0x33, 0x33, 255)));
    let flow = tree.add(bar, Kind::FillFlow);
    tree.set_anchor(flow, Anchor::CENTRE);
    tree.set_origin(flow, Anchor::CENTRE);
    tree.set_auto_size_axes(flow, Axes::X);
    tree.set_relative_size_axes(flow, Axes::Y);
    tree.set_height(flow, 1.0);
    tree.set_spacing(flow, v2(5.0, 5.0));
    tree.set_padding(flow, MarginPadding { left: 10.0, right: 10.0, top: 10.0, bottom: 10.0 });
    tree.set_direction(flow, FillDirection::Horizontal);
    let save = tree.add(flow, Kind::Container);
    tree.set_type_name(save, "SaveFailedScoreButton");
    tree.set_size(save, v2(300.0, 30.0));
    let download = tree.add(save, Kind::Container);
    tree.set_type_name(download, "DownloadButton");
    tree.set_relative_size_axes(download, Axes::BOTH);
    tree.set_width(download, 1.0);
    tree.set_height(download, 1.0);
    let sounds = tree.add(download, Kind::Container);
    tree.set_type_name(sounds, "HoverClickSounds");
    tree.set_relative_size_axes(sounds, Axes::BOTH);
    tree.set_width(sounds, 1.0);
    tree.set_height(sounds, 1.0);
    let wrap = tree.add(download, Kind::Container);
    tree.set_relative_size_axes(wrap, Axes::BOTH);
    tree.set_width(wrap, 1.0);
    tree.set_height(wrap, 1.0);
    let content = tree.add(wrap, Kind::Container);
    tree.set_anchor(content, Anchor::CENTRE);
    tree.set_origin(content, Anchor::CENTRE);
    tree.set_relative_size_axes(content, Axes::BOTH);
    tree.set_width(content, 1.0);
    tree.set_height(content, 1.0);
    tree.set_corner_radius(content, 10.0);
    tree.set_corner_exponent(content, 2.5);
    tree.set_masking(content, true);
    // OsuAnimatedButton: `EdgeEffect` (Shadow, radius 5, black at 0.04), then the hover box (alpha 0)
    tree.set_edge_effect(content, EdgeEffect { kind: EdgeEffectType::Shadow, radius: 5.0, colour: Color4::new(0.0, 0.0, 0.0, 0.04), ..EdgeEffect::default() });
    // GrayButton: Background (Gray4, `NotDownloaded`), then the icon
    let back = tree.add(content, Kind::Box);
    tree.set_relative_size_axes(back, Axes::BOTH);
    tree.set_width(back, 1.0);
    tree.set_height(back, 1.0);
    tree.set_colour(back, ColourInfo::from_color4(color4_bytes(0x44, 0x44, 0x44, 255)));
    let hover = tree.add(content, Kind::Box);
    tree.set_relative_size_axes(hover, Axes::BOTH);
    tree.set_width(hover, 1.0);
    tree.set_height(hover, 1.0);
    tree.set_alpha(hover, 0.0);
    tree.set_blending(hover, BlendingParameters::ADDITIVE);
    tree.set_colour(hover, ColourInfo::from_color4(Color4::new(1.0, 1.0, 1.0, 0.1)));
    let glyph = osu_ui::icons::add_sprite_icon(tree, content, icon);
    tree.set_anchor(glyph, Anchor::CENTRE);
    tree.set_origin(glyph, Anchor::CENTRE);
    tree.set_size(glyph, v2(13.0, 13.0));
}

/// `new PauseOverlay { OnResume, OnRetry, OnQuit }` added to `parent` (`Header` is `GameplayMenuOverlayStrings.PausedHeader`, "paused").
/// The overlay starts hidden (alpha 0, as `LoadAsyncComplete` leaves it). Call `load_complete` when it is added to a running tree, after
/// `show` if the play is paused already.
pub fn add_pause_overlay(tree: &mut Tree, input: &mut InputManager, parent: NodeId, actions: MenuActions, last_hover_playback: LastHoverPlayback, play_info: impl FnMut() -> PlayInfo + 'static) -> GameplayMenuOverlay {
    add_menu_overlay(tree, input, parent, MenuKind::Pause, "PauseOverlay", "paused", actions, last_hover_playback, Box::new(play_info))
}

#[allow(clippy::too_many_arguments)]
fn add_menu_overlay(
    tree: &mut Tree,
    input: &mut InputManager,
    parent: NodeId,
    kind: MenuKind,
    type_name: &'static str,
    header: &str,
    actions: MenuActions,
    last_hover_playback: LastHoverPlayback,
    play_info: Box<dyn FnMut() -> PlayInfo>,
) -> GameplayMenuOverlay {
    let colours = OsuColour::new();
    // GameplayMenuOverlay(): RelativeSizeAxes = Axes.Both
    let node = tree.add(parent, Kind::Container);
    tree.set_type_name(node, type_name);
    tree.set_relative_size_axes(node, Axes::BOTH);
    tree.set_width(node, 1.0);
    tree.set_height(node, 1.0);

    // load(): Children = [pauseLoop, Box, GridContainer]
    let pause_loop = add_skinnable_sound(tree, node, "Gameplay/pause-loop");
    let bg = tree.add(node, Kind::Box);
    tree.set_relative_size_axes(bg, Axes::BOTH);
    tree.set_width(bg, 1.0);
    tree.set_height(bg, 1.0);
    tree.set_colour(bg, ColourInfo::from_color4(Color4::BLACK));
    tree.set_alpha(bg, BACKGROUND_ALPHA);

    let grid = tree.add(node, Kind::Grid);
    tree.set_relative_size_axes(grid, Axes::BOTH);
    tree.set_width(grid, 1.0);
    tree.set_height(grid, 1.0);
    tree.set_grid_dimensions(grid, &[Dimension::DISTRIBUTED, Dimension::AUTO_SIZE, Dimension::DISTRIBUTED, Dimension::AUTO_SIZE], &[]);

    // header
    let h = tree.add_grid_cell(grid, 0, 0, Kind::Text);
    init_osu_sprite_text(tree, h);
    tree.set_text(h, header);
    tree.set_font(h, OsuFont::get_font(Typeface::TorusAlternate, 48.0, FontWeight::SemiBold, false, false));
    tree.set_spacing(h, v2(5.0, 5.0));
    tree.set_origin(h, Anchor::CENTRE);
    tree.set_anchor(h, Anchor::CENTRE);
    tree.set_colour(h, ColourInfo::from_color4(colours.yellow));

    // InternalButtons
    let flow = tree.add_grid_cell(grid, 1, 0, Kind::FillFlow);
    tree.set_type_name(flow, "SelectionCycleFillFlowContainer");
    tree.set_origin(flow, Anchor::CENTRE);
    tree.set_anchor(flow, Anchor::CENTRE);
    tree.set_relative_size_axes(flow, Axes::X);
    tree.set_width(flow, 1.0);
    tree.set_padding(flow, MarginPadding { left: 50.0, right: 50.0, ..MarginPadding::ZERO });
    tree.set_auto_size_axes(flow, Axes::Y);
    tree.set_direction(flow, FillDirection::Vertical);
    tree.set_spacing(flow, v2(2.0, 2.0));
    tree.set_masking(flow, true);
    let buttons = SelectionCycle::new(flow);

    // playInfoText
    let info_outer = tree.add_grid_cell(grid, 2, 0, Kind::Container);
    let info_flow = tree.make_text_flow(info_outer, "OsuTextFlowContainer");
    // (the default creation parameters `cp => cp.Font = OsuFont.GetFont(size: 18)` are `updateInfoText`'s font)
    tree.set_anchor(info_flow.outer, Anchor::CENTRE);
    tree.set_origin(info_flow.outer, Anchor::CENTRE);
    tree.set_text_anchor(info_flow, Anchor::CENTRE);
    tree.set_text_flow_auto_size_axes(info_flow, Axes::BOTH);

    // FooterContent
    let footer = tree.add_grid_cell(grid, 3, 0, Kind::Container);
    tree.set_auto_size_axes(footer, Axes::Y);
    tree.set_relative_size_axes(footer, Axes::X);
    tree.set_width(footer, 1.0);

    let overlay = GameplayMenuOverlay {
        i: Rc::new(Inner {
            node,
            buttons,
            info_flow,
            pause_loop,
            visible: Cell::new(false),
            loaded: Cell::new(false),
            retries: Cell::new(0),
            play_info: RefCell::new(play_info),
            pause_loop_playing: Cell::new(false),
            back_triggers_first: kind == MenuKind::Pause,
            pause_gameplay_clicks_first: kind == MenuKind::Pause,
        }),
    };

    // buttons: OnResume (Continue, green), OnRetry (Retry, dark yellow), OnQuit (Quit, 170 27 39)
    let add_button = |tree: &mut Tree, input: &mut InputManager, text: &str, colour: Color4, action: Option<MenuAction>| {
        let Some(action) = action else { return };
        let action = Rc::new(RefCell::new(action));
        let button = add_dialog_button(tree, input, flow, "Button", ButtonKind::GameplayMenu, HoverSampleSet::Button, last_hover_playback.clone());
        button.set_text(tree, text);
        button.set_button_colour(tree, colour);
        tree.set_origin(button.node(), Anchor::TOP_CENTRE);
        tree.set_anchor(button.node(), Anchor::TOP_CENTRE);
        tree.set_height(button.node(), BUTTON_HEIGHT);
        let o = overlay.clone();
        let act: ButtonAction = Box::new(move |tree, rep| {
            // action?.Invoke(); Hide();
            (action.borrow_mut())(tree, rep);
            o.hide(tree, rep);
        });
        button.set_action(tree, Some(act));
        overlay.i.buttons.add(button);
    };
    add_button(tree, input, "Continue", colours.green, actions.on_resume);
    add_button(tree, input, "Retry", colours.yellow_dark, actions.on_retry);
    add_button(tree, input, "Quit", color4_bytes(170, 27, 39, 255), actions.on_quit);
    if kind == MenuKind::Fail {
        add_fail_footer(tree, footer, actions.footer_icon.clone());
    }

    // updateInfoText() in load
    overlay.update_info_text(tree);

    // LoadAsyncComplete: the overlay starts hidden (PopOut + FinishTransforms): alpha 0, no pause loop
    tree.set_alpha(node, 0.0);

    // the overlay's own input: OverlayContainer.OnHover / OnMouseDown / OnMouseMove => BlockPositionalInput, ReceivePositionalInputAt
    // => true, DragBlocksClick => false, IKeyBindingHandler<GlobalAction>
    tree.set_input(
        node,
        InputProps {
            handle_positional_input: true,
            handle_non_positional_input: true,
            key_binding_handler: true,
            drag_blocks_click: false,
            receive_positional_everywhere: true,
            // VisibilityContainer: no input while hidden
            propagate_input: false,
            ..InputProps::DEFAULT
        },
    );
    let o = overlay.clone();
    input.set_handler(
        node,
        Box::new(move |tree, ctx, ev| match &ev.kind {
            EventKind::Hover | EventKind::MouseDown { .. } | EventKind::MouseMove { .. } => true,
            // lazer: GameplayMenuOverlay.Handle(ScrollEvent): `globalAction.TriggerEvent(e)` when the cursor is over the overlay. The
            // `GlobalActionContainer` has no binding for a bare wheel step or for Alt+wheel (its volume bindings are `Alt+Up/Down/Left/Right`
            // keys; the wheel is `ScrollAdjustsVolume`'s, a sibling of the screens in `OsuGame`), so `TriggerEvent` answers unhandled (false);
            // the app's global Alt+wheel (`lazer_volume::route`) sits above the screens. STRONG: read in GlobalActionContainer.cs.
            EventKind::Scroll { .. } => false,
            EventKind::KeyBindingPress { action, .. } => o.on_pressed(tree, ctx, GlobalAction::from_id(*action)),
            _ => false,
        }),
    );
    overlay
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::report::Pending;

    fn shown_alpha(fast: bool) -> f32 {
        crate::fast_mode::set(fast);
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        let overlay = add_pause_overlay(
            &mut tree,
            &mut input,
            root,
            MenuActions { on_resume: Some(Box::new(|_, _| {})), on_retry: Some(Box::new(|_, _| {})), on_quit: Some(Box::new(|_, _| {})), footer_icon: None },
            Rc::default(),
            || PlayInfo { progress: None, accuracy: None },
        );
        let mut rep = Pending::default();
        overlay.load_complete(&mut tree, &mut rep);
        overlay.show(&mut tree, &mut rep);
        tree.set_clock_time(ClockId(0), 0.0);
        tree.update();
        tree.node(overlay.node()).alpha
    }

    #[test]
    fn fast_mode_pops_the_pause_overlay_in_at_once() {
        // off: the 200 ms pop-in has barely begun at t=0
        assert!(shown_alpha(false) < 1.0);
        // on: fully shown at once
        assert_eq!(shown_alpha(true), 1.0);
        crate::fast_mode::set(false);
    }
}
