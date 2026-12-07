//! Startup tips: once at startup the game says so, in one plain line, when this PC is set up in a way that hurts osu!
//! (a Bluetooth sound output, the integrated GPU in use on a PC that also has a dedicated one, battery or a power
//! saving mode). Each check is a few read-only Windows calls that fill [`Facts`]; [`notices`] turns the facts into
//! text and is pure. A check that cannot answer for sure (`None`) shows nothing. The checks run on their own thread.
//! The results always go into the diagnostics session (`startup_checks`); the player's `startup_tips` setting only
//! decides whether the text is shown.

use serde_json::json;
use std::sync::Mutex;

/// What the Windows calls found. `None` is "could not tell", never "no".
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Facts {
    /// The default sound output is a Bluetooth device.
    pub bluetooth_output: Option<bool>,
    /// The PC has an integrated and a dedicated GPU (a hybrid laptop), and which two. `None`: not hybrid, or not known.
    pub hybrid: Option<Hybrid>,
    /// The adapter the renderer picked (known once the renderer is up).
    pub adapter_in_use: Option<String>,
    /// The PC runs on its battery (not plugged in).
    pub on_battery: Option<bool>,
    /// Windows' power saver, battery saver or best-power-efficiency mode is on.
    pub power_saver: Option<bool>,
}

/// The two GPUs of a hybrid PC, as Windows names them.
#[derive(Clone, Debug, PartialEq)]
pub struct Hybrid {
    pub integrated: String,
    pub discrete: String,
}

/// `Some(true)` when the renderer runs on the integrated GPU of a hybrid PC; `None` when that cannot be told for sure
/// (no hybrid answer, no adapter yet, or the adapter's name matches neither GPU).
pub fn integrated_in_use(f: &Facts) -> Option<bool> {
    let h = f.hybrid.as_ref()?;
    let used = f.adapter_in_use.as_deref()?.trim();
    if used.eq_ignore_ascii_case(h.integrated.trim()) {
        Some(true)
    } else if used.eq_ignore_ascii_case(h.discrete.trim()) {
        Some(false)
    } else {
        None
    }
}

/// The notices for these facts, in a fixed order (sound, GPU, power).
pub fn notices(f: &Facts) -> Vec<String> {
    let mut out = Vec::new();
    if f.bluetooth_output == Some(true) {
        out.push("Your sound output is Bluetooth, which adds a delay that Windows does not report. For timing practice use wired headphones, or set an audio offset.".to_string());
    }
    if integrated_in_use(f) == Some(true)
        && let Some(h) = &f.hybrid
    {
        out.push(format!(
            "osu-rs is running on the power-saving GPU ({}) although this PC also has {}. Set osu-rs to High performance in Windows Settings > System > Display > Graphics.",
            h.integrated.trim(),
            h.discrete.trim()
        ));
    }
    if f.on_battery == Some(true) {
        out.push("This PC is running on battery, which can lower the frame rate and make timing less steady. Plug it in, or choose a performance power mode.".to_string());
    } else if f.power_saver == Some(true) {
        out.push("Windows is in a power saving mode, which can lower the frame rate and make timing less steady. Choose a performance power mode in Windows Settings > System > Power.".to_string());
    }
    out
}

/// The notices as the one line the player sees (`None` when there is nothing to say).
pub fn one_line(f: &Facts) -> Option<String> {
    let n = notices(f);
    if n.is_empty() { None } else { Some(n.join(" ")) }
}

fn tri(v: Option<bool>) -> serde_json::Value {
    v.map_or(serde_json::Value::Null, serde_json::Value::Bool)
}

/// The diagnostics fields: one small field per check (`null` = unknown or not applicable).
pub fn report(f: &Facts, ms: f64) -> serde_json::Value {
    json!({
        "bluetooth_output": tri(f.bluetooth_output),
        "hybrid_gpu": f.hybrid.as_ref().map(|h| json!({ "integrated": h.integrated, "discrete": h.discrete })),
        "integrated_gpu_in_use": tri(integrated_in_use(f)),
        "on_battery": tri(f.on_battery),
        "power_saver": tri(f.power_saver),
        "check_ms": (ms * 1000.0).round() / 1000.0,
    })
}

struct State {
    facts: Facts,
    probed: bool,
    adapter: bool,
    done: bool,
    ms: f64,
}

