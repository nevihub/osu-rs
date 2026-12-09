//! The browser window: a top-level window owned by the game window, with a WebView2 filling it (Windows only).
//!
//! Everything runs on the window thread: WebView2 delivers its callbacks through that thread's message queue, which winit's
//! event loop already pumps. The [`Panel`] holds the only strong reference to the shared state; pending creation and the
//! callbacks hold weak ones, so a browser that finishes starting after the window was closed is closed at once.

use super::*;
use std::cell::RefCell;
use std::rc::{Rc, Weak};
use std::result::Result;
use webview2_com::Microsoft::Web::WebView2::Win32::*;
use webview2_com::*;
use windows::Win32::Foundation::{E_POINTER, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::WindowsAndMessaging::*;
use windows::core::{HSTRING, Interface, PCWSTR, PWSTR, w};

#[derive(Default)]
struct Shared {
    controller: Option<ICoreWebView2Controller>,
    env: Option<ICoreWebView2Environment>,
    /// The browser could not start or its process died.
    failed: Option<String>,
    bounds: (i32, i32),
    /// Files the browser reported as completely downloaded, not yet taken.
    completed: Vec<PathBuf>,
    /// Files whose download began / stopped short, not yet taken (the browser's own download list is hidden, the game says it).
    started: Vec<PathBuf>,
    interrupted: Vec<PathBuf>,
    /// Downloads begun and not yet completed or stopped.
    in_progress: usize,
}

thread_local! {
    /// Controllers that arrived after their panel was dropped, waiting for a quiet moment to be closed.
    static LATE: RefCell<Vec<ICoreWebView2Controller>> = const { RefCell::new(Vec::new()) };
}

/// Closes the controllers that arrived late (call it on a screen the window may be open over).
pub fn close_late_controllers() {
    for c in LATE.with(|l| std::mem::take(&mut *l.borrow_mut())) {
        // SAFETY: the controller is live and used on the thread that got it.
        let _ = unsafe { c.Close() };
    }
}

type Weakly = Weak<RefCell<Shared>>;

pub struct Panel {
    shared: Rc<RefCell<Shared>>,
    hwnd: HWND,
}

/// True when the WebView2 runtime is installed.
pub fn runtime_installed() -> bool {
    let mut v = PWSTR::null();
    // SAFETY: `v` is a valid out pointer; the string is freed by the guard.
    let ok = unsafe { GetAvailableCoreWebView2BrowserVersionString(PCWSTR::null(), &mut v) }.is_ok();
    let _free = CoTaskMemPWSTR::from(v);
    ok && !v.is_null()
}

fn text(p: PWSTR) -> String {
    CoTaskMemPWSTR::from(p).to_string()
}

fn fail(w: &Weakly, why: impl std::fmt::Display) {
    if let Some(s) = w.upgrade() {
        s.borrow_mut().failed.get_or_insert(format!("the browser window could not start: {why}"));
    }
}

extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: the default procedure for a window of this thread.
    unsafe { DefWindowProcW(hwnd, msg, wp, lp) }
}

