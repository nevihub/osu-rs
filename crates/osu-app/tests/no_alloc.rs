//! Starting and stopping sounds must not touch the heap on the frame path.
//!
//! A counting global allocator counts every allocation, reallocation and free made on the thread that armed it. The
//! test plays a recorded replay of a map with sliders, spinners and a combo break through the judge, the sound
//! director and the sound player (on a fake audio device), arms the counter around every update after a warm-up,
//! and requires that it saw nothing, while the player really did start sounds and loops.

use osu_app::sounds::plan::{self, Layers, PlanSettings, Resolved};
use osu_app::sounds::{Director, Outcome, SoundPlayer, TimedSound};
use osu_audio::{AudioConfig, AudioEngine, FakeDeviceConfig};
use osu_core::{load_playable, HitSample, Mods, Vec2};
use osu_judge::golden::{parse_frames, parse_judge};
use osu_judge::{replay_inputs_at, Judge, Judgement};
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Duration;

struct Counting;

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
    /// Heap calls of this thread while armed. Per thread, so tests running in parallel never count each other's calls.
    static HEAP_CALLS: Cell<usize> = const { Cell::new(0) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        let _ = HEAP_CALLS.try_with(|c| c.set(c.get() + 1));
        trace_here();
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::alloc`'s contract; forward the request unchanged.
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        // SAFETY: the caller passes a live allocation from this allocator for `l`; forward the free unchanged.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        // SAFETY: the caller upholds `GlobalAlloc::realloc`'s contract; forward the resize unchanged.
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.with(|c| c.set(0));
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.with(Cell::get))
}

fn root() -> PathBuf {
    manifest_dir().join("../..").canonicalize().expect("repo root")
}

fn read_json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn wav(frames: usize) -> Vec<u8> {
    let mut data = Vec::with_capacity(frames * 8);
    for i in 0..frames {
        let v = (i as f32 * 0.05).sin() * 0.2;
        data.extend_from_slice(&v.to_le_bytes());
        data.extend_from_slice(&v.to_le_bytes());
    }
    osu_app::wav_bytes(2, 44_100, 32, &data)
}

/// Every sample name has a file of its own.
struct Everything;

impl Layers for Everything {
    fn hit(&self, s: &HitSample) -> Result<Resolved, String> {
        let name = s.name.as_str().to_string();
        Ok(Resolved { outcome: Outcome::Found(osu_app::sounds::Layer::Skin), lookup: name.clone(), file: Some((name, wav(2_000))) })
    }
    fn plain(&self, name: &str) -> Result<Resolved, String> {
        Ok(Resolved { outcome: Outcome::Found(osu_app::sounds::Layer::Skin), lookup: name.into(), file: Some((name.into(), wav(2_000))) })
    }
}

#[test]
fn judging_and_starting_sounds_never_allocate() {
    // The counter itself works: a plain allocation is seen.
    let (_, seen) = count(|| std::hint::black_box(Vec::<u8>::with_capacity(64)));
    assert!(seen >= 1, "counter did not see an allocation: {seen}");

    let golden = root().join("reference/golden");
    let judge_file = parse_judge(&read_json(&golden.join("spinner_heavy.NM.mixed.judge.json"))).unwrap();
    let frames = parse_frames(&read_json(&golden.join("spinner_heavy.NM.mixed.frames.json"))).unwrap().frames;
    let inputs = replay_inputs_at(&frames, judge_file.passes.as_ref().unwrap());
    let bytes = std::fs::read(root().join("reference/maps/spinner_heavy.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());

    let plan = Arc::new(
        plan::build(&map, &Everything, PlanSettings { hitsound: 0.8, effect: 0.9, positional: 0.2, always_play_first_combo_break: true }).unwrap(),
    );
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 128, output_delay: Duration::from_millis(5) },
    );
    engine.load_music(wav(44_100 * 30)).unwrap();
    let (mut player, report) = SoundPlayer::load(&engine, Arc::clone(&plan)).unwrap();
    assert!(report.undecodable.is_empty(), "{:?}", report.undecodable);
    engine.play();
    let mut out = vec![0.0f32; 128 * 2];
    for _ in 0..50 {
        dev.step_into(&mut out);
    }

    let mut judge = Judge::new(Arc::clone(&map));
    let mut director = Director::new(Arc::clone(&map), Arc::clone(&plan));
    let mut raised: Vec<Judgement> = Vec::with_capacity(64);
    let mut sounds: Vec<TimedSound> = Vec::with_capacity(64);
    let warm = 600;
    let (mut heap, mut counted, mut events) = (0usize, 0usize, 0usize);
    for (n, f) in inputs.iter().enumerate() {
        let (_, calls) = count(|| {
            raised.clear();
            judge.update(f.time, Vec2::new(f.x, f.y), f.left, f.right, &mut raised);
            director.on_update(f.time, &judge, &raised, &mut sounds);
            player.apply(&engine, &sounds);
            events += sounds.len();
            sounds.clear();
        });
        // The audio callback runs outside the count: it has its own proof in osu-audio.
        dev.step_into(&mut out);
        if n >= warm {
            heap += calls;
            counted += 1;
        }
    }
    player.stop_all(&engine);
    let st = &player.stats;
    println!(
        "{counted} updates counted after a warm-up of {warm}: {heap} heap calls; {} one-shots and {} loops started, {} dropped, {} events",
        st.total_shots(),
        st.loops_started,
        st.dropped,
        events
    );
    assert!(st.total_shots() > 200 && st.loops_started > 5, "the replay made too few sounds to prove anything");
    assert_eq!(st.dropped, 0);
    assert_eq!(heap, 0, "the frame path touched the heap");
}

/// What the window owner does on every `CursorMoved` and `RedrawRequested` before the screens see the event: the
/// pointer and options-panel check, the settings check and the frame record of the stats overlay. None of it may
/// copy the settings or touch the heap while nothing changed.
#[test]
fn window_events_do_not_allocate_while_settings_are_unchanged() {
    use osu_app::{hub, settings};
    use std::time::Instant;
    // The settings go to a throw-away file, never to the player's own.
    let dir = tempfile::tempdir().unwrap();
    settings::set_file_for_tests(dir.path().join("settings.json"));
    let _ = settings::current();
    // What every event cost before: a full copy of the settings.
    let (_, copy_calls) = count(|| std::hint::black_box(settings::current()));
    println!("for comparison, settings::current() (the old per-event copy): {copy_calls} heap calls");
    assert!(copy_calls > 0);
    let mut watcher = settings::Watcher::new();
    hub::with(|h| h.pointer = [0.0, 0.0]);
    // Warm up (first use of the thread-local hub, the overlay's ring).
    let mut t = Instant::now();
    for _ in 0..10 {
        hub::with(|h| h.overlay.record(t, Instant::now()));
        t = Instant::now();
    }
    let (changed, calls) = count(|| {
        let mut changed = 0;
        for i in 0..10_000 {
            // CursorMoved
            let open = hub::with(|h| {
                h.pointer = [i as f32, 3.0];
                h.options.pointer_moved(h.pointer);
                h.options.is_open()
            });
            std::hint::black_box(open);
            changed += usize::from(watcher.poll().is_some());
            // RedrawRequested
            let now = Instant::now();
            hub::with(|h| h.overlay.record(now, now));
            changed += usize::from(watcher.poll().is_some());
        }
        changed
    });
    println!("20000 events: {calls} heap calls, {changed} settings copies");
    assert_eq!(changed, 0);
    assert_eq!(calls, 0, "an event with unchanged settings touched the heap");
    // A change is seen once, then quiet again.
    settings::update(|s| s.dim = (s.dim - 0.01).max(0.0));
    assert!(watcher.poll().is_some());
    assert!(watcher.poll().is_none());

    // The shown stats overlay in its default style (details beside the playfield): a frame between two refreshes of its numbers
    // (four a second) only draws the finished lines into a scene that is reused, so it must not touch the heap.
    assert!(!settings::full_stats(), "full diagnostics start off");
    let mut scene = osu_render::Scene::new();
    hub::with(|h| {
        h.pointer = [1500.0, 800.0];
        h.overlay.set_visible(true);
        for _ in 0..3 {
            scene.clear();
            h.overlay.paint(&mut scene, (1920, 1080), h.pointer);
        }
    });
    // a refresh (it rebuilds the lines) may fall inside a run on a loaded PC: the quiet run has to happen in one of three tries
    let mut best = usize::MAX;
    for _ in 0..3 {
        let ((), calls) = count(|| {
            for _ in 0..50 {
                scene.clear();
                hub::with(|h| h.overlay.paint(&mut scene, (1920, 1080), h.pointer));
            }
        });
        best = best.min(calls);
    }
    println!("50 stats overlay frames, details beside the playfield: {best} heap calls");
    assert_eq!(best, 0, "a stats overlay frame touched the heap");
    hub::with(|h| h.overlay.set_visible(false));
}

// ---- the frame path of the play screen ---------------------------------------------------------------------------

/// Where `compose` allocates, when `NO_ALLOC_TRACE` is set: the stack of each allocation, printed by the test.
static TRACE_ON: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static TRACES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Notes the stack of an allocation made while tracing (the counter is paused so the capture itself is not counted).
fn trace_here() {
    // At most 150 stacks are captured (a capture is slow); the first allocations of a frame are the telling ones.
    if TRACE_ON.load(Ordering::Relaxed) == 0 || TRACE_ON.fetch_add(1, Ordering::Relaxed) % 7 != 1 || TRACE_ON.load(Ordering::Relaxed) > 3000 {
        return;
    }
    let was = ARMED.try_with(|a| a.replace(false)).unwrap_or(false);
    if was {
        let bt = std::backtrace::Backtrace::force_capture().to_string();
        let lines: Vec<&str> = bt.lines().filter(|l| l.contains("osu_app::") || l.contains("osu_render::") || l.contains("osu_lazer::") || l.contains("osu_ui::")).take(5).collect();
        let key = lines.iter().map(|l| l.trim().split_once(": ").map_or(*l, |x| x.1)).collect::<Vec<_>>().join(" <- ");
        let _ = TRACES.try_with(|t| {
            if let Ok(mut t) = t.try_borrow_mut()
                && !t.contains(&key)
            {
                t.push(key);
            }
        });
        let _ = ARMED.try_with(|a| a.set(true));
    }
}

fn frame_inputs() -> Vec<(f64, osu_app::input::InputFrame)> {
    let mut v = Vec::new();
    for i in 0..400 {
        let t = f64::from(i) * 150.0;
        let a = f64::from(i) * 0.31;
        v.push((
            t,
            osu_app::input::InputFrame {
                cursor: [256.0 + 200.0 * a.cos() as f32, 192.0 + 150.0 * a.sin() as f32],
                mouse_seen: i % 7 != 0,
                z: i % 3 == 0,
                x: i % 5 == 0,
                mouse_left: false,
                mouse_right: false,
            },
        ));
    }
    v
}

/// `frame::compose` (the playfield, the cursor and its trail, the HUD with its counters, the hit error bar and the
/// practice read-outs) builds a scene without touching the heap once the scene has grown to the size of its busiest
/// frame: for the Argon look and for the user's legacy skin.
#[test]
fn composing_a_play_frame_never_allocates() {
    use osu_app::cursor::Trail;
    use osu_app::frame::compose;
    use osu_app::hud::{HudInfo, PracticeView};
    use osu_app::input::{Judging, WatchMode};
    use osu_app::playfield::{DrawCtx, Playfield};
    use osu_app::skin::Assets;
    use osu_render::{RenderConfig, Renderer, Scene};

    let bytes = std::fs::read(root().join("reference/maps/long_hard.osu")).unwrap();
    let map = load_playable(&bytes, &Mods::none()).unwrap();
    // The fonts and the skin need a renderer; without a GPU the test still covers the built-in text.
    let mut renderer = pollster::block_on(Renderer::new_offscreen(1280, 960, RenderConfig::default())).ok();
    let assets = match renderer.as_mut() {
        Some(r) => Assets::load(r),
        None => Assets::default(),
    };
    let legacy = renderer.as_mut().and_then(|r| match osu_app::legacy::load(r, None) {
        Ok(osu_app::legacy::Selection::Legacy(l)) => Some(l),
        _ => None,
    });
    println!("renderer: {}, legacy skin: {}", renderer.is_some(), legacy.as_ref().map_or("none (Argon only)".to_string(), |l| l.name.clone()));
    let tracing = std::env::var_os("NO_ALLOC_TRACE").is_some();
    TRACE_ON.store(usize::from(tracing), Ordering::Relaxed);

    let mut failures = Vec::new();
    for use_legacy in [false, true] {
        if use_legacy && legacy.is_none() {
            continue;
        }
        TRACE_ON.store(usize::from(tracing), Ordering::Relaxed);
        let mut pf = Playfield::new(map.clone());
        if use_legacy && let Some(l) = &legacy {
            pf.recolour(l);
        }
        let judge: Box<dyn Judging> = Box::new(WatchMode::new(&map));
        let mut scene = Scene::new();
        let mut trail = Trail::new();
        let inputs = frame_inputs();
        let end = pf.end_ms();
        let practice = PracticeView {
            loop_a: Some(20_000.0),
            loop_b: Some(60_000.0),
            attempts: 3,
            notice: Some(("AR 9.5".into(), 400.0)),
            show_ur: true,
            fail_on: true,
            mouse_buttons: true,
            ..Default::default()
        };
        let board: std::sync::Arc<[(u64, u32)]> = std::sync::Arc::from(vec![(900_000u64, 300u32), (400_000, 120), (1_000, 5)]);
        let ctx = DrawCtx { assets: &assets, judge: judge.as_ref(), legacy: if use_legacy { legacy.as_deref() } else { None } };
        let run = |count_it: bool, pf: &mut Playfield, scene: &mut Scene, trail: &mut Trail| -> usize {
            let mut heap = 0;
            for (n, (t, input)) in inputs.iter().enumerate() {
                let t = (*t * end / 60_000.0).min(end + 500.0);
                // The trail is fed outside the count: it has its own test.
                trail.push(t, input.cursor, 1.0);
                let info = HudInfo {
                    fail_ms: None,
                    time_ms: t,
                    rate: 1.0,
                    paused: n % 50 == 49,
                    fps: 240.0,
                    frame_ms: 4.2,
                    window: [1280.0, 960.0],
                    offset_ms: -3.0,
                    offset_age_ms: Some(200.0),
                    auto: false,
                    debug: n % 9 == 0,
                    practice: practice.clone(),
                    keys: osu_app::legacy::overlay::KeyOverlay::new(),
                    mods: { let mut m = osu_app::legacy::overlay::ModList::default(); m.push("AT"); m.push("HD"); m },
                    board: Some(board.clone()),
                };
                if count_it {
                    let (_, calls) = count(|| compose(scene, pf, t, input, trail, &info, &ctx, None, None));
                    heap += calls;
                } else {
                    compose(scene, pf, t, input, trail, &info, &ctx, None, None);
                }
            }
            heap
        };
        // Two warm-up passes over the whole map (the scene and the playfield's caches grow to their largest).
        run(false, &mut pf, &mut scene, &mut trail);
        run(false, &mut pf, &mut scene, &mut trail);
        let heap = run(true, &mut pf, &mut scene, &mut trail);
        let look = if use_legacy { "legacy" } else { "Argon" };
        println!("{look} look: 400 frames composed, {heap} heap calls");
        if tracing {
            TRACES.with(|t| {
                for s in t.borrow_mut().drain(..) {
                    println!("  alloc site ({look}): {s}");
                }
            });
        }
        if heap != 0 {
            failures.push(format!("{look}: {heap}"));
        }
    }
    assert!(failures.is_empty(), "composing a frame touched the heap: {failures:?}");
}

/// lazer's HUD in a play (`LazerHud::update` and `compose` with it): a frame that shows nothing new touches the heap not at all
/// (the play stopped mid-map: the same state frame after frame, a play's frames at 4 ms steps with no input and no new second on
/// the song clock), and a play of frames 4 ms apart allocates only in frames where something shown changes (a number, a time).
/// The text of a counter is laid out again when it changes, which allocates in osu-ui; that is not steady state.
#[test]
fn a_frame_with_lazers_hud_that_changes_nothing_never_allocates() {
    use osu_app::cursor::Trail;
    use osu_app::frame::compose;
    use osu_app::hud::{HudInfo, PracticeView};
    use osu_app::input::{InputFrame, Judging};
    use osu_app::lazer_hud::{LazerHud, PlayView};
    use osu_app::legacy::overlay::{KeyOverlay, ModList};
    use osu_app::play::PlayMode;
    use osu_app::playfield::{DrawCtx, Playfield};
    use osu_app::skin::Assets;
    use osu_lazer::hud::HudSkin;
    use osu_render::Scene;

    let bytes = std::fs::read(root().join("reference/maps/long_hard.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let assets_dir = osu_app::skin::asset_dir().expect("lazer's extracted resources: set OSU_RS_ASSETS to the .assets/lazer folder");
    let assets = Assets::default();
    let mods = Mods::none();
    let window = [1280.0f32, 960.0];
    TRACE_ON.store(usize::from(std::env::var_os("NO_ALLOC_TRACE").is_some()), Ordering::Relaxed);
    let mut failures = Vec::new();
    for skin in [HudSkin::Argon, HudSkin::Triangles] {
        let mut hud = LazerHud::load(&assets_dir).expect("lazer's HUD fonts and textures");
        hud.begin_play(skin);
        let mut pf = Playfield::new((*map).clone());
        let mut play = PlayMode::new(Arc::clone(&map));
        let mut scene = Scene::new();
        let trail = Trail::new();
        let keys = KeyOverlay::new();
        let input = InputFrame { cursor: [256.0, 192.0], mouse_seen: true, ..InputFrame::default() };
        let mut frame = |t: f64, play: &mut PlayMode, hud: &mut LazerHud, pf: &mut Playfield, scene: &mut Scene| {
            play.frame(t, &input);
            let info = HudInfo {
                fail_ms: None,
                time_ms: t,
                rate: 1.0,
                paused: false,
                fps: 240.0,
                frame_ms: 4.2,
                window,
                offset_ms: 0.0,
                offset_age_ms: None,
                auto: false,
                debug: false,
                practice: PracticeView::default(),
                keys,
                mods: ModList::default(),
                board: None,
            };
            hud.update(play, &PlayView { pf, t, input: &input, keys: &keys, window, mods: &mods, rate: mods.rate, auto: false, hold: Default::default() });
            let ctx = DrawCtx { assets: &assets, judge: &*play, legacy: None };
            compose(scene, pf, t, &input, &trail, &info, &ctx, Some(hud), None);
        };
        // A play: the lead-in and the first object, 4 ms apart, then the same instant over and over.
        let first = map.objects[0].start_time;
        let start = first - 3000.0;
        let play_of = |play: &mut PlayMode, hud: &mut LazerHud, pf: &mut Playfield, scene: &mut Scene, frame: &mut dyn FnMut(f64, &mut PlayMode, &mut LazerHud, &mut Playfield, &mut Scene)| {
            let mut t = start;
            while t < first + 600.0 {
                frame(t, play, hud, pf, scene);
                t += 4.0;
            }
        };
        play_of(&mut play, &mut hud, &mut pf, &mut scene, &mut frame);
        play.reset();
        play_of(&mut play, &mut hud, &mut pf, &mut scene, &mut frame);
        play.reset();
        // the third play: the first frame builds the HUD
        let t_end = first + 600.0;
        frame(start, &mut play, &mut hud, &mut pf, &mut scene);
        let mut t = start + 4.0;
        let (mut frames, mut dirty) = (0usize, 0usize);
        while t < t_end {
            let (_, calls) = count(|| frame(t, &mut play, &mut hud, &mut pf, &mut scene));
            frames += 1;
            dirty += usize::from(calls > 0);
            t += 4.0;
        }
        println!("{skin:?} HUD: {frames} frames of 4 ms, {dirty} of them allocated (a number or a time shown changed)");
        // the same instant again: nothing changes
        let heap: usize = (0..200).map(|_| count(|| frame(t_end, &mut play, &mut hud, &mut pf, &mut scene)).1).skip(2).sum();
        println!("{skin:?} HUD: 198 identical frames, {heap} heap calls");
        if heap != 0 {
            failures.push(format!("{skin:?}: {heap}"));
        }
        if std::env::var_os("NO_ALLOC_TRACE").is_some() {
            TRACES.with(|t| {
                for s in t.borrow_mut().drain(..) {
                    println!("  alloc site ({skin:?} HUD): {s}");
                }
            });
        }
    }
    assert!(failures.is_empty(), "an unchanged frame with lazer's HUD touched the heap: {failures:?}");
}

// ---- the main menu's sounds and levels -------------------------------------------------------------------------

/// What the menu does every frame while its music plays and a UI sound is asked for now and then: the song select's and the main menu's
/// sample bank plays a pitched sample (after the first load of its file), the meter is read and handed to the logo's beat source, and
/// the sound callback mixes the pitched voices and fills the meter's ring. Neither side may touch the heap.
#[test]
fn pitched_ui_sounds_and_the_music_meter_never_allocate() {
    use osu_app::lazer_menu::set_levels;
    use osu_app::lazer_select::SampleBank;
    use osu_audio::MusicLevels;
    use osu_lazer::main_menu::BeatSource;
    use osu_lazer::song_select::host::HostSample;

    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("Samples.SongSelect.select-difficulty.wav"), wav(3_000)).unwrap();
    std::fs::write(dir.path().join("Samples.UI.default-hover.wav"), wav(1_500)).unwrap();
    let (engine, mut dev) = AudioEngine::new_fake(
        AudioConfig::default(),
        FakeDeviceConfig { sample_rate: 48_000, channels: 2, buffer_frames: 128, output_delay: Duration::from_millis(5) },
    );
    engine.load_music(wav(44_100 * 30)).unwrap();
    engine.play();
    let mut bank = SampleBank::new(Some(dir.path().to_path_buf()));
    let names = ["SongSelect/select-difficulty", "UI/default-hover"];
    // the requests are made outside the count (the menu gets them from its own events)
    let asks: Vec<HostSample> = (0..22u32).map(|i| HostSample { name: names[(i % 2) as usize].into(), frequency: 0.9 + f64::from(i % 11) * 0.02, volume: 1.0, balance: 0.0 }).collect();
    let sample = |i: u32| &asks[(i % 22) as usize];
    let mut out = vec![0.0f32; 128 * 2];
    let mut src = BeatSource::default();
    let mut levels = MusicLevels::default();
    // warm-up: the files load, the meter's tables and the beat source's bins are made
    for i in 0..4 {
        bank.play(&engine, sample(i));
        dev.step_into(&mut out);
    }
    for _ in 0..100 {
        dev.step_into(&mut out);
    }
    engine.music_levels(&mut levels);
    set_levels(&mut src, &levels);

    let (mut game, mut callback) = (0usize, 0usize);
    for i in 0..2_000u32 {
        let (_, g) = count(|| {
            bank.play(&engine, sample(i));
            engine.music_levels(&mut levels);
            set_levels(&mut src, &levels);
        });
        game += g;
        callback += count(|| dev.step_into(&mut out)).1;
    }
    println!("pitched UI sounds and meter: game thread {game} heap calls, sound callback {callback}; logo amplitude {:.3}", src.amplitudes.maximum);
    assert!(src.amplitudes.maximum > 0.01 && src.frequency_amplitudes.iter().any(|v| *v > 0.001), "the meter saw nothing");
    assert_eq!(game, 0, "a pitched UI sound or a meter read touched the heap");
    assert_eq!(callback, 0, "the sound callback touched the heap with pitched voices and the meter");
}

/// The per-frame settings reads on `App::frame` (`tick_retry_hold`, `retry_hold_fade`, `compose`) and
/// `Args::active_cap` on both screens must stay lock-free and heap-free: cloning `Settings` on any of them
/// allocates its `String` fields and fails this test.
#[test]
fn gameplay_frame_settings_and_compose_never_allocate() {
    use osu_app::app::{retry_hold_fade, tick_retry_hold};
    use osu_app::cursor::Trail;
    use osu_app::frame::compose;
    use osu_app::hud::{HudInfo, PracticeView};
    use osu_app::input::{Judging, WatchMode};
    use osu_app::play_keys::RetryHold;
    use osu_app::playfield::{DrawCtx, Playfield};
    use osu_app::skin::Assets;
    use osu_render::Scene;

    let args = osu_app::args::parse(std::iter::empty()).unwrap();
    // Warm up the OnceLock settings cell before arming the allocator counter.
    let _ = (osu_app::settings::hold_delay(), osu_app::settings::frame_limit(), osu_app::settings::dim(), osu_app::settings::lighten_during_breaks(), osu_app::settings::presentation());

    let bytes = std::fs::read(root().join("reference/maps/long_hard.osu")).unwrap();
    let map = load_playable(&bytes, &Mods::none()).unwrap();
    let assets = Assets::default();
    let mut pf = Playfield::new(map.clone());
    let judge: Box<dyn Judging> = Box::new(WatchMode::new(&map));
    let mut scene = Scene::new();
    let mut trail = Trail::new();
    let inputs = frame_inputs();
    let end = pf.end_ms();
    let ctx = DrawCtx { assets: &assets, judge: judge.as_ref(), legacy: None };
    let mut retry_hold = RetryHold::default();

    let mut run = |count_it: bool| -> usize {
        let mut heap = 0;
        for (n, (t, input)) in inputs.iter().enumerate() {
            let t = (*t * end / 60_000.0).min(end + 500.0);
            trail.push(t, input.cursor, 1.0);
            if n == 10 {
                retry_hold.press(t, osu_app::settings::hold_delay());
            } else if n == 12 {
                retry_hold.release_with(t, osu_app::settings::hold_delay());
            }
            let info = HudInfo {
                fail_ms: None,
                time_ms: t,
                rate: 1.0,
                paused: false,
                fps: 240.0,
                frame_ms: 4.2,
                window: [1280.0, 960.0],
                offset_ms: 0.0,
                offset_age_ms: None,
                auto: false,
                debug: false,
                practice: PracticeView::default(),
                keys: osu_app::legacy::overlay::KeyOverlay::new(),
                mods: osu_app::legacy::overlay::ModList::default(),
                board: None,
            };
            let mut step = || {
                let _ = tick_retry_hold(&mut retry_hold, true, t);
                compose(&mut scene, &mut pf, t, input, &trail, &info, &ctx, None, None);
                let _ = retry_hold_fade(&retry_hold, t);
                let _ = args.active_cap();
            };
            if count_it {
                heap += count(step).1;
            } else {
                step();
            }
        }
        heap
    };

    // Warm up caches across the map twice.
    run(false);
    run(false);
    let heap = run(true);
    println!("gameplay frame settings + compose: 400 frames, {heap} heap calls");
    assert_eq!(heap, 0, "gameplay frame settings/compose path touched the heap");
}

/// Frames of every screen scaling mode (lazer's `ScalingContainer`): setting this frame's rectangles, the overlays' scenes (`under`,
/// `over`) and the scene side of drawing must not touch the heap once warm. The renderer's own calls into wgpu allocate (the command
/// encoder and its passes), so its count is printed per mode.
#[test]
fn screen_scaling_frames_never_allocate_in_every_mode() {
    use osu_lazer::screen_scaling::{self as ss, Config, ScalingMode};
    use osu_render::{RenderConfig, Renderer, Scene};

    let Ok(mut r) = pollster::block_on(Renderer::new_offscreen(640, 480, RenderConfig::default())) else {
        return;
    };
    let mut scene = Scene::new();
    let compose = |scene: &mut Scene, i: usize| {
        scene.clear();
        scene.set_window_space(true);
        for k in 0..16 {
            let x = (k * 20 + i % 5) as f32;
            scene.rect([x, x], [16.0, 16.0], [0.2, 0.6, 0.9, 1.0]);
        }
    };
    for mode in [ScalingMode::Off, ScalingMode::Everything, ScalingMode::ExcludeOverlays, ScalingMode::Gameplay] {
        ss::set(Config { mode, size: [0.8, 0.8], pos: [0.5, 0.5], dim: 0.9 });
        let size = r.surface_size();
        for i in 0..12 {
            osu_app::scaling::update(size);
            compose(&mut scene, i);
            osu_app::hub::paint(&mut scene, &mut r);
            r.render(&scene).expect("render");
        }
        let (mut prep, mut render) = (0, 0);
        for i in 0..20 {
            prep += count(|| {
                osu_app::scaling::update(size);
                compose(&mut scene, i);
                osu_app::hub::paint(&mut scene, &mut r);
            })
            .1;
            render += count(|| {
                r.render(&scene).expect("render");
            })
            .1;
        }
        println!("{mode:?}: scene side {prep} heap calls, render {render} heap calls over 20 frames");
        assert_eq!(prep, 0, "{mode:?}: the scene side of a frame touched the heap");
    }
    ss::set(Config { mode: ScalingMode::Off, size: [0.8, 0.8], pos: [0.5, 0.5], dim: 0.9 });
    osu_app::scaling::update(r.surface_size());
}

/// The raw-input queue and the drain buffer: 1,022 moves and one press (which adds a position entry and itself, 1,024
/// in all) fill the drain buffer exactly and never grow it; pushing and popping never touch the heap.
#[test]
fn raw_input_queue_and_drain_buffer_never_allocate() {
    use osu_app::rawinput::{push_event, Overflow, RawEvent, RawKind, DRAIN_BATCH, QUEUE_CAPACITY};
    use osu_app::timed::Button;
    let (mut p, mut c) = rtrb::RingBuffer::<RawEvent>::new(QUEUE_CAPACITY);
    let o = Overflow::default();
    let mut buf: Vec<RawEvent> = Vec::with_capacity(DRAIN_BATCH);
    let cap = buf.capacity();
    let (_, calls) = count(|| {
        for i in 0..1022 {
            push_event(&mut p, &o, RawEvent { qpc: i, kind: RawKind::Move { client: [i as f32, 0.0], delta: None } });
        }
        push_event(&mut p, &o, RawEvent { qpc: 2000, kind: RawKind::Button { button: Button::Z, down: true, client: [5, 6] } });
        while buf.len() + 2 <= DRAIN_BATCH {
            let Ok(e) = c.pop() else { break };
            if let RawKind::Button { client, .. } = e.kind {
                buf.push(RawEvent { qpc: e.qpc, kind: RawKind::Move { client: client.map(|v| v as f32), delta: None } });
            }
            buf.push(e);
        }
    });
    assert_eq!(buf.len(), 1024, "all of it fits");
    assert_eq!(buf.capacity(), cap);
    assert_eq!(calls, 0, "no heap call");
}

/// Mouse presses/releases and overlay checks during gameplay after a pause/resume cycle must not allocate.
#[test]
fn mouse_releases_after_pause_never_allocate() {
    use osu_app::input::InputFrame;
    use osu_app::lazer_play::{route_overlay_key, OverlayKeyState, PlayMenuEvent, PlayMenus};
    use osu_app::play::PlayMode;
    use osu_app::timed::{Button, Feeder, InputKind, TimedInput};
    use osu_lazer::overlay::PlayInfo;
    use osu_render::FontStore;
    use winit::keyboard::KeyCode;

    let Some(assets) = osu_app::skin::asset_dir() else { return };
    let bytes = std::fs::read(root().join("reference/maps/catmull.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    let (audio, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let mut menus = PlayMenus::new(FontStore::new(100.0), &assets, [1366.0, 768.0], None, None);
    let mut play = PlayMode::new(map);
    let mut feeder = Feeder::new();
    let mut input = InputFrame::default();
    let mut menu_events: Vec<PlayMenuEvent> = Vec::with_capacity(8);

    // Pause, open resume, confirm with MouseLeft, and close overlays.
    let target = [683.0_f32, 384.0];
    feeder.pause(&input);
    menus.show_pause(0, PlayInfo { progress: None, accuracy: None });
    menus.frame_into(&audio, &mut menu_events);
    menus.show_resume(target, target, 1.0, [false; 4]);
    assert!(menus.resume_button(Button::MouseLeft, true, true));
    input.mouse_left = true;
    menus.hide_all();
    feeder.resume_from_pause(&mut play, &input);

    // Warm up one mouse release + frame after resume, and let the 700ms overlay fade finish.
    feeder.event(
        &mut play,
        &mut input,
        &TimedInput { time_ms: 100.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
        true,
    );
    std::thread::sleep(Duration::from_millis(720));
    menus.frame_into(&audio, &mut menu_events);
    assert!(!menus.needs_frame(), "menus must be idle once fade-out finishes");

    let (_, calls) = count(|| {
        for i in 0..20 {
            let t = 200.0 + i as f64 * 20.0;
            feeder.event(
                &mut play,
                &mut input,
                &TimedInput { time_ms: t, kind: InputKind::Button { button: Button::MouseLeft, down: true }, stamp_qpc: 0 },
                true,
            );
            feeder.event(
                &mut play,
                &mut input,
                &TimedInput { time_ms: t + 5.0, kind: InputKind::Button { button: Button::MouseLeft, down: false }, stamp_qpc: 0 },
                true,
            );
            let state = OverlayKeyState {
                overlay_up: false,
                resume_wait: false,
                in_pause_phase: false,
                pause_key: KeyCode::Escape,
                fail_animating: false,
            };
            let _ = route_overlay_key(Some(&mut menus), state, KeyCode::KeyZ, false, false);
            if menus.needs_frame() {
                menus.frame_into(&audio, &mut menu_events);
            }
            feeder.frame(&mut play, &input, t + 10.0);
        }
    });
    assert_eq!(calls, 0, "gameplay mouse releases after pause touched the heap ({calls} calls)");
}

#[test]
fn pp_feed_never_allocates_in_steady_play() {
    use osu_app::lazer_hud::PpFeed;
    use osu_lazer::hud::HudJudgement;

    let bytes: Arc<[u8]> = std::fs::read(root().join("reference/maps/repeat_sliders.osu")).unwrap().into();
    let map = load_playable(&bytes, &Mods::none()).unwrap();
    let end_times: Arc<[f64]> = map.objects.iter().map(|o| o.end_time).collect();
    let mut feed = PpFeed::start_test(Arc::clone(&bytes), Arc::clone(&end_times), 1.0, false).expect("pp feed");

    let j = HudJudgement {
        result: osu_judge::HitResult::Great,
        time_offset: 0.0,
        applied_at: 100.0,
        has_hit_window: true,
        health_change: 0.0,
        object_end_time: end_times[0],
        score: osu_judge::JudgementScore { max_combo: 1, great: 1, accuracy: 1.0, ..Default::default() },
    };
    let batch = [j; 300];
    // Warm up one call.
    let _ = feed.update_test(&batch[..1]);

    // Sending 300 judgements in one frame (>256 old VecDeque cap) must not allocate on the frame thread.
    let (_, calls) = count(|| {
        let _ = feed.update_test(&batch);
    });
    assert_eq!(calls, 0, "PpFeed::update touched the heap for 300 judgements ({calls} calls)");
}

/// An 8 kHz flood fed the way the raw drain feeds it (one batch per frame) and the way the winit route
/// feeds it (one event at a time): steady-state judging of moves and clicks touches no heap. Each shape
/// plays the whole script once uncounted first (capacities, lazy statics), then counted after a reset.
#[test]
fn retry_and_seek_after_playing_circles_a_slider_and_a_spinner_never_allocate() {
    use osu_app::input::{InputFrame, Judging};
    use osu_app::play::PlayMode;
    use std::fmt::Write;

    let mut text = String::from(
        "osu file format v14\n\n[Difficulty]\nSliderMultiplier:1.4\nSliderTickRate:1\n\n[TimingPoints]\n0,500,4,1,0,100,1,0\n\n[HitObjects]\n",
    );
    for i in 0..64 {
        writeln!(text, "256,192,{},1,0", 1000 + i * 50).unwrap();
    }
    text.push_str("128,192,5000,2,0,L|268:192,1,140\n256,192,6000,8,0,7000\n");
    let map = Arc::new(load_playable(text.as_bytes(), &Mods::none()).unwrap());
    let mut play = PlayMode::new(map);
    let input = InputFrame::default();
    for retry in [true, false] {
        for t in (0..=7500).step_by(4) {
            play.frame(f64::from(t), &input);
        }
        assert_eq!(play.played_judgements().iter().filter(|j| j.nested_index.is_none()).count(), 66);
        let (_, calls) = count(|| if retry { play.reset() } else { play.seek(0.0) });
        assert_eq!(calls, 0, "retry={retry}");
        assert!(play.played_judgements().is_empty());
    }
}

#[test]
fn input_flood_at_8_per_ms_never_allocates() {
    use osu_app::input::{InputFrame, Judging};
    use osu_app::play::PlayMode;
    use osu_app::timed::{Button, Feeder, InputKind, TimedInput};

    let bytes = std::fs::read(root().join("reference/maps/catmull.osu")).unwrap();
    let map = Arc::new(load_playable(&bytes, &Mods::none()).unwrap());
    // 10 s of moves at 8 per ms over the playfield, clicks on the notes inside the window.
    let mut events: Vec<TimedInput> = (0..80_000).map(|k| TimedInput {
        time_ms: 5000.0 + k as f64 * 0.125,
        kind: InputKind::Move { cursor: [((k * 7) % 512) as f32, ((k * 3) % 384) as f32] },
        stamp_qpc: 0,
    }).collect();
    for o in &map.objects {
        if (5000.0..15000.0).contains(&o.start_time) {
            events.push(TimedInput { time_ms: o.start_time, kind: InputKind::Move { cursor: [o.position.x, o.position.y] }, stamp_qpc: 0 });
            events.push(TimedInput { time_ms: o.start_time, kind: InputKind::Button { button: Button::Z, down: true }, stamp_qpc: 0 });
            events.push(TimedInput { time_ms: o.start_time + 20.0, kind: InputKind::Button { button: Button::Z, down: false }, stamp_qpc: 0 });
        }
    }
    events.sort_by(|a, b| a.time_ms.total_cmp(&b.time_ms));

    fn play_script(play: &mut PlayMode, feeder: &mut Feeder, input: &mut InputFrame, events: &[TimedInput], single: bool) {
        let mut next = 0;
        let mut ft = 5000.0;
        while ft <= 15000.0 {
            let upto = events[next..].partition_point(|e| e.time_ms <= ft) + next;
            if single {
                for e in &events[next..upto] {
                    feeder.run(play, input, std::slice::from_ref(e), true, |_, _, _, _| {});
                }
            } else {
                feeder.run(play, input, &events[next..upto], true, |_, _, _, _| {});
            }
            next = upto;
            feeder.frame(play, input, ft);
            ft += 1000.0 / 60.0;
        }
    }

    for single in [false, true] {
        let mut play = PlayMode::new(Arc::clone(&map));
        let mut feeder = Feeder::new();
        let mut input = InputFrame::default();
        play_script(&mut play, &mut feeder, &mut input, &events, single);
        play.reset();
        feeder.reset();
        input = InputFrame::default();
        TRACE_ON.store(1, Ordering::Relaxed);
        let (_, calls) = count(|| play_script(&mut play, &mut feeder, &mut input, &events, single));
        TRACE_ON.store(0, Ordering::Relaxed);
        let traces = TRACES.with(|t| t.borrow().join(" | "));
        assert_eq!(calls, 0, "8/ms flood (single={single}) touched the heap ({calls} calls): {traces}");
    }
}

fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("CARGO_MANIFEST_DIR").map_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")), std::path::PathBuf::from)
}

/// The rest of `App::frame` around the playfield and HUD (outside both): the track effects, the hub feeds
/// (audio, tablet, input delay) and `paint_host` with every overlay hidden, the music gate once the decode
/// is complete, the idle offset flush with nothing dirty, the scaling previews with scaling off, the
/// screenshot hooks with no shot wanted, the GPU crash guard on a presented frame, and the replay hit-error
/// readout with no analysis. In steady play (nothing changed, nothing queued) none of it may touch the heap.
/// (`App::frame` itself and its input drain need a window; the drain queue and buffer have their own test
/// above, and the judge/sound/compose parts theirs.)
#[test]
fn the_frames_outer_path_never_allocates_in_steady_play() {
    use osu_app::sounds::AudioSettings;
    use std::time::Duration;

    let dir = tempfile::tempdir().unwrap();
    osu_app::settings::set_file_for_tests(dir.path().join("settings.json"));
    let _ = osu_app::settings::current();

    let (engine, _dev) = AudioEngine::new_fake(AudioConfig::default(), FakeDeviceConfig::default());
    let mut renderer = match pollster::block_on(osu_render::Renderer::new_offscreen(640, 480, osu_render::RenderConfig::default())) {
        Ok(r) => r,
        Err(_) => return,
    };
    let mut scene = osu_render::Scene::new();
    let mut gate = osu_app::music_gate::MusicGate::new(true, 0.0);
    let mut offsets = osu_app::offsets::OffsetStore::default();
    let mut replay_stats = osu_app::replay_stats::ReplayStatsHolder::default();
    let settings = AudioSettings::default();
    let presented = osu_render::FrameStats { presented: true, ..Default::default() };

    // Warm up every lazy cell (hub, changelog/updater state, options, gate, scaling statics) uncounted.
    osu_app::hub::with(|h| h.overlay.set_visible(false));
    for _ in 0..3 {
        osu_app::track_fx::forget_sent();
        osu_app::track_fx::set_hold_progress(Some(0.0));
        osu_app::track_fx::apply(&engine);
        osu_app::track_fx::set_volumes(&engine, &settings);
        osu_app::hub::feed_audio(&engine, 1000.0, 1.0, true);
        osu_app::hub::feed_tablet(0);
        osu_app::hub::feed_input_delay(1.0);
        osu_app::scaling::paint_preview(&mut scene, (640, 480));
        osu_app::scaling::paint_backdrop(&mut scene, (640, 480), |_, _, _| None);
        osu_app::hub::paint_host(&mut scene, &mut renderer);
        osu_app::screenshot::before_frame(&mut renderer);
        osu_app::screenshot::after_frame(&mut renderer);
        osu_app::gpu_guard::frame_drawn(&presented, &renderer);
        let _ = gate.poll(&engine, true);
        offsets.flush_if_idle(Duration::from_millis(1));
        replay_stats.paint(&mut scene, [640.0, 480.0], [0.0, 0.0], 1000.0);
        scene.clear();
    }
    osu_app::track_fx::set_hold_progress(None);
    osu_app::track_fx::apply(&engine);

    let (_, calls) = count(|| {
        for i in 0..200 {
            let t = 1000.0 + i as f64;
            osu_app::track_fx::set_hold_progress(None);
            osu_app::track_fx::apply(&engine);
            osu_app::track_fx::set_volumes(&engine, &settings);
            osu_app::hub::feed_audio(&engine, t, 1.0, true);
            osu_app::hub::feed_tablet(i);
            osu_app::hub::feed_input_delay(1.0);
            osu_app::scaling::paint_preview(&mut scene, (640, 480));
            osu_app::scaling::paint_backdrop(&mut scene, (640, 480), |_, _, _| None);
            osu_app::hub::paint_host(&mut scene, &mut renderer);
            osu_app::screenshot::before_frame(&mut renderer);
            osu_app::screenshot::after_frame(&mut renderer);
            osu_app::gpu_guard::frame_drawn(&presented, &renderer);
            let _ = gate.poll(&engine, true);
            offsets.flush_if_idle(Duration::from_millis(1));
            replay_stats.paint(&mut scene, [640.0, 480.0], [0.0, 0.0], t);
            scene.clear();
        }
    });
    println!("200 outer-path frames (track fx, hub feeds/paints, gate, offsets, scaling, screenshot, gpu guard, replay readout): {calls} heap calls");
    assert_eq!(calls, 0, "the frame path outside the playfield and HUD touched the heap");
}

#[test]
fn frame_diagnostics_do_not_allocate_while_filling_or_replacing_the_slow_frames() {
    use std::time::{Duration, Instant};
    let mut diag = osu_app::diag::PlayDiag::default();
    diag.begin();
    let mut t = Instant::now();
    let frame = osu_render::FrameStats { presented: true, ..Default::default() };
    let (_, calls) = count(|| {
        for i in 0..256 {
            let elapsed = Duration::from_micros(1001 + i);
            diag.render_phases(&frame);
            diag.render_return(t, t, t + elapsed, &frame);
            diag.frame_work(elapsed);
            t += elapsed;
        }
    });
    assert_eq!(calls, 0);
    let json = diag.to_json();
    assert_eq!(json["present_return_interval"]["count"], 255);
    assert_eq!(json["slow_frames"]["count"], 256);
}
