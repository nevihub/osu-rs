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

pub(crate) use crate::stream::MusicBuffer;

use osu_stretch::{MAX_RATE as STRETCH_MAX_RATE, MIN_RATE as STRETCH_MIN_RATE, Stretcher};

/// Playback speed: map time advanced per unit of output time (`MIN_RATE..=MAX_RATE`).
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub(crate) struct PlaybackRate(f64);

impl PlaybackRate {
    #[inline]
    pub(crate) fn new(rate: f64) -> Self {
        Self(rate)
    }

    #[inline]
    pub(crate) fn clamped(rate: f64) -> Self {
        Self(rate.clamp(crate::MIN_RATE, crate::MAX_RATE))
    }

    #[inline]
    pub(crate) fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn is_exactly_one(self) -> bool {
        self.0 == 1.0
    }

    #[inline]
    fn is_near_one(self) -> bool {
        (self.0 - 1.0).abs() < 1e-9
    }

    #[inline]
    fn map_ms_per_device_frame(self, device_rate: u32) -> MapMsPerDeviceFrame {
        MapMsPerDeviceFrame((1000.0 / f64::from(device_rate)) * self.0)
    }
}

/// Pitch multiplier relative to the decoded recording's pitch.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct PitchFactor(f64);

impl PitchFactor {
    const UNCHANGED: Self = Self(1.0);

    #[inline]
    fn new(pitch: f64) -> Self {
        Self(pitch)
    }

    #[inline]
    fn clamped(pitch: f64) -> Self {
        Self(pitch.clamp(crate::MIN_RATE, crate::MAX_RATE))
    }

    #[inline]
    fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn is_unchanged(self) -> bool {
        self.0 == 1.0
    }

    #[inline]
    fn stretch_ratio(self, rate: PlaybackRate) -> StretchRatio {
        StretchRatio::new(rate.get() / self.0)
    }
}

/// Stretcher tempo ratio (`rate / pitch`): input frames consumed per output frame.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct StretchRatio(f64);

impl StretchRatio {
    #[inline]
    fn new(ratio: f64) -> Self {
        Self(ratio)
    }

    #[inline]
    fn get(self) -> f64 {
        self.0
    }
}

/// A position or span on the raw map/music timeline, in milliseconds.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
pub(crate) struct MapMs(f64);

impl MapMs {
    #[inline]
    pub(crate) fn new(ms: f64) -> Self {
        Self(ms)
    }

    #[inline]
    pub(crate) fn get(self) -> f64 {
        self.0
    }

    #[inline]
    pub(crate) fn minus_ms(self, ms: f64) -> Self {
        Self(self.0 - ms)
    }

    #[inline]
    fn to_decoded_pos(self, frames_per_ms: MusicFramesPerMs) -> DecodedFramePos {
        DecodedFramePos(self.0 * frames_per_ms.get())
    }

    #[inline]
    fn after_device_frames(self, frames: u64, device_rate: u32) -> Self {
        Self(self.0 + (frames as f64 / f64::from(device_rate)) * 1000.0)
    }

    #[inline]
    fn after_frames(self, frames: f64, ms_per_frame: MapMsPerDeviceFrame) -> Self {
        Self(self.0 + frames * ms_per_frame.get())
    }

    #[inline]
    fn after_scaled_device_frames(self, frames: u64, device_rate: u32, rate: PlaybackRate) -> Self {
        Self(self.0 + (frames as f64 / f64::from(device_rate)) * 1000.0 * rate.get())
    }

    #[inline]
    fn after_input_frames(self, input_frames: InputFramePos, pitch: PitchFactor, device_rate: u32) -> Self {
        Self(self.0 + (input_frames.get() * pitch.get() / f64::from(device_rate)) * 1000.0)
    }
}

/// Millisecond duration of one device/input frame on the raw music timeline.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct MapMsPerDeviceFrame(f64);

impl MapMsPerDeviceFrame {
    #[inline]
    fn from_device_rate(device_rate: u32) -> Self {
        Self(1000.0 / f64::from(device_rate))
    }

    #[inline]
    fn scaled_by_pitch(self, pitch: PitchFactor) -> Self {
        Self(self.0 * pitch.get())
    }

    #[inline]
    fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn to_decoded_step(self, frames_per_ms: MusicFramesPerMs) -> DecodedFrameStep {
        DecodedFrameStep(self.0 * frames_per_ms.get())
    }
}

/// Decoded music frames per millisecond (sample rate / 1000).
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct MusicFramesPerMs(f64);

impl MusicFramesPerMs {
    #[inline]
    fn for_rate(sample_rate: u32) -> Self {
        Self(f64::from(sample_rate) / 1000.0)
    }

    #[inline]
    fn get(self) -> f64 {
        self.0
    }
}

/// Fractional position in decoded music frames.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct DecodedFramePos(f64);

impl DecodedFramePos {
    #[inline]
    fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn is_finite(self) -> bool {
        self.0.is_finite()
    }
}

/// Decoded music frames advanced per rendered frame.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct DecodedFrameStep(f64);

impl DecodedFrameStep {
    #[inline]
    fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn is_finite(self) -> bool {
        self.0.is_finite()
    }

    #[inline]
    fn is_non_positive(self) -> bool {
        self.0 <= 0.0
    }
}

/// Position in input frames handed to the stretcher since the stream started.
#[derive(Clone, Copy, Debug)]
#[repr(transparent)]
struct InputFramePos(f64);

impl InputFramePos {
    const ZERO: Self = Self(0.0);

    #[inline]
    fn new(frames: f64) -> Self {
        Self(frames)
    }

    #[inline]
    fn get(self) -> f64 {
        self.0
    }

    #[inline]
    fn after_output_frames(self, output_frames: u64, ratio: StretchRatio) -> Self {
        Self(self.0 + output_frames as f64 * ratio.get())
    }
}

