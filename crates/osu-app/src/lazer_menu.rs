//! lazer's main menu (`osu_lazer::main_menu`) in the menu window: the host side of its feed.
//!
//! Under Presentation=Lazer the game opens on this screen; its Solo button opens lazer's song select (`lazer_select`), and the song
//! select's Back brings it here again. The pieces: the node tree around the screen (lazer's `ScalingContainer`, the global key bindings,
//! the logo's own container above the screen stack), the input of the window turned into the framework's inputs, the frame order of
//! `osu_lazer::main_menu` (see its module docs), the beat of the menu music ([`beat_source`]) and the menu cursor.
//!
//! lazer: osu.Game/OsuGame.cs (ScalingContainer, the logo container above the screens), osu.Game/Screens/Menu/MainMenu.cs

use crate::lazer_select::SampleBank;
use osu_audio::MusicLevels;
use osu_lazer::actions::global_action_bindings;
use osu_lazer::dialog::{add_dialog_overlay, confirm_exit_content, DialogOverlay};
use osu_lazer::hover::LastHoverPlayback;
use osu_lazer::results::accuracy::Fixups;
use osu_lazer::main_menu::intro::{game_wide_flash_for, outro_logo, IntroEvent};
use osu_lazer::main_menu::intro_any::{Intro, IntroKind};
use osu_lazer::main_menu::{Amplitudes, Assets, BeatSource, EffectPoint, MainMenuEvent, MainMenuScreen, MenuConfig, OsuLogo, ScreenConfig, TimingPoint};
use osu_lazer::main_menu::events::Outbox;
use osu_lazer::report::Pending;
use osu_lazer::song_select::host::{scaling_content, set_scaling, HostSample};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Instant;
use winit::keyboard::KeyCode;

/// The framework key of a window key (`None`: a key no ported screen listens to).
pub fn ui_key(code: KeyCode) -> Option<Key> {
    let name: String = match code {
        KeyCode::Escape => "Escape".into(),
        KeyCode::Enter | KeyCode::NumpadEnter => "Enter".into(),
        KeyCode::Space => "Space".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::Backspace => "BackSpace".into(),
        KeyCode::ArrowUp => "Up".into(),
        KeyCode::ArrowDown => "Down".into(),
        KeyCode::ArrowLeft => "Left".into(),
        KeyCode::ArrowRight => "Right".into(),
        KeyCode::ShiftLeft => "ShiftLeft".into(),
        KeyCode::ShiftRight => "ShiftRight".into(),
        KeyCode::ControlLeft => "ControlLeft".into(),
        KeyCode::ControlRight => "ControlRight".into(),
        KeyCode::AltLeft => "AltLeft".into(),
        KeyCode::AltRight => "AltRight".into(),
        KeyCode::SuperLeft => "WinLeft".into(),
        KeyCode::SuperRight => "WinRight".into(),
        other => {
            let d = format!("{other:?}");
            if let Some(l) = d.strip_prefix("Key").filter(|l| l.len() == 1) {
                l.to_string()
            } else if let Some(n) = d.strip_prefix("Digit").filter(|n| n.len() == 1) {
                format!("Number{n}")
            } else if d.starts_with('F') && d[1..].parse::<u8>().is_ok_and(|n| (1..=12).contains(&n)) {
                d
            } else {
                return None;
            }
        }
    };
    Some(Key::parse(&name))
}

/// A key a script word names: a letter or digit by itself, or one of the menu words.
pub fn script_ui_key(word: &str) -> Option<Key> {
    let w = word.to_ascii_lowercase();
    let name = match w.as_str() {
        "enter" => "Enter".to_string(),
        "esc" | "escape" => "Escape".to_string(),
        "space" => "Space".to_string(),
        "up" => "Up".to_string(),
        "down" => "Down".to_string(),
        "left" => "Left".to_string(),
        "right" => "Right".to_string(),
        s if s.len() == 1 && s.chars().all(|c| c.is_ascii_lowercase()) => s.to_ascii_uppercase(),
        s if s.len() == 1 && s.chars().all(|c| c.is_ascii_digit()) => format!("Number{s}"),
        _ => return None,
    };
    Some(Key::parse(&name))
}

/// The menu music's control points from a beatmap file: its uninherited timing points and its kiai sections.
///
/// lazer: LegacyBeatmapDecoder (`[TimingPoints]`: `beatLength > 0` is a timing point, `effects & 1` is kiai, `effects & 8` omits the
/// first bar line; an old file's times move by 24 ms before format 5, as the app's preview point does)
pub fn parse_control_points(osu: &[u8]) -> (Vec<TimingPoint>, Vec<EffectPoint>) {
    let (mut timing, mut effect) = (Vec::new(), Vec::new());
    read_menu_points(osu, |time, beat_length, numerator, omit_first_bar_line| {
        timing.push(TimingPoint { id: timing.len() as u32 + 1, time, beat_length, numerator, omit_first_bar_line });
    }, |e| effect.push(e));
    timing.sort_by(|a, b| a.time.total_cmp(&b.time));
    effect.sort_by(|a, b| a.time.total_cmp(&b.time));
    (timing, effect)
}