impl Panel {
    /// Opens the window (`rect`: x, y, width, height on screen) owned by `owner` and starts the browser in it; returns at once, the
    /// page appears when WebView2 is ready. Downloads go to `downloads`. A failure afterwards shows in [`Panel::failed`].
    pub fn open(owner: isize, rect: (i32, i32, u32, u32), user_data: &Path, downloads: &Path, url: &str) -> Result<Panel, String> {
        // Off the window thread: WebView2 makes its own profile folder, the downloads folder is ready long before a page can download.
        let d = downloads.to_path_buf();
        let _ = std::thread::Builder::new().name("skin-downloads-dir".into()).spawn(move || {
            if let Err(e) = std::fs::create_dir_all(&d) {
                crate::diag_warn!("skin browser: cannot make {}: {e}", d.display());
            }
        });
        // SAFETY: plain Win32 calls on the window thread; the class and window procedure live for the whole run.
        let hwnd = unsafe {
            let inst = GetModuleHandleW(None).map_err(|e| e.to_string())?.into();
            let class = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst, lpszClassName: w!("osu_rs_skin_browser"), hCursor: LoadCursorW(None, IDC_ARROW).unwrap_or_default(), ..Default::default() };
            RegisterClassW(&class); // fails harmlessly when a second window reuses the class
            CreateWindowExW(WINDOW_EX_STYLE(0), class.lpszClassName, w!("Browse skins"), WS_OVERLAPPEDWINDOW | WS_VISIBLE, rect.0, rect.1, rect.2 as i32, rect.3 as i32, Some(HWND(owner as *mut _)), None, Some(inst), None)
                .map_err(|e| format!("cannot open the browser window: {e}"))?
        };
        let shared = Rc::new(RefCell::new(Shared::default()));
        let panel = Panel { shared: shared.clone(), hwnd }; // from here on a failure drops it, which closes the window
        let (url, downloads, w) = (url.to_string(), downloads.to_path_buf(), Rc::downgrade(&shared));
        let on_env = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(move |hr, env| {
            let made = (|| -> windows::core::Result<()> {
                hr?;
                let env = env.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                let Some(s) = w.upgrade() else { return Ok(()) }; // closed while starting
                s.borrow_mut().env = Some(env.clone());
                let w2 = w.clone();
                let on_controller = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(move |hr, controller| {
                    let made = (|| -> windows::core::Result<()> {
                        hr?;
                        let controller = controller.ok_or_else(|| windows::core::Error::from(E_POINTER))?;
                        let Some(s) = w2.upgrade() else {
                            // closed while starting: this browser must not appear; its window is gone, so it is only parked here
                            // and closed on the menu (a synchronous Close during a play would stall the game thread)
                            LATE.with(|l| l.borrow_mut().push(controller));
                            return Ok(());
                        };
                        s.borrow_mut().controller = Some(controller.clone());
                        setup(&w2, &controller, hwnd, &downloads, &url)
                    })();
                    if let Err(e) = made {
                        fail(&w2, e);
                    }
                    Ok(())
                }));
                // SAFETY: `hwnd` is our live window; the handler is a live COM object.
                unsafe { env.CreateCoreWebView2Controller(hwnd, &on_controller) }
            })();
            if let Err(e) = made {
                fail(&w, e);
            }
            Ok(())
        }));
        // SAFETY: the folder string outlives the call; the handler is a live COM object.
        unsafe { CreateCoreWebView2EnvironmentWithOptions(PCWSTR::null(), &HSTRING::from(user_data.as_os_str()), None::<&ICoreWebView2EnvironmentOptions>, &on_env) }
            .map_err(|e| format!("WebView2 would not start: {e}"))?;
        Ok(panel)
    }

    /// False once the player closed the window.
    pub fn is_open(&self) -> bool {
        // SAFETY: `IsWindow` accepts any handle value.
        unsafe { IsWindow(Some(self.hwnd)) }.as_bool()
    }

    /// Why the browser stopped working, once.
    pub fn failed(&self) -> Option<String> {
        self.shared.borrow_mut().failed.take()
    }

    /// The files the browser finished downloading since the last call.
    pub fn take_completed(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.shared.borrow_mut().completed)
    }

    /// The files whose download began since the last call.
    pub fn take_started(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.shared.borrow_mut().started)
    }

    /// Whether a download is still running.
    pub fn downloading(&self) -> bool {
        self.shared.borrow().in_progress > 0
    }

    /// The files whose download stopped short (cancelled or failed) since the last call.
    pub fn take_interrupted(&self) -> Vec<PathBuf> {
        std::mem::take(&mut self.shared.borrow_mut().interrupted)
    }

    /// Keeps the browser the size of the window; call it now and then.
    pub fn resize(&self) {
        let mut s = self.shared.borrow_mut();
        let mut r = RECT::default();
        // SAFETY: the window and controller are live; `r` is a valid out pointer.
        unsafe {
            if GetClientRect(self.hwnd, &mut r).is_ok()
                && std::mem::replace(&mut s.bounds, (r.right, r.bottom)) != (r.right, r.bottom)
                && let Some(c) = &s.controller
            {
                let _ = c.SetBounds(r);
            }
        }
    }
}

