//! Picture proof: render map moments to PNG files with no window and no sound device.

/// What `--skin` (or lazer's selected skin) asks for, for the `skin requested:` line that `tools/check/real-setup.sh` compares with the
/// `skin:` line of what was drawn: `<name> (legacy)` for a skin of image files (anything but Argon is then a quiet fallback), or
/// `<name> (argon)` for one that is drawn without files.
fn requested_skin(choice: Option<&str>) -> String {
    match choice {
        Some(c) if c.trim().eq_ignore_ascii_case("argon") || c.trim().eq_ignore_ascii_case("triangles") => format!("{} (argon)", c.trim()),
        Some(c) => format!("{c} (legacy)"),
        None => match crate::lazer_db::skin_index() {
            Ok(i) => match i.selected() {
                Some(s) if s.is_file_skin() => format!("{} (legacy)", s.name),
                Some(s) => format!("{} (argon)", s.name),
                None => "none (argon)".into(),
            },
            Err(_) => "none (argon)".into(),
        },
    }
}

use crate::app::BLACK;
use crate::args::Args;
use crate::frame::compose;
use crate::hud::HudInfo;
use crate::cursor::Trail;
use crate::hud::PracticeView;
use crate::input::{InputFrame, Judging, WatchMode};
use crate::practice::{self, SectionLoop};
use crate::play::PlayMode;
use crate::loader::Loaded;
use crate::playfield::{DrawCtx, Playfield};
use crate::skin::Assets;
use osu_render::{RenderConfig, Renderer, Scene};
use osu_judge::ReplayFrame;
use std::path::Path;
use std::sync::Arc;

/// A recorded replay played through the judge, one pass at a time.
pub struct Replay {
    /// Score user, date and Auto mod from the same file as the frames.
    pub(crate) recording: Option<(String, i64, bool)>,
    /// The saved performance behind a watched score, independent of replay rejudging.
    pub(crate) saved_score: Option<(i64, f64, i32)>,
    /// The input source a marked recording carries (`crate::replay_source::source_of`); `None` for every replay that
    /// predates the mark, which each player keeps judging the way it always did.
    source: Option<osu_judge::InputSource>,
    inputs: Box<[ReplayFrame]>,
    /// The file's own frames as recorded (`Score.Replay.Frames` in lazer), for the replay analysis overlay.
    raw_frames: Arc<[ReplayFrame]>,
    /// Some old recordings step backwards. Keep StepFrame's file-order search for these.
    ordered: bool,
    next: usize,
    /// The replay played live, host frame by host frame ([`Replay::advance`]).
    stepper: osu_judge::ReplayStepper,
    /// The passes delivered through [`Replay::advance`] for a full replay, kept to rebuild the judge
    /// exactly on a rewind.
    history: Vec<ReplayFrame>,
    /// Whether `history` covers the replay from its start (not a practice jump's continuation).
    history_full: bool,
    /// lazer: `DrawableRuleset.GameplayStartTime`, where a full replay starts (not a practice jump).
    gameplay_start: f64,
}

impl Replay {
    /// A replay made of `frames`: the passes lazer's replay playback would make over them, with the input at each.
    pub fn from_frames(map: &Arc<osu_core::PlayableBeatmap>, frames: &[ReplayFrame]) -> Replay {
        Replay::from_frames_with_source(map, frames, None)
    }

    /// A replay whose recording carries its own input source (`source`): its passes are the ones that source's judge
    /// makes, so the pass list ends where its judgements end. `None` keeps the passes `run_replay` has always made.
    pub fn from_frames_with_source(map: &Arc<osu_core::PlayableBeatmap>, frames: &[ReplayFrame], source: Option<osu_judge::InputSource>) -> Replay {
        // With Autopilot the judge follows lazer's auto player, as in live play (`play::new_judge`); without its frames it stops.
        let autopilot = map.mods.assist.autopilot.then(|| crate::autoplay::perfect_frames(map));
        let frames: Arc<[ReplayFrame]> = Arc::from(frames);
        let inputs = osu_judge::playback_inputs_with_hit_animations(
            Arc::clone(map), Arc::clone(&frames), autopilot.as_deref(), source, crate::settings::hit_animations(),
        );
        // lazer: DrawableRuleset.GameplayStartTime = first object - 2000 ms.
        let gameplay_start = map.objects.first().map_or(0.0, |o| o.start_time - o.time_preempt.max(2000.0));
        Replay {
            recording: None,
            saved_score: None,
            source,
            inputs,
            ordered: frames.is_sorted_by(|a, b| a.time <= b.time),
            raw_frames: Arc::clone(&frames),
            next: 0,
            stepper: osu_judge::ReplayStepper::from_shared(frames, gameplay_start),
            history: Vec::new(),
            history_full: true,
            gameplay_start,
        }
    }

    /// The input source a marked recording carries, if it does (see the field).
    pub fn source(&self) -> Option<osu_judge::InputSource> {
        self.source
    }

    /// The replay's own frames as recorded (for lazers `ReplayAnalysisOverlay`, which reads `Score.Replay.Frames`).
    pub(crate) fn analysis_frames(&self) -> Arc<[ReplayFrame]> {
        Arc::clone(&self.raw_frames)
    }

    /// One host frame of a live play at reference time `t`: `pass` is called for each update pass lazer's frame
    /// stability would run (see [`osu_judge::ReplayStepper`]), with the replay's cursor interpolated at the pass's time.
    /// Use this or [`Replay::take_until`], not both.
    pub fn advance(&mut self, t: f64, mut pass: impl FnMut(&ReplayFrame)) {
        if self.history_full {
            let mut history = std::mem::take(&mut self.history);
            self.stepper.step(t, |f| {
                history.push(*f);
                pass(f);
            });
            self.history = history;
        } else {
            self.stepper.step(t, &mut pass);
        }
    }

    /// The next pass at or before map time `t`, if any.
    pub fn take_until(&mut self, t: f64) -> Option<ReplayFrame> {
        let f = *self.inputs.get(self.next).filter(|f| f.time <= t)?;
        self.next += 1;
        Some(f)
    }

    /// Goes on from map time `t` (after a seek or restart).
    pub fn seek_to(&mut self, t: f64) {
        self.next = self.inputs.partition_point(|f| f.time < t);
        self.stepper.seek(t);
        self.history.clear();
        self.history_full = t <= self.gameplay_start + 1e-9;
    }