// lazer: LegacyBeatmapDecoder.handleTimingPoints. Send the same beat grid to
// both menus without allocating the kiai list in song select.
pub(crate) fn read_menu_points(osu: &[u8], mut grid: impl FnMut(f64, f64, i32, bool), mut effect: impl FnMut(EffectPoint)) {
    let text = String::from_utf8_lossy(osu);
    let old = text.trim_start_matches('\u{feff}').lines().next().and_then(|l| l.trim().strip_prefix("osu file format v")).and_then(|n| n.trim().parse::<u32>().ok()).is_some_and(|v| v < 5);
    let shift = if old { 24.0 } else { 0.0 };
    let mut inside = false;
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            inside = line == "[TimingPoints]";
            continue;
        }
        if !inside || line.is_empty() {
            continue;
        }
        let mut fields = line.split(',').map(str::trim);
        let f: [Option<&str>; 8] = std::array::from_fn(|_| fields.next());
        let (Some(t), Some(l)) = (f[0].and_then(|v| v.parse::<f64>().ok()), f[1].and_then(|v| v.parse::<f64>().ok())) else { continue };
        let t = t + shift;
        let uninherited = f[6].map_or(l > 0.0, |v| v != "0");
        let effects: u32 = f[7].and_then(|v| v.parse().ok()).unwrap_or(0);
        if uninherited && l > 0.0 {
            let numerator = f[2].and_then(|v| v.parse::<i32>().ok()).filter(|n| *n > 0).unwrap_or(4);
            grid(t, l, numerator, effects & 8 != 0);
        }
        effect(EffectPoint { time: t, kiai: effects & 1 != 0 });
    }
}

/// The music's clock into the beat source (`IBeatSyncProvider.Clock`): `track_ms` is where the music is in the song, `None` when
/// nothing plays (the drawables then beat at the default timing off their own clock).
pub fn set_clock(src: &mut BeatSource, track_ms: Option<f64>) {
    match track_ms {
        Some(t) => {
            src.clock_running = true;
            src.clock_time = t;
        }
        None => src.clock_running = false,
    }
}

/// The beatmap's control points into the beat source (`IBeatSyncProvider.ControlPoints`).
pub fn set_points(src: &mut BeatSource, points: Option<(Vec<TimingPoint>, Vec<EffectPoint>)>) {
    match points {
        Some((t, e)) => {
            src.timing_points = Some(t);
            src.effect_points = Some(e);
        }
        None => {
            src.timing_points = None;
            src.effect_points = None;
        }
    }
}

/// The music's output levels into the beat source (`IBeatSyncProvider.CurrentAmplitudes`, `Track.CurrentAmplitudes`): the peaks the
/// logo's pulse reads and the 256 frequency bins the visualiser reads. A paused or missing track is all zeros (`ChannelAmplitudes.Empty`).
/// Allocates only the first time (the bins' vector).
pub fn set_levels(src: &mut BeatSource, levels: &MusicLevels) {
    src.amplitudes = Amplitudes { maximum: levels.maximum(), left: levels.left, right: levels.right };
    src.frequency_amplitudes.resize(levels.frequency.len(), 0.0);
    src.frequency_amplitudes.copy_from_slice(&levels.frequency);
}

/// `OsuLogo`'s colour fade of the background (`Buttons.StateChanged`): from `from` to `to` over 500 ms, `OutSine`.
#[derive(Clone, Copy, Debug)]
struct BackgroundFade {
    from: f32,
    to: f32,
    start: f64,
    /// the fade's length (ms) and whether it eases `OutSine` (else linear)
    ms: f64,
    sine: bool,
}

impl BackgroundFade {
    /// `OsuLogo`'s fade of the picture (500 ms, `OutSine`).
    fn dim(from: f32, to: f32, start: f64) -> BackgroundFade {
        BackgroundFade { from, to, start, ms: 500.0, sine: true }
    }

    fn at(&self, now: f64) -> f32 {
        let t = ((now - self.start) / self.ms).clamp(0.0, 1.0);
        let e = if self.sine { Easing::OutSine.apply(t) } else { t };
        // lazer: `FadeColour` mixes through linear space (osu-framework `Interpolation.ValueAt<Colour4>`)
        let grey = |v: f32| Color4::new(v, v, v, 1.0);
        osu_ui::colour::lerp_color4(e, grey(self.from), grey(self.to), 0.0, 1.0, |x| x).r
    }
}

/// `IntroScreen.exit_delay`: the game fades to 1 % over this long once the menu is left for good.
pub const EXIT_DELAY_MS: f64 = 3000.0;

/// lazer: `IntroScreen.StartTrack`: the track starts 2.6 s ahead of its preview point and fades in over the same time (`InCubic`), 600 ms
/// after the welcome sample (`IntroCircles.TRACK_START_DELAY`).
pub const INTRO_TRACK_LEAD_MS: f64 = 2600.0;
pub const INTRO_TRACK_DELAY_MS: u64 = 600;

/// lazer: `IntroCircles.load` / `IntroWelcome.load` / `IntroTriangles.load` and their `LogoArriving`: the welcome samples a kind
/// plays (the themed triangles play none: their track starts at once and the sample is only loaded, never played).
pub fn intro_welcome_samples(kind: IntroKind, themed: bool, voice: bool) -> &'static [&'static str] {
    match kind {
        IntroKind::Welcome if voice => &["Intro/Welcome/welcome", "Intro/Welcome/welcome_piano"],
        IntroKind::Welcome => &["Intro/Welcome/welcome_piano"],
        IntroKind::Triangles if themed => &[],
        _ if voice => &["Intro/welcome"],
        _ => &[],
    }
}

/// lazer: IntroScreen.cs IntroScreen.OnResuming. The 3% target is a float literal promoted to double.
pub fn outro_volume(voice: bool, ms: f64) -> f64 {
    let low = f64::from(0.03_f32);
    if !voice {
        1.0 - osu_ui::Easing::Out.apply((ms / EXIT_DELAY_NO_VOICE_MS).clamp(0.0, 1.0))
    } else if ms < 200.0 {
        1.0 + (low - 1.0) * (ms.max(0.0) / 200.0)
    } else {
        low * (1.0 - osu_ui::Easing::In.apply(((ms - 200.0) / (EXIT_DELAY_MS - 200.0)).min(1.0)))
    }
}
/// `IntroScreen.ensureEventuallyArrivingAtMenu`: the safety load of the menu after this long if the intro never ends (lazer's intro
/// clock is the track's, so a broken audio device can stall it; ours is elapsed time, so a sequence always ends first).
pub const INTRO_SAFETY_MS: f64 = 8000.0;
/// `IntroScreen.OnResuming` with `MenuVoice` off: `fadeOutTime = 500`, a plain fade of the track and the game.
const EXIT_DELAY_NO_VOICE_MS: f64 = 500.0;
/// The playable ruleset. IntroTriangles.RulesetFlow also shows the inactive badges when available.
pub(crate) const INTRO_ICONS: [&str; 1] = ["RulesetOsu"];

