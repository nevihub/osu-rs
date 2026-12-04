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

static HEAP_CALLS: AtomicUsize = AtomicUsize::new(0);

thread_local! {
    static ARMED: Cell<bool> = const { Cell::new(false) };
}

fn note() {
    if ARMED.try_with(Cell::get).unwrap_or(false) {
        HEAP_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

// SAFETY: forwards to the system allocator unchanged.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        note();
        unsafe { System.alloc(l) }
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        note();
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, n: usize) -> *mut u8 {
        note();
        unsafe { System.realloc(p, l, n) }
    }
}

#[global_allocator]
static A: Counting = Counting;

fn count<R>(f: impl FnOnce() -> R) -> (R, usize) {
    HEAP_CALLS.store(0, Ordering::SeqCst);
    ARMED.with(|a| a.set(true));
    let r = f();
    ARMED.with(|a| a.set(false));
    (r, HEAP_CALLS.load(Ordering::SeqCst))
}

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().expect("repo root")
}

fn read_json(p: &Path) -> serde_json::Value {
    serde_json::from_str(&std::fs::read_to_string(p).unwrap_or_else(|e| panic!("{}: {e}", p.display()))).unwrap()
}

fn wav(frames: usize) -> Vec<u8> {
    let data = frames * 8;
    let mut o = Vec::new();
    o.extend_from_slice(b"RIFF");
    o.extend_from_slice(&(36 + data as u32).to_le_bytes());
    o.extend_from_slice(b"WAVEfmt ");
    o.extend_from_slice(&16u32.to_le_bytes());
    o.extend_from_slice(&3u16.to_le_bytes());
    o.extend_from_slice(&2u16.to_le_bytes());
    o.extend_from_slice(&44_100u32.to_le_bytes());
    o.extend_from_slice(&(44_100u32 * 8).to_le_bytes());
    o.extend_from_slice(&8u16.to_le_bytes());
    o.extend_from_slice(&32u16.to_le_bytes());
    o.extend_from_slice(b"data");
    o.extend_from_slice(&(data as u32).to_le_bytes());
    for i in 0..frames {
        let v = (i as f32 * 0.05).sin() * 0.2;
        o.extend_from_slice(&v.to_le_bytes());
        o.extend_from_slice(&v.to_le_bytes());
    }
    o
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
