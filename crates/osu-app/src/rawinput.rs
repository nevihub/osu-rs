//! Windows Raw Input on a thread of its own: each Z, X and mouse button press or release, and each cursor move, is
//! stamped with `QueryPerformanceCounter` the moment Windows reports it, and handed to the game thread through a
//! lock-free queue. The game thread's frame loop, its sleeping and its stalls cannot delay the stamp.
//!
//! winit 0.30 stamps nothing (`WindowEvent::KeyboardInput` and `MouseInput` carry no time), so the app used to
//! take the time when its event thread got to the event.
//!
//! Which keys: Z and X by scan code (the physical key, like winit's `KeyCode::KeyZ`), the left and right mouse
//! buttons. Everything else, typing in the menu included, still comes through winit.
//!
//! Cursor: a mouse only reports relative motion, so each of its reports makes the thread sample the cursor with
//! `GetCursorPos` and turn it into window (client) pixels. A pen (OpenTabletDriver's absolute mode) reports where it is,
//! and that position is taken from the report itself, mapped the way lazer's default SDL3 Windows raw-input path maps
//! it: whole client pixels, with `MOUSE_IN_PIXELS` reports already in pixels. A button event is always preceded by a move
//! event with the position at that instant. The alternative, winit's `CursorMoved` with a time taken at the top of the
//! handler, is stamped when the event thread gets to it, which is what this module exists to avoid.
//!
//! All `unsafe` code of the app's input is in this file.

use crate::timed::Button;
use std::time::Instant;


/// What the input thread saw.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RawKind {
    /// `client` is the cursor (window pixels) when the button changed, so a press is judged where it happened
    /// even when the `Move` events before it were dropped.
    Button { button: Button, down: bool, client: [i32; 2] },
    /// The cursor, in window pixels (client coordinates): a pen's own position mapped to whole pixels (see [`absolute_point`]),
    /// or the OS cursor. `delta` is the report's own raw movement (`lLastX/Y`); `None` for an absolute report, whose
    /// coordinates are not a movement.
    Move { client: [f32; 2], delta: Option<[i32; 2]> },
}

/// One stamped event: `qpc` is the `QueryPerformanceCounter` value when it arrived.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RawEvent {
    pub qpc: i64,
    pub kind: RawKind,
}

/// Capacity of the queue between the input thread and the game thread. 16384 events cover a 300 ms stall of an
/// 8 kHz mouse twice over.
pub const QUEUE_CAPACITY: usize = 16384;

/// Moves are dropped when fewer than this many slots are free, so a flood of them never crowds out a button.
const KEEP_FREE_FOR_BUTTONS: usize = 1024;

/// Entries of the game thread's drain buffer (`App::drain_input`): a round takes events while two more entries fit
/// (a button adds its position and itself), so the buffer never grows.
pub const DRAIN_BATCH: usize = 1024;

/// Counters shared by the input thread and the game thread.
#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
pub struct Overflow {
    /// Events dropped because the queue was full (moves first).
    pub dropped: std::sync::atomic::AtomicU64,
}

/// Queues `ev` from the input thread. Moves are refused when fewer than `KEEP_FREE_FOR_BUTTONS` slots are free, so the
/// last 1,024 slots are for buttons only. A button therefore fails to push only if 1,024 or more button events pile up
/// undrained, which a human cannot do (a few per second against a drain every frame); that failure is only counted.
/// Allocation-free.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn push_event(out: &mut rtrb::Producer<RawEvent>, o: &Overflow, ev: RawEvent) -> bool {
    use std::sync::atomic::Ordering;
    if matches!(ev.kind, RawKind::Move { .. }) && out.slots() < KEEP_FREE_FOR_BUTTONS {
        o.dropped.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    if out.push(ev).is_err() {
        o.dropped.fetch_add(1, Ordering::Relaxed);
        return false;
    }
    true
}

/// `RAWMOUSE.usFlags` bits used by lazer's SDL3 Windows raw-input path.
#[cfg_attr(not(windows), allow(dead_code))]
const MOUSE_MOVE_ABSOLUTE: u32 = 1;
#[cfg_attr(not(windows), allow(dead_code))]
const MOUSE_VIRTUAL_DESKTOP: u32 = 2;
#[cfg_attr(not(windows), allow(dead_code))]
const MOUSE_IN_PIXELS: u32 = 64;

/// A point in physical desktop (screen) pixels: the origin is the primary screen's top-left, or the virtual
/// desktop's top-left for a virtual-desktop report. Raw Input's absolute reports arrive in this space.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct DesktopPoint([f32; 2]);

/// A point in the game window's physical client pixels.
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct ClientPoint([f32; 2]);

/// A whole client pixel: a [`ClientPoint`] floored to whole pixels for a button click.
#[cfg(any(windows, test))]
#[repr(transparent)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct ClientPixel([i32; 2]);

impl DesktopPoint {
    /// Turns a desktop point into client pixels by subtracting `client_origin`, the client area's top-left corner
    /// in desktop pixels (`ClientToScreen`/SDL3's `window->x/y`).
    fn to_client(self, client_origin: [i32; 2]) -> ClientPoint {
        let [x, y] = self.0;
        ClientPoint([x - client_origin[0] as f32, y - client_origin[1] as f32])
    }
}

#[cfg(any(windows, test))]
impl ClientPoint {
    /// The whole client pixel containing this point.
    fn floored(self) -> ClientPixel {
        ClientPixel(self.0.map(|v| v.floor() as i32))
    }
}

#[cfg(any(windows, test))]
impl ClientPixel {
    /// A whole client pixel as a float client point.
    fn to_point(self) -> ClientPoint {
        ClientPoint(self.0.map(|v| v as f32))
    }
}

