//! lazer's overlays of a play (pause, fail, click-to-resume) in the play window, under Presentation=Lazer.
//!
//! The play is a separate app with its own scene; these overlays live in a tree of their own (lazer's `ScalingContainer` and
//! `GlobalActionContainer` around them, as `lazer_menu` has) that is drawn after the play's frame in window space, and fed the window's
//! keys and pointer while one of them is up. The play itself stays as it is: it is paused while an overlay is up.
//!
//! lazer: osu.Game/Screens/Play/Player.cs Player.Pause / Resume / Restart, osu.Game/Screens/Play/PauseOverlay.cs, FailOverlay.cs,
//! osu.Game.Rulesets.Osu/UI/OsuResumeOverlay.cs (ported in `osu_lazer::overlay` and `osu_lazer::resume`)

use crate::lazer_menu::ui_key;
use crate::lazer_select::SampleBank;
use crate::timed::Button;
use crate::sounds::FailSound;
use osu_audio::{AudioEngine, DecodedSample, LoopHandle, PreparedUiSample, SampleId};
use osu_lazer::actions::global_action_bindings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::overlay::{add_fail_overlay, add_pause_overlay, GameplayMenuOverlay, MenuActions, PlayInfo};
use osu_lazer::report::Pending;
use osu_lazer::delayed_resume::{add_delayed_resume_overlay, DelayedResumeOverlay};
use osu_lazer::resume::{add_resume_overlay_with_skin, ResumeOverlay, ResumeSkin};
use osu_lazer::song_select::host::{container, scaling_content, set_scaling, HostSample};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{mpsc::{Receiver, TryRecvError}, Arc};
use std::time::Instant;
use winit::keyboard::KeyCode;

/// What a button of the overlays chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMenuEvent {
    /// Continue (`Player.Resume`): the pause overlay hid; the play asks for the click-to-resume cursor or goes on.
    Resume,
    Retry,
    Quit,
    /// The orange cursor was clicked (`ResumeAction`): the play goes on, consuming the confirming button until release.
    ResumeConfirmed(Option<Button>),
    /// Escape or the pause key was held to its delay while a resume overlay was up: cancel the resume and
    /// bring the pause overlay back (`Player.Pause` while resuming: `DrawableRuleset.CancelResume`).
    CancelResume,
}

/// What `route_overlay_key` wants `App` to do when the resume overlay is up.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OverlayKeyAction {
    /// Not handled by any overlay.
    PassThrough,
    /// Consumed by an overlay.
    Consumed,
    /// Escape or the pause key was pressed while `OsuResumeOverlay` is up: re-open the pause overlay.
    CancelResumeToPause,
    /// Escape (or the pause key) while the fail animation runs: the `FailOverlay` shows at once.
    // lazer: Player.OnExiting (`GameplayState.HasFailed`: `failAnimationContainer` completes and `onFailComplete` shows the overlay).
    // PROVEN: `reference/golden/ui/events/esc-fail.json` (the overlay shows at the key's time, 2 s before it does by itself).
    ShowFailNow,
}

/// State needed to route a key edge for `PlayMenus`.
#[derive(Clone, Copy, Debug)]
pub struct OverlayKeyState {
    pub overlay_up: bool,
    pub resume_wait: bool,
    pub in_pause_phase: bool,
    pub pause_key: KeyCode,
    /// The fail animation is running (the fail screen before its overlay shows).
    pub fail_animating: bool,
}

