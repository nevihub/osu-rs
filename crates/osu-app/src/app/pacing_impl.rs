//! The play's frame pacing: when the next frame is drawn, occluded or not (see `crate::pacing`).

use super::*;
use winit::event_loop::ControlFlow;

/// Final spin of the frame-rate cap: the event loop sleeps until this long before the frame is due. winit's
/// `WaitUntil` on Windows waits on a high-resolution waitable timer, so a short margin is enough; a margin
/// longer than a frame (1.5 ms used to be, against 1 ms at a 1000 fps cap) spins the whole time and keeps a
/// core at 100 %. (A learned-overshoot Sunrise wait was measured against this and reverted: at the 1000 fps
/// cap its p99 frame interval was worse and its CPU no lower on this machine.)
const SPIN: Duration = Duration::from_micros(300);

impl App {
    /// The window cannot be seen (the window owner tracks it, see [`crate::pacing::Visibility`]).
    pub(crate) fn set_occluded(&mut self, occluded: bool) {
        // The hidden ticks moved the frame deadline on a period each: shown again, the next frame is due now.
        if self.occluded && !occluded {
            self.next_frame = Instant::now();
        }
        self.occluded = occluded;
    }

    /// Decides when the next frame is drawn. The event thread never sleeps inside a handler: with a frame-rate
    /// cap it waits in the event loop (`WaitUntil`, which any event cuts short) until just before the frame is
    /// due, spins the last 0.3 ms (taking in input the whole time) and then asks for the redraw. Occluded,
    /// nothing is drawn: a slow tick keeps the update running (judging by audio time) and the redraw is ready
    /// at once when the window is uncovered again.
    pub(crate) fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.drain_input();
        let Some(w) = self.window.clone() else { return };
        if self.occluded {
            let now = Instant::now();
            if now < self.occluded_tick {
                el.set_control_flow(ControlFlow::WaitUntil(self.occluded_tick));
                return;
            }
            self.occluded_tick = now + crate::pacing::OCCLUDED_TICK;
            el.set_control_flow(ControlFlow::WaitUntil(self.occluded_tick));
            w.request_redraw();
            return;
        }
        if self.args.fps_cap.is_some_and(|c| c > 0.0) {
            let now = Instant::now();
            // macOS delivers key events through this same loop. At a 1 ms budget
            // let it handle events during the final 300 us as well.
            let spin = if cfg!(target_os = "macos") && self.args.fps_cap.is_some_and(|fps| fps >= 1000.0) {
                Duration::ZERO
            } else {
                SPIN
            };
            if self.next_frame > now + spin {
                el.set_control_flow(ControlFlow::WaitUntil(self.next_frame - spin));
                return;
            }
            while Instant::now() < self.next_frame {
                self.drain_input();
                std::hint::spin_loop();
            }
        }
        el.set_control_flow(ControlFlow::Poll);
        w.request_redraw();
    }

    /// The fountains' sounds while nothing is drawn: shoot/loop/fade/stop go on by audio time
    /// (lazer: `KiaiGameplayFountains.Update` and `StarFountainSounds` on the gameplay clock), and a
    /// paused play stops the loop at once (lazer: `PausableSkinnableSound.SamplePlaybackDisabledChanged`).
    pub(super) fn tick_fountain_sounds_hidden(&mut self, t: f64) {
        let Some(f) = self.lazer_field.as_mut() else { return };
        if self.paused {
            f.stop_fountain_sounds();
        } else {
            f.tick_fountain_sounds(&self.pf.map, t);
        }
        let sounds = f.take_fountain_sounds();
        if !sounds.is_empty() && !self.args.mute {
            self.fountain_audio.apply(&self.audio, &sounds);
        }
    }
}
