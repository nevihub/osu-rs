//! lazer's song select (`osu_lazer::song_select`) in the menu window: the host side of its feed.
//!
//! Under Presentation=Lazer the menu window shows lazer's `SoloSongSelect`; Presentation=Stable keeps `osu-menu`'s list. The stable `Menu`
//! stays alive in both modes: it holds the practice options (speed, Easy, Hard Rock, Hidden, AR/CS/OD/HP) and draws the mods overlay,
//! which lazer's mod select (`ModSelectOverlay`) is not ported for.
//!
//! The pieces here: the library as `SetInfo`s ([`sets_of`]), the numbers of a beatmap file (`parse_header` and the timing points), the
//! music beat for the carousel's pulsing ([`BeatTracker`]), the picture behind the screen ([`Background`]) and the UI samples
//! ([`SampleBank`]).

use osu_audio::{AudioEngine, SampleId};
use osu_library::{DifficultyRef, Library, SetId, Source};
use osu_lazer::song_select::background::{self, Crossfade};
use osu_lazer::song_select::data::{DifficultyInfo, OnlineStatus, SetInfo};
use osu_lazer::song_select::host::{HostEvent, HostKey, HostSample, SongSelectHost};
use osu_lazer::song_select::screen::{MapNumbers, ScreenEvent};
use osu_render::{Align, Blend, FontStore, Renderer, Scene, SpriteId};
use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

/// Whether the menu window shows lazer's song select.
pub fn wanted() -> bool {
    crate::settings::presentation() == crate::settings::Presentation::Lazer
}

/// Reads lazer's Torus fonts (what song select's text uses). Runs on a thread while the window opens.
pub fn read_fonts(assets: &Path) -> Result<FontStore, String> {
    let mut fonts = FontStore::new(100.0);
    for w in ["Regular", "Light", "SemiBold", "Bold"] {
        fonts.add_font_files(assets, &format!("Fonts.Torus.Torus-{w}")).map_err(|e| e.to_string())?;
        fonts.add_font_files(assets, &format!("Fonts.Torus_Alternate.Torus-Alternate-{w}")).map_err(|e| e.to_string())?;
    }
    Ok(fonts)
}

/// The library as song select's sets: set `i` of the library is set `i` of the carousel and difficulty `j` is difficulty `j`, so a carousel
/// id is a library id.
// shortcut: the library has no AR/CS/OD/HP, tags, ranked status or dates besides `date_added`; those read as their defaults until a
// difficulty is selected (then its file gives AR/CS/OD/HP). Filters on them (`ar>9`) see the defaults for maps not selected yet; upgrade
// with a header cache in `osu-library`.
pub fn sets_of(lib: &Library) -> Vec<SetInfo> {
    lib.sets()
        .iter()
        .enumerate()
        .map(|(i, s)| {
            let mut set = SetInfo::new(i as u64, &s.title, &s.artist, &s.creator);
            set.online_id = s.online_id.map_or(-1, |o| o as i32);
            set.date_added_ms = s.date_added_ms.unwrap_or(0);
            set.status = match s.source {
                Source::Lazer | Source::Imported | Source::Stable => OnlineStatus::None,
            };
            set.difficulties = s
                .difficulties
                .iter()
                .map(|d| DifficultyInfo {
                    name: d.name.clone(),
                    star_rating: d.star_rating.unwrap_or(0.0),
                    length_ms: d.length_ms,
                    bpm: d.bpm,
                    md5: d.md5.clone().unwrap_or_default(),
                    last_played_ms: d.last_played_ms,
                    background_file: d.background_file.clone(),
                    ..DifficultyInfo::default()
                })
                .collect();
            set
        })
        .collect()
}

/// One uninherited timing point.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Timing {
    pub time: f64,
    pub beat_length: f64,
    pub meter: i32,
}

/// The `[TimingPoints]` of a `.osu` file that start a beat grid (uninherited points).
pub fn parse_timing(osu: &[u8]) -> Vec<Timing> {
    let text = String::from_utf8_lossy(osu);
    let mut out = Vec::new();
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
        let f: Vec<&str> = line.split(',').collect();
        let (Some(t), Some(l)) = (f.first().and_then(|v| v.trim().parse::<f64>().ok()), f.get(1).and_then(|v| v.trim().parse::<f64>().ok())) else { continue };
        let uninherited = f.get(6).map_or(l > 0.0, |v| v.trim() != "0");
        if uninherited && l > 0.0 {
            out.push(Timing { time: t, beat_length: l, meter: f.get(2).and_then(|v| v.trim().parse().ok()).unwrap_or(4) });
        }
    }
    out.sort_by(|a, b| a.time.partial_cmp(&b.time).unwrap_or(std::cmp::Ordering::Equal));
    out
}

