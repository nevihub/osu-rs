//! Speed / pitch processing seam for music playback inside the audio callback.
//!
//! Two processors sit behind [`SpeedProcessor`]: plain resampling (pitch shifts
//! with speed) and a WSOLA time stretcher (`osu-stretch`) that keeps pitch.
//!
//! Order for the stretcher: the music is first converted to the device rate
//! (Catmull-Rom, always at ratio `music_rate / device_rate`, independent of the
//! speed), then stretched at the device rate. The stretcher then sees one fixed
//! input rate, its windows are 10 ms of device frames, and at speed 1.0 the
//! stretcher is a pass-through so the output equals the resampling mode bit for
//! bit. Stretching first would make the resampler's ratio change with every
//! speed change.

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

use osu_stretch::Stretcher;

/// Strategy for changing music playback speed (`0.25..=3.0`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeedMode {
    /// Resample in the audio callback (pitch rises and falls with speed).
    Resample,
    /// Pitch-preserving WSOLA time stretch (like lazer's Double Time / Half Time).
    #[default]
    PreservePitch,
}

/// Real-time safe music reader/speed processor invoked inside the audio callback.
///
/// Implementations must not allocate, lock, or perform syscalls.
pub(crate) trait SpeedProcessor: Send {
    /// Starts a new stream whose first output frame is the music at
    /// `start_raw_ms`. Called on seeks, track changes and play after pause.
    fn restart(&mut self, start_raw_ms: f64);

    /// True when a speed change needs no restart (the stream carries on and the
    /// processor follows the new rate smoothly).
    fn keeps_stream_on_rate_change(&self) -> bool;

    /// Renders `out.len() / 2` stereo frames. `segment_start_ms` and `first_frame`
    /// give the position of `out[0]` for processors that are pure functions of
    /// time; stateful ones use their own stream.
    fn render(
        &mut self,
        music: &MusicBuffer,
        device_rate: u32,
        rate: f64,
        segment_start_ms: f64,
        first_frame: u64,
        out: &mut [f32],
    );

