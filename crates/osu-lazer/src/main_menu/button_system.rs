//! `ButtonSystem`: the row of main menu buttons around the logo, its states (logo alone, top level, play, ...), the logo tracking and the
//! keys that drive it.
//!
//! lazer: osu.Game/Screens/Menu/ButtonSystem.cs ButtonSystem
//! lazer: osu.Game/Screens/Menu/ButtonArea.cs ButtonArea, ButtonArea.ButtonAreaBackground
//! lazer: osu.Game/Screens/Menu/FlowContainerWithOrigin.cs FlowContainerWithOrigin
//! lazer: osu.Game/Graphics/Containers/LogoTrackingContainer.cs LogoTrackingContainer, Facade
//!
//! The buttons are built as lazer builds them. With `MenuConfig::grey_unavailable` the ones this client cannot serve (browse, edit and what
//! hangs under it, multi, playlists, daily challenge and what hangs under multi) are greyed out and do nothing (see `button.rs` for how).
//! lazer itself shows the login overlay for the online ones while offline and opens the editor for the edit ones.

use super::beat::BeatSource;
use super::button::*;
use super::events::{Assets, MainMenuEvent, Outbox};
use super::logo::OsuLogo;
use crate::actions::GlobalAction;
use crate::report::Reporter;
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `MainMenu.FADE_OUT_DURATION`
pub const FADE_OUT_DURATION: f64 = 400.0;

/// How the menu differs from lazer's while offline.
#[derive(Clone, Copy, Debug)]
pub struct MenuConfig {
    /// Grey out (and disable) the buttons this client cannot serve. `false` is lazer's offline behaviour exactly (the oracle checks run
    /// this way): nothing is disabled and the daily challenge button stays contracted (`DailyChallengeButton.UpdateState` with no room).
    pub grey_unavailable: bool,
}

impl Default for MenuConfig {
    fn default() -> MenuConfig {
        MenuConfig { grey_unavailable: true }
    }
}

#[derive(Clone, Copy, Debug)]
enum SysTask {
    /// the `logoDelayedAction` of the Exit and Initial states: the logo goes back to the centre
    LogoToCentre,
    /// the `logoDelayedAction` of Initial -> TopLevel/Play: the logo's impact
    LogoImpact { impact: bool },
}

#[derive(Clone, Copy)]
struct Tracking {
    duration: f64,
    easing: Easing,
    start: Option<(f64, Vec2)>,
}

/// `Action<ButtonSystemState>` of `StateChanged`
pub type StateChanged = Rc<dyn Fn(&mut Tree, &mut dyn Reporter, ButtonSystemState)>;

/// `Action? OnSolo`
pub type Callback = Rc<dyn Fn(&mut Tree, &mut dyn Reporter)>;

struct Inner {
    root: NodeId,
    area: NodeId,
    area_inner: NodeId,
    area_background: NodeId,
    flow: NodeId,
    facade: NodeId,
    back_button: MainMenuButton,
    buttons_top: Vec<MainMenuButton>,
    buttons_play: Vec<MainMenuButton>,
    buttons_multi: Vec<MainMenuButton>,
    buttons_edit: Vec<MainMenuButton>,
    settings_button: MainMenuButton,
    /// every button in child order (what `buttonArea.OfType<MainMenuButton>()` walks)
    all: Vec<MainMenuButton>,
    state: Cell<ButtonSystemState>,
    logo: RefCell<Option<OsuLogo>>,
    tracking: Cell<Option<Tracking>>,
    /// the logo's `SizeForFlow * Scale.X` as the previous frame left it (the logo's container updates after the screen's `UpdateAfterChildren`)
    flow_size_seen: Cell<Option<f32>>,
    /// `ButtonArea.State` (`Visibility`)
    area_visible: Cell<bool>,
    bg_flat: Cell<bool>,
    /// the scheduler: (time due, task)
    tasks: RefCell<Vec<(f64, SysTask)>>,
    out: Outbox,
    return_to_top_on_idle: Cell<bool>,
    state_changed: RefCell<Option<StateChanged>>,
    on_solo: RefCell<Option<Callback>>,
    /// `OnExit` invocations the screen has not taken yet: `true` when a mouse click made them (`e is MouseEvent`)
    exit_requests: RefCell<Vec<bool>>,
    /// `Scheduler.AddDelayed` time source: the system's clock (the last `update`)
    now: Cell<f64>,
}

