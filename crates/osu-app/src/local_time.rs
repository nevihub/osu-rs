//! The wall clock for the toolbar, screenshots and results. Game time remains audio time.
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LocalTime {
    pub year: i32,
    pub month: u32,
    pub day: u32,
    pub hour: u32,
    pub minute: u32,
    pub second: u32,
}

pub(crate) fn now() -> LocalTime {
    // The toolbar updates every frame. Convert only when the wall-clock second changes.
    thread_local! {
        static LAST: std::cell::Cell<Option<(i64, LocalTime)>> = const { std::cell::Cell::new(None) };
    }
    let secs = match SystemTime::now().duration_since(UNIX_EPOCH) {
        Ok(elapsed) => elapsed.as_secs() as i64,
        Err(before) => -(before.duration().as_secs() as i64) - i64::from(before.duration().subsec_nanos() != 0),
    };
    LAST.with(|last| {
        if let Some((second, time)) = last.get() && second == secs {
            return time;
        }
        let time = at(secs).expect("system clock outside the platform calendar");
        last.set(Some((secs, time)));
        time
    })
}

#[cfg(unix)]
pub(crate) fn at(seconds: i64) -> Option<LocalTime> {
    let epoch = seconds as libc::time_t;
    if i128::from(epoch) != i128::from(seconds) {
        return None;
    }
    let mut local = std::mem::MaybeUninit::<libc::tm>::uninit();
    // SAFETY: localtime_r fills the caller's own buffer on success. It uses the
    // zone offset that applied at this instant, including daylight saving time.
    let t = unsafe { libc::localtime_r(&epoch, local.as_mut_ptr()).as_ref()? };
    Some(LocalTime {
        year: t.tm_year.checked_add(1900)?,
        month: (t.tm_mon + 1) as u32,
        day: t.tm_mday as u32,
        hour: t.tm_hour as u32,
        minute: t.tm_min as u32,
        second: t.tm_sec as u32,
    })
}

#[cfg(windows)]
pub(crate) fn at(seconds: i64) -> Option<LocalTime> {
    use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
    // FILETIME counts 100 ns ticks since 1601. Reject unrepresentable replay dates.
    let ticks = u64::try_from(seconds.checked_add(11_644_473_600)?).ok()?.checked_mul(10_000_000)?;
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let mut utc = SYSTEMTIME::default();
    let mut t = SYSTEMTIME::default();
    // SAFETY: both output buffers are local and distinct from their inputs. None
    // selects the current machine's time zone with its historical daylight rules.
    unsafe {
        FileTimeToSystemTime(&file, &mut utc).ok()?;
        SystemTimeToTzSpecificLocalTimeEx(None, &utc, &mut t).ok()?;
    }
    Some(LocalTime {
        year: t.wYear.into(), month: t.wMonth.into(), day: t.wDay.into(),
        hour: t.wHour.into(), minute: t.wMinute.into(), second: t.wSecond.into(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn time_of_day_and_calendar_are_populated() {
        let local = now();
        assert!((2000..=9999).contains(&local.year));
        assert!((1..=12).contains(&local.month) && (1..=31).contains(&local.day));
        assert!(local.hour < 24 && local.minute < 60 && local.second <= 60);
        assert_eq!(at(i64::MAX), None);
        assert_eq!(at(i64::MIN), None);
    }
}
