//! How late the judge hears a key press, and how far its stamp is from when the key physically went down.
//!
//! Runs a short muted play of a reference map (frame-rate capped, so the frame loop is busy) and, from a helper
//! thread, presses Z with `SendInput` about 90 times. Each press is timestamped with `QueryPerformanceCounter` just
//! before `SendInput`; the app notes, per press, the stamp it gave the event and the moment it handed it to the judge
//! (`osu_app::probe`). Run it twice to compare the two paths:
//!
//!   cargo run --release -p osu-app --example input_latency -- 60          (raw input thread)
//!   cargo run --release -p osu-app --example input_latency -- 60 --no-raw-input   (winit stamps, the old path)
//!
//! The first number is the frame-rate cap (0: none). The play window must get the keyboard focus (it asks for it);
//! if it cannot, nothing is pressed and the program says so.

#[cfg(windows)]
mod win {
use osu_app::probe::{self, Path};
use osu_app::rawinput::{qpc_now, QpcBase};
use osu_app::timed::Button;
use osu_app::{app, args, loader};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_MOVE, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetForegroundWindow, GetWindowThreadProcessId, SetForegroundWindow};

const PRESSES: usize = 90;
const SCAN_Z: u16 = 0x2C;

fn key_input(up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: Default::default(), wScan: SCAN_Z, dwFlags: if up { KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP } else { KEYEVENTF_SCANCODE }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send(i: INPUT) {
    // SAFETY: one fully initialised INPUT and its size; SendInput only reads it.
    unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) };
}

fn find_window() -> Option<HWND> {
    // SAFETY: a static NUL-terminated title; FindWindowW has no other requirements.
    let h = unsafe { FindWindowW(None, w!("osu-rs")) }.ok()?;
    let mut pid = 0u32;
    // SAFETY: `h` came from FindWindowW; `pid` is a writable u32.
    unsafe { GetWindowThreadProcessId(h, Some(&mut pid)) };
    // SAFETY: no arguments.
    (pid == unsafe { GetCurrentProcessId() }).then_some(h)
}

fn focused(h: HWND) -> bool {
    // SAFETY: no arguments.
    unsafe { GetForegroundWindow() == h }
}

/// Asks for the keyboard focus the way a process that just got input may: a mouse "move" of 0 first.
fn take_focus(h: HWND) -> bool {
    let nudge = INPUT { r#type: INPUT_MOUSE, Anonymous: INPUT_0 { mi: MOUSEINPUT { dx: 0, dy: 0, mouseData: 0, dwFlags: MOUSEEVENTF_MOVE, time: 0, dwExtraInfo: 0 } } };
    send(nudge);
    // SAFETY: `h` is a window of this process.
    let _ = unsafe { SetForegroundWindow(h) };
    for _ in 0..20 {
        if focused(h) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}

struct Sent {
    down: Vec<i64>,
    gave_up: Option<&'static str>,
}

fn presser() -> Sent {
    let mut sent = Sent { down: Vec::new(), gave_up: None };
    let mut waited = 0;
    let h = loop {
        if let Some(h) = find_window() {
            break h;
        }
        std::thread::sleep(Duration::from_millis(50));
        waited += 1;
        if waited > 200 {
            sent.gave_up = Some("the play window never appeared");
            return sent;
        }
    };
    std::thread::sleep(Duration::from_millis(1500));
    if !take_focus(h) {
        sent.gave_up = Some("the play window could not get the keyboard focus");
        return sent;
    }
    std::thread::sleep(Duration::from_millis(500));
    for i in 0..PRESSES {
        if !focused(h) {
            sent.gave_up = Some("the play window lost the focus");
            break;
        }
        // Spread over the frame period: 97 ms and a drifting extra, so the presses land at every phase of a frame.
        let gap = 97 + (i * 7) % 23;
        std::thread::sleep(Duration::from_millis(gap as u64));
        sent.down.push(qpc_now());
        send(key_input(false));
        std::thread::sleep(Duration::from_millis(18));
        send(key_input(true));
    }
    sent
}

fn stats(label: &str, mut v: Vec<f64>) {
    if v.is_empty() {
        println!("{label}: no data");
        return;
    }
    v.sort_by(f64::total_cmp);
    let mean = v.iter().sum::<f64>() / v.len() as f64;
    let q = |p: f64| v[((v.len() - 1) as f64 * p).round() as usize];
    println!("{label}: n {}, mean {:.3} ms, median {:.3}, p95 {:.3}, worst {:.3}", v.len(), mean, q(0.5), q(0.95), v[v.len() - 1]);
}

pub fn main() -> Result<(), String> {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let cap = if a.first().is_some_and(|c| c.parse::<f64>().is_ok()) { a.remove(0) } else { "60".into() };
    let mut argv: Vec<String> = ["freedom", "dive", "--mute", "--start-at", "20000", "--exit-after", "16", "--fps-cap"].iter().map(|s| s.to_string()).collect();
    argv.push(cap.clone());
    argv.extend(a);
    let args = args::parse(argv.into_iter())?;
    let raw = !args.no_raw_input;
    let loaded = loader::load(&args, true)?.ok_or("no map")?;
    probe::enable();
    let helper = std::thread::spawn(presser);
    app::run(args, loaded)?;
    let sent = helper.join().map_err(|_| "helper panicked")?;
    if let Some(why) = sent.gave_up {
        println!("INPUT TEST INCOMPLETE: {why}; {} presses were sent", sent.down.len());
    }
    let base = QpcBase::new();
    let recs: Vec<_> = probe::take().into_iter().filter(|r| r.button == Button::Z && r.down).collect();
    println!("path: {}   frame cap {cap}   sent {}   judged {}", if raw { "raw input thread" } else { "winit (old path)" }, sent.down.len(), recs.len());
    if let Some(r) = recs.first() {
        println!("(first record's path: {:?})", r.path);
        assert!(matches!(r.path, Path::Raw | Path::Winit));
    }
    // The i-th Z press that reached the judge is the i-th one sent (a press that never arrived shifts the match, so the
    // counts are printed above and a mismatch is flagged).
    let mut stamp_err = Vec::new();
    let mut delay = Vec::new();
    let mut total = Vec::new();
    for (i, (s, r)) in sent.down.iter().zip(recs.iter()).enumerate() {
        let e = base.ms_between(*s, r.stamp_qpc);
        // A stamp more than 50 ms off means the pairing slipped: skip the rest rather than report nonsense.
        if !(-5.0..50.0).contains(&e) {
            println!("pairing slipped at press {i} (stamp {e:.1} ms after the send); stopping the comparison there");
            break;
        }
        stamp_err.push(e);
        delay.push(base.ms_between(r.stamp_qpc, r.seen_qpc));
        total.push(base.ms_between(*s, r.seen_qpc));
    }
    stats("stamp minus the moment SendInput was called", stamp_err);
    stats("stamp to judge hears it", delay);
    stats("SendInput to judge hears it", total);
    Ok(())
}
}

#[cfg(windows)]
fn main() -> Result<(), String> {
    win::main()
}

#[cfg(not(windows))]
fn main() {
    println!("Windows only");
}
