//! Native process and machine counters sampled by the diagnostics thread.
use super::Mem;
use std::ffi::CStr;

fn sysctl_bytes(name: &CStr) -> Option<Vec<u8>> {
    let mut len: libc::size_t = 0;
    // SAFETY: `name` is a Nul-terminated string alive for the call; with a null `oldp`, `sysctlbyname` only reports the size in `len`.
    if unsafe { libc::sysctlbyname(name.as_ptr(), std::ptr::null_mut(), &mut len, std::ptr::null_mut(), 0) } != 0 || len == 0 {
        return None;
    }
    let mut buf = vec![0u8; len];
    let mut got = len;
    // SAFETY: `buf` holds `len` bytes and `got` its size; the kernel writes at most that much and stores the count in `got`
    // (failing with ENOMEM instead of overflowing if the value grew since the size query).
    if unsafe { libc::sysctlbyname(name.as_ptr(), buf.as_mut_ptr().cast::<libc::c_void>(), &mut got, std::ptr::null_mut(), 0) } != 0 {
        return None;
    }
    buf.truncate(got);
    Some(buf)
}

fn sysctl_string(name: &CStr) -> Option<String> {
    let bytes = sysctl_bytes(name)?;
    Some(String::from_utf8_lossy(&bytes).trim_matches('\0').trim().to_string())
}

pub(super) fn os_version() -> String {
    let product = sysctl_string(c"kern.osproductversion").unwrap_or_default();
    let build = sysctl_string(c"kern.osversion").unwrap_or_default();
    match (product.is_empty(), build.is_empty()) {
        (false, false) => format!("macOS {product} (build {build})"),
        (false, true) => format!("macOS {product}"),
        _ => sysctl_string(c"kern.osrelease").map_or_else(|| "macOS".to_string(), |r| format!("macOS (Darwin {r})")),
    }
}

pub(super) fn cpu_name() -> String {
    sysctl_string(c"machdep.cpu.brand_string").unwrap_or_default()
}

pub(super) fn total_ram_mb() -> u64 {
    // `hw.memsize` is the physical memory size in bytes (int64_t).
    sysctl_bytes(c"hw.memsize").and_then(|b| <[u8; 8]>::try_from(b.as_slice()).ok()).map_or(0, |b| u64::from_ne_bytes(b) / (1024 * 1024))
}

fn usage() -> Option<libc::rusage_info_v2> {
    let mut info = std::mem::MaybeUninit::<libc::rusage_info_v2>::zeroed();
    // SAFETY: sys/resource.h defines this output as the address of a struct for the selected
    // flavor, even though libproc.h spells the argument rusage_info_t *. libc supplies its C layout.
    let result = unsafe { libc::proc_pid_rusage(libc::getpid(), libc::RUSAGE_INFO_V2, info.as_mut_ptr().cast()) };
    // SAFETY: only read after a successful call. The record contains integers and a UUID byte array.
    (result == 0).then(|| unsafe { info.assume_init() })
}

pub fn mem_now() -> Option<Mem> {
    let info = usage()?;
    Some(Mem { working_set: info.ri_resident_size, footprint: info.ri_phys_footprint })
}

pub fn io_read_bytes() -> Option<u64> {
    Some(usage()?.ri_diskio_bytesread)
}

/// CPU time (user plus system) this process has used, in ms, from `getrusage(RUSAGE_SELF)`.
pub fn process_cpu_ms() -> Option<f64> {
    // SAFETY: a zeroed `rusage` is valid: every field is a plain integer/`timeval`.
    let mut usage: libc::rusage = unsafe { std::mem::zeroed() };
    // SAFETY: `usage` is the one out-value and is read only after success.
    if unsafe { libc::getrusage(libc::RUSAGE_SELF, &mut usage) } != 0 {
        return None;
    }
    let us = |t: libc::timeval| t.tv_sec as f64 * 1_000_000.0 + t.tv_usec as f64;
    Some((us(usage.ru_utime) + us(usage.ru_stime)) / 1000.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn machine_facts_are_populated_and_process_cpu_is_monotonic() {
        let before = process_cpu_ms().unwrap();
        assert!(before.is_finite() && before >= 0.0);
        assert!(os_version().starts_with("macOS "));
        assert!(!cpu_name().is_empty());
        assert!(total_ram_mb() >= 1024);
        assert!(io_read_bytes().is_some());
        assert!(process_cpu_ms().unwrap() >= before);
    }
}
