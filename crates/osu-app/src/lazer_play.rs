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
use osu_audio::{AudioEngine, LoopHandle, SampleId};
use osu_lazer::actions::global_action_bindings;
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::overlay::{add_fail_overlay, add_pause_overlay, GameplayMenuOverlay, MenuActions, PlayInfo};
use osu_lazer::report::Pending;
use osu_lazer::resume::{add_resume_overlay, ResumeOverlay};
use osu_lazer::song_select::host::{scaling_content, set_scaling, HostSample};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use winit::keyboard::KeyCode;

/// What a button of the overlays chose.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayMenuEvent {
    /// Continue (`Player.Resume`): the pause overlay hid; the play asks for the click-to-resume cursor or goes on.
    Resume,
    Retry,
    Quit,
    /// The orange cursor was clicked (`ResumeAction`): the play goes on.
    ResumeConfirmed,
}

pub struct PlayMenus {
    tree: Tree,
    input: InputManager,
    emitter: Emitter,
    content: NodeId,
    size: Vec2,
    started: Instant,
    pause: GameplayMenuOverlay,
    fail: GameplayMenuOverlay,
    resume: ResumeOverlay,
    events: Rc<RefCell<Vec<PlayMenuEvent>>>,
    info: Rc<Cell<PlayInfo>>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    inputs: Vec<Input>,
    samples: SampleBank,
    assets: PathBuf,
    loop_sample: Option<(Option<SampleId>, Option<LoopHandle>)>,
    /// A pause loop that was started (`Gameplay/pause-loop`).
    loop_playing: bool,
    pending_samples: Vec<HostSample>,
    /// The last time an overlay was up (ms on the overlays' clock): they fade out for a while after.
    last_active: f64,
}

fn container(tree: &mut Tree, parent: NodeId, name: &'static str) -> NodeId {
    let n = tree.add(parent, Kind::Container);
    tree.set_type_name(n, name);
    tree.set_relative_size_axes(n, Axes::BOTH);
    tree.set_width(n, 1.0);
    tree.set_height(n, 1.0);
    n
}

impl PlayMenus {
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2], download_icon: Option<Texture>) -> PlayMenus {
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
        // Player.load: the resume overlay is in the ruleset, below the pause and fail overlays
        let resume = add_resume_overlay(&mut tree, &mut input, global, push(PlayMenuEvent::ResumeConfirmed));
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
        let mut p = Pending::default();
        pause.load_complete(&mut tree, &mut p);
        fail.load_complete(&mut tree, &mut p);
        PlayMenus {
            tree,
            input,
            emitter: Emitter::new(),
            content,
            size,
            started: Instant::now(),
            pause,
            fail,
            resume,
            events,
            info,
            sink,
            inputs: Vec::new(),
            samples: SampleBank::new(Some(assets.to_path_buf())),
            assets: assets.to_path_buf(),
            loop_sample: None,
            loop_playing: false,
            pending_samples: Vec::new(),
            last_active: f64::NEG_INFINITY,
        }
    }

    fn now(&self) -> f64 {
        self.started.elapsed().as_secs_f64() * 1000.0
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
    }

    /// An overlay is up (the window's keys and pointer go here).
    pub fn is_active(&self) -> bool {
        self.pause.is_visible() || self.fail.is_visible() || self.resume.is_visible()
    }

    /// An overlay is up or still fading out, or the pause loop plays: the frame has work.
    pub fn needs_frame(&self) -> bool {
        self.is_active() || self.loop_playing || self.now() - self.last_active <= 700.0
    }

    pub fn fail_visible(&self) -> bool {
        self.fail.is_visible()
    }

    /// `Player.Pause`: the pause overlay shows (the resume overlay, if up, goes: `CancelResume`).
    pub fn show_pause(&mut self, retries: i32, info: PlayInfo) {
        self.tree.set_clock_time(ClockId(0), self.now());
        self.info.set(info);
        let mut p = Pending::default();
        self.resume.hide(&mut self.tree);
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

    /// `DrawableRuleset.RequestResume`: the orange cursor appears at `at` (window pixels).
    pub fn show_resume(&mut self, at: [f32; 2]) {
        self.tree.set_clock_time(ClockId(0), self.now());
        let local = self.tree.to_local_space(self.content, v2(at[0], at[1]));
        self.resume.show(&mut self.tree, local);
    }

    /// Everything goes: the play restarted, or ended.
    pub fn hide_all(&mut self) {
        self.tree.set_clock_time(ClockId(0), self.now());
        let mut p = Pending::default();
        self.pause.hide(&mut self.tree, &mut p);
        self.fail.hide(&mut self.tree, &mut p);
        self.resume.hide(&mut self.tree);
        self.events.borrow_mut().clear();
    }

    // ---- input ----

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.inputs.push(Input::MouseMove(v2(x, y)));
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.inputs.push(Input::MouseButton(b, down));
    }

    pub fn key(&mut self, code: KeyCode, down: bool) {
        if let Some(k) = ui_key(code) {
            self.inputs.push(Input::Key(k, down));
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
        let t = self.now();
        if self.is_active() {
            self.last_active = t;
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        }
        self.tree.set_clock_time(ClockId(0), t);
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        self.tree.update();
        self.resume.update_circulars(&mut self.tree);
        self.tree.update();
        let mut found: Vec<(String, Vec<(String, String)>)> = Vec::new();
        for e in self.sink.borrow_mut().drain(..).filter(|e| e.kind == "sample") {
            found.push((e.event, e.details));
        }
        for (name, details) in found {
            self.queue_sample(&name, &details);
        }
        for s in std::mem::take(&mut self.pending_samples) {
            self.samples.play(audio, &s);
        }
        self.update_pause_loop(audio);
        std::mem::take(&mut *self.events.borrow_mut())
    }

    /// `Gameplay/pause-loop` plays while the pause overlay says it does (`pauseLoop.IsPlaying`).
    fn update_pause_loop(&mut self, audio: &AudioEngine) {
        let want = self.pause.pause_loop_playing();
        if want == self.loop_playing {
            return;
        }
        self.loop_playing = want;
        let (id, handle) = self.loop_sample.get_or_insert_with(|| {
            let id = ["mp3", "wav"].iter()
                .find_map(|ext| audio.load_ui_sample(&self.assets.join(format!("Samples.Gameplay.pause-loop.{ext}"))).ok());
            (id, None)
        });
        if want {
            if let (Some(id), None) = (*id, handle.as_ref()) {
                *handle = audio.start_loop(id, 1.0, 0.0, 1.0);
            }
        } else if let Some(h) = handle.take() {
            audio.stop_loop(h);
        }
    }

    pub(crate) fn stop_pause_loop(&mut self, audio: &AudioEngine) {
        self.loop_playing = false;
        if let Some((_, handle)) = self.loop_sample.as_mut()
            && let Some(handle) = handle.take()
        {
            audio.stop_loop(handle);
        }
    }

    /// Plays one named sample of lazer's resources now (the fail sound).
    pub fn play_sample(&mut self, audio: &AudioEngine, name: &str) {
        self.samples.play(audio, &HostSample { name: name.to_string(), frequency: 1.0, volume: 1.0, balance: 0.0 });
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
    }
}
