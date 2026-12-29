//! lazer's replay overlay (`ReplayOverlay`: the scrolling "Watching ..." message, the settings drawer with the playback group) over a
//! watched play (Auto mod and `.osr` replays), under Presentation=Lazer.
//!
//! Like `lazer_play`, the overlay has a tree of its own (lazer's `ScalingContainer` around it) drawn after the play's frame in window space,
//! and fed the window's pointer. The play's clock stays the app's: the overlay's buttons come back as [`ReplayOverlayEvent`]s that the
//! app turns into its seek, pause and user playback-speed calls (the playback speed is Frequency on top of the mods' speed).
//!
//! lazer: osu.Game/Screens/Play/ReplayPlayer.cs (`load`), HUD/ReplayOverlay.cs (ported in `osu_lazer::replay_overlay`)

use osu_lazer::replay_overlay::{ReplayGlyphs, ReplayMessage, ReplayOverlay, ReplayOverlayEvent};
use osu_lazer::song_select::host::{scaling_content, set_scaling};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::path::Path;
use std::time::Instant;

pub struct ReplayMenus {
    tree: Tree,
    cursor: crate::menu_cursor::Sprite,
    pointer_state: ReplayPointer,
    input: InputManager,
    emitter: Emitter,
    content: NodeId,
    size: Vec2,
    started: Instant,
    overlay: ReplayOverlay,
    inputs: Vec<Input>,
}

// lazer: MenuCursorContainer.cs MouseInputDetector.Handle, getCursorVisibility, PopIn and PopOut.
// The spectator's pointer is independent of the recorded play's cursor and the song clock.
#[derive(Default)]
struct ReplayPointer {
    mouse: bool,
    last_input: f64,
    visible: bool,
    changed: f64,
    from: (f32, f32),
}

impl ReplayPointer {
    fn sample(&self, now: f64) -> (f32, f32) {
        let elapsed = (now - self.changed).max(0.0);
        let (alpha, scale, duration, easing) = if self.visible {
            (1.0, 1.0, 400.0, Easing::OutQuint)
        } else {
            (0.0, 0.6, 250.0, Easing::In)
        };
        let a = Easing::OutQuint.apply((elapsed / 250.0).min(1.0)) as f32;
        let s = easing.apply((elapsed / duration).min(1.0)) as f32;
        (self.from.0 + (alpha - self.from.0) * a, self.from.1 + (scale - self.from.1) * s)
    }

    fn update(&mut self, now: f64, focused: bool) -> (f32, f32) {
        // lazer: OsuGame.cs GameIdleTracker(6000), IdleTracker.Update
        let visible = !focused || (self.mouse && now - self.last_input <= 6000.0);
        let current = self.sample(now);
        if visible != self.visible {
            self.from = current;
            self.changed = now;
            self.visible = visible;
        }
        current
    }
}

pub(crate) fn replay_message(auto: bool, replay: Option<&crate::offscreen::Replay>, m: &osu_core::Metadata, now: i64) -> Option<ReplayMessage> {
    let who_when = if auto {
        Some(("Autoplay".to_string(), now))
    } else {
        replay.and_then(|r| r.recording.as_ref()).map(|(name, date, _)| (name.clone(), *date))
    };
    who_when.map(|(username, date_ms)| {
        let date = crate::lazer_flow::local_date(date_ms)
            .map(|d| osu_lazer::replay_overlay::played_on_text(d.year, d.month, d.day, d.hour, d.minute, crate::settings::prefer_24_hour()))
            .unwrap_or_default();
        // lazer: ReplayPlayer.cs ReplayPlayer.load calls BeatmapInfoExtensions.GetDisplayTitleRomanisable.
        let unicode = crate::settings::show_unicode();
        let artist = if unicode && !m.artist_unicode.is_empty() { &m.artist_unicode } else { &m.artist };
        let title = if unicode && !m.title_unicode.is_empty() { &m.title_unicode } else { &m.title };
        let title = osu_lazer::dialog::beatmap_display_title(artist, title, &m.creator, &m.version);
        ReplayMessage { username, title, date }
    })
}

impl ReplayMenus {
    pub(crate) fn load((w, h): (u32, u32), message: &ReplayMessage) -> Result<Self, String> {
        let dir = crate::skin::asset_dir().ok_or("missing replay overlay assets")?;
        let fonts = crate::lazer_select::read_fonts(&dir)?;
        Ok(Self::new(fonts, &dir, [w as f32, h as f32], message, crate::settings::replay_overlay()))
    }

