//! The wait for a streamed music load. The music of a play is decoded in the background: at first only the seconds
//! after the load's start point exist, the rest follows far faster than it plays. A seek into the part that is not
//! decoded yet would play silence, so the clock waits instead: paused at exactly the target, never moved back or
//! forward, until the decode has caught up.

use osu_audio::{AudioEngine, MusicProgress, STREAM_HEAD_MS};
use std::time::Instant;

/// What the gate needs from the sound side (the real engine, or a fake in tests).
pub trait MusicSource {
    fn seek(&self, audio_ms: f64);
    fn play(&self);
    fn pause(&self);
    fn music_progress(&self) -> Option<MusicProgress>;
}

impl MusicSource for AudioEngine {
    fn seek(&self, audio_ms: f64) {
        AudioEngine::seek(self, audio_ms);
    }
    fn play(&self) {
        AudioEngine::play(self);
    }
    fn pause(&self) {
        AudioEngine::pause(self);
    }
    fn music_progress(&self) -> Option<MusicProgress> {
        AudioEngine::music_progress(self)
    }
}

/// What a [`MusicGate::poll`] found.
#[derive(Debug, PartialEq)]
pub enum Poll {
    /// Nothing new (still decoding, or the decode was already noted as done).
    Idle,
    /// The decode just ended: the music's real length, and why it stopped early if it did.
    Finished { duration_ms: f64, error: Option<String> },
}

pub struct MusicGate {
    /// The whole track is decoded.
    complete: bool,
    /// Where in the track (audio time, ms) the streamed load started: only the seconds after it are decoded at first.
    from_ms: f64,
    /// A seek went to music that is not decoded yet: the clock waits (paused, exact) until it is.
    loading: bool,
    /// When the clock began to wait for the decode (for the line printed when it goes on).
    since: Option<Instant>,
}

impl MusicGate {
    pub fn new(complete: bool, from_ms: f64) -> Self {
        MusicGate { complete, from_ms, loading: false, since: None }
    }

    /// The clock is held for the decode.
    pub fn waiting(&self) -> bool {
        self.loading
    }

    pub fn complete(&self) -> bool {
        self.complete
    }

    /// Whether the music at audio time `a` is decoded: all of it once the load is complete, before that only the first
    /// seconds from where the load started. Lead-in time before the track (negative audio time) is silence and needs
    /// no decode.
    pub fn ready_at(&self, a: f64) -> bool {
        self.complete || a < 0.0 || (a >= self.from_ms && a <= self.from_ms + STREAM_HEAD_MS - 250.0)
    }

    /// Moves the music to audio time `a`. Returns true when the clock now waits for the decode (paused at `a`).
    /// `may_play`: the play is not paused or failed, so the clock runs on when the music is there.
    pub fn seek(&mut self, src: &dyn MusicSource, a: f64, may_play: bool) -> bool {
        src.seek(a);
        if self.ready_at(a) {
            if self.loading {
                self.loading = false;
                self.since = None;
                if may_play {
                    src.play();
                }
            }
            false
        } else {
            if !self.loading {
                self.since = Some(Instant::now());
            }
            self.loading = true;
            src.pause();
            crate::say!("music: audio time {a:.0} ms is not decoded yet; the clock waits there");
            true
        }
    }

    /// Once per frame while the load is not complete: notes the end of it, and lets a clock that waited go on.
    pub fn poll(&mut self, src: &dyn MusicSource, may_play: bool) -> Poll {
        if self.complete {
            return Poll::Idle;
        }
        let Some(p) = src.music_progress() else { return Poll::Idle };
        if !p.complete && p.error.is_none() {
            return Poll::Idle;
        }
        self.complete = true;
        if self.loading {
            self.loading = false;
            if let Some(at) = self.since.take() {
                crate::say!("music: the clock waited {:.1} ms for the decode", at.elapsed().as_secs_f64() * 1000.0);
                crate::diag::note_gate_wait(at.elapsed().as_secs_f64() * 1000.0);
            }
            if may_play {
                src.play();
            }
        }
        Poll::Finished { duration_ms: p.duration_ms, error: p.error }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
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
}