/// Routes a key edge for `PlayMenus` while an overlay is up or a key is still held there.
/// Hit keys (Z/X) while `resume_wait` is true are NOT sent here; they travel through the unified `TimedInput` queue.
pub fn route_overlay_key(
    menus: Option<&mut PlayMenus>,
    state: OverlayKeyState,
    code: KeyCode,
    pressed: bool,
    repeat: bool,
) -> OverlayKeyAction {
    let Some(m) = menus else {
        return OverlayKeyAction::PassThrough;
    };
    // A release reaches the overlays' input manager only while an overlay is up or a key is still held there.
    // When a rebound pause key (e.g. P) was mapped to synthetic Escape on press, release Escape too so it never sticks.
    if !pressed && (state.overlay_up || m.has_any_key_down()) {
        m.key(code, false);
        if code == state.pause_key && code != KeyCode::Escape {
            m.key(KeyCode::Escape, false);
        }
    }
    if !state.overlay_up {
        return OverlayKeyAction::PassThrough;
    }
    if state.resume_wait {
        // lazer: HoldForMenuButton.HoldButton.OnPressed/OnReleased (Back and PauseGameplay): with
        // `AlwaysRequireHoldingForPause` the press only begins the hold and a release aborts it
        // (`BeginConfirm`/`AbortConfirm`); the completed hold confirms, and `Player.Pause` then cancels the
        // resume (`CancelResume`, Player.cs:1079-1083). Without the setting the press confirms at once.
        if crate::settings::require_hold() && (code == KeyCode::Escape || code == state.pause_key) {
            let now = m.now();
            let delay = crate::settings::hold_delay();
            if pressed {
                if !repeat {
                    m.resume_cancel_hold.press(now, delay);
                }
            } else {
                m.resume_cancel_hold.release_with(now, delay);
            }
            return OverlayKeyAction::Consumed;
        }
        if pressed && !repeat && (code == KeyCode::Escape || code == state.pause_key) {
            return OverlayKeyAction::CancelResumeToPause;
        }
        return OverlayKeyAction::Consumed;
    }
    if !m.is_active() && state.fail_animating && pressed && !repeat && (code == KeyCode::Escape || code == state.pause_key) {
        return OverlayKeyAction::ShowFailNow;
    }
    if !m.is_active() || repeat {
        return OverlayKeyAction::Consumed;
    }
    let mapped = if state.in_pause_phase && code == state.pause_key { KeyCode::Escape } else { code };
    m.key(mapped, pressed);
    OverlayKeyAction::Consumed
}

/// A sound a worker decodes; `None` comes back for one that cannot be played. Dropping it drops the sound.
type Decoding<T> = Receiver<Option<T>>;

fn decode_on_worker<T: Send + 'static>(name: &str, decode: impl FnOnce() -> Option<T> + Send + 'static) -> Decoding<T> {
    let (tx, rx) = std::sync::mpsc::channel();
    // (a thread that cannot start drops `tx`, which reads as a sound that cannot be played)
    let _ = std::thread::Builder::new().name(name.into()).spawn(move || { let _ = tx.send(decode()); });
    rx
}

/// The worker's answer, once: `None` while it still decodes.
fn take_decoded<T>(loading: &mut Option<Decoding<T>>) -> Option<Option<T>> {
    let answer = match loading.as_ref()?.try_recv() {
        Err(TryRecvError::Empty) => return None,
        answer => answer.ok().flatten(),
    };
    *loading = None;
    Some(answer)
}

enum PlayInput {
    Ui(Input),
}

pub struct PlayMenus {
    tree: Tree,
    menu_cursor: crate::menu_cursor::Sprite,
    input: InputManager,
    emitter: Emitter,
    content: NodeId,
    /// `OsuPlayfieldAdjustmentContainer`: the playfield's place in the window, where the ruleset hosts `OsuResumeOverlay`
    adjust: NodeId,
    size: Vec2,
    started: Instant,
    pause: GameplayMenuOverlay,
    fail: GameplayMenuOverlay,
    resume: ResumeOverlay,
    /// the countdown an Autopilot or Touch Device play resumes through instead of `resume`
    delayed_resume: DelayedResumeOverlay,
    events: Rc<RefCell<Vec<PlayMenuEvent>>>,
    info: Rc<Cell<PlayInfo>>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    inputs: Vec<PlayInput>,
    inputs_scratch: Vec<PlayInput>,
    pointer: Vec2,
    mouse_left: bool,
    mouse_right: bool,
    key_z: bool,
    key_x: bool,
    samples: SampleBank,
    assets: PathBuf,
    /// The pause loop: on its way from the worker, then its id (`Some(None)`: it cannot be played), and the running loop.
    loop_loading: Option<Decoding<(PathBuf, PreparedUiSample)>>,
    loop_sample: Option<Option<SampleId>>,
    loop_handle: Option<LoopHandle>,
    /// The fail sound: on its way from the worker, then kept for the play's next fail.
    fail_loading: Option<Decoding<DecodedSample>>,
    fail_sample: Option<SampleId>,
    /// A pause loop that was started (`Gameplay/pause-loop`).
    loop_playing: bool,
    /// Escape/pause held during a resume overlay (`HoldButton.BeginConfirm` with `AlwaysRequireHoldingForPause`):
    /// completes at the hold delay in `frame_into` as [`PlayMenuEvent::CancelResume`], aborts on release.
    resume_cancel_hold: crate::play_keys::RetryHold,
    /// When the running loop started fading in (`GameplayMenuOverlay.startPauseLoop`: `VolumeTo(1, 200, InQuint)`).
    loop_started_at: Option<f64>,
    /// When the overlay hid while its loop was still fading out, and the volume then (`stopPauseLoop`: `VolumeTo(0, 200, OutQuad)`).
    loop_hiding: Option<(f64, f32)>,
    pending_samples: Vec<HostSample>,
    pending_samples_scratch: Vec<HostSample>,
    found_scratch: Vec<(String, Vec<(String, String)>)>,
    /// The last time an overlay was up (ms on the overlays' clock): they fade out for a while after.
    last_active: f64,
}

