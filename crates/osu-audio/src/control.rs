//! State shared between the engine (game thread) and the sound callback (`Shared`), the game-thread control
//! state (`ControlState`), and opening a real output stream wired to a fresh mixer (`open_stream`, with the
//! exclusive-refusal rule). Split out of `lib.rs`; the `AudioEngine` methods themselves live in `create`,
//! `music`, `transport`, `samples` and `reopen`.

use super::*;

/// A loaded sample as decoded (stereo, at the file's own rate), kept so it can be
/// converted again when the device rate changes.
pub(crate) struct SampleSource {
    pub(crate) samples: Vec<f32>,
    pub(crate) rate: u32,
    /// `Sample.PlaybackConcurrency`
    pub(crate) concurrency: usize,
}

impl SampleSource {
    pub(crate) fn for_device(&self, device_rate: u32) -> Arc<SampleBuffer> {
        let samples = resample_stereo_offline(&self.samples, self.rate, device_rate);
        let frames = samples.len() / 2;
        Arc::new(SampleBuffer { samples, frames, concurrency: self.concurrency })
    }
}

/// Everything the engine shares with the sound callback (all of it survives a re-open).
#[derive(Clone)]
pub(crate) struct Shared {
    pub(crate) clock: Arc<ClockShared>,
    pub(crate) stats: Arc<StatsShared>,
    pub(crate) error_slot: Arc<StreamErrorSlot>,
    pub(crate) volumes: Arc<[AtomicU32; 3]>,
    pub(crate) track_fx: Arc<filter::TrackFx>,
    pub(crate) triggers: Arc<TriggerQueue>,
    pub(crate) loops: Arc<LoopBank>,
    pub(crate) sample_ids: Arc<SampleIds>,
}

impl Shared {
    pub(crate) fn new(time: TimeSource, buffer_frames: u32, period_frames: u32) -> Self {
        Self {
            clock: Arc::new(ClockShared::new(time)),
            stats: Arc::new(StatsShared::new(buffer_frames, period_frames)),
            error_slot: Arc::new(StreamErrorSlot::new()),
            volumes: Arc::new([
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
                AtomicU32::new(1.0f32.to_bits()),
            ]),
            track_fx: Arc::new(filter::TrackFx::new()),
            triggers: Arc::new(TriggerQueue::new(TRIGGER_QUEUE_CAPACITY)),
            loops: Arc::new(LoopBank::new()),
            sample_ids: Arc::new(std::array::from_fn(|_| AtomicU32::new(mixer::NOT_WATCHED))),
        }
    }

    pub(crate) fn mixer(
        &self,
        cmd_rx: Consumer<Cmd>,
        garbage_tx: Producer<Garbage>,
        rate: u32,
        channels: usize,
        cfg: &AudioConfig,
        steady_latency: bool,
    ) -> Mixer {
        Mixer::new(
            cmd_rx,
            garbage_tx,
            Arc::clone(&self.clock),
            Arc::clone(&self.stats),
            Arc::clone(&self.volumes),
            Arc::clone(&self.track_fx),
            Arc::clone(&self.triggers),
            Arc::clone(&self.loops),
            Arc::clone(&self.sample_ids),
            rate,
            channels,
            cfg.music_offset_ms,
            cfg.speed_mode,
            steady_latency,
        )
    }
}

pub(crate) struct ControlState {
    pub(crate) cmd_tx: Producer<Cmd>,
    pub(crate) garbage_rx: Consumer<Garbage>,
    /// Upper bound on `Garbage` items either queued in `cmd_tx` (as pending replacements)
    /// or waiting in `garbage_rx`, bounded to `GARBAGE_QUEUE_CAPACITY` so the sound
    /// thread never drops an `Arc`.
    pub(crate) in_flight_garbage: usize,
    pub(crate) epoch: u64,
    pub(crate) seek_epoch: u64,
    pub(crate) playing: bool,
    pub(crate) rate: f64,
    pub(crate) sample_generation: u32,
    pub(crate) backend: OutputBackend,
    pub(crate) info: OpenedDeviceInfo,
    pub(crate) music: Option<Arc<MusicBuffer>>,
    /// What the music was loaded from, for the length estimate while it still loads.
    pub(crate) music_meta: Option<(ProbeInfo, Option<f64>, usize)>,
    /// The speed mode in use (it can change after the engine is opened).
    pub(crate) speed_mode: SpeedMode,
    /// Whether the device is (to be) opened in exclusive mode; `set_exclusive` changes it and reopens.
    pub(crate) exclusive: bool,
    pub(crate) sources: Vec<(SampleId, SampleSource)>,
    pub(crate) ui_sources: HashMap<PathBuf, (SampleId, SampleSource)>,
    pub(crate) reopen_count: u64,
    pub(crate) last_recover: Option<Instant>,
}

