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
        self.after_seek(src, a, may_play)
    }

    /// Called only after the engine has accepted the seek.
    pub(crate) fn after_seek(&mut self, src: &dyn MusicSource, a: f64, may_play: bool) -> bool {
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
