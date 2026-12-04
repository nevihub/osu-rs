//! Speed / pitch processing seam for music playback inside the audio callback.
//!
//! Currently implements resampling (pitch shifts with speed). Shaped behind
//! [`SpeedProcessor`] so a pitch-preserving time stretcher can be swapped in
//! without touching the mixer or clock.

/// Interleaved stereo `f32` music buffer shared between control and audio threads.
pub(crate) struct MusicBuffer {
    pub samples: Vec<f32>,
    pub sample_rate: u32,
    pub frames: usize,
}

impl MusicBuffer {
    #[inline]
    pub fn sample_clamped(&self, idx: isize) -> (f32, f32) {
        if idx < 0 || (idx as usize) >= self.frames {
            (0.0, 0.0)
        } else {
            let i = (idx as usize) * 2;
            (self.samples[i], self.samples[i + 1])
        }
    }
}

/// Strategy for changing music playback speed (`0.25..=3.0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeedMode {
    /// Resample in the audio callback (pitch rises and falls with speed).
    #[default]
    Resample,
    /// Pitch-preserving time stretch (not yet implemented; fails loudly).
    PreservePitch,
}

/// Real-time safe music reader/speed processor invoked inside the audio callback.
///
/// Implementations must not allocate, lock, or perform syscalls.
pub(crate) trait SpeedProcessor: Send {
    /// Called on seeks or track changes to reset any internal filter/window state.
    fn reset(&mut self);

    /// Reads one stereo frame of `music` at `raw_music_ms` for output rate `device_rate`
    /// and playback speed `rate`.
    fn sample_frame(
        &mut self,
        music: &MusicBuffer,
        raw_music_ms: f64,
        device_rate: u32,
        rate: f64,
    ) -> (f32, f32);
}

/// Cubic Catmull-Rom resampler (pitch shifts with playback rate).
pub(crate) struct ResamplingSpeedProcessor;

impl ResamplingSpeedProcessor {
    pub fn new() -> Self {
        Self
    }
}

#[inline]
fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

impl SpeedProcessor for ResamplingSpeedProcessor {
    #[inline]
    fn reset(&mut self) {}

    #[inline]
    fn sample_frame(
        &mut self,
        music: &MusicBuffer,
        raw_music_ms: f64,
        _device_rate: u32,
        _rate: f64,
    ) -> (f32, f32) {
        if raw_music_ms < 0.0 || music.frames == 0 {
            return (0.0, 0.0);
        }
        let pos = raw_music_ms * (f64::from(music.sample_rate) / 1000.0);
        let idx = pos.floor() as isize;
        if idx >= music.frames as isize {
            return (0.0, 0.0);
        }
        let frac = (pos - idx as f64) as f32;

        // Fast path when aligned within interior of the track.
        if idx >= 1 && (idx as usize) + 2 < music.frames {
            let base = ((idx - 1) as usize) * 2;
            let s = &music.samples[base..base + 8];
            let l = catmull_rom(s[0], s[2], s[4], s[6], frac);
            let r = catmull_rom(s[1], s[3], s[5], s[7], frac);
            return (l, r);
        }

        let (l0, r0) = music.sample_clamped(idx - 1);
        let (l1, r1) = music.sample_clamped(idx);
        let (l2, r2) = music.sample_clamped(idx + 1);
        let (l3, r3) = music.sample_clamped(idx + 2);
        (
            catmull_rom(l0, l1, l2, l3, frac),
            catmull_rom(r0, r1, r2, r3, frac),
        )
    }
}

/// Builds the configured speed processor.
pub(crate) fn make_speed_processor(mode: SpeedMode) -> Box<dyn SpeedProcessor> {
    match mode {
        SpeedMode::Resample => Box::new(ResamplingSpeedProcessor::new()),
        SpeedMode::PreservePitch => {
            todo!("pitch-preserving time stretcher (e.g. WSOLA/phase vocoder) is not yet implemented")
        }
    }
}
