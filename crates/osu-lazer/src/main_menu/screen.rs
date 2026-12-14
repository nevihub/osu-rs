//! `MainMenu`: the screen that holds the button system, the logo's place, the side flashes and the hold-to-exit overlay.
//!
//! lazer: osu.Game/Screens/Menu/MainMenu.cs MainMenu (load, OnEntering, LogoArriving, LogoSuspending, OnSuspending, OnResuming, OnExiting)
//!
//! Not ported (nodes absent, listed in the report): `OnlineMenuBanner` (an empty node here; its
//! visibility changes are still reported to the trace), `SupporterDisplay`, `MainMenuSeasonalLighting` (an `EmptyDrawable` here),
//! `ConfirmExitDialog` (an event asks the app to show it), the intro sequence, the login overlay and the mobile disclaimer.
//!
//! The screen is headless: it changes the tree and tells the app what to do through [`MainMenuEvent`]s.

use super::beat::{BeatSource, BeatSynced};
use super::button::ButtonSystemState;
use super::button_system::{ButtonSystem, MenuConfig, FADE_OUT_DURATION};
use super::events::{Assets, MainMenuEvent, Outbox};
use super::logo::OsuLogo;
use super::misc::{add_scroll_adjusts_volume, HoldToExit, Parallax, SideFlashes};
use super::ticker::SongTicker;
use super::tips::MenuTipDisplay;
use crate::report::{Pending, Reporter};
use crate::star_fountain::{FountainKind, KiaiFountains};
use osu_ui::*;
use std::cell::{Cell, RefCell};
use std::rc::Rc;

/// `MainMenu.FADE_IN_DURATION`
pub const FADE_IN_DURATION: f64 = 300.0;
/// `GameIdleTracker(6000)`: the time without input after which the buttons return to the logo.
pub const IDLE_TIMEOUT: f64 = 6000.0;

/// How the app wants the screen built.
#[derive(Clone, Copy, Debug)]
pub struct ScreenConfig {
    pub menu: MenuConfig,
    /// The game has a dialog overlay (`dialogOverlay != null`): an exit that was not a full hold or a click on the exit button asks for
    /// confirmation first (`ConfirmExitDialog`).
    pub has_dialog_overlay: bool,
    /// `OsuSetting.UIHoldActivationDelay` (ms)
    pub hold_activation_delay: f64,
    /// Return to the logo after this long without input (`GameIdleTracker`); `None` for no idle tracker.
    pub idle_timeout: Option<f64>,
    /// `OsuSetting.MenuTips` (default on): the tip panel at the bottom shows a tip, or fades out and stays hidden.
    pub menu_tips: bool,
}

impl Default for ScreenConfig {
    fn default() -> ScreenConfig {
        ScreenConfig { menu: MenuConfig::default(), has_dialog_overlay: true, hold_activation_delay: 200.0, idle_timeout: Some(IDLE_TIMEOUT), menu_tips: true }
    }
}

struct Inner {
    root: NodeId,
    parallax: Parallax,
    logo_target: NodeId,
    buttons: ButtonSystem,
    side: SideFlashes,
    ticker: SongTicker,
    /// `bottomElementsFlow`
    bottom: NodeId,
    tips: MenuTipDisplay,
    hold: HoldToExit,
    logo: OsuLogo,
    out: Outbox,
    config: ScreenConfig,
    banner_visible: Cell<bool>,
    exit_confirmed_via_dialog: Cell<bool>,
    exit_confirmed_via_hold_or_click: Cell<bool>,
    confirm_pending: Cell<bool>,
    /// the time the exit fade started
    exiting: Cell<Option<f64>>,
    /// the exit began from the exit button's click or key (lazer: inside the input pass), not from the hold overlay
    exit_from_button: Cell<bool>,
    exit_sent: Cell<bool>,
    /// how long the game's fade takes before the exit (lazer: `IntroScreen.OnResuming` `fadeOutTime`: 3000, or 500 with `MenuVoice` off)
    exit_delay: Cell<f64>,
    last_activity: Cell<f64>,
    is_idle: Cell<bool>,
    last_time: Cell<Option<f64>>,
    /// the side flashes' delayed fade-in on resume
    side_fade_in_at: Cell<Option<f64>>,
    /// `KiaiMenuFountains` (absent without its texture) and its `BeatSyncedContainer` state
    fountains: RefCell<Option<KiaiFountains>>,
    fountain_beat: RefCell<BeatSynced>,
    /// lazer: `samplePlaybackDisabled` while suspended: the fountains start no sound until the menu resumes.
    samples_disabled: Cell<bool>,
    /// lazer: `host.IsActive`: the fountains start no sound while the window is in the background.
    host_active: Cell<bool>,
}

