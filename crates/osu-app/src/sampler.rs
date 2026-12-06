//! A sampling profiler for the frame thread (cargo feature `sample`, off by default, Windows only).
//!
//! `OSU_RS_SAMPLE=<after_s>,<until_s>[,<out file>]` starts a thread that, from `after_s` to `until_s` seconds after
//! the start of the run, stops the thread that called [`start`] about every 100 us, reads its stack (the x64 unwind
//! tables, no allocation while it is stopped), and lets it go. At `until_s` the samples are turned into function names
//! (dbghelp, from the `.pdb` next to the exe) and a text profile is written: self time and inclusive time per
//! function, and the callers of the biggest self-time functions. The cost is one core and a stop of about 15 us per
//! sample on the sampled thread, so use it to see where time goes, not to measure it.
//!
//! This stands in for Tracy: no viewer is needed and the result is a text file a program can read.

use std::collections::HashMap;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::System::Diagnostics::Debug::{
    CONTEXT, GetThreadContext, RtlLookupFunctionEntry, RtlVirtualUnwind, SYMBOL_INFO, SymFromAddr, SymGetLineFromAddr64, IMAGEHLP_LINE64, SymInitializeW, SymSetOptions,
    UNWIND_HISTORY_TABLE,
};
use windows::Win32::System::Threading::{GetCurrentProcess, GetCurrentThreadId, OpenThread, ResumeThread, SuspendThread, THREAD_ALL_ACCESS};

/// Stack frames kept per sample.
const DEPTH: usize = 28;
/// Most samples kept (the buffer is made once, so that nothing allocates while the sampled thread is stopped).
const MAX_SAMPLES: usize = 600_000;
const INTERVAL: Duration = Duration::from_micros(100);

/// Starts the sampler for the calling thread when `OSU_RS_SAMPLE` is set. Call it on the thread to profile.
pub fn start() {
    let Ok(spec) = std::env::var("OSU_RS_SAMPLE") else { return };
    let mut it = spec.split(',');
    let after: f64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(5.0);
    let until: f64 = it.next().and_then(|s| s.trim().parse().ok()).unwrap_or(after + 30.0);
    let out = it.next().map(str::to_string);
    let tid = unsafe { GetCurrentThreadId() };
    let t0 = Instant::now();
    let _ = std::thread::Builder::new().name("sampler".into()).spawn(move || run(tid, t0, after, until, out));
}

fn run(tid: u32, t0: Instant, after: f64, until: f64, out: Option<String>) {
    let Ok(thread) = (unsafe { OpenThread(THREAD_ALL_ACCESS, false, tid) }) else { return };
    std::thread::sleep(Duration::from_secs_f64(after).saturating_sub(t0.elapsed()));
    let mut flat: Vec<u64> = Vec::with_capacity(MAX_SAMPLES * DEPTH);
    let end = t0 + Duration::from_secs_f64(until);
    let mut next = Instant::now();
    let mut stopped = Duration::ZERO;
    while Instant::now() < end && flat.len() < MAX_SAMPLES * DEPTH {
        while Instant::now() < next {
            std::hint::spin_loop();
        }
        next += INTERVAL;
        if next < Instant::now() {
            next = Instant::now() + INTERVAL;
        }
        let s = Instant::now();
        sample(thread, &mut flat);
        stopped += s.elapsed();
    }
    let n = flat.len() / DEPTH;
    let text = report(&flat, n, stopped);
    match out {
        Some(p) => {
            let _ = std::fs::write(p, text);
        }
        None => eprintln!("{text}"),
    }
}