/// The screen position of an absolute report (`lLastX/Y`) in pixels, mapped as lazer's default SDL3 Windows
/// raw-input path maps it. `area` is the screen the report spans as x, y, width, height: the virtual desktop when
/// `MOUSE_VIRTUAL_DESKTOP` is set, otherwise the primary screen (both from `GetSystemMetrics`, as in SDL3). A
/// normalized report (0..65535) is divided, multiplied and truncated to whole pixels like SDL3's `int` cast, then
/// kept on the area's last pixel. A `MOUSE_IN_PIXELS` report (`0x40`, set by the osu!tablet) already carries pixels
/// relative to `area`'s origin (the virtual screen's origin for a virtual-desktop report).
pub fn absolute_point(last: [i32; 2], flags: u32, area: [i32; 4]) -> [f32; 2] {
    desktop_point(last, flags, area).0
}

// lazer: osu-framework/osu.Framework/Platform/SDL3/SDL3Window.cs SDL3Window.Create (SDL_HINT_PEN_MOUSE_EVENTS="0"),
// osu-framework/osu.Framework/Platform/SDL3/SDL3Window.Input.cs SDL3Window.handlePenMotionEvent,
// SDL 3.5.0 (ppy.SDL3-CS 2026.1002.1) src/video/windows/SDL_windowsevents.c WIN_HandleRawMouseInput
fn desktop_point(last: [i32; 2], flags: u32, area: [i32; 4]) -> DesktopPoint {
    let pixels = flags & MOUSE_IN_PIXELS != 0;
    DesktopPoint(std::array::from_fn(|i| {
        let (origin, size) = (area[i], area[i + 2]);
        let offset = if pixels {
            i64::from(last[i])
        } else {
            let scaled = (last[i] as f32 / 65535.0 * size as f32).clamp(0.0, (size as f32 - 1.0).max(0.0));
            i64::from(scaled as i32)
        };
        (i64::from(origin) + offset) as f32
    }))
}

/// A report's position in client pixels: [`absolute_point`] minus `client_origin`, the client area's top-left corner
/// in screen pixels (`ClientToScreen`/SDL3's `window->x/y`). Both are physical pixels: winit and SDL3 are
/// per-monitor-v2 DPI aware on Windows and SDL3's window `Scale` is 1 there (`SDL_GetWindowSize` and
/// `SDL_GetWindowSizeInPixels` both read `GetClientRect`), so no DPI factor is applied.
pub fn absolute_client_point(last: [i32; 2], flags: u32, area: [i32; 4], client_origin: [i32; 2]) -> [f32; 2] {
    client_point(last, flags, area, client_origin).0
}

fn client_point(last: [i32; 2], flags: u32, area: [i32; 4], client_origin: [i32; 2]) -> ClientPoint {
    desktop_point(last, flags, area).to_client(client_origin)
}

/// A pen report's button click is at the report's own position (SDL3 queues the pen motion before the button), not at
/// a separate OS cursor sample that a dropped move could leave elsewhere.
#[cfg(any(windows, test))]
fn absolute_click_pixel(at: ClientPoint) -> ClientPixel {
    at.floored()
}

pub use imp::{qpc_now, qpc_ticks_per_ms, QpcBase, RawInput};

impl RawInput {
    /// Windows can combine several moves before dispatching CursorMoved. Find the
    /// first matching position in the queue, without consuming any intervening keys.
    /// A mouse button separates two groups of window moves.
    pub(crate) fn queued_window_move(&mut self, position: [f32; 2]) -> Option<(usize, i64)> {
        let chunk = self.queue.read_chunk(self.queue.slots()).ok()?;
        let (first, second) = chunk.as_slices();
        for (i, event) in first.iter().chain(second).enumerate() {
            match event.kind {
                RawKind::Button { button: Button::MouseLeft | Button::MouseRight, .. } => break,
                RawKind::Move { client, delta } if delta != Some([0, 0]) && client == position => return Some((i + 1, event.qpc)),
                _ => {}
            }
        }
        None
    }
}