/// lazer: OsuPlayfieldAdjustmentContainer (`Layout::for_window`): the 512 x 384 playfield in the window, not scaled by the UI scale.
fn place_playfield(tree: &mut Tree, adjust: NodeId, window: Vec2) {
    let l = osu_render::Layout::for_window(window.x, window.y);
    tree.set_position(adjust, v2(l.offset[0], l.offset[1]));
    tree.set_scale(adjust, v2(l.scale, l.scale));
}

impl PlayMenus {
    pub fn new(
        fonts: FontStore,
        assets: &Path,
        size: [f32; 2],
        download_icon: Option<Texture>,
        cursor_skin: Option<(bool, Option<&osu_lazer::legacy::LegacyFieldSkin>)>,
    ) -> PlayMenus {
        let size = v2(size[0], size[1]);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let sink: Rc<RefCell<Vec<TraceEvent>>> = Rc::default();
        {
            let sink = sink.clone();
            input.set_sink(move |t| sink.borrow_mut().push(t.clone()));
        }
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let events: Rc<RefCell<Vec<PlayMenuEvent>>> = Rc::default();
        let info = Rc::new(Cell::new(PlayInfo { progress: None, accuracy: None }));
        let push = |e: PlayMenuEvent| {
            let events = events.clone();
            Box::new(move |_: &mut Tree, _: &mut dyn osu_lazer::report::Reporter| events.borrow_mut().push(e)) as osu_lazer::button::ButtonAction
        };
        // one of each for the run: a registered picture stays, and every play builds these overlays
        static CURSORS: std::sync::OnceLock<[Option<Texture>; 2]> = std::sync::OnceLock::new();
        let [trail, menu_cursor] = CURSORS.get_or_init(|| {
            let mut textures = TextureStore::new(assets, "resources", 2.0);
            ["Cursor/cursortrail", "Cursor/menu-cursor"].map(|name| textures.get(name))
        });
        let trail_texture = trail.clone().unwrap_or_else(osu_lazer::resume::resume_no_trail);
        let (triangles, legacy) = cursor_skin.unwrap_or((false, None));
        // Player.load: the resume overlay is in the ruleset, below the pause and fail overlays
        let adjust = tree.add(root, Kind::Container);
        tree.set_type_name(adjust, "OsuPlayfieldAdjustmentContainer");
        tree.set_size(adjust, v2(osu_render::PLAYFIELD_SIZE[0], osu_render::PLAYFIELD_SIZE[1]));
        place_playfield(&mut tree, adjust, size);
        let resume = add_resume_overlay_with_skin(&mut tree, &mut input, adjust, push(PlayMenuEvent::ResumeConfirmed(None)), ResumeSkin { triangles, trail_texture, legacy });
        // lazer: DrawableOsuRuleset.CreateResumeOverlay picks one resume overlay per play; both live here and the app shows
        // the delayed countdown for Autopilot and Touch Device, the click-to-resume cursor otherwise
        let delayed_resume = add_delayed_resume_overlay(&mut tree, &mut input, adjust, push(PlayMenuEvent::ResumeConfirmed(None)));
        let hover = LastHoverPlayback::default();
        let play_info = |info: &Rc<Cell<PlayInfo>>| {
            let info = info.clone();
            move || info.get()
        };
        let pause = add_pause_overlay(
            &mut tree,
            &mut input,
            global,
            MenuActions { on_resume: Some(push(PlayMenuEvent::Resume)), on_retry: Some(push(PlayMenuEvent::Retry)), on_quit: Some(push(PlayMenuEvent::Quit)), footer_icon: None },
            hover.clone(),
            play_info(&info),
        );
        let fail = add_fail_overlay(
            &mut tree,
            &mut input,
            global,
            MenuActions { on_resume: None, on_retry: Some(push(PlayMenuEvent::Retry)), on_quit: Some(push(PlayMenuEvent::Quit)), footer_icon: download_icon },
            hover,
            play_info(&info),
        );
        let menu_cursor = crate::menu_cursor::Sprite::new(&mut tree, content, menu_cursor.clone());
        let mut p = Pending::default();
        pause.load_complete(&mut tree, &mut p);
        fail.load_complete(&mut tree, &mut p);
        osu_lazer::ui_scale::refresh(&mut tree, content);
        tree.update();
        PlayMenus {
            tree,
            menu_cursor,
            input,
            emitter: Emitter::new(),
            content,
            adjust,
            size,
            started: Instant::now(),
            pause,
            fail,
            resume,
            delayed_resume,
            events,
            info,
            sink,
            inputs: Vec::new(),
            inputs_scratch: Vec::new(),
            pointer: Vec2::ZERO,
            mouse_left: false,
            mouse_right: false,
            key_z: false,
            key_x: false,
            samples: SampleBank::new(Some(assets.to_path_buf())),
            assets: assets.to_path_buf(),
            loop_loading: None,
            loop_sample: None,
            loop_handle: None,
            fail_loading: None,
            fail_sample: None,
            loop_playing: false,
            resume_cancel_hold: crate::play_keys::RetryHold::default(),
            loop_started_at: None,
            loop_hiding: None,
            pending_samples: Vec::new(),
            pending_samples_scratch: Vec::new(),
            found_scratch: Vec::new(),
            last_active: f64::NEG_INFINITY,
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// The first overlay is about to show, maybe long after `new`: the overlays' clock starts here, in the window as it is now.
    pub(crate) fn begin(&mut self, (w, h): (u32, u32)) {
        self.started = Instant::now();
        self.resize(w as f32, h as f32);
    }

    pub fn resize(&mut self, w: f32, h: f32) {
        let size = v2(w, h);
        if size == self.size {
            return;
        }
        self.size = size;
        let root = self.tree.root();
        self.tree.set_size(root, size);
        set_scaling(&mut self.tree, self.content, size);
        place_playfield(&mut self.tree, self.adjust, size);
    }

    /// An overlay is up (the window's keys and pointer go here).
    pub fn is_active(&self) -> bool {
        self.pause.is_visible() || self.fail.is_visible() || self.resume.is_visible() || self.delayed_resume.is_visible()
    }

    /// An overlay is up or still fading out, or the pause loop plays, or inputs (e.g. a button release) are queued: the frame has work.
    pub fn needs_frame(&self) -> bool {
        self.is_active() || self.loop_playing || self.now() - self.last_active <= 700.0 || !self.inputs.is_empty() || self.loading_sound()
    }

    /// A worker still decodes the pause loop or the fail sound.
    pub fn loading_sound(&self) -> bool {
        self.loop_loading.is_some() || self.fail_loading.is_some()
    }

    pub fn fail_visible(&self) -> bool {
        self.fail.is_visible()
    }

    /// The click-to-resume target owns its own cursor. During a screenshot the
    /// OS pointer stays hidden even if the menu cursor is temporarily absent.
    pub fn draws_menu_cursor(&self) -> bool {
        (self.pause.is_visible() || self.fail.is_visible()) && self.menu_cursor.loaded(&self.tree)
    }

    pub fn delayed_resume_visible(&self) -> bool {
        self.delayed_resume.is_visible()
    }

    pub fn has_any_key_down(&self) -> bool {
        self.input.has_any_key_down() || !self.inputs.is_empty()
    }

    /// The local cursor's place in window pixels (the overlay's space is the playfield's).
    pub fn resume_local_cursor_pos(&self) -> [f32; 2] {
        let p = self.tree.to_screen_space(self.resume.node(), self.resume.local_cursor_pos(&self.tree));
        [p.x, p.y]
    }

    /// `Player.Pause`: the pause overlay shows (the resume overlay, if up, goes: `CancelResume`).
    pub fn show_pause(&mut self, retries: i32, info: PlayInfo) {
        self.tree.set_clock_time(ClockId(0), self.now());
        self.info.set(info);
        let mut p = Pending::default();
        self.resume.hide(&mut self.tree);
        self.delayed_resume.hide(&mut self.tree);
        self.pause.set_retries(&mut self.tree, retries);
        self.pause.show(&mut self.tree, &mut p);
        self.play_pending(&mut p);
    }

    /// The fail overlay shows (`Player.onFailComplete`).
    pub fn show_fail(&mut self, retries: i32, info: PlayInfo) {
        self.tree.set_clock_time(ClockId(0), self.now());
        self.info.set(info);
        let mut p = Pending::default();
        self.fail.set_retries(&mut self.tree, retries);
        self.fail.show(&mut self.tree, &mut p);
        self.play_pending(&mut p);
    }

    /// `DrawableRuleset.RequestResume`: the orange cursor appears at `at` (window pixels), while the local cursor
    /// and hit-testing start at the real `pointer` (window pixels) and held state matches `held` (`[z, x, mouse_left, mouse_right]`).
    pub fn show_resume(&mut self, at: [f32; 2], pointer: [f32; 2], cursor_scale: f32, held: [bool; 4]) {
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        if self.pause.is_visible() {
            let mut p = Pending::default();
            self.pause.hide(&mut self.tree, &mut p);
        }
        let local = self.tree.to_local_space(self.resume.node(), v2(at[0], at[1]));
        self.pointer = self.tree.to_local_space(self.resume.node(), v2(pointer[0], pointer[1]));
        self.key_z = held[0];
        self.key_x = held[1];
        self.mouse_left = held[2];
        self.mouse_right = held[3];
        self.input.cancel_all_mouse_buttons(&mut self.tree, t);
        self.resume.set_cursor_sizes(&mut self.tree, cursor_scale, crate::settings::current().cursor_size);
        self.resume.show(&mut self.tree, local);
        // Ensure `scale_container` and `click_cursor_node` have their updated transforms before hover hit-testing.
        self.tree.update();
        self.input.update(&mut self.tree, t, &[Input::MouseMove(v2(pointer[0], pointer[1]))]);
        // lazer: OsuResumeOverlay.LocalCursor tracks the real pointer position, matching hit-testing.
        self.resume.set_local_cursor_input(&mut self.tree, self.pointer, self.mouse_left || self.key_z, self.mouse_right || self.key_x);
    }

    /// `DrawableRuleset.RequestResume` for an Autopilot or Touch Device play: the pause overlay hid and the delayed
    /// countdown shows where the ruleset is (`DelayedResumeOverlay`, scaled 0.65). No click confirms it; its `Update`
    /// fires `ResumeConfirmed` when the count reaches zero, and the app restarts the clock there.
    pub fn show_delayed_resume(&mut self) {
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        if self.pause.is_visible() {
            let mut p = Pending::default();
            self.pause.hide(&mut self.tree, &mut p);
        }
        self.resume.hide(&mut self.tree);
        self.resume_cancel_hold = crate::play_keys::RetryHold::default();
        self.delayed_resume.show(&mut self.tree, t);
    }

    /// Processes a pointer move in window pixels immediately while `OsuResumeOverlay` is up.
    pub fn resume_move(&mut self, pos: [f32; 2]) {
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        let pos = v2(pos[0], pos[1]);
        self.pointer = self.tree.to_local_space(self.resume.node(), pos);
        self.input.update(&mut self.tree, t, &[Input::MouseMove(pos)]);
        self.resume.set_local_cursor_input(&mut self.tree, self.pointer, self.mouse_left || self.key_z, self.mouse_right || self.key_x);
    }

    /// Processes one hit-key or mouse-button edge in order while `OsuResumeOverlay` is up.
    /// Returns `true` when this edge confirmed resume.
    /// lazer: RulesetInputManager.cs ~140 (`mouseDisabled`), KeyBindingContainer.cs ~322 (single-binding concurrency).
    pub fn resume_button(&mut self, button: Button, down: bool, mouse_buttons: bool) -> bool {
        if !mouse_buttons && matches!(button, Button::MouseLeft | Button::MouseRight) {
            return false;
        }
        let left_held = self.key_z || self.mouse_left;
        let right_held = self.key_x || self.mouse_right;
        let action_already_held = match button {
            Button::Z | Button::MouseLeft => left_held,
            Button::X | Button::MouseRight => right_held,
        };
        let slot = match button {
            Button::Z => &mut self.key_z,
            Button::X => &mut self.key_x,
            Button::MouseLeft => &mut self.mouse_left,
            Button::MouseRight => &mut self.mouse_right,
        };
        if *slot == down {
            return false;
        }
        *slot = down;
        self.resume.set_local_cursor_input(&mut self.tree, self.pointer, self.mouse_left || self.key_z, self.mouse_right || self.key_x);
        if !down || action_already_held {
            return false;
        }
        let before = self.events.borrow().len();
        let mut p = Pending::default();
        let confirmed = self.resume.press(&mut self.tree, &mut p);
        self.play_pending(&mut p);
        if confirmed {
            self.events.borrow_mut().truncate(before);
        }
        confirmed
    }

    /// Releases all held hit keys and mouse buttons in the overlay (e.g. on focus loss).
    pub fn release_held_inputs(&mut self) {
        self.menu_cursor.release(&mut self.tree);
        self.key_z = false;
        self.key_x = false;
        self.mouse_left = false;
        self.mouse_right = false;
        self.inputs.retain(|ev| {
            !matches!(ev, PlayInput::Ui(Input::MouseButton(_, true) | Input::Key(_, true)))
        });
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        self.input.cancel_all_mouse_buttons(&mut self.tree, t);
        self.resume.set_local_cursor_input(&mut self.tree, self.pointer, false, false);
        // lazer: HoldForMenuButton.HoldButton.OnReleased (Back / PauseGameplay) -> AbortConfirm. A focus loss releases
        // the key holding cancel-resume too, so its stale hold must not complete on a later resume overlay.
        self.resume_cancel_hold.release_with(t, crate::settings::hold_delay());
    }

    /// Everything goes: the play restarted, or ended.
    pub fn hide_all(&mut self) {
        self.menu_cursor.release(&mut self.tree);
        let t = self.now();
        self.tree.set_clock_time(ClockId(0), t);
        let mut p = Pending::default();
        self.pause.hide(&mut self.tree, &mut p);
        self.fail.hide(&mut self.tree, &mut p);
        self.resume.hide(&mut self.tree);
        self.delayed_resume.hide(&mut self.tree);
        self.resume_cancel_hold = crate::play_keys::RetryHold::default();
        self.input.cancel_all_mouse_buttons(&mut self.tree, t);
        self.events.borrow_mut().clear();
    }

    // ---- input ----

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.menu_cursor.moved(&mut self.tree, v2(x, y));
        self.inputs.push(PlayInput::Ui(Input::MouseMove(v2(x, y))));
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.menu_cursor.pointer = None;
        self.inputs.push(PlayInput::Ui(Input::CursorLeft));
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.menu_cursor.button(&mut self.tree, down);
        self.inputs.push(PlayInput::Ui(Input::MouseButton(b, down)));
    }

    pub fn key(&mut self, code: KeyCode, down: bool) {
        if let Some(k) = ui_key(code) {
            self.inputs.push(PlayInput::Ui(Input::Key(k, down)));
        }
    }



    // ---- frames ----

    fn play_pending(&mut self, p: &mut Pending) {
        for e in p.0.drain(..).filter(|e| e.kind == "sample") {
            self.queue_sample(&e.event, &e.details);
        }
    }

    fn queue_sample(&mut self, name: &str, details: &[(String, String)]) {
        let number = |k: &str, default: f64| details.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse().ok()).unwrap_or(default);
        // the pause loop is a loop: it follows the overlay's `pause_loop_playing`
        if details.iter().any(|(k, v)| k == "looping" && v == "true") {
            return;
        }
        self.pending_samples.push(HostSample { name: name.to_string(), frequency: number("frequency", 1.0), volume: number("volume", 1.0) * number("global_volume", 1.0), balance: number("balance", 0.0) });
    }