    /// A press at the jump still has to play. Only earlier frames can carry a held key across it.
    pub(crate) fn held_before(&self, t: f64) -> (bool, bool) {
        let first = self.raw_frames.partition_point(|f| f.time < t);
        self.raw_frames[..first].last().map_or((false, false), |f| (f.left, f.right))
    }

    /// The number of recorded full-replay passes up to and including `t`, when the history reaches `t`.
    fn history_prefix(&self, t: f64) -> Option<usize> {
        if !self.history_full {
            return None;
        }
        let first = self.history.first()?;
        if first.time > t || !self.history.iter().any(|f| f.time >= t) {
            return None;
        }
        let n = self.history.iter().rposition(|f| f.time <= t).map_or(0, |i| i + 1);
        (n > 0).then_some(n)
    }

    /// The number of the replay's frames exactly at `t` (several frames can share one time).
    fn frames_at(&self, t: f64) -> usize {
        if !t.is_finite() {
            return 0;
        }
        self.raw_frames.partition_point(|f| f.time <= t) - self.raw_frames.partition_point(|f| f.time < t)
    }

    /// Appends the precomputed passes at `t` that the live history has not applied yet. A host frame
    /// whose reference time lands exactly on a replay frame consumes only the first of several frames
    /// sharing that time, while the precomputed pass list holds all of them.
    fn append_missing_same_time(&mut self, t: f64) {
        if self.frames_at(t) == 0 {
            return;
        }
        let from = self.inputs.partition_point(|f| f.time < t);
        let to = self.inputs.partition_point(|f| f.time <= t);
        if from == to {
            return;
        }
        let have = self.history.iter().rev().take_while(|f| f.time == t).count();
        if have < to - from {
            let (history, inputs) = (&mut self.history, &self.inputs);
            history.extend_from_slice(&inputs[from + have..to]);
        }
    }

    /// Moves the replay after a rebuilt state at `t`: passes at or before `t` were already applied.
    /// Returns the replay's input at `t`, which the last of those passes can come before.
    fn seek_after(&mut self, t: f64) -> ReplayFrame {
        self.next = self.inputs.partition_point(|f| f.time <= t);
        self.stepper.seek(t);
        // Each ignored pass consumes one frame exactly at `t`; every frame sharing the time must
        // be consumed so the next step goes past all of them.
        let at_t = self.frames_at(t).max(1);
        let mut at = ReplayFrame { time: t, x: 0.0, y: 0.0, left: false, right: false };
        for _ in 0..at_t {
            self.stepper.step(t, |f| at = *f);
        }
        at
    }

    /// Jump the replay and the judge together to map time `t`. The judge's state is rebuilt from
    /// the recorded input, so verdicts already made and sliders or spinners alive at `t` are kept
    /// (unlike a practice seek), and the effects of the rebuilt history are not emitted again.
    /// Returns the replay's input at `t` itself, for the cursor a paused play shows; it is not judged.
    /// The second value is the length of the pass prefix through score completion.
    pub fn seek_play(&mut self, t: f64, judge: &mut dyn Judging) -> (ReplayFrame, usize) {
        if let Some(n) = self.history_prefix(t) {
            self.history.truncate(n);
            self.append_missing_same_time(t);
        } else if self.history_full && self.history.first().is_some_and(|f| f.time <= t) {
            // Forward seek past the live history: keep the actual passes played so far, then
            // append the precomputed passes after them up to the target.
            let after = self.history.last().map_or(f64::NEG_INFINITY, |f| f.time);
            self.append_missing_same_time(after);
            let from = self.inputs.partition_point(|f| f.time <= after);
            let to = self.inputs.partition_point(|f| f.time <= t);
            if to > from {
                let (history, inputs) = (&mut self.history, &self.inputs);
                history.extend_from_slice(&inputs[from..to]);
            }
        } else {
            let n = self.inputs.partition_point(|f| f.time <= t);
            self.history = self.inputs[..n].to_vec();
            self.history_full = true;
        }
        let countable = judge.rebuild_replay(&self.history);
        (self.seek_after(t), countable)
    }

    /// Full replay passes through the last reconstructed seek target.
    pub(crate) fn rebuilt_passes(&self) -> &[ReplayFrame] {
        &self.history
    }

    /// Practice jump to map time `t`: forgets the play and skips objects before `t`, carrying a
    /// held key across without turning it into a new tap (section loops and practice seeks).
    pub fn seek_practice(&mut self, t: f64, judge: &mut dyn Judging) {
        let (left, right) = self.held_before(t);
        judge.seek_holding(t, left, right);
        self.seek_to(t);
    }

    /// lazer: `ReplayPlayer.StepFrame`: the time of the last frame before `t` (`direction < 0`, the first frame when none) or of the first frame
    /// after it (the last frame when none). `None` for a replay without frames.
    pub fn step_frame_time(&self, t: f64, direction: i32) -> Option<f64> {
        let frames = &self.raw_frames;
        let frame = if !self.ordered || t.is_nan() {
            if direction < 0 {
                frames.iter().rev().find(|f| f.time < t).or(frames.first())
            } else {
                frames.iter().find(|f| f.time > t).or(frames.last())
            }
        } else if direction < 0 {
            frames.get(frames.partition_point(|f| f.time < t).saturating_sub(1))
        } else {
            frames.get(frames.partition_point(|f| f.time <= t)).or(frames.last())
        };
        frame.map(|f| f.time)
    }

    /// The last pass's time.
    pub fn end_time(&self) -> f64 {
        self.inputs.last().map_or(0.0, |f| f.time)
    }

    /// The input a pass stands for (the replay's left and right buttons are Z and X).
    pub fn input_of(f: &ReplayFrame) -> InputFrame {
        InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: f.left, x: f.right, mouse_left: false, mouse_right: false }
    }

    /// Whether this replay's presses count as mouse buttons on the key overlay: an Auto play (generated, or a recording
    /// marked Auto) under Presentation=Stable. Stable's Auto drives the mouse, so its key overlay counts M1/M2 (measured
    /// on the 2026-12-15 captures: at combo 15 the third key box reads the M1 count, 3) where lazer's AutoGenerator
    /// alternates the keyboard actions. A player's own recording keeps Z and X: the frames do not say which they used.
    pub fn drives_mouse(&self) -> bool {
        mouse_presses(crate::settings::presentation() == crate::settings::Presentation::Stable, self.recording.as_ref().map(|r| r.2))
    }

    /// [`Replay::input_of`], with the buttons as the mouse's when `mouse` ([`Replay::drives_mouse`]). The judge reads the
    /// same left and right actions either way.
    pub fn input_as(f: &ReplayFrame, mouse: bool) -> InputFrame {
        if mouse {
            InputFrame { cursor: [f.x, f.y], mouse_seen: true, z: false, x: false, mouse_left: f.left, mouse_right: f.right }
        } else {
            Self::input_of(f)
        }
    }
}