#[cfg(windows)]
mod imp {
    use super::{absolute_click_pixel, client_point, push_event, ClientPixel, ClientPoint, Overflow, RawEvent, RawKind, MOUSE_MOVE_ABSOLUTE, MOUSE_VIRTUAL_DESKTOP, QUEUE_CAPACITY};
    use crate::motion_early_redraw::MotionWakeLatch;
    use crate::timed::Button;
    use std::sync::atomic::{fence, AtomicBool, AtomicIsize, Ordering};
    use std::sync::{mpsc, Arc};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};
    use windows::core::w;
    use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, POINT, WPARAM};
    use windows::Win32::Graphics::Gdi::{ClientToScreen, ScreenToClient};
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    use windows::Win32::System::Threading::{GetCurrentThread, GetCurrentThreadId, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL};
    use windows::Win32::UI::Input::{
        GetRawInputData, RegisterRawInputDevices, HRAWINPUT, RAWINPUT, RAWINPUTDEVICE, RAWINPUTHEADER, RIDEV_INPUTSINK, RID_INPUT,
        RIM_TYPEKEYBOARD, RIM_TYPEMOUSE,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DestroyWindow, DispatchMessageW, GetCursorPos, GetForegroundWindow, GetMessageW, GetSystemMetrics,
        PostThreadMessageW, RegisterClassW, UnregisterClassW, HWND_MESSAGE, MSG, RI_KEY_BREAK, RI_KEY_E0, RI_MOUSE_LEFT_BUTTON_DOWN,
        RI_MOUSE_LEFT_BUTTON_UP, RI_MOUSE_RIGHT_BUTTON_DOWN, RI_MOUSE_RIGHT_BUTTON_UP, SM_CXSCREEN,
        SM_CXVIRTUALSCREEN, SM_CYSCREEN, SM_CYVIRTUALSCREEN, SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, WINDOW_EX_STYLE, WINDOW_STYLE, WM_INPUT, WM_QUIT,
        WNDCLASSW,
    };

    /// `QueryPerformanceCounter` now.
    pub fn qpc_now() -> i64 {
        let mut c = 0i64;
        // SAFETY: `c` is a valid, writable i64 for the whole call.
        let _ = unsafe { QueryPerformanceCounter(&mut c) };
        c
    }

    /// Counter ticks per millisecond.
    pub fn qpc_ticks_per_ms() -> f64 {
        qpc_frequency() as f64 / 1000.0
    }

    fn qpc_frequency() -> i64 {
        let mut f = 0i64;
        // SAFETY: `f` is a valid, writable i64 for the whole call.
        let _ = unsafe { QueryPerformanceFrequency(&mut f) };
        f.max(1)
    }

    /// Maps `QueryPerformanceCounter` values to `std::time::Instant`s (which Windows builds on the same counter),
    /// so a stamp from the input thread can be read against the audio clock, whose time base is an `Instant`.
    #[derive(Clone, Copy, Debug)]
    pub struct QpcBase {
        qpc0: i64,
        inst0: Instant,
        freq: i64,
    }

    impl Default for QpcBase {
        fn default() -> Self {
            Self::new()
        }
    }

    impl QpcBase {
        /// Pairs the counter with an `Instant` read around it, keeping the tightest of a few tries.
        pub fn new() -> Self {
            let freq = qpc_frequency();
            let mut best: Option<(Duration, i64, Instant)> = None;
            for _ in 0..16 {
                let a = Instant::now();
                let q = qpc_now();
                let b = Instant::now();
                let w = b - a;
                if best.is_none_or(|(bw, _, _)| w < bw) {
                    best = Some((w, q, a + w / 2));
                }
            }
            let (_, qpc0, inst0) = best.expect("16 tries");
            Self { qpc0, inst0, freq }
        }

        /// The counter value at the `Instant` it pairs with, for tests.
        pub fn counter_frequency(&self) -> i64 {
            self.freq
        }

        /// The instant the counter had value `qpc`.
        pub fn instant_of(&self, qpc: i64) -> Instant {
            let ticks = qpc as i128 - self.qpc0 as i128;
            let ns = ticks * 1_000_000_000 / self.freq as i128;
            if ns >= 0 { self.inst0 + Duration::from_nanos(ns as u64) } else { self.inst0 - Duration::from_nanos((-ns) as u64) }
        }

        /// Milliseconds from counter value `from` to `to`.
        pub fn ms_between(&self, from: i64, to: i64) -> f64 {
            (to as i128 - from as i128) as f64 * 1000.0 / self.freq as f64
        }
    }

    struct Shared {
        /// The game thread sleeps and wants the next cursor move to wake it (once: an 8 kHz mouse must not flood it).
        wake_on_move: AtomicBool,
        /// The game window; events are kept only while it is the foreground window.
        hwnd: AtomicIsize,
        over: Overflow,
        /// Coalesced one-shot wakeup latch for experimental early redraw on raw motion.
        motion_wake: MotionWakeLatch,
    }

    /// The input thread and the queue it feeds. Dropping it stops the thread.
    pub struct RawInput {
        pub(super) queue: rtrb::Consumer<RawEvent>,
        shared: Arc<Shared>,
        thread: Option<JoinHandle<()>>,
        thread_id: u32,
        base: QpcBase,
    }

    unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        // SAFETY: forwards the arguments Windows gave to this window procedure, unchanged.
        unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
    }

    impl RawInput {
        /// Starts the thread and registers for raw keyboard and mouse input. `wake` is called from the input
        /// thread after each button event, to rouse a game thread that is waiting. Fails (with the reason) if
        /// Windows refuses the window or the registration.
        pub fn start(wake: impl Fn() + Send + 'static) -> Result<RawInput, String> {
            let (producer, queue) = rtrb::RingBuffer::<RawEvent>::new(QUEUE_CAPACITY);
            let shared = Arc::new(Shared { wake_on_move: AtomicBool::new(false), hwnd: AtomicIsize::new(0), over: Overflow::default(), motion_wake: MotionWakeLatch::default() });
            let (tx, rx) = mpsc::channel::<Result<u32, String>>();
            let thread_shared = Arc::clone(&shared);
            let thread = std::thread::Builder::new()
                .name("osu-rs raw input".into())
                .spawn(move || run_thread(producer, thread_shared, wake, tx))
                .map_err(|e| format!("cannot start the input thread: {e}"))?;
            match rx.recv_timeout(Duration::from_secs(5)) {
                Ok(Ok(thread_id)) => Ok(RawInput { queue, shared, thread: Some(thread), thread_id, base: QpcBase::new() }),
                Ok(Err(e)) => {
                    let _ = thread.join();
                    Err(e)
                }
                Err(e) => Err(format!("the input thread did not report back: {e}")),
            }
        }

        /// Tells the thread which window is the game's (a `HWND` as an integer). Events are kept only while it is the
        /// foreground window, and the cursor is turned into its client pixels.
        pub fn set_window(&self, hwnd: isize) {
            if hwnd == 0 {
                self.shared.motion_wake.disarm();
            }
            self.shared.hwnd.store(hwnd, Ordering::Release);
        }

        /// Whether the next cursor move calls `wake`, as every button does. Check [`RawInput::is_empty`] after turning it on:
        /// a move just before it woke nobody.
        pub fn wake_on_move(&self, on: bool) {
            self.shared.wake_on_move.store(on, Ordering::SeqCst);
            fence(Ordering::SeqCst);
        }

        /// Arms or disarms the coalesced one-shot wakeup for movement-only raw reports.
        pub fn arm_motion_wake(&self, armed: bool) {
            self.shared.motion_wake.set_armed(armed);
        }

        pub fn wait_for_input(&self, target: Instant) {
            self.shared.motion_wake.wait_for_input(target, || self.is_empty());
        }

        /// The next event in the order Windows reported them.
        pub fn pop(&mut self) -> Option<RawEvent> {
            self.queue.pop().ok()
        }

        /// True when no event is waiting.
        pub fn is_empty(&self) -> bool {
            self.queue.is_empty()
        }

        /// Test-only queue preloaded with `events` (no thread): lets `App::drain_input` tests drive the
        /// real drain without Windows raw input.
        #[cfg(test)]
        pub fn test_queue(events: Vec<RawEvent>) -> RawInput {
            let (mut producer, queue) = rtrb::RingBuffer::<RawEvent>::new(QUEUE_CAPACITY);
            for ev in events {
                producer.push(ev).expect("test queue capacity");
            }
            RawInput { queue, shared: Arc::new(Shared { wake_on_move: AtomicBool::new(false), hwnd: AtomicIsize::new(0), over: Overflow::default(), motion_wake: MotionWakeLatch::default() }), thread: None, thread_id: 0, base: QpcBase::new() }
        }

        /// Events dropped because the queue was full (moves first).
        pub fn dropped(&self) -> u64 {
            self.shared.over.dropped.load(Ordering::Relaxed)
        }

        pub fn base(&self) -> &QpcBase {
            &self.base
        }
    }

    impl Drop for RawInput {
        fn drop(&mut self) {
            // SAFETY: posts WM_QUIT to a thread id this value started; a thread that is gone makes the call fail, which is ignored.
            let _ = unsafe { PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0)) };
            if let Some(t) = self.thread.take() {
                let _ = t.join();
            }
        }
    }

    fn run_thread(
        mut out: rtrb::Producer<RawEvent>,
        shared: Arc<Shared>,
        wake: impl Fn(),
        ready: mpsc::Sender<Result<u32, String>>,
    ) {
        // SAFETY: sets the priority of the calling thread through its own pseudo handle.
        let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL) };
        // SAFETY: null asks for the module of the running executable.
        let hmodule = match unsafe { GetModuleHandleW(None) } {
            Ok(h) => h,
            Err(e) => return drop(ready.send(Err(format!("GetModuleHandle: {e}")))),
        };
        let hinstance = HINSTANCE(hmodule.0);
        let class = w!("osu-rs-raw-input");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinstance, lpszClassName: class, ..Default::default() };
        // SAFETY: `wc` is fully initialised and its class name is a static, NUL-terminated string.
        if unsafe { RegisterClassW(&wc) } == 0 {
            return drop(ready.send(Err(format!("RegisterClass: {}", windows::core::Error::from_thread()))));
        }
        // SAFETY: a message-only window (parent HWND_MESSAGE) of the class registered above, made and used on this thread only.
        let hwnd = match unsafe {
            CreateWindowExW(WINDOW_EX_STYLE(0), class, w!("osu-rs raw input"), WINDOW_STYLE(0), 0, 0, 0, 0, Some(HWND_MESSAGE), None, Some(hinstance), None)
        } {
            Ok(h) => h,
            Err(e) => {
                // SAFETY: unregisters the class registered above; no window of it exists.
                let _ = unsafe { UnregisterClassW(class, Some(hinstance)) };
                return drop(ready.send(Err(format!("CreateWindow: {e}"))));
            }
        };
        let devices = [
            // Generic desktop: keyboard (usage 6) and mouse (usage 2). INPUTSINK delivers to a window that is never in the foreground.
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 6, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd },
            RAWINPUTDEVICE { usUsagePage: 1, usUsage: 2, dwFlags: RIDEV_INPUTSINK, hwndTarget: hwnd },
        ];
        // SAFETY: `devices` is a valid slice of initialised structs and the size passed is the size of one of them.
        if let Err(e) = unsafe { RegisterRawInputDevices(&devices, std::mem::size_of::<RAWINPUTDEVICE>() as u32) } {
            // SAFETY: destroys the window made above, on the thread that made it; then unregisters its class.
            unsafe {
                let _ = DestroyWindow(hwnd);
                let _ = UnregisterClassW(class, Some(hinstance));
            }
            return drop(ready.send(Err(format!("RegisterRawInputDevices: {e}"))));
        }
        // SAFETY: reads the id of the calling thread.
        let _ = ready.send(Ok(unsafe { GetCurrentThreadId() }));

        let mut msg = MSG::default();
        loop {
            // SAFETY: `msg` is a valid MSG; the null window filter takes this thread's messages (the message-only window's and thread messages).
            let r = unsafe { GetMessageW(&mut msg, None, 0, 0) };
            // The stamp: the first thing after the message came out of the queue.
            let qpc = qpc_now();
            if r.0 <= 0 {
                break;
            }
            if msg.message == WM_INPUT {
                handle(msg.lParam, qpc, &shared, &mut out, &wake);
            }
            // SAFETY: `msg` came from GetMessageW just now. WM_INPUT must go through DefWindowProc for the system's clean-up.
            unsafe { DispatchMessageW(&msg) };
        }
        // SAFETY: destroys the window made above, on the thread that made it; then unregisters its class.
        unsafe {
            let _ = DestroyWindow(hwnd);
            let _ = UnregisterClassW(class, Some(hinstance));
        }
    }

    fn push(out: &mut rtrb::Producer<RawEvent>, shared: &Shared, ev: RawEvent) -> bool {
        push_event(out, &shared.over, ev)
    }

    /// The game window, if it is the foreground window.
    fn front_window(shared: &Shared) -> Option<HWND> {
        let hwnd = HWND(shared.hwnd.load(Ordering::Acquire) as *mut _);
        if hwnd.0.is_null() {
            return None;
        }
        // SAFETY: no arguments; returns the foreground window's handle (possibly null).
        (unsafe { GetForegroundWindow() } == hwnd).then_some(hwnd)
    }

    /// Where an absolute report puts the cursor, in the game window's client pixels (physical pixels, as lazer's SDL3
    /// `Scale` is 1 on Windows). `None` when the game window is not in front.
    fn report_client(shared: &Shared, last: [i32; 2], flags: u32) -> Option<ClientPoint> {
        let hwnd = front_window(shared)?;
        // SAFETY: plain calls, no arguments but the metric's index.
        let area = unsafe {
            if flags & MOUSE_VIRTUAL_DESKTOP != 0 {
                [SM_XVIRTUALSCREEN, SM_YVIRTUALSCREEN, SM_CXVIRTUALSCREEN, SM_CYVIRTUALSCREEN].map(|m| GetSystemMetrics(m))
            } else {
                [0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)]
            }
        };
        let mut origin = POINT::default();
        // SAFETY: `hwnd` is the game window's handle (a stale one makes the call fail, which is checked); `origin` is a valid POINT.
        if !unsafe { ClientToScreen(hwnd, &mut origin) }.as_bool() {
            return None;
        }
        Some(client_point(last, flags, area, [origin.x, origin.y]))
    }

    /// The cursor in the game window's client pixels, if the game window is the foreground window.
    fn cursor_client(shared: &Shared) -> Option<ClientPixel> {
        let hwnd = front_window(shared)?;
        let mut p = POINT::default();
        // SAFETY: `p` is a valid, writable POINT.
        unsafe { GetCursorPos(&mut p).ok()? };
        // SAFETY: `hwnd` is the game window's handle (a stale one makes the call fail, which is checked); `p` is a valid POINT.
        if !unsafe { ScreenToClient(hwnd, &mut p) }.as_bool() {
            return None;
        }
        Some(ClientPixel([p.x, p.y]))
    }

    fn handle(lparam: LPARAM, qpc: i64, shared: &Shared, out: &mut rtrb::Producer<RawEvent>, wake: &impl Fn()) {
        // 8-byte aligned room for one RAWINPUT (a keyboard or mouse report is 40 bytes on 64-bit Windows).
        let mut buf = [0u64; 32];
        let mut size = std::mem::size_of_val(&buf) as u32;
        // SAFETY: `buf` is writable for `size` bytes and `size` tells so; the handle is the one this WM_INPUT carried.
        let n = unsafe {
            GetRawInputData(HRAWINPUT(lparam.0 as *mut _), RID_INPUT, Some(buf.as_mut_ptr().cast()), &mut size, std::mem::size_of::<RAWINPUTHEADER>() as u32)
        };
        if n == u32::MAX || (n as usize) < std::mem::size_of::<RAWINPUTHEADER>() {
            return;
        }
        // SAFETY: GetRawInputData filled `buf` (aligned to 8 bytes, like RAWINPUT) with a RAWINPUT of `n` bytes.
        let ri: &RAWINPUT = unsafe { &*(buf.as_ptr().cast::<RAWINPUT>()) };
        let (mut woke, mut moved_on, mut moved_pushed) = (false, false, false);
        if ri.header.dwType == RIM_TYPEKEYBOARD.0 {
            // SAFETY: the header says this report is a keyboard one, so the `keyboard` member is the one that was written.
            let kb = unsafe { ri.data.keyboard };
            // hook (options/overlay): the two keys are the ones in the settings (Z and X unless rebound)
            let plain = u32::from(kb.Flags) & RI_KEY_E0 == 0;
            let button = if plain && kb.MakeCode == crate::settings::scan_left() {
                Button::Z
            } else if plain && kb.MakeCode == crate::settings::scan_right() {
                Button::X
            } else {
                return;
            };
            let Some(client) = cursor_client(shared) else { return };
            let down = u32::from(kb.Flags) & RI_KEY_BREAK == 0;
            // The button carries the cursor itself: a key pressed before any mouse move of this play, or after a
            // flood of dropped moves, is judged where the cursor really is.
            push(out, shared, RawEvent { qpc, kind: RawKind::Button { button, down, client: client.0 } });
            woke = true;
        } else if ri.header.dwType == RIM_TYPEMOUSE.0 {
            // SAFETY: the header says this report is a mouse one, so the `mouse` member is the one that was written.
            let m = unsafe { ri.data.mouse };
            // SAFETY: both union members are plain integers of the same size, so reading the flag pair is always valid.
            let flags = u32::from(unsafe { m.Anonymous.Anonymous.usButtonFlags });
            let moved = m.lLastX != 0 || m.lLastY != 0;
            let buttons = [
                (RI_MOUSE_LEFT_BUTTON_DOWN, Button::MouseLeft, true),
                (RI_MOUSE_LEFT_BUTTON_UP, Button::MouseLeft, false),
                (RI_MOUSE_RIGHT_BUTTON_DOWN, Button::MouseRight, true),
                (RI_MOUSE_RIGHT_BUTTON_UP, Button::MouseRight, false),
            ];
            let any_button = buttons.iter().any(|(f, _, _)| flags & f != 0);
            if !moved && !any_button {
                return;
            }
            // An absolute report's lastX/lastY are coordinates, not a movement.
            let mode = u32::from(m.usFlags.0);
            let absolute = mode & MOUSE_MOVE_ABSOLUTE != 0;
            let at = if moved && absolute {
                report_client(shared, [m.lLastX, m.lLastY], mode)
            } else {
                cursor_client(shared).map(ClientPixel::to_point)
            };
            let Some(at) = at else { return };
            // A relative mouse click carries the OS cursor, which a confined window stops at its edge. An absolute
            // pen report's click is at the report's own position (SDL3 queues the pen motion before the button), so a
            // dropped move cannot move the click to a different OS cursor sample.
            let client = if any_button {
                if absolute { absolute_click_pixel(at) } else { cursor_client(shared).unwrap_or_else(|| at.floored()) }
            } else {
                ClientPixel([0; 2])
            };
            moved_on = moved;
            if moved {
                // Pen timing (tablet_view): one stamp per report that moved the cursor.
                crate::tablet_view::RING.note(qpc, absolute);
            }
            // The position first: a report's movement happens before its click.
            let move_pushed = push(out, shared, RawEvent { qpc, kind: RawKind::Move { client: at.0, delta: (!absolute).then_some([m.lLastX, m.lLastY]) } });
            moved_pushed = moved && move_pushed;
            for (f, button, down) in buttons {
                if flags & f != 0 {
                    push(out, shared, RawEvent { qpc, kind: RawKind::Button { button, down, client: client.0 } });
                    woke = true;
                }
            }
        }
        fence(Ordering::SeqCst);
        if (woke || moved_pushed) && crate::motion_early_redraw::input_wait_enabled() {
            shared.motion_wake.notify_input();
        }
        if woke {
            shared.motion_wake.disarm();
        }
        // Take both one-shot latches, whichever pacing armed one: a latch left set would wake the loop once more.
        let early = !woke && moved_pushed && crate::motion_early_redraw::enabled() && shared.motion_wake.take_for_motion();
        let moved = moved_on && shared.wake_on_move.swap(false, Ordering::SeqCst);
        if woke || early || moved {
            wake();
        }
    }
}