/// What the app does after a frame of the main menu.
#[derive(Debug, PartialEq)]
pub enum MenuAction {
    /// Solo pushes song select while the main menu fades.
    Solo,
    Settings,
    /// The browse button: the beatmap listing opens or closes (only offered while the downloads setting is on).
    BeatmapListing,
    /// The goodbye started (the screen fades over 3 s).
    ExitStarted,
    /// The goodbye ended: close the game.
    Exit,
    Sound(HostSample),
    AdjustVolume { delta: f32, precise: bool },
    /// The hold-to-exit overlay dims the audio to this factor.
    HoldVolume(f64),
    /// The intro's first frame (`IntroScreen`: the welcome sample plays, the track starts a little later).
    IntroStarted(IntroKind),
    /// The intro ended and the main menu is entered (the flash, the picture shows).
    IntroFinished,
}

pub struct LazerMenu {
    tree: Tree,
    input: InputManager,
    screen: MainMenuScreen,
    emitter: Emitter,
    content: NodeId,
    cursor: crate::menu_cursor::Sprite,
    inputs: Vec<Input>,
    size: Vec2,
    started: Instant,
    /// A stepped clock (ms) in place of the wall clock: the offscreen pictures of `offscreen_screens.rs`.
    manual: Option<f64>,
    last_ms: Option<f64>,
    entered: bool,
    pub samples: SampleBank,
    pub cursor_visible: bool,
    fade: BackgroundFade,
    assets: PathBuf,
    /// lazer's `DialogOverlay` (above the screens): the exit confirmation.
    dialog: DialogOverlay,
    fixups: Fixups,
    icon: Option<Texture>,
    sink: Rc<RefCell<Vec<TraceEvent>>>,
    /// What the dialog's buttons answered since the last frame: `true` is the Ok button (`onConfirm`).
    answers: Rc<RefCell<Vec<bool>>>,
    /// lazer's `IntroTriangles` sequence while it runs (the menu screen waits behind it), and the game container it is added to.
    intro: Option<Intro>,
    intro_t0: Option<f64>,
    /// The welcome intro's piano voice as the engine mixes it, for the visualiser (`IntroWelcome`'s `reverbChannel` amplitude source);
    /// the app reads it from the audio engine once per frame (`set_sample_levels`)
    sample_levels: MusicLevels,
    /// Which intro this run has (the goodbye's voice follows it).
    intro_kind: IntroKind,
    scene_node: NodeId,
    game: NodeId,
    /// When the goodbye started (ms on this menu's clock): the whole game fades to 1 % over [`EXIT_DELAY_MS`].
    exit_at: Option<f64>,
    /// the game's fade before the exit: [`EXIT_DELAY_MS`], or [`EXIT_DELAY_NO_VOICE_MS`] with `MenuVoice` off
    exit_ms: f64,
    /// the `ConfirmExitDialog` this menu pushed
    exit_dialog: Option<osu_lazer::dialog::PopupDialog>,
}