pub fn load_replay(path: &Path, map: &Arc<osu_core::PlayableBeatmap>) -> Result<Replay, String> {
    load_replay_checked(path, map, None)
}

pub(crate) fn load_replay_checked(path: &Path, map: &Arc<osu_core::PlayableBeatmap>, expected_md5: Option<&str>) -> Result<Replay, String> {
    // a replay file (lazer's own, or one osu-rs saved): its frames, shifted as lazer's decoder does for the map's format version
    if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("osr")) {
        let osr = crate::replays::read(path)?;
        if expected_md5.is_some_and(|md5| !osr.beatmap_md5.eq_ignore_ascii_case(md5)) {
            return Err("The replay belongs to a different beatmap revision.".into());
        }
        let source = crate::replay_source::source_of(&osr);
        let mut replay = Replay::from_frames_with_source(map, &osr.frames(osu_replay::early_version_offset(map.format_version)), source);
        // Legacy Autoplay is dropped by mod_codes for judging. Cinema also sets bit 11.
        let auto = match &osr.info {
            Some(i) if !i.mods.is_empty() => i.mods.iter().any(|m| m.acronym == "AT"),
            _ => osr.legacy_mods & ((1 << 11) | (1 << 22)) == 1 << 11,
        };
        // lazer: SoloGameplayLeaderboardProvider keeps the local score alongside the tracked player.
        if !auto {
            replay.saved_score = crate::scores::records_for(&osr.beatmap_md5)
                .into_iter()
                .find(|s| s.date_ms == osr.date_ms())
                .map(|s| (s.display_score(crate::settings::classic_score()) as i64, s.accuracy, s.max_combo as i32));
        }
        replay.recording = Some((osr.username.clone(), osr.date_ms(), auto));
        return Ok(replay);
    }
    let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    let doc: serde_json::Value = serde_json::from_str(&text).map_err(|e| format!("{}: {e}", path.display()))?;
    let frames = osu_judge::golden::parse_frames(&doc).map_err(|e| format!("{}: {e}", path.display()))?.frames;
    // The passes lazer's replay playback would make, then the input the judge sees at each.
    Ok(Replay::from_frames(map, &frames))
}

/// `OSU_RS_MEM_STAGES=1`: one stderr line per stage with process and GPU memory (finding what holds memory in a play).
fn mem_stage(label: &str) {
    if std::env::var_os("OSU_RS_MEM_STAGES").is_none() {
        return;
    }
    let mb = |b: u64| b as f64 / 1048576.0;
    let kind = crate::diag::FOOTPRINT_LABEL;
    let (ws, footprint) = crate::diag::mem_now().map_or((0.0, 0.0), |m| (mb(m.working_set), mb(m.footprint)));
    let g = osu_render::gpu_memory();
    let (pic, pic_bytes) = osu_render::ui_registry_stats();
    crate::errsay!(
        "memstage {label}: ws {ws:.1} {kind} {footprint:.1} | gpu {:.1} (ui {:.1}, image {:.1}, glyphs {:.1}, pictures {:.1}, framebuf {:.1}, depth {:.1}, target {:.1}, buffers {:.1}) | registry {pic} pictures {:.1} MB",
        mb(g.total()),
        mb(g.ui_pages),
        mb(g.image_pages),
        mb(g.glyph_atlas),
        mb(g.pictures),
        mb(g.frame_buffers),
        mb(g.depth),
        mb(g.target),
        mb(g.buffers),
        mb(pic_bytes as u64)
    );
}

fn capture_background(args: &Args, loaded: &Loaded) -> Option<Vec<u8>> {
    let prepare = |bytes: &[u8]| crate::menu_images::prepare(bytes, 1280, 720);
    let name = loaded.map.metadata.background_file.replace('\\', "/");
    let picture = || {
        if name.is_empty() {
            return None;
        }
        if let Some(read) = &loaded.set_files {
            return read(loaded.set_names.iter().find(|n| n.eq_ignore_ascii_case(&name))?);
        }
        // A map can name a picture inside its own folder only.
        let root = args.osu.as_ref()?.canonicalize().ok()?.parent()?.to_owned();
        let file = root.join(name).canonicalize().ok()?;
        (file.starts_with(root) && file.is_file()).then(|| std::fs::read(file).ok())?
    };
    loaded.background.as_deref().and_then(prepare)
        .or_else(|| picture().as_deref().and_then(prepare))
        .or_else(crate::menu_images::default_play_background)
}