/// The main menu screen in the tree. Cloning gives another handle to the same screen.
#[derive(Clone)]
pub struct MainMenuScreen(Rc<Inner>);

impl MainMenuScreen {
    /// `new MainMenu()` loaded into `parent` (the screen stack's place). `logo` is the game's logo, which lives in its own container above
    /// the screens (`logo_container` of `OsuGame`); `out` is the outbox the logo was made with (the screen and the logo play their samples
    /// through it).
    pub fn build(tree: &mut Tree, input: &mut InputManager, parent: NodeId, logo: OsuLogo, assets: &mut Assets, out: &Outbox, config: ScreenConfig) -> MainMenuScreen {
        let out = out.clone();
        let root = tree.add(parent, Kind::Container);
        tree.set_type_name(root, "MainMenu");
        tree.set_relative_size_axes(root, Axes::BOTH);
        tree.set_size(root, v2(1.0, 1.0));
        tree.set_anchor(root, Anchor::CENTRE);
        tree.set_origin(root, Anchor::CENTRE);

        // `if (host.CanExit) AddInternal(holdToExitGameOverlay = ...)`
        let hold = HoldToExit::new(tree, input, root, &out, config.hold_activation_delay);
        // `SeasonalUIConfig.ENABLED ? new MainMenuSeasonalLighting() : Empty()`
        let empty = tree.add(root, Kind::Container);
        tree.set_type_name(empty, "EmptyDrawable");
        add_scroll_adjusts_volume(tree, input, root, &out);
        let parallax = Parallax::new(tree, root, 0.01);
        let buttons = ButtonSystem::new(tree, input, parallax.content, assets, &out, config.menu);
        let logo_target = tree.add(root, Kind::Container);
        tree.set_relative_size_axes(logo_target, Axes::BOTH);
        tree.set_size(logo_target, v2(1.0, 1.0));
        let side = SideFlashes::new(tree, root);
        // `songTicker = new SongTicker { Anchor = TopRight, Origin = TopRight, Margin = (Right 15, Top 5) }`: the dummy beatmap's metadata until the app sets the song
        let ticker = SongTicker::new(tree, root, "no beatmap selected!", "please select or load a beatmap!");
        // shortcut: no SupporterDisplay node; upgrade when ported
        // `SeasonalUIConfig.ENABLED ? Empty() : new KiaiMenuFountains()` (its texture is lazer's `Menu/fountain-star`)
        let fountains = assets.texture("Menu/fountain-star").map(|t| KiaiFountains::add(tree, root, FountainKind::Menu, t));
        // `bottomElementsFlow`: the tip and the (offline, empty) online banner, centred at the bottom
        let bottom = tree.add(root, Kind::FillFlow);
        tree.set_type_name(bottom, "FillFlowContainer");
        tree.set_auto_size_axes(bottom, Axes::BOTH);
        tree.set_direction(bottom, FillDirection::Vertical);
        tree.set_anchor(bottom, Anchor::BOTTOM_CENTRE);
        tree.set_origin(bottom, Anchor::BOTTOM_CENTRE);
        tree.set_spacing(bottom, v2(5.0, 5.0));
        let tips = MenuTipDisplay::new(tree, bottom, config.menu_tips);
        // shortcut: `OnlineMenuBanner` is an empty node (offline: it has no image to show), upgrade when the online banner is ported
        let banner = tree.add(bottom, Kind::Container);
        tree.set_type_name(banner, "OnlineMenuBanner");
        tree.set_auto_size_axes(banner, Axes::BOTH);
        tree.set_anchor(banner, Anchor::TOP_CENTRE);
        tree.set_origin(banner, Anchor::TOP_CENTRE);
        // `holdToExitGameOverlay?.CreateProxy()`
        tree.create_proxy(root, hold.node());

        let inner = Rc::new(Inner {
            root,
            parallax,
            logo_target,
            buttons,
            side,
            ticker,
            bottom,
            tips,
            hold,
            logo,
            out,
            config,
            banner_visible: Cell::new(false),
            exit_confirmed_via_dialog: Cell::new(false),
            exit_confirmed_via_hold_or_click: Cell::new(false),
            confirm_pending: Cell::new(false),
            exiting: Cell::new(None),
            exit_from_button: Cell::new(false),
            exit_sent: Cell::new(false),
            exit_delay: Cell::new(3000.0),
            last_activity: Cell::new(0.0),
            is_idle: Cell::new(false),
            last_time: Cell::new(None),
            side_fade_in_at: Cell::new(None),
            fountains: RefCell::new(fountains),
            fountain_beat: RefCell::new(BeatSynced::new(0.0)),
            samples_disabled: Cell::new(false),
            host_active: Cell::new(true),
        });
        let screen = MainMenuScreen(inner);
        screen.wire();
        screen
    }