static STATE: Mutex<State> = Mutex::new(State {
    facts: Facts { bluetooth_output: None, hybrid: None, adapter_in_use: None, on_battery: None, power_saver: None },
    probed: false,
    adapter: false,
    done: false,
    ms: 0.0,
});

/// Starts the checks on their own thread. Call once, early in a windowed run.
pub fn start() {
    std::thread::Builder::new()
        .name("startup-checks".into())
        .spawn(|| {
            let t = std::time::Instant::now();
            let found = probe();
            let ms = t.elapsed().as_secs_f64() * 1000.0;
            println!(
                "startup checks: {ms:.2} ms (bluetooth {:?}, hybrid {}, battery {:?}, power saver {:?})",
                found.bluetooth_output,
                found.hybrid.is_some(),
                found.on_battery,
                found.power_saver
            );
            if let Ok(mut s) = STATE.lock() {
                s.facts.bluetooth_output = found.bluetooth_output;
                s.facts.hybrid = found.hybrid;
                s.facts.on_battery = found.on_battery;
                s.facts.power_saver = found.power_saver;
                s.ms = ms;
                s.probed = true;
            }
            update();
        })
        .ok();
}

/// The renderer picked this adapter (called once from the window code).
pub fn adapter_ready(name: &str) {
    if let Ok(mut s) = STATE.lock() {
        s.facts.adapter_in_use = Some(name.to_string());
        s.adapter = true;
    }
    update();
}

/// Records what is known so far in the diagnostics; once both the probe and the adapter are in, posts the line.
fn update() {
    let Ok(mut s) = STATE.lock() else { return };
    if s.done {
        return;
    }
    let ready = s.probed && s.adapter;
    s.done = ready;
    let facts = s.facts.clone();
    // written under the lock, so an older snapshot can never land after a newer one
    crate::diag::session_set("startup_checks", report(&facts, s.ms));
    drop(s);
    if ready
        && crate::settings::current().startup_tips
        && let Some(line) = one_line(&facts)
    {
        crate::session::post_plain_notice(line);
    }
}

#[cfg(windows)]
fn probe() -> Facts {
    let (on_battery, power_saver) = win::power();
    Facts { bluetooth_output: win::bluetooth_output(), hybrid: win::hybrid(), adapter_in_use: None, on_battery, power_saver }
}

#[cfg(not(windows))]
fn probe() -> Facts {
    Facts::default()
}

