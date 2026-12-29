//! osu-rs's local profile page (`osu_lazer::profile_overlay`, lazer's `UserProfileOverlay` fed with this PC's plays) over whatever screen is up.
//! The toolbar's user button, where lazer opens its login popover, opens and closes it (osu-rs: opens the local profile, lazer opens the login
//! popover; settled in `docs/DECISIONS.md`).
//!
//! Like the beatmap listing (`lazer_listing.rs`) it has its own tree and input manager above the screens; the window's events reach it first
//! while it is open ([`route`]), so nothing under it hears a click, a wheel turn or a key. The data comes from [`crate::profile`]: opening asks
//! for a fresh pass (`profile::request`, off the window thread) and shows lazer's loading state; every frame while it shows, a newer cached
//! profile is mapped to a `ProfileData` once ([`profile_data`]) and handed over. The tree also holds lazer's `OsuTooltipContainer` over the
//! page, which the graphs' hover readouts need.
//!
//! The player's name is "osu-rs", the name every saved play and replay of this program carries (`lazer_flow::results_score_in_mode`).
//! A play whose map is no longer in the library shows what its score record holds (the "Artist - Title [Difficulty]" line split back into its parts).
//!
//! A click on a score row jumps to that play's map in song select ([`take_jump`], applied by the menu screen); a map the library no longer
//! has keeps the page open and posts a toast.

use crate::profile::{self, Profile};
use crate::scores::PlaySource;
use osu_lazer::profile_overlay::{ProfileData, ProfileEvent, ProfileOverlay, ProfileScoreRow, ProfileSectionKind};
use osu_lazer::results::textures::ResultsTextures;
use osu_lazer::song_select::host::{set_scaling, HostSample, ScaledHost};
use osu_lazer::tooltip::OsuTooltipContainer;
use osu_library::{DifficultyRef, Library, SetId};
use osu_render::{FontStore, Scene};
use osu_ui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Instant;
use winit::event::{ElementState, WindowEvent};
use winit::keyboard::{KeyCode, ModifiersState, PhysicalKey};

/// The name on the page: the one this program's own plays and replays carry.
pub const PLAYER_NAME: &str = "osu-rs";

thread_local! {
    /// The map a row click asked for, until the menu screen takes it ([`take_jump`]).
    static JUMP: std::cell::Cell<Option<DifficultyRef>> = const { std::cell::Cell::new(None) };
}

/// The map a row click on the page asked song select to show (taken once by the menu screen's frame).
pub fn take_jump() -> Option<DifficultyRef> {
    JUMP.with(std::cell::Cell::take)
}

/// The library difficulty with this md5 (any letter case).
pub fn find_by_md5(lib: &Library, md5: &str) -> Option<DifficultyRef> {
    lib.sets().iter().enumerate().find_map(|(si, set)| {
        let di = set.difficulties.iter().position(|d| d.md5.as_ref().is_some_and(|m| m.with_str(|m| m.eq_ignore_ascii_case(md5))))?;
        Some(DifficultyRef { set: SetId(si), index: di })
    })
}

/// A map's names as a score row shows them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MapNames {
    pub title: String,
    pub artist: String,
    pub difficulty: String,
}

/// What a play's record holds when the library no longer has its map: "Artist - Title [Difficulty]" split back into its parts.
/// A line without " - " keeps everything as the title.
pub fn names_from_record(title_line: &str, difficulty: &str) -> MapNames {
    let suffix = format!(" [{difficulty}]");
    let line = title_line.strip_suffix(&suffix).unwrap_or(title_line);
    match line.split_once(" - ") {
        Some((artist, title)) => MapNames { title: title.to_string(), artist: artist.to_string(), difficulty: difficulty.to_string() },
        None => MapNames { title: line.to_string(), artist: String::new(), difficulty: difficulty.to_string() },
    }
}

/// The library's difficulties by lowercase md5, with the names a row shows (the unicode ones when `unicode`).
pub fn names_by_md5(lib: &Library, unicode: bool) -> HashMap<String, MapNames> {
    let mut out = HashMap::new();
    for set in lib.sets() {
        let (title, artist) = if unicode {
            (if set.title_unicode.is_empty() { &set.title } else { &set.title_unicode }, if set.artist_unicode.is_empty() { &set.artist } else { &set.artist_unicode })
        } else {
            (&set.title, &set.artist)
        };
        for d in set.difficulties.iter() {
            let Some(md5) = d.md5.as_ref() else { continue };
            out.entry(md5.with_str(str::to_ascii_lowercase)).or_insert_with(|| MapNames { title: title.to_string(), artist: artist.to_string(), difficulty: d.name.to_string() });
        }
    }
    out
}