// The extreme tempo ratios are 1/480 and 480. Six stages cover both (3^6 > 480).
const MAX_STAGES: u8 = 6;

fn stage_rate(ratio: f64, stages: u8) -> f64 {
    match stages {
        1 => ratio,
        2 => ratio.sqrt(),
        _ => ratio.powf(1.0 / f64::from(stages)),
    }
}

fn stages_needed(ratio: f64) -> u8 {
    (1..MAX_STAGES).find(|&n| (STRETCH_MIN_RATE..=STRETCH_MAX_RATE).contains(&stage_rate(ratio, n))).unwrap_or(MAX_STAGES)
}

/// Pull a whole stereo block through the preallocated stages. Recursion is bounded by MAX_STAGES.
fn pull_stages(stages: &mut [Stretcher], read: &mut dyn FnMut(&mut [f32]) -> usize, out: &mut [f32]) -> usize {
    match stages.split_last_mut() {
        None => read(out),
        Some((last, earlier)) => {
            // process reports input consumed. The next stage needs output produced.
            last.process(&mut |buf| pull_stages(earlier, read, buf), out);
            out.len() / 2
        }
    }
}

/// Strategy for changing music playback speed (`MIN_RATE..=MAX_RATE`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SpeedMode {
    /// Resample in the audio callback (pitch rises and falls with speed).
    Resample,
    /// Pitch-preserving WSOLA time stretch (like lazer's Double Time / Half Time).
    #[default]
    PreservePitch,
    /// The pitch is that of the music played `permille / 1000` times as fast, whatever the speed (lazer's Nightcore and Daycore:
    /// pitch 1.5 or 0.75, speed as chosen). The stretcher changes the tempo by `speed / pitch` on music read `pitch` times as fast.
    PitchShifted(u16),
    /// Pitch in millionths for replay rates that cannot be represented in whole thousandths.
    PitchShiftedMicros(u32),
}

impl SpeedMode {
    /// Keep exact thousandths in the original representation. Daycore multiplies the user's
    /// rate by 0.75, so even a hundredth-step change may need fractional thousandths.
    // lazer: MasterGameplayClockContainer.addAdjustmentsToTrack and ModDaycore
    pub fn pitch_shifted(pitch: f64) -> SpeedMode {
        let micros = (PitchFactor::clamped(pitch).get() * 1_000_000.0).round() as u32;
        if micros.is_multiple_of(1000) {
            Self::PitchShifted((micros / 1000) as u16)
        } else {
            Self::PitchShiftedMicros(micros)
        }
    }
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
pub(crate) fn catmull_rom(y0: f32, y1: f32, y2: f32, y3: f32, t: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    0.5 * ((2.0 * y1)
        + (-y0 + y2) * t
        + (2.0 * y0 - 5.0 * y1 + 4.0 * y2 - y3) * t2
        + (-y0 + 3.0 * y1 - 3.0 * y2 + y3) * t3)
}

/// Reads one stereo frame of `music` at `raw_music_ms` (silence outside the track, and in a part of it that the
/// decode has not reached yet). The per-frame reference the block reader is checked against in tests; the
/// playback paths all go through [`BlockReader`]/[`render_block`] now.
#[cfg(test)]
#[inline]
pub(crate) fn read_music(music: &MusicBuffer, raw_music_ms: f64) -> (f32, f32) {
    let rate = music.sample_rate();
    let raw_music_ms = MapMs::new(raw_music_ms);
    if raw_music_ms.get() < 0.0 || rate == 0 {
        return (0.0, 0.0);
    }
    let pos = raw_music_ms.to_decoded_pos(MusicFramesPerMs::for_rate(rate));
    let idx = pos.get().floor() as isize;
    if idx as usize >= music.end_frame() {
        return (0.0, 0.0);
    }
    let frac = (pos.get() - idx as f64) as f32;

    // Fast path: the four frames around the position sit in one chunk.
    if idx >= 1
        && let Some(s) = music.window4((idx - 1) as usize)
    {
        let l = catmull_rom(s[0], s[2], s[4], s[6], frac);
        let r = catmull_rom(s[1], s[3], s[5], s[7], frac);
        return (l, r);
    }

    let (l0, r0) = music.frame(idx - 1);
    let (l1, r1) = music.frame(idx);
    let (l2, r2) = music.frame(idx + 1);
    let (l3, r3) = music.frame(idx + 2);
    (
        catmull_rom(l0, l1, l2, l3, frac),
        catmull_rom(r0, r1, r2, r3, frac),
    )
}

/// One frame in a 32.32 fixed-point music position (frame positions inside a block advance by integer adds,
/// not by an `f64` multiply per frame).
const POS_ONE: u64 = 1 << 32;
const POS_ONE_I64: i64 = 1 << 32;

/// Reads music frames at 32.32 fixed-point positions, resolving the chunk slice once per run of frames that
/// share a chunk instead of loading the chunk slot for every frame. The end of the track is snapshotted at
/// construction (one block's worth of frames; a worker publishing the length mid-block is picked up by the
/// next block). Like `read_music`: silence before the track, past its end, and in a chunk that is not
/// there yet; the four taps fall back to per-frame reads at chunk and track boundaries. The slice is only
/// valid inside the caller's [`ReadGuard`](crate::stream::ReadGuard) on a windowed buffer (the mixer holds
/// one around every render); nothing here keeps it past a block.
#[derive(Clone)]
pub(crate) struct BlockReader<'a> {
    music: &'a MusicBuffer,
    end: usize,
    chunk_frames: usize,
    shift: u32,
    slice: Option<&'a [f32]>,
    slice_chunk: usize,
}

impl<'a> BlockReader<'a> {
    pub fn new(music: &'a MusicBuffer) -> Self {
        let chunk_frames = music.chunk_frames();
        Self {
            music,
            end: music.end_frame(),
            chunk_frames,
            shift: chunk_frames.trailing_zeros(),
            slice: None,
            slice_chunk: usize::MAX,
        }
    }