    /// One frame at the wall clock: the inputs, the tree, the sounds. Returns what the buttons chose.
    pub fn frame(&mut self, audio: &AudioEngine) -> Vec<PlayMenuEvent> {
        let mut out = Vec::new();
        self.frame_into(audio, &mut out);
        out
    }

    /// One frame at the wall clock into `out` (cleared first), keeping internal queue capacities.
    pub fn frame_into(&mut self, audio: &AudioEngine, out: &mut Vec<PlayMenuEvent>) {
        out.clear();
        let t = self.now();
        if self.is_active() {
            self.last_active = t;
            osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        }
        self.tree.set_clock_time(ClockId(0), t);
        std::mem::swap(&mut self.inputs, &mut self.inputs_scratch);
        for i in 0..self.inputs_scratch.len() {
            let PlayInput::Ui(input) = self.inputs_scratch[i];
            match input {
                Input::MouseMove(pos) => {
                    self.pointer = self.tree.to_local_space(self.resume.node(), pos);
                }
                Input::MouseButton(MouseButton::Left, down) => self.mouse_left = down,
                Input::MouseButton(MouseButton::Right, down) => self.mouse_right = down,
                _ => {}
            }
            let before = self.events.borrow().len();
            self.input.update(&mut self.tree, t, &[input]);
            if let Input::MouseButton(b, true) = input {
                let btn = match b {
                    MouseButton::Left => Some(Button::MouseLeft),
                    MouseButton::Right => Some(Button::MouseRight),
                    _ => None,
                };
                let mut evs = self.events.borrow_mut();
                for ev in &mut evs[before..] {
                    if matches!(ev, PlayMenuEvent::ResumeConfirmed(None)) {
                        *ev = PlayMenuEvent::ResumeConfirmed(btn);
                    }
                }
            }
        }
        self.inputs_scratch.clear();
        self.resume.set_local_cursor_input(&mut self.tree, self.pointer, self.mouse_left || self.key_z, self.mouse_right || self.key_x);
        self.resume.pre_update(&mut self.tree, t);
        self.input.update(&mut self.tree, t, &[]);
        // a completed Escape/pause hold cancels the resume before the countdown can complete this frame
        // (`HoldButton.Confirm` -> `Player.Pause` -> `CancelResume`); otherwise the countdown runs
        if self.resume_cancel_hold.fired_with(t, crate::settings::hold_delay()) {
            self.events.borrow_mut().push(PlayMenuEvent::CancelResume);
        } else {
            // lazer: DelayedResumeOverlay.Update (its countdown samples go out with this frame's sounds; at zero it fires
            // ResumeConfirmed, which the app answers by restarting the gameplay clock)
            let mut p = Pending::default();
            self.delayed_resume.update(&mut self.tree, t, &mut p);
            self.play_pending(&mut p);
        }
        let menu = self.draws_menu_cursor();
        self.menu_cursor.place(&mut self.tree, t, menu);
        self.tree.update();
        self.resume.update_circulars(&mut self.tree);
        self.delayed_resume.update_circulars(&mut self.tree);
        self.tree.update();
        self.found_scratch.clear();
        {
            let mut sink = self.sink.borrow_mut();
            if !sink.is_empty() {
                for e in sink.drain(..).filter(|e| e.kind == "sample") {
                    self.found_scratch.push((e.event, e.details));
                }
            }
        }
        for i in 0..self.found_scratch.len() {
            let (name, details) = std::mem::take(&mut self.found_scratch[i]);
            self.queue_sample(&name, &details);
        }
        std::mem::swap(&mut self.pending_samples, &mut self.pending_samples_scratch);
        for i in 0..self.pending_samples_scratch.len() {
            self.samples.play(audio, &self.pending_samples_scratch[i]);
        }
        self.pending_samples_scratch.clear();
        if let Some(sample) = take_decoded(&mut self.fail_loading) {
            self.fail_sample = sample.and_then(|s| audio.load_decoded_sample(s).ok());
            self.start_fail_sound(audio);
        }
        self.update_pause_loop(audio);
        out.extend(self.events.borrow_mut().drain(..));
    }

