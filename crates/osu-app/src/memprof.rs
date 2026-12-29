//! Heap profiler for finding what holds memory (feature `memprof`, off by default; the normal build has none of this).
//! `OSU_RS_MEMPROF=<seconds>,<file>` writes, from that moment on every 3 s, the live allocations of 4 KiB and more,
//! grouped by call site, biggest first. Smaller allocations are only counted in the live total.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

const MIN: usize = 4 * 1024;
static LIVE: AtomicUsize = AtomicUsize::new(0);
static TABLE: Mutex<Option<HashMap<usize, (usize, Site)>>> = Mutex::new(None);

thread_local! { static BUSY: Cell<bool> = const { Cell::new(false) }; }

// Set by `start` on the thread that called it (the window thread): that thread's allocation calls are counted
// separately in `MAIN_CALLS`, so a dump shows how much the frame path allocated on the window thread in the
// last interval (other threads' calls, and frees, are not counted there).
thread_local! { static IS_MAIN: Cell<bool> = const { Cell::new(false) }; }
static MAIN_CALLS: AtomicUsize = AtomicUsize::new(0);
static MAIN_CALLS_AT_DUMP: AtomicUsize = AtomicUsize::new(0);

fn note_main_alloc() {
    if IS_MAIN.try_with(Cell::get).unwrap_or(false) {
        MAIN_CALLS.fetch_add(1, Ordering::Relaxed);
    }
}

pub struct Prof;

const DEPTH: usize = 20;
type Site = [usize; DEPTH];

// shortcut: no stack capture off Windows (that would need libc/libunwind or a backtrace crate); sites stay
// zero there, so memprof on Linux only totals live memory. Upgrade: a backtrace crate when it is wanted.
#[cfg(not(windows))]
fn site() -> Site {
    [0; DEPTH]
}

#[cfg(windows)]
fn site() -> Site {
    let mut frames = [std::ptr::null_mut::<std::ffi::c_void>(); DEPTH];
    // SAFETY: `frames` holds DEPTH pointers, the count passed in.
    let n = unsafe { windows::Win32::System::Diagnostics::Debug::RtlCaptureStackBackTrace(1, &mut frames, None) } as usize;
    let mut out = [0usize; DEPTH];
    for (o, f) in out.iter_mut().zip(frames.iter()).take(n) {
        *o = *f as usize;
    }
    out
}

#[cfg(not(windows))]
fn symbol(pc: usize) -> String {
    format!("?{pc:#x}")
}

#[cfg(windows)]
fn symbol(pc: usize) -> String {
    use windows::Win32::System::Diagnostics::Debug::{IMAGEHLP_LINE64, SYMBOL_INFO, SymFromAddr, SymGetLineFromAddr64};
    use windows::Win32::System::Threading::GetCurrentProcess;
    const NAME: usize = 300;
    let mut buf = vec![0u8; std::mem::size_of::<SYMBOL_INFO>() + NAME];
    let info = buf.as_mut_ptr() as *mut SYMBOL_INFO;
    // SAFETY: `buf` is big enough for the header and NAME bytes of name, as SymFromAddr is told.
    unsafe {
        (*info).SizeOfStruct = std::mem::size_of::<SYMBOL_INFO>() as u32;
        (*info).MaxNameLen = NAME as u32;
        let mut disp = 0u64;
        let mut name = format!("?{pc:#x}");
        if SymFromAddr(GetCurrentProcess(), pc as u64 - 1, Some(&mut disp), info).is_ok() {
            let n = std::slice::from_raw_parts((*info).Name.as_ptr() as *const u8, (*info).NameLen as usize);
            name = String::from_utf8_lossy(n).into_owned();
        }
        let mut d = 0u32;
        let mut l: IMAGEHLP_LINE64 = std::mem::zeroed();
        l.SizeOfStruct = std::mem::size_of::<IMAGEHLP_LINE64>() as u32;
        if SymGetLineFromAddr64(GetCurrentProcess(), pc as u64 - 1, &mut d, &mut l).is_ok() && !l.FileName.is_null() {
            let f = l.FileName.to_string().unwrap_or_default();
            let short = f.rsplit(['\\', '/']).next().unwrap_or(&f).to_string();
            name = format!("{name} [{short}:{}]", l.LineNumber);
        }
        name
    }
}

fn describe(s: &Site, cache: &mut HashMap<usize, String>) -> String {
    let mut out = String::new();
    let mut n = 0;
    for pc in s.iter().filter(|p| **p != 0) {
        let name = cache.entry(*pc).or_insert_with(|| symbol(*pc));
        let skip = ["memprof", "alloc::", "core::", "std::", "__rust", "<alloc::", "<core::", "<std::", "RtlUserThreadStart", "BaseThreadInitThunk", "__scrt", "mainCRT", "invoke_main", "GlobalAlloc", "raw_vec", "finish_grow", "?0x"]
            .iter()
            .any(|p| name.contains(p));
        if !skip && n < 7 {
            out.push_str(name);
            out.push_str(" < ");
            n += 1;
        }
    }
    out
}

fn record(ptr: *mut u8, size: usize) {
    if size < MIN || ptr.is_null() {
        return;
    }
    let _ = BUSY.try_with(|b| {
        if b.replace(true) {
            return;
        }
        let s = site();
        TABLE.lock().unwrap().get_or_insert_with(HashMap::new).insert(ptr as usize, (size, s));
        b.set(false);
    });
}