/// Maps the app's profile to what the overlay draws. `names` finds a map's names by the play's md5 (lowercase); a play it does not know shows
/// what its record holds.
pub fn profile_data(p: &Profile, name: &str, names: &dyn Fn(&str) -> Option<MapNames>) -> ProfileData {
    let row = |rec: &crate::scores::ScoreRecord, source: PlaySource, pp: Option<f64>, weight: Option<f64>, passed: bool| {
        let n = names(&rec.md5.to_ascii_lowercase()).unwrap_or_else(|| names_from_record(&rec.title, &rec.difficulty));
        ProfileScoreRow {
            title: n.title,
            artist: n.artist,
            difficulty: n.difficulty,
            date_ms: rec.date_ms,
            rank: crate::lazer_flow::rank_of(&rec.rank),
            mods: crate::lazer_flow::acronyms(&rec.mods, false),
            accuracy: rec.accuracy,
            pp,
            weight,
            source_label: source.label().to_string(),
            passed,
        }
    };
    ProfileData {
        name: name.to_string(),
        total_pp: p.total_pp,
        accuracy: p.accuracy,
        play_count: p.play_count as u64,
        maps_played: p.maps_played as u64,
        best: p.best_performance.iter().map(|b| row(&b.record, b.source, Some(b.pp), Some(b.weight), true)).collect(),
        recent: p.recent.iter().map(|r| row(&r.record, r.source, r.pp, None, r.record.passed)).collect(),
        pp_over_time: p.pp_over_time.iter().map(|m| (m.end_ms, m.total_pp)).collect(),
        plays_per_month: p.plays_per_month.iter().map(|m| (m.year, m.month, m.plays)).collect(),
        // lazer knows the count before the rows arrive (from the user); ours arrive with the rows
        best_total: None,
        // the header's other figures from the local plays; online-only values stay at lazers no-data defaults
        ranked_score: p.ranked_score,
        total_score: p.total_score,
        total_hits: p.total_hits,
        max_combo: p.max_combo,
        play_time_seconds: p.play_time_seconds,
        grade_counts: p.grade_counts,
        join_date_ms: p.first_play_ms,
        ..Default::default()
    }
}

pub struct LazerProfile {
    tree: Tree,
    input: InputManager,
    overlay: ProfileOverlay,
    /// lazer's `OsuTooltipContainer` over the page (the graphs' hover readouts show in it)
    tooltips: OsuTooltipContainer,
    emitter: Emitter,
    content: NodeId,
    size: Vec2,
    started: Instant,
    last_ms: Option<f64>,
    first: bool,
    inputs: Vec<Input>,
    samples: Rc<RefCell<Vec<HostSample>>>,
    bank: crate::lazer_select::SampleBank,
    /// the library the rows' names come from (the one the menu showed when the page opened)
    lib: Option<Arc<Library>>,
    /// the profile on the page now (`None` while the loading state shows)
    shown: Option<Arc<Profile>>,
}

impl LazerProfile {
    pub fn new(fonts: FontStore, assets: &Path, size: [f32; 2]) -> LazerProfile {
        let size = v2(size[0], size[1]);
        let ScaledHost { mut tree, mut input, content, samples } = ScaledHost::new(fonts, size);
        let overlay = ProfileOverlay::new(&mut tree, &mut input, content, ResultsTextures::load(assets));
        // lazer: OsuGameBase wraps the game in an `OsuTooltipContainer`; it is added after the overlay, so its tooltip is over the page
        let tooltips = OsuTooltipContainer::new(&mut tree, content, None);
        LazerProfile {
            tree,
            input,
            overlay,
            tooltips,
            emitter: Emitter::new(),
            content,
            size,
            started: Instant::now(),
            last_ms: None,
            first: true,
            inputs: Vec::new(),
            samples,
            bank: crate::lazer_select::SampleBank::new(Some(assets.to_path_buf())),
            lib: None,
            shown: None,
        }
    }

    pub fn is_open(&self) -> bool {
        self.overlay.is_shown()
    }