    /// `Gameplay/pause-loop` plays while a menu overlay says it does (`pauseLoop.IsPlaying`, on the pause and on the
    /// fail overlay alike), fading in over the 200 ms transition (`startPauseLoop`'s `VolumeTo(1, 200, InQuint)`)
    /// and out over the same (`stopPauseLoop`'s `VolumeTo(0, 200, OutQuad)`, stopped when the fade completes: the
    /// tree's `pause_loop_playing` stays up until then).
    fn update_pause_loop(&mut self, audio: &AudioEngine) {
        const TRANSITION_MS: f64 = 200.0;
        let want = self.pause.pause_loop_playing() || self.fail.pause_loop_playing();
        let visible = self.pause.is_visible() || self.fail.is_visible();
        let now = self.now();
        let mut start = false;
        if let Some(sample) = take_decoded(&mut self.loop_loading) {
            self.loop_sample = Some(sample.and_then(|(key, s)| audio.register_ui_sample(&key, s).ok()));
            // (the overlay may be gone by now)
            start = self.loop_playing;
        }
        if want && !self.loop_playing {
            self.loop_playing = true;
            self.loop_started_at = Some(now);
            self.loop_hiding = None;
            start = true;
            if self.loop_sample.is_none() && self.loop_loading.is_none() {
                let (assets, decode) = (self.assets.clone(), audio.ui_sample_decoder());
                self.loop_loading = Some(decode_on_worker("pause-loop", move || {
                    ["mp3", "wav"].iter().find_map(|ext| {
                        let path = assets.join(format!("Samples.Gameplay.pause-loop.{ext}"));
                        let sample = decode(std::fs::read(&path).ok()?).ok()?;
                        Some((path, sample))
                    })
                }));
            }
        } else if !want && self.loop_playing {
            self.loop_playing = false;
            self.loop_started_at = None;
            self.loop_hiding = None;
            if let Some(h) = self.loop_handle.take() {
                audio.stop_loop(h);
            }
            return;
        }
        if start && visible && self.loop_handle.is_none() && let Some(Some(id)) = self.loop_sample {
            self.loop_handle = audio.start_loop(id, 0.0, 0.0, 1.0);
        }
        let Some(h) = self.loop_handle.as_ref() else { return };
        if visible {
            self.loop_hiding = None;
            let from = self.loop_started_at.unwrap_or(now);
            let v = Easing::InQuint.apply(((now - from) / TRANSITION_MS).clamp(0.0, 1.0)) as f32;
            audio.set_loop_volume(*h, v);
        } else if self.loop_playing {
            let started = self.loop_started_at.unwrap_or(now);
            let in_vol = Easing::InQuint.apply(((now - started) / TRANSITION_MS).clamp(0.0, 1.0)) as f32;
            let (at, from) = *self.loop_hiding.get_or_insert((now, in_vol));
            let v = from * (1.0 - Easing::OutQuad.apply(((now - at) / TRANSITION_MS).clamp(0.0, 1.0)) as f32);
            audio.set_loop_volume(*h, v.max(0.0));
        }
    }