/// Tells when the track enters a new beat, as `BeatSyncedContainer.Update` does.
///
/// lazer: osu.Game/Graphics/Containers/BeatSyncedContainer.cs BeatSyncedContainer.Update (`beatIndex = (int)Math.Floor((currentTrackTime -
/// timingPoint.Time) / beatLength)`, a new beat when the index or the timing point changed)
#[derive(Default, Debug)]
pub struct BeatTracker {
    last: Option<(usize, i64)>,
}

impl BeatTracker {
    pub fn reset(&mut self) {
        self.last = None;
    }

    /// `(beat index, beat length, beats per bar)` when `track_ms` is in a beat the tracker has not reported.
    pub fn update(&mut self, timing: &[Timing], track_ms: f64) -> Option<(i32, f64, i32)> {
        if timing.is_empty() {
            return None;
        }
        // the active point: the last one that started, else the first
        let i = timing.iter().rposition(|t| t.time <= track_ms).unwrap_or(0);
        let tp = timing[i];
        let beat = ((track_ms - tp.time) / tp.beat_length).floor() as i64;
        if self.last == Some((i, beat)) {
            return None;
        }
        self.last = Some((i, beat));
        Some((beat as i32, tp.beat_length, tp.meter))
    }
}

/// What the wedge reads from the file of the selected difficulty, and its timing points for the beat.
struct MapRead {
    timing: Vec<Timing>,
    of: Option<(u32, u16)>,
    /// AR, CS, OD and HP of `of`
    numbers: Option<MapNumbers>,
}

struct BgJob {
    size: [u32; 2],
    blur: bool,
    id: u64,
    lib: Arc<Library>,
    set: SetId,
    file: String,
}

struct BgDone {
    id: u64,
    pixels: Option<Vec<u8>>,
}

/// The picture behind the screen: read, cut, blurred on a worker thread and uploaded into one of two renderer slots.
struct Background {
    tx: Option<Sender<BgJob>>,
    rx: Receiver<BgDone>,
    latest: Arc<AtomicU64>,
    next_id: u64,
    slots: Option<[SpriteId; 2]>,
    fade: Crossfade,
    /// the request in flight and what was last shown, as `(set, file)`
    asked: Option<(usize, String)>,
    shown: Option<(usize, String)>,
    asked_id: u64,
    /// the prepared picture's size, and whether it is blurred (song select) or sharp (the main menu)
    size: [u32; 2],
    blur: bool,
    /// song select's picture follows the player's `SongSelectBackgroundBlur` setting; the main menu's stays sharp
    follows_blur_setting: bool,
}

/// The main menu's sharp picture: lazer's `BackgroundScreenDefault` shows the beatmap's picture without blur.
const MENU_PICTURE_SIZE: [u32; 2] = [1920, 1080];

impl Background {
    fn new(size: [u32; 2], blur: bool) -> Background {
        let (tx, jobs) = channel::<BgJob>();
        let (done_tx, rx) = channel::<BgDone>();
        let latest = Arc::new(AtomicU64::new(0));
        let l = Arc::clone(&latest);
        std::thread::Builder::new()
            .name("osu-rs song select picture".into())
            .spawn(move || {
                while let Ok(mut job) = jobs.recv() {
                    while let Ok(newer) = jobs.try_recv() {
                        job = newer;
                    }
                    if l.load(Ordering::Acquire) != job.id {
                        continue;
                    }
                    let pixels = job.lib.read_file(job.set, &job.file).ok().and_then(|b| prepare_background(&b, job.size, job.blur));
                    if done_tx.send(BgDone { id: job.id, pixels }).is_err() {
                        return;
                    }
                }
            })
            .ok();
        Background { tx: Some(tx), rx, latest, next_id: 0, slots: None, fade: Crossfade::default(), asked: None, shown: None, asked_id: 0, size, blur, follows_blur_setting: false }
    }

    /// Song select's picture: blurred or not as the player's `SongSelectBackgroundBlur` says.
    fn new_following_setting(size: [u32; 2]) -> Background {
        let mut b = Background::new(size, crate::settings::song_select_blur());
        b.follows_blur_setting = true;
        b
    }