pub fn run(args: &Args, mut loaded: Loaded) -> Result<(), String> {
    if let Some(screen) = &args.screen {
        return crate::offscreen_screens::run(args, screen);
    }
    mem_stage("start");
    let (w, h) = args.size;
    let mut r = pollster::block_on(Renderer::new_offscreen(w, h, RenderConfig { background: BLACK, ..Default::default() })).map_err(|e| e.to_string())?;
    mem_stage("renderer");
    // one renderer in this process, as in the window: the registry's pixel copies go once uploaded (what the game holds)
    osu_render::release_ui_pixels_after_upload(true);
    crate::say!("adapter: {}", r.adapter_name());
    if std::env::var_os("OSU_RS_BENCH").is_some() {
        crate::say!("bench backend: {:?}", r.backend());
    }
    r.set_fill_stats(true);
    // lazer's screen scaling (the settings file's): the frame is laid out for the rectangle, the picture shows the whole surface
    let _ = crate::settings::current();
    crate::scaling::update((w, h));
    let (w, h) = r.size();
    let mut assets = Assets::default();
    let map_skin = loaded
        .set_files
        .as_deref()
        .and_then(|read| crate::legacy::beatmap::for_play(args.skin.as_deref(), &loaded.osu_bytes, &loaded.set_names, read));
    let scope = crate::legacy::LoadScope::for_play(crate::settings::presentation(), args.skin.as_deref(), args.replay.is_some() || args.auto);
    // One opened skin for the legacy load, lazer's HUD and playfield (each reader drops its decodes).
    let skin_started = std::time::Instant::now();
    let opened = crate::legacy::open_skin(args.skin.as_deref(), map_skin.as_ref())?;
    let mut legacy = match opened.as_ref().map_or(Ok(crate::legacy::Selection::Argon), |o| crate::legacy::load_opened(&mut r, o, scope))? {
        crate::legacy::Selection::Legacy(mut l) => {
            l.load_ms = skin_started.elapsed().as_secs_f64() * 1000.0;
            crate::say!("skin: {} ({} pictures uploaded, loaded in {:.0} ms)", l.name, l.uploaded, l.load_ms);
            Some(l)
        }
        crate::legacy::Selection::Argon => {
            crate::say!("skin: argon");
            None
        }
    };
    crate::say!("skin requested: {}", requested_skin(args.skin.as_deref()));
    mem_stage("legacy skin");
    if std::env::var_os("OSU_RS_MEM_STAGES").is_some() && let Some(o) = &opened {
        let (n, b) = o.stack.cache_stats();
        crate::errsay!("memstage skin cache after legacy: {n} entries, {:.1} MB", b as f64 / 1048576.0);
    }
    let lazer = crate::settings::presentation() == crate::settings::Presentation::Lazer;
    // lazer: OracleBeatmap.cs FileWorkingBeatmap.GetSkin returns null for a bare file.
    // A set folder or library import still supplies its own skin and palette.
    if lazer && args.osu.is_some() && loaded.set_files.is_none() {
        loaded.map.combo_colours.clear();
    }
    let background = lazer.then(|| capture_background(args, &loaded)).flatten();
    let map = Arc::new(loaded.map);
    // `--auto` plays lazer's own auto player through the real judge, as the window's watch mode does; without it and
    // without a replay the pictures come from the judge-less `WatchMode`.
    let mut replay = match &args.replay {
        Some(p) => Some(load_replay(p, &map)?),
        None if args.auto => Some(crate::autoplay::replay(&map)),
        None => None,
    };
    let mut judge: Box<dyn Judging> = if let Some(replay) = &replay {
        let mut play = PlayMode::new(Arc::clone(&map));
        // as this path always judged an unmarked replay (a live judge: Relax presses), or the marked file's own source
        crate::replay_source::apply(&mut play, replay.source(), false);
        Box::new(play)
    } else {
        Box::new(WatchMode::new(&map))
    };
    let md5 = osu_core::golden::md5_hex(&loaded.osu_bytes);
    let mut pf = Playfield::new(Arc::clone(&map));
    if let Some(px) = background {
        let initial = osu_lazer::song_select::background::blur_target(0.0, crate::settings::blur(), pf.cinema);
        pf.background = Some(crate::lazer_select::PlayBackground::upload(&mut r, &px, [1280, 720], initial).ok_or("cannot upload capture background")?);
    }
    if let Some(l) = &legacy {
        pf.recolour(l);
    }
    let lead_in = pf.lead_in_ms();
    let mut section = SectionLoop::from_args(args);
    judge.set_section(section.range());
    judge.set_enforce_fail(args.enforce_fail());
    judge.set_fail_conditions(args.extras.fail_conditions());
    // Presentation=Lazer: lazer's HUD (Argon, Triangles or a file skin's layout), as in the window.
    let mut lazer_hud = match crate::lazer_hud::choose(crate::settings::presentation(), legacy.is_some(), args.skin.as_deref()) {
        Some(skin) => {
            let dir = crate::skin::asset_dir().ok_or("lazer's HUD needs the folder .assets/lazer (or OSU_RS_ASSETS)")?;
            let mut h = crate::lazer_hud::LazerHud::load(&dir)?;
            if let Some(l) = legacy.as_ref().filter(|_| skin == osu_lazer::hud::HudSkin::Legacy) {
                h.load_file_skin(opened.as_ref(), &l.name)?;
            }
            h.begin_play(skin);
            h.set_play_source(args.extras, replay.as_ref());
            h.set_map_bytes(Arc::from(loaded.osu_bytes.as_slice()));
            h.set_pp_sync(true);
            Some(h)
        }
        None => None,
    };
    // lazer: ReplayPlayer's PlaybackSettings.UserPlaybackRate starts at 1; the mods' speed acts beside it.
    let mut overlay = crate::lazer_replay::ReplayMenus::capture(replay.as_ref(), &map.metadata, (w, h), 1.0)?;
    // Presentation=Lazer with the Argon skin: lazer's playfield, as in the window. It sees every pass of the replay (a picture at
    // `t` is the end of the play so far); without a replay the judge-less watch mode has none and the legacy painter draws.
    // shortcut: a picture far into a long map runs every pass up to it through the field; upgrade with a seek that builds it there.
    let mut lazer_field = match crate::lazer_field::choose(crate::settings::presentation(), legacy.is_some(), args.skin.as_deref()) {
        true if replay.is_some() => {
            let dir = crate::skin::asset_dir().ok_or("lazer's playfield needs the folder .assets/lazer (or OSU_RS_ASSETS)")?;
            let mut f = crate::lazer_field::LazerField::load(&dir)?;
            f.set_classic_combo_colours(map_skin.as_ref().and_then(|m| m.classic_combo_colours()));
            if let Some(l) = &legacy {
                f.load_file_skin(opened.as_ref(), &l.name)?;
            }
            f.set_skin(crate::lazer_field::skin_kind(args.skin.as_deref(), legacy.is_some()));
            f.set_mods(map.mods.hidden, args.extras);
            f.set_trail_on_play_time(true);
            f.begin_play();
            Some(f)
        }
        _ => None,
    };
    mem_stage("lazer hud+field");
    if std::env::var_os("OSU_RS_MEM_STAGES").is_some() && let Some(o) = &opened {
        let (n, b) = o.stack.cache_stats();
        crate::errsay!("memstage skin cache after hud: {n} entries, {:.1} MB", b as f64 / 1048576.0);
    }
    // One opened skin for the attach only, as in the window (`attach` drops it when the play's readers are done):
    // the legacy, HUD and playfield caches keep what they uploaded, so holding every decode for the frames
    // would only raise the play's peak.
    drop(opened);
    mem_stage("opened dropped");
    assets.ensure(&mut r, legacy.is_none() && lazer_field.is_none(), legacy.is_none() && lazer_hud.is_none(), args.extras.blinds);
    osu_lazer::lang::rest_font_pages(); // as in `App::attach`
    mem_stage("assets");
    // the legacy painter has the Flashlight and Traceable too (see `App::attach_legacy_mods`)
    if lazer_field.is_none() {
        pf.flashlight = args.extras.flashlight.map(crate::legacy_flashlight::LegacyFlashlight::new);
        pf.traceable = args.extras.traceable;
    }
    let mut hud_at: Option<f64> = None;
    let mut scene = Scene::new();
    let mut input = InputFrame::default();
    let mut trail = Trail::new();
    if let Some(l) = legacy.as_mut() {
        l.apply_play_settings(&crate::settings::current(), pf.map.difficulty.cs, &mut trail);
    }
    let mut keys = crate::legacy::overlay::KeyOverlay::new();
    // The scoreboard: the saved plays of this map (the user's own score file), as the window shows it.
    let board: Option<Arc<[(u64, u32)]>> = Some(crate::scores::board_for(&md5).into());
    let mut mod_list = crate::legacy::overlay::ModList::default();
    if args.auto {
        mod_list.push("AT");
    }
    for c in args.mods.codes() {
        mod_list.push(c);
    }

    let times: Vec<(f64, std::path::PathBuf)> = if let Some(dir) = &args.png_dir {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create {}: {e}", dir.display()))?;
        let mut v = Vec::new();
        if args.fixture_times.is_empty() {
            let mut t = args.from;
            while t <= args.to + 1e-9 {
                v.push((t, dir.join(format!("frame_{:08.0}.png", t.max(0.0)))));
                t += args.step;
            }
        } else {
            // `--times`: the pictures at exactly these gameplay times (the oracle's own times are not on a grid), in time order
            let mut ts = args.fixture_times.clone();
            ts.sort_by(f64::total_cmp);
            v.extend(ts.into_iter().map(|t| (t, dir.join(format!("frame_{:08.0}.png", t.max(0.0))))));
        }
        v
    } else {
        vec![(args.at, args.png.clone().ok_or("no --png")?)]
    };

    let (window, origin) = crate::scaling::field_area([w as f32, h as f32]);
    let update_field = |field: Option<&mut crate::lazer_field::LazerField>, judge: &mut dyn Judging, pf: &mut Playfield, t, input: &InputFrame| {
        let Some(field) = field else { return };
        let (cursor, left, right) = crate::lazer_field::FieldView::input_of(pf, t, input);
        let in_break = pf.break_for_score(t, judge.score_completed());
        field.update(judge, &crate::lazer_field::FieldView { map: &pf.map, mesh_id_base: pf.slider_id_base(), t, window, origin, cursor, left, right, in_break });
    };
    // The section loop played through `--loop-cycles` times: each attempt goes from the lead-in before point A to
    // point B, where the play jumps back, exactly as the window does.
    if let (Some(rp), Some((a, _))) = (replay.as_mut(), section.range()) {
        let start = section.target(a, lead_in);
        rp.seek_practice(start, judge.as_mut());
        let mouse = rp.drives_mouse();
        for _ in 0..args.loop_cycles {
            let (_, b) = section.range().ok_or("no loop")?;
            // A note just before B can still be playable at B. Feed the same late passes that live
            // practice waits for, without including notes whose start is at or beyond the boundary.
            let target = loop {
                let Some(f) = rp.take_until(f64::INFINITY) else {
                    break section.check_settled(b, judge.as_ref(), lead_in, &pf.map).ok_or("replay ended with unresolved notes before B")?;
                };
                input = Replay::input_as(&f, mouse);
                let counting = pf.keys_counting(f.time, judge.score_completed());
                keys.observe_counting(&input, f.time, counting);
                judge.frame(f.time, &input);
                update_field(lazer_field.as_mut(), judge.as_mut(), &mut pf, f.time, &input);
                if let Some(target) = section.check_settled(f.time, judge.as_ref(), lead_in, &pf.map) {
                    break target;
                }
            };
            rp.seek_practice(target, judge.as_mut());
        }
        crate::say!("loop: {} attempts, last {:?}, best {:?}", section.attempts, section.last, section.best);
    }

    let bench = std::env::var_os("OSU_RS_BENCH").is_some();
    let (mut bench_ms, mut bench_cpu_ms): (Vec<f64>, Vec<f64>) = (Vec::new(), Vec::new());
    let stats = std::env::var_os("OSU_RS_STATS");
    if let Some(mode) = &stats {
        // An offscreen override is local to this run and never writes the settings file.
        let minimal = mode == "minimal" || mode == "hover";
        crate::settings::update_live(|s| s.set_fps_display(if minimal { 1 } else { 2 }));
        if mode == "hover" {
            crate::hub::with(|hub| hub.pointer = [w as f32 - 20.0, h as f32 - 15.0]);
        }
    }
    for (t, path) in times {
        // The HUD's own animations run on the clock: a picture takes the frames before it too (on the oracle's 4 ms grid, from 600 ms
        // earlier, or from the last picture when that is nearer). A rolling counter's transform starts at the frame that saw the
        // judgement, so a coarser grid left the score of mid-roll pictures behind lazer's (10098 for 10200 at 6900 ms of linear.osu). The judge and the HUD go along the timeline together, as live play does: each
        // HUD frame sees the judge as it is at that frame's time, never as it is at `t`.
        let hud_from = lazer_hud.as_ref().map(|_| hud_at.filter(|a| t > *a && t - a < args.hud_warmup).map_or(t - args.hud_warmup, |a| a + 1e-3));
        let mut steps: Vec<f64> = Vec::new();
        if let Some(mut at) = hud_from {
            at = (at / HUD_STEP_MS).ceil() * HUD_STEP_MS;
            while at < t - 1e-6 {
                steps.push(at);
                at += HUD_STEP_MS;
            }
        }
        steps.push(t);
        for &at in &steps {
            // lazer: the cursor trail runs on its own clock, which moves once per host frame, so every pass of this step sees `at`
            // (on the passes' own times a disjoint trail dropped its parts at other places along the path than lazer's)
            if let Some(f) = lazer_field.as_mut() {
                f.set_trail_step(at);
            }
            if let Some(rp) = replay.as_mut() {
                let mouse = rp.drives_mouse();
                // Every pass up to `at` goes to the judge, as the game would have fed it: a pass for each replay frame met on
                // the way and a last one at `at`, the cursor interpolated.
                rp.advance(at, |f| {
                    input = Replay::input_as(f, mouse);
                    let counting = pf.keys_counting(f.time, judge.score_completed());
                    keys.observe_counting(&input, f.time, counting);
                    judge.frame(f.time, &input);
                    update_field(lazer_field.as_mut(), judge.as_mut(), &mut pf, f.time, &input);
                    trail.push(f.time, input.cursor, keys.cursor.scale(f.time));
                });
            }
            if at < t
                && let Some(hud) = lazer_hud.as_mut()
            {
                hud.update(judge.as_mut(), &crate::lazer_hud::PlayView { pf: &pf, t: at, input: &input, keys: &keys, window: [w as f32, h as f32], mods: &args.mods, rate: args.mods.rate, auto: replay.is_some(), hold: Default::default() });
            }
        }
        let info = HudInfo {
            fail_ms: None,
            time_ms: t,
            rate: args.rate.unwrap_or(args.mods.rate),
            paused: false,
            fps: 0.0,
            frame_ms: 0.0,
            window: [w as f32, h as f32],
            offset_ms: 0.0,
            offset_age_ms: None,
            auto: args.auto || replay.is_none(),
            debug: false,
            practice: PracticeView {
                loop_a: section.a(),
                loop_b: section.b(),
                attempts: section.attempts,
                last: section.last,
                best: section.best,
                // A difficulty given on the command line shows the notice the AR and CS keys show.
                notice: args.mods.overrides.ar.or(args.mods.overrides.cs).map(|_| (practice::difficulty_text(&pf.map).into(), 300.0)),
                // lazer's HUD has no unstable rate read-out (the practice line is a stable-presentation extra; the U key shows it)
        show_ur: crate::settings::presentation() != crate::settings::Presentation::Lazer,
                failed: None,
                fail_on: args.enforce_fail(),
                mouse_buttons: true,
            },
            keys,
            mods: mod_list,
            board: board.clone(),
        };
        if let Some(h) = lazer_hud.as_mut() {
            h.update(judge.as_mut(), &crate::lazer_hud::PlayView { pf: &pf, t, input: &input, keys: &keys, window: info.window, mods: &args.mods, rate: args.mods.rate, auto: replay.is_some(), hold: Default::default() });
            hud_at = Some(t);
        }
        update_field(lazer_field.as_mut(), judge.as_mut(), &mut pf, t, &input);
        let ctx = DrawCtx { assets: &assets, judge: judge.as_ref(), legacy: legacy.as_deref() };
        compose(&mut scene, &mut pf, t, &input, &trail, &info, &ctx, lazer_hud.as_mut(), lazer_field.as_mut());
        if let Some(menus) = overlay.as_mut() {
            // Wall time, independent of HUD warmup and rendering cost.
            let elapsed = ((t - lead_in) / args.mods.rate).max(0.0);
            menus.capture_at(elapsed, lazer_hud.as_ref().and_then(|h| h.top_right_bottom()));
            menus.draw(&mut scene, false);
        }
        // The FPS counter fades on wall time, so captures need --settle.
        if stats.is_some() {
            let until = std::time::Instant::now() + std::time::Duration::from_secs_f64(args.settle.max(0.0) / 1000.0);
            let mut scratch = Scene::new();
            while std::time::Instant::now() < until {
                scratch.clear();
                crate::hub::paint(&mut scratch, &mut r);
                std::thread::sleep(std::time::Duration::from_millis(4));
            }
            crate::hub::paint(&mut scene, &mut r);
        }
        // OSU_RS_BENCH=1: no picture is written; the frame goes through the overlays and the renderer as in the window, and the time of
        // those (paint, render, then the GPU finished) is printed at the end, so that PNG encoding stays out of the number.
        let stats = if bench {
            let t0 = std::time::Instant::now();
            if stats.is_none() {
                crate::hub::paint(&mut scene, &mut r);
            }
            let st = r.render(&scene).map_err(|e| e.to_string())?;
            r.wait_idle();
            bench_ms.push(t0.elapsed().as_secs_f64() * 1e3);
            bench_cpu_ms.push(st.cpu_time.as_secs_f64() * 1e3);
            st
        } else {
            let st = r.render(&scene).map_err(|e| e.to_string())?;
            save(&mut r, &path)?;
            st
        };
        crate::say!("{}: t={t:.0} ms, {} draw calls, {} instances", path.display(), stats.draw_calls, stats.instances);
        if std::env::var_os("OSU_RS_GPU_REPORT").is_some() {
            crate::say!("{}", crate::diag::gpu_report_line(&stats, (w, h)));
            // the GPU's time arrives a frame or two later: draw the same scene again with timing on and report the median
            if r.set_gpu_timing(true) {
                let mut per: Vec<[u64; osu_render::PASS_KINDS]> = Vec::new();
                for _ in 0..40 {
                    let st = r.render(&scene).map_err(|e| e.to_string())?;
                    r.wait_idle();
                    if st.gpu_time.is_some() {
                        per.push(st.gpu_pass_ns);
                    }
                }
                if let Some(last) = per.last() {
                    let mut sorted: Vec<u64> = per.iter().map(|p| p.iter().sum()).collect();
                    sorted.sort_unstable();
                    let at = |q: f64| sorted[((sorted.len() - 1) as f64 * q) as usize] as f64 / 1e6;
                    crate::say!("gpu: time median {:.3} ms p99 {:.3} ms over {} frames; last frame by pass {:?}", at(0.5), at(0.99), per.len(), osu_render::PassKind::NAMES.iter().zip(last).map(|(n, ns)| format!("{n} {:.3} ms", *ns as f64 / 1e6)).collect::<Vec<_>>());
                }
            } else {
                crate::say!("gpu: time not measured (the adapter has no timestamp queries)");
            }
        }
    }
    if bench && !bench_ms.is_empty() {
        let med = |v: &mut Vec<f64>| {
            v.sort_by(f64::total_cmp);
            v[v.len() / 2]
        };
        // the first frames build meshes and glyphs: the median of the rest
        let skip = (bench_ms.len() / 4).min(bench_ms.len() - 1);
        let (mut a, mut c) = (bench_ms[skip..].to_vec(), bench_cpu_ms[skip..].to_vec());
        crate::say!("bench: {} frames, median paint+render+idle {:.3} ms, median render cpu {:.3} ms", a.len(), med(&mut a), med(&mut c));
    }
    Ok(())
}