    /// The slice of chunk `chunk`, resolved once and reused until the run crosses into another chunk. A
    /// missing chunk is not cached, so a chunk published mid-block is picked up by the next frame.
    #[inline]
    pub(crate) fn slice_for(&mut self, chunk: usize) -> Option<&'a [f32]> {
        if self.slice_chunk == chunk && let Some(s) = self.slice {
            return Some(s);
        }
        let s = self.music.chunk_slice(chunk);
        self.slice = s;
        self.slice_chunk = chunk;
        s
    }

    /// One stereo frame at fixed-point music frame position `pos` (silence outside the track). Catmull-Rom
    /// between the frames, exactly as `read_music` computes it (the fraction is the top 24 bits of the
    /// fixed-point fraction, exact in an `f32`, the same convention the pitched voices use).
    #[inline]
    pub fn read(&mut self, pos: i64) -> (f32, f32) {
        if pos < 0 {
            return (0.0, 0.0);
        }
        let idx = (pos >> 32) as usize;
        if idx >= self.end {
            return (0.0, 0.0);
        }
        let frac = (((pos as u32) >> 8) as f32) * (1.0 / 16_777_216.0);
        if idx >= 1
            && let Some(s) = self.slice_for((idx - 1) >> self.shift)
        {
            let b = ((idx - 1) & (self.chunk_frames - 1)) * 2;
            if b + 8 <= s.len() {
                return (
                    catmull_rom(s[b], s[b + 2], s[b + 4], s[b + 6], frac),
                    catmull_rom(s[b + 1], s[b + 3], s[b + 5], s[b + 7], frac),
                );
            }
        }
        let (l0, r0) = self.music.frame(idx as isize - 1);
        let (l1, r1) = self.music.frame(idx as isize);
        let (l2, r2) = self.music.frame(idx as isize + 1);
        let (l3, r3) = self.music.frame(idx as isize + 2);
        (catmull_rom(l0, l1, l2, l3, frac), catmull_rom(r0, r1, r2, r3, frac))
    }
}

/// Renders `out.len() / 2` frames through a [`BlockReader`]: the chunk slice is resolved once per run and
/// the position advances in 32.32 fixed point. The position of output frame `first_index + k` is
/// `origin_pos + (first_index + k) * step` (frames), anchored at the segment origin in integer fixed
/// point, so the frame a given index lands on is the same whatever block boundaries the caller renders
/// in (the resample and stretcher paths agree sample for sample at speed 1). At an exact unit step on a
/// whole frame the run is a plain slice copy (Catmull-Rom at `t == 0` is the frame itself, bit for bit);
/// everywhere else the per-frame path above runs, falling back at chunk and track boundaries. A
/// non-positive step (a music rate of 0) is silence, as `read_music` gives.
fn render_block(music: &MusicBuffer, origin: DecodedFramePos, step: DecodedFrameStep, first_index: u64, out: &mut [f32]) {
    let n = out.len() / 2;
    if n == 0 {
        return;
    }
    if !step.is_finite() || step.is_non_positive() || !origin.is_finite() {
        out.fill(0.0);
        return;
    }
    let step_fixed = (step.get() * POS_ONE as f64).round() as u64;
    let origin_fixed = (origin.get() * POS_ONE as f64) as i64;
    let pos128 = i128::from(origin_fixed) + first_index as i128 * i128::from(step_fixed);
    let mut pos = pos128.clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    let mut reader = BlockReader::new(music);
    let mut done = 0usize;
    while done < n {
        if step_fixed == POS_ONE && pos >= 0 && (pos as u32) == 0 {
            let idx = (pos >> 32) as usize;
            if idx >= reader.end {
                out[done * 2..].fill(0.0);
                break;
            }
            if let Some(s) = reader.slice_for(idx >> reader.shift) {
                let within = idx & (reader.chunk_frames - 1);
                let avail = (s.len() / 2).saturating_sub(within);
                let take = avail.min(n - done).min(reader.end.saturating_sub(idx));
                if take > 0 {
                    out[done * 2..(done + take) * 2].copy_from_slice(&s[within * 2..(within + take) * 2]);
                    pos = pos.saturating_add((take as i64).saturating_mul(POS_ONE_I64));
                    done += take;
                    continue;
                }
            }
        }
        let (l, r) = reader.read(pos);
        out[done * 2] = l;
        out[done * 2 + 1] = r;
        pos = pos.saturating_add(step_fixed as i64);
        done += 1;
    }
}

/// Renders `out.len() / 2` consecutive frames of `music` when the music rate equals the device rate and the
/// playback speed is exactly 1: output frame `k` is the music at `base_ms + (first_index + k) * ms_per_frame`,
/// the position `read_music` would be asked for, but the fractional position is worked out once for the block
/// (it is the same for every frame of it) instead of once per frame. The two agree to about 1e-8 (the per-frame
/// position carries f64 rounding noise in its fraction).
///
/// The block reader falls back per frame at the track ends and at chunk boundaries.
fn read_block_unit_step(music: &MusicBuffer, base_ms: MapMs, first_index: u64, ms_per_frame: MapMsPerDeviceFrame, out: &mut [f32]) {
    let rate = music.sample_rate();
    if rate == 0 {
        out.fill(0.0);
        return;
    }
    let per_frame = MusicFramesPerMs::for_rate(rate);
    // One output frame per music frame: the block reader walks the chunk slice in fixed point (a plain
    // copy where the position lands on whole frames), falling back per frame at the track ends. The
    // fractional position is the same for every frame, as the weights version computed it once.
    render_block(music, base_ms.to_decoded_pos(per_frame), ms_per_frame.to_decoded_step(per_frame), first_index, out);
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
        let rate = PlaybackRate::new(rate);
        let ms_per_device_frame = rate.map_ms_per_device_frame(device_rate);
        if rate.is_exactly_one() && music.sample_rate() == device_rate {
            read_block_unit_step(music, MapMs::new(segment_start_ms), first_frame, ms_per_device_frame, out);
            return;
        }
        // The general case is the same block walk at a constant step (music frames per output frame):
        // one chunk slice per run, fixed-point positions, per-frame Catmull-Rom between them.
        let music_rate = music.sample_rate();
        if music_rate == 0 {
            out.fill(0.0);
            return;
        }
        let per_frame = MusicFramesPerMs::for_rate(music_rate);
        render_block(music, MapMs::new(segment_start_ms).to_decoded_pos(per_frame), ms_per_device_frame.to_decoded_step(per_frame), first_frame, out);
    }

    fn written_raw_ms(
        &self,
        segment_start_ms: f64,
        segment_frames: u64,
        device_rate: u32,
        rate: f64,
    ) -> f64 {
        let rate = PlaybackRate::new(rate);
        MapMs::new(segment_start_ms).after_scaled_device_frames(segment_frames, device_rate, rate).get()
    }
}