    /// The play goes on, restarts or is left: the pause loop and the fail sound end, and one still being decoded never starts.
    // lazer: Player.OnExiting (`failAnimationContainer?.Stop()`, `PauseOverlay?.StopAllSamples()`, `FailOverlay?.StopAllSamples()`)
    pub fn stop_sounds(&mut self, audio: &AudioEngine) {
        self.fail_loading = None;
        if let Some(id) = self.fail_sample { audio.stop_sample(id); }
        self.loop_playing = false;
        self.loop_started_at = None;
        self.loop_hiding = None;
        if let Some(handle) = self.loop_handle.take() {
            audio.stop_loop(handle);
        }
    }

    /// Plays the fail sound; the first time as soon as a worker has decoded it.
    // lazer: FailAnimationContainer.Start (`failSample.Play()`)
    pub fn play_fail_sound(&mut self, audio: &AudioEngine, sound: &Arc<FailSound>) {
        if self.fail_sample.is_some() {
            return self.start_fail_sound(audio);
        }
        let (sound, decode) = (Arc::clone(sound), audio.sample_decoder());
        self.fail_loading = Some(decode_on_worker("fail-sound", move || decode(sound.read()?).ok()));
    }

    fn start_fail_sound(&self, audio: &AudioEngine) {
        if let Some(id) = self.fail_sample { audio.play_sample_pitched(id, 1.0, 0.0, 1.0); }
    }

    // lazer: Player.cs Player.fadeOut. Leave the screen's last overlay visible under
    // the outgoing player's alpha. The next screen owns input, sounds and the cursor.
    pub(crate) fn draw_exiting(&mut self, scene: &mut Scene, size: [f32; 2], alpha: f32) {
        self.resize(size[0], size[1]);
        let root = self.tree.root();
        self.tree.set_alpha(root, alpha);
        self.tree.update();
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }

    /// Appends the overlays' drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        let now = self.now();
        // the overlays fade out over 200 to 500 ms after they hide
        if now - self.last_active > 700.0 {
            return;
        }
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
        if self.draws_menu_cursor() {
            crate::menu_cursor::submit(self.menu_cursor.quad(&self.tree));
        }
    }
}
