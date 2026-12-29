//! Constructing an [`AudioEngine`]: a real device, a silent (device-free, real-time) engine, and a fake
//! device for tests, plus the internal constructor and the control-state lock every other method takes.
//! Split out of `lib.rs`.
use super::*;

impl AudioEngine {
    /// Creates an [`AudioEngine`] connected to the system's default output device
    /// (direct WASAPI `IAudioClient3` low-latency shared mode by default on Windows,
    /// with automatic fallback to plain `IAudioClient` shared and then `cpal`).
    ///
    /// With `cfg.exclusive` the exclusive device is tried first. When Windows refuses it (exclusive mode switched
    /// off for the device, or another program holds it) the engine opens in shared mode instead and
    /// [`exclusive_refused`](Self::exclusive_refused) says why: the caller must show that, never swallow it.
    pub fn new(cfg: AudioConfig) -> Result<Self, AudioError> {
        Self::new_with(cfg, open_stream)
    }

    /// [`new`](Self::new) with the device opener injected (tests make exclusive fail without touching the device).
    pub(crate) fn new_with(cfg: AudioConfig, open: impl Fn(&AudioConfig, &Shared) -> Result<Streams, AudioError>) -> Result<Self, AudioError> {
        // Exact buffer/period frames are written once the device opens.
        let shared = Shared::new(TimeSource::real(), cfg.buffer_frames.unwrap_or(0), 0);
        let mut cfg = cfg;
        let orig_exclusive = cfg.exclusive;
        let requested_device = cfg.device_id.clone();
        let mut refused = None;
        let open_default = |cfg: &mut AudioConfig, refused: &mut Option<String>| -> Result<Streams, AudioError> {
            match open(cfg, &shared) {
                Err(e) if cfg.exclusive && cfg.backend == BackendPreference::Auto && exclusive_refusal(&e).is_some() => {
                    // lazer has no exclusive switch for this; a player who has it on must still be able to play.
                    *refused = exclusive_refusal(&e);
                    cfg.exclusive = false;
                    open(cfg, &shared)
                }
                other => other,
            }
        };
        let opened = if cfg.device_id.is_some() {
            match open_default(&mut cfg, &mut refused) {
                Ok(opened) => opened,
                Err(_) => {
                    cfg.device_id = None;
                    cfg.exclusive = orig_exclusive;
                    refused = None;
                    open_default(&mut cfg, &mut refused)?
                }
            }
        } else {
            open_default(&mut cfg, &mut refused)?
        };
        let (backend, mut info, cmd_tx, garbage_rx) = opened;
        if let Some(why) = &refused {
            info.fallback_reason = Some(format!("exclusive mode refused ({why}); using shared mode"));
        }
        shared.stats.buffer_frames.store(u64::from(info.buffer_frames), Ordering::Relaxed);
        shared.stats.period_frames.store(u64::from(info.period_frames), Ordering::Relaxed);
        let mut engine = Self::from_parts(cfg, shared, None, backend, info, cmd_tx, garbage_rx, requested_device);
        engine.exclusive_refused = refused;
        Ok(engine)
    }

    /// Why the exclusive device was not used although it was asked for (`None` when it was, or was not asked for).
    pub fn exclusive_refused(&self) -> Option<&str> {
        self.exclusive_refused.as_deref()
    }

    /// An engine with no output device, like lazer's "No sound" device: the clock runs in real time, music and
    /// hit sounds are mixed and thrown away, nothing is heard. For a PC with no sound output (none plugged in,
    /// all disabled, a remote session).
    ///
    /// Fails (with [`AudioError::Device`]) when its helper thread cannot be started: without it nothing would read
    /// the command queue.
    pub fn new_silent(cfg: AudioConfig) -> Result<Self, AudioError> {
        Self::new_silent_with(cfg, Arc::new(AtomicBool::new(false)), |name, job| {
            std::thread::Builder::new().name(name).spawn(job).map(|_| ())
        })
    }

