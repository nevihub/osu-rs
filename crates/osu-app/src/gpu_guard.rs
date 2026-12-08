//! A crash guard for the graphics driver. A crash inside a driver (an access violation in the Vulkan driver of some
//! Intel laptops) cannot be caught in the process, so the next start learns of it from a marker file: written just
//! before the GPU is first touched, deleted once the first frame is presented. A marker found at the start means the
//! last start never got that far, and `Auto` then starts with DX12 instead of Vulkan.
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
    next.pending = Some(Pending { backend: kind.clone(), at: now });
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
        Some(Pending { backend: p.get("backend")?.as_str()?.to_string(), at: p.get("at").and_then(|a| a.as_u64()).unwrap_or(0) })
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
        v.insert("pending".into(), serde_json::json!({ "backend": x.backend, "at": x.at }));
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

/// The kind of the start under way, for [`rearm`].
static ARMED: Mutex<Option<String>> = Mutex::new(None);

/// Reads the marker, decides the backend, and writes the new marker before the GPU is touched. Returns the backend to
/// use. A message is printed and queued for the menu. `WGPU_BACKEND` in the environment counts as the player's choice.
pub fn arm(pref: BackendPreference) -> BackendPreference {
    let Some(p) = path() else { return pref };
    let pref = if pref == BackendPreference::Auto && std::env::var_os("WGPU_BACKEND").is_some() { BackendPreference::Any } else { pref };
    let d = decide(&read(&p), pref, now_secs());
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
    s.pending = Some(Pending { backend: kind, at: now_secs() });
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

/// The run ends without a crash (a failure shown to the player, or a quit before the first frame): the marker goes
/// and what was learned stays.
pub fn clean_exit() {
    let Some(p) = path() else { return };
    if ARMED.lock().map(|a| a.is_none()).unwrap_or(true) {
        return;
    }
    let mut s = read(&p);
    s.pending = None;
    write(&p, &s);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pend(b: &str) -> State {
        State { pending: Some(Pending { backend: b.into(), at: 1 }), ..Default::default() }
    }

    #[test]
    fn clean_start_is_auto() {
        let d = decide(&State::default(), BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Auto);
        assert_eq!(d.message, None);
        assert_eq!(d.next.pending, Some(Pending { backend: AUTO.into(), at: 5 }));
    }

    #[test]
    fn crashed_auto_switches_to_dx12_with_the_line() {
        let d = decide(&pend(AUTO), BackendPreference::Auto, 5);
        assert_eq!(d.backend, BackendPreference::Dx12);
        assert_eq!(d.message.as_deref(), Some(SWITCH_LINE));
        assert_eq!(d.next.auto_avoid.as_deref(), Some("vulkan"));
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
        let s = State { auto_avoid: Some("vulkan".into()), pending: Some(Pending { backend: AVOIDING.into(), at: 1 }), driver: None };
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