/// The frame length of the HUD frames before a picture: the lazer oracle's own step (`--step` of `lazer-oracle ui-tree`).
const HUD_STEP_MS: f64 = 4.0;

fn save(r: &mut Renderer, path: &Path) -> Result<(), String> {
    let img = r.read_pixels().map_err(|e| e.to_string())?;
    mem_stage("picture drawn");
    img.save(path).map_err(|e| format!("cannot save {}: {e}", path.display()))
}

/// [`Replay::drives_mouse`]'s rule: under Stable, a generated Auto play (`recording` `None`) or a recording marked Auto
/// (`Some(true)`) presses the mouse; a player's own recording (`Some(false)`) and every Lazer play keep Z and X.
fn mouse_presses(stable: bool, recording: Option<bool>) -> bool {
    stable && recording.unwrap_or(true)
}

#[cfg(test)]
mod mouse_press_tests {
    #[test]
    fn only_stable_auto_counts_mouse_presses() {
        assert!(super::mouse_presses(true, None), "generated Auto under Stable");
        assert!(super::mouse_presses(true, Some(true)), "an Auto recording under Stable");
        assert!(!super::mouse_presses(true, Some(false)), "the player's own recording keeps K1/K2");
        assert!(!super::mouse_presses(false, None), "Lazer's AutoGenerator presses the keys");
    }
}