    /// The player turned `SongSelectBackgroundBlur` on or off since the picture was prepared: it is prepared again at the next `want`.
    fn blur_setting_changed(&mut self) -> bool {
        if self.follows_blur_setting && self.blur != crate::settings::song_select_blur() {
            self.blur = !self.blur;
            self.shown = None;
            self.asked = None;
            return true;
        }
        false
    }

    /// The picture of the set's difficulty `d` is wanted (`BackgroundScreenBeatmap`).
    fn want(&mut self, lib: &Arc<Library>, s: u32, d: u16) {
        let Some((set, diff)) = lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize }) else { return };
        // the difficulty's picture, else the first picture of the set
        let file = if diff.background_file.is_empty() { set.difficulties.iter().map(|x| x.background_file.as_str()).find(|f| !f.is_empty()).unwrap_or("").to_string() } else { diff.background_file.clone() };
        let key = (s as usize, file.clone());
        if self.shown.as_ref() == Some(&key) || self.asked.as_ref() == Some(&key) {
            return;
        }
        if file.is_empty() {
            self.fade.clear();
            self.shown = Some(key);
            self.asked = None;
            return;
        }
        self.next_id += 1;
        self.latest.store(self.next_id, Ordering::Release);
        self.asked_id = self.next_id;
        self.asked = Some(key);
        if let Some(tx) = &self.tx {
            let _ = tx.send(BgJob { id: self.next_id, lib: Arc::clone(lib), set: SetId(s as usize), file, size: self.size, blur: self.blur });
        }
    }

    /// Uploads a finished picture (one per frame) and advances the cross-fade.
    fn pump(&mut self, r: &mut Renderer, dt_ms: f64) {
        if self.slots.is_none() {
            let [w, h] = self.size;
            let a = r.reserve_image(w, h);
            let b = r.reserve_image(w, h);
            self.slots = a.zip(b).map(|(a, b)| [a, b]);
        }
        if let Some(slots) = self.slots {
            while let Ok(done) = self.rx.try_recv() {
                if done.id != self.asked_id {
                    continue;
                }
                let key = self.asked.take();
                let Some(px) = done.pixels else {
                    self.shown = key;
                    self.fade.clear();
                    continue;
                };
                let slot = self.fade.show_new();
                let [w, h] = self.size;
                r.update_image(slots[slot], &px, w, h);
                self.shown = key;
                break;
            }
        }
        self.fade.advance(dt_ms);
    }

    /// The picture under the screen, dimmed (`UserDimContainer`), covering a window of `w` x `h`.
    fn draw(&self, scene: &mut Scene, w: f32, h: f32) {
        self.draw_with(scene, w, h, background::brightness());
    }

    /// The picture at colour `b` (a grey level) instead of the song select's dim.
    fn draw_with(&self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        scene.set_window_space(true);
        scene.rect([0.0, 0.0], [w, h], [0.0, 0.0, 0.0, 1.0]);
        let Some(slots) = self.slots else { return };
        let [pw, ph] = self.size.map(|v| v as f32);
        // `FillMode.Fill`: the picture covers the window, cut at the sides that overflow
        let k = (w / pw).max(h / ph);
        let (vis_w, vis_h) = (w / k, h / k);
        let src = [(pw - vis_w) / 2.0, (ph - vis_h) / 2.0, vis_w, vis_h];
        for (slot, alpha) in self.fade.layers().into_iter().flatten() {
            scene.sprite(slots[slot], src, [w / 2.0, h / 2.0], [w, h], 0.0, [b * alpha, b * alpha, b * alpha, alpha], Blend::Alpha);
        }
    }
}

impl Drop for Background {
    fn drop(&mut self) {
        self.tx.take();
    }
}

/// A picture file as a slot wants it: cut to fill `size`, then blurred when `blur` (`Sprite` with `FillMode.Fill`, `BlurTo`).
fn prepare_background(bytes: &[u8], size: [u32; 2], blur: bool) -> Option<Vec<u8>> {
    let img = image::load_from_memory(bytes).ok()?;
    let [w, h] = size;
    let filled = img.resize_to_fill(w, h, image::imageops::FilterType::Triangle).to_rgba8();
    if !blur {
        return Some(filled.into_raw());
    }
    Some(image::imageops::blur(&filled, background::blur_sigma_px()).into_raw())
}

