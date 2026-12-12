//! A crash guard for the graphics driver. A crash inside a driver (an access violation in the Vulkan driver of some
//! Intel laptops) cannot be caught in the process, so the next start learns of it from a marker file: written just
//! before the GPU is first touched, deleted once the first frame is presented. A marker found at the start means the
//! last start never got that far, and `Auto` then starts with DX12 instead of Vulkan.
//!
//! The marker names the process that wrote it: a marker whose process still runs is a second start of the game made
//! while the first was loading (a double click on the shortcut), not a crash.
//!
//! The file sits next to the settings (`OSU_RS_GPU_GUARD` names another file, for tests).

use osu_render::BackendPreference;
use std::path::PathBuf;
use std::sync::Mutex;

/// The line printed (and shown in the menu) when Auto switches to DX12.
pub const SWITCH_LINE: &str = "gfx: the last start with Vulkan did not reach its first frame; starting with DX12 (start with --backend vulkan to try Vulkan again)";

/// The kind recorded for an Auto start that tries Vulkan first.
const AUTO: &str = "vulkan-first";
/// The kind recorded for an Auto start that avoids Vulkan.
const AVOIDING: &str = "dx12-fallback";

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct State {
    /// The start that was under way when the file was last written; present means it never reached its first frame.
    pub pending: Option<Pending>,
    /// `"vulkan"` while Auto keeps away from Vulkan.
    pub auto_avoid: Option<String>,
    /// The adapter and driver text of the first successful start that avoided Vulkan.
    pub driver: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pending {
    pub backend: String,
    /// Seconds since the Unix epoch.
    pub at: u64,
    /// The process that wrote the marker (absent in files from before it was recorded).
    pub pid: Option<u32>,
}

/// What to start with, and what to tell the player.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub backend: BackendPreference,
    /// The kind to record in the marker for this start.
    pub kind: String,
    pub message: Option<String>,
    /// The state to store before the start.
    pub next: State,
}

fn pref_name(p: BackendPreference) -> &'static str {
    match p {
        BackendPreference::Auto => AUTO,
        BackendPreference::Dx12 => "dx12",
        BackendPreference::Vulkan => "vulkan",
        BackendPreference::Any => "any",
    }
}

/// The decision, from the stored state and the preference (`now` is the clock for the marker). Pure. A preference
/// other than `Auto` is the player's own choice and is always kept; a crash then only gives a warning.
pub fn decide(state: &State, pref: BackendPreference, now: u64) -> Decision {
    let crashed = state.pending.as_ref().map(|p| p.backend.as_str());
    let mut next = State { pending: None, ..state.clone() };
    let mut message = None;
    let backend;
    let kind;
    if pref != BackendPreference::Auto {
        if let Some(b) = crashed {
            message = Some(format!("gfx: the last start with {b} did not reach its first frame (the renderer you chose is kept)"));
        }
        backend = pref;
        kind = pref_name(pref).to_string();
    } else if crashed == Some(AUTO) {
        next.auto_avoid = Some("vulkan".into());
        next.driver = None;
        message = Some(SWITCH_LINE.to_string());
        backend = BackendPreference::Dx12;
        kind = AVOIDING.to_string();
    } else if crashed == Some(AVOIDING) {
        // DX12 failed too: forget the avoidance and let Auto try again.
        next.auto_avoid = None;
        next.driver = None;
        message = Some("gfx: the last start with DX12 did not reach its first frame either; trying the automatic choice again".into());
        backend = BackendPreference::Auto;
        kind = AUTO.to_string();
    } else if state.auto_avoid.as_deref() == Some("vulkan") {
        backend = BackendPreference::Dx12;
        kind = AVOIDING.to_string();
    } else {
        backend = BackendPreference::Auto;
        kind = AUTO.to_string();
    }
    next.pending = Some(Pending { backend: kind.clone(), at: now, pid: Some(std::process::id()) });
    Decision { backend, kind, message, next }
}

/// The state after a first frame: no marker, and the avoidance dropped when the adapter or driver is not the one it
/// was learned on (so Vulkan is tried again after a GPU or driver change). `identity` is the adapter name and driver
/// text; an empty driver text (DX12 often gives none) means a driver update alone goes unnoticed.
pub fn after_first_frame(state: &State, identity: &str) -> State {
    let mut s = State { pending: None, ..state.clone() };
    if s.auto_avoid.is_some() {
        match &s.driver {
            None => s.driver = Some(identity.to_string()),
            Some(d) if d != identity => {
                s.auto_avoid = None;
                s.driver = None;
            }
            Some(_) => {}
        }
    }
    s
}

fn path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("OSU_RS_GPU_GUARD") {
        return Some(PathBuf::from(p));
    }
    crate::settings::file_path().map(|p| p.with_file_name("gpu-guard.json"))
}