/// Pitch-preserving speed change: device-rate resampling feeds a WSOLA stretcher.
///
/// The clock follows [`Stretcher::straight_position`]: the straight line
/// `input = rate * output` that the stretcher passes sharp hits through at exactly,
/// so a drum hit is heard where the clock says. The sustained sound wanders around
/// that line by the splice search (a few ms), which is inaudible and unmeasurable
/// by ear, while a hit off the line would be heard as a timing error.
///
/// Direct mode: at an exact 1.0 speed, with the music at the device rate, the stretcher passes its input through
/// unchanged and its clock is `frames delivered`. The processor then skips the stretcher and reads the music
/// itself ([`read_block_unit_step`]); the output and the clock are the same as the stretcher's. It enters direct
/// mode on a fresh stream at 1.0, and again once the stretcher has run at 1.0 long enough that everything it had
/// pending (splices, taken-out hits) has been played; it leaves it, with no seam, when the speed changes (see
/// `leave_direct`).
pub(crate) struct StretchSpeedProcessor {
    stretcher: Stretcher,
    extra: Vec<Stretcher>,
    device_rate: u32,
    active_stages: u8,
    /// Next output frame's position in stretcher input frames since the stream started.
    pos_frames: InputFramePos,
    /// Raw music position of input frame 0 of the current stretcher stream.
    start_raw_ms: MapMs,
    /// Music read per input frame, in device frames: 1.0 keeps the pitch of the music, more raises it.
    pitch: PitchFactor,
    /// Next input frame (device rate, since `restart`) to hand the stretcher.
    in_next: u64,
    /// Output frames rendered by the stretcher since its last reset.
    out_total: u64,
    /// Fast path allowed (off only in tests that compare against the stretcher).
    direct_enabled: bool,
    /// Direct mode may start again on a stream that has been through other speeds (off only in tests).
    direct_reentry: bool,
    /// Direct mode: the music is read straight, the stretcher is idle.
    direct: bool,
    /// Raw music position of direct frame 0.
    direct_start_raw_ms: MapMs,
    /// Output frames delivered in direct mode.
    direct_frames: u64,
    /// Output frames the stretcher delivered in a row at an exact 1.0 speed.
    exact_run: u64,
}

impl StretchSpeedProcessor {
    /// Allocates everything the stretcher needs (call outside the audio callback).
    pub fn new(device_rate: u32) -> Self {
        Self {
            stretcher: Stretcher::new(device_rate, 2),
            extra: Vec::new(),
            device_rate,
            active_stages: 1,
            pos_frames: InputFramePos::ZERO,
            start_raw_ms: MapMs::new(0.0),
            pitch: PitchFactor::UNCHANGED,
            in_next: 0,
            out_total: 0,
            direct_enabled: true,
            direct_reentry: true,
            direct: false,
            direct_start_raw_ms: MapMs::new(0.0),
            direct_frames: 0,
            exact_run: 0,
        }
        // Rates outside one stretcher's 0.25..=3.0 range are split over extra stages.
        .with_pitch(PitchFactor::UNCHANGED)
    }

    /// The pitch factor of the output (see [`SpeedMode::PitchShifted`]); set before the stream starts.
    fn with_pitch(mut self, pitch: PitchFactor) -> Self {
        self.pitch = pitch;
        let stages = stages_needed(crate::MIN_RATE / pitch.get()).max(stages_needed(crate::MAX_RATE / pitch.get()));
        self.extra.resize_with(usize::from(stages - 1), || Stretcher::new(self.device_rate, 2));
        self
    }

    fn reset_stages(&mut self, start_raw_ms: MapMs) {
        self.stretcher.reset();
        for stage in &mut self.extra {
            stage.reset();
        }
        self.start_raw_ms = start_raw_ms;
        self.in_next = 0;
        self.out_total = 0;
        self.pos_frames = InputFramePos::ZERO;
    }

    /// Frames at an exact 1.0 after which nothing the stretcher held from an earlier speed is left to play.
    fn settle_frames(&self) -> u64 {
        (2 * self.stretcher.latency_frames() + self.stretcher.hop_frames()) as u64
    }

    /// Whether the stretcher stream can be handed over to direct mode now (speed is exactly 1.0, music at the
    /// device rate). Returns the raw music position of the next output frame.
    fn direct_entry(&self, device_rate: u32) -> Option<MapMs> {
        let ms_per_in = MapMsPerDeviceFrame::from_device_rate(device_rate);
        if self.out_total == 0 {
            // Fresh stream: the next output frame is input frame 0.
            return Some(self.start_raw_ms);
        }
        let hop = self.stretcher.hop_frames() as u64;
        let at_hop_edge = self.out_total.is_multiple_of(hop);
        let src = self.stretcher.source_position();
        // At a hop edge in steady 1.0, the clock (`straight + 1`) and the audio position (`source_position`) agree.
        let steady = (self.stretcher.straight_position() + 1.0 - src).abs() < 1e-6;
        if self.direct_reentry && self.exact_run >= self.settle_frames() && at_hop_edge && steady {
            Some(self.start_raw_ms.after_frames(src, ms_per_in))
        } else {
            None
        }
    }