/// Increments an epoch while skipping `0` so a live control epoch never collides
/// with a freshly constructed mixer's initial `applied_epoch == 0`.
#[inline]
pub(crate) fn next_epoch(epoch: u64) -> u64 {
    let n = epoch.wrapping_add(1);
    if n == 0 { 1 } else { n }
}

impl ControlState {
    pub(crate) fn drain_garbage(&mut self) {
        while self.garbage_rx.pop().is_ok() {
            self.in_flight_garbage = self.in_flight_garbage.saturating_sub(1);
        }
    }

    pub(crate) fn has_room(&self, garbage_needed: usize) -> bool {
        !self.cmd_tx.is_full() && self.in_flight_garbage + garbage_needed <= GARBAGE_QUEUE_CAPACITY
    }

    pub(crate) fn push_cmd(&mut self, cmd: Cmd) -> Result<(), AudioError> {
        self.cmd_tx.push(cmd).map_err(|_| AudioError::CommandQueueFull)
    }
}

pub(crate) type Streams = (
    OutputBackend,
    OpenedDeviceInfo,
    Producer<Cmd>,
    Consumer<Garbage>,
);

/// The reason Windows gave when it would not open the exclusive device for a reason that shared mode does not share:
/// exclusive mode switched off for the device (`AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED`), or another program holding it
/// (`AUDCLNT_E_DEVICE_IN_USE`). Any other error (a device switch in the middle of the open, a format Windows does not
/// accept, a lost service) is not a refusal and keeps failing the open as before.
pub(crate) fn exclusive_refusal(e: &AudioError) -> Option<String> {
    match e {
        AudioError::ExclusiveMode(why)
            if !why.starts_with("no supported exclusive-mode format")
                // off Windows (no exclusive mode at all) only that one refusal falls back, reported the same way
                && (why.contains("AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED") || why.contains("AUDCLNT_E_DEVICE_IN_USE") || (cfg!(not(windows)) && why.contains("exclusive audio mode is not available on this platform"))) =>
        {
            Some(why.clone())
        }
        _ => None,
    }
}

/// Opens the default output device with a new mixer wired to `sh`.
pub(crate) fn open_stream(cfg: &AudioConfig, sh: &Shared) -> Result<Streams, AudioError> {
    type ControlChannels = (Producer<Cmd>, Consumer<Garbage>);
    let control_channels: Arc<Mutex<Option<ControlChannels>>> = Arc::new(Mutex::new(None));
    let channels_for_mixer = Arc::clone(&control_channels);
    let sh_for_mixer = sh.clone();
    let cfg_for_mixer = cfg.clone();

    let (backend, info) = open_real_device(
        cfg,
        Arc::clone(&sh.error_slot),
        move |dev_rate, dev_channels| {
            let (cmd_tx, cmd_rx) = RingBuffer::new(CMD_QUEUE_CAPACITY);
            let (garbage_tx, garbage_rx) = RingBuffer::new(GARBAGE_QUEUE_CAPACITY);
            *channels_for_mixer.lock().unwrap_or_else(|e| e.into_inner()) =
                Some((cmd_tx, garbage_rx));
            sh_for_mixer.mixer(
                cmd_rx,
                garbage_tx,
                dev_rate,
                dev_channels,
                &cfg_for_mixer,
                cfg!(windows),
            )
        },
    )?;

    let (cmd_tx, garbage_rx) = control_channels
        .lock()
        .unwrap_or_else(|e| e.into_inner())
        .take()
        .expect("open_real_device always constructs a mixer on Ok");
    Ok((backend, info, cmd_tx, garbage_rx))
}