/// Stops the thread, reads up to `DEPTH` return addresses (zero padded) onto `flat`, lets it go.
fn sample(thread: HANDLE, flat: &mut Vec<u64>) {
    unsafe {
        if SuspendThread(thread) == u32::MAX {
            return;
        }
        let mut ctx: CONTEXT = std::mem::zeroed();
        // CONTEXT_AMD64 | CONTROL | INTEGER
        ctx.ContextFlags = windows::Win32::System::Diagnostics::Debug::CONTEXT_FLAGS(0x0010_0003);
        let ok = GetThreadContext(thread, &mut ctx).is_ok();
        let base = flat.len();
        if ok {
            let mut hist: UNWIND_HISTORY_TABLE = std::mem::zeroed();
            for _ in 0..DEPTH {
                let pc = ctx.Rip;
                if pc == 0 {
                    break;
                }
                flat.push(pc);
                let mut image = 0u64;
                let entry = RtlLookupFunctionEntry(pc, &mut image, Some(&mut hist));
                if entry.is_null() {
                    // no unwind data (not expected in code with a frame): the stack cannot be followed safely
                    break;
                }
                let sp = ctx.Rsp;
                let (mut data, mut frame) = (std::ptr::null_mut(), 0u64);
                RtlVirtualUnwind(windows::Win32::System::Diagnostics::Debug::UNW_FLAG_NHANDLER, image, pc, entry, &mut ctx, &mut data, &mut frame, None);
                if ctx.Rsp <= sp || ctx.Rsp - sp > (1 << 20) {
                    break;
                }
            }
        }
        // `flat` never grows past its capacity, so this does not allocate
        flat.resize(base + DEPTH, 0);
        ResumeThread(thread);
    }
}