#[cfg(test)]
mod replay_seek_tests {
    use super::Replay;
    use crate::input::Judging;
    use crate::play::PlayMode;
    use osu_core::{HitObjectKind, Mods, NestedKind, load_playable};
    use osu_judge::{HitResult, ReplayFrame};
    use std::sync::Arc;

    const CIRCLE_MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n256,192,1000,1,0\n";
    const SLIDER_MAP: &str = "osu file format v14\n\n[General]\nMode:0\n\n[Difficulty]\nHPDrainRate:5\nCircleSize:4\nOverallDifficulty:5\nApproachRate:5\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n100,100,1000,2,0,L|500:100,1,400\n";

    fn prefix_frames() -> Vec<ReplayFrame> {
        vec![
            ReplayFrame { time: -900.0, x: 256.0, y: 192.0, left: false, right: false },
            ReplayFrame { time: 1000.0, x: 256.0, y: 192.0, left: true, right: false },
            ReplayFrame { time: 1050.0, x: 256.0, y: 192.0, left: false, right: false },
        ]
    }

    fn live_replay(map: &Arc<osu_core::PlayableBeatmap>, frames: &[ReplayFrame], until: f64) -> Replay {
        let mut replay = Replay::from_frames(map, frames);
        let mut t = -1000.0;
        while t <= until + 1e-9 {
            replay.advance(t, |_| {});
            t += 4.0;
        }
        replay
    }

