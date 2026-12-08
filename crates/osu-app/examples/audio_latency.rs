//! Real smoke run of the audio latency breakdown (input, game, mix, device): plays a made-up map of stacked circles
//! with real sound and presses Z and X with `SendInput` from a helper thread, so every hit sound has a real key
//! press behind it. The app prints the breakdown at the end of the play (and writes it to the diagnostics file).
//!
//!   $env:OSU_RS_SETTINGS = "<temp>\settings.json"; $env:OSU_RS_DIAG_DIR = "<temp>\diag"
//!   cargo run -p osu-app --example audio_latency -- --osz <latency.osz> [--exclusive] [--volume 0.05]
//!
//! `latency.osz` is a map of 60 circles stacked at (256,192), one every 300 ms from 3 s, with a silent audio file (made
//! by hand: see the test notes; the circle count is `CIRCLES`).
//!
//! The cursor is moved to the middle of the play window (where the circles are) and the window must get the
//! keyboard focus; if it cannot, nothing is pressed and the program says so. Sound plays at the volume given (default
//! 0.05: quiet).

#[cfg(windows)]
mod win {
use osu_app::{app, args, loader, probe};
use std::time::Duration;
use windows::core::w;
use windows::Win32::Foundation::{HWND, POINT, RECT};
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::Threading::GetCurrentProcessId;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    SendInput, INPUT, INPUT_0, INPUT_KEYBOARD, INPUT_MOUSE, KEYBDINPUT, KEYEVENTF_KEYUP, KEYEVENTF_SCANCODE, MOUSEEVENTF_MOVE, MOUSEINPUT,
};
use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetClientRect, GetForegroundWindow, GetWindowThreadProcessId, SetCursorPos, SetForegroundWindow};

/// Circles every 300 ms from 3 s to 21 s.
const CIRCLES: usize = 60;

fn key_input(scan: u16, up: bool) -> INPUT {
    INPUT {
        r#type: INPUT_KEYBOARD,
        Anonymous: INPUT_0 {
            ki: KEYBDINPUT { wVk: Default::default(), wScan: scan, dwFlags: if up { KEYEVENTF_SCANCODE | KEYEVENTF_KEYUP } else { KEYEVENTF_SCANCODE }, time: 0, dwExtraInfo: 0 },
        },
    }
}

fn send(i: INPUT) {
    // SAFETY: one fully initialised INPUT and its size; SendInput only reads it.
    let n = unsafe { SendInput(&[i], std::mem::size_of::<INPUT>() as i32) };
    if n != 1 {
        println!("SendInput injected {n} of 1 events");
    }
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

/// Puts the cursor in the middle of the window's client area (the middle of the playfield).
fn centre_cursor(h: HWND) {
    let mut r = RECT::default();
    // SAFETY: `h` is a window of this process; `r` is writable.
    unsafe {
        let _ = GetClientRect(h, &mut r);
        let mut p = POINT { x: (r.right - r.left) / 2, y: (r.bottom - r.top) / 2 };
        let _ = ClientToScreen(h, &mut p);
        let _ = SetCursorPos(p.x, p.y);
    }
}

fn presser() -> Result<usize, &'static str> {
    let mut waited = 0;
    let h = loop {
        if let Some(h) = find_window() {
            break h;
        }
        std::thread::sleep(Duration::from_millis(50));
        waited += 1;
        if waited > 200 {
            return Err("the play window never appeared");
        }
    };
    std::thread::sleep(Duration::from_millis(1000));
    if !take_focus(h) {
        return Err("the play window could not get the keyboard focus");
    }
    centre_cursor(h);
    let freq = osu_audio::qpc_freq();
    let scans = [osu_app::settings::scan_left(), osu_app::settings::scan_right()];
    let mut sent = 0;
    // One press to learn how the game's map time relates to the counter: the app notes both for each press.
    // (Tried again until the app has taken the window for its input, which is a moment after it appears.)
    let _ = probe::take();
    let mut cal = None;
    for _ in 0..10 {
        send(key_input(scans[0], false));
        std::thread::sleep(Duration::from_millis(20));
        send(key_input(scans[0], true));
        sent += 1;
        std::thread::sleep(Duration::from_millis(300));
        if let Some(r) = probe::take().into_iter().find(|r| r.down) {
            cal = Some(r);
            break;
        }
    }
    let cal = cal.ok_or("the app never reported the calibration press")?;
    // Then one press on every circle, at its time (alternating the two keys), so each is a clean hit.
    for k in 0..CIRCLES {
        if !focused(h) {
            return Err("the play window lost the focus");
        }
        let map_ms = 3000.0 + 300.0 * k as f64;
        let target = cal.seen_qpc + ((map_ms - cal.map_ms) * freq as f64 / 1000.0) as i64;
        if target < osu_audio::qpc_now() + freq / 100 {
            continue; // already past (the calibration press came late)
        }
        // Sleep to 3 ms before, then spin.
        let ms_left = (target - osu_audio::qpc_now()) * 1000 / freq;
        if ms_left > 3 {
            std::thread::sleep(Duration::from_millis(ms_left as u64 - 3));
        }
        while osu_audio::qpc_now() < target {
            std::hint::spin_loop();
        }
        let scan = scans[k % 2];
        send(key_input(scan, false));
        std::thread::sleep(Duration::from_millis(20));
        send(key_input(scan, true));
        sent += 1;
    }
    Ok(sent)
}

pub fn main() -> Result<(), String> {
    let mut argv: Vec<String> = ["--volume", "0.05", "--exit-after", "26"].iter().map(|s| s.to_string()).collect();
    argv.extend(std::env::args().skip(1));
    // The diagnostics run file (`OSU_RS_DIAG_DIR`) gets the `audio_latency` object like in a normal run.
    osu_app::diag::init();
    let args = args::parse(argv.into_iter())?;
    let loaded = loader::load(&args, true)?.ok_or("no map")?;
    probe::enable();
    let helper = std::thread::spawn(presser);
    app::run(args, loaded)?;
    match helper.join().map_err(|_| "helper panicked")? {
        Ok(n) => println!("sent {n} key presses"),
        Err(why) => println!("INPUT TEST INCOMPLETE: {why}"),
    }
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