/// UI samples by lazer's name (`UI/cursor-tap`, `SongSelect/select-difficulty`), loaded from the extracted resources
/// (`Samples.<name with dots>.wav`, or `.mp3`) the first time they play; a name with no file is remembered and stays silent.
///
/// A sample's `frequency` is lazer's `SampleChannel.Frequency` (the hover and select pitch variations, the random spin's rising pitch):
/// the sound plays through the engine's pitched one-shot at that ratio, pitch and speed together as BASS's frequency does.
#[derive(Default)]
pub struct SampleBank {
    dir: Option<PathBuf>,
    loaded: HashMap<String, Option<SampleId>>,
}

impl SampleBank {
    pub fn new(dir: Option<PathBuf>) -> SampleBank {
        SampleBank { dir, loaded: HashMap::new() }
    }

    /// Reads and decodes sample `name` now (so its first play costs nothing); a loaded name is left alone.
    pub fn preload(&mut self, engine: &AudioEngine, name: &str) {
        let Some(dir) = self.dir.as_ref() else { return };
        if self.loaded.contains_key(name) {
            return;
        }
        let stem = format!("Samples.{}", name.replace('/', "."));
        let id = ["wav", "mp3"].iter().find_map(|ext| std::fs::read(dir.join(format!("{stem}.{ext}"))).ok()).and_then(|b| engine.load_sample(b).ok());
        self.loaded.insert(name.to_string(), id);
    }

    pub fn play(&mut self, engine: &AudioEngine, s: &HostSample) {
        // a name that was seen costs no allocation (the lookup borrows it)
        if !self.loaded.contains_key(s.name.as_str()) {
            self.preload(engine, &s.name);
        }
        let id = self.loaded.get(s.name.as_str()).copied().flatten();
        if let Some(id) = id {
            engine.play_sample_pitched(id, s.volume as f32, s.balance as f32, s.frequency as f32);
        }
    }
}

/// lazer's song select with what the app feeds it.
pub struct LazerSelect {
    pub host: SongSelectHost,
    lib: Arc<Library>,
    bg: Background,
    /// the main menu's picture: the same beatmap's, sharp and full size (read only while the main menu shows)
    menu_bg: Background,
    beat: BeatTracker,
    map: Rc<RefCell<MapRead>>,
    pub samples: SampleBank,
    assets: PathBuf,
    last_frame: Option<std::time::Instant>,
    started: std::time::Instant,
    /// the difficulty whose carousel star rating `mods_changed` replaced with a mod-adjusted one
    mod_stars: Option<(u32, u16)>,
}

impl LazerSelect {
    pub fn new(lib: Arc<Library>, fonts: FontStore, assets: PathBuf, size: [f32; 2]) -> LazerSelect {
        let host = SongSelectHost::new(fonts, &assets, size, sets_of(&lib));
        let mut s = LazerSelect {
            host,
            lib,
            bg: Background::new_following_setting(background::PREPARED_SIZE),
            menu_bg: Background::new(MENU_PICTURE_SIZE, false),
            beat: BeatTracker::default(),
            map: Rc::new(RefCell::new(MapRead { timing: Vec::new(), of: None, numbers: None })),
            samples: SampleBank::new(Some(assets.clone())),
            assets,
            last_frame: None,
            started: std::time::Instant::now(),
            mod_stars: None,
        };
        s.install_loader();
        s
    }

    /// `screen.load_map`: the file of a difficulty gives the wedge its numbers, the beat its timing points.
    fn install_loader(&mut self) {
        let lib = Arc::clone(&self.lib);
        let map = Rc::clone(&self.map);
        self.host.screen.load_map = Some(Box::new(move |s, d| {
            let r = DifficultyRef { set: SetId(s as usize), index: d as usize };
            let bytes = lib.read_osu(r).ok()?;
            let h = osu_menu::parse_header(&bytes, true);
            let mut m = map.borrow_mut();
            m.timing = parse_timing(&bytes);
            m.of = Some((s, d));
            let numbers = MapNumbers { approach_rate: h.ar, circle_size: h.cs, overall_difficulty: h.od, drain_rate: h.hp, circles: h.circles, sliders: h.sliders, spinners: h.spinners };
            m.numbers = Some(numbers);
            Some(numbers)
        }));
    }