    /// Back to the stretcher: a new stream that starts at the music position direct mode reached, so the
    /// sound goes on sample for sample and the clock goes on from the same position.
    fn leave_direct(&mut self, device_rate: u32) {
        let ms_per_in = MapMsPerDeviceFrame::from_device_rate(device_rate);
        self.direct = false;
        let start = self.direct_start_raw_ms.after_frames(self.direct_frames as f64, ms_per_in);
        self.reset_stages(start);
        self.active_stages = 1;
        self.exact_run = 0;
    }

    /// Runs the stretcher for `out` (whole frames) at the speed `rate`.
    fn render_stretched(&mut self, music: &MusicBuffer, device_rate: u32, rate: PlaybackRate, out: &mut [f32]) {
        let pitch = self.pitch;
        let ratio = pitch.stretch_ratio(rate);
        let stages = stages_needed(ratio.get());
        if stages != self.active_stages {
            let pos = if self.active_stages == 1 {
                if self.out_total == 0 {
                    InputFramePos::ZERO
                } else {
                    InputFramePos::new(self.stretcher.straight_position() + ratio.get())
                }
            } else {
                self.pos_frames
            };
            let written = self.start_raw_ms.after_input_frames(pos, pitch, device_rate);
            self.reset_stages(written);
            self.active_stages = stages;
        }
        let ms_per_in = MapMsPerDeviceFrame::from_device_rate(device_rate).scaled_by_pitch(pitch);
        let start = self.start_raw_ms;
        // Always hands over full buffers: silence before the track and past its
        // end is real input too, so the stream never ends and input index stays exact.
        // Each pull is one block walk at a constant step (music frames per input frame), starting from
        // the same `f64` position the per-frame version computed for its first frame.
        let per_frame = MusicFramesPerMs::for_rate(music.sample_rate());
        let step = ms_per_in.to_decoded_step(per_frame);
        let origin = start.to_decoded_pos(per_frame);
        let frames = (out.len() / 2) as u64;
        let in_next = &mut self.in_next;
        let mut read = |buf: &mut [f32]| -> usize {
            let n = buf.len() / 2;
            render_block(music, origin, step, *in_next, buf);
            *in_next += n as u64;
            n
        };
        let q = stage_rate(ratio.get(), stages);
        self.stretcher.set_rate(q);
        if stages == 1 {
            self.stretcher.process(&mut read, out);
        } else {
            let extra = &mut self.extra[..usize::from(stages - 1)];
            for stage in extra.iter_mut() {
                stage.set_rate(q);
            }
            pull_stages(extra, &mut |buf| {
                self.stretcher.process(&mut read, buf);
                buf.len() / 2
            }, out);
        }
        self.out_total += frames;
        self.pos_frames = self.pos_frames.after_output_frames(frames, ratio);
    }
}

impl SpeedProcessor for StretchSpeedProcessor {
    fn restart(&mut self, start_raw_ms: f64) {
        self.reset_stages(MapMs::new(start_raw_ms));
        self.direct = false;
        self.direct_frames = 0;
        self.exact_run = 0;
        self.active_stages = 1;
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
        let rate = PlaybackRate::new(rate);
        let exact = rate.is_near_one() && self.pitch.is_unchanged();
        let direct_ok = self.direct_enabled && exact && music.sample_rate() == device_rate;
        if direct_ok && !self.direct
            && let Some(raw_ms) = self.direct_entry(device_rate)
        {
            self.direct = true;
            self.direct_start_raw_ms = raw_ms;
            self.direct_frames = 0;
        }
        if self.direct && !direct_ok {
            self.leave_direct(device_rate);
        }
        if self.direct {
            let ms_per_in = MapMsPerDeviceFrame::from_device_rate(device_rate);
            read_block_unit_step(music, self.direct_start_raw_ms, self.direct_frames, ms_per_in, out);
            self.direct_frames += (out.len() / 2) as u64;
            return;
        }
        self.render_stretched(music, device_rate, rate, out);
        if exact {
            self.exact_run += (out.len() / 2) as u64;
        } else {
            self.exact_run = 0;
        }
    }

    fn written_raw_ms(
        &self,
        _segment_start_ms: f64,
        _segment_frames: u64,
        device_rate: u32,
        rate: f64,
    ) -> f64 {
        let rate = PlaybackRate::new(rate);
        if self.direct {
            return self.direct_start_raw_ms.after_device_frames(self.direct_frames, device_rate).get();
        }
        let pos = if self.active_stages == 1 {
            if self.out_total == 0 {
                InputFramePos::ZERO
            } else {
                InputFramePos::new(self.stretcher.straight_position() + self.pitch.stretch_ratio(rate).get())
            }
        } else {
            self.pos_frames
        };
        self.start_raw_ms.after_input_frames(pos, self.pitch, device_rate).get()
    }
}

