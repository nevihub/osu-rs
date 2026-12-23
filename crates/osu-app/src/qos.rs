//! Windows quality of service for the process and the window thread: no power throttling (an efficiency core or a
//! slowed timer for a game that has no window in front would add input and frame jitter), the window thread in the
//! multimedia class "Games", and optionally the high priority class.

/// What was done, for the start-up line.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub power_throttling_off: bool,
    pub high_priority: bool,
}

/// Turns power throttling off for the process (execution speed and timer resolution are then honoured as asked), and
/// raises the priority class to HIGH when `OSU_RS_HIGH_PRIORITY=1`.
// shortcut: the high priority class is opt-in; it was not shown to help, see the speed report. Decide with numbers.
#[cfg(windows)]
pub fn init_process() {
    use windows::Win32::System::Threading::{
        GetCurrentProcess, ProcessPowerThrottling, SetPriorityClass, SetProcessInformation, HIGH_PRIORITY_CLASS,
        PROCESS_POWER_THROTTLING_CURRENT_VERSION, PROCESS_POWER_THROTTLING_EXECUTION_SPEED,
        PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION, PROCESS_POWER_THROTTLING_STATE,
    };
    let state = PROCESS_POWER_THROTTLING_STATE {
        Version: PROCESS_POWER_THROTTLING_CURRENT_VERSION,
        ControlMask: PROCESS_POWER_THROTTLING_EXECUTION_SPEED | PROCESS_POWER_THROTTLING_IGNORE_TIMER_RESOLUTION,
        // Control bits set, state bits clear: throttling is switched off for both.
        StateMask: 0,
    };
    // SAFETY: `state` is a valid PROCESS_POWER_THROTTLING_STATE and the size passed is its size.
    let power_throttling_off = unsafe {
        SetProcessInformation(
            GetCurrentProcess(),
            ProcessPowerThrottling,
            std::ptr::from_ref(&state).cast(),
            std::mem::size_of::<PROCESS_POWER_THROTTLING_STATE>() as u32,
        )
    }
    .is_ok();
    let high_priority = std::env::var_os("OSU_RS_HIGH_PRIORITY").is_some_and(|v| v == "1")
        // SAFETY: plain call on the current process.
        && unsafe { SetPriorityClass(GetCurrentProcess(), HIGH_PRIORITY_CLASS) }.is_ok();
    let _ = REPORT.set(Report { power_throttling_off, high_priority });
}

#[cfg(not(windows))]
pub fn init_process() {
    // Best effort only: Linux has no MMCSS/power-throttling API to call here. `OSU_RS_HIGH_PRIORITY=1`
    // asks for a negative nice value; unprivileged processes cannot raise their priority, so `setpriority`
    // simply fails and nothing changes. There is no process-wide equivalent of Windows power throttling
    // to switch off (the kernel scheduler has none).
    let high_priority = std::env::var_os("OSU_RS_HIGH_PRIORITY").is_some_and(|v| v == "1") && try_nice(-5);
    let _ = REPORT.set(Report { power_throttling_off: false, high_priority });
}

/// `setpriority(PRIO_PROCESS, 0, nice)` for the calling process, best effort. `false` when it was refused.
#[cfg(not(windows))]
fn try_nice(nice: i32) -> bool {
    unsafe extern "C" {
        fn setpriority(which: i32, who: u32, prio: i32) -> i32;
    }
    // SAFETY: plain call with constant arguments; 0 means the calling process/thread.
    let rc = unsafe { setpriority(0, 0, nice) };
    rc == 0
}

static REPORT: std::sync::OnceLock<Report> = std::sync::OnceLock::new();

/// What [`init_process`] did.
pub fn report() -> Report {
    REPORT.get().cloned().unwrap_or_default()
}

/// Optional Windows timing experiment. Only the window/render thread is
/// pinned. The CPU number is relative to the thread's processor group.
#[cfg(windows)]
pub(crate) fn apply_window_cpu() {
    use windows::Win32::System::Threading::{GetCurrentThread, SetThreadAffinityMask};
    let Some(cpu) = std::env::var_os("OSU_EXPERIMENTAL_WINDOW_CPU") else { return };
    let Some(mask) = cpu.to_str().and_then(|s| s.parse::<u32>().ok()).and_then(|n| 1usize.checked_shl(n)) else {
        crate::say!("qos: invalid window CPU, leaving affinity unchanged");
        return;
    };
    // SAFETY: current-thread pseudo-handle, one nonzero bit. Windows rejects
    // processors outside the allowed set without changing affinity.
    if unsafe { SetThreadAffinityMask(GetCurrentThread(), mask) } == 0 {
        crate::say!("qos: window CPU unavailable: {}", std::io::Error::last_os_error());
    } else {
        crate::say!("qos: window CPU mask {mask:#x}");
    }
}

/// Puts the calling thread (the window thread) in the multimedia class "Games". Returns whether it worked. The
/// registration lasts as long as the thread.
#[cfg(windows)]
pub fn join_games_class() -> bool {
    use windows::core::w;
    use windows::Win32::System::Threading::AvSetMmThreadCharacteristicsW;
    let mut task = 0u32;
    // SAFETY: `task` outlives the call; the name is a static wide string.
    unsafe { AvSetMmThreadCharacteristicsW(w!("Games"), &mut task) }.is_ok()
}

#[cfg(not(windows))]
pub fn join_games_class() -> bool {
    false
}