fn forget(ptr: *mut u8, size: usize) {
    if size < MIN {
        return;
    }
    let _ = BUSY.try_with(|b| {
        if b.replace(true) {
            return;
        }
        if let Some(t) = TABLE.lock().unwrap().as_mut() {
            t.remove(&(ptr as usize));
        }
        b.set(false);
    });
}

// SAFETY: forwards every call to `System` unchanged; the bookkeeping only reads the pointers and sizes.
unsafe impl GlobalAlloc for Prof {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        // SAFETY: forwards `l`, which the caller upholds valid for `GlobalAlloc::alloc`.
        let p = unsafe { System.alloc(l) };
        LIVE.fetch_add(l.size(), Ordering::Relaxed);
        note_main_alloc();
        record(p, l.size());
        p
    }
    unsafe fn alloc_zeroed(&self, l: Layout) -> *mut u8 {
        // SAFETY: forwards `l`, which the caller upholds valid for `GlobalAlloc::alloc_zeroed`.
        let p = unsafe { System.alloc_zeroed(l) };
        LIVE.fetch_add(l.size(), Ordering::Relaxed);
        note_main_alloc();
        record(p, l.size());
        p
    }
    unsafe fn dealloc(&self, p: *mut u8, l: Layout) {
        forget(p, l.size());
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        // SAFETY: forwards the caller's live block `p` and its layout `l` to the system allocator.
        unsafe { System.dealloc(p, l) }
    }
    unsafe fn realloc(&self, p: *mut u8, l: Layout, new: usize) -> *mut u8 {
        forget(p, l.size());
        // SAFETY: forwards the caller's valid `p`, `l` and `new` to `GlobalAlloc::realloc`.
        let q = unsafe { System.realloc(p, l, new) };
        LIVE.fetch_add(new, Ordering::Relaxed);
        LIVE.fetch_sub(l.size(), Ordering::Relaxed);
        note_main_alloc();
        record(q, new);
        q
    }
}

/// Starts the dump thread when `OSU_RS_MEMPROF` is set.
/// The calling thread (the window thread, from `main`) is the one whose allocation calls [`dump`] counts.
pub fn start() {
    let _ = IS_MAIN.try_with(|b| b.set(true));
    let Ok(v) = std::env::var("OSU_RS_MEMPROF") else { return };
    let (secs, file) = v.split_once(',').unwrap_or((&v, "memprof.txt"));
    let secs: f64 = secs.parse().unwrap_or(10.0);
    let file = file.to_string();
    // A start-up shorter than 3 s (an offscreen run) is sampled every 0.25 s, and the file keeps the snapshot with the most live memory.
    let every = if secs < 3.0 { 0.25 } else { 3.0 };
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        let mut best = 0usize;
        loop {
            let live = LIVE.load(Ordering::Relaxed);
            if every > 3.0 - 1e-9 || live >= best {
                best = live;
                dump(&file);
            }
            std::thread::sleep(std::time::Duration::from_secs_f64(every));
        }
    });
}

pub fn dump(file: &str) {
    let mut by: HashMap<String, (usize, usize)> = HashMap::new();
    let mut big = 0usize;
    BUSY.with(|b| b.set(true));
    init_symbols();
    let mut cache: HashMap<usize, String> = HashMap::new();
    if let Some(t) = TABLE.lock().unwrap().as_ref() {
        for (size, s) in t.values() {
            let e = by.entry(describe(s, &mut cache)).or_default();
            e.0 += size;
            e.1 += 1;
            big += size;
        }
    }
    let mut v: Vec<_> = by.into_iter().collect();
    v.sort_by_key(|(_, (b, _))| std::cmp::Reverse(*b));
    let main_now = MAIN_CALLS.load(Ordering::Relaxed);
    let main_delta = main_now.saturating_sub(MAIN_CALLS_AT_DUMP.swap(main_now, Ordering::Relaxed));
    let mut out = format!(
        "live total {:.1} MB, in allocations >= 4 KiB {:.1} MB\nwindow-thread alloc calls since last dump: {main_delta} (total {main_now})\n",
        LIVE.load(Ordering::Relaxed) as f64 / 1048576.0,
        big as f64 / 1048576.0
    );
    for (s, (b, n)) in v.iter().take(70) {
        out.push_str(&format!("{:8.1} MB  x{n}  {s}\n", *b as f64 / 1048576.0));
    }
    let _ = std::fs::write(file, out);
    BUSY.with(|b| b.set(false));
}

#[cfg(not(windows))]
fn init_symbols() {}

#[cfg(windows)]
fn init_symbols() {
    use windows::Win32::System::Diagnostics::Debug::{SymInitializeW, SymSetOptions};
    use windows::Win32::System::Threading::GetCurrentProcess;
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_string_lossy().into_owned())).unwrap_or_default();
        let path = windows::core::HSTRING::from(dir);
        // SAFETY: plain dbghelp set-up for this process, once.
        unsafe {
            SymSetOptions(0x10 | 0x2);
            let _ = SymInitializeW(GetCurrentProcess(), &path, true);
        }
    });
}
