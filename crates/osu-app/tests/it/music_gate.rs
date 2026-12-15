use osu_app::music_gate::*;
use osu_audio::MusicProgress;
use std::cell::{Cell, RefCell};

/// A clock that only moves while playing, and a decode that is done when the test says so.
struct Fake {
    pos: Cell<f64>,
    playing: Cell<bool>,
    progress: RefCell<MusicProgress>,
    lowest_seen: Cell<f64>,
}

impl Fake {
    fn new() -> Self {
        Fake {
            pos: Cell::new(0.0),
            playing: Cell::new(false),
            progress: RefCell::new(MusicProgress { complete: false, frames: 0, duration_ms: 200_000.0, error: None }),
            lowest_seen: Cell::new(f64::MAX),
        }
    }
    /// One frame of real time: the clock runs only while playing.
    fn tick(&self, ms: f64) {
        if self.playing.get() {
            self.pos.set(self.pos.get() + ms);
        }
    }
    fn finish(&self) {
        self.progress.borrow_mut().complete = true;
    }
}

impl MusicSource for Fake {
    fn seek(&self, a: f64) {
        self.pos.set(a);
    }
    fn play(&self) {
        self.playing.set(true);
    }
    fn pause(&self) {
        self.playing.set(false);
    }
    fn music_progress(&self) -> Option<MusicProgress> {
        Some(self.progress.borrow().clone())
    }
}

#[test]
fn a_seek_into_undecoded_music_holds_the_clock_at_the_target_until_the_decode_finishes() {
    let fake = Fake::new();
    let mut gate = MusicGate::new(false, 1000.0);
    // Load started at 1000 ms, playing inside the head.
    fake.pos.set(1000.0);
    fake.play();
    assert!(gate.ready_at(1000.0));
    assert!(!gate.ready_at(60_000.0), "far past the head is not decoded");
    assert!(!gate.ready_at(500.0), "before the load's start is not decoded");
    assert!(gate.ready_at(-2000.0), "lead-in before the track is silence and needs no decode");

    let target = 60_000.0;
    assert!(gate.seek(&fake, target, true), "the seek must start a wait");
    assert!(gate.waiting());
    // Many frames pass while the decode is still running: the clock stays exactly at the target.
    for _ in 0..100 {
        assert_eq!(gate.poll(&fake, true), Poll::Idle);
        fake.tick(16.0);
        assert_eq!(fake.pos.get(), target, "the clock must not move while waiting");
        assert!(!fake.playing.get());
        assert!(gate.waiting());
    }
    // A second seek while waiting (to another undecoded spot) holds there exactly too.
    assert!(gate.seek(&fake, 90_000.0, true));
    fake.tick(16.0);
    assert_eq!(fake.pos.get(), 90_000.0);
    assert!(gate.seek(&fake, target, true));

    // The decode catches up: the clock resumes from the target, never behind it.
    fake.finish();
    let polled = gate.poll(&fake, true);
    assert_eq!(polled, Poll::Finished { duration_ms: 200_000.0, error: None });
    assert!(!gate.waiting() && gate.complete());
    assert!(fake.playing.get(), "the clock goes on");
    assert_eq!(fake.pos.get(), target);
    let mut last = fake.pos.get();
    for _ in 0..10 {
        fake.tick(16.0);
        assert!(fake.pos.get() >= last, "never backwards");
        fake.lowest_seen.set(fake.lowest_seen.get().min(fake.pos.get()));
        last = fake.pos.get();
    }
    assert!(fake.lowest_seen.get() >= target);
    // Complete: every seek is ready at once.
    assert!(!gate.seek(&fake, 150_000.0, true));
    assert_eq!(gate.poll(&fake, true), Poll::Idle);
}

#[test]
fn a_seek_back_into_the_decoded_head_ends_the_wait() {
    let fake = Fake::new();
    let mut gate = MusicGate::new(false, 0.0);
    assert!(gate.seek(&fake, 80_000.0, true));
    assert!(!fake.playing.get());
    assert!(!gate.seek(&fake, 2_000.0, true));
    assert!(!gate.waiting());
    assert!(fake.playing.get());
    assert_eq!(fake.pos.get(), 2_000.0);
}

#[test]
fn a_paused_play_stays_paused_when_the_decode_finishes() {
    let fake = Fake::new();
    let mut gate = MusicGate::new(false, 0.0);
    assert!(gate.seek(&fake, 80_000.0, false));
    fake.finish();
    assert!(matches!(gate.poll(&fake, false), Poll::Finished { .. }));
    assert!(!gate.waiting());
    assert!(!fake.playing.get(), "the player's pause is kept");
    assert_eq!(fake.pos.get(), 80_000.0);
}

#[test]
fn a_failed_decode_also_releases_the_clock_and_reports_the_error() {
    let fake = Fake::new();
    let mut gate = MusicGate::new(false, 0.0);
    gate.seek(&fake, 80_000.0, true);
    fake.progress.borrow_mut().error = Some("bad packet".into());
    match gate.poll(&fake, true) {
        Poll::Finished { error: Some(e), .. } => assert_eq!(e, "bad packet"),
        other => panic!("{other:?}"),
    }
    assert!(fake.playing.get());
    assert_eq!(fake.pos.get(), 80_000.0);
}