    /// [`new_silent`](Self::new_silent) with the thread start injected, and a `hold` flag that stalls the helper
    /// thread while set (tests: a late thread).
    pub(crate) fn new_silent_with(
        cfg: AudioConfig,
        hold: Arc<AtomicBool>,
        spawn: impl FnOnce(String, Box<dyn FnOnce() + Send>) -> std::io::Result<()>,
    ) -> Result<Self, AudioError> {
        let shared = Shared::new(TimeSource::real(), SILENT_BUFFER, SILENT_BUFFER);
        let device_cfg = FakeDeviceConfig { sample_rate: SILENT_RATE, channels: SILENT_CHANNELS, buffer_frames: SILENT_BUFFER, output_delay: Duration::ZERO };
        let (mut device, mut info, cmd_tx, garbage_rx) = Self::fake_stream(&cfg, &shared, &Arc::new(AtomicU64::new(0)), &device_cfg);
        device.follow_wall_clock();
        info.device_name = "No sound".to_string();
        info.fallback_reason = Some("no audio output device; the sound is switched off".to_string());
        let stop = Arc::new(AtomicBool::new(false));
        let thread_stop = Arc::clone(&stop);
        let started = Instant::now();
        spawn(
            "audio-silent".to_string(),
            Box::new(move || {
                let mut buf = vec![0.0f32; SILENT_MAX_PULL as usize * usize::from(SILENT_CHANNELS)];
                let mut pulled: u64 = 0;
                while !thread_stop.load(Ordering::Acquire) {
                    if !hold.load(Ordering::Acquire) {
                        let due = (started.elapsed().as_nanos() * u128::from(SILENT_RATE) / 1_000_000_000) as u64;
                        let (frames, now_pulled) = silent_pull_plan(due, pulled);
                        pulled = now_pulled;
                        if frames > 0 {
                            device.pull_into(&mut buf[..frames as usize * usize::from(SILENT_CHANNELS)]);
                        }
                    }
                    std::thread::sleep(Duration::from_millis(2));
                }
            }),
        )
        .map_err(|e| AudioError::Device(format!("cannot start the silent audio thread: {e}")))?;
        let requested_device = cfg.device_id.clone();
        let mut engine = Self::from_parts(cfg, shared, None, OutputBackend::Fake, info, cmd_tx, garbage_rx, requested_device);
        engine.silent_stop = Some(stop);
        Ok(engine)
    }

    /// Whether this engine has no real device (made by [`new_silent`](Self::new_silent)).
    pub fn is_silent(&self) -> bool {
        self.silent_stop.is_some()
    }

    /// Creates a device-free [`AudioEngine`] paired with a [`FakeAudioDevice`]
    /// for deterministic testing and benchmarking with no sound card.
    pub fn new_fake(cfg: AudioConfig, device_cfg: FakeDeviceConfig) -> (Self, FakeAudioDevice) {
        let (time, time_ns) = TimeSource::fake();
        let shared = Shared::new(time, device_cfg.buffer_frames, device_cfg.buffer_frames);
        let (device, info, cmd_tx, garbage_rx) =
            Self::fake_stream(&cfg, &shared, &time_ns, &device_cfg);
        let requested_device = cfg.device_id.clone();
        let engine = Self::from_parts(
            cfg,
            shared,
            Some(time_ns),
            OutputBackend::Fake,
            info,
            cmd_tx,
            garbage_rx,
            requested_device,
        );
        (engine, device)
    }

    pub(crate) fn fake_stream(
        cfg: &AudioConfig,
        sh: &Shared,
        time_ns: &Arc<AtomicU64>,
        device_cfg: &FakeDeviceConfig,
    ) -> (FakeAudioDevice, OpenedDeviceInfo, Producer<Cmd>, Consumer<Garbage>) {
        let (cmd_tx, cmd_rx) = RingBuffer::new(CMD_QUEUE_CAPACITY);
        let (garbage_tx, garbage_rx) = RingBuffer::new(GARBAGE_QUEUE_CAPACITY);
        let mixer = sh.mixer(
            cmd_rx,
            garbage_tx,
            device_cfg.sample_rate,
            usize::from(device_cfg.channels),
            cfg,
            false,
        );
        let device = FakeAudioDevice::new(
            mixer,
            Arc::clone(time_ns),
            device_cfg,
            Arc::clone(&sh.error_slot),
        );
        let info = OpenedDeviceInfo {
            device_name: "FakeAudioDevice".to_string(),
            output_path: OutputPath::Fake,
            fallback_reason: None,
            sample_rate: device_cfg.sample_rate,
            channels: device_cfg.channels,
            period_frames: device_cfg.buffer_frames,
            buffer_frames: device_cfg.buffer_frames,
            raw_mode: false,
        };
        (device, info, cmd_tx, garbage_rx)
    }

    #[allow(clippy::too_many_arguments)]
    fn from_parts(
        cfg: AudioConfig,
        shared: Shared,
        fake_time: Option<Arc<AtomicU64>>,
        backend: OutputBackend,
        info: OpenedDeviceInfo,
        cmd_tx: Producer<Cmd>,
        garbage_rx: Consumer<Garbage>,
        device_id: Option<String>,
    ) -> Self {
        let speed_mode = cfg.speed_mode;
        let exclusive = cfg.exclusive;
        Self {
            cfg,
            shared,
            fake_time,
            silent_stop: None,
            exclusive_refused: None,
            sample_count: AtomicU32::new(0),
            playing_flag: AtomicBool::new(false),
            control: Mutex::new(ControlState {
                cmd_tx,
                garbage_rx,
                in_flight_garbage: 0,
                epoch: 0,
                seek_epoch: 0,
                playing: false,
                rate: 1.0,
                control_noncontinuous: false,
                sample_generation: 0,
                backend,
                info,
                music: None,
                music_meta: None,
                speed_mode,
                exclusive,
                device_id,
                sources: Vec::new(),
                ui_sources: HashMap::new(),
                reopen_count: 0,
                last_recover: None,
            }),
        }
    }

    pub(crate) fn lock(&self) -> std::sync::MutexGuard<'_, ControlState> {
        self.control.lock().unwrap_or_else(|e| e.into_inner())
    }
}