fn read(p: &std::path::Path) -> State {
    let Some(v) = std::fs::read(p).ok().and_then(|b| serde_json::from_slice::<serde_json::Value>(&b).ok()) else { return State::default() };
    let text = |k: &str| v.get(k).and_then(|x| x.as_str()).map(str::to_string);
    let pending = v.get("pending").and_then(|p| {
        Some(Pending {
            backend: p.get("backend")?.as_str()?.to_string(),
            at: p.get("at").and_then(|a| a.as_u64()).unwrap_or(0),
            pid: p.get("pid").and_then(|a| a.as_u64()).and_then(|a| u32::try_from(a).ok()),
        })
    });
    State { pending, auto_avoid: text("auto_avoid"), driver: text("driver") }
}

fn write(p: &std::path::Path, s: &State) {
    if *s == State::default() {
        let _ = std::fs::remove_file(p);
        return;
    }
    if let Some(d) = p.parent() {
        let _ = std::fs::create_dir_all(d);
    }
    let mut v = serde_json::Map::new();
    if let Some(x) = &s.pending {
        let mut m = serde_json::json!({ "backend": x.backend, "at": x.at });
        if let Some(pid) = x.pid {
            m["pid"] = pid.into();
        }
        v.insert("pending".into(), m);
    }
    if let Some(x) = &s.auto_avoid {
        v.insert("auto_avoid".into(), x.clone().into());
    }
    if let Some(x) = &s.driver {
        v.insert("driver".into(), x.clone().into());
    }
    let _ = std::fs::write(p, serde_json::Value::Object(v).to_string());
}

fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// Whether process `pid` is running and is this same program (a reused process id belongs to another program).
#[cfg(windows)]
fn same_game_running(pid: u32) -> bool {
    use windows::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW};
    let Ok(me) = std::env::current_exe() else { return false };
    let mut name = [0u16; 1024];
    // SAFETY: plain Win32 calls on a handle we own and close; `name` outlives the call and its length is passed.
    let (alive, path) = unsafe {
        let Ok(h) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
        let mut code = 0u32;
        let alive = GetExitCodeProcess(h, &mut code).is_ok() && code == STILL_ACTIVE.0 as u32;
        let mut len = name.len() as u32;
        let path = QueryFullProcessImageNameW(h, PROCESS_NAME_WIN32, windows::core::PWSTR(name.as_mut_ptr()), &mut len)
            .is_ok()
            .then(|| std::path::PathBuf::from(String::from_utf16_lossy(&name[..len as usize])));
        let _ = CloseHandle(h);
        (alive, path)
    };
    alive && path.is_some_and(|p| p.to_string_lossy().eq_ignore_ascii_case(&me.to_string_lossy()))
}

#[cfg(target_os = "linux")]
fn same_game_running(pid: u32) -> bool {
    // /proc/<pid>/exe is the running program's path (a deleted binary reads with a " (deleted)" suffix).
    let Ok(me) = std::env::current_exe() else { return false };
    let target = std::fs::read_link(format!("/proc/{pid}/exe")).ok();
    target.is_some_and(|p| p == me || p.to_string_lossy().trim_end_matches(" (deleted)") == me.to_string_lossy())
}

#[cfg(target_os = "macos")]
fn same_game_running(pid: u32) -> bool {
    // libproc's `proc_pidpath` (macOS 10.5+): the path of the program `pid` runs, or a negative return.
    #[link(name = "proc")]
    unsafe extern "C" {
        fn proc_pidpath(pid: i32, buffer: *mut std::ffi::c_void, buffersize: u32) -> i32;
    }
    let Ok(me) = std::env::current_exe() else { return false };
    let mut buf = [0u8; 4096];
    // SAFETY: `buf` outlives the call and its length is passed; a pid that is not running yields a negative return.
    let n = unsafe { proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return false;
    }
    let path = PathBuf::from(String::from_utf8_lossy(&buf[..n as usize]).into_owned());
    // Both sides canonicalised: a path through a symlinked folder (`/var` -> `/private/var`) is the same program.
    let canon = |p: &std::path::Path| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf());
    canon(&path) == canon(&me)
}

#[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
fn same_game_running(_pid: u32) -> bool {
    false
}