fn report(flat: &[u64], n: usize, stopped: Duration) -> String {
    use std::fmt::Write;
    unsafe {
        let p = GetCurrentProcess();
        // SYMOPT_LOAD_LINES | SYMOPT_UNDNAME
        SymSetOptions(0x10 | 0x2);
        let dir = std::env::current_exe().ok().and_then(|e| e.parent().map(|d| d.to_string_lossy().into_owned())).unwrap_or_default();
        let path = windows::core::HSTRING::from(dir);
        if let Err(e) = SymInitializeW(p, &path, true) {
            eprintln!("sampler: SymInitialize failed: {e}");
        }
    }
    // every distinct address once, then the samples as lists of symbol numbers
    let mut by_pc: HashMap<u64, u32> = HashMap::new();
    let mut by_name: HashMap<String, u32> = HashMap::new();
    let mut names: Vec<String> = Vec::new();
    let mut stacks: Vec<Vec<u32>> = Vec::with_capacity(n);
    for s in flat.chunks(DEPTH).take(n) {
        let mut st = Vec::with_capacity(DEPTH);
        for &pc in s.iter().take_while(|&&a| a != 0) {
            let id = *by_pc.entry(pc).or_insert_with(|| {
                let name = symbol(pc);
                *by_name.entry(name.clone()).or_insert_with(|| {
                    names.push(name);
                    names.len() as u32 - 1
                })
            });
            st.push(id);
        }
        stacks.push(st);
    }
    // the source line of the place the thread was at (an inlined call counts at its own line)
    let mut lines: HashMap<String, usize> = HashMap::new();
    let mut line_of: HashMap<u64, String> = HashMap::new();
    for s in flat.chunks(DEPTH).take(n) {
        let Some(&pc) = s.first().filter(|&&a| a != 0) else { continue };
        let l = line_of.entry(pc).or_insert_with(|| line(pc)).clone();
        *lines.entry(l).or_default() += 1;
    }
    let mut self_n: HashMap<u32, usize> = HashMap::new();
    let mut incl_n: HashMap<u32, usize> = HashMap::new();
    let mut callers: HashMap<u32, HashMap<u32, usize>> = HashMap::new();
    for st in &stacks {
        let Some(&top) = st.first() else { continue };
        *self_n.entry(top).or_default() += 1;
        let mut seen: Vec<u32> = Vec::new();
        for &f in st {
            if !seen.contains(&f) {
                seen.push(f);
                *incl_n.entry(f).or_default() += 1;
            }
        }
        if let Some(&c) = st.get(1) {
            *callers.entry(top).or_default().entry(c).or_default() += 1;
        }
    }
    let pct = |c: usize| 100.0 * c as f64 / n.max(1) as f64;
    let nm = |i: u32| names[i as usize].as_str();
    let mut out = String::new();
    let _ = writeln!(out, "samples {n}, sampled thread stopped {:.1} ms in total ({:.1} us per sample)", stopped.as_secs_f64() * 1e3, stopped.as_secs_f64() * 1e6 / n.max(1) as f64);
    let mut v: Vec<_> = self_n.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    let _ = writeln!(out, "
SELF time (the function the thread was in)");
    for (k, c) in v.iter().take(45) {
        let _ = writeln!(out, "{:6.2}%  {}", pct(**c), nm(**k));
        let mut cs: Vec<_> = callers[*k].iter().collect();
        cs.sort_by(|a, b| b.1.cmp(a.1));
        for (ck, cc) in cs.iter().take(2) {
            let _ = writeln!(out, "          <- {:5.2}%  {}", pct(**cc), nm(**ck));
        }
    }
    let mut v: Vec<_> = lines.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    let _ = writeln!(out, "
SELF time by source line");
    for (k, c) in v.iter().take(80) {
        let _ = writeln!(out, "{:6.2}%  {k}", pct(**c));
    }
    // `OSU_RS_SAMPLE_ROOTS=a,b`: for each name, where the time of the samples inside that function went (its direct callees)
    if let Ok(roots) = std::env::var("OSU_RS_SAMPLE_ROOTS") {
        for root in roots.split(',').filter(|r| !r.is_empty()) {
            let matching: Vec<bool> = names.iter().map(|f| f.contains(root)).collect();
            let mut inside = 0usize;
            let mut by_callee: HashMap<u32, usize> = HashMap::new();
            let mut own = 0usize;
            for st in &stacks {
                let Some(i) = st.iter().position(|&f| matching[f as usize]) else { continue };
                inside += 1;
                if i == 0 {
                    own += 1;
                } else {
                    *by_callee.entry(st[i - 1]).or_default() += 1;
                }
            }
            // who called the outermost match (the frame above the last one that matches)
            let mut by_caller: HashMap<u32, usize> = HashMap::new();
            for st in &stacks {
                let Some(i) = st.iter().rposition(|&f| matching[f as usize]) else { continue };
                if let Some(&c) = st.get(i + 1) {
                    *by_caller.entry(c).or_default() += 1;
                }
            }
            let mut cv: Vec<_> = by_caller.iter().collect();
            cv.sort_by(|a, b| b.1.cmp(a.1));
            let _ = writeln!(out, "
CALLERS of {root}");
            for (k, c) in cv.iter().take(12) {
                let _ = writeln!(out, "  {:6.2}%  {}", pct(**c), nm(**k));
            }
            let _ = writeln!(out, "
INSIDE {root}: {:.2}% of all samples; its direct callees (own code {:.2}%)", pct(inside), pct(own));
            let mut v: Vec<_> = by_callee.iter().collect();
            v.sort_by(|a, b| b.1.cmp(a.1));
            for (k, c) in v.iter().take(25) {
                let _ = writeln!(out, "  {:6.2}%  {}", pct(**c), nm(**k));
            }
        }
    }
    let mut v: Vec<_> = incl_n.iter().collect();
    v.sort_by(|a, b| b.1.cmp(a.1));
    let _ = writeln!(out, "
INCLUSIVE time (the function or something it called)");
    for (k, c) in v.iter().take(120) {
        let _ = writeln!(out, "{:6.2}%  {}", pct(**c), nm(**k));
    }
    out
}

fn symbol(pc: u64) -> String {
    const NAME: usize = 400;
    let mut buf = vec![0u8; std::mem::size_of::<SYMBOL_INFO>() + NAME];
    let info = buf.as_mut_ptr() as *mut SYMBOL_INFO;
    unsafe {
        (*info).SizeOfStruct = std::mem::size_of::<SYMBOL_INFO>() as u32;
        (*info).MaxNameLen = NAME as u32;
        // a return address is one past the call: look at the call itself
        let mut disp = 0u64;
        if SymFromAddr(GetCurrentProcess(), pc, Some(&mut disp), info).is_ok() {
            let name = std::slice::from_raw_parts((*info).Name.as_ptr() as *const u8, (*info).NameLen as usize);
            return String::from_utf8_lossy(name).into_owned();
        }
    }
    format!("?{pc:#x}")
}

fn line(pc: u64) -> String {
    unsafe {
        let mut disp = 0u32;
        let mut l: IMAGEHLP_LINE64 = std::mem::zeroed();
        l.SizeOfStruct = std::mem::size_of::<IMAGEHLP_LINE64>() as u32;
        if SymGetLineFromAddr64(GetCurrentProcess(), pc, &mut disp, &mut l).is_ok() && !l.FileName.is_null() {
            let f = l.FileName.to_string().unwrap_or_default();
            let short = f.rsplit(['\\', '/']).next().unwrap_or(&f).to_string();
            return format!("{short}:{} ({})", l.LineNumber, symbol(pc));
        }
    }
    symbol(pc)
}