    pub(crate) fn capture(replay: Option<&crate::offscreen::Replay>, map: &osu_core::Metadata, size: (u32, u32), rate: f64) -> Result<Option<Self>, String> {
        let Some(r) = replay.filter(|_| crate::lazer_select::wanted()) else { return Ok(None) };
        // UiTreeCommand.FIXED_DATE for the oracle's synthetic score. Recorded scores keep their own date.
        let msg = replay_message(r.recording.is_none(), Some(r), map, 1_796_385_600_000).expect("recorded or synthetic score");
        let mut menus = Self::load(size, &msg)?;
        menus.sync(rate, false);
        menus.frame_at(0.0, None);
        Ok(Some(menus))
    }

    /// Scroll through gaps between snapshots too. Lazer resets an offscreen message on the next update.
    pub(crate) fn capture_at(&mut self, elapsed: f64, hud_bottom: Option<f32>) {
        const STEP: f64 = 1000.0 / 60.0;
        let mut at = self.tree.clock_time(ClockId(0));
        while at + STEP < elapsed {
            at += STEP;
            self.frame_at(at, hud_bottom);
        }
        self.frame_at(elapsed, hud_bottom);
    }

    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2], message: &ReplayMessage, settings_overlay: bool) -> ReplayMenus {
        let size = v2(size[0], size[1]);
        let mut tree = Tree::new();
        tree.set_fonts(fonts);
        let mut input = InputManager::new();
        let root = tree.root();
        tree.set_size(root, size);
        let content = scaling_content(&mut tree, root);
        let glyphs = ReplayGlyphs::load(assets);
        let overlay = ReplayOverlay::new(&mut tree, &mut input, content, &glyphs, message, settings_overlay);
        // lazer: the analysis bindables bind to OsuRulesetSetting.Replay* (the saved values)
        overlay.sync_analysis(crate::settings::replay_click_markers(), crate::settings::replay_frame_markers(), crate::settings::replay_cursor_path(), crate::settings::replay_hide_cursor(), crate::settings::replay_display_length() as f64);
        let texture = TextureStore::new(assets, "resources", 2.0).get("Cursor/menu-cursor");
        let cursor = crate::menu_cursor::Sprite::new(&mut tree, content, texture);
        ReplayMenus { tree, cursor, pointer_state: ReplayPointer { from: (0.0, 0.6), ..Default::default() }, input, emitter: Emitter::new(), content, size, started: Instant::now(), overlay, inputs: Vec::new() }
    }

    /// The overlay's frame 0 (for the glyphs of its texts), and the pictures it holds, also those still faded out.
    pub(crate) fn draw_first(&mut self, scene: &mut Scene, rate: f64, hud_bottom: Option<f32>) -> Vec<osu_render::UiImage> {
        self.sync(rate, false);
        self.frame_at(0.0, hud_bottom);
        self.draw(scene, false);
        let sprites = (0..self.tree.slot_count() as u32).filter_map(|n| self.tree.node(osu_ui::NodeId(n)).sprite.as_ref());
        sprites.filter_map(|s| s.texture.as_ref()).map(|t| t.image()).collect()
    }

    /// An overlay loaded ahead starts now.
    pub(crate) fn begin(mut self, (w, h): (u32, u32)) -> Self {
        self.resize(w as f32, h as f32);
        self.started = Instant::now();
        self
    }

    pub fn draws_menu_cursor(&self) -> bool {
        self.cursor.loaded(&self.tree)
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

    pub fn mouse_move(&mut self, x: f32, y: f32) {
        self.pointer_state.mouse = true;
        self.pointer_state.last_input = self.now();
        self.cursor.moved(&mut self.tree, v2(x, y));
        self.inputs.push(Input::MouseMove(v2(x, y)));
    }

    /// The cursor left the window: hover clears (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    pub fn mouse_leave(&mut self) {
        self.cursor.pointer = None;
        self.inputs.push(Input::CursorLeft);
    }

    pub fn mouse_button(&mut self, b: MouseButton, down: bool) {
        self.pointer_state.mouse |= down;
        self.pointer_state.last_input = self.now();
        self.cursor.button(&mut self.tree, down);
        self.inputs.push(Input::MouseButton(b, down));
    }

    /// Whether `p` (window pixels) is over the settings drawer or its cog button: a click
    /// there belongs to the drawer, not to anything under it (the overlay's own test).
    pub fn contains(&self, p: [f32; 2]) -> bool {
        self.overlay.contains(&self.tree, v2(p[0], p[1]))
    }

    pub(crate) fn key_activity(&mut self, pressed: bool, repeat: bool) {
        if pressed && !repeat {
            self.pointer_state.mouse = false;
        }
        self.pointer_state.last_input = self.now();
    }

    /// `GlobalAction.ToggleReplaySettings`: flips `OsuSetting.ReplaySettingsOverlay` itself, as lazer's `ReplayOverlay.OnPressed` does.
    pub fn toggle_settings(&mut self) {
        crate::settings::update(|s| s.replay_overlay = !s.replay_overlay);
    }

    /// `OsuSetting.ReplaySettingsOverlay` now; the overlay fades to it (`ReplayOverlay.updateVisibility`).
    pub fn set_settings_visible(&mut self, visible: bool) {
        self.overlay.config_visible.set(visible);
    }

    /// The analysis bindables' values (`ReplayAnalysisSettings`), for the host to persist.
    pub fn analysis_values(&self) -> (bool, bool, bool, bool, f64) {
        self.overlay.analysis_values()
    }

    /// The replay's user playback speed and pause state, as the playback group shows them.
    pub fn sync(&mut self, rate: f64, paused: bool) {
        self.overlay.set_rate(rate);
        self.overlay.set_paused(&mut self.tree, paused);
    }

    /// One frame at the wall clock; `hud_bottom` is the screen-space bottom of the HUD's `TopRightElements`.
    pub fn frame(&mut self, hud_bottom: Option<f32>) -> Vec<ReplayOverlayEvent> {
        self.frame_at(self.now(), hud_bottom)
    }

    fn frame_at(&mut self, t: f64, hud_bottom: Option<f32>) -> Vec<ReplayOverlayEvent> {
        self.frame_focused(t, hud_bottom, true)
    }

    pub(crate) fn frame_live(&mut self, hud_bottom: Option<f32>, focused: bool) -> Vec<ReplayOverlayEvent> {
        self.frame_focused(self.now(), hud_bottom, focused)
    }

    fn frame_focused(&mut self, t: f64, hud_bottom: Option<f32>, focused: bool) -> Vec<ReplayOverlayEvent> {
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        self.tree.set_clock_time(ClockId(0), t);
        self.input.update(&mut self.tree, t, &self.inputs);
        self.inputs.clear();
        self.overlay.update(&mut self.tree, &self.input, t, hud_bottom);
        let (alpha, scale) = self.pointer_state.update(t, focused);
        self.cursor.place_animated(&mut self.tree, t, alpha, scale);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree);
        self.tree.update();
        self.overlay.take_events()
    }

    // lazer: ReplayPlayer.cs ReplayPlayer.load / Player.cs Player.OnEntering. Only the replay
    // overlay inherits the player transform. The spectator pointer is a sibling outside it.
    pub(crate) fn player_transform(&mut self, player: crate::frame::PlayerTransform) {
        let overlay = self.overlay.root;
        let scale = v2(player.scale, player.scale);
        if self.tree.node(overlay).alpha != player.alpha || self.tree.node(overlay).scale != scale {
            self.tree.set_anchor(overlay, osu_ui::Anchor::CENTRE);
            self.tree.set_origin(overlay, osu_ui::Anchor::CENTRE);
            self.tree.set_scale(overlay, scale);
            self.tree.set_alpha(overlay, player.alpha);
            self.tree.refresh();
        }
    }

    /// Appends the overlay's drawing to `scene` in window pixels.
    /// A pause menu above the replay takes over the pointer.
    pub fn draw(&mut self, scene: &mut Scene, owns_pointer: bool) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
        if owns_pointer {
            crate::menu_cursor::submit(self.cursor.quad(&self.tree));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spectator_pointer_fades_after_idle_and_reverses_without_jumping() {
        let mut p = ReplayPointer { mouse: true, from: (0.0, 0.6), ..Default::default() };
        assert_eq!(p.update(0.0, true), (0.0, 0.6));
        assert_eq!(p.update(6000.0, true), (1.0, 1.0));
        assert_eq!(p.update(6001.0, true), (1.0, 1.0));
        let mid = p.update(6126.0, true);
        assert_eq!(mid, (0.03125, 0.9));
        p.last_input = 6126.0;
        assert_eq!(p.update(6126.0, true), mid);
        assert_eq!(p.update(6526.0, true), (1.0, 1.0));
        p.mouse = false;
        p.update(6600.0, true);
        assert_eq!(p.update(6850.0, true), (0.0, 0.6));
        p.update(6900.0, false);
        assert_eq!(p.update(7300.0, false), (1.0, 1.0));
    }

    #[test]
    fn synthetic_score_scrolls_the_map_title_on_the_capture_clock() {
        let map = osu_core::Metadata { artist: "Artist".into(), title: "Title".into(), creator: "Mapper".into(), version: "Hard".into(), ..Default::default() };
        let msg = replay_message(true, None, &map, 1_796_385_600_000).unwrap();
        assert_eq!(msg.title, "Artist - Title (Mapper) [Hard]");
        let mut m = ReplayMenus::new(FontStore::new(100.0), Path::new("no-such-assets"), [1366.0, 768.0], &msg, true);
        m.frame_at(0.0, None);
        m.capture_at(5600.0, None);
        assert_eq!(m.tree.clock_time(ClockId(0)), 5600.0);
    }

    fn message() -> ReplayMessage {
        ReplayMessage { username: "autoplay".into(), title: "Artist - Title [Insane]".into(), date: "7 December 2026 8:05 PM".into() }
    }

    /// The cursor leaving the window (winit `CursorLeft`) reaches the framework input: hover clears
    /// (framework: `UserInputManager.HandleHoverEvents` with `CursorInWindow` false).
    #[test]
    fn the_cursor_leaving_clears_hover() {
        let mut m = ReplayMenus::new(FontStore::new(100.0), Path::new("no-such-assets"), [1366.0, 768.0], &message(), true);
        m.frame(Some(60.0));
        m.mouse_move(100.0, 100.0);
        m.frame(Some(60.0));
        assert!(m.input.state.cursor_in_window, "the cursor is in the window after a move");
        m.mouse_leave();
        m.frame(Some(60.0));
        assert!(!m.input.state.cursor_in_window, "the cursor left the window");
        assert!(m.input.hovered().is_empty(), "nothing stays hovered after the cursor left: {:?}", m.input.hovered());
    }

    #[test]
    fn frames_without_assets_and_reports_no_events() {
        let mut m = ReplayMenus::new(FontStore::new(100.0), Path::new("no-such-assets"), [1366.0, 768.0], &message(), true);
        for _ in 0..5 {
            m.sync(1.0, false);
            assert!(m.frame(Some(60.0)).is_empty());
        }
        m.resize(1920.0, 1080.0);
        m.sync(0.5, true);
        assert!(m.frame(None).is_empty());
        let mut scene = Scene::new();
        m.draw(&mut scene, true);
    }

    #[test]
    fn a_click_on_the_pause_button_asks_for_a_pause() {
        let mut m = ReplayMenus::new(FontStore::new(100.0), Path::new("no-such-assets"), [1366.0, 768.0], &message(), true);
        for _ in 0..3 {
            m.frame(Some(60.0));
        }
        // the cog is at the right edge under the HUD; open the drawer by hovering it, then wait for the 500 ms slide
        let cog = (1366.0 - 20.0, 60.0 + 5.0 + 15.0);
        m.mouse_move(cog.0, cog.1);
        m.frame(Some(60.0));
        m.mouse_move(cog.0 + 1.0, cog.1);
        m.frame(Some(60.0));
        std::thread::sleep(std::time::Duration::from_millis(600));
        m.frame(Some(60.0));
        m.frame(Some(60.0));
        // without the glyph fonts the buttons still lay out: find the play button by scanning the drawer
        let mut asked = false;
        'scan: for y in (60..400).step_by(4) {
            for x in (1076..1366).step_by(4) {
                m.mouse_move(x as f32, y as f32);
                m.frame(Some(60.0));
                m.mouse_button(MouseButton::Left, true);
                m.frame(Some(60.0));
                m.mouse_button(MouseButton::Left, false);
                if m.frame(Some(60.0)).contains(&ReplayOverlayEvent::TogglePause) {
                    asked = true;
                    break 'scan;
                }
            }
        }
        assert!(asked, "no point of the drawer pressed the play / pause button");
    }
}