    #[test]
    fn step_frame_uses_strict_neighbours_even_with_shared_times_or_backwards_frames() {
        let map = Arc::new(load_playable(CIRCLE_MAP.as_bytes(), &Mods::none()).unwrap());
        let mut frames = prefix_frames();
        let mut replay = Replay::from_frames(&map, &[]);
        assert_eq!(replay.step_frame_time(1000.0, -1), None);
        assert_eq!(replay.step_frame_time(1000.0, 1), None);
        frames.insert(1, frames[1]);
        for ordered in [true, false] {
            if !ordered {
                frames.swap(2, 3);
            }
            replay = Replay::from_frames(&map, &frames);
            assert_eq!(replay.ordered, ordered);
            for t in [-901.0, -900.0, 999.75, 1000.0, 1000.25, 1050.0, 1051.0] {
                let prev = frames.iter().rev().find(|f| f.time < t).or(frames.first());
                let next = frames.iter().find(|f| f.time > t).or(frames.last());
                assert_eq!(replay.step_frame_time(t, -1), prev.map(|f| f.time));
                assert_eq!(replay.step_frame_time(t, 1), next.map(|f| f.time));
            }
        }
    }

    #[test]
    fn forward_seek_keeps_live_history_prefix_and_appends_precomputed_suffix() {
        let map = Arc::new(load_playable(CIRCLE_MAP.as_bytes(), &Mods::none()).unwrap());
        let frames = prefix_frames();
        let mut replay = live_replay(&map, &frames, 100.0);
        let live = replay.history.clone();
        assert!(live.len() > 1);
        assert_eq!(live.last().unwrap().time, 100.0);
        assert!(
            live.iter().any(|f| !replay.inputs.iter().any(|i| (i.time - f.time).abs() < 1e-9)),
            "the live 4 ms passes differ from the precomputed 16 ms grid"
        );

        let mut play = PlayMode::new(Arc::clone(&map));
        let target = 150.0;
        replay.seek_play(target, &mut play);
        let mut want = live.clone();
        let after = live.last().unwrap().time;
        let from = replay.inputs.partition_point(|f| f.time <= after);
        let to = replay.inputs.partition_point(|f| f.time <= target);
        assert!(from < to, "the target has precomputed passes after the live history");
        want.extend_from_slice(&replay.inputs[from..to]);
        assert_eq!(replay.history, want, "the live prefix is kept, then the precomputed suffix follows");
        assert_eq!(replay.rebuilt_passes(), want.as_slice());

        // A target at the last rebuilt pass changes nothing (the boundary belongs to the prefix).
        let boundary = replay.history.last().unwrap().time;
        let kept = replay.history.clone();
        replay.seek_play(boundary, &mut play);
        assert_eq!(replay.history, kept, "seeking exactly to the last pass keeps it once");

        // Backward: keep the actual live prefix through the target and do not fill its gap from the grid.
        replay.seek_play(50.0, &mut play);
        let live_prefix: Vec<ReplayFrame> = live.iter().copied().filter(|f| f.time <= 50.0).collect();
        assert_eq!(replay.history, live_prefix);
        assert!(replay.history.last().unwrap().time < 50.0, "the 4 ms grid has no pass at 50 ms");

        // Repeated forward seeks: keep the rebuilt prefix, append only the passes past its end.
        replay.seek_play(200.0, &mut play);
        let last = live_prefix.last().unwrap().time;
        let from = replay.inputs.partition_point(|f| f.time <= last);
        let to = replay.inputs.partition_point(|f| f.time <= 200.0);
        let mut want = live_prefix.clone();
        want.extend_from_slice(&replay.inputs[from..to]);
        assert_eq!(replay.history, want);
        replay.seek_play(400.0, &mut play);
        let to400 = replay.inputs.partition_point(|f| f.time <= 400.0);
        let mut want400 = live_prefix.clone();
        want400.extend_from_slice(&replay.inputs[from..to400]);
        assert_eq!(replay.history, want400, "a second forward seek neither drops nor duplicates passes");

        // Boundaries before the replay start and exactly on the first pass.
        let mut fresh = Replay::from_frames(&map, &frames);
        fresh.seek_play(-2000.0, &mut play);
        assert!(fresh.history.is_empty());
        let first = fresh.inputs[0];
        fresh.seek_play(first.time, &mut play);
        let want: Vec<ReplayFrame> = fresh.inputs.iter().copied().take_while(|f| f.time <= first.time).collect();
        assert_eq!(fresh.history, want);
    }