/// A `ButtonSystem` in the tree. Cloning gives another handle to the same system.
#[derive(Clone)]
pub struct ButtonSystem(Rc<Inner>);

fn centre_of(q: &Quad) -> Vec2 {
    (q.tl + q.tr + q.br + q.bl) * 0.25
}

fn grey(v: f32) -> Color4 {
    Color4::new(v / 255.0, v / 255.0, v / 255.0, 1.0)
}

fn rgb(r: f32, g: f32, b: f32) -> Color4 {
    Color4::new(r / 255.0, g / 255.0, b / 255.0, 1.0)
}

impl ButtonSystem {
    /// `new ButtonSystem()` (constructor and `load`) added to `parent`.
    pub fn new(tree: &mut Tree, input: &mut InputManager, parent: NodeId, assets: &mut Assets, out: &Outbox, config: MenuConfig) -> ButtonSystem {
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "ButtonSystem");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        let tracking_container = tree.add(root, Kind::Container);
        tree.set_type_name(tracking_container, "LogoTrackingContainer");
        tree.set_relative_size_axes(tracking_container, Axes::BOTH);
        tree.set_size(tracking_container, v2(1.0, 1.0));
        let area = tree.add(tracking_container, Kind::Container);
        tree.set_type_name(area, "ButtonArea");
        tree.set_relative_size_axes(area, Axes::BOTH);
        tree.set_size(area, v2(1.0, 1.0));
        // ButtonArea: InternalChild = Container { Anchor/Origin Centre, RelativeSizeAxes X, Size (1, 100), Alpha 0, AlwaysPresent }
        let area_inner = tree.add(area, Kind::Container);
        tree.set_anchor(area_inner, Anchor::CENTRE);
        tree.set_origin(area_inner, Anchor::CENTRE);
        tree.set_relative_size_axes(area_inner, Axes::X);
        tree.set_size(area_inner, v2(1.0, BUTTON_AREA_HEIGHT));
        tree.set_alpha(area_inner, 0.0);
        tree.set_always_present(area_inner, true);
        let area_background = tree.add(area_inner, Kind::Box);
        tree.set_type_name(area_background, "ButtonAreaBackground");
        tree.set_relative_size_axes(area_background, Axes::BOTH);
        tree.set_size(area_background, v2(2.0, 1.0));
        tree.set_colour(area_background, ColourInfo::from_color4(grey(50.0)));
        tree.set_anchor(area_background, Anchor::CENTRE);
        tree.set_origin(area_background, Anchor::CENTRE);
        let flow = tree.add(area_inner, Kind::FillFlow);
        tree.set_type_name(flow, "FlowContainerWithOrigin");
        tree.set_direction(flow, FillDirection::Horizontal);
        tree.set_spacing(flow, v2(-WEDGE_WIDTH, 0.0));
        tree.set_anchor(flow, Anchor::CENTRE);
        tree.set_auto_size_axes(flow, Axes::BOTH);
        // `Origin => Anchor.Custom`: the position is kept up to date in `update`
        tree.set_origin_position(flow, Vec2::ZERO);

        let right = MarginPadding { left: 0.0, right: WEDGE_WIDTH, top: 0.0, bottom: 0.0 };
        let left = MarginPadding { left: WEDGE_WIDTH, right: 0.0, top: 0.0, bottom: 0.0 };
        let none = MarginPadding::all(0.0);
        let purple = rgb(102.0, 68.0, 204.0);
        let purple2 = rgb(94.0, 63.0, 186.0);