    pub fn node(&self) -> NodeId {
        self.0.root
    }

    pub fn buttons(&self) -> &ButtonSystem {
        &self.0.buttons
    }

    pub fn logo(&self) -> &OsuLogo {
        &self.0.logo
    }

    pub fn ticker(&self) -> &SongTicker {
        &self.0.ticker
    }

    pub fn tips(&self) -> &MenuTipDisplay {
        &self.0.tips
    }

    /// `OsuSetting.MenuTips` changed (`MenuTipDisplay.LoadComplete`'s bindable): show the next tip, or fade the panel out when off.
    pub fn set_menu_tips(&self, tree: &mut Tree, on: bool) {
        self.0.tips.set_show_menu_tips(tree, on);
    }

    /// The beatmap changed (`SongTicker`'s `beatmap.BindValueChanged`): the ticker shows the new title and artist.
    pub fn set_song(&self, tree: &mut Tree, title: &str, artist: &str) {
        // the same frame's earlier show is replaced (`Scheduler.AddOnce`)
        tree.clear_transforms(self.0.ticker.node(), Some(Member::Alpha));
        self.0.ticker.show(tree, title, artist);
    }

    pub fn hold(&self) -> &HoldToExit {
        &self.0.hold
    }

    pub fn parallax(&self) -> &Parallax {
        &self.0.parallax
    }

    /// The events for the app since the last call.
    /// Did the exit begin from the exit button since the last call? lazer runs it inside the click handler, so the hover update after the
    /// input pass of that frame already sees the exit state; the host that owns the pointer refreshes its hover when this is true.
    pub fn take_exit_from_button(&self) -> bool {
        self.0.exit_from_button.replace(false)
    }

    pub fn take_events(&self) -> Vec<MainMenuEvent> {
        self.0.out.take()
    }

    fn wire(&self) {
        let i = &self.0;
        // `Buttons.StateChanged += state => ...`
        let weak = Rc::downgrade(&self.0);
        i.buttons.set_state_changed(Rc::new(move |_tree, rep, state| {
            let Some(inner) = weak.upgrade() else { return };
            let visible = !matches!(state, ButtonSystemState::Initial | ButtonSystemState::Exit);
            // ApplyToBackground(b => b.FadeColour(Gray(baseDim [* 0.8]), 500, OutSine))
            inner.out.push(MainMenuEvent::ButtonSystemState(state));
            // `onlineMenuBanner.State.Value = ...`: reported when the visibility changes
            if inner.banner_visible.get() != visible {
                inner.banner_visible.set(visible);
                let literal = r#"{"type":"OnlineMenuBanner","path":"0.8.1","ancestors":["FillFlowContainer","MainMenu","OsuScreenStack"]}"#;
                rep.report("overlay", if visible { "visible" } else { "hidden" }, &[("literal", literal.to_string())]);
            }
        }));
        // `OnSolo = loadSongSelect`: `this.Push(new SoloSongSelect())` suspends this screen
        let weak = Rc::downgrade(&self.0);
        i.buttons.set_on_solo(Rc::new(move |tree, rep| {
            let Some(inner) = weak.upgrade() else { return };
            let screen = MainMenuScreen(inner);
            screen.0.out.push(MainMenuEvent::Solo);
            screen.suspend(tree, rep);
        }));
    }