    fn visible(&self) -> bool {
        self.overlay.is_visible(&self.tree)
    }

    /// Opens the page in lazer's loading state and asks for a fresh pass; the data lands in a later frame.
    pub fn open(&mut self, lib: Option<Arc<Library>>) {
        if self.is_open() {
            return;
        }
        self.lib = lib;
        profile::request();
        self.shown = None;
        self.overlay.set_data(&mut self.tree, &mut self.input, None);
        self.overlay.show(&mut self.tree);
    }

    pub fn close(&mut self) {
        self.overlay.hide(&mut self.tree);
    }

    fn resize(&mut self, w: f32, h: f32) {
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
        self.started.elapsed().as_secs_f64() * 1000.0
    }

    /// Hands the overlay `cached` when it is a profile the page does not show yet (once per new profile, never every frame).
    fn feed(&mut self, cached: Option<Arc<Profile>>) {
        let Some(p) = cached else { return };
        if self.shown.as_ref().is_some_and(|s| Arc::ptr_eq(s, &p)) {
            return;
        }
        // a pass that found nothing new publishes an equal profile: the rows stay as they are (and as scrolled)
        if self.shown.as_ref().is_some_and(|s| **s == *p) {
            self.shown = Some(p);
            return;
        }
        let unicode = crate::settings::show_unicode();
        let index = self.lib.as_ref().map(|l| names_by_md5(l, unicode));
        let data = profile_data(&p, PLAYER_NAME, &|md5| index.as_ref().and_then(|i| i.get(md5).cloned()));
        self.overlay.set_data(&mut self.tree, &mut self.input, Some(data));
        self.shown = Some(p);
    }

    /// One frame at the wall clock.
    pub fn frame(&mut self) {
        let t = self.now();
        let dt = self.last_ms.map_or(0.0, |l| (t - l).max(0.0));
        self.last_ms = Some(t);
        self.tree.set_clock_time(ClockId(0), t);
        // lazer: `overlayOffsetContainer.Padding.Top = toolbarOffset`: the overlay sits below the toolbar
        let inset = osu_lazer::screen_fx::layout().top_inset;
        osu_lazer::ui_scale::refresh(&mut self.tree, self.content);
        self.tree.set_padding(self.content, MarginPadding { left: 0.0, top: inset, right: 0.0, bottom: 0.0 });
        if self.first {
            self.first = false;
            self.tree.update();
        }
        if self.is_open() {
            self.feed(profile::cached());
        }
        let inputs = std::mem::take(&mut self.inputs);
        self.input.update(&mut self.tree, t, &inputs);
        self.overlay.update(&mut self.tree, &mut self.input, t);
        self.tooltips.update(&mut self.tree, &self.input, t);
        self.tree.update();
        self.overlay.update_after_children(&mut self.tree, dt);
        self.tree.update();
        for e in self.overlay.take_events() {
            match e {
                // the overlay hid itself (the close button or Back)
                ProfileEvent::Close => {}
                // osu-rs: jumps to the map in song select, lazer opens the online beatmap page
                ProfileEvent::RowClicked { section, index } => self.jump_to_row(section, index),
            }
        }
    }

    /// A click on a row: the page closes and song select shows the play's map; with the map gone from the library the page stays and a toast says so.
    fn jump_to_row(&mut self, section: ProfileSectionKind, index: usize) {
        let Some(p) = self.shown.as_ref() else { return };
        let md5 = match section {
            ProfileSectionKind::Ranks => p.best_performance.get(index).map(|b| b.record.md5.as_str()),
            ProfileSectionKind::Recent => p.recent.get(index).map(|r| r.record.md5.as_str()),
            ProfileSectionKind::Historical => None,
        };
        let Some(md5) = md5 else { return };
        match self.lib.as_ref().and_then(|l| find_by_md5(l, md5)) {
            Some(d) => {
                JUMP.with(|j| j.set(Some(d)));
                self.close();
            }
            None => {
                crate::updater::post_simple("This beatmap is not in your library", None, [self.size.x, self.size.y]);
            }
        }
    }

    fn draw(&mut self, scene: &mut Scene) {
        scene.set_window_space(true);
        self.emitter.emit(&self.tree, scene, EmitOptions::default());
        scene.set_window_space(false);
    }

    fn play_samples(&mut self, engine: &osu_audio::AudioEngine) {
        let pending = std::mem::take(&mut *self.samples.borrow_mut());
        for s in &pending {
            self.bank.play(engine, s);
        }
    }