    #[test]
    fn forward_seek_continues_on_live_and_precomputed_paths() {
        let map = Arc::new(load_playable(CIRCLE_MAP.as_bytes(), &Mods::none()).unwrap());
        let frames = prefix_frames();

        let mut replay = live_replay(&map, &frames, 100.0);
        let mut play = PlayMode::new(Arc::clone(&map));
        replay.seek_play(150.0, &mut play);
        let next_index = replay.inputs.partition_point(|f| f.time <= 150.0);
        let first_after = replay.inputs[next_index];
        assert_eq!(replay.take_until(150.0), None, "a pass at the target is not replayed");
        assert_eq!(replay.take_until(1000.0), Some(first_after), "take_until starts after the target");

        let mut replay = live_replay(&map, &frames, 100.0);
        let mut play = PlayMode::new(Arc::clone(&map));
        replay.seek_play(150.0, &mut play);
        let mut passes = Vec::new();
        replay.advance(154.0, |f| passes.push(*f));
        assert_eq!(passes.last().map(|f| f.time), Some(154.0));
        assert!(passes.iter().all(|f| f.time > 150.0), "advance starts after the target: {passes:?}");
    }

    #[test]
    fn forward_seek_after_shared_frame_time_keeps_remaining_same_time_passes() {
        let map = Arc::new(load_playable(CIRCLE_MAP.as_bytes(), &Mods::none()).unwrap());
        // A cursor away from the circle keeps the play unfinished past 1000, so the precomputed
        // pass list holds all three frames sharing that time.
        let frames = vec![
            ReplayFrame { time: -900.0, x: 1000.0, y: 1000.0, left: false, right: false },
            ReplayFrame { time: 1000.0, x: 1000.0, y: 1000.0, left: false, right: false },
            ReplayFrame { time: 1000.0, x: 1000.0, y: 1000.0, left: true, right: false },
            ReplayFrame { time: 1000.0, x: 1000.0, y: 1000.0, left: false, right: false },
            ReplayFrame { time: 1100.0, x: 1000.0, y: 1000.0, left: false, right: false },
        ];
        let mut replay = Replay::from_frames(&map, &frames);
        let mut t = -1000.0;
        while t <= 1000.0 + 1e-9 {
            replay.advance(t, |_| {});
            t += 16.0;
        }
        assert_eq!(replay.history.iter().rev().filter(|f| f.time == 1000.0).count(), 1, "a host frame at the shared time consumes only the first frame");
        let at_time: Vec<ReplayFrame> = replay.inputs.iter().copied().filter(|f| f.time == 1000.0).collect();
        assert_eq!(at_time.len(), 3, "the precomputed passes hold all three frames at the shared time");

        let mut play = PlayMode::new(Arc::clone(&map));
        replay.seek_play(1096.0, &mut play);
        let rebuilt: Vec<ReplayFrame> = replay.history.iter().copied().filter(|f| f.time == 1000.0).collect();
        assert_eq!(rebuilt, at_time, "a forward seek from the partial shared time keeps the remaining frames");
        let mut passes = Vec::new();
        replay.advance(1112.0, |f| passes.push(f.time));
        assert!(passes.iter().all(|&time| time > 1096.0), "advance starts past the forward seek target: {passes:?}");
    }

    #[test]
    fn forward_seek_keeps_high_refresh_tick_hit_before_release() {
        let map = Arc::new(load_playable(SLIDER_MAP.as_bytes(), &Mods::none()).unwrap());
        let object = &map.objects[0];
        let HitObjectKind::Slider(slider) = &object.kind else { panic!("test map has a slider") };
        let tick_index = slider.nested.iter().position(|n| n.kind == NestedKind::Tick).expect("test slider has a tick");
        let tick_time = slider.nested[tick_index].start_time;
        let base = object.stacked_position();
        let at = |time: f64| {
            let p = slider.position_at_time(time);
            [base.x + p.x, base.y + p.y]
        };

        // The next precomputed 16 ms pass after the tick, with the slider held normally.
        let start = object.start_time - 2000.0;
        let end = object.stacked_end_position();
        let probe_frames = vec![
            ReplayFrame { time: start, x: base.x, y: base.y, left: false, right: false },
            ReplayFrame { time: object.start_time, x: base.x, y: base.y, left: true, right: false },
            ReplayFrame { time: object.end_time + 100.0, x: end.x, y: end.y, left: false, right: false },
        ];
        let probe = Replay::from_frames(&map, &probe_frames);
        let next_pass = probe.inputs.iter().map(|f| f.time).find(|&t| t > tick_time).expect("a precomputed pass after the tick");
        let gap = next_pass - tick_time;
        assert!(gap > 1.0, "the tick is not on the 16 ms grid: gap {gap}");
        let live_tick = tick_time + gap * 0.25;
        let release = tick_time + gap * 0.5;
        let target = tick_time + gap * 0.75;
        let release_pos = at(release);
        let frames = vec![
            ReplayFrame { time: start, x: base.x, y: base.y, left: false, right: false },
            ReplayFrame { time: object.start_time, x: base.x, y: base.y, left: true, right: false },
            ReplayFrame { time: release, x: release_pos[0], y: release_pos[1], left: false, right: false },
        ];
        let mut replay = Replay::from_frames(&map, &frames);
        let n = replay.inputs.partition_point(|f| f.time <= target);
        let mut precomputed = PlayMode::new(Arc::clone(&map));
        precomputed.rebuild_replay(&replay.inputs[..n]);
        assert_eq!(
            precomputed.judge().slider_nested_result(0, tick_index).map(|r| r.0),
            Some(HitResult::LargeTickMiss),
            "the 16 ms prefix misses the tick before the release"
        );

        let mut live = vec![start];
        let mut t = start + 4.0;
        while t < release {
            live.push(t);
            t += 4.0;
        }
        live.push(live_tick);
        live.push(release);
        live.sort_by(f64::total_cmp);
        live.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
        for t in live {
            replay.advance(t, |_| {});
        }

        let mut play = PlayMode::new(Arc::clone(&map));
        replay.seek_play(target, &mut play);
        assert_eq!(
            play.judge().slider_nested_result(0, tick_index).map(|r| r.0),
            Some(HitResult::LargeTickHit),
            "the live tick hit survives the forward seek"
        );
    }
}