impl LazerMenu {
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerMenu {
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
        let container = |tree: &mut Tree, parent: NodeId, name: &'static str| {
            let n = tree.add(parent, Kind::Container);
            tree.set_type_name(n, name);
            tree.set_relative_size_axes(n, Axes::BOTH);
            tree.set_width(n, 1.0);
            tree.set_height(n, 1.0);
            n
        };
        let global = container(&mut tree, content, "GlobalActionContainer");
        tree.set_key_bindings(global, Some(global_action_bindings()));
        tree.set_input(global, InputProps { handle_positional_input: true, handle_non_positional_input: true, ..InputProps::DEFAULT });
        let game = container(&mut tree, global, "Container");
        let scene = container(&mut tree, game, "DependencyProvidingContainer");
        let stack = container(&mut tree, scene, "OsuScreenStack");
        let logo_container = container(&mut tree, scene, "Container");
        let mut a = Assets::load(assets);
        let out = Outbox::default();
        let logo = OsuLogo::new(&mut tree, &mut input, logo_container, &mut a, &out);
        // lazer: IntroScreen.LogoArriving centres the shared logo before the main menu animates it.
        tree.set_position(logo.node(), v2(0.5, 0.5));
        let config = ScreenConfig { menu: MenuConfig { grey_unavailable: true }, has_dialog_overlay: true, hold_activation_delay: 200.0, idle_timeout: Some(osu_lazer::main_menu::screen::IDLE_TIMEOUT), menu_tips: crate::settings::menu_tips() };
        let screen = MainMenuScreen::build(&mut tree, &mut input, stack, logo, &mut a, &out, config);
        // lazer: `IntroScreen` is the first screen: the menu screen exists but is not shown until the intro's sequence ends
        // lazer: `Loader.getIntroSequence` (`IntroSequence` setting; Random picks one of the three)
        // Fast mode (osu-rs's own): no intro is built at all; the game opens straight on the main menu.
        let intro_kind = IntroKind::from_setting(crate::settings::intro_sequence());
        let intro = (!crate::settings::fast_mode()).then(|| {
            // Use the same badges as the toolbar when the installed icon font contains them.
            let mut badges = INTRO_ICONS.to_vec();
            badges.extend(osu_lazer::toolbar::OTHER_RULESETS.iter().filter_map(|&(key, _)| a.osu_icon(key).map(|_| key)));
            Intro::build(intro_kind, &mut tree, game, Some(screen.logo()), &mut a, &badges)
        });
        if let Some(intro) = &intro {
            if intro.kind() == IntroKind::Circles {
                // the logo plays its own intro in the scene while the menu screen (not entered yet) is not shown
                tree.set_alpha(screen.node(), 0.0);
            } else {
                tree.set_alpha(scene, 0.0);
            }
        }
        // lazer: OsuGame adds the `DialogOverlay` to the overlay content above the screen stack
        let dialog = add_dialog_overlay(&mut tree, &mut input, game);
        dialog.load_complete();
        let icon = osu_ui::icons::IconStore::load(assets).ok().and_then(|mut s| s.solid('\u{f071}'));
        let texture = TextureStore::new(assets, "resources", 2.0).get("Cursor/menu-cursor");
        let cursor = crate::menu_cursor::Sprite::new(&mut tree, content, texture);
        LazerMenu {
            tree,
            input,
            screen,
            emitter: Emitter::new(),
            content,
            cursor,
            inputs: Vec::new(),
            size,
            started: Instant::now(),
            manual: None,
            last_ms: None,
            entered: false,
            samples: SampleBank::new(Some(assets.to_path_buf())),
            cursor_visible: true,
            fade: BackgroundFade::dim(1.0, 1.0, 0.0),
            intro_kind,
            sample_levels: MusicLevels::default(),
            intro,
            intro_t0: None,
            scene_node: scene,
            game,
            exit_at: None,
            exit_ms: EXIT_DELAY_MS,
            exit_dialog: None,
            assets: assets.to_path_buf(),
            dialog,
            fixups: Fixups::default(),
            icon,
            sink,
            answers: Rc::default(),
        }
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    /// The beatmap changed (`SongTicker`: `beatmap.BindValueChanged`): the ticker shows the new title and artist.
    pub fn set_song(&mut self, title: &str, artist: &str) {
        self.screen.set_song(&mut self.tree, title, artist);
    }

    /// `OsuSetting.MenuTips` changed in the settings panel: the tip panel shows the next tip or fades out (lazer: the bindable's
    /// `BindValueChanged` in `MenuTipDisplay.LoadComplete`).
    pub fn set_menu_tips(&mut self, on: bool) {
        self.tree.set_clock_time(ClockId(0), self.now());
        self.screen.set_menu_tips(&mut self.tree, on);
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

    fn now(&self) -> f64 {
        self.manual.unwrap_or_else(|| self.started.elapsed().as_secs_f64() * 1000.0)
    }

    /// Runs on a clock the caller steps (ms) instead of the wall clock.
    pub fn set_manual_clock(&mut self, ms: f64) {
        self.manual = Some(ms);
    }

    /// The main menu without its intro, as the oracle's `main-menu` target hosts the screen (the logo is present, no flash).
    pub fn intro_kind(&self) -> IntroKind {
        self.intro_kind
    }

    /// The welcome intro still runs, so its piano voice's levels are wanted (`set_sample_levels`).
    pub fn wants_sample_levels(&self) -> bool {
        self.intro.is_some() && self.intro_kind == IntroKind::Welcome
    }

    /// The levels of the voice the intro's visualiser takes as a second amplitude source (`AudioEngine::sample_levels`).
    pub fn set_sample_levels(&mut self, levels: &MusicLevels) {
        self.sample_levels.clone_from(levels);
    }

    // lazer: IntroScreen.AllowGlobalTrackControl is false until MainMenu becomes current.
    // lazer: MainMenu.HideOverlaysOnEnter and MainMenu.buttonsStateChanged.
    pub(crate) fn toolbar_visible(&self) -> bool {
        use osu_lazer::main_menu::ButtonSystemState::{Initial, Exit};
        self.intro.is_none() && !matches!(self.screen.buttons().state(), Initial | Exit)
    }

    pub fn allows_track_control(&self) -> bool {
        self.intro.is_none() && !self.dialog.is_visible()
    }

    /// Removes the intro only; the logo keeps the alpha `OsuLogo` starts with (0), so the menu's
    /// `LogoArriving` fades it in over 100 ms as the oracle's `main-menu` target shows it.
    pub fn skip_intro(&mut self) {
        if let Some(intro) = self.intro.take() {
            intro.remove(&mut self.tree);
            self.tree.set_alpha(self.scene_node, 1.0);
            self.tree.set_alpha(self.screen.node(), 1.0);
        }
    }

    /// A presentation switch joins the current menu, even if the player entered
    /// song select in one look and returned to the main menu in the other.
    pub(crate) fn restore_presentation(&mut self, src: &BeatSource, pointer: [f32; 2]) {
        let now = self.now();
        if self.entered && self.screen.buttons().state() == osu_lazer::main_menu::ButtonSystemState::EnteringMode {
            self.resume();
        }
        // LogoToCentre is queued by the entry update. Tick the scheduler once
        // before advancing through its 800 ms move. Never rewind a retained tree.
        let manual = self.manual.is_some();
        for step in [0., 16., 32., 200., 1200.] {
            self.manual = Some(now + step);
            let _ = self.frame(src);
        }
        if !manual {
            self.started = Instant::now() - std::time::Duration::from_secs_f64((now + 1200.) / 1000.);
            self.manual = None;
        }
        self.mouse_move(pointer[0], pointer[1]);
    }

    // ---- input ----

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.cursor.moved(&mut self.tree, v2(x, y));
        self.inputs.push(Input::MouseMove(v2(x, y)));
    }