impl Drop for Panel {
    /// Closes the browser and the window at once, so the Edge processes of this window end; it never waits.
    fn drop(&mut self) {
        let (controller, env) = {
            let mut s = self.shared.borrow_mut();
            (s.controller.take(), s.env.take())
        };
        // SAFETY: the controller is live; after `Close` it is only released. The window may be gone already.
        unsafe {
            if let Some(c) = controller {
                let _ = c.Close();
            }
            if IsWindow(Some(self.hwnd)).as_bool() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
        drop(env);
    }
}

/// Cancels a navigation that leaves the skin site.
fn guard(args: Option<ICoreWebView2NavigationStartingEventArgs>) -> windows::core::Result<()> {
    if let Some(args) = args {
        let mut u = PWSTR::null();
        // SAFETY: live event args on the window thread.
        unsafe {
            args.Uri(&mut u)?;
            if !navigation_allowed(&text(u)) {
                args.SetCancel(true)?;
            }
        }
    }
    Ok(())
}

/// The browser window's title.
fn set_title(hwnd: HWND, title: &str) {
    // SAFETY: a plain window call; a window that is gone makes it fail, which is ignored.
    unsafe {
        let _ = SetWindowTextW(hwnd, &HSTRING::from(title));
    }
}

/// Sets the new browser up: size, download folder, the guards, then the page.
fn setup(w: &Weakly, controller: &ICoreWebView2Controller, hwnd: HWND, downloads: &Path, url: &str) -> windows::core::Result<()> {
    let mut token = 0i64;
    // SAFETY: all objects below are live COM objects used on the window thread that created them.
    unsafe {
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r)?;
        controller.SetBounds(r)?;
        controller.SetIsVisible(true)?;
        let wv = controller.CoreWebView2()?;
        wv.Settings()?.SetAreDevToolsEnabled(false)?;
        // Downloads land where the game looks for them.
        wv.cast::<ICoreWebView2_13>()?.Profile()?.SetDefaultDownloadFolderPath(&HSTRING::from(downloads.as_os_str()))?;
        // Pages and frames stay on the skin site.
        wv.add_NavigationStarting(&NavigationStartingEventHandler::create(Box::new(|_, args| guard(args))), &mut token)?;
        wv.add_FrameNavigationStarting(&NavigationStartingEventHandler::create(Box::new(|_, args| guard(args))), &mut token)?;
        // A link that wants a new window opens in this one.
        wv.add_NewWindowRequested(
            &NewWindowRequestedEventHandler::create(Box::new(|sender, args| {
                if let Some(args) = args {
                    args.SetHandled(true)?;
                    let mut u = PWSTR::null();
                    args.Uri(&mut u)?;
                    let uri = text(u);
                    if let (Some(wv), true) = (sender, navigation_allowed(&uri)) {
                        wv.Navigate(&HSTRING::from(uri))?;
                    }
                }
                Ok(())
            })),
            &mut token,
        )?;
        // The browser or the page's process died: the window cannot be trusted any more.
        let wc = w.clone();
        wv.add_ProcessFailed(
            &ProcessFailedEventHandler::create(Box::new(move |_, args| {
                let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_UTILITY_PROCESS_EXITED;
                if let Some(args) = args {
                    args.ProcessFailedKind(&mut kind)?;
                }
                if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_BROWSER_PROCESS_EXITED || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED {
                    fail(&wc, "the browser process stopped");
                }
                Ok(())
            })),
            &mut token,
        )?;
        // Skins and maps open in whatever owns their file type (often osu! stable), so a link that launches another program is
        // refused. `osu://` and the like arrive here, not in NavigationStarting. An older runtime lacks the event: logged.
        match wv.cast::<ICoreWebView2_18>() {
            Ok(wv18) => wv18.add_LaunchingExternalUriScheme(
                &LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                    if let Some(args) = args {
                        args.SetCancel(true)?;
                    }
                    Ok(())
                })),
                &mut token,
            )?,
            Err(e) => crate::diag_warn!("skin browser: cannot block external links on this WebView2 runtime: {e}"),
        }
        // Downloads land in the folder set above. The browser's own download list (whose "open file" runs the file's owner, often
        // osu! stable) is hidden; the game says when one starts, stops short, or completes, and queues it for its own import.
        let wc = w.clone();
        wv.cast::<ICoreWebView2_4>()?.add_DownloadStarting(
            &DownloadStartingEventHandler::create(Box::new(move |_, args| {
                let Some(args) = args else { return Ok(()) };
                args.SetHandled(true)?; // no flyout; the download itself goes on
                let mut p = PWSTR::null();
                args.ResultFilePath(&mut p)?;
                let path = PathBuf::from(text(p));
                let name = path.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                if let Some(s) = wc.upgrade() {
                    let mut s = s.borrow_mut();
                    s.started.push(path);
                    s.in_progress += 1;
                }
                set_title(hwnd, &format!("Browse skins - Downloading {name}"));
                let op = args.DownloadOperation()?;
                // The game's own lines are hidden behind this window, so the title bar shows the progress and speed.
                let (began, last) = (std::time::Instant::now(), std::cell::Cell::new(None::<std::time::Instant>));
                let (pname, mut t) = (name.clone(), 0i64);
                op.add_BytesReceivedChanged(
                    &BytesReceivedChangedEventHandler::create(Box::new(move |op, _| {
                        let Some(op) = op else { return Ok(()) };
                        if last.get().is_some_and(|l| l.elapsed().as_millis() < 200) {
                            return Ok(());
                        }
                        last.set(Some(std::time::Instant::now()));
                        let (mut got, mut total) = (0i64, 0i64);
                        op.BytesReceived(&mut got)?;
                        op.TotalBytesToReceive(&mut total)?;
                        set_title(hwnd, &progress_title(&pname, got, total, began.elapsed().as_secs_f64()));
                        Ok(())
                    })),
                    &mut t,
                )?;
                let (wc, mut t) = (wc.clone(), 0i64);
                op.add_StateChanged(
                    &StateChangedEventHandler::create(Box::new(move |op, _| {
                        let Some(op) = op else { return Ok(()) };
                        let mut state = COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS;
                        op.State(&mut state)?;
                        if state != COREWEBVIEW2_DOWNLOAD_STATE_IN_PROGRESS {
                            let mut p = PWSTR::null();
                            op.ResultFilePath(&mut p)?;
                            let path = PathBuf::from(text(p));
                            if let Some(s) = wc.upgrade() {
                                let mut s = s.borrow_mut();
                                s.in_progress = s.in_progress.saturating_sub(1);
                                let done = state == COREWEBVIEW2_DOWNLOAD_STATE_COMPLETED;
                                set_title(hwnd, &format!("Browse skins - {} {name}", if done { "Downloaded" } else { "Download stopped:" }));
                                if done { s.completed.push(path) } else { s.interrupted.push(path) }
                            }
                        }
                        Ok(())
                    })),
                    &mut t,
                )
            })),
            &mut token,
        )?;
        wv.Navigate(&HSTRING::from(url))?;
    }
    Ok(())
}