    /// lazer: MainMenu.OnEntering and LogoArriving (not resuming)
    pub fn enter(&self, tree: &mut Tree, time: f64) {
        let i = &self.0;
        // Buttons.FadeInFromZero(500)
        tree.apply_op(i.buttons.node(), Op::FadeInFromZero { duration: crate::fast_mode::duration(500.0), easing: Easing::None });
        // `applyArrivingDefaults`: `logo.AppendAnimatingAction(() => LogoArriving(...), true)`, which is scheduled on the logo
        let buttons = i.buttons.clone();
        let logo = i.logo.clone();
        let logo_target = i.logo_target;
        i.logo.schedule(time, move |tree, rep| {
            // LogoArriving
            buttons.set_osu_logo(tree, Some(logo.clone()), rep);
            let ln = logo.node();
            tree.apply_op(ln, Op::FadeColour { colour: ColourInfo::from_color4(Color4::WHITE), duration: crate::fast_mode::duration(100.0), easing: Easing::OutQuint });
            tree.apply_op(ln, Op::FadeIn { duration: crate::fast_mode::duration(100.0), easing: Easing::OutQuint });
            // logoProxy = logo.ProxyToContainer(logoTarget)
            tree.create_proxy(logo_target, ln);
            // the click of the logo is wrapped by `onLogoClick`: the mobile disclaimer and the login overlay (not in this client)
        });
    }

    /// The oracle's frames before time 0 (the clock frozen): the logo runs what was scheduled on it (`LogoArriving`).
    pub fn preroll(&self, tree: &mut Tree, src: &BeatSource, rep: &mut dyn Reporter, time: f64) {
        self.0.logo.update(tree, src, rep, time, 1.0);
    }

    /// lazer: MainMenu.OnSuspending and LogoSuspending: another screen is pushed on top of this one.
    pub fn suspend(&self, tree: &mut Tree, rep: &mut dyn Reporter) {
        let i = &self.0;
        // LogoSuspending
        let ln = i.logo.node();
        let s = tree.apply_op(ln, Op::FadeOut { duration: crate::fast_mode::duration(300.0), easing: Easing::InSine });
        tree.seq_append_op(s, Op::ScaleTo { scale: v2(0.2, 0.2), duration: crate::fast_mode::duration(300.0), easing: Easing::InSine });
        let buttons = i.buttons.clone();
        let done = move |tree: &mut Tree, _: NodeId| {
            let mut p = Pending::default();
            buttons.set_osu_logo(tree, None, &mut p);
        };
        let done = Rc::new(RefCell::new(Some(done)));
        let d1 = done.clone();
        tree.seq_on_complete(s, move |t, n| {
            if let Some(f) = d1.borrow_mut().take() {
                f(t, n)
            }
        });
        let d2 = done;
        tree.seq_on_abort(s, move |t, n| {
            if let Some(f) = d2.borrow_mut().take() {
                f(t, n)
            }
        });
        // lazer: MainMenu.cs MainMenu.OnSuspending
        tree.set_always_present(i.root, true);
        i.buttons.set_state(tree, rep, ButtonSystemState::EnteringMode);
        tree.apply_op(i.root, Op::FadeOut { duration: crate::fast_mode::duration(FADE_OUT_DURATION), easing: Easing::InSine });
        tree.apply_op(i.parallax.root, Op::MoveTo { position: v2(-800.0, 0.0), duration: crate::fast_mode::duration(FADE_OUT_DURATION), easing: Easing::InSine });
        tree.apply_op(i.side.node(), Op::FadeOut { duration: crate::fast_mode::duration(64.0), easing: Easing::OutQuint });
        // bottomElementsFlow.ScaleTo(0.9f, 1000, OutQuint).FadeOut(500, OutQuint); supporterDisplay: not ported
        tree.apply_op(i.bottom, Op::ScaleTo { scale: v2(0.9, 0.9), duration: crate::fast_mode::duration(1000.0), easing: Easing::OutQuint });
        tree.apply_op(i.bottom, Op::FadeOut { duration: crate::fast_mode::duration(500.0), easing: Easing::OutQuint });
        // samplePlaybackDisabled.Value = true: the kiai fountain samples stop
        i.samples_disabled.set(true);
        if let Some(f) = i.fountains.borrow_mut().as_mut() {
            f.stop_sounds();
        }
        self.flush_fountain_sounds();
    }