    /// The numbers the mod select's footer shows for the selected difficulty (its star rating and BPM from the library, AR, CS, OD and
    /// HP from its file).
    // shortcut: the star rating is the library's (lazer's stored one, or the background rater's), not recomputed for the selected mods
    pub fn mods_map(&self) -> osu_lazer::mod_select::footer::MapInfo {
        let mut info = osu_lazer::mod_select::footer::MapInfo { stars: 0.0, bpm: 0.0, cs: 5.0, ar: 5.0, od: 5.0, hp: 5.0 };
        if let Some((s, d)) = self.host.screen.selected {
            if let Some((_, diff)) = self.lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize }) {
                info.stars = diff.star_rating.unwrap_or(0.0);
                info.bpm = diff.bpm;
            }
            let m = self.map.borrow();
            if m.of == Some((s, d))
                && let Some(n) = m.numbers
            {
                (info.cs, info.ar, info.od, info.hp) = (n.circle_size, n.approach_rate, n.overall_difficulty, n.drain_rate);
            }
        }
        info
    }

    /// `BeatmapDifficultyCache.GetBindableDifficultyAsync(beatmap, ruleset, mods)` for the selected difficulty: the mod select's footer and the song select show
    /// its star rating for the mods of `options` (osu-pp's `stars` with the legacy bits and the clock rate; with no difficulty-changing mod the library's value).
    // shortcut: only the selected difficulty is recalculated (lazer also rates every other difficulty of the set and the carousel's panels with the mods), and
    // on the calling thread (one difficulty calculation per change of the mods, a few ms to tens of ms on a long map), when the carousel needs them move this
    // into the background rater
    pub fn mods_changed(&mut self, options: &osu_menu::PlayOptions) {
        // the footer's Mods button shows the selected mods (`FooterButtonMods.Current`)
        let footer_map = self.mods_map();
        self.host.set_footer_mods(&crate::lazer_mods::mods_from_options(options), footer_map);
        // the difficulty rated for earlier mods goes back to the library's rating
        if let Some((ps, pd)) = self.mod_stars.take()
            && let Some(base) = self.lib.difficulty(DifficultyRef { set: SetId(ps as usize), index: pd as usize }).and_then(|(_, diff)| diff.star_rating)
        {
            self.host.screen.apply_star_ratings(&[(ps, pd, base)]);
        }
        let Some((s, d)) = self.host.screen.selected else { return };
        let r = DifficultyRef { set: SetId(s as usize), index: d as usize };
        let changes_difficulty = (options.speed - 1.0).abs() > 1e-9 || options.easy || options.hard_rock || options.hidden || options.traceable || options.flashlight || options.ar.is_some() || options.cs.is_some() || options.od.is_some() || options.hp.is_some();
        let stars = if changes_difficulty {
            let bits = if options.easy { 2 } else { 0 } | if options.hidden { 8 } else { 0 } | if options.hard_rock { 16 } else { 0 } | if options.flashlight { 1024 } else { 0 };
            let mods = osu_pp::Mods { bits, clock_rate: ((options.speed - 1.0).abs() > 1e-9).then_some(options.speed), ar: options.ar, cs: options.cs, od: options.od, hp: options.hp, traceable: options.traceable, hd_only_fade_approach_circles: options.hidden && options.only_fade_approach_circles };
            self.lib.read_osu(r).ok().and_then(|b| osu_pp::stars(&b, &mods).ok())
        } else {
            None
        };
        let base = self.lib.difficulty(r).and_then(|(_, diff)| diff.star_rating);
        let Some(stars) = stars.or(base) else { return };
        let mut map = self.mods_map();
        map.stars = stars;
        self.host.set_mods_map(map);
        self.host.screen.apply_star_ratings(&[(s, d, stars)]);
        self.mod_stars = changes_difficulty.then_some((s, d));
    }

    /// Opens lazer's mod select with the mods the practice `options` stand for.
    pub fn open_mods(&mut self, options: &osu_menu::PlayOptions) {
        let mods = crate::lazer_mods::mods_from_options(options);
        let map = self.mods_map();
        self.host.open_mods(&mods, map);
    }

    pub fn assets(&self) -> &Path {
        &self.assets
    }

    /// The library was reopened: the carousel takes the new sets and finds the selection again by md5.
    pub fn replace_library(&mut self, lib: Arc<Library>) {
        let md5 = self.host.screen.selected.and_then(|(s, d)| self.lib.difficulty(DifficultyRef { set: SetId(s as usize), index: d as usize })).and_then(|(_, d)| d.md5.clone());
        self.lib = Arc::clone(&lib);
        self.install_loader();
        self.host.screen.replace_sets(&mut self.host.tree, sets_of(&lib));
        self.bg.shown = None;
        self.bg.asked = None;
        self.menu_bg.shown = None;
        self.menu_bg.asked = None;
        if let Some(md5) = md5
            && let Some((s, d)) = find_md5(&lib, &md5)
        {
            self.select(s, d);
        }
    }

    /// Makes `(s, d)` the selected difficulty (a starting selection: the global beatmap too).
    pub fn select(&mut self, s: u32, d: u16) {
        self.host.screen.model.set_current_beatmap(Some((s, d)));
        self.host.screen.set_global_beatmap(&mut self.host.tree, Some((s, d)));
        self.bg.want(&self.lib, s, d);
    }

    /// The saved plays of the selected difficulty, best first, for the details area's local ranking.
    pub fn set_scores(&mut self, rows: &[osu_menu::ScoreRow]) {
        let list: Vec<osu_lazer::song_select::details::LeaderboardScore> = rows
            .iter()
            .map(|r| osu_lazer::song_select::details::LeaderboardScore { rank: r.rank.clone(), name: r.name.clone(), score: r.score, combo: r.combo, accuracy: r.accuracy, mods: r.mods.clone(), date_ms: r.date_ms })
            .collect();
        self.host.screen.details.set_scores(&mut self.host.tree, &list);
    }

    /// New star ratings from the background rater.
    pub fn apply_stars(&mut self, updates: &[osu_library::StarUpdate]) {
        let list: Vec<(u32, u16, f64)> = updates.iter().map(|u| (u.at.set.0 as u32, u.at.index as u16, u.stars)).collect();
        self.host.screen.apply_star_ratings(&list);
    }

    /// The global beatmap changed: the picture follows.
    pub fn beatmap_changed(&mut self, sel: Option<(u32, u16)>) {
        self.beat.reset();
        if let Some((s, d)) = sel {
            self.bg.want(&self.lib, s, d);
        }
    }

    /// The picture follows `SongSelectBackgroundBlur`.
    fn follow_settings(&mut self) {
        if self.bg.blur_setting_changed()
            && let Some((s, d)) = self.host.screen.selected
        {
            self.bg.want(&self.lib, s, d);
        }
    }

    /// One frame: the screen's logic, the beat from the preview track (`track_ms`: where the music is in the song, `None` when nothing
    /// plays), the picture's cross-fade. Returns what the app has to do.
    pub fn frame(&mut self, track_ms: Option<f64>, r: &mut Renderer) -> Vec<HostEvent> {
        let now = self.started.elapsed().as_secs_f64() * 1000.0;
        let dt = self.last_frame.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        self.last_frame = Some(std::time::Instant::now());
        self.follow_settings();
        self.host.screen.model.true_random = crate::settings::true_random();
        self.host.menu_cursor_size = crate::settings::menu_cursor_size();
        self.bg.pump(r, dt);
        let events = self.host.frame(now);
        if let Some(t) = track_ms {
            let m = self.map.borrow();
            if m.of == self.host.screen.selected
                && let Some((i, len, meter)) = self.beat.update(&m.timing, t)
            {
                drop(m);
                self.host.screen.view.on_new_beat(&mut self.host.tree, i, len, meter);
            }
        }
        events
    }

    /// The picture alone at the grey level `b`, for the loader and the results screen.
    pub fn draw_picture(&mut self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        self.bg.draw_with(scene, w, h, b);
    }

    /// The main menu's picture at the grey level `b`: the selected beatmap's, sharp (lazer's main menu does not blur it).
    pub fn draw_menu_picture(&mut self, scene: &mut Scene, w: f32, h: f32, b: f32) {
        self.menu_bg.draw_with(scene, w, h, b);
    }

    /// Asks for the selected beatmap's sharp picture and advances its loading and cross-fade, while the main menu shows.
    pub fn pump_menu_picture(&mut self, r: &mut Renderer) {
        let dt = self.last_frame.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        self.last_frame = Some(std::time::Instant::now());
        if let Some((s, d)) = self.host.screen.selected {
            self.menu_bg.want(&self.lib, s, d);
        }
        self.menu_bg.pump(r, dt);
        self.follow_settings();
        self.bg.pump(r, dt);
    }

    /// Advances the picture's loading and cross-fade while another screen is on top (the main menu).
    pub fn pump_picture(&mut self, r: &mut Renderer) {
        let dt = self.last_frame.map_or(0.0, |t| t.elapsed().as_secs_f64() * 1000.0);
        self.last_frame = Some(std::time::Instant::now());
        self.follow_settings();
        self.bg.pump(r, dt);
    }

    /// The picture, the screen, and nothing else (the caller adds its notices after).
    pub fn draw(&mut self, scene: &mut Scene, w: f32, h: f32) {
        self.host.resize(w, h);
        self.bg.draw(scene, w, h);
        self.host.draw(scene);
    }
}