/// Builds the configured speed processor (allocates; call outside the callback).
pub(crate) fn make_speed_processor(mode: SpeedMode, device_rate: u32) -> Box<dyn SpeedProcessor> {
    match mode {
        SpeedMode::Resample => Box::new(ResamplingSpeedProcessor::new()),
        SpeedMode::PreservePitch => Box::new(StretchSpeedProcessor::new(device_rate)),
        SpeedMode::PitchShiftedMicros(micros) => Box::new(StretchSpeedProcessor::new(device_rate).with_pitch(PitchFactor::clamped(f64::from(micros) / 1_000_000.0))),
        SpeedMode::PitchShifted(permille) => Box::new(StretchSpeedProcessor::new(device_rate).with_pitch(PitchFactor::new(f64::from(permille) / 1000.0))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::ChunkWriter;
    use std::sync::Arc;

    const DEV: u32 = 48_000;

    /// Deterministic test music: two tones, a little noise and a sharp decaying burst every 0.4 s (so the
    /// stretcher's hit detection has something to take out when the speed is not 1).
    fn signal(frames: usize) -> Vec<f32> {
        let mut seed = 12345u32;
        let mut out = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            let noise = ((seed >> 9) as f32 / (1u32 << 23) as f32 - 0.5) * 0.02;
            let t = i as f32 / DEV as f32;
            let into_burst = i % 19_200;
            let burst = if into_burst < 2400 { noise * 160.0 * (-(into_burst as f32) / 400.0).exp() } else { 0.0 };
            let l = 0.3 * (t * 440.0 * std::f32::consts::TAU).sin() + noise + burst;
            let r = 0.25 * (t * 660.0 * std::f32::consts::TAU).sin() - noise + burst;
            out.push(l);
            out.push(r);
        }
        out
    }

    fn music(rate: u32, shift: u32, data: &[f32]) -> Arc<MusicBuffer> {
        let buf = MusicBuffer::new(shift, data.len() / 2 / (1 << shift) + 4, rate);
        let mut w = ChunkWriter::new(&buf, Some(0));
        w.write(0, data);
        w.finish(true);
        buf
    }

    fn max_diff(a: &[f32], b: &[f32]) -> f32 {
        a.iter().zip(b).map(|(x, y)| (x - y).abs()).fold(0.0, f32::max)
    }

    /// At 1.0 the fast path gives what the stretcher gives, and the same clock.
    #[test]
    fn extreme_tempo_stage_rates_match_the_requested_clock() {
        let m = music(DEV, 10, &signal(DEV as usize));
        for (pitch, speed) in [(1.0, crate::MIN_RATE), (crate::MIN_RATE, crate::MAX_RATE), (crate::MAX_RATE, crate::MIN_RATE)] {
            let mut p = StretchSpeedProcessor::new(DEV).with_pitch(PitchFactor::new(pitch));
            let mut out = [0.0; 960];
            p.render(&m, DEV, speed, 0.0, 0, &mut out);
            let actual = p.extra[..usize::from(p.active_stages - 1)].iter().fold(p.stretcher.rate() * pitch, |v, stage| v * stage.rate());
            assert!((actual - speed).abs() < 1e-10, "pitch {pitch}: requested {speed}, actual {actual}");
        }
    }

    #[test]
    fn daycore_slow_replay_keeps_the_fractional_pitch() {
        let data: Vec<_> = (0..DEV).flat_map(|i| {
            let v = (std::f64::consts::TAU * 8000.0 * f64::from(i) / f64::from(DEV)).sin() as f32;
            [v, v]
        }).collect();
        let m = music(DEV, 10, &data);
        let mut p = make_speed_processor(SpeedMode::pitch_shifted(0.75 * 0.05), DEV);
        p.restart(0.0);
        let mut out = [0.0; 960];
        let mut last = 0.0;
        let mut crossings = 0;
        for block in 0..250 {
            p.render(&m, DEV, 0.8 * 0.05, 0.0, 0, &mut out);
            for &v in out.iter().step_by(2) {
                if block >= 50 && last < 0.0 && v >= 0.0 {
                    crossings += 1;
                }
                last = v;
            }
        }
        let hz = f64::from(crossings) / 2.0;
        assert!((hz - 300.0).abs() < 3.0, "expected 300 Hz, got {hz}");
    }

    #[test]
    fn stretch_direct_equals_stretcher_at_unit_speed() {
        let data = signal(DEV as usize * 4);
        let m = music(DEV, 10, &data);
        for start in [1234.5678, 0.0, -50.0, 3500.25] {
            let mut a = StretchSpeedProcessor::new(DEV);
            let mut b = StretchSpeedProcessor::new(DEV);
            b.direct_enabled = false;
            a.restart(start);
            b.restart(start);
            let mut worst = 0.0f32;
            let mut oa = vec![0.0f32; 4096];
            let mut ob = vec![0.0f32; 4096];
            // Odd block sizes, including ones that cross the 1024-frame chunk edges and the end of the music.
            for &n in [128usize, 128, 480, 37, 1000, 2048, 1, 333, 128].iter().cycle().take(180) {
                a.render(&m, DEV, 1.0, 0.0, 0, &mut oa[..n * 2]);
                b.render(&m, DEV, 1.0, 0.0, 0, &mut ob[..n * 2]);
                worst = worst.max(max_diff(&oa[..n * 2], &ob[..n * 2]));
                let (ca, cb) = (a.written_raw_ms(0.0, 0, DEV, 1.0), b.written_raw_ms(0.0, 0, DEV, 1.0));
                assert!((ca - cb).abs() < 1e-6, "clock differs: direct {ca} stretcher {cb}");
            }
            assert!(a.direct && !b.direct);
            assert!(worst < 1e-5, "start {start}: direct differs from the stretcher by {worst}");
        }
    }

    /// The resampler's fast path (rate 1, equal sample rates) equals its per-frame path.
    #[test]
    fn resampler_unit_step_equals_per_frame_path() {
        let data = signal(DEV as usize * 2);
        let m = music(DEV, 10, &data);
        let mut p = ResamplingSpeedProcessor::new();
        let mut fast = vec![0.0f32; 1000];
        for (seg_start, first) in [(0.0, 0u64), (777.7, 1234), (-20.0, 0), (1990.0, 500)] {
            for blk in 0..40u64 {
                let first_frame = first + blk * 500;
                p.render(&m, DEV, 1.0, seg_start, first_frame, &mut fast);
                let ms = 1000.0 / f64::from(DEV);
                let mut slow = vec![0.0f32; 1000];
                for (k, f) in slow.as_chunks_mut::<2>().0.iter_mut().enumerate() {
                    let (l, r) = read_music(&m, seg_start + (first_frame + k as u64) as f64 * ms);
                    f[0] = l;
                    f[1] = r;
                }
                assert!(max_diff(&fast, &slow) < 1e-5, "block {blk} from {seg_start}");
            }
        }
    }

    /// Music at another rate than the device keeps the general path.
    #[test]
    fn unequal_rates_do_not_take_the_fast_path() {
        let data = signal(44_100 * 2);
        let m = music(44_100, 10, &data);
        let mut p = StretchSpeedProcessor::new(DEV);
        p.restart(0.0);
        let mut out = vec![0.0f32; 512];
        p.render(&m, DEV, 1.0, 0.0, 0, &mut out);
        assert!(!p.direct);
    }

    /// After a trip through other speeds, handing the stream to direct mode changes nothing: a twin that stays on
    /// the stretcher produces the same sound and the same clock from then on (music with sharp hits, which the
    /// stretcher takes out at other speeds, so anything it still held from them would show).
    #[test]
    fn direct_reentry_is_invisible() {
        let data = signal(DEV as usize * 6);
        let m = music(DEV, 10, &data);
        let mut a = StretchSpeedProcessor::new(DEV);
        let mut b = StretchSpeedProcessor::new(DEV);
        b.direct_reentry = false;
        a.restart(250.0);
        b.restart(250.0);
        let mut oa = vec![0.0f32; 480 * 2];
        let mut ob = vec![0.0f32; 480 * 2];
        let plan: [(f64, usize); 5] = [(1.0, 20), (0.75, 120), (1.5, 120), (1.0, 100), (1.0, 100)];
        let mut worst = 0.0f32;
        let mut compared = 0;
        for &(rate, blocks) in &plan {
            for _ in 0..blocks {
                a.render(&m, DEV, rate, 0.0, 0, &mut oa);
                b.render(&m, DEV, rate, 0.0, 0, &mut ob);
                if a.direct && rate == 1.0 && b.out_total > 0 {
                    worst = worst.max(max_diff(&oa, &ob));
                    compared += 1;
                    let (ca, cb) = (a.written_raw_ms(0.0, 0, DEV, rate), b.written_raw_ms(0.0, 0, DEV, rate));
                    assert!((ca - cb).abs() < 1e-6, "clock differs: direct {ca} stretcher {cb}");
                }
            }
        }
        assert!(compared > 20, "direct mode never came back ({compared} blocks compared)");
        assert!(worst < 1e-5, "direct differs from the stretcher by {worst}");
    }

    /// 1.0 -> 0.8 -> 1.0 -> 1.25 -> 1.0 -> 0.8 -> 1.0: no jump in the sound, the clock keeps its pace, and direct
    /// mode comes back once the stretcher has settled at 1.0.
    #[test]
    fn rate_changes_to_and_from_unit_speed_are_seamless() {
        // A pure tone, so any seam shows as a step far above the tone's own slope.
        let frames = DEV as usize * 8;
        let mut data = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = 0.5 * (i as f32 / DEV as f32 * 440.0 * std::f32::consts::TAU).sin();
            data.push(v);
            data.push(v);
        }
        let m = music(DEV, 10, &data);
        let slope = 0.5 * std::f32::consts::TAU * 440.0 / DEV as f32;
        for enabled in [true, false] {
            let mut p = StretchSpeedProcessor::new(DEV);
            p.direct_enabled = enabled;
            p.restart(100.0);
            let mut out = vec![0.0f32; 480 * 2];
            let mut prev = (0.0f32, 0.0f32);
            let mut worst = 0.0f32;
            let mut worst_clock = 0.0f64;
            let mut re_entered = false;
            let mut was_direct_at_first = false;
            let plan: [(f64, usize); 7] =
                [(1.0, 100), (0.8, 150), (1.0, 150), (1.25, 100), (1.0, 150), (0.8, 50), (1.0, 150)];
            for (step, &(rate, blocks)) in plan.iter().enumerate() {
                for b in 0..blocks {
                    let before = p.written_raw_ms(0.0, 0, DEV, rate);
                    p.render(&m, DEV, rate, 0.0, 0, &mut out);
                    let after = p.written_raw_ms(0.0, 0, DEV, rate);
                    for f in out.as_chunks::<2>().0.iter() {
                        worst = worst.max((f[0] - prev.0).abs()).max((f[1] - prev.1).abs());
                        prev = (f[0], f[1]);
                    }
                    // The clock moves by the music time this block covers (a rate change may slew it a little).
                    let expect = 480.0 * rate / f64::from(DEV) * 1000.0;
                    worst_clock = worst_clock.max((after - before - expect).abs());
                    let tol = if b < 4 { 2.5 } else { 0.01 };
                    assert!(
                        (after - before - expect).abs() < tol,
                        "enabled {enabled} step {step} block {b}: clock moved {} ms, expected {expect}",
                        after - before
                    );
                    if step == 0 && b == 99 {
                        was_direct_at_first = p.direct;
                    }
                    if step == 2 && b == 149 {
                        re_entered = p.direct;
                    }
                }
            }
            eprintln!("enabled {enabled}: worst sample step {worst} (tone slope {slope}), worst clock error {worst_clock} ms");
            assert!(worst < slope * 2.0 + 0.002, "enabled {enabled}: step of {worst} in the sound (tone slope {slope})");
            if enabled {
                assert!(was_direct_at_first, "fresh stream at 1.0 should be direct");
                assert!(re_entered, "direct mode did not come back after settling at 1.0");
            }
        }
    }

    #[test]
    fn pitch_shifted_half_at_unit_rate_stays_off_the_direct_bypass_and_keeps_half_pitch() {
        let frames = DEV as usize * 6;
        let mut data = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = 0.5 * (std::f64::consts::TAU * 1000.0 * i as f64 / f64::from(DEV)).sin() as f32;
            data.push(v);
            data.push(v);
        }
        let m = music(DEV, 10, &data);
        let mut p = StretchSpeedProcessor::new(DEV).with_pitch(PitchFactor::new(0.5));
        p.restart(0.0);
        let mut out = vec![0.0f32; 480 * 2];
        let mut heard = Vec::new();
        for blk in 0..200 {
            p.render(&m, DEV, 1.0, 0.0, 0, &mut out);
            assert!(!p.direct, "pitch 0.5 at rate 1.0 must not take the direct unit-rate bypass");
            if blk >= 20 {
                heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
            }
        }
        let mut crossings = Vec::new();
        for i in 1..heard.len() {
            if heard[i - 1] < 0.0 && heard[i] >= 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-heard[i - 1] / (heard[i] - heard[i - 1])));
            }
        }
        assert!(crossings.len() > 10, "too few crossings: {}", crossings.len());
        let hz = (crossings.len() - 1) as f64 * f64::from(DEV)
            / (crossings[crossings.len() - 1] - crossings[0]);
        assert!((hz / 500.0 - 1.0).abs() < 0.01, "1000 Hz at pitch 0.5 came out at {hz} Hz");
        let clock = p.written_raw_ms(0.0, 0, DEV, 1.0);
        let expect = 200.0 * 480.0 / f64::from(DEV) * 1000.0;
        assert!((clock - expect).abs() < 0.01, "clock {clock} ms after 200 blocks, expected {expect} ms");
    }

    #[test]
    fn pitch_shifted_half_at_rate_two_stretches_in_two_stages_without_clamping() {
        let frames = DEV as usize * 6;
        let mut data = Vec::with_capacity(frames * 2);
        for i in 0..frames {
            let v = 0.5 * (std::f64::consts::TAU * 1000.0 * i as f64 / f64::from(DEV)).sin() as f32;
            data.push(v);
            data.push(v);
        }
        let m = music(DEV, 10, &data);
        let mut p = StretchSpeedProcessor::new(DEV).with_pitch(PitchFactor::new(0.5));
        p.restart(0.0);
        let mut out = vec![0.0f32; 480 * 2];
        let mut heard = Vec::new();
        for blk in 0..200 {
            p.render(&m, DEV, 2.0, 0.0, 0, &mut out);
            assert!(!p.direct, "pitch 0.5 must not take the direct unit-rate bypass");
            if blk >= 50 {
                heard.extend(out.as_chunks::<2>().0.iter().map(|f| f[0]));
            }
        }
        let mut crossings = Vec::new();
        for i in 1..heard.len() {
            if heard[i - 1] < 0.0 && heard[i] >= 0.0 {
                crossings.push(i as f64 - 1.0 + f64::from(-heard[i - 1] / (heard[i] - heard[i - 1])));
            }
        }
        assert!(crossings.len() > 10, "too few crossings: {}", crossings.len());
        let hz = (crossings.len() - 1) as f64 * f64::from(DEV)
            / (crossings[crossings.len() - 1] - crossings[0]);
        assert!((hz / 500.0 - 1.0).abs() < 0.01, "1000 Hz at pitch 0.5 and rate 2 came out at {hz} Hz");
        let clock = p.written_raw_ms(0.0, 0, DEV, 2.0);
        let expect = 200.0 * 2.0 * 480.0 / f64::from(DEV) * 1000.0;
        assert!((clock - expect).abs() < 0.01, "clock {clock} ms after 200 blocks at rate 2, expected {expect} ms");
    }

    #[test]
    fn typed_boundaries_preserve_f64_arithmetic() {
        for &device_rate in &[44_100u32, 48_000, 96_000] {
            for &rate in &[crate::MIN_RATE, 0.75, 1.0, 1.25, crate::MAX_RATE] {
                let typed = PlaybackRate::new(rate);
                assert_eq!(typed.get().to_bits(), rate.to_bits());
                assert_eq!(
                    typed.map_ms_per_device_frame(device_rate).get().to_bits(),
                    ((1000.0 / f64::from(device_rate)) * rate).to_bits()
                );
                assert_eq!(
                    MapMs::new(1234.5678).after_scaled_device_frames(480, device_rate, typed).get().to_bits(),
                    (1234.5678 + (480.0 / f64::from(device_rate)) * 1000.0 * rate).to_bits()
                );
                assert_eq!(
                    MapMs::new(-50.25).after_device_frames(17, device_rate).get().to_bits(),
                    (-50.25 + (17.0 / f64::from(device_rate)) * 1000.0).to_bits()
                );
                assert_eq!(
                    MapMs::new(10.0).after_frames(13.5, MapMsPerDeviceFrame::from_device_rate(device_rate)).get().to_bits(),
                    (10.0 + 13.5 * (1000.0 / f64::from(device_rate))).to_bits()
                );
            }
        }
        for &music_rate in &[44_100u32, 48_000] {
            let per_frame = MusicFramesPerMs::for_rate(music_rate);
            let ms = MapMs::new(987.654321);
            assert_eq!(
                ms.to_decoded_pos(per_frame).get().to_bits(),
                (987.654321 * (f64::from(music_rate) / 1000.0)).to_bits()
            );
        }
        let pitch = PitchFactor::new(0.5);
        assert_eq!(
            pitch.stretch_ratio(PlaybackRate::new(2.0)).get().to_bits(),
            (2.0f64 / 0.5).to_bits()
        );
        assert_eq!(PitchFactor::clamped(99.0).get(), crate::MAX_RATE);
        assert_eq!(
            MapMs::new(250.0).after_input_frames(InputFramePos::new(120.0), pitch, DEV).get().to_bits(),
            (250.0 + (120.0 * 0.5 / f64::from(DEV)) * 1000.0).to_bits()
        );
    }
}