#[cfg(not(windows))]
mod imp {
    // There is no Windows Raw Input on Linux, and winit 0.30 delivers no stamp with its events, so the caller
    // falls back to stamping winit events when the window thread handles them (absolute `CursorMoved` included,
    // which is what a tablet in absolute mode and a compositor-mapped pen produce). Relative motion does
    // reach the game, not through this queue: winit exposes it as `DeviceEvent::MouseMotion` on X11 (XI2 raw
    // motion) and on Wayland (`zwp_relative_pointer_v1` relative motion, unaccelerated), and the window
    // owner feeds those deltas plus the last `CursorMoved` sample into the shared sensitivity cursor
    // (`App::winit_relative_motion`), so high-precision mouse and its confine lock behave as on Windows.
    // What this stub still cannot give Linux is the thread's early stamps for Z/X and the mouse buttons:
    // they are stamped when the window handles winit's events, a frame's queueing later than on Windows.
    // shortcut: Linux keyboard/mouse-button stamps are handler-time, not device-time; upgrade if a
    // Linux device-stamp source (evdev) is ever wired in.
    use super::{Overflow, RawEvent};
    #[cfg(test)]
    use super::QUEUE_CAPACITY;
    use std::sync::OnceLock;
    use std::time::{Duration, Instant};

    fn epoch() -> Instant {
        static T0: OnceLock<Instant> = OnceLock::new();
        *T0.get_or_init(Instant::now)
    }