        // The flow's child list is sorted by `CompareReverseChildID`: the last child added is first. The flow lays them out in the order
        // they were added, so a child at list index `k` gets layout position `-k`.
        // lazer adds, in order: settings, back, facade, lounge, ranked, solo, multi, playlists, daily, beatmap, skin, play, edit, browse, exit.
        let mut specs: Vec<(&'static str, ButtonSpec)> = Vec::new();
        let osu = |assets: &mut Assets, d: &str| assets.osu_icon(d);
        let mut s = |name: &'static str, sp: ButtonSpec| specs.push((name, sp));
        s("exit", spec("exit", "", osu(assets, "cross-circle"), rgb(238.0, 51.0, 153.0), &["Q"], none));
        s("browse", spec("browse", "button-default-select", osu(assets, "beatmap"), rgb(165.0, 204.0, 0.0), &["B", "D"], none));
        s("edit", spec("edit", "button-play-select", osu(assets, "EditCircle"), rgb(238.0, 170.0, 0.0), &["E"], none));
        s("play", spec("play", "button-play-select", osu(assets, "Logo"), purple, &["P", "M", "L"], left));
        s("skin", spec("skin editor", "button-default-select", osu(assets, "skin-b"), rgb(220.0, 160.0, 0.0), &["S"], none));
        s("beatmap", spec("beatmap editor", "button-default-select", osu(assets, "beatmap"), rgb(238.0, 170.0, 0.0), &["B", "E"], left));
        let mut daily = spec("daily challenge", "button-daily-select", osu(assets, "daily-challenge"), purple2, &["D"], none);
        daily.kind = ButtonKind::DailyChallenge;
        s("daily", daily);
        s("playlists", spec("playlists", "button-default-select", osu(assets, "tournament"), purple2, &["L"], none));
        s("multi", spec("multi", "button-default-select", osu(assets, "online"), purple2, &["M"], none));
        s("solo", spec("solo", "button-default-select", osu(assets, "player"), purple, &["P"], left));
        s("ranked", spec("ranked play", "button-daily-select", assets.solid('\u{f521}'), purple2, &["R"], none));
        s("lounge", spec("lounge", "button-default-select", assets.solid('\u{f4b8}'), purple2, &["L", "M"], left));
        let mut made: Vec<(&'static str, MainMenuButton)> = Vec::new();
        let mut index = 0usize;
        for (name, sp) in specs {
            let b = MainMenuButton::new(tree, input, flow, sp, out);
            tree.set_layout_position(b.node(), -(index as f32));
            index += 1;
            tree.set_anchor(b.node(), Anchor::CENTRE_LEFT);
            tree.set_origin(b.node(), Anchor::CENTRE_LEFT);
            made.push((name, b));
        }
        // logoTrackingContainer.LogoFacade (InternalFacade, Scale 0.74)
        let facade = tree.add(flow, Kind::Container);
        tree.set_type_name(facade, "InternalFacade");
        tree.set_scale(facade, v2(0.74, 0.74));
        tree.set_layout_position(facade, -(index as f32));
        index += 1;
        let back = {
            let mut sp = spec("back", "back-to-top", osu(assets, "prev-circle"), rgb(51.0, 58.0, 94.0), &[], right);
            sp.visible_min = ButtonSystemState::Play;
            sp.visible_max = ButtonSystemState::Edit;
            MainMenuButton::new(tree, input, flow, sp, out)
        };
        tree.set_layout_position(back.node(), -(index as f32));
        index += 1;
        let settings = MainMenuButton::new(tree, input, flow, spec("settings", "", osu(assets, "settings"), rgb(85.0, 85.0, 85.0), &["O", "S"], right), out);
        tree.set_layout_position(settings.node(), -(index as f32));

        let get = |name: &str| made.iter().find(|(n, _)| *n == name).map(|(_, b)| b.clone()).expect("button");
        for n in ["solo", "multi", "playlists", "daily"] {
            get(n).set_visible_state(ButtonSystemState::Play);
        }
        for n in ["lounge", "ranked"] {
            get(n).set_visible_state(ButtonSystemState::Multi);
        }
        for n in ["beatmap", "skin"] {
            get(n).set_visible_state(ButtonSystemState::Edit);
        }
        // `buttonArea.ForEach`: anchor and origin CentreLeft for every MainMenuButton (the back and settings buttons too)
        for b in [&back, &settings] {
            tree.set_anchor(b.node(), Anchor::CENTRE_LEFT);
            tree.set_origin(b.node(), Anchor::CENTRE_LEFT);
        }
        // in child order: exit ... lounge, (facade), back, settings
        let mut all: Vec<MainMenuButton> = made.iter().map(|(_, b)| b.clone()).collect();
        all.push(back.clone());
        all.push(settings.clone());

        let inner = Rc::new(Inner {
            root,
            area,
            area_inner,
            area_background,
            flow,
            facade,
            back_button: back,
            buttons_top: ["play", "edit", "browse", "exit"].iter().map(|n| get(n)).collect(),
            buttons_play: ["solo", "multi", "playlists", "daily"].iter().map(|n| get(n)).collect(),
            buttons_multi: ["lounge", "ranked"].iter().map(|n| get(n)).collect(),
            buttons_edit: ["beatmap", "skin"].iter().map(|n| get(n)).collect(),
            settings_button: settings,
            all,
            state: Cell::new(ButtonSystemState::Initial),
            logo: RefCell::new(None),
            tracking: Cell::new(None),
            flow_size_seen: Cell::new(None),
            area_visible: Cell::new(false),
            bg_flat: Cell::new(false),
            tasks: RefCell::new(Vec::new()),
            out: out.clone(),
            return_to_top_on_idle: Cell::new(true),
            state_changed: RefCell::new(None),
            on_solo: RefCell::new(None),
            exit_requests: RefCell::new(Vec::new()),
            now: Cell::new(0.0),
        });
        let sys = ButtonSystem(inner);
        sys.wire_actions();
        sys.attach_handlers(tree, input);
        {
            let i = &sys.0;
            // DailyChallengeButton: no room offline, so it stays contracted
            i.buttons_play[3].set_stays_contracted(tree, true);
            if config.grey_unavailable {
                for b in [&i.buttons_top[1], &i.buttons_top[2], &i.buttons_play[1], &i.buttons_play[2]].into_iter().chain(i.buttons_multi.iter()).chain(i.buttons_edit.iter()) {
                    b.set_disabled(tree, true);
                }
            }
        }
        sys
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    /// osu-rs: the browse button works (not greyed) while the beatmap listing is available (the downloads setting is on).
    pub fn set_browse_enabled(&self, tree: &mut Tree, enabled: bool) {
        self.0.buttons_top[2].set_disabled(tree, !enabled);
    }

    pub fn state(&self) -> ButtonSystemState {
        self.0.state.get()
    }

    pub fn facade(&self) -> NodeId {
        self.0.facade
    }

    pub fn flow(&self) -> NodeId {
        self.0.flow
    }

    pub fn set_return_to_top_on_idle(&self, v: bool) {
        self.0.return_to_top_on_idle.set(v);
    }

    /// `StateChanged +=`
    pub fn set_state_changed(&self, f: StateChanged) {
        *self.0.state_changed.borrow_mut() = Some(f);
    }

    /// `OnSolo =`: what the solo button does (default: a `MainMenuEvent::Solo`)
    pub fn set_on_solo(&self, f: Callback) {
        *self.0.on_solo.borrow_mut() = Some(f);
    }

    /// The exit button's click action runs `this.Exit()` inside the click in lazer, before `trigger` starts the hover flash; here the
    /// request is handled a step later, and the `State = Exit` of that step finishes every transform of the button area. This starts the
    /// flash again after it, as lazer's order leaves it.
    pub fn restart_exit_button_flash(&self, tree: &mut Tree) {
        self.0.buttons_top[3].flash_hover_layer(tree);
    }

    /// The `OnExit` invocations since the last call: `true` when a mouse click made them (`e is MouseEvent`).
    pub fn take_exit_requests(&self) -> Vec<bool> {
        std::mem::take(&mut *self.0.exit_requests.borrow_mut())
    }

    /// The buttons, in child order.
    pub fn buttons(&self) -> Vec<MainMenuButton> {
        self.0.all.clone()
    }

    fn wire_actions(&self) {
        let i = &self.0;
        let weak = Rc::downgrade(&self.0);
        let sys = move || ButtonSystem(weak.upgrade().expect("the system lives as long as its buttons"));
        {
            let out = i.out.clone();
            i.settings_button.set_action(Rc::new(move |_t, _r, _c| out.push(MainMenuEvent::Settings)));
        }
        {
            let s = sys.clone();
            i.back_button.set_action(Rc::new(move |tree, rep, _c| {
                let s = s();
                let to = if s.state() == ButtonSystemState::Multi { ButtonSystemState::Play } else { ButtonSystemState::TopLevel };
                s.set_state(tree, rep, to);
            }));
        }
        {
            let s = sys.clone();
            i.buttons_top[0].set_action(Rc::new(move |tree, rep, _c| s().set_state(tree, rep, ButtonSystemState::Play)));
            let s = sys.clone();
            i.buttons_top[1].set_action(Rc::new(move |tree, rep, _c| s().set_state(tree, rep, ButtonSystemState::Edit)));
            // browse: OnBeatmapListing (`beatmapListing?.ToggleVisibility()`). The listing is online: the button is greyed (disabled, so this never
            // runs) until the host turns the downloads setting on (`set_browse_enabled`).
            let out = i.out.clone();
            i.buttons_top[2].set_action(Rc::new(move |_t, _r, _c| out.push(MainMenuEvent::BeatmapListing)));
            // osu-rs: a click on the greyed button still reports, so the app can say why it is greyed.
            i.buttons_top[2].set_runs_when_disabled(true);
            let s = sys.clone();
            i.buttons_top[3].set_action(Rc::new(move |_t, _r, c| s().0.exit_requests.borrow_mut().push(c.mouse)));
        }
        {
            let s = sys.clone();
            i.buttons_play[0].set_action(Rc::new(move |tree, rep, _c| {
                let s = s();
                let cb = s.0.on_solo.borrow().clone();
                match cb {
                    Some(cb) => cb(tree, rep),
                    None => s.0.out.push(MainMenuEvent::Solo),
                }
            }));
            let s = sys.clone();
            i.buttons_play[1].set_action(Rc::new(move |tree, rep, _c| s().set_state(tree, rep, ButtonSystemState::Multi)));
            // playlists, daily challenge: the login overlay while offline
            i.buttons_play[2].set_action(Rc::new(|_t, _r, _c| {}));
            i.buttons_play[3].set_action(Rc::new(|_t, _r, _c| {}));
        }
        // lounge, ranked play (login overlay), the editors (not in this client)
        for b in i.buttons_multi.iter().chain(i.buttons_edit.iter()) {
            b.set_action(Rc::new(|_t, _r, _c| {}));
        }
    }

    fn attach_handlers(&self, tree: &mut Tree, input: &mut InputManager) {
        let i = &self.0;
        tree.set_input(i.root, InputProps { handle_positional_input: true, handle_non_positional_input: true, key_binding_handler: true, ..InputProps::DEFAULT });
        let me = self.clone();
        input.set_handler(
            i.root,
            Box::new(move |tree, ctx, ev| match &ev.kind {
                // lazer: ButtonSystem.OnKeyDown
                EventKind::KeyDown { key, repeat } => {
                    let held_modifier = ev.keys.iter().any(|k| k.is_modifier() && k != key);
                    if *repeat || held_modifier || key.name() == "Escape" || is_function_key(*key) {
                        return false;
                    }
                    me.trigger_initial_logo(tree, ctx)
                }
                // lazer: ButtonSystem.OnPressed
                EventKind::KeyBindingPress { action, repeat } => {
                    if *repeat {
                        return false;
                    }
                    if *action == GlobalAction::Back.id() {
                        me.go_back(tree, ctx)
                    } else if *action == GlobalAction::Select.id() {
                        let logo = me.0.logo.borrow().clone();
                        if let Some(l) = logo {
                            l.trigger_click(tree, ctx);
                        }
                        true
                    } else {
                        false
                    }
                }
                _ => false,
            }),
        );
    }

    /// lazer: ButtonSystem.triggerInitialOsuLogo
    fn trigger_initial_logo(&self, tree: &mut Tree, rep: &mut dyn Reporter) -> bool {
        if self.0.state.get() == ButtonSystemState::Initial {
            self.stop_sample_playback();
            let logo = self.0.logo.borrow().clone();
            if let Some(l) = logo {
                l.trigger_click(tree, rep);
            }
            return true;
        }
        false
    }

    /// lazer: ButtonSystem.goBack
    fn go_back(&self, tree: &mut Tree, rep: &mut dyn Reporter) -> bool {
        let i = &self.0;
        match i.state.get() {
            ButtonSystemState::TopLevel => {
                self.set_state(tree, rep, ButtonSystemState::Initial);
                // samples are explicitly played here in response to user interaction and not when transitioning due to idle
                self.stop_sample_playback();
                i.out.play(rep, "Menu/back-to-logo", 1.0);
                true
            }
            ButtonSystemState::Edit | ButtonSystemState::Play | ButtonSystemState::Multi => {
                self.stop_sample_playback();
                i.back_button.trigger_click(tree, rep);
                true
            }
            _ => false,
        }
    }

    /// lazer: ButtonSystem.StopSamplePlayback. The app owns the samples: this only forgets the names it would stop.
    pub fn stop_sample_playback(&self) {
        let i = &self.0;
        for b in i.buttons_play.iter().chain(i.buttons_multi.iter()).chain(i.buttons_top.iter()) {
            b.take_playing_sample();
        }
        if let Some(l) = i.logo.borrow().as_ref() {
            l.take_playing_sample();
        }
    }

    /// lazer: ButtonSystem.updateIdleState (the idle tracker's `IsIdle` became true)
    pub fn on_idle(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        if !self.0.return_to_top_on_idle.get() {
            return;
        }
        let s = self.0.state.get();
        if s != ButtonSystemState::Exit && s != ButtonSystemState::EnteringMode {
            self.set_state(tree, rep, ButtonSystemState::Initial);
        }
    }

    /// lazer: ButtonSystem.SetOsuLogo. `None` when the screen suspends.
    pub fn set_osu_logo(&self, tree: &mut Tree, logo: Option<OsuLogo>, rep: &mut dyn Reporter) {
        let i = &self.0;
        *i.logo.borrow_mut() = logo.clone();
        match logo {
            Some(l) => {
                let weak = Rc::downgrade(&self.0);
                l.set_action(Some(Rc::new(move |tree, rep| match weak.upgrade() {
                    Some(inner) => ButtonSystem(inner).on_osu_logo(tree, rep),
                    None => false,
                })));
                // osuLogo.SizeForFlow relies on loading to be complete
                tree.set_position(i.flow, v2(WEDGE_WIDTH * 2.0 - (BUTTON_WIDTH + l.size_for_flow(tree) / 4.0), 0.0));
                self.update_logo_state(tree, rep, ButtonSystemState::Initial);
            }
            None => {
                // we should stop tracking as the facade is now out of scope
                self.stop_tracking();
            }
        }
    }

    /// lazer: ButtonSystem.onOsuLogo (the logo's `Action`)
    fn on_osu_logo(&self, tree: &mut Tree, rep: &mut dyn Reporter) -> bool {
        let i = &self.0;
        match i.state.get() {
            ButtonSystemState::Initial => {
                self.set_state(tree, rep, ButtonSystemState::TopLevel);
                true
            }
            ButtonSystemState::TopLevel => {
                i.buttons_top[0].trigger_click(tree, rep);
                false
            }
            ButtonSystemState::Play => {
                i.buttons_play[0].trigger_click(tree, rep);
                false
            }
            ButtonSystemState::Multi => {
                i.buttons_multi[0].trigger_click(tree, rep);
                false
            }
            ButtonSystemState::Edit => {
                i.buttons_edit[0].trigger_click(tree, rep);
                false
            }
            _ => false,
        }
    }

    /// `State = value`
    pub fn set_state(&self, tree: &mut Tree, rep: &mut dyn Reporter, value: ButtonSystemState) {
        let i = &self.0;
        let last = i.state.get();
        if last == value {
            return;
        }
        i.state.set(value);
        self.update_logo_state(tree, rep, last);
        // Logger.Log(...)
        finish_recursive(tree, i.area);
        // `using (buttonArea.BeginDelayedSequence(lastState == Initial ? 150 : 0))`: `recursive` defaults to true, so every child's
        // transforms start after the delay.
        let delay = if last == ButtonSystemState::Initial { 150.0 } else { 0.0 };
        tree.begin_delayed_sequence(i.area, delay, true);
        self.area_state(tree, value);
        for b in &i.all {
            b.set_button_system_state(tree, value);
        }
        tree.end_delayed_sequence(i.area, delay, true);
        let cb = i.state_changed.borrow().clone();
        if let Some(cb) = cb {
            cb(tree, rep, value);
        }
        rep.report("state", "button_system", &[("value", format!("\"{}\"", value.name()))]);
    }

    /// lazer: ButtonArea.ButtonSystemState
    fn area_state(&self, tree: &mut Tree, value: ButtonSystemState) {
        let i = &self.0;
        let visible = match value {
            ButtonSystemState::Exit | ButtonSystemState::Initial | ButtonSystemState::EnteringMode => Some(false),
            ButtonSystemState::TopLevel | ButtonSystemState::Play => Some(true),
            _ => None,
        };
        if let Some(v) = visible
            && i.area_visible.get() != v
        {
            i.area_visible.set(v);
            tree.apply_op(i.area_inner, Op::FadeTo { alpha: if v { 1.0 } else { 0.0 }, duration: 300.0, easing: Easing::None });
        }
        // ButtonAreaBackground.ButtonSystemState
        let flat = matches!(value, ButtonSystemState::Initial | ButtonSystemState::Exit | ButtonSystemState::EnteringMode);
        if i.bg_flat.get() != flat {
            i.bg_flat.set(flat);
            if flat {
                tree.apply_op(i.area_background, Op::ScaleTo { scale: v2(2.0, 0.0), duration: 300.0, easing: Easing::InSine });
            } else {
                tree.apply_op(i.area_background, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 400.0, easing: Easing::OutQuint });
            }
        }
    }

    fn stop_tracking(&self) {
        let i = &self.0;
        i.tracking.set(None);
        if let Some(l) = i.logo.borrow().as_ref() {
            l.set_tracking(false);
        }
    }

    /// `logoTrackingContainer.StartTracking(logo, duration, easing)` (the previous tracking was disposed before)
    fn start_tracking(&self, duration: f64, easing: Easing) {
        let i = &self.0;
        if let Some(l) = i.logo.borrow().as_ref() {
            l.set_tracking(true);
        }
        i.tracking.set(Some(Tracking { duration, easing, start: None }));
    }

    fn schedule(&self, delay: f64, task: SysTask) {
        let i = &self.0;
        i.tasks.borrow_mut().push((i.now.get() + delay, task));
    }

    fn cancel_tasks(&self) {
        self.0.tasks.borrow_mut().clear();
    }

    /// lazer: ButtonSystem.updateLogoState
    fn update_logo_state(&self, tree: &mut Tree, rep: &mut dyn Reporter, last: ButtonSystemState) {
        let i = &self.0;
        let Some(logo) = i.logo.borrow().clone() else { return };
        let state = i.state.get();
        let logo_node = logo.node();
        match state {
            ButtonSystemState::Exit | ButtonSystemState::Initial => {
                self.cancel_tasks();
                // `Scheduler.AddDelayed(..., buttonArea.Alpha * 150)`: the ButtonArea's own alpha
                let delay = tree.node(i.area).alpha as f64 * 150.0;
                self.schedule(delay, SysTask::LogoToCentre);
                if last == ButtonSystemState::TopLevel {
                    i.out.play(rep, "Menu/osu-logo-swoosh", 1.0);
                }
            }
            ButtonSystemState::TopLevel | ButtonSystemState::Play => match last {
                // coming from toplevel to play
                ButtonSystemState::TopLevel => {}
                ButtonSystemState::Initial => {
                    tree.clear_transforms(logo_node, Some(Member::Position));
                    let impact = tree.node(logo_node).scale.x > 0.6;
                    tree.apply_op(logo_node, Op::ScaleTo { scale: v2(0.5, 0.5), duration: 200.0, easing: Easing::In });
                    self.stop_tracking();
                    self.start_tracking(200.0, Easing::In);
                    self.cancel_tasks();
                    self.schedule(200.0, SysTask::LogoImpact { impact });
                }
                _ => {
                    tree.clear_transforms(logo_node, Some(Member::Position));
                    self.stop_tracking();
                    self.start_tracking(0.0, Easing::In);
                    tree.apply_op(logo_node, Op::ScaleTo { scale: v2(0.5, 0.5), duration: 200.0, easing: Easing::OutQuint });
                }
            },
            ButtonSystemState::EnteringMode => {
                self.stop_tracking();
                self.start_tracking(if last == ButtonSystemState::Initial { FADE_OUT_DURATION } else { 0.0 }, Easing::InSine);
            }
            _ => {}
        }
    }

    fn run_task(&self, tree: &mut Tree, task: SysTask) {
        let i = &self.0;
        let Some(logo) = i.logo.borrow().clone() else { return };
        match task {
            SysTask::LogoToCentre => {
                self.stop_tracking();
                // game?.Toolbar.Hide() (the toolbar is not ported)
                let n = logo.node();
                tree.clear_transforms(n, Some(Member::Position));
                tree.apply_op(n, Op::MoveTo { position: v2(0.5, 0.5), duration: 800.0, easing: Easing::OutExpo });
                tree.apply_op(n, Op::ScaleTo { scale: v2(1.0, 1.0), duration: 800.0, easing: Easing::OutExpo });
            }
            SysTask::LogoImpact { impact } => {
                if impact {
                    logo.impact(tree);
                }
                // game?.Toolbar.Show()
            }
        }
    }

    /// `Drawable.UpdateSubTree` reaches the system (its `Update` runs, its children are updated) only while it and all its ancestors are present.
    fn reached(&self, tree: &Tree) -> bool {
        let mut n = Some(self.0.root);
        while let Some(x) = n {
            if !tree.node(x).is_present() {
                return false;
            }
            n = tree.node(x).parent;
        }
        true
    }

    /// The clock of this frame, set before the frame's input is handled: `Scheduler.AddDelayed` counts from it.
    pub fn begin_frame(&self, time: f64) {
        self.0.now.set(time);
    }

    /// One frame, before `Tree::update`: the scheduler, the flow's custom origin, the buttons' own updates.
    pub fn update(&self, tree: &mut Tree, src: &BeatSource, time: f64, rate: f64) {
        let i = &self.0;
        i.now.set(time);
        // HandleNonPositionalInput / HandlePositionalInput => state != Exit
        let want = i.state.get() != ButtonSystemState::Exit;
        let cur = tree.node(i.root).input;
        if cur.handle_positional_input != want || cur.handle_non_positional_input != want {
            tree.set_input(i.root, InputProps { handle_positional_input: want, handle_non_positional_input: want, ..cur });
        }
        // what the facade will be sized from at `UpdateAfterChildren` (before the logo's own update of this frame)
        if let Some(logo) = i.logo.borrow().clone() {
            i.flow_size_seen.set(Some(logo.size_for_flow(tree) * tree.node(logo.node()).scale.x));
        }
        if !self.reached(tree) {
            return;
        }
        // the scheduler
        loop {
            let due = {
                let mut t = i.tasks.borrow_mut();
                t.iter().position(|(at, _)| *at <= time).map(|k| t.remove(k).1)
            };
            let Some(task) = due else { break };
            self.run_task(tree, task);
        }
        for b in &i.all {
            b.update(tree, src, time, rate);
        }
    }

    /// End of the frame (after the last `Tree::update`): lazer's live properties are read from the final layout: `FlowContainerWithOrigin.OriginPosition`
    /// (the facade's centre in the flow's space) and `OsuLogo.HandlePositionalInput`.
    pub fn finish_frame(&self, tree: &mut Tree) {
        let i = &self.0;
        if let Some(logo) = i.logo.borrow().as_ref() {
            logo.refresh_input(tree);
        }
        let f = i.facade;
        let p = tree.draw_position(f) + tree.draw_size(f) * 0.5 * tree.node(f).scale;
        tree.set_origin_position(i.flow, p);
    }

    /// `LogoTrackingContainer.UpdateAfterChildren`: after `Tree::update` (the layout is current). True if the logo's position changed.
    pub fn update_after_children(&self, tree: &mut Tree, time: f64) -> bool {
        let i = &self.0;
        for b in &i.all {
            b.refresh_input(tree);
        }
        if !self.reached(tree) {
            return false;
        }
        let Some(tr) = i.tracking.get() else { return false };
        let Some(logo) = i.logo.borrow().clone() else { return false };
        let ln = logo.node();
        // account for the scale of the actual OsuLogo, as SizeForFlow only accounts for the sprite scale
        // lazer: the logo's container is updated after the screen stack, so this frame still sees the scale the last frame left
        let size = i.flow_size_seen.get().unwrap_or_else(|| logo.size_for_flow(tree) * tree.node(ln).scale.x);
        // the flow lays out again in this frame (its `UpdateAfterChildren` follows the facade's)
        let mut relayout = false;
        if tree.node(i.facade).size != v2(size, size) {
            tree.set_size(i.facade, v2(size, size));
            relayout = true;
        }
        // the flow's origin as `ToSpaceOf` reads it here: the facade's layout of the last pass, its new size
        self.finish_frame(tree);
        let parent = tree.node(ln).parent.expect("the logo has a parent");
        let centre = centre_of(&tree.screen_space_draw_quad(i.facade));
        let abs = tree.to_local_space(parent, centre);
        let f = tree.relative_to_absolute_factor(parent);
        let local = v2(abs.x / f.x, abs.y / f.y);
        let pos = tree.node(ln).position;
        if tree.node(i.facade).parent.is_some() && pos != local {
            let (start_time, start_pos) = match tr.start {
                Some(s) => s,
                None => {
                    let s = (time, pos);
                    i.tracking.set(Some(Tracking { start: Some(s), ..tr }));
                    s
                }
            };
            let new = if tr.duration != 0.0 {
                let amount = tr.easing.apply(((time - start_time) / tr.duration).min(1.0)) as f32;
                start_pos + (local - start_pos) * amount
            } else {
                local
            };
            tree.set_position(ln, new);
            return true;
        }
        relayout
    }
}

/// `e.Key >= Key.F1 && e.Key <= Key.F35` (the media keys are not in this input layer).
fn is_function_key(k: Key) -> bool {
    let n = k.name();
    n.len() >= 2 && n.starts_with('F') && n[1..].chars().all(|c| c.is_ascii_digit())
}