    fn key_down(&mut self, code: KeyCode) {
        // lazer: `OsuFocusedOverlayContainer.OnPressed(Back)` hides
        if code == KeyCode::Escape {
            self.close();
        }
    }
}

// ---- the hub's copy and the window's events ----

/// Whether the page is up and taking input.
pub fn is_open() -> bool {
    crate::hub::with(|h| h.lazer_profile.as_ref().is_some_and(LazerProfile::is_open))
}

fn ensure(size: [f32; 2]) -> bool {
    if crate::hub::with(|h| h.lazer_profile.is_some()) {
        return true;
    }
    let Some(assets) = crate::skin::asset_dir() else {
        crate::diag_warn!("profile page unavailable: no .assets/lazer folder");
        return false;
    };
    let fonts = match crate::lazer_select::read_fonts(&assets) {
        Ok(f) => f,
        Err(e) => {
            crate::diag_warn!("profile page unavailable: {e}");
            return false;
        }
    };
    let built = LazerProfile::new(fonts, &assets, size);
    crate::hub::with(|h| h.lazer_profile = Some(built));
    true
}

/// The toolbar's user button: opens the page, or closes it when it is up. `lib` is the library the rows' names come from. False: not available.
pub fn toggle(window: [f32; 2], lib: Option<Arc<Library>>) -> bool {
    if !ensure(window) {
        return false;
    }
    // the beatmap listing is a fullscreen overlay too: opening the page closes it (lazer's overlays close each other)
    if !is_open() {
        crate::lazer_listing::close();
    }
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_profile.as_mut() {
            l.resize(window[0], window[1]);
            if l.is_open() {
                l.close();
            } else {
                l.open(lib);
            }
        }
    });
    true
}

pub fn close() {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_profile.as_mut() {
            l.close();
        }
    });
}

/// Draws the page on top of `scene` (a frame costs nothing while it is closed and gone).
pub fn paint(scene: &mut Scene, window: (u32, u32)) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_profile.as_mut().filter(|l| l.visible()) {
            l.resize(window.0 as f32, window.1 as f32);
            l.frame();
            l.draw(scene);
        }
    });
}

pub fn play_samples(engine: &osu_audio::AudioEngine) {
    crate::hub::with(|h| {
        if let Some(l) = h.lazer_profile.as_mut() {
            l.play_samples(engine);
        }
    });
}

/// The window's events while the page is open: it takes every pointer and key event (Ctrl+O, Ctrl+F11 and Ctrl+B excepted), so nothing under
/// it hears them. Returns true when the event is used up.
pub fn route(event: &WindowEvent, mods: ModifiersState) -> bool {
    if !is_open() {
        return false;
    }
    crate::hub::with(|h| {
        let Some(l) = h.lazer_profile.as_mut() else { return false };
        match event {
            WindowEvent::CursorMoved { position, .. } => {
                let p = [position.x as f32, position.y as f32];
                h.pointer = p;
                l.inputs.push(Input::MouseMove(v2(p[0], p[1])));
                true
            }
            WindowEvent::CursorLeft { .. } => {
                l.inputs.push(Input::CursorLeft);
                // not used up: the screen under the page hears the cursor leave too, so its hover does not come back stale on close
                false
            }
            WindowEvent::MouseInput { state, button, .. } => {
                if let Some(b) = crate::input_modes::ui_button(*button) {
                    l.inputs.push(Input::MouseButton(b, *state == ElementState::Pressed));
                }
                true
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let (delta, precise) = crate::scroll_input::from_winit(delta);
                l.inputs.push(Input::Scroll { delta, precise });
                true
            }
            WindowEvent::Ime(_) => true,
            WindowEvent::KeyboardInput { event: ke, .. } => {
                let PhysicalKey::Code(code) = ke.physical_key else { return true };
                key(l, code, ke.state == ElementState::Pressed, mods)
            }
            _ => false,
        }
    })
}

/// A key while the page is up: Back (Escape) closes it, the global keys (Ctrl+O, Ctrl+F11, Ctrl+B) go on to the window owner, every other key is used up.
fn key(l: &mut LazerProfile, code: KeyCode, pressed: bool, mods: ModifiersState) -> bool {
    if mods.control_key() && matches!(code, KeyCode::KeyO | KeyCode::F11 | KeyCode::KeyB) {
        return false;
    }
    if pressed {
        l.key_down(code);
    }
    true
}