    /// Nanoseconds since the first call, like QPC ticks but at a fixed 1e9 Hz.
    pub fn qpc_now() -> i64 {
        (epoch().elapsed().as_nanos() as i64).max(1)
    }

    pub fn qpc_ticks_per_ms() -> f64 {
        1_000_000.0
    }

    #[derive(Clone, Copy, Debug)]
    pub struct QpcBase {
        inst0: Instant,
    }

    impl Default for QpcBase {
        fn default() -> Self {
            Self::new()
        }
    }

    impl QpcBase {
        pub fn new() -> Self {
            Self { inst0: epoch() }
        }
        pub fn counter_frequency(&self) -> i64 {
            1_000_000_000
        }
        pub fn instant_of(&self, qpc: i64) -> Instant {
            // A stamp before the epoch maps before it, as on Windows (no clamp onto the epoch).
            if qpc >= 0 { self.inst0 + Duration::from_nanos(qpc as u64) } else { self.inst0 - Duration::from_nanos(qpc.unsigned_abs()) }
        }
        pub fn ms_between(&self, from: i64, to: i64) -> f64 {
            (to as i128 - from as i128) as f64 / 1_000_000.0
        }
    }

    pub struct RawInput {
        pub(super) queue: rtrb::Consumer<RawEvent>,
        over: std::sync::Arc<Overflow>,
        base: QpcBase,
    }