/// The start-up frame was skipped (the hidden window was occluded or the acquire timed out): the marker stays until a
/// later frame really presents, see [`frame_drawn`].
static FRAME_OWED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// The start-up frame's result: a presented frame clears the marker now; a skipped one leaves it for [`frame_drawn`].
pub fn startup_frame(presented: bool, adapter: &str, driver: &str) {
    if presented {
        first_frame(adapter, driver);
    } else {
        FRAME_OWED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

/// Every drawn frame: clears the marker on the first one that presents after a skipped start-up frame. One atomic
/// load otherwise.
pub fn frame_drawn(stats: &osu_render::FrameStats, r: &osu_render::Renderer) {
    if stats.presented && FRAME_OWED.swap(false, std::sync::atomic::Ordering::Relaxed) {
        first_frame(r.adapter_name(), r.adapter_driver());
    }
}

/// The kind of the start under way, for [`rearm`].
static ARMED: Mutex<Option<String>> = Mutex::new(None);

/// Reads the marker, decides the backend, and writes the new marker before the GPU is touched. Returns the backend to
/// use. A message is printed and queued for the menu. `WGPU_BACKEND` in the environment counts as the player's choice.
pub fn arm(pref: BackendPreference) -> BackendPreference {
    let Some(p) = path() else { return pref };
    let pref = if pref == BackendPreference::Auto && std::env::var_os("WGPU_BACKEND").is_some() { BackendPreference::Any } else { pref };
    let mut state = read(&p);
    if state.pending.as_ref().and_then(|x| x.pid).is_some_and(|pid| pid != std::process::id() && same_game_running(pid)) {
        // another start of the game is still loading: its marker is not a crash
        state.pending = None;
    }
    let d = decide(&state, pref, now_secs());
    write(&p, &d.next);
    if let Ok(mut a) = ARMED.lock() {
        *a = Some(d.kind.clone());
    }
    if let Some(m) = d.message {
        crate::session::post_plain_notice(m);
    }
    // `Any` stood in for "WGPU_BACKEND decides": the real preference goes on to the renderer
    if pref == BackendPreference::Any && d.backend == BackendPreference::Any { BackendPreference::Auto } else { d.backend }
}

/// Writes the marker again for the start under way (after a screen that had its own first frame cleared it).
pub fn rearm() {
    let (Some(p), Some(kind)) = (path(), ARMED.lock().ok().and_then(|a| a.clone())) else { return };
    let mut s = read(&p);
    s.pending = Some(Pending { backend: kind, at: now_secs(), pid: Some(std::process::id()) });
    write(&p, &s);
}

/// The first frame is presented: the marker goes.
pub fn first_frame(adapter: &str, driver: &str) {
    let Some(p) = path() else { return };
    if ARMED.lock().map(|a| a.is_none()).unwrap_or(true) {
        return;
    }
    write(&p, &after_first_frame(&read(&p), &format!("{adapter}|{driver}")));
}

/// The state with no start under way: what was learned (the avoidance and its driver) stays, the marker goes.
fn without_pending(state: &State) -> State {
    State { pending: None, ..state.clone() }
}

/// The state a clean exit of process `pid` writes, or `None` to leave the file alone: another start's marker (one
/// made after this start armed) is that start's to clear, since it may still crash.
fn on_exit(state: &State, pid: u32) -> Option<State> {
    if state.pending.as_ref().and_then(|x| x.pid).is_some_and(|other| other != pid) {
        return None;
    }
    Some(without_pending(state))
}

/// The run ends without a crash (a failure shown to the player, or a quit before the first frame): the marker goes
/// and what was learned stays.
pub fn clean_exit() {
    let Some(p) = path() else { return };
    if ARMED.lock().map(|a| a.is_none()).unwrap_or(true) {
        return;
    }
    if let Some(s) = on_exit(&read(&p), std::process::id()) {
        write(&p, &s);
    }
}

/// Clears the marker when the start ends without a frame: held by the one start that armed the guard, it runs on
/// every way out of that start (a bad search word in the loader, a cancelled first-launch download, an error
/// shown to the player), not only on the game loop's own quit. Those exits are not driver crashes, and leaving
/// the marker would make the next start switch Auto to DX12 for no reason. A native crash never runs it, which
/// is the point. `clean_exit` called earlier (the game loop's quit) makes the drop a no-op rewrite.
pub struct ExitGuard;

impl Drop for ExitGuard {
    fn drop(&mut self) {
        clean_exit();
    }
}

/// The guard for the start under way; call once, right after [`arm`], and hold it to the end of the start.
pub fn exit_guard() -> ExitGuard {
    ExitGuard
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_clean_exit_leaves_another_starts_marker() {
        let mine = State { pending: Some(Pending { backend: AUTO.into(), at: 1, pid: Some(7) }), ..Default::default() };
        assert_eq!(on_exit(&mine, 7).and_then(|s| s.pending), None);
        assert_eq!(on_exit(&mine, 8), None, "a second start's marker survives the first start's quit");
        assert_eq!(on_exit(&pend(AUTO), 7).and_then(|s| s.pending), None, "an old marker with no pid is cleared");
    }

    fn pend(b: &str) -> State {
        State { pending: Some(Pending { backend: b.into(), at: 1, pid: None }), ..Default::default() }
    }

    #[test]
    fn a_marker_of_this_running_game_is_not_a_crash() {
        // the test binary stands in for a second start that is still loading
        assert!(same_game_running(std::process::id()));
        assert!(!same_game_running(u32::MAX - 3));
    }

    #[test]
    fn the_marker_keeps_its_process_id() {
        let file = std::env::temp_dir().join(format!("osu-rs-gpu-guard-pid-{}.json", std::process::id()));
        let s = State { pending: Some(Pending { backend: AUTO.into(), at: 7, pid: Some(42) }), ..Default::default() };
        write(&file, &s);
        assert_eq!(read(&file), s);
        let _ = std::fs::remove_file(&file);
    }

    #[test]
    fn clean_start_is_auto() {
        let d = decide(&State::default(), BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Auto);
        assert_eq!(d.message, None);
        assert_eq!(d.next.pending, Some(Pending { backend: AUTO.into(), at: 5, pid: Some(std::process::id()) }));
    }

    #[test]
    fn crashed_auto_switches_to_dx12_with_the_line() {
        let d = decide(&pend(AUTO), BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Dx12);
        assert_eq!(d.message.as_deref(), Some(SWITCH_LINE));
        assert_eq!(d.next.auto_avoid.as_deref(), Some("vulkan"));
    }

    #[test]
    fn a_clean_exit_is_not_read_as_a_crash_by_the_next_start() {
        // A start that armed the guard and then ended cleanly before its first frame (a bad search word,
        // a cancelled download): the marker goes, and the next Auto start tries Vulkan again instead of
        // switching to DX12 for good. What was learned before (an avoidance) is kept.
        let d = decide(&State::default(), BackendPreference::Auto, 5);
        let exited = without_pending(&d.next);
        assert_eq!(exited.pending, None);
        let next = decide(&exited, BackendPreference::Auto, 6);
        assert_eq!(next.backend, BackendPreference::Auto);
        assert_eq!(next.message, None);
        assert_eq!(next.next.auto_avoid, None);
        let keeping = State { auto_avoid: Some("vulkan".into()), driver: Some("Intel|1".into()), ..d.next.clone() };
        assert_eq!(without_pending(&keeping).auto_avoid.as_deref(), Some("vulkan"));
        assert_eq!(without_pending(&keeping).driver.as_deref(), Some("Intel|1"));
    }

    #[test]
    fn avoidance_persists_quietly() {
        let s = State { auto_avoid: Some("vulkan".into()), ..Default::default() };
        let d = decide(&s, BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Dx12);
        assert_eq!(d.message, None);
        assert_eq!(d.next.auto_avoid.as_deref(), Some("vulkan"));
    }

    #[test]
    fn explicit_choice_is_kept_with_a_warning() {
        let d = decide(&pend("vulkan"), BackendPreference::Vulkan, 5);
        assert_eq!(d.backend, BackendPreference::Vulkan);
        assert!(d.message.unwrap().contains("vulkan"));
        assert_eq!(d.next.auto_avoid, None);
        let d = decide(&State { auto_avoid: Some("vulkan".into()), ..Default::default() }, BackendPreference::Vulkan, 5);
        assert_eq!(d.backend, BackendPreference::Vulkan);
    }

    #[test]
    fn failed_fallback_resets_to_auto() {
        let s = State { auto_avoid: Some("vulkan".into()), pending: Some(Pending { backend: AVOIDING.into(), at: 1, pid: None }), driver: None };
        let d = decide(&s, BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Auto);
        assert_eq!(d.next.auto_avoid, None);
        assert!(d.message.is_some());
    }

    #[test]
    fn driver_change_retries_vulkan() {
        let s = State { auto_avoid: Some("vulkan".into()), ..Default::default() };
        let s = after_first_frame(&s, "Intel|1");
        assert_eq!(s.driver.as_deref(), Some("Intel|1"));
        assert_eq!(s.auto_avoid.as_deref(), Some("vulkan"));
        assert_eq!(after_first_frame(&s, "Intel|1"), s);
        let s = after_first_frame(&s, "Intel|2");
        assert_eq!(s.auto_avoid, None);
        assert_eq!(s.driver, None);
    }

    #[test]
    fn marker_is_written_and_cleared_in_a_temp_folder() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("gpu-guard.json");
        let d = decide(&State::default(), BackendPreference::Auto, 7);
        write(&p, &d.next);
        assert_eq!(read(&p).pending.map(|x| x.at), Some(7));
        write(&p, &after_first_frame(&read(&p), "x|y"));
        assert!(!p.exists(), "a clean first frame leaves no file");
        // the avoidance survives the first frame
        let s = State { auto_avoid: Some("vulkan".into()), ..Default::default() };
        write(&p, &after_first_frame(&s, "x|y"));
        assert_eq!(read(&p).auto_avoid.as_deref(), Some("vulkan"));
        assert_eq!(read(&p).pending, None);
    }
}