/// A key press as the window delivers it (see [`route`]); true when the page used it up.
#[doc(hidden)]
pub fn key_pressed(code: KeyCode, mods: ModifiersState) -> bool {
    if !is_open() {
        return false;
    }
    crate::hub::with(|h| h.lazer_profile.as_mut().is_some_and(|l| key(l, code, true, mods)))
}

// ---- test hooks (integration tests drive the page through the hub; they need a place to look) ----

/// The profile the page shows now, if it has data (`None` while it loads or is not built).
#[doc(hidden)]
pub fn shown_profile() -> Option<Arc<Profile>> {
    crate::hub::with(|h| h.lazer_profile.as_ref().and_then(|l| l.shown.clone()))
}

/// The data the overlay draws now.
#[doc(hidden)]
pub fn shown_data() -> Option<ProfileData> {
    crate::hub::with(|h| h.lazer_profile.as_ref().and_then(|l| l.overlay.data().cloned()))
}

/// The centre of the pp graph in window pixels.
#[doc(hidden)]
pub fn pp_graph_centre() -> Option<[f32; 2]> {
    crate::hub::with(|h| {
        let l = h.lazer_profile.as_ref()?;
        let q = l.tree.screen_space_draw_quad(l.overlay.pp_graph_area());
        Some([(q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0])
    })
}

/// Whether a tooltip is shown over the page now.
#[doc(hidden)]
pub fn tooltip_target_shown() -> bool {
    crate::hub::with(|h| h.lazer_profile.as_ref().is_some_and(|l| l.tooltips.displayed().is_some()))
}

/// The pp graph's hover readout, as the overlay's model has it for the point under the pointer.
#[doc(hidden)]
pub fn pp_graph_readout() -> Option<osu_lazer::profile_overlay::UserGraphTooltipContent> {
    crate::hub::with(|h| h.lazer_profile.as_ref().and_then(|l| l.overlay.pp_graph_tooltip_content()))
}

/// The centre of a play row in window pixels (it may be scrolled out of view).
#[doc(hidden)]
pub fn row_centre(section: ProfileSectionKind, index: usize) -> Option<[f32; 2]> {
    crate::hub::with(|h| {
        let l = h.lazer_profile.as_ref()?;
        let q = l.tree.screen_space_draw_quad(l.overlay.row_node(section, index)?);
        Some([(q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0])
    })
}

/// The centre of the page's `n`th section tab in window pixels (0 best, 1 historical, 2 recent: a click scrolls that section into view).
#[doc(hidden)]
pub fn tab_centre(n: usize) -> Option<[f32; 2]> {
    crate::hub::with(|h| {
        let l = h.lazer_profile.as_ref()?;
        let mut stack = vec![l.tree.root()];
        let mut tabs = Vec::new();
        while let Some(id) = stack.pop() {
            let nd = l.tree.node(id);
            if nd.type_name == Some("ProfileSectionTabItem") {
                tabs.push(id);
            }
            stack.extend(nd.children.iter().rev().copied());
        }
        let q = l.tree.screen_space_draw_quad(*tabs.get(n)?);
        Some([(q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0])
    })
}

/// The close button's centre in window pixels.
#[doc(hidden)]
pub fn close_button_centre() -> Option<[f32; 2]> {
    crate::hub::with(|h| {
        let l = h.lazer_profile.as_ref()?;
        let q = l.tree.screen_space_draw_quad(l.overlay.close_node());
        Some([(q.tl.x + q.br.x) / 2.0, (q.tl.y + q.br.y) / 2.0])
    })
}

/// A made-up profile for tests and pictures (nothing of the player's): three best plays, two recent ones (one failed), two months.
#[doc(hidden)]
pub fn demo_profile(total_pp: f64) -> Profile {
    use crate::profile::{BestPerformance, MonthPlays, MonthPoint, RecentPlay};
    use crate::scores::{ScoreRecord, SpinnerCounts};
    // 2024-01-15 and 2024-02-10 (UTC)
    const JAN: i64 = 1_705_276_800_000;
    const FEB: i64 = 1_707_523_200_000;
    let rec = |md5: &str, title: &str, difficulty: &str, date_ms: i64, passed: bool| ScoreRecord {
        md5: md5.into(),
        set_id: None,
        title: title.into(),
        difficulty: difficulty.into(),
        date_ms,
        score: 900_000,
        accuracy: 0.97,
        max_combo: 300,
        great: 200,
        ok: 10,
        meh: 1,
        miss: 0,
        tick_hit: 0,
        tick_miss: 0,
        tail_hit: 0,
        tail_miss: 0,
        max_basic: 211,
        max_tick: 0,
        max_tail: 0,
        mods: vec!["HD".into(), "DT".into()],
        mod_specs: Vec::new(),
        rate: 1.5,
        offset_fixed_ms: 0.0,
        offset_beatmap_ms: 0.0,
        offset_extra_ms: 0.0,
        passed,
        rank: if passed { "SH".into() } else { "F".into() },
        unstable_rate: None,
        hit_errors: Vec::new(),
        hit_results: Vec::new(),
        spinner: SpinnerCounts::default(),
    };
    let best = |i: usize, md5: &str, title: &str, diff: &str, pp: f64, source: PlaySource| BestPerformance {
        record: rec(md5, title, diff, JAN, true),
        source,
        pp,
        weight: 0.95f64.powi(i as i32),
        weighted_pp: pp * 0.95f64.powi(i as i32),
    };
    Profile {
        total_pp,
        accuracy: 0.9712,
        play_count: 41,
        maps_played: 12,
        best_performance: vec![
            best(0, "aaaa", "Camellia - Ghoul [Extreme]", "Extreme", 412.0, PlaySource::Own),
            best(1, "bbbb", "Artist - Gone [Easy]", "Easy", 120.5, PlaySource::Lazer),
            best(2, "cccc", "no dash here", "Normal", 88.0, PlaySource::Stable),
        ],
        pp_over_time: vec![MonthPoint { year: 2024, month: 1, end_ms: FEB - 1, total_pp: 300.0 }, MonthPoint { year: 2024, month: 2, end_ms: FEB + 2_000_000_000, total_pp }],
        plays_per_month: vec![MonthPlays { year: 2024, month: 1, plays: 30 }, MonthPlays { year: 2024, month: 2, plays: 11 }],
        recent: vec![
            RecentPlay { record: rec("aaaa", "Camellia - Ghoul [Extreme]", "Extreme", FEB, true), source: PlaySource::Own, pp: Some(412.0) },
            RecentPlay { record: rec("dddd", "Gone Artist - Gone Title [Hard]", "Hard", JAN, false), source: PlaySource::Lazer, pp: None },
        ],
        ranked_score: 2_700_000,
        total_score: 3_600_000,
        total_hits: 844,
        max_combo: 300,
        grade_counts: [1, 0, 2, 0, 0],
        play_time_seconds: 180,
        first_play_ms: Some(JAN),
    }
}

/// `OSU_RS_PROFILE_PAGE=1` for the offscreen main-menu picture: the toolbar and the profile page open with [`demo_profile`], waited for at
/// the wall clock (their animations run on it), drawn into `scene`. `render` takes each warm-up frame.
#[doc(hidden)]
pub fn demo_page(scene: &mut Scene, window: (u32, u32), render: &mut dyn FnMut(&Scene)) {
    let size = [window.0 as f32, window.1 as f32];
    crate::lazer_toolbar::set_wanted(true, false, size);
    if !toggle(size, None) {
        return;
    }
    profile::publish(demo_profile(620.5));
    // the pointer rests over the page, off the toolbar (an offscreen window's pointer starts at 0,0: over the settings button's tooltip)
    let rest = WindowEvent::CursorMoved { device_id: winit::event::DeviceId::dummy(), position: winit::dpi::PhysicalPosition::new(f64::from(window.0) * 0.5, f64::from(window.1) * 0.8) };
    crate::hub::with(|h| h.pointer = [window.0 as f32 * 0.5, window.1 as f32 * 0.8]);
    crate::lazer_toolbar::route(&rest);
    route(&rest, ModifiersState::empty());
    for _ in 0..170 {
        let mut s = Scene::new();
        paint(&mut s, window);
        crate::lazer_toolbar::paint(&mut s, window);
        // every frame goes to the renderer, as in the window: the graph's path meshes are sent to it once and the emitter then leaves them out
        render(&s);
        std::thread::sleep(std::time::Duration::from_millis(16));
    }
    paint(scene, window);
    crate::lazer_toolbar::paint(scene, window);
}