    impl RawInput {
        pub fn start(_wake: impl Fn() + Send + 'static) -> Result<RawInput, String> {
            Err("raw input is not available on Linux: events are stamped when the window handles them (winit)".into())
        }
        pub fn set_window(&self, _hwnd: isize) {}
        pub fn wake_on_move(&self, _on: bool) {}
        pub fn arm_motion_wake(&self, _armed: bool) {}
        /// Test-only queue preloaded with `events` (no thread), as on Windows.
        #[cfg(test)]
        pub fn test_queue(events: Vec<RawEvent>) -> RawInput {
            let (mut producer, queue) = rtrb::RingBuffer::<RawEvent>::new(QUEUE_CAPACITY);
            for ev in events {
                producer.push(ev).expect("test queue capacity");
            }
            RawInput { queue, over: std::sync::Arc::new(Overflow::default()), base: QpcBase::new() }
        }
        pub fn pop(&mut self) -> Option<RawEvent> {
            self.queue.pop().ok()
        }
        pub fn dropped(&self) -> u64 {
            use std::sync::atomic::Ordering;
            self.over.dropped.load(Ordering::Relaxed)
        }
        pub fn is_empty(&self) -> bool {
            self.queue.is_empty()
        }
        pub fn base(&self) -> &QpcBase {
            &self.base
        }
    }
}

/// The logical button of a raw report's physical one, given whether Windows has the primary and secondary
/// mouse buttons swapped (`SM_SWAPBUTTON`). Windows swaps the window's messages for a left-handed mouse but
/// not raw input.
pub fn logical_button_for(button: Button, swapped: bool) -> Button {
    match button {
        Button::MouseLeft if swapped => Button::MouseRight,
        Button::MouseRight if swapped => Button::MouseLeft,
        _ => button,
    }
}