fn find_md5(lib: &Library, md5: &str) -> Option<(u32, u16)> {
    for (si, s) in lib.sets().iter().enumerate() {
        for (di, d) in s.difficulties.iter().enumerate() {
            if d.md5.as_deref() == Some(md5) {
                return Some((si as u32, di as u16));
            }
        }
    }
    None
}

/// The window key a lazer screen listens to (`None`: the key is not the screen's).
pub fn host_key(code: winit::keyboard::KeyCode) -> Option<HostKey> {
    use winit::keyboard::KeyCode as K;
    Some(match code {
        K::ArrowUp => HostKey::Up,
        K::ArrowDown => HostKey::Down,
        K::ArrowLeft => HostKey::Left,
        K::ArrowRight => HostKey::Right,
        K::PageUp => HostKey::PageUp,
        K::PageDown => HostKey::PageDown,
        K::Home => HostKey::Home,
        K::End => HostKey::End,
        K::Enter | K::NumpadEnter => HostKey::Enter,
        K::Escape => HostKey::Escape,
        K::F1 => HostKey::F(1),
        K::F2 => HostKey::F(2),
        K::F3 => HostKey::F(3),
        K::ShiftLeft | K::ShiftRight => HostKey::Shift,
        _ => return None,
    })
}

/// The keys the open mod select takes besides `host_key`'s: Tab (focus the search box), Backspace and the letters (the column hotkeys).
pub fn mods_host_key(code: winit::keyboard::KeyCode) -> Option<HostKey> {
    use winit::keyboard::KeyCode as K;
    let letter = match code {
        K::KeyA => 'A',
        K::KeyB => 'B',
        K::KeyC => 'C',
        K::KeyD => 'D',
        K::KeyE => 'E',
        K::KeyF => 'F',
        K::KeyG => 'G',
        K::KeyH => 'H',
        K::KeyI => 'I',
        K::KeyJ => 'J',
        K::KeyK => 'K',
        K::KeyL => 'L',
        K::KeyM => 'M',
        K::KeyN => 'N',
        K::KeyO => 'O',
        K::KeyP => 'P',
        K::KeyQ => 'Q',
        K::KeyR => 'R',
        K::KeyS => 'S',
        K::KeyT => 'T',
        K::KeyU => 'U',
        K::KeyV => 'V',
        K::KeyW => 'W',
        K::KeyX => 'X',
        K::KeyY => 'Y',
        K::KeyZ => 'Z',
        K::Tab => return Some(HostKey::Tab),
        K::Backspace => return Some(HostKey::Backspace),
        _ => return None,
    };
    Some(HostKey::Letter(letter))
}