#[cfg(windows)]
mod win {
    use super::Hybrid;
    use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, DXGI_GPU_PREFERENCE, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE, DXGI_GPU_PREFERENCE_MINIMUM_POWER, IDXGIAdapter1, IDXGIFactory6};
    use windows::Win32::Media::Audio::{IDeviceTopology, IMMDeviceEnumerator, MMDeviceEnumerator, eConsole, eRender};
    use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};
    use windows::Win32::System::Power::{GetSystemPowerStatus, PowerGetActiveScheme, SYSTEM_POWER_STATUS};
    use windows::core::GUID;

    /// Windows' "Power saver" plan.
    const POWER_SAVER_SCHEME: GUID = GUID::from_u128(0xa1841308_3541_4fab_bc81_f71556f20b4a);
    /// The "Best power efficiency" power mode (an overlay on the plan, Windows 10 1709 and later).
    const BEST_EFFICIENCY_OVERLAY: GUID = GUID::from_u128(0x961cc777_2547_4f9d_8174_7d86181b8a7a);

    /// Whether the default sound output sits on a Bluetooth device: the endpoint's topology connector says which
    /// device it is wired to, and Bluetooth ones are `bthenum` / `bthle...` instances.
    pub fn bluetooth_output() -> Option<bool> {
        unsafe {
            let inited = CoInitializeEx(None, COINIT_MULTITHREADED).is_ok();
            let r = (|| -> Option<bool> {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).ok()?;
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).ok()?;
                let topo: IDeviceTopology = dev.Activate(CLSCTX_ALL, None).ok()?;
                let conn = topo.GetConnector(0).ok()?;
                let id = conn.GetDeviceIdConnectedTo().ok()?;
                let text = id.to_string().ok();
                CoTaskMemFree(Some(id.0 as *const _));
                Some(is_bluetooth_id(&text?))
            })();
            if inited {
                CoUninitialize();
            }
            r
        }
    }

    /// The topology device id of a Bluetooth endpoint holds `bthenum` (classic) or `bthle` / `bthhfenum` (LE, hands-free).
    pub fn is_bluetooth_id(id: &str) -> bool {
        let l = id.to_ascii_lowercase();
        l.contains("bthenum") || l.contains("bthle") || l.contains("bthhfenum") || l.contains("bthhfaenum")
    }

    /// Two different, real GPUs for "minimum power" and "high performance" is a hybrid PC (Windows' own definition of
    /// which is the power-saving and which the fast adapter).
    pub fn hybrid() -> Option<Hybrid> {
        unsafe {
            let f: IDXGIFactory6 = CreateDXGIFactory1().ok()?;
            let pick = |p: DXGI_GPU_PREFERENCE| -> Option<(String, i64, bool)> {
                let a: IDXGIAdapter1 = f.EnumAdapterByGpuPreference(0, p).ok()?;
                let d = a.GetDesc1().ok()?;
                let n = d.Description.iter().position(|&c| c == 0).unwrap_or(d.Description.len());
                let luid = (i64::from(d.AdapterLuid.HighPart) << 32) | i64::from(d.AdapterLuid.LowPart);
                Some((String::from_utf16_lossy(&d.Description[..n]), luid, d.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0))
            };
            let low = pick(DXGI_GPU_PREFERENCE_MINIMUM_POWER)?;
            let high = pick(DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE)?;
            if low.1 == high.1 || low.2 || high.2 {
                return None;
            }
            Some(Hybrid { integrated: low.0, discrete: high.0 })
        }
    }

    /// (on battery, power saver on).
    pub fn power() -> (Option<bool>, Option<bool>) {
        unsafe {
            let mut st = SYSTEM_POWER_STATUS::default();
            let status = GetSystemPowerStatus(&mut st).is_ok();
            // ACLineStatus: 0 offline, 1 online, 255 unknown.
            let on_battery = if status {
                match st.ACLineStatus {
                    0 => Some(true),
                    1 => Some(false),
                    _ => None,
                }
            } else {
                None
            };
            // SystemStatusFlag bit 0: battery saver is on.
            let mut known = Vec::new();
            if status {
                known.push(st.SystemStatusFlag & 1 != 0);
            }
            let mut p: *mut GUID = std::ptr::null_mut();
            if PowerGetActiveScheme(None, &mut p).0 == 0 && !p.is_null() {
                known.push(*p == POWER_SAVER_SCHEME);
                let _ = windows::Win32::Foundation::LocalFree(Some(windows::Win32::Foundation::HLOCAL(p.cast())));
            }
            if let Some(o) = overlay() {
                known.push(o == BEST_EFFICIENCY_OVERLAY);
            }
            let saver = if known.iter().any(|&b| b) {
                Some(true)
            } else if known.len() == 3 {
                Some(false)
            } else {
                None
            };
            (on_battery, saver)
        }
    }

    /// The Windows power mode slider (`PowerGetEffectiveOverlayScheme`, not in the `windows` crate: looked up by name).
    fn overlay() -> Option<GUID> {
        use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
        use windows::core::{PCSTR, w};
        unsafe {
            let lib = LoadLibraryW(w!("powrprof.dll")).ok()?;
            let f = GetProcAddress(lib, PCSTR(c"PowerGetEffectiveOverlayScheme".as_ptr().cast()))?;
            let f: unsafe extern "system" fn(*mut GUID) -> i32 = std::mem::transmute(f);
            let mut g = GUID::zeroed();
            if f(&mut g) == 0 { Some(g) } else { None }
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn bluetooth_ids() {
            assert!(super::is_bluetooth_id(r"{2}.\\?\bthenum#{0000110b-0000-1000-8000-00805f9b34fb}_vid&0001004c#8&1&0#"));
            assert!(super::is_bluetooth_id(r"{2}.\\?\BTHLEDEVICE#dev"));
            assert!(!super::is_bluetooth_id(r"{2}.\\?\usb#vid_0d8c&pid_0014#6&1#"));
            assert!(!super::is_bluetooth_id(r"{2}.\\?\hdaudio#func_01"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hybrid() -> Option<Hybrid> {
        Some(Hybrid { integrated: "Intel(R) UHD Graphics".into(), discrete: "NVIDIA GeForce RTX 3060 Laptop GPU".into() })
    }

    #[test]
    fn nothing_known_says_nothing() {
        assert!(notices(&Facts::default()).is_empty());
        assert_eq!(one_line(&Facts::default()), None);
    }

    #[test]
    fn all_clear_says_nothing() {
        let f = Facts { bluetooth_output: Some(false), hybrid: None, adapter_in_use: Some("NVIDIA".into()), on_battery: Some(false), power_saver: Some(false) };
        assert!(notices(&f).is_empty());
    }

    #[test]
    fn bluetooth_alone() {
        let n = notices(&Facts { bluetooth_output: Some(true), ..Facts::default() });
        assert_eq!(n.len(), 1);
        assert!(n[0].contains("Bluetooth") && n[0].contains("wired headphones") && n[0].contains("audio offset"));
    }

    #[test]
    fn integrated_gpu_alone() {
        let f = Facts { hybrid: hybrid(), adapter_in_use: Some("Intel(R) UHD Graphics".into()), ..Facts::default() };
        let n = notices(&f);
        assert_eq!(n.len(), 1);
        assert!(n[0].contains("High performance") && n[0].contains("NVIDIA GeForce RTX 3060"), "{n:?}");
    }

    #[test]
    fn dedicated_gpu_in_use_says_nothing() {
        let f = Facts { hybrid: hybrid(), adapter_in_use: Some("nvidia geforce rtx 3060 laptop gpu".into()), ..Facts::default() };
        assert_eq!(integrated_in_use(&f), Some(false));
        assert!(notices(&f).is_empty());
    }

    #[test]
    fn unknown_gpu_cases_say_nothing() {
        // hybrid known but the adapter is neither (a software or third adapter), or not yet known, or no hybrid answer
        let other = Facts { hybrid: hybrid(), adapter_in_use: Some("Microsoft Basic Render Driver".into()), ..Facts::default() };
        assert_eq!(integrated_in_use(&other), None);
        assert!(notices(&other).is_empty());
        assert_eq!(integrated_in_use(&Facts { hybrid: hybrid(), ..Facts::default() }), None);
        assert_eq!(integrated_in_use(&Facts { adapter_in_use: Some("Intel(R) UHD Graphics".into()), ..Facts::default() }), None);
    }

    #[test]
    fn battery_alone() {
        let n = notices(&Facts { on_battery: Some(true), ..Facts::default() });
        assert_eq!(n.len(), 1);
        assert!(n[0].contains("battery") && n[0].contains("Plug"));
    }

    #[test]
    fn power_saver_alone() {
        let n = notices(&Facts { on_battery: Some(false), power_saver: Some(true), ..Facts::default() });
        assert_eq!(n.len(), 1);
        assert!(n[0].contains("power saving mode"));
    }

    #[test]
    fn battery_and_saver_give_one_power_notice() {
        let n = notices(&Facts { on_battery: Some(true), power_saver: Some(true), ..Facts::default() });
        assert_eq!(n.len(), 1);
        assert!(n[0].contains("battery"));
    }

    #[test]
    fn several_together_are_one_line_in_a_fixed_order() {
        let f = Facts { bluetooth_output: Some(true), hybrid: hybrid(), adapter_in_use: Some("Intel(R) UHD Graphics".into()), on_battery: Some(true), power_saver: None };
        assert_eq!(notices(&f).len(), 3);
        let line = one_line(&f).unwrap();
        let (b, g, p) = (line.find("Bluetooth").unwrap(), line.find("power-saving GPU").unwrap(), line.find("battery").unwrap());
        assert!(b < g && g < p);
        assert!(!line.contains('\n'));
    }

    /// The real Windows calls run here without failing; the answers depend on the PC (`--nocapture` prints them).
    #[cfg(windows)]
    #[test]
    fn the_windows_checks_run_and_are_fast() {
        let t = std::time::Instant::now();
        let f = probe();
        let ms = t.elapsed().as_secs_f64() * 1000.0;
        println!("probe: {f:?} in {ms:.2} ms");
        assert!(ms < 500.0, "{ms}");
    }

    #[test]
    fn report_has_one_field_per_check() {
        let r = report(&Facts { bluetooth_output: Some(true), ..Facts::default() }, 1.23456);
        assert_eq!(r["bluetooth_output"], true);
        assert!(r["on_battery"].is_null() && r["power_saver"].is_null() && r["integrated_gpu_in_use"].is_null() && r["hybrid_gpu"].is_null());
        assert_eq!(r["check_ms"], 1.235);
    }
}