    /// Raw music position (ms) of the next frame to be written, i.e. the sound
    /// that will reach the speakers one output delay from now.
    fn written_raw_ms(
        &self,
        segment_start_ms: f64,
        segment_frames: u64,
        device_rate: u32,
        rate: f64,
    ) -> f64;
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

/// Reads one stereo frame of `music` at `raw_music_ms` (silence outside the track).
#[inline]
fn read_music(music: &MusicBuffer, raw_music_ms: f64) -> (f32, f32) {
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

/// Cubic Catmull-Rom resampler (pitch shifts with playback rate).
pub(crate) struct ResamplingSpeedProcessor;

impl ResamplingSpeedProcessor {
    pub fn new() -> Self {
        Self
    }
}

impl SpeedProcessor for ResamplingSpeedProcessor {
    fn restart(&mut self, _start_raw_ms: f64) {}

    fn keeps_stream_on_rate_change(&self) -> bool {
        false
    }

    #[inline]
    fn render(
        &mut self,
        music: &MusicBuffer,
        device_rate: u32,
        rate: f64,
        segment_start_ms: f64,
        first_frame: u64,
        out: &mut [f32],
    ) {
        let ms_per_device_frame = (1000.0 / f64::from(device_rate)) * rate;
        for (k, f) in out.chunks_exact_mut(2).enumerate() {
            let raw_ms = segment_start_ms + (first_frame + k as u64) as f64 * ms_per_device_frame;
            let (l, r) = read_music(music, raw_ms);
            f[0] = l;
            f[1] = r;
        }
    }

    fn written_raw_ms(
        &self,
        segment_start_ms: f64,
        segment_frames: u64,
        device_rate: u32,
        rate: f64,
    ) -> f64 {
        segment_start_ms + (segment_frames as f64 / f64::from(device_rate)) * 1000.0 * rate
    }
}

/// Pitch-preserving speed change: device-rate resampling feeds a WSOLA stretcher.
pub(crate) struct StretchSpeedProcessor {
    stretcher: Stretcher,
    /// Raw music position of input frame 0 of the current stream.
    start_raw_ms: f64,
    /// Next input frame (device rate, since `restart`) to hand the stretcher.
    in_next: u64,
    /// Output frames rendered since `restart`.
    out_total: u64,
    /// The stretcher's output hop (10 ms of device frames), see `new`.
    hop: u64,
    /// Input position where the previous hop's sound would have continued
    /// (`source_position` right after a whole hop was delivered).
    ref_prev: Option<f64>,
    /// Real splice jump of the newest hop: its window start minus `ref_prev`
    /// (input frames). Near zero when the splice search lined the sound up.
    splice_jump: f64,
    /// Input position where the newest hop's window starts.
    block_start: f64,
    /// The next piece of output starts a hop whose start is not yet known.
    pending_block: bool,
}

impl StretchSpeedProcessor {
    /// Allocates everything the stretcher needs (call outside the audio callback).
    pub fn new(device_rate: u32) -> Self {
        let stretcher = Stretcher::new(device_rate, 2);
        // osu-stretch does not expose its hop; it is 10 ms of frames with a 4 ms
        // splice search, and `latency_frames` is 3 hops + 2 search ranges. Check
        // that guess so a change in osu-stretch fails loudly instead of skewing the clock.
        let sr = f64::from(device_rate);
        let hop = ((sr * 0.010).round() as usize).max(16);
        let seek = ((sr * 0.004).round() as usize).max(8);
        assert_eq!(
            stretcher.latency_frames(),
            3 * hop + 2 * seek,
            "osu-stretch window constants changed; update StretchSpeedProcessor::new"
        );
        Self {
            stretcher,
            start_raw_ms: 0.0,
            in_next: 0,
            out_total: 0,
            hop: hop as u64,
            ref_prev: None,
            splice_jump: 0.0,
            block_start: 0.0,
            pending_block: true,
        }
    }
}

impl SpeedProcessor for StretchSpeedProcessor {
    fn restart(&mut self, start_raw_ms: f64) {
        self.stretcher.reset();
        self.start_raw_ms = start_raw_ms;
        self.in_next = 0;
        self.out_total = 0;
        self.ref_prev = None;
        self.splice_jump = 0.0;
        self.block_start = 0.0;
        self.pending_block = true;
    }

    fn keeps_stream_on_rate_change(&self) -> bool {
        true
    }

    fn render(
        &mut self,
        music: &MusicBuffer,
        device_rate: u32,
        rate: f64,
        _segment_start_ms: f64,
        _first_frame: u64,
        out: &mut [f32],
    ) {
        self.stretcher.set_rate(rate);
        let ms_per_in = 1000.0 / f64::from(device_rate);
        let start = self.start_raw_ms;
        let in_next = &mut self.in_next;
        // Always hands over full buffers: silence before the track and past its
        // end is real input too, so the stream never ends and input index stays exact.
        let mut read = |buf: &mut [f32]| -> usize {
            let n = buf.len() / 2;
            for (i, f) in buf.chunks_exact_mut(2).enumerate() {
                let raw_ms = start + (*in_next + i as u64) as f64 * ms_per_in;
                let (l, r) = read_music(music, raw_ms);
                f[0] = l;
                f[1] = r;
            }
            *in_next += n as u64;
            n
        };
        // Run in pieces that end on hop edges so the real splice jump of every hop
        // can be read from `source_position` just before and just after the edge.
        let total = out.len() / 2;
        let mut done = 0usize;
        while done < total {
            let to_edge = (self.hop - self.out_total % self.hop) as usize;
            let n = to_edge.min(total - done);
            self.stretcher
                .process(&mut read, &mut out[done * 2..(done + n) * 2]);
            self.out_total += n as u64;
            done += n;
            let in_hop = self.out_total % self.hop;
            let pos = self.stretcher.source_position();
            if self.pending_block {
                // Position = window start + frames of this hop delivered so far.
                let delivered = if in_hop == 0 { self.hop } else { in_hop } as f64;
                self.block_start = pos - delivered;
                self.splice_jump = self.ref_prev.map_or(0.0, |prev| self.block_start - prev);
                self.pending_block = false;
            }
            if in_hop == 0 {
                self.ref_prev = Some(pos); // whole hop delivered: where the sound would go on
                self.pending_block = true;
            }
        }
    }

    fn written_raw_ms(
        &self,
        _segment_start_ms: f64,
        _segment_frames: u64,
        device_rate: u32,
        rate: f64,
    ) -> f64 {
        // The sound of a hop is a Hann cross-fade from the previous hop's continuation
        // into a window that starts `splice_jump` away, so the position heard in the
        // middle of the hop is the window start + hop/2 - jump/2 (the mean of both
        // sources). Heard positions inside a hop are not a straight line (the splice
        // search makes the sound run at speed 1 while it is lined up), so the clock
        // uses the straight line of slope `rate` through that mid-hop point: this is
        // where a sharp sound is heard on average. The first hop has no jump; at rate
        // 1.0 the jump is zero and this is exactly window start + frames delivered.
        let hop = self.hop as f64;
        let mut d = (self.out_total % self.hop) as f64;
        if self.out_total > 0 && d == 0.0 {
            d = hop; // exactly at a hop edge: the whole hop was delivered
        }
        let pos = if self.out_total == 0 {
            0.0
        } else {
            self.block_start + 0.5 * hop - 0.5 * self.splice_jump + rate * (d - 0.5 * hop)
        };
        self.start_raw_ms + (pos / f64::from(device_rate)) * 1000.0
    }
}

/// Builds the configured speed processor (allocates; call outside the callback).
pub(crate) fn make_speed_processor(mode: SpeedMode, device_rate: u32) -> Box<dyn SpeedProcessor> {
    match mode {
        SpeedMode::Resample => Box::new(ResamplingSpeedProcessor::new()),
        SpeedMode::PreservePitch => Box::new(StretchSpeedProcessor::new(device_rate)),
    }
}