/// The practice settings in one line for the corner of the screen (`None` when everything is at its default).
pub fn practice_line(o: &osu_menu::PlayOptions) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    if (o.speed - 1.0).abs() > 1e-9 {
        parts.push(format!("Speed {:.2}x", o.speed));
    }
    for (on, name) in [(o.easy, "EZ"), (o.hard_rock, "HR"), (o.hidden, "HD"), (o.auto, "Auto")] {
        if on {
            parts.push(name.to_string());
        }
    }
    for ov in osu_menu::Override::ALL {
        if let Some(v) = o.get(ov) {
            parts.push(format!("{} {v:.1}", ov.label()));
        }
    }
    (!parts.is_empty()).then(|| parts.join("   "))
}

/// Draws the practice line at the bottom right above the footer.
pub fn draw_practice_line(scene: &mut Scene, line: &str, w: f32, h: f32) {
    let size = (h / 36.0).clamp(14.0, 24.0);
    scene.set_window_space(true);
    scene.text([w - 24.0, h - h * 50.0 / 768.0 - size * 1.4], size, [1.0, 1.0, 1.0, 0.9], Align::Right, line);
}

/// What the app does with a screen event it cannot handle inside the host.
pub fn is_play(e: &HostEvent) -> Option<(u32, u16)> {
    match e {
        HostEvent::Screen(ScreenEvent::Play(s, d)) => Some((*s, *d)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_beat_index_follows_the_timing_point() {
        let timing = [Timing { time: 1000.0, beat_length: 500.0, meter: 4 }, Timing { time: 3000.0, beat_length: 250.0, meter: 3 }];
        let mut b = BeatTracker::default();
        assert_eq!(b.update(&timing, 1100.0), Some((0, 500.0, 4)));
        assert_eq!(b.update(&timing, 1400.0), None, "same beat");
        assert_eq!(b.update(&timing, 1600.0), Some((1, 500.0, 4)));
        // the second point starts its own count
        assert_eq!(b.update(&timing, 3010.0), Some((0, 250.0, 3)));
        // before the first point the index is negative
        b.reset();
        assert_eq!(b.update(&timing, 700.0), Some((-1, 500.0, 4)));
    }

    #[test]
    fn timing_points_keep_only_uninherited_ones() {
        let osu = b"osu file format v14\n[TimingPoints]\n0,400,4,1,0,100,1,0\n1000,-50,4,1,0,100,0,0\n2000,500,3,1,0,100,1,1\n[Colours]\n";
        let t = parse_timing(osu);
        assert_eq!(t, vec![Timing { time: 0.0, beat_length: 400.0, meter: 4 }, Timing { time: 2000.0, beat_length: 500.0, meter: 3 }]);
    }

    /// A 440 Hz sine as a WAV (stereo, 32-bit float, 48 kHz).
    fn sine_wav(frames: usize) -> Vec<u8> {
        let mut o = Vec::new();
        let data = frames * 8;
        o.extend_from_slice(b"RIFF");
        o.extend_from_slice(&(36 + data as u32).to_le_bytes());
        o.extend_from_slice(b"WAVEfmt ");
        o.extend_from_slice(&16u32.to_le_bytes());
        o.extend_from_slice(&3u16.to_le_bytes());
        o.extend_from_slice(&2u16.to_le_bytes());
        o.extend_from_slice(&48_000u32.to_le_bytes());
        o.extend_from_slice(&(48_000u32 * 8).to_le_bytes());
        o.extend_from_slice(&8u16.to_le_bytes());
        o.extend_from_slice(&32u16.to_le_bytes());
        o.extend_from_slice(b"data");
        o.extend_from_slice(&(data as u32).to_le_bytes());
        for i in 0..frames {
            let v = (i as f32 * 440.0 * std::f32::consts::TAU / 48_000.0).sin() * 0.5;
            o.extend_from_slice(&v.to_le_bytes());
            o.extend_from_slice(&v.to_le_bytes());
        }
        o
    }

    /// How many frames of the left channel sound after a play: the position of the last loud frame.
    fn sounding_frames(dev: &mut osu_audio::FakeAudioDevice, at_least: usize) -> usize {
        let mut left = Vec::new();
        while left.len() < at_least {
            left.extend(dev.step().chunks_exact(2).map(|f| f[0]));
        }
        left.iter().rposition(|s| s.abs() > 1e-3).map_or(0, |p| p + 1)
    }

    #[test]
    fn a_sample_with_a_frequency_plays_pitched_by_the_ratio() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Samples.SongSelect.tone.wav"), sine_wav(9_600)).unwrap();
        let (engine, mut dev) = AudioEngine::new_fake(
            osu_audio::AudioConfig::default(),
            osu_audio::FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 480, output_delay: std::time::Duration::from_millis(5) },
        );
        let mut bank = SampleBank::new(Some(dir.path().to_path_buf()));
        let sample = |frequency: f64| HostSample { name: "SongSelect/tone".into(), frequency, volume: 1.0, balance: 0.0 };
        dev.step();
        // 9600 frames at the file's own pitch, half of that at twice the frequency, double at half (lazer's `Frequency` on the channel)
        for (frequency, want) in [(1.0, 9_600usize), (2.0, 4_800), (0.5, 19_200), (1.25, 7_680)] {
            bank.play(&engine, &sample(frequency));
            let got = sounding_frames(&mut dev, want + 4_800);
            assert!(got.abs_diff(want) <= 6, "frequency {frequency}: {got} frames, want {want}");
        }
        // a name with no file stays silent and is not looked for again
        bank.play(&engine, &HostSample { name: "SongSelect/nothing".into(), frequency: 1.5, volume: 1.0, balance: 0.0 });
        assert_eq!(sounding_frames(&mut dev, 960), 0);
        assert_eq!(bank.loaded.len(), 2);
    }

    #[test]
    fn the_practice_line_is_empty_at_the_defaults() {
        assert_eq!(practice_line(&osu_menu::PlayOptions::default()), None);
        let mut o = osu_menu::PlayOptions::default();
        o.step_speed(5);
        o.hidden = true;
        assert_eq!(practice_line(&o).as_deref(), Some("Speed 1.25x   HD"));
    }
}