/// Whether Windows has the primary and secondary mouse buttons swapped (`SM_SWAPBUTTON`). Tests can override
/// the hardware answer on the current thread so both mouse routes can be exercised on any platform.
pub fn mouse_buttons_swapped() -> bool {
    #[cfg(test)]
    if let Some(swapped) = swapped_buttons_for_test() {
        return swapped;
    }
    #[cfg(windows)]
    {
        use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_SWAPBUTTON};
        // SAFETY: plain call, no arguments but the metric's index.
        (unsafe { GetSystemMetrics(SM_SWAPBUTTON) }) != 0
    }
    #[cfg(not(windows))]
    {
        false
    }
}

/// The logical button of a raw report's physical one.
pub fn logical_button(button: Button) -> Button {
    logical_button_for(button, mouse_buttons_swapped())
}

#[cfg(test)]
thread_local! {
    static SWAPPED_BUTTONS_FOR_TEST: std::cell::Cell<Option<bool>> = const { std::cell::Cell::new(None) };
}

/// Overrides [`mouse_buttons_swapped`] on the calling thread for a test (`None` restores the platform answer).
#[cfg(test)]
pub(crate) fn set_swapped_buttons_for_test(swapped: Option<bool>) {
    SWAPPED_BUTTONS_FOR_TEST.with(|cell| cell.set(swapped));
}

#[cfg(test)]
fn swapped_buttons_for_test() -> Option<bool> {
    SWAPPED_BUTTONS_FOR_TEST.with(std::cell::Cell::get)
}

/// The window handle of `window` as an integer, for [`RawInput::set_window`].
pub fn window_id(window: &winit::window::Window) -> Option<isize> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match window.window_handle().ok()?.as_raw() {
        RawWindowHandle::Win32(h) => Some(h.hwnd.get()),
        _ => None,
    }
}

/// Keeps `Instant` in this module's namespace for the non-Windows stub.
#[allow(dead_code)]
type _Unused = Instant;

#[cfg(test)]
mod tests {
    use super::*;

    /// OpenTabletDriver sends `(int)(position / screen * 65535)` over the screen area. Lazer's default SDL3 raw-input
    /// path divides and multiplies in f32 and casts to int, so positions are whole pixels with screens to the left and
    /// above included; the clamped end stays on the last pixel.
    #[test]
    fn an_absolute_report_matches_sdl3s_whole_pixel_mapping() {
        let primary = [0, 0, 1920, 1080];
        let virtual_desktop = [-2560, -360, 4480, 1440];
        // SDL3's `(int)(((float)last / 65535.0f) * size)` truncates: 19/65535*1920 is 0.556, 35/65535*1920 is 1.025.
        assert_eq!(absolute_point([19, 0], MOUSE_MOVE_ABSOLUTE, primary), [0.0, 0.0]);
        assert_eq!(absolute_point([35, 68], MOUSE_MOVE_ABSOLUTE, primary), [1.0, 1.0]);
        assert_eq!(absolute_point([32768, 32768], MOUSE_MOVE_ABSOLUTE, primary), [960.0, 540.0]);
        // 32768/65535 * 4480 = 2240.03 and * 1440 = 720.01, shifted by the virtual screen origin (-2560, -360).
        assert_eq!(absolute_point([32768, 32768], MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP, virtual_desktop), [-320.0, 360.0]);
        for (flags, area) in [(MOUSE_MOVE_ABSOLUTE, primary), (MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP, virtual_desktop)] {
            let last = [(area[0] + area[2] - 1) as f32, (area[1] + area[3] - 1) as f32];
            assert_eq!(absolute_point([65534, 65534], flags, area), last);
            assert_eq!(absolute_point([65535, 65535], flags, area), last);
        }
    }

    /// `MOUSE_IN_PIXELS` (`0x40`, set by the osu!tablet) reports pixels relative to the report's area, not 0..65535:
    /// SDL3 uses those coordinates (adding the virtual-desktop origin when that flag is set) instead of the OS cursor.
    #[test]
    fn pixel_absolute_reports_use_their_own_coordinates() {
        let flags = MOUSE_MOVE_ABSOLUTE | MOUSE_IN_PIXELS;
        let primary = [0, 0, 1920, 1080];
        assert_eq!(absolute_client_point([500, 300], flags, primary, [100, 80]), [400.0, 220.0]);
        assert_eq!(absolute_point([501, 301], flags, primary), [501.0, 301.0]);

        let virtual_flags = flags | MOUSE_VIRTUAL_DESKTOP;
        let virtual_desktop = [-2560, -360, 4480, 1440];
        assert_eq!(absolute_point([3060, 660], virtual_flags, virtual_desktop), [500.0, 300.0]);
        assert_eq!(absolute_client_point([3060, 660], virtual_flags, virtual_desktop, [100, 80]), [400.0, 220.0]);
        assert_eq!(absolute_click_pixel(client_point([3060, 660], virtual_flags, virtual_desktop, [100, 80])).0, [400, 220]);
    }

    /// The internal coordinate types carry no runtime cost, keep the desktop-to-client origin subtraction exact,
    /// and floor client points (including negative fractional ones) to the pixel that holds the click.
    #[test]
    fn desktop_client_and_pixel_spaces_keep_the_same_mapping() {
        use std::mem::{align_of, size_of};
        assert_eq!(size_of::<DesktopPoint>(), size_of::<[f32; 2]>());
        assert_eq!(align_of::<DesktopPoint>(), align_of::<[f32; 2]>());
        assert_eq!(size_of::<ClientPoint>(), size_of::<[f32; 2]>());
        assert_eq!(align_of::<ClientPoint>(), align_of::<[f32; 2]>());
        assert_eq!(size_of::<ClientPixel>(), size_of::<[i32; 2]>());
        assert_eq!(align_of::<ClientPixel>(), align_of::<[i32; 2]>());

        let flags = MOUSE_MOVE_ABSOLUTE | MOUSE_IN_PIXELS | MOUSE_VIRTUAL_DESKTOP;
        let area = [-2560, -360, 4480, 1440];
        let desktop = desktop_point([3060, 660], flags, area);
        assert_eq!(desktop, DesktopPoint([500.0, 300.0]));
        assert_eq!(desktop.to_client([100, 80]), ClientPoint([400.0, 220.0]));
        assert_eq!(client_point([3060, 660], flags, area, [100, 80]), ClientPoint([400.0, 220.0]));
        assert_eq!(absolute_point([3060, 660], flags, area), desktop.0);
        assert_eq!(absolute_client_point([3060, 660], flags, area, [100, 80]), desktop.to_client([100, 80]).0);
        assert_eq!(absolute_click_pixel(ClientPoint([400.75, 220.25])), ClientPixel([400, 220]));
        assert_eq!(ClientPoint([-0.25, -1.0]).floored(), ClientPixel([-1, -1]));
        assert_eq!(ClientPixel([-1, 5]).to_point(), ClientPoint([-1.0, 5.0]));
    }