    /// lazer: MainMenu.LogoArriving (resuming) and OnResuming: the pushed screen exited.
    pub fn resume(&self, tree: &mut Tree, rep: &mut dyn Reporter, time: f64) {
        let i = &self.0;
        i.samples_disabled.set(false);
        let ln = i.logo.node();
        i.buttons.set_osu_logo(tree, Some(i.logo.clone()), rep);
        tree.apply_op(ln, Op::FadeColour { colour: ColourInfo::from_color4(Color4::WHITE), duration: crate::fast_mode::duration(100.0), easing: Easing::OutQuint });
        tree.apply_op(ln, Op::FadeIn { duration: crate::fast_mode::duration(100.0), easing: Easing::OutQuint });
        i.buttons.set_state(tree, rep, ButtonSystemState::TopLevel);
        tree.apply_op(i.root, Op::FadeIn { duration: crate::fast_mode::duration(FADE_IN_DURATION), easing: Easing::OutQuint });
        tree.apply_op(i.parallax.root, Op::MoveTo { position: Vec2::ZERO, duration: crate::fast_mode::duration(FADE_IN_DURATION), easing: Easing::OutQuint });
        // sideFlashes.Delay(FADE_IN_DURATION).FadeIn(64, InQuint)
        i.side_fade_in_at.set(Some(time + crate::fast_mode::duration(FADE_IN_DURATION)));
        // OnResuming: Ensures any playing `ButtonSystem` samples are stopped when returning to MainMenu
        i.buttons.stop_sample_playback();
        i.out.play(rep, "Menu/reappear-swoosh", 1.0);
        // `menuTipDisplay.ShowNextTip()`, `bottomElementsFlow.ScaleTo(1, 1000, OutQuint).FadeIn(1000, OutQuint)`
        i.tips.show_next_tip(tree);
        tree.apply_op(i.bottom, Op::ScaleTo { scale: v2(1.0, 1.0), duration: crate::fast_mode::duration(1000.0), easing: Easing::OutQuint });
        tree.apply_op(i.bottom, Op::FadeIn { duration: crate::fast_mode::duration(1000.0), easing: Easing::OutQuint });
        // ApplyToBackground(Next), EnsurePlayingSomething: app side
    }

    /// lazer: `host.IsActive`: whether the game window is active/focused (kiai fountains skip SFX in the background).
    pub fn set_window_active(&self, active: bool) {
        self.0.host_active.set(active);
    }

    /// `KiaiMenuFountains.Update` (a `BeatSyncedContainer`): the effect point of the music at its clock (lazer skips sounds while `host.IsActive` is false).
    fn update_fountains(&self, tree: &mut Tree, src: &BeatSource, time: f64, rate: f64) {
        let i = &self.0;
        if let Some(f) = i.fountains.borrow_mut().as_mut() {
            let mut beat = i.fountain_beat.borrow_mut();
            beat.update(src, time, rate);
            f.update(tree, time, beat.effect.kiai, beat.effect.time, src.clock_time, true, i.host_active.get());
        }
        self.flush_fountain_sounds();
    }

    /// The fountains' sample calls to the app.
    fn flush_fountain_sounds(&self) {
        let i = &self.0;
        if let Some(f) = i.fountains.borrow_mut().as_mut() {
            for s in f.take_sounds() {
                // suspended: a beat during the fade-out starts nothing (a loop started now would outlive the menu)
                if i.samples_disabled.get() && matches!(s, crate::star_fountain::FountainSound::Shoot | crate::star_fountain::FountainSound::LoopStart) {
                    continue;
                }
                i.out.push(MainMenuEvent::Fountain(s));
            }
        }
    }

    /// `host.SuspendToBackground` is not used: Back is handled by the hold overlay. Mouse or key activity (any input): resets the idle timer.
    pub fn note_activity(&self, time: f64) {
        let i = &self.0;
        i.last_activity.set(time);
        i.is_idle.set(false);
    }