    /// The cursor left the window: hover clears and the cursor sprite hides (framework: `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.cursor.pointer = None;
        self.inputs.push(Input::CursorLeft);
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.cursor.button(&mut self.tree, down);
        self.inputs.push(Input::MouseButton(b, down));
    }

    pub fn scroll(&mut self, notches: f32) {
        self.scroll_delta(v2(0.0, notches), false);
    }

    /// A wheel movement on both axes (a touchpad's sideways swipe included).
    pub fn scroll_delta(&mut self, delta: Vec2, precise: bool) {
        self.inputs.push(Input::Scroll { delta, precise });
    }

    pub fn key(&mut self, key: Key, down: bool) {
        self.inputs.push(Input::Key(key, down));
    }

    // ---- frames ----

    /// `MainMenu.exitConfirmed`: lazer pushes `ConfirmExitDialog` to the dialog overlay; its buttons answer in a later frame.
    fn push_confirm_exit(&mut self, p: &mut Pending) {
        // lazer: MainMenu.OnExiting: `dialogOverlay.CurrentDialog is ConfirmExitDialog`: `PerformOkAction()`, or `Flash()` without an Ok button
        // shortcut: lazer presses the button on the dialog's next update (`Scheduler.AddOnce`); here at once, the same frame
        if let (Some(open), Some(cur)) = (self.exit_dialog.clone(), self.dialog.current_dialog())
            && open.node() == cur.node()
        {
            match cur.ok_button() {
                Some(b) => {
                    b.trigger_click(&mut self.tree, p);
                }
                None => cur.flash(&mut self.tree, p),
            }
            return;
        }
        let (yes, no) = (self.answers.clone(), self.answers.clone());
        let content = confirm_exit_content(
            self.icon.clone(),
            Box::new(move |_, _| yes.borrow_mut().push(true)),
            Some(Box::new(move |_, _| no.borrow_mut().push(false))),
        );
        let dialog = self.dialog.create_dialog(&mut self.tree, &mut self.input, content, LastHoverPlayback::default(), &self.fixups);
        self.dialog.push(&dialog);
        self.exit_dialog = Some(dialog);
    }

    /// lazer: `ScreenStack.Exit()` on the main menu from outside the screen's own input (`MainMenu.OnExiting` with a non-hold, non-click request):
    /// the confirm dialog opens, or, with the dialog already open, its Ok button is pressed.
    pub fn request_exit(&mut self) {
        let t = self.now();
        let mut p = Pending::default();
        self.screen.request_exit(&mut self.tree, &mut p, false, t);
    }

    /// The screen is shown again after the song select (`MainMenu.OnResuming`).
    pub fn resume(&mut self) {
        let t = self.now();
        let mut p = Pending::default();
        self.tree.set_clock_time(ClockId(0), t);
        self.tree.update();
        self.screen.resume(&mut self.tree, &mut p, t);
    }

    /// One frame at the wall clock. Returns what the app has to act on.
    pub fn frame(&mut self, src: &BeatSource) -> Vec<MenuAction> {
        self.frame_with_activity(src, true)
    }

    pub fn frame_with_activity(&mut self, src: &BeatSource, active: bool) -> Vec<MenuAction> {
        if self.last_ms.is_none() {
            // The menu may be built early (`game::prepare_run`); its clock starts at the first shown frame.
            self.started = Instant::now();
        }
        let t = self.now();
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // the toolbar's push down, the side shift and the dim (`OsuGame.ScreenOffsetContainer`)
        osu_lazer::screen_fx::apply_layout(&mut self.tree, self.content);
        let mut lead = Vec::new();
        if let Some(intro) = self.intro.clone()
            && !self.intro_frame(&intro, t, src, &mut lead)
        {
            return lead;
        }
        let mut p = Pending::default();
        if !self.entered {
            self.entered = true;
            // `OnEntering` runs before the first frame; the logo runs the `LogoArriving` it was handed in its first update
            self.screen.enter(&mut self.tree, t);
            self.screen.preroll(&mut self.tree, src, &mut p, t);
            self.tree.update();
        }
        // osu-rs: the browse button works while the downloads setting is on (it is greyed otherwise)
        self.screen.buttons().set_browse_enabled(&mut self.tree, crate::settings::online_downloads());
        self.screen.begin_frame(t);
        // lazer: `UIHoldActivationDelay` is read by the hold overlay when a hold begins
        self.screen.hold().set_delay(crate::settings::hold_delay());
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        // lazer: IdleTracker.cs IdleTracker.Handle and GameIdleTracker.cs GameIdleTracker.AllowIdle
        if active && inputs.iter().any(|e| matches!(e, Input::MouseMove(_) | Input::MouseButton(..) | Input::Key(..))) {
            self.screen.note_activity(t);
        }
        self.screen.set_idle_allowed(self.input.focused().is_none());
        let mouse = Some(self.input.state.mouse_position);
        self.screen.update(&mut self.tree, src, &mut p, mouse, t, dt);
        self.dialog.update(&mut self.tree, &mut self.input, &mut p);
        self.place_cursor();
        self.tree.update_layout();
        self.fixups.update(&mut self.tree);
        self.screen.layout(&mut self.tree, t);
        let mut out = lead;
        for e in self.screen.take_events() {
            match e {
                MainMenuEvent::Solo => out.push(MenuAction::Solo),
                MainMenuEvent::Settings => out.push(MenuAction::Settings),
                MainMenuEvent::BeatmapListing => out.push(MenuAction::BeatmapListing),
                MainMenuEvent::Exit => out.push(MenuAction::Exit),
                MainMenuEvent::ExitStarted => {
                    out.push(MenuAction::ExitStarted);
                    // lazer: `IntroScreen.OnResuming` (the screen below the menu): the picture goes black over 100 ms, "seeya" plays,
                    // the logo shows and turns away, the game fades to 1 % over `exit_delay`
                    outro_logo(self.screen.logo(), t);
                    self.fade = BackgroundFade { from: self.fade.at(t), to: 0.0, start: t, ms: 100.0, sine: false };
                    self.exit_at = Some(t);
                    let voice = crate::settings::menu_voice();
                    self.exit_ms = if voice { EXIT_DELAY_MS } else { EXIT_DELAY_NO_VOICE_MS };
                    self.screen.set_exit_delay(self.exit_ms);
                    // `MenuVoice` off: no goodbye voice
                    if voice {
                        out.push(MenuAction::Sound(HostSample { name: self.intro_kind.seeya_sample().into(), frequency: 1.0, volume: 1.0, balance: 0.0 }));
                    }
                }
                MainMenuEvent::ExitConfirmRequested => self.push_confirm_exit(&mut p),
                MainMenuEvent::AdjustVolume { delta, precise } => out.push(MenuAction::AdjustVolume { delta, precise }),
                MainMenuEvent::HoldVolume(v) => out.push(MenuAction::HoldVolume(v)),
                MainMenuEvent::ButtonSystemState(s) => {
                    use osu_lazer::main_menu::ButtonSystemState as S;
                    // MainMenu: `Initial` and `Exit` show the picture as it is, any other state dims it to 80 %
                    let to = if matches!(s, S::Initial | S::Exit) { 1.0 } else { 0.8 };
                    self.fade = BackgroundFade::dim(self.fade.at(t), to, t);
                }
            }
        }
        // the dialog's buttons and the overlay: answers and the samples they and the handlers reported
        for answer in std::mem::take(&mut *self.answers.borrow_mut()) {
            if answer {
                let mut p = Pending::default();
                self.screen.exit_confirmed(&mut self.tree, &mut p, t);
            } else {
                self.screen.exit_cancelled(t);
            }
        }
        // lazer: `DialogOverlay.PopIn` / `PopOut`: `musicController.Duck(DuckVolumeTo = 1, 100 ms)` and its disposal
        for e in self.dialog.take_events() {
            match e {
                osu_lazer::dialog::DialogEvent::Duck(on) => crate::track_fx::dialog_duck(on),
            }
        }
        let number = |d: &[(String, String)], k: &str, default: f64| d.iter().find(|(n, _)| n == k).and_then(|(_, v)| v.parse().ok()).unwrap_or(default);
        let mut samples: Vec<HostSample> = Vec::new();
        for e in p.0.drain(..).filter(|e| e.kind == "sample") {
            samples.push(HostSample { name: e.event, frequency: number(&e.details, "frequency", 1.0), volume: number(&e.details, "volume", 1.0) * number(&e.details, "global_volume", 1.0), balance: number(&e.details, "balance", 0.0) });
        }
        for e in self.sink.borrow_mut().drain(..).filter(|e| e.kind == "sample") {
            samples.push(HostSample { name: e.event, frequency: number(&e.details, "frequency", 1.0), volume: number(&e.details, "volume", 1.0) * number(&e.details, "global_volume", 1.0), balance: number(&e.details, "balance", 0.0) });
        }
        out.extend(samples.into_iter().map(MenuAction::Sound));
        out
    }

    /// The frame of the intro (the menu screen waits). `true` when it ended in this frame: the menu goes on in the same frame.
    ///
    /// lazer: `IntroTriangles` (the sequence) and `IntroScreen` (the flash, `logo.FadeIn()` and the picture at the sequence's end)
    fn intro_frame(&mut self, intro: &Intro, t: f64, src: &BeatSource, lead: &mut Vec<MenuAction>) -> bool {
        let t0 = match self.intro_t0 {
            Some(t0) => t0,
            None => {
                self.intro_t0 = Some(t);
                // a different glitch every launch
                let seed = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(1, |d| d.subsec_nanos() as i32 ^ (d.as_secs() as i32));
                osu_lazer::rng::reseed(seed & i32::MAX);
                intro.start(&mut self.tree);
                lead.push(MenuAction::IntroStarted(intro.kind()));
                t
            }
        };
        intro.set_time(&mut self.tree, t - t0);
        self.place_cursor();
        intro.before_update(&mut self.tree, &BeatSource::default(), &mut Pending::default(), t - t0);
        self.tree.update();
        // the visualiser's sources: the track (`src`) and the piano sample's channel
        // lazer: `IntroWelcome.LogoArriving`: `intro.LogoVisualisation.AddAmplitudeSource(reverbChannel)`
        if self.sample_levels.active {
            intro.set_sample_bins(&self.sample_levels.frequency);
        } else {
            intro.set_sample_bins(&[]);
        }
        intro.update_visualiser(&self.tree, src, t - t0);
        let mut events = Vec::new();
        if intro.after_update(&mut self.tree, &mut events) {
            self.tree.update();
        }
        // lazer: `IntroScreen.ensureEventuallyArrivingAtMenu`: after 8 s the menu loads anyway (the sequence itself did not fire the
        // flash in that case; the notification lazer posts there is not ported)
        let safety = !events.contains(&IntroEvent::Finished) && t - t0 >= INTRO_SAFETY_MS;
        if !events.contains(&IntroEvent::Finished) && !safety {
            return false;
        }
        // the sequence's end: the menu logo shows, the picture shows, the flash starts, the menu is entered
        intro.remove(&mut self.tree);
        self.intro = None;
        self.tree.set_alpha(self.scene_node, 1.0);
        self.tree.set_alpha(self.screen.node(), 1.0);
        match intro.kind() {
            // lazer: `IntroWelcome.LogoArriving`: `logo.FadeIn(200)` once the sequence is over
            IntroKind::Welcome => {
                self.tree.apply_op(self.screen.logo().node(), Op::FadeIn { duration: 200.0, easing: Easing::None });
            }
            // the circles' own logo is already showing
            IntroKind::Circles => {}
            IntroKind::Triangles => {
                self.tree.apply_op(self.screen.logo().node(), Op::FadeIn { duration: 0.0, easing: Easing::None });
            }
        }
        if intro.has_flash() && !safety {
            game_wide_flash_for(&mut self.tree, self.game, crate::settings::intro_flash());
        }
        lead.push(MenuAction::IntroFinished);
        true
    }

    /// The menu cursor at the pointer.
    fn place_cursor(&mut self) {
        let now = self.now();
        self.cursor.place(&mut self.tree, now, self.cursor_visible);
    }

    /// The quad the menu cursor sprite draws now (the oracle cursor checks read it after a frame).
    pub fn menu_cursor_quad(&self) -> Option<osu_render::UiQuad> {
        self.cursor.quad(&self.tree)
    }

    /// The black of the whole game's fade after the goodbye started (`Game.FadeTo(0.01, 3000)`): the alpha to draw over everything.
    pub fn exit_black(&self) -> f32 {
        match self.exit_at {
            Some(at) => (((self.now() - at) / self.exit_ms).clamp(0.0, 1.0) * 0.99) as f32,
            None => 0.0,
        }
    }

    /// The grey level of the picture behind the screen now (black during the intro).
    pub fn background_level(&self) -> f32 {
        if self.intro.is_some() {
            return 0.0;
        }
        self.fade.at(self.now())
    }

    pub fn suspend(&mut self) {
        self.tree.set_clock_time(ClockId(0), self.now());
        self.screen.suspend(&mut self.tree, &mut Pending::default());
    }

    pub fn tick_outgoing(&mut self) {
        self.tree.set_clock_time(ClockId(0), self.now());
        osu_lazer::screen_fx::apply_layout(&mut self.tree, self.content);
        self.tree.update();
    }

    /// The intro's late pictures (the Triangles logo's standalones), for the host to upload at attach before the first frame.
    pub fn intro_prewarm_images(&self) -> Vec<osu_render::UiImage> {
        self.intro.as_ref().map_or_else(Vec::new, |intro| intro.prewarm_images(&self.tree))
    }

    pub fn draw_content(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
    }

    /// Appends the screen's drawing to `scene` in window pixels.
    pub fn draw(&mut self, scene: &mut Scene) {
        self.draw_content(scene);
        // the cursor is drawn by the window, over every overlay and tooltip
        crate::menu_cursor::submit(self.cursor.quad(&self.tree));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// lazer: IntroTriangles.cs `RulesetFlow.load`: one icon per available ruleset; osu! only here, as in the oracle's golden run.
    #[test]
    fn intro_ruleset_flow_holds_the_osu_icon_only() {
        assert_eq!(INTRO_ICONS, ["RulesetOsu"]);
    }

    #[test]
    fn control_points_split_timing_and_kiai() {
        let osu = b"osu file format v14\n[TimingPoints]\n0,400,3,1,0,100,1,0\n1000,-50,4,1,0,100,0,1\n2000,500,4,1,0,100,1,9\n[Colours]\n";
        let (t, e) = parse_control_points(osu);
        assert_eq!(t.len(), 2);
        assert_eq!((t[0].time, t[0].beat_length, t[0].numerator, t[0].omit_first_bar_line), (0.0, 400.0, 3, false));
        assert_eq!((t[1].time, t[1].omit_first_bar_line), (2000.0, true));
        assert_eq!(e.iter().map(|p| p.kiai).collect::<Vec<_>>(), vec![false, true, true]);
    }

    /// A real map of the test set has a beat grid (skipped when `reference/maps` is not there).
    #[test]
    fn a_reference_map_has_timing_points() {
        let Ok(bytes) = std::fs::read(crate::manifest_dir().join("../../reference/maps/long_hard.osu")) else { return };
        let (t, e) = parse_control_points(&bytes);
        assert!(!t.is_empty() && t.iter().all(|p| p.beat_length > 0.0));
        assert!(t.windows(2).all(|w| w[0].time <= w[1].time));
        assert!(e.len() >= t.len());
    }

    #[test]
    fn an_old_file_moves_by_24_ms() {
        let (t, _) = parse_control_points(b"osu file format v4\n[TimingPoints]\n100,500,4,1,0,100,1,0\n");
        assert_eq!(t[0].time, 124.0);
    }

    #[test]
    fn window_keys_map_to_framework_keys() {
        assert_eq!(ui_key(KeyCode::KeyP), Some(Key::parse("P")));
        assert_eq!(ui_key(KeyCode::Digit3), Some(Key::parse("Number3")));
        assert_eq!(ui_key(KeyCode::F5), Some(Key::parse("F5")));
        assert_eq!(ui_key(KeyCode::Escape), Some(Key::ESCAPE));
        assert_eq!(ui_key(KeyCode::Insert), None);
        assert_eq!(script_ui_key("p"), Some(Key::parse("P")));
        assert_eq!(script_ui_key("enter"), Some(Key::ENTER));
        assert_eq!(script_ui_key("solo"), None);
    }

    /// Fast mode builds no intro at all (the game opens on the main menu); off builds the configured one.
    #[test]
    fn fast_mode_skips_the_intro() {
        let Some(assets) = crate::skin::asset_dir() else { return };
        let Ok(fonts) = crate::lazer_select::read_fonts(&assets) else { return };
        crate::settings::update_live(|s| s.fast_mode = false);
        let normal = LazerMenu::new(fonts.clone(), &assets, [1280.0, 720.0]);
        assert!(normal.intro.is_some(), "off: the intro sequence is built");
        crate::settings::update_live(|s| s.fast_mode = true);
        let fast = LazerMenu::new(fonts, &assets, [1280.0, 720.0]);
        assert!(fast.intro.is_none(), "on: no intro is built");
        assert_eq!(fast.background_level(), 1.0, "on: the menu picture shows at once");
        crate::settings::update_live(|s| s.fast_mode = false);
    }

    /// Skipping the intro must not show the logo at once: `OsuLogo` starts at alpha 0 and
    /// `MainMenu.LogoArriving` fades it in over 100 ms (the oracle's first main-menu frame is
    /// black). A forced fade-in at skip time left the logo opaque at its starting position
    /// (0, 0), clipped at the window's top-left corner.
    #[test]
    fn skipping_the_intro_leaves_the_logo_to_fade_in_on_entry() {
        let Some(assets) = crate::skin::asset_dir() else { return };
        let Ok(fonts) = crate::lazer_select::read_fonts(&assets) else { return };
        crate::settings::update_live(|s| s.fast_mode = false);
        let mut menu = LazerMenu::new(fonts, &assets, [1280.0, 720.0]);
        assert!(menu.intro.is_some(), "off: the intro sequence is built");
        menu.skip_intro();
        let logo = menu.screen.logo().node();
        menu.set_manual_clock(0.0);
        menu.frame(&BeatSource::default());
        assert_eq!(menu.tree.node(logo).alpha, 0.0, "at entry the logo has not faded in yet");
        menu.set_manual_clock(100.0);
        menu.frame(&BeatSource::default());
        assert_eq!(menu.tree.node(logo).alpha, 1.0, "LogoArriving's 100 ms fade-in is done");
        crate::settings::update_live(|s| s.fast_mode = false);
    }

    #[test]
    fn presentation_change_settles_the_logo_before_drawing() {
        let assets = crate::skin::asset_dir().unwrap();
        let fonts = crate::lazer_select::read_fonts(&assets).unwrap();
        let mut menu = LazerMenu::new(fonts, &assets, [1280., 720.]);
        menu.skip_intro();
        menu.set_manual_clock(0.);
        menu.restore_presentation(&BeatSource::default(), [200., 120.]);
        let logo = menu.screen.logo().node();
        assert_eq!(menu.tree.node(logo).position, v2(0.5, 0.5));
        assert_eq!(menu.tree.node(logo).alpha, 1.);
        assert_eq!(menu.background_level(), 1.);
        assert!(menu.frame(&BeatSource::default()).iter().all(|a| !matches!(a, MenuAction::IntroStarted(_))));
        assert!(menu.menu_cursor_quad().is_some());
    }

    #[test]
    fn menu_idle_timeout_counts_from_last_active_input() {
        use osu_lazer::main_menu::ButtonSystemState;
        let Some(assets) = crate::skin::asset_dir() else { return };
        let Ok(fonts) = crate::lazer_select::read_fonts(&assets) else { return };
        let mut menu = LazerMenu::new(fonts, &assets, [1280.0, 720.0]);
        menu.skip_intro();
        let frame = |menu: &mut LazerMenu, time: f64, active| {
            menu.set_manual_clock(time);
            menu.frame_with_activity(&BeatSource::default(), active);
            menu.screen.buttons().state()
        };
        frame(&mut menu, 0.0, true);
        frame(&mut menu, 1000.0, true);
        menu.key(Key::ENTER, true);
        menu.key(Key::ENTER, false);
        assert_eq!(frame(&mut menu, 2000.0, true), ButtonSystemState::TopLevel);
        menu.mouse_move(586.0, 374.0);
        assert_eq!(frame(&mut menu, 5900.0, true), ButtonSystemState::TopLevel);
        assert_eq!(frame(&mut menu, 6100.0, true), ButtonSystemState::TopLevel);
        menu.mouse_move(600.0, 374.0);
        assert_eq!(frame(&mut menu, 11900.0, false), ButtonSystemState::TopLevel);
        assert_eq!(frame(&mut menu, 11901.0, true), ButtonSystemState::Initial);
    }

    #[test]
    fn no_track_means_a_stopped_clock() {
        let mut src = BeatSource::default();
        set_clock(&mut src, None);
        assert!(!src.clock_running);
        set_points(&mut src, Some((vec![TimingPoint::DEFAULT], vec![])));
        set_clock(&mut src, Some(1234.0));
        assert!(src.clock_running);
        assert_eq!(src.clock_time, 1234.0);
        assert_eq!(src.timing_points.as_ref().map(Vec::len), Some(1));
    }

    #[test]
    fn levels_reach_the_beat_source_and_a_silent_track_clears_them() {
        let mut src = BeatSource::default();
        let mut l = MusicLevels { active: true, left: 0.3, right: 0.6, ..MusicLevels::default() };
        l.frequency[7] = 0.25;
        set_levels(&mut src, &l);
        assert_eq!((src.amplitudes.left, src.amplitudes.right, src.amplitudes.maximum), (0.3, 0.6, 0.6));
        assert_eq!(src.frequency_amplitudes.len(), 256);
        assert_eq!(src.frequency_amplitudes[7], 0.25);
        // the control points changing does not touch the levels
        set_points(&mut src, None);
        assert_eq!(src.amplitudes.maximum, 0.6);
        set_levels(&mut src, &MusicLevels::default());
        assert_eq!(src.amplitudes, Amplitudes::default());
        assert!(src.frequency_amplitudes.iter().all(|v| *v == 0.0));
    }

    #[test]
    fn the_picture_dims_with_out_sine() {
        let f = BackgroundFade::dim(1.0, 0.8, 100.0);
        assert_eq!(f.at(100.0), 1.0);
        assert!((f.at(600.0) - 0.8).abs() < 1e-6);
        assert!(f.at(350.0) < 0.9 && f.at(350.0) > 0.8);
    }
}
