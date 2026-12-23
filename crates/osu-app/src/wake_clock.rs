//! Punctual wake-ups for the frame cap on Windows.
//!
//! Windows ends a timed wait on its clock interrupt. The interrupt comes every 0.5 ms at best, and only while some timer is
//! close: during a frame's own work none is, the clock slows down, and the next wait ends up to a millisecond late. A thread
//! that keeps a short timer pending holds the clock at its fast rate, so a wait ends on the first 0.5 ms tick after its time.
//!
//! Ryzen 5 5600X, Windows 11, 1000 waits a second, wake-up lateness p99: 1.1 ms before, 0.9 ms with the 0.5 ms resolution
//! alone, 0.7 ms with the thread alone, 0.2 to 0.5 ms with both.

/// How long before a frame is due its wait should end while the clock is held: nearly the 0.5 ms a wait can run over.
/// Borderless play at a 1000 fps cap, p99 / p99.9 frame interval and share of one core: 1.16 / 1.48 ms and 48 % with this,
/// 1.15 / 1.48 ms and 58 % with 500 us, 1.57 / 1.95 ms and 41 % with neither held clock nor spin (lazer 1.38 / 2.0 ms, 167 %).
pub const MARGIN: std::time::Duration = std::time::Duration::from_micros(400);

/// Holds the clock at its fast rate for the next 100 ms. The play calls it each time it starts to wait for a frame, so a menu,
/// a pause without a cap or a hidden window lets the clock go by itself.
pub fn hold() {
    keeper::hold();
}

mod keeper {
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::thread::Thread;
    use std::time::Instant;
    use windows::Win32::Foundation::{CloseHandle, HANDLE};
    use windows::Win32::System::Threading::{
        CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, CreateWaitableTimerExW, SetWaitableTimer, TIMER_ALL_ACCESS, WaitForSingleObject,
    };

    #[link(name = "ntdll", kind = "raw-dylib")]
    unsafe extern "system" {
        /// `resolution` in 100 ns units; `set` 0 takes the request back.
        fn NtSetTimerResolution(resolution: u32, set: u8, current: *mut u32) -> i32;
    }

    const KEEP_MS: u64 = 100;
    /// 0.9 ms in 100 ns units, relative.
    const DUE: i64 = -9_000;

    static LAST_HOLD_MS: AtomicU64 = AtomicU64::new(0);
    static IDLE: AtomicBool = AtomicBool::new(true);
    static THREAD: OnceLock<Option<Thread>> = OnceLock::new();

    fn now_ms() -> u64 {
        static START: OnceLock<Instant> = OnceLock::new();
        START.get_or_init(Instant::now).elapsed().as_millis() as u64
    }

    pub fn hold() {
        LAST_HOLD_MS.store(now_ms(), Ordering::Relaxed);
        // The thread may go idle just after this look: the next frame's call wakes it.
        if IDLE.load(Ordering::Acquire) {
            let thread = THREAD.get_or_init(|| {
                std::thread::Builder::new().name("osu-rs wake clock".into()).spawn(run).ok().map(|t| t.thread().clone())
            });
            IDLE.store(false, Ordering::Release);
            if let Some(t) = thread {
                t.unpark();
            }
        }
    }

    fn request(on: bool) {
        let mut current = 0;
        // SAFETY: `current` outlives the call. A refused request leaves the resolution as it was.
        unsafe { NtSetTimerResolution(5_000, u8::from(on), &mut current) };
    }

    fn run() {
        // SAFETY: no name and no attributes; the handle is closed below.
        let Ok(timer) = (unsafe { CreateWaitableTimerExW(None, None, CREATE_WAITABLE_TIMER_HIGH_RESOLUTION, TIMER_ALL_ACCESS.0) }) else {
            return; // Windows before 10 1803: waits stay as they were
        };
        loop {
            while IDLE.load(Ordering::Acquire) {
                std::thread::park();
            }
            request(true);
            while now_ms().saturating_sub(LAST_HOLD_MS.load(Ordering::Relaxed)) < KEEP_MS {
                if !tick(timer) {
                    // SAFETY: made above and not used after this.
                    let _ = unsafe { CloseHandle(timer) };
                    request(false);
                    return;
                }
            }
            request(false);
            IDLE.store(true, Ordering::Release);
        }
    }

    fn tick(timer: HANDLE) -> bool {
        // SAFETY: `timer` is a live waitable timer and `DUE` a constant that outlives the call.
        unsafe { SetWaitableTimer(timer, &DUE, 0, None, None, false).is_ok() && WaitForSingleObject(timer, 100).0 == 0 }
    }

    #[test]
    fn the_clock_is_held_while_asked_for_and_let_go_after() {
        hold();
        assert!(!IDLE.load(Ordering::Acquire));
        let t = Instant::now();
        while !IDLE.load(Ordering::Acquire) {
            assert!(t.elapsed().as_secs() < 5, "still holding the clock");
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(t.elapsed().as_millis() >= u128::from(KEEP_MS) - 5);
        hold();
        assert!(!IDLE.load(Ordering::Acquire), "a second play holds it again");
    }
}