    /// `MainMenu.OnExiting`: the exit request of the exit button or of a full hold (a host without its own quit path may call it too).
    pub fn request_exit(&self, tree: &mut Tree, rep: &mut dyn Reporter, via_hold_or_click: bool, time: f64) {
        let i = &self.0;
        i.exit_confirmed_via_hold_or_click.set(via_hold_or_click);
        // `notifications.HasOngoingOperations` is false: this client has no notifications
        let requires = i.config.has_dialog_overlay && !i.exit_confirmed_via_dialog.get() && !via_hold_or_click;
        if requires {
            // lazer: MainMenu.cs MainMenu.OnExiting: a request with the exit dialog already open presses its Ok button (or flashes a dialog
            // without one); the dialog is the app's, so every request goes to it
            i.confirm_pending.set(true);
            i.out.push(MainMenuEvent::ExitConfirmRequested);
            return;
        }
        self.begin_exit(tree, rep, time);
    }

    fn begin_exit(&self, tree: &mut Tree, rep: &mut dyn Reporter, time: f64) {
        let i = &self.0;
        if i.exiting.get().is_some() {
            return;
        }
        i.buttons.set_state(tree, rep, ButtonSystemState::Exit);
        // `base.OnExiting` (OsuScreen): `onExitingLogo()` = `logo.AppendAnimatingAction(() => LogoExiting(logo), false)`: the logo's transforms
        // are cleared at once, and MainMenu.LogoExiting drops the logo's proxy
        // lazer: MainMenu.cs LogoExiting: `logoProxy?.Dispose()`
        tree.remove_proxy(i.logo.node());
        tree.clear_transforms(i.logo.node(), None);
        // OverlayActivationMode.Value = Disabled
        i.ticker.hide(tree);
        tree.apply_op(i.root, Op::FadeOut { duration: 3000.0, easing: Easing::None });
        // bottomElementsFlow.FadeOut(500, OutQuint)
        tree.apply_op(i.bottom, Op::FadeOut { duration: 500.0, easing: Easing::OutQuint });
        // the screen left the stack: `ScreenStack.ShouldBeConsideredForInput` no longer offers input to anything under it
        let cur = tree.node(i.root).input;
        tree.set_input(i.root, InputProps { propagate_input: false, ..cur });
        i.exiting.set(Some(time));
        i.out.push(MainMenuEvent::ExitStarted);
    }

    /// lazer: IntroScreen.cs IntroScreen.OnResuming: `fadeOutTime` is `exit_delay` (3000 ms) with `MenuVoice` on, 500 ms without it; the app sets it
    /// before the goodbye starts.
    pub fn set_exit_delay(&self, ms: f64) {
        self.0.exit_delay.set(ms);
    }

    /// The app showed `ConfirmExitDialog` and the player accepted it (`exitConfirmedViaDialog = true; this.Exit()`).
    pub fn exit_confirmed(&self, tree: &mut Tree, rep: &mut dyn Reporter, time: f64) {
        let i = &self.0;
        i.confirm_pending.set(false);
        i.exit_confirmed_via_dialog.set(true);
        self.request_exit(tree, rep, i.exit_confirmed_via_hold_or_click.get(), time);
    }

    /// The player cancelled `ConfirmExitDialog` (`holdToExitGameOverlay.Abort()`).
    pub fn exit_cancelled(&self, time: f64) {
        let i = &self.0;
        i.confirm_pending.set(false);
        i.hold.abort(time);
    }

    /// One frame, before `Tree::update`. `mouse` is the pointer's screen position (the parallax), `dt` the frame time.
    pub fn update(&self, tree: &mut Tree, src: &BeatSource, rep: &mut dyn Reporter, mouse: Option<Vec2>, time: f64, dt: f64) {
        let i = &self.0;
        let first = i.last_time.get().is_none();
        i.last_time.set(Some(time));
        if first {
            i.last_activity.set(time);
        }
        let rate = 1.0;
        i.parallax.update(tree, mouse, dt);
        i.hold.update(tree, time);
        if i.hold.take_fired() {
            // `exitConfirmedViaHoldOrClick = holdDelay.Value > 0; this.Exit()`
            self.request_exit(tree, rep, i.hold.delay() > 0.0, time);
        }
        i.buttons.update(tree, src, time, rate);
        for mouse_click in i.buttons.take_exit_requests() {
            // `OnExit = e => { exitConfirmedViaHoldOrClick = e is MouseEvent; this.Exit(); }`
            let was_exiting = i.exiting.get().is_some();
            self.request_exit(tree, rep, mouse_click, time);
            if !was_exiting && i.exiting.get().is_some() {
                i.buttons.restart_exit_button_flash(tree);
                i.exit_from_button.set(true);
            }
        }
        i.logo.update(tree, src, rep, time, rate);
        i.side.update(tree, src, time, rate);
        self.update_fountains(tree, src, time, rate);
        // `CircularContainer.Update` of the ticker's shadow
        crate::argon::pieces::update_circulars(tree, &[i.ticker.circular()]);
        if let Some(at) = i.side_fade_in_at.get()
            && time >= at
        {
            i.side_fade_in_at.set(None);
            tree.apply_op(i.side.node(), Op::FadeIn { duration: 64.0, easing: Easing::InQuint });
        }
        if let Some(timeout) = i.config.idle_timeout
            && !i.is_idle.get()
            && time - i.last_activity.get() >= timeout
        {
            // `isIdle.ValueChanged`: true
            i.is_idle.set(true);
            i.buttons.on_idle(tree, rep);
        }
        if let Some(start) = i.exiting.get()
            && !i.exit_sent.get()
            && time >= start + i.exit_delay.get()
        {
            i.exit_sent.set(true);
            i.out.push(MainMenuEvent::Exit);
        }
    }