    /// Windowed reports span the screen (primary or virtual), never the window's size; the client area's own screen
    /// origin (`ClientToScreen` / SDL3's `window->x,y`) is subtracted afterwards.
    #[test]
    fn windowed_absolute_reports_subtract_the_client_origin() {
        let primary = [0, 0, 1920, 1080];
        assert_eq!(absolute_client_point([32768, 32768], MOUSE_MOVE_ABSOLUTE, primary, [100, 80]), [860.0, 460.0]);
        let virtual_desktop = [-2560, -360, 4480, 1440];
        let virtual_flags = MOUSE_MOVE_ABSOLUTE | MOUSE_VIRTUAL_DESKTOP;
        assert_eq!(absolute_client_point([32768, 32768], virtual_flags, virtual_desktop, [100, 80]), [-420.0, 280.0]);
        // A window on a screen left of primary has a negative client origin too.
        assert_eq!(absolute_client_point([32768, 32768], virtual_flags, virtual_desktop, [-1000, -100]), [680.0, 460.0]);
    }

    /// Windows is physical-pixel space for both clients at any DPI: winit and SDL3 are per-monitor-v2 aware, and
    /// SDL3's `Scale` is 1 there (`SDL_GetWindowSize` and `SDL_GetWindowSizeInPixels` both read `GetClientRect`), so a
    /// 150% display adds no scaling to the report or the client origin.
    #[test]
    fn absolute_reports_stay_in_physical_pixels_at_150_percent_dpi() {
        assert_eq!(absolute_client_point([32768, 32768], MOUSE_MOVE_ABSOLUTE, [0, 0, 2880, 1800], [300, 150]), [1140.0, 750.0]);
    }

    #[test]
    fn qpc_stamps_map_to_instants_within_microseconds() {
        let base = QpcBase::new();
        for _ in 0..50 {
            let a = Instant::now();
            let q = qpc_now();
            let b = Instant::now();
            let i = base.instant_of(q);
            assert!(i >= a - std::time::Duration::from_micros(50) && i <= b + std::time::Duration::from_micros(50), "{i:?} not in {a:?}..{b:?}");
        }
        // A stamp 5 ms back maps 5 ms back.
        let q = qpc_now();
        let back = q - base.counter_frequency() / 200;
        let d = base.instant_of(q).duration_since(base.instant_of(back)).as_secs_f64() * 1000.0;
        assert!((d - 5.0).abs() < 0.01, "{d}");
    }

    /// A left-handed mouse (`SM_SWAPBUTTON`) swaps raw physical left/right to their logical buttons; the
    /// keyboard hit buttons are unchanged.
    #[test]
    fn logical_button_maps_swapped_mouse_buttons() {
        for swapped in [false, true] {
            let (left, right) = if swapped { (Button::MouseRight, Button::MouseLeft) } else { (Button::MouseLeft, Button::MouseRight) };
            assert_eq!(logical_button_for(Button::MouseLeft, swapped), left);
            assert_eq!(logical_button_for(Button::MouseRight, swapped), right);
            assert_eq!(logical_button_for(Button::Z, swapped), Button::Z);
            assert_eq!(logical_button_for(Button::X, swapped), Button::X);
        }
    }
}

#[cfg(test)]
mod queue_tests {
    use super::*;
    use std::sync::atomic::Ordering;

    fn mv(i: i32) -> RawEvent {
        RawEvent { qpc: i64::from(i), kind: RawKind::Move { client: [i as f32; 2], delta: None } }
    }
    fn btn(button: Button, down: bool, at: [i32; 2]) -> RawEvent {
        RawEvent { qpc: 0, kind: RawKind::Button { button, down, client: at } }
    }

    #[test]
    fn a_flooded_queue_keeps_every_button_with_its_position() {
        let (mut p, mut c) = rtrb::RingBuffer::<RawEvent>::new(QUEUE_CAPACITY);
        let o = Overflow::default();
        for i in 0..(QUEUE_CAPACITY as i32 * 2) {
            push_event(&mut p, &o, mv(i));
        }
        assert_eq!(p.slots(), KEEP_FREE_FOR_BUTTONS - 1, "moves stop just under the reserve");
        assert!(o.dropped.load(Ordering::Relaxed) > 0);
        let dropped = o.dropped.load(Ordering::Relaxed);
        push_event(&mut p, &o, btn(Button::MouseLeft, true, [123, 456]));
        push_event(&mut p, &o, btn(Button::MouseLeft, false, [124, 457]));
        assert_eq!(o.dropped.load(Ordering::Relaxed), dropped, "no button was dropped");
        let mut buttons = Vec::new();
        while let Ok(e) = c.pop() {
            if let RawKind::Button { down, client, .. } = e.kind {
                buttons.push((down, client));
            }
        }
        assert_eq!(buttons, vec![(true, [123, 456]), (false, [124, 457])]);
    }
}