    /// lazer: GameHost.cs GameHost.UpdateFrame masks once after all children have updated.
    /// FlowContainerWithOrigin.cs reads the logo facade's final centre as the flow's origin.
    /// An earlier mask can freeze the rightmost button while it still overlaps the window.
    pub fn layout(&self, tree: &mut Tree, time: f64) {
        tree.update_layout();
        if self.0.buttons.update_after_children(tree, time) {
            tree.update_layout();
        }
        self.finish_frame(tree);
        tree.refresh();
        tree.update_masking();
    }

    /// Call first in every frame, before the frame's input is handled (delayed tasks the input schedules count from this time).
    pub fn begin_frame(&self, time: f64) {
        self.0.buttons.begin_frame(time);
    }

    /// After the last `Tree::update` of the frame: the live properties lazer reads from the final layout (the button flow's origin, the logo's input flag).
    pub fn finish_frame(&self, tree: &mut Tree) {
        self.0.buttons.finish_frame(tree);
        // the visualiser's draw node reads the final layout
        self.0.logo.build_bars(tree);
        // the fountains' particles (the spewers' draw nodes read the final matrix)
        if let Some(f) = self.0.fountains.borrow().as_ref() {
            f.build_quads(tree);
        }
    }
}

#[cfg(test)]
mod transition_tests {
    use super::*;

    #[test]
    fn main_menu_fades_and_slides_together_for_400_ms() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut assets = Assets::load(std::path::Path::new(""));
        let out = Outbox::default();
        let logo = OsuLogo::new(&mut tree, &mut input, root, &mut assets, &out);
        let menu = MainMenuScreen::build(&mut tree, &mut input, root, logo, &mut assets, &out, ScreenConfig {
            menu: MenuConfig { grey_unavailable: false },
            has_dialog_overlay: false,
            hold_activation_delay: 200.0,
            idle_timeout: None,
            menu_tips: true,
        });
        let buttons = menu.0.parallax.root;
        let from = tree.node(buttons).position.x;
        menu.suspend(&mut tree, &mut Pending::default());
        tree.set_clock_time(ClockId(0), 200.0);
        tree.update();
        assert!((tree.node(menu.node()).alpha - std::f32::consts::FRAC_1_SQRT_2).abs() < 1e-6);
        let halfway_x = from + (-800.0 - from) * (1.0 - std::f32::consts::FRAC_1_SQRT_2);
        assert!((tree.node(buttons).position.x - halfway_x).abs() < 1e-4);
        tree.set_clock_time(ClockId(0), 400.0);
        tree.update();
        assert_eq!(tree.node(menu.node()).alpha, 0.0);
        assert_eq!(tree.node(buttons).position.x, -800.0);
    }

    /// lazer: `MenuTipDisplay.LoadComplete` binds `OsuSetting.MenuTips` with `BindValueChanged(_ => ShowNextTip(), true)`: off fades the
    /// panel out over 100 ms (`OutQuint`), on again shows the next tip (fade out at once, in after 600 ms over 800 ms).
    #[test]
    fn menu_tips_toggle_fades_the_panel_out_and_back_in() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut assets = Assets::load(std::path::Path::new(""));
        let out = Outbox::default();
        let logo = OsuLogo::new(&mut tree, &mut input, root, &mut assets, &out);
        let menu = MainMenuScreen::build(&mut tree, &mut input, root, logo, &mut assets, &out, ScreenConfig {
            menu: MenuConfig { grey_unavailable: false },
            has_dialog_overlay: false,
            hold_activation_delay: 200.0,
            idle_timeout: None,
            menu_tips: true,
        });
        let tips = menu.tips().node();
        let step = |tree: &mut Tree, t: f64| {
            tree.set_clock_time(ClockId(0), t);
            tree.update();
            tree.node(tips).alpha
        };
        // the first tip has faded in by 600 + 800 ms
        assert_eq!(step(&mut tree, 1400.0), 1.0, "tip shown");
        // off: `FadeOut(100, OutQuint)`: halfway (50 ms, `OutQuint` = 1 - (1-t)^5) and gone at 100 ms
        menu.set_menu_tips(&mut tree, false);
        let mid = step(&mut tree, 1450.0);
        assert!((mid - (2.0f32).powi(-5)).abs() < 1e-6, "half faded: {mid}");
        assert_eq!(step(&mut tree, 1500.0), 0.0, "tip hidden");
        // resuming while off cycles nothing (`ShowNextTip` fades out again; no fade-in is scheduled)
        menu.tips().show_next_tip(&mut tree);
        assert_eq!(step(&mut tree, 3000.0), 0.0, "still hidden after ShowNextTip while off");
        // on again: the next tip is hidden at once (scale 0.9) and faded in by 600 + 800 ms
        menu.set_menu_tips(&mut tree, true);
        assert_eq!(tree.node(tips).alpha, 0.0);
        assert_eq!(tree.node(tips).scale, v2(0.9, 0.9));
        assert_eq!(step(&mut tree, 4400.0), 1.0, "next tip shown");
    }

    #[test]
    fn fountain_sounds_skip_when_window_is_inactive() {
        let mut tree = Tree::new();
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, v2(1366.0, 768.0));
        let mut assets = Assets::load(std::path::Path::new(""));
        let out = Outbox::default();
        let logo = OsuLogo::new(&mut tree, &mut input, root, &mut assets, &out);
        let menu = MainMenuScreen::build(&mut tree, &mut input, root, logo, &mut assets, &out, ScreenConfig {
            menu: MenuConfig { grey_unavailable: false },
            has_dialog_overlay: false,
            hold_activation_delay: 200.0,
            idle_timeout: None,
            menu_tips: true,
        });
        let tex = Texture::from_rgba("t", "resources", vec![255; 4 * 4], 2, 2, 2.0).expect("texture");
        *menu.0.fountains.borrow_mut() = Some(KiaiFountains::add(&mut tree, menu.node(), FountainKind::Menu, tex));

        let mut src = BeatSource {
            clock_running: true,
            effect_points: Some(vec![crate::main_menu::beat::EffectPoint { time: 1000.0, kiai: true }]),
            clock_time: 1000.0,
            ..Default::default()
        };

        menu.set_window_active(false);
        menu.update(&mut tree, &src, &mut Pending::default(), None, 1000.0, 16.0);
        assert!(menu.0.fountains.borrow().as_ref().unwrap().is_shooting(), "fountains still shoot visually in background");
        assert!(
            !menu.take_events().iter().any(|e| matches!(e, MainMenuEvent::Fountain(_))),
            "no fountain SFX while window is inactive"
        );

        // leave kiai and re-enter with active window: SFX play
        src.effect_points = Some(vec![
            crate::main_menu::beat::EffectPoint { time: 1000.0, kiai: true },
            crate::main_menu::beat::EffectPoint { time: 2000.0, kiai: false },
            crate::main_menu::beat::EffectPoint { time: 3000.0, kiai: true },
        ]);
        src.clock_time = 2000.0;
        menu.update(&mut tree, &src, &mut Pending::default(), None, 2000.0, 16.0);
        let _ = menu.take_events();

        menu.set_window_active(true);
        src.clock_time = 3000.0;
        menu.update(&mut tree, &src, &mut Pending::default(), None, 3000.0, 16.0);
        assert!(
            menu.take_events().iter().any(|e| matches!(e, MainMenuEvent::Fountain(crate::star_fountain::FountainSound::Shoot))),
            "fountain SFX play when window is active"
        );
    }
}
