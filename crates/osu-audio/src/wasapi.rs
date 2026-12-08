//! Direct Windows WASAPI output backend (`IAudioClient3` low-latency shared,
//! plain `IAudioClient` shared, and opt-in exclusive event-driven mode).
//!
//! All `unsafe` Win32/COM/MMCSS calls in `osu-audio` are isolated to this module.
//! Every `unsafe` block carries a `// SAFETY:` justification.
//!
//! Real-time invariants on the render thread once the loop begins:
//! - Zero heap allocations or deallocations.
//! - Zero mutex locks (the error slot is written at most once after exiting the loop).
//! - Blocks only on `WaitForMultipleObjects` for the WASAPI event, stop event,
//!   or device-loss notification event.

use std::ffi::c_void;
use std::mem::{align_of, size_of};
use std::ptr;
use std::slice;
use std::sync::atomic::{AtomicU8, AtomicU32, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::{self, JoinHandle};
use std::time::Duration;

use windows::Win32::Devices::Properties::DEVPKEY_Device_FriendlyName;
use windows::Win32::Foundation::{
    CloseHandle, E_NOINTERFACE, FALSE, HANDLE, PROPERTYKEY, RPC_E_CHANGED_MODE, S_FALSE, S_OK,
    WAIT_OBJECT_0, WAIT_TIMEOUT,
};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_E_BUFFER_OPERATION_PENDING,
    AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_E_ENDPOINT_CREATE_FAILED, AUDCLNT_E_ENGINE_PERIODICITY_LOCKED,
    AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_RESOURCES_INVALIDATED,
    AUDCLNT_E_SERVICE_NOT_RUNNING, AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_SHAREMODE_SHARED,
    AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMOPTIONS, AUDCLNT_STREAMOPTIONS_NONE, AUDCLNT_STREAMOPTIONS_RAW, AudioCategory_GameEffects,
    AudioClientProperties, DEVICE_STATE, DEVICE_STATE_ACTIVE, EDataFlow, ERole, IAudioClient,
    IAudioClient2, IAudioClient3, IAudioClock, IAudioRenderClient, IMMDevice,
    IMMDeviceEnumerator, IMMNotificationClient, IMMNotificationClient_Impl, MMDeviceEnumerator,
    WAVEFORMATEX, WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{
    KSDATAFORMAT_SUBTYPE_PCM, WAVE_FORMAT_EXTENSIBLE,
};
use windows::Win32::Media::Multimedia::{
    KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT,
};
use windows::Win32::System::Com::StructuredStorage::{
    PropVariantClear, PropVariantToStringAlloc,
};
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, STGM_READ,
};
use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW,
    GetCurrentThread, SetEvent, SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL,
    WaitForMultipleObjects,
};
use windows::core::{HRESULT, Interface, PCWSTR, PWSTR, implement, w};

use crate::backend::{OpenedDeviceInfo, StreamErrorSlot};
use crate::mixer::Mixer;
use crate::{AudioConfig, AudioError, OutputPath, StreamError};

/// Plain 16/24/32-bit PCM wave format tag (`WAVE_FORMAT_PCM` in `<mmreg.h>`).
const WAVE_FORMAT_PCM_TAG: u16 = 1;
/// Win32 `ERROR_NOT_FOUND` wrapped as an HRESULT (`HRESULT_FROM_WIN32(1168)`).
const HRESULT_NOT_FOUND: HRESULT = HRESULT(0x8007_0490_u32 as i32);
/// Wait timeout on the WASAPI render event before declaring the device stalled.
const EVENT_WAIT_TIMEOUT_MS: u32 = 2000;
/// Speaker channel masks from `<ksmedia.h>`.
const SPEAKER_FRONT_CENTER: u32 = 0x4;
const SPEAKER_STEREO: u32 = 0x3;

/// Atomic loss-reason tags written by `IMMNotificationClient` on a Windows worker thread.
const LOSS_NONE: u8 = 0;
const LOSS_DEVICE_LOST: u8 = 1;
const LOSS_DEFAULT_CHANGED: u8 = 2;

/// Wake-ups after `Start` that are not judged: the first ones find the pre-roll and the first writes in flight.
const FILL_WARMUP_WAKEUPS: u32 = 8;

/// How full the shared-mode endpoint buffer is kept.
///
/// In event-driven shared mode the audio engine takes one `period` of frames from the endpoint buffer per tick and
/// signals the event. The sound written at a wake-up reaches the engine after everything already queued, so each
/// queued frame is delay. Filling the whole buffer at every wake-up (the old behaviour) keeps `buffer - period`
/// frames queued for nothing; this keeps `margin` frames beyond the one period the next tick takes.
///
/// How late a wake-up may be before a tick finds too little: one period when `margin < period` (the next tick
/// takes the period just queued, so the write must come before the tick after), two when the margin is a period
/// or more, as it is with the old full buffer. A margin between those adds nothing, so there is one step: a
/// wake-up that finds fewer than `margin` frames left (the engine took more than one period since the last write:
/// a wake-up was a period late, the buffer ran or nearly ran dry) switches to the old full buffer for good.
/// The worst case is the old behaviour.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SharedFill {
    period: u32,
    buffer: u32,
    margin: u32,
    wakeups: u32,
}

impl SharedFill {
    /// `period` and `buffer` in frames. The first margin is a quarter period (at least 16 frames; no more than the
    /// buffer has room for).
    pub(crate) fn new(period: u32, buffer: u32) -> Self {
        let period = period.max(1);
        let buffer = buffer.max(period);
        let margin = (period / 4).max(16).min(buffer - period);
        Self { period, buffer, margin, wakeups: 0 }
    }

    /// The old behaviour: queue the whole buffer (for the on-device comparison test).
    #[cfg(test)]
    pub(crate) fn full(period: u32, buffer: u32) -> Self {
        let mut f = Self::new(period, buffer);
        f.margin = f.max_margin();
        f
    }

    fn max_margin(&self) -> u32 {
        self.buffer - self.period
    }

    /// Frames that should be queued once a wake-up has written.
    pub(crate) fn target(&self) -> u32 {
        self.period + self.margin
    }

    pub(crate) fn wakeups(&self) -> u32 {
        self.wakeups
    }

    pub(crate) fn margin(&self) -> u32 {
        self.margin
    }

    /// A wake-up that found `padding` frames queued. Returns how many frames to write and whether the margin
    /// just grew (the delay changes by the growth, so the clock's latency estimate has to be taken again).
    pub(crate) fn on_wake(&mut self, padding: u32) -> (u32, bool) {
        self.wakeups = self.wakeups.saturating_add(1);
        let mut grew = false;
        if self.wakeups > FILL_WARMUP_WAKEUPS && padding < self.margin && self.margin < self.max_margin() {
            self.margin = self.max_margin();
            grew = true;
        }
        let frames = self.target().saturating_sub(padding).min(self.buffer.saturating_sub(padding));
        (frames, grew)
    }
}

/// What the shared-mode render loop saw, for the tests that run on a real device.
pub(crate) struct FillDiag {
    pub wakeups: AtomicU32,
    pub min_padding: AtomicU32,
    pub max_padding: AtomicU32,
    pub margin_grows: AtomicU32,
    pub margin: AtomicU32,
}

/// Test switch: fill the whole buffer like before (set before opening the stream).
#[cfg(test)]
pub(crate) static TEST_FULL_FILL: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// `GetStreamLatency` of the stream opened last, microseconds (`u32::MAX`: none yet), for the latency read-out.
pub(crate) static STREAM_LATENCY_US: AtomicU32 = AtomicU32::new(u32::MAX);

pub(crate) static FILL_DIAG: FillDiag = FillDiag {
    wakeups: AtomicU32::new(0),
    min_padding: AtomicU32::new(u32::MAX),
    max_padding: AtomicU32::new(0),
    margin_grows: AtomicU32::new(0),
    margin: AtomicU32::new(0),
};

/// Which WASAPI mode the caller asked [`open_wasapi`] to open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WasapiRequest {
    /// Default on Windows: try `IAudioClient3` low-latency shared, then plain `IAudioClient` shared.
    AutoShared,
    /// Force plain `IAudioClient` event-driven shared mode (skip `IAudioClient3`).
    PlainShared,
    /// Opt-in exclusive event-driven mode. Never falls back to shared.
    Exclusive,
}

/// Owned handle to a running WASAPI render thread.
pub(crate) struct WasapiStream {
    stop_event: Arc<OwnedHandle>,
    thread: Option<JoinHandle<()>>,
}

impl Drop for WasapiStream {
    fn drop(&mut self) {
        self.stop_event.signal();
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

/// RAII wrapper around a Win32 event `HANDLE`.
struct OwnedHandle(HANDLE);

// SAFETY: Win32 event `HANDLE`s are kernel synchronization objects designed to be
// signaled (`SetEvent`) and waited on (`WaitForMultipleObjects`) across threads.
unsafe impl Send for OwnedHandle {}
// SAFETY: Concurrent `SetEvent` / `WaitForMultipleObjects` on a valid Win32 event
// handle is thread-safe; `CloseHandle` only runs once in `Drop` after all waiters exit.
unsafe impl Sync for OwnedHandle {}

impl OwnedHandle {
    fn create(manual_reset: bool) -> Result<Self, String> {
        // SAFETY: `CreateEventW` with null security attributes and null name creates
        // an unnamed event owned by this process.
        let h = unsafe { CreateEventW(None, manual_reset, false, None) }
            .map_err(|e| format!("CreateEventW failed: {e}"))?;
        Ok(Self(h))
    }

    fn raw(&self) -> HANDLE {
        self.0
    }

    fn signal(&self) {
        // SAFETY: `self.0` is a valid, open Win32 event handle until `Drop`.
        let _ = unsafe { SetEvent(self.0) };
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        if !self.0.is_invalid() {
            // SAFETY: `self.0` is owned exclusively by this `OwnedHandle` and closed once.
            let _ = unsafe { CloseHandle(self.0) };
        }
    }
}

/// RAII guard for COM initialization on the WASAPI audio thread.
struct ComGuard {
    initialized: bool,
}

impl ComGuard {
    fn init_mta() -> Result<Self, String> {
        // SAFETY: Initializes COM on the current (newly spawned) worker thread as MTA.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { initialized: true })
        } else {
            Err(format!("CoInitializeEx(COINIT_MULTITHREADED) failed: {hr:?}"))
        }
    }

    fn ensure_initialized() -> Result<Self, String> {
        // SAFETY: Initializes COM as MTA if not already initialized on this thread.
        let hr = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if hr == S_OK || hr == S_FALSE {
            Ok(Self { initialized: true })
        } else if hr == RPC_E_CHANGED_MODE {
            Ok(Self { initialized: false })
        } else {
            Err(format!("CoInitializeEx(COINIT_MULTITHREADED) failed: {hr:?}"))
        }
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        if self.initialized {
            // SAFETY: Matches the successful `CoInitializeEx` call on this same thread.
            unsafe { CoUninitialize() };
        }
    }
}

/// RAII guard for a `CoTaskMemAlloc`-allocated buffer (such as `GetMixFormat` or `GetId`).
struct CoTaskMemPtr<T>(*mut T);

impl<T> Drop for CoTaskMemPtr<T> {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: `self.0` was allocated by COM (`CoTaskMemAlloc`) and is freed once here.
            unsafe { CoTaskMemFree(Some(self.0 as *const c_void)) };
        }
    }
}

/// RAII guard for MMCSS ("Pro Audio") thread registration.
struct MmcssGuard {
    handle: Option<HANDLE>,
}

impl MmcssGuard {
    fn enter_pro_audio() -> Self {
        let mut task_index: u32 = 0;
        // SAFETY: `w!("Pro Audio")` is a valid null-terminated UTF-16 string and
        // `task_index` is a valid mutable `u32` out-parameter.
        match unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) } {
            Ok(h) if !h.is_invalid() => Self { handle: Some(h) },
            _ => {
                // Fallback if MMCSS is unavailable or quota-limited: elevate thread priority directly.
                // SAFETY: `GetCurrentThread` returns a valid pseudo-handle for this thread.
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
                }
                Self { handle: None }
            }
        }
    }
}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        if let Some(h) = self.handle.take() {
            // SAFETY: `h` was returned by `AvSetMmThreadCharacteristicsW` on this thread.
            let _ = unsafe { AvRevertMmThreadCharacteristics(h) };
        }
    }
}

/// Owned representation of a `WAVEFORMATEX` or `WAVEFORMATEXTENSIBLE` descriptor.
#[derive(Clone)]
enum OwnedWaveFormat {
    Plain(WAVEFORMATEX),
    Extensible(WAVEFORMATEXTENSIBLE),
}

impl OwnedWaveFormat {
    fn as_ptr(&self) -> *const WAVEFORMATEX {
        match self {
            Self::Plain(wfx) => ptr::from_ref(wfx),
            // `Format` is the first field of `#[repr(C)] WAVEFORMATEXTENSIBLE`.
            Self::Extensible(wfxe) => ptr::from_ref(&wfxe.Format),
        }
    }

    fn sample_rate(&self) -> u32 {
        match self {
            Self::Plain(wfx) => wfx.nSamplesPerSec,
            Self::Extensible(wfxe) => wfxe.Format.nSamplesPerSec,
        }
    }

    fn channels(&self) -> u16 {
        match self {
            Self::Plain(wfx) => wfx.nChannels,
            Self::Extensible(wfxe) => wfxe.Format.nChannels,
        }
    }

    fn describe(&self) -> String {
        let (rate, ch, bits, valid, kind) = match self {
            Self::Plain(wfx) => {
                let tag = wfx.wFormatTag;
                let k = match u32::from(tag) {
                    1 => "PCM",
                    WAVE_FORMAT_IEEE_FLOAT => "IEEE_FLOAT",
                    _ => "OTHER",
                };
                (
                    wfx.nSamplesPerSec,
                    wfx.nChannels,
                    wfx.wBitsPerSample,
                    wfx.wBitsPerSample,
                    k,
                )
            }
            Self::Extensible(wfxe) => {
                // SAFETY: `Samples.wValidBitsPerSample` is valid for PCM/float extensible formats.
                let valid = unsafe { wfxe.Samples.wValidBitsPerSample };
                let sub = wfxe.SubFormat;
                let k = if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
                    "EXT_FLOAT"
                } else if sub == KSDATAFORMAT_SUBTYPE_PCM {
                    "EXT_PCM"
                } else {
                    "EXT_OTHER"
                };
                (
                    wfxe.Format.nSamplesPerSec,
                    wfxe.Format.nChannels,
                    wfxe.Format.wBitsPerSample,
                    valid,
                    k,
                )
            }
        };
        format!("{kind} {valid}/{bits}-bit {rate}Hz {ch}ch")
    }
}

/// Sample encoding written into WASAPI's render buffer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum WasapiSampleFormat {
    F32,
    I16,
    /// 24-bit signed PCM left-justified in the upper 24 bits of a 32-bit integer container.
    I24In32,
    /// Packed 24-bit little-endian signed PCM (3 bytes per sample).
    I24Packed,
    I32,
}

fn parse_wave_format(ptr_fmt: *const WAVEFORMATEX) -> Result<(OwnedWaveFormat, WasapiSampleFormat), String> {
    if ptr_fmt.is_null() {
        return Err("WASAPI returned a null WAVEFORMATEX".into());
    }
    // SAFETY: `ptr_fmt` is a valid non-null `WAVEFORMATEX` returned by `GetMixFormat`.
    let base = unsafe { ptr::read_unaligned(ptr_fmt) };
    let tag = base.wFormatTag;
    let bits = base.wBitsPerSample;

    if u32::from(tag) == WAVE_FORMAT_EXTENSIBLE {
        let cb_size = base.cbSize;
        if usize::from(cb_size) < size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>() {
            return Err(format!("WAVEFORMATEXTENSIBLE cbSize too small: {cb_size}"));
        }
        // SAFETY: `wFormatTag == WAVE_FORMAT_EXTENSIBLE` and `cbSize >= 22`, so the
        // allocation covers a full `WAVEFORMATEXTENSIBLE`.
        let ext = unsafe { ptr::read_unaligned(ptr_fmt.cast::<WAVEFORMATEXTENSIBLE>()) };
        // SAFETY: For PCM/IEEE float extensible formats, the union holds `wValidBitsPerSample`.
        let valid_bits = unsafe { ext.Samples.wValidBitsPerSample };
        let sub = ext.SubFormat;

        let fmt = if sub == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT && bits == 32 {
            WasapiSampleFormat::F32
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 16 {
            WasapiSampleFormat::I16
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 && valid_bits == 24 {
            WasapiSampleFormat::I24In32
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 32 {
            WasapiSampleFormat::I32
        } else if sub == KSDATAFORMAT_SUBTYPE_PCM && bits == 24 {
            WasapiSampleFormat::I24Packed
        } else {
            return Err(format!(
                "unsupported WAVEFORMATEXTENSIBLE subformat {sub:?} ({valid_bits}/{bits}-bit)"
            ));
        };
        Ok((OwnedWaveFormat::Extensible(ext), fmt))
    } else if u32::from(tag) == WAVE_FORMAT_IEEE_FLOAT && bits == 32 {
        Ok((OwnedWaveFormat::Plain(base), WasapiSampleFormat::F32))
    } else if tag == WAVE_FORMAT_PCM_TAG && bits == 16 {
        Ok((OwnedWaveFormat::Plain(base), WasapiSampleFormat::I16))
    } else if tag == WAVE_FORMAT_PCM_TAG && bits == 24 {
        Ok((OwnedWaveFormat::Plain(base), WasapiSampleFormat::I24Packed))
    } else if tag == WAVE_FORMAT_PCM_TAG && bits == 32 {
        Ok((OwnedWaveFormat::Plain(base), WasapiSampleFormat::I32))
    } else {
        Err(format!(
            "unsupported WAVEFORMATEX format tag {tag} ({bits}-bit)"
        ))
    }
}

fn default_channel_mask(channels: u16, fallback: Option<u32>) -> u32 {
    if let Some(mask) = fallback
        && mask != 0
    {
        return mask;
    }
    match channels {
        1 => SPEAKER_FRONT_CENTER,
        2 => SPEAKER_STEREO,
        n => (1u32.checked_shl(u32::from(n)).unwrap_or(0)).wrapping_sub(1),
    }
}

fn make_pcm_plain(sample_rate: u32, channels: u16, bits: u16) -> OwnedWaveFormat {
    let block_align = channels * (bits / 8);
    let avg_bytes = sample_rate * u32::from(block_align);
    OwnedWaveFormat::Plain(WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM_TAG,
        nChannels: channels,
        nSamplesPerSec: sample_rate,
        nAvgBytesPerSec: avg_bytes,
        nBlockAlign: block_align,
        wBitsPerSample: bits,
        cbSize: 0,
    })
}

fn make_pcm_extensible(
    sample_rate: u32,
    channels: u16,
    container_bits: u16,
    valid_bits: u16,
    channel_mask: u32,
) -> OwnedWaveFormat {
    let block_align = channels * (container_bits / 8);
    let avg_bytes = sample_rate * u32::from(block_align);
    let cb_size = (size_of::<WAVEFORMATEXTENSIBLE>() - size_of::<WAVEFORMATEX>()) as u16;
    OwnedWaveFormat::Extensible(WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: channels,
            nSamplesPerSec: sample_rate,
            nAvgBytesPerSec: avg_bytes,
            nBlockAlign: block_align,
            wBitsPerSample: container_bits,
            cbSize: cb_size,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 {
            wValidBitsPerSample: valid_bits,
        },
        dwChannelMask: channel_mask,
        SubFormat: KSDATAFORMAT_SUBTYPE_PCM,
    })
}

/// Converts frames at `sample_rate` to WASAPI 100-nanosecond `REFERENCE_TIME` units.
fn frames_to_hns(frames: u32, sample_rate: u32) -> i64 {
    ((f64::from(frames) * 10_000_000.0 / f64::from(sample_rate.max(1))) + 0.5) as i64
}

/// Enumerates active WASAPI render endpoints keyed by unique endpoint ID.
pub(crate) fn list_wasapi_output_devices() -> Vec<crate::OutputDevice> {
    let Ok(_com) = ComGuard::ensure_initialized() else {
        return Vec::new();
    };
    // SAFETY: COM is initialized on this thread; creates `MMDeviceEnumerator`.
    let Ok(enumerator): Result<IMMDeviceEnumerator, _> = (unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }) else {
        return Vec::new();
    };
    // SAFETY: Enumerates active render endpoints.
    let Ok(collection) = (unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }) else {
        return Vec::new();
    };
    let count = unsafe { collection.GetCount() }.unwrap_or(0);
    let mut out = Vec::with_capacity(count as usize);
    for i in 0..count {
        if let Ok(dev) = unsafe { collection.Item(i) }
            && let Some(id) = read_device_id(&dev)
            && !out.iter().any(|d: &crate::OutputDevice| d.id == id)
        {
            let name = read_device_name(&dev);
            if !name.is_empty() {
                out.push(crate::OutputDevice { id, name });
            }
        }
    }
    out
}

/// Converts WASAPI 100-nanosecond `REFERENCE_TIME` units to whole frames at `sample_rate`.
fn hns_to_frames(hns: i64, sample_rate: u32) -> u32 {
    ((hns.max(0) as f64 / 10_000_000.0) * f64::from(sample_rate.max(1))).round() as u32
}

/// Reads the device's friendly name (e.g. `"Speakers (Realtek High Definition Audio)"`).
fn read_device_name(device: &IMMDevice) -> String {
    // SAFETY: `OpenPropertyStore` with `STGM_READ` opens the endpoint's read-only store.
    let Ok(store) = (unsafe { device.OpenPropertyStore(STGM_READ) }) else {
        return "WASAPI Default Output".to_string();
    };
    let key = PROPERTYKEY {
        fmtid: DEVPKEY_Device_FriendlyName.fmtid,
        pid: DEVPKEY_Device_FriendlyName.pid,
    };
    // SAFETY: `key` is a valid `PROPERTYKEY` and `GetValue` initializes the returned `PROPVARIANT`.
    let Ok(mut prop) = (unsafe { store.GetValue(&key) }) else {
        return "WASAPI Default Output".to_string();
    };
    // SAFETY: `prop` is a valid `PROPVARIANT`; `PropVariantToStringAlloc` allocates a
    // `CoTaskMem` UTF-16 string if convertible.
    let name = match unsafe { PropVariantToStringAlloc(&prop) } {
        Ok(pwstr) => {
            let _guard = CoTaskMemPtr(pwstr.0);
            // SAFETY: `pwstr` is a valid null-terminated UTF-16 string returned by `PropVariantToStringAlloc`.
            unsafe { pwstr.to_string() }.unwrap_or_else(|_| "WASAPI Default Output".to_string())
        }
        Err(_) => "WASAPI Default Output".to_string(),
    };
    // SAFETY: `prop` was initialized by `GetValue` and must be cleared once.
    let _ = unsafe { PropVariantClear(&mut prop) };
    name
}

/// Reads the endpoint's unique MMDevice ID string.
fn read_device_id(device: &IMMDevice) -> Option<String> {
    // SAFETY: `IMMDevice::GetId` returns a `CoTaskMem`-allocated UTF-16 string.
    let pwstr: PWSTR = unsafe { device.GetId() }.ok()?;
    let _guard = CoTaskMemPtr(pwstr.0);
    // SAFETY: `pwstr` is a valid null-terminated UTF-16 string returned by `GetId`.
    unsafe { pwstr.to_string() }.ok()
}

/// Formats a Windows error with human-readable WASAPI context.
fn describe_hresult(err: &windows::core::Error) -> String {
    let hr = err.code();
    let label = if hr == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED {
        "exclusive mode is disabled for this device in Windows Sound settings (AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED)"
    } else if hr == AUDCLNT_E_DEVICE_IN_USE {
        "device is already in exclusive use by another application (AUDCLNT_E_DEVICE_IN_USE)"
    } else if hr == AUDCLNT_E_DEVICE_INVALIDATED {
        "audio device was disconnected or invalidated (AUDCLNT_E_DEVICE_INVALIDATED)"
    } else if hr == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
        "buffer size not aligned to hardware requirements (AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED)"
    } else if hr == AUDCLNT_E_ENGINE_PERIODICITY_LOCKED {
        "shared engine period is locked by another stream (AUDCLNT_E_ENGINE_PERIODICITY_LOCKED)"
    } else if hr == E_NOINTERFACE {
        "interface not supported on this Windows version/driver (E_NOINTERFACE)"
    } else {
        return format!("{err} (0x{:08X})", hr.0 as u32);
    };
    format!("{label} [0x{:08X}]", hr.0 as u32)
}

fn is_device_lost_hresult(hr: HRESULT) -> bool {
    hr == AUDCLNT_E_DEVICE_INVALIDATED
        || hr == AUDCLNT_E_ENDPOINT_CREATE_FAILED
        || hr == AUDCLNT_E_SERVICE_NOT_RUNNING
        || hr == AUDCLNT_E_RESOURCES_INVALIDATED
        || hr == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED
}

/// `IMMNotificationClient` implementation that wakes the render thread on device
/// removal, disable, or default-device change using only lock-free atomics + `SetEvent`.
#[implement(IMMNotificationClient)]
struct DeviceLossNotifier {
    opened_device_id: String,
    loss_kind: Arc<AtomicU8>,
    event: Arc<OwnedHandle>,
}

impl DeviceLossNotifier {
    fn matches_opened(&self, pwstr: &PCWSTR) -> bool {
        if pwstr.is_null() {
            return false;
        }
        // SAFETY: MMDevApi passes a valid null-terminated UTF-16 device ID pointer.
        unsafe { pwstr.to_string() }
            .map(|id| id.eq_ignore_ascii_case(&self.opened_device_id))
            .unwrap_or(false)
    }

    fn trigger(&self, kind: u8) {
        let _ = self
            .loss_kind
            .compare_exchange(LOSS_NONE, kind, Ordering::AcqRel, Ordering::Acquire);
        self.event.signal();
    }
}

impl IMMNotificationClient_Impl for DeviceLossNotifier_Impl {
    fn OnDeviceStateChanged(
        &self,
        pwstrdeviceid: &PCWSTR,
        dwnewstate: DEVICE_STATE,
    ) -> windows::core::Result<()> {
        if dwnewstate != DEVICE_STATE_ACTIVE && self.matches_opened(pwstrdeviceid) {
            self.trigger(LOSS_DEVICE_LOST);
        }
        Ok(())
    }

    fn OnDeviceAdded(&self, _pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn OnDeviceRemoved(&self, pwstrdeviceid: &PCWSTR) -> windows::core::Result<()> {
        if self.matches_opened(pwstrdeviceid) {
            self.trigger(LOSS_DEVICE_LOST);
        }
        Ok(())
    }

    fn OnDefaultDeviceChanged(
        &self,
        flow: EDataFlow,
        role: ERole,
        pwstrdefaultdeviceid: &PCWSTR,
    ) -> windows::core::Result<()> {
        if flow == eRender && role == eConsole {
            if pwstrdefaultdeviceid.is_null() {
                self.trigger(LOSS_DEVICE_LOST);
            } else if !self.matches_opened(pwstrdefaultdeviceid) {
                self.trigger(LOSS_DEFAULT_CHANGED);
            }
        }
        Ok(())
    }

    fn OnPropertyValueChanged(
        &self,
        _pwstrdeviceid: &PCWSTR,
        _key: &PROPERTYKEY,
    ) -> windows::core::Result<()> {
        Ok(())
    }
}

/// RAII guard that unregisters `IMMNotificationClient` before the event handle drops.
struct NotificationGuard {
    enumerator: IMMDeviceEnumerator,
    client: IMMNotificationClient,
}

impl Drop for NotificationGuard {
    fn drop(&mut self) {
        // SAFETY: `UnregisterEndpointNotificationCallback` is synchronous and waits
        // for any in-flight callback to finish before returning.
        let _ = unsafe {
            self.enumerator
                .UnregisterEndpointNotificationCallback(&self.client)
        };
    }
}

struct InitializedClient {
    audio_client: IAudioClient,
    path: OutputPath,
    sample_format: WasapiSampleFormat,
    sample_rate: u32,
    channels: u16,
    period_frames: u32,
    buffer_frames: u32,
    exclusive: bool,
    /// Opened with `AUDCLNT_STREAMOPTIONS_RAW`.
    raw: bool,
    fallback_reason: Option<String>,
}

/// Attempts `IAudioClient3::InitializeSharedAudioStream` at the smallest allowed engine period. With `raw` the
/// stream asks for `AUDCLNT_STREAMOPTIONS_RAW` first (no Windows audio effects or enhancements on the way out)
/// and falls back to the normal stream when the driver or endpoint does not take it.
fn try_open_shared_low_latency(
    device: &IMMDevice,
    requested_frames: Option<u32>,
    raw: bool,
) -> Result<InitializedClient, String> {
    if raw {
        // A failed raw attempt leaves no stream behind: the normal one is opened on a fresh client.
        if let Ok(mut c) = open_shared_low_latency(device, requested_frames, AUDCLNT_STREAMOPTIONS_RAW) {
            c.raw = true;
            return Ok(c);
        }
    }
    open_shared_low_latency(device, requested_frames, AUDCLNT_STREAMOPTIONS_NONE)
}

fn open_shared_low_latency(
    device: &IMMDevice,
    requested_frames: Option<u32>,
    options: AUDCLNT_STREAMOPTIONS,
) -> Result<InitializedClient, String> {
    // SAFETY: Activates `IAudioClient3` on a valid COM `IMMDevice` in the MTA thread.
    let client3: IAudioClient3 = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("Activate(IAudioClient3): {}", describe_hresult(&e)))?;

    // Hint low-latency game audio category (best-effort; ignore if driver rejects) and the stream options.
    let props = AudioClientProperties {
        cbSize: size_of::<AudioClientProperties>() as u32,
        bIsOffload: FALSE,
        eCategory: AudioCategory_GameEffects,
        Options: options,
    };
    // SAFETY: `props.cbSize` matches `size_of::<AudioClientProperties>()`, called before Initialize.
    let set_res = unsafe { client3.SetClientProperties(&props) };
    if options != AUDCLNT_STREAMOPTIONS_NONE {
        // A raw stream that did not take the option is no raw stream: let the caller fall back.
        set_res.map_err(|e| format!("SetClientProperties(RAW): {}", describe_hresult(&e)))?;
    }

    // SAFETY: `GetMixFormat` returns a `CoTaskMem`-allocated `WAVEFORMATEX`.
    let mix_ptr = unsafe { client3.GetMixFormat() }
        .map_err(|e| format!("GetMixFormat: {}", describe_hresult(&e)))?;
    let _mix_guard = CoTaskMemPtr(mix_ptr);
    let (owned_fmt, sample_format) = parse_wave_format(mix_ptr)?;
    let sample_rate = owned_fmt.sample_rate();
    let channels = owned_fmt.channels();

    let mut default_period: u32 = 0;
    let mut fundamental_period: u32 = 0;
    let mut min_period: u32 = 0;
    let mut max_period: u32 = 0;
    // SAFETY: All out-pointers are valid stack `u32`s and `mix_ptr` is the engine mix format.
    unsafe {
        client3.GetSharedModeEnginePeriod(
            mix_ptr,
            &mut default_period,
            &mut fundamental_period,
            &mut min_period,
            &mut max_period,
        )
    }
    .map_err(|e| format!("GetSharedModeEnginePeriod: {}", describe_hresult(&e)))?;

    let fund = fundamental_period.max(1);
    let chosen_period = match requested_frames {
        None => min_period.max(1),
        Some(req) => {
            let rounded = req.max(min_period).div_ceil(fund).saturating_mul(fund);
            let max_aligned = (max_period / fund).saturating_mul(fund).max(min_period);
            rounded.clamp(min_period, max_aligned)
        }
    };

    // SAFETY: `chosen_period` is within `[min_period, max_period]` and a multiple of
    // `fundamental_period`; `mix_ptr` is the valid engine mix format.
    let init_res = unsafe {
        client3.InitializeSharedAudioStream(
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            chosen_period,
            mix_ptr,
            None,
        )
    };

    let (client3, active_period) = match init_res {
        Ok(()) => (client3, chosen_period),
        Err(e) if e.code() == AUDCLNT_E_ENGINE_PERIODICITY_LOCKED => {
            // Another low-latency client locked the shared engine period: query it and retry.
            let mut cur_fmt: *mut WAVEFORMATEX = ptr::null_mut();
            let mut cur_period: u32 = 0;
            // SAFETY: Valid out-pointers for `GetCurrentSharedModeEnginePeriod`.
            unsafe { client3.GetCurrentSharedModeEnginePeriod(&mut cur_fmt, &mut cur_period) }
                .map_err(|e2| {
                    format!(
                        "InitializeSharedAudioStream locked ({}), and GetCurrentSharedModeEnginePeriod failed: {}",
                        describe_hresult(&e),
                        describe_hresult(&e2)
                    )
                })?;
            let _cur_guard = CoTaskMemPtr(cur_fmt);

            // Re-activate a fresh `IAudioClient3` because the first `InitializeSharedAudioStream` failed.
            // SAFETY: Valid `IMMDevice` activation.
            let retry_client: IAudioClient3 = unsafe { device.Activate(CLSCTX_ALL, None) }
                .map_err(|e2| format!("re-Activate(IAudioClient3): {}", describe_hresult(&e2)))?;
            // SAFETY: `props` is valid and called before Initialize.
            let _ = unsafe { retry_client.SetClientProperties(&props) };
            // SAFETY: `cur_period` was just returned as the locked engine period.
            unsafe {
                retry_client.InitializeSharedAudioStream(
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    cur_period,
                    mix_ptr,
                    None,
                )
            }
            .map_err(|e2| {
                format!(
                    "InitializeSharedAudioStream(locked period {cur_period}): {}",
                    describe_hresult(&e2)
                )
            })?;
            (retry_client, cur_period)
        }
        Err(e) => {
            return Err(format!(
                "InitializeSharedAudioStream(period={chosen_period}, min={min_period}, default={default_period}): {}",
                describe_hresult(&e)
            ));
        }
    };

    // SAFETY: `client3` is initialized; `GetBufferSize` returns the allocated endpoint buffer frames.
    let buffer_frames = unsafe { client3.GetBufferSize() }
        .map_err(|e| format!("GetBufferSize: {}", describe_hresult(&e)))?;

    let audio_client: IAudioClient = client3
        .cast()
        .map_err(|e| format!("cast IAudioClient3 -> IAudioClient: {}", describe_hresult(&e)))?;

    Ok(InitializedClient {
        audio_client,
        path: OutputPath::WasapiSharedLowLatency,
        sample_format,
        sample_rate,
        channels,
        period_frames: active_period,
        buffer_frames,
        exclusive: false,
        raw: false,
        fallback_reason: None,
    })
}

/// Attempts plain `IAudioClient` event-driven shared mode with the smallest buffer accepted.
fn try_open_shared_plain(
    device: &IMMDevice,
    requested_frames: Option<u32>,
    prior_fallback: Option<String>,
) -> Result<InitializedClient, String> {
    // Probe mix format and device period on an initial client.
    // SAFETY: Activates `IAudioClient` on a valid COM `IMMDevice`.
    let probe: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| format!("Activate(IAudioClient): {}", describe_hresult(&e)))?;
    // SAFETY: `GetMixFormat` returns a `CoTaskMem`-allocated `WAVEFORMATEX`.
    let mix_ptr = unsafe { probe.GetMixFormat() }
        .map_err(|e| format!("GetMixFormat: {}", describe_hresult(&e)))?;
    let _mix_guard = CoTaskMemPtr(mix_ptr);
    let (owned_fmt, sample_format) = parse_wave_format(mix_ptr)?;
    let sample_rate = owned_fmt.sample_rate();
    let channels = owned_fmt.channels();

    let mut default_hns: i64 = 0;
    let mut min_hns: i64 = 0;
    // SAFETY: Out-pointers are valid stack `i64`s.
    unsafe { probe.GetDevicePeriod(Some(&mut default_hns), Some(&mut min_hns)) }
        .map_err(|e| format!("GetDevicePeriod: {}", describe_hresult(&e)))?;

    let mut candidate_hns = Vec::with_capacity(3);
    if let Some(req) = requested_frames {
        candidate_hns.push(frames_to_hns(req.max(1), sample_rate));
    } else {
        candidate_hns.push(min_hns);
    }
    if !candidate_hns.contains(&default_hns) {
        candidate_hns.push(default_hns);
    }
    if !candidate_hns.contains(&0) {
        candidate_hns.push(0);
    }

    let mut last_err = String::new();
    let mut first_client = Some(probe);

    for hns in candidate_hns {
        let client: IAudioClient = match first_client.take() {
            Some(c) => c,
            None => {
                // SAFETY: Re-activates a fresh `IAudioClient` after a failed `Initialize`.
                unsafe { device.Activate(CLSCTX_ALL, None) }
                    .map_err(|e| format!("re-Activate(IAudioClient): {}", describe_hresult(&e)))?
            }
        };

        // Best-effort game category hint via `IAudioClient2`.
        if let Ok(client2) = client.cast::<IAudioClient2>() {
            let props = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                bIsOffload: FALSE,
                eCategory: AudioCategory_GameEffects,
                Options: AUDCLNT_STREAMOPTIONS_NONE,
            };
            // SAFETY: Valid `AudioClientProperties`, called before `Initialize`.
            let _ = unsafe { client2.SetClientProperties(&props) };
        }

        // SAFETY: `mix_ptr` is the valid engine mix format; shared mode requires `hnsPeriodicity == 0`.
        match unsafe {
            client.Initialize(
                AUDCLNT_SHAREMODE_SHARED,
                AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                hns,
                0,
                mix_ptr,
                None,
            )
        } {
            Ok(()) => {
                // SAFETY: `client` is initialized.
                let buffer_frames = unsafe { client.GetBufferSize() }
                    .map_err(|e| format!("GetBufferSize: {}", describe_hresult(&e)))?;
                let period_frames = hns_to_frames(default_hns, sample_rate).max(1);
                return Ok(InitializedClient {
                    audio_client: client,
                    path: OutputPath::WasapiShared,
                    sample_format,
                    sample_rate,
                    channels,
                    period_frames,
                    buffer_frames,
                    exclusive: false,
                    raw: false,
                    fallback_reason: prior_fallback,
                });
            }
            Err(e) => {
                last_err = format!("Initialize(SHARED, hns={hns}): {}", describe_hresult(&e));
            }
        }
    }

    Err(last_err)
}

/// Attempts opt-in WASAPI exclusive event-driven mode at the smallest period accepted.
///
/// Tries the engine mix format first, then 16-bit PCM, then 24-bit PCM (both
/// 24-in-32 container and packed 24-bit) at the device's mix sample rate.
/// Never falls back to shared mode.
fn try_open_exclusive(
    device: &IMMDevice,
    requested_frames: Option<u32>,
) -> Result<InitializedClient, AudioError> {
    // SAFETY: Activates an `IAudioClient` to query mix format and device period.
    let probe: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }
        .map_err(|e| AudioError::ExclusiveMode(format!("Activate(IAudioClient): {}", describe_hresult(&e))))?;

    // SAFETY: `GetMixFormat` returns a `CoTaskMem`-allocated `WAVEFORMATEX`.
    let mix_ptr = unsafe { probe.GetMixFormat() }
        .map_err(|e| AudioError::ExclusiveMode(format!("GetMixFormat: {}", describe_hresult(&e))))?;
    let _mix_guard = CoTaskMemPtr(mix_ptr);
    let (mix_owned, mix_sample_fmt) = parse_wave_format(mix_ptr)
        .map_err(|e| AudioError::ExclusiveMode(format!("invalid mix format: {e}")))?;

    let sample_rate = mix_owned.sample_rate();
    let mix_channels = mix_owned.channels();
    let mix_mask = match &mix_owned {
        OwnedWaveFormat::Extensible(e) => Some(e.dwChannelMask),
        OwnedWaveFormat::Plain(_) => None,
    };

    let mut default_hns: i64 = 0;
    let mut min_hns: i64 = 0;
    // SAFETY: Out-pointers are valid stack `i64`s.
    unsafe { probe.GetDevicePeriod(Some(&mut default_hns), Some(&mut min_hns)) }.map_err(|e| {
        AudioError::ExclusiveMode(format!("GetDevicePeriod: {}", describe_hresult(&e)))
    })?;

    // Build ordered candidate list: mix format -> 16-bit PCM -> 24-bit PCM (24-in-32 & packed).
    let mut candidates: Vec<(OwnedWaveFormat, WasapiSampleFormat)> = Vec::new();
    candidates.push((mix_owned, mix_sample_fmt));

    let channel_counts: &[u16] = if mix_channels > 2 {
        &[mix_channels, 2]
    } else {
        &[mix_channels]
    };

    for &ch in channel_counts {
        let mask = default_channel_mask(ch, if ch == mix_channels { mix_mask } else { None });
        // 16-bit PCM (plain WAVEFORMATEX and WAVEFORMATEXTENSIBLE)
        candidates.push((make_pcm_plain(sample_rate, ch, 16), WasapiSampleFormat::I16));
        candidates.push((
            make_pcm_extensible(sample_rate, ch, 16, 16, mask),
            WasapiSampleFormat::I16,
        ));
        // 24-bit PCM in 32-bit container (most Windows DAC/HD-Audio drivers prefer this)
        candidates.push((
            make_pcm_extensible(sample_rate, ch, 32, 24, mask),
            WasapiSampleFormat::I24In32,
        ));
        // Packed 24-bit PCM (3 bytes/sample)
        candidates.push((
            make_pcm_extensible(sample_rate, ch, 24, 24, mask),
            WasapiSampleFormat::I24Packed,
        ));
        candidates.push((
            make_pcm_plain(sample_rate, ch, 24),
            WasapiSampleFormat::I24Packed,
        ));
    }

    let mut period_candidates_hns = Vec::with_capacity(2);
    if let Some(req) = requested_frames {
        let req_hns = frames_to_hns(req.max(1), sample_rate).max(min_hns);
        period_candidates_hns.push(req_hns);
    } else {
        period_candidates_hns.push(min_hns);
    }
    if !period_candidates_hns.contains(&default_hns) {
        period_candidates_hns.push(default_hns);
    }

    let mut tried_notes: Vec<String> = Vec::new();

    for (fmt, sample_fmt) in candidates {
        // SAFETY: `fmt.as_ptr()` is a valid `WAVEFORMATEX`/`WAVEFORMATEXTENSIBLE`.
        // In exclusive mode `ppClosestMatch` must be `None`.
        let hr = unsafe { probe.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, fmt.as_ptr(), None) };
        if hr != S_OK {
            tried_notes.push(format!("{}: unsupported (0x{:08X})", fmt.describe(), hr.0 as u32));
            continue;
        }

        for &hns in &period_candidates_hns {
            match init_exclusive_with_alignment(device, &fmt, hns) {
                Ok((client, buffer_frames)) => {
                    return Ok(InitializedClient {
                        audio_client: client,
                        path: OutputPath::WasapiExclusive,
                        sample_format: sample_fmt,
                        sample_rate: fmt.sample_rate(),
                        channels: fmt.channels(),
                        // In exclusive event-driven mode each event fills one full buffer.
                        period_frames: buffer_frames,
                        buffer_frames,
                        exclusive: true,
                        raw: false,
                        fallback_reason: None,
                    });
                }
                Err(e) => {
                    let code = e.code();
                    // Immediately fail on policy/contention errors that apply to every format.
                    if code == AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED
                        || code == AUDCLNT_E_DEVICE_IN_USE
                    {
                        return Err(AudioError::ExclusiveMode(describe_hresult(&e)));
                    }
                    tried_notes.push(format!(
                        "{} @ {:.2}ms: {}",
                        fmt.describe(),
                        hns as f64 / 10_000.0,
                        describe_hresult(&e)
                    ));
                }
            }
        }
    }

    Err(AudioError::ExclusiveMode(format!(
        "no supported exclusive-mode format/period succeeded ({})",
        tried_notes.join("; ")
    )))
}

/// Initializes an exclusive event-driven `IAudioClient`, applying the Microsoft-documented
/// `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED` re-activation retry if required by the driver.
fn init_exclusive_with_alignment(
    device: &IMMDevice,
    fmt: &OwnedWaveFormat,
    hns: i64,
) -> windows::core::Result<(IAudioClient, u32)> {
    // SAFETY: Activates a fresh `IAudioClient` on a valid COM `IMMDevice`.
    let client: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }?;
    // SAFETY: `fmt.as_ptr()` is valid; exclusive event-driven mode requires `hnsBufferDuration == hnsPeriodicity`.
    let res = unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_EXCLUSIVE,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            hns,
            hns,
            fmt.as_ptr(),
            None,
        )
    };

    match res {
        Ok(()) => {
            // SAFETY: `client` is initialized.
            let buffer_frames = unsafe { client.GetBufferSize() }?;
            Ok((client, buffer_frames))
        }
        Err(e) if e.code() == AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED => {
            // Per Microsoft docs: read the hardware-aligned frame count from the failed
            // client, drop it, activate a new client, and retry with the aligned duration.
            // SAFETY: `GetBufferSize` is explicitly valid after `AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED`.
            let aligned_frames = unsafe { client.GetBufferSize() }?;
            drop(client);

            let aligned_hns = frames_to_hns(aligned_frames, fmt.sample_rate());
            // SAFETY: Re-activates a fresh `IAudioClient`.
            let retry: IAudioClient = unsafe { device.Activate(CLSCTX_ALL, None) }?;
            // SAFETY: `aligned_hns` is the exact hardware-aligned duration.
            unsafe {
                retry.Initialize(
                    AUDCLNT_SHAREMODE_EXCLUSIVE,
                    AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
                    aligned_hns,
                    aligned_hns,
                    fmt.as_ptr(),
                    None,
                )
            }?;
            // SAFETY: `retry` is initialized.
            let buffer_frames = unsafe { retry.GetBufferSize() }?;
            Ok((retry, buffer_frames))
        }
        Err(e) => Err(e),
    }
}

/// Reads current QPC timestamp converted to 100-nanosecond units (matching `IAudioClock::GetPosition`).
#[inline]
fn now_qpc_100ns(qpc_freq: u64) -> u128 {
    let mut counter: i64 = 0;
    // SAFETY: `counter` is a valid mutable `i64` out-parameter.
    let _ = unsafe { QueryPerformanceCounter(&mut counter) };
    let ticks = counter.max(0) as u128;
    (ticks * 10_000_000) / u128::from(qpc_freq.max(1))
}

/// Computes the output delay (from writing frame 0 right now until it reaches the speakers).
///
/// Uses `IAudioClock::GetPosition` (with its QPC timestamp aged against current QPC)
/// plus `IAudioClient::GetStreamLatency()`:
/// - `written_secs - consumed_secs - age_secs` gives the exact audio currently queued
///   in the endpoint buffer ahead of the stream clock at this instant (`now_qpc`),
///   without dropping the `now_qpc - qpc_position` sample age like `cpal` does.
/// - In shared mode, `GetStreamLatency()` adds the fixed downstream engine+driver+DAC
///   latency after the endpoint buffer (it does not include the shared-mode buffer).
/// - In exclusive mode, `IAudioClock::GetPosition` already measures the hardware DMA
///   position relative to submitted frames (including the active ping-pong buffer).
///   `GetStreamLatency()` in exclusive mode reports the buffer duration plus hardware
///   path latency; subtracting one buffer period avoids double-counting the buffer
///   while preserving any extra hardware/DAC delay above one period.
/// - Downstream in `Mixer`, `SteadyLatency` locks onto the settled median so long-run
///   driver `IAudioClock::GetPosition` slip cannot drift the game clock.
#[inline]
#[allow(clippy::too_many_arguments)]
fn measure_output_delay(
    audio_clock: &IAudioClock,
    clock_freq: u64,
    qpc_freq: u64,
    frames_written: u64,
    sample_rate: u32,
    padding_frames: u32,
    stream_latency_secs: f64,
    exclusive: bool,
    buffer_frames: u32,
) -> Result<Duration, HRESULT> {
    let mut device_pos: u64 = 0;
    let mut qpc_pos_100ns: u64 = 0;
    // SAFETY: Both out-pointers are valid stack `u64`s on an active `IAudioClock`.
    if let Err(e) = unsafe { audio_clock.GetPosition(&mut device_pos, Some(&mut qpc_pos_100ns)) } {
        return Err(e.code());
    }

    let now_100ns = now_qpc_100ns(qpc_freq);
    let age_secs = now_100ns.saturating_sub(u128::from(qpc_pos_100ns)) as f64 * 1e-7;

    let written_secs = frames_written as f64 / f64::from(sample_rate.max(1));
    let consumed_secs = device_pos as f64 / clock_freq.max(1) as f64;
    let queued_secs = if frames_written == 0 {
        f64::from(padding_frames) / f64::from(sample_rate.max(1))
    } else {
        (written_secs - consumed_secs - age_secs).max(0.0)
    };

    let hw_extra_secs = if exclusive {
        // Exclusive `GetStreamLatency` typically includes one buffer period; subtract it
        // because `queued_secs` already measures the buffered ping-pong frames ahead of DMA.
        let one_buf_secs = f64::from(buffer_frames) / f64::from(sample_rate.max(1));
        (stream_latency_secs - one_buf_secs).max(0.0)
    } else {
        stream_latency_secs
    };

    Ok(Duration::from_secs_f64((queued_secs + hw_extra_secs).max(0.0)))
}

/// Renders `frame_count` frames from `mixer` into the raw WASAPI buffer without allocating.
#[inline]
fn render_into_wasapi_buffer(
    mixer: &mut Mixer,
    raw_buf: *mut u8,
    frame_count: usize,
    channels: usize,
    sample_fmt: WasapiSampleFormat,
    reported_delay: Duration,
    scratch_f32: &mut [f32],
) {
    let sample_count = frame_count * channels;
    match sample_fmt {
        WasapiSampleFormat::F32 => {
            if (raw_buf as usize).is_multiple_of(align_of::<f32>()) {
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes from
                // `IAudioRenderClient::GetBuffer`, aligned to `f32`, and uniquely borrowed.
                let out = unsafe { slice::from_raw_parts_mut(raw_buf.cast::<f32>(), sample_count) };
                mixer.render(out, reported_delay);
            } else {
                let tmp = &mut scratch_f32[..sample_count];
                mixer.render(tmp, reported_delay);
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes.
                let dst = unsafe { slice::from_raw_parts_mut(raw_buf, sample_count * 4) };
                for (i, &s) in tmp.iter().enumerate() {
                    dst[i * 4..i * 4 + 4].copy_from_slice(&s.to_le_bytes());
                }
            }
        }
        WasapiSampleFormat::I16 => {
            if (raw_buf as usize).is_multiple_of(align_of::<i16>()) {
                // SAFETY: `raw_buf` is valid for `sample_count * 2` writable bytes from
                // `IAudioRenderClient::GetBuffer`, aligned to `i16`, and uniquely borrowed.
                let out = unsafe { slice::from_raw_parts_mut(raw_buf.cast::<i16>(), sample_count) };
                mixer.render(out, reported_delay);
            } else {
                let tmp = &mut scratch_f32[..sample_count];
                mixer.render(tmp, reported_delay);
                // SAFETY: `raw_buf` is valid for `sample_count * 2` writable bytes.
                let dst = unsafe { slice::from_raw_parts_mut(raw_buf, sample_count * 2) };
                for (i, &s) in tmp.iter().enumerate() {
                    let v = (s.clamp(-1.0, 1.0) * 32767.0).round() as i16;
                    dst[i * 2..i * 2 + 2].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        WasapiSampleFormat::I32 => {
            if (raw_buf as usize).is_multiple_of(align_of::<i32>()) {
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes from
                // `IAudioRenderClient::GetBuffer`, aligned to `i32`, and uniquely borrowed.
                let out = unsafe { slice::from_raw_parts_mut(raw_buf.cast::<i32>(), sample_count) };
                mixer.render(out, reported_delay);
            } else {
                let tmp = &mut scratch_f32[..sample_count];
                mixer.render(tmp, reported_delay);
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes.
                let dst = unsafe { slice::from_raw_parts_mut(raw_buf, sample_count * 4) };
                for (i, &s) in tmp.iter().enumerate() {
                    let v = (f64::from(s.clamp(-1.0, 1.0)) * 2_147_483_647.0).round() as i32;
                    dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        WasapiSampleFormat::I24In32 => {
            if (raw_buf as usize).is_multiple_of(align_of::<i32>()) {
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes from
                // `IAudioRenderClient::GetBuffer`, aligned to `i32`, and uniquely borrowed.
                let out = unsafe { slice::from_raw_parts_mut(raw_buf.cast::<i32>(), sample_count) };
                mixer.render(out, reported_delay);
                // WASAPI 24-in-32 stores the 24 valid bits in the upper 24 bits with the low byte zeroed.
                for s in out.iter_mut() {
                    *s &= !0xFF;
                }
            } else {
                let tmp = &mut scratch_f32[..sample_count];
                mixer.render(tmp, reported_delay);
                // SAFETY: `raw_buf` is valid for `sample_count * 4` writable bytes.
                let dst = unsafe { slice::from_raw_parts_mut(raw_buf, sample_count * 4) };
                for (i, &s) in tmp.iter().enumerate() {
                    let v = ((f64::from(s.clamp(-1.0, 1.0)) * 8_388_607.0).round() as i32) << 8;
                    dst[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
                }
            }
        }
        WasapiSampleFormat::I24Packed => {
            let tmp = &mut scratch_f32[..sample_count];
            mixer.render(tmp, reported_delay);
            // SAFETY: `raw_buf` is valid for `sample_count * 3` writable bytes from
            // `IAudioRenderClient::GetBuffer`.
            let dst = unsafe { slice::from_raw_parts_mut(raw_buf, sample_count * 3) };
            for (i, &s) in tmp.iter().enumerate() {
                let v = (f64::from(s.clamp(-1.0, 1.0)) * 8_388_607.0).round() as i32;
                let bytes = v.to_le_bytes();
                dst[i * 3] = bytes[0];
                dst[i * 3 + 1] = bytes[1];
                dst[i * 3 + 2] = bytes[2];
            }
        }
    }
}

/// Opens a direct WASAPI output stream on a dedicated MTA + MMCSS ("Pro Audio") thread.
pub(crate) fn open_wasapi<F>(
    cfg: &AudioConfig,
    request: WasapiRequest,
    error_slot: Arc<StreamErrorSlot>,
    make_mixer: F,
) -> Result<(WasapiStream, OpenedDeviceInfo), AudioError>
where
    F: FnOnce(u32, usize) -> Mixer + Send + 'static,
{
    let stop_event = Arc::new(OwnedHandle::create(true).map_err(AudioError::Device)?);
    let stop_event_thread = Arc::clone(&stop_event);
    let requested_frames = cfg.buffer_frames;
    let raw_mode = cfg.raw_mode;
    let wanted_device = cfg.device_id.clone();

    let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<OpenedDeviceInfo, AudioError>>(1);

    let thread = thread::Builder::new()
        .name("osu-audio-wasapi".to_string())
        .spawn(move || {
            run_wasapi_thread(
                request,
                requested_frames,
                raw_mode,
                wanted_device,
                stop_event_thread,
                error_slot,
                make_mixer,
                ready_tx,
            );
        })
        .map_err(|e| AudioError::Device(format!("failed to spawn WASAPI audio thread: {e}")))?;

    match ready_rx.recv() {
        Ok(Ok(info)) => Ok((
            WasapiStream {
                stop_event,
                thread: Some(thread),
            },
            info,
        )),
        Ok(Err(err)) => {
            let _ = thread.join();
            Err(err)
        }
        Err(_) => {
            let _ = thread.join();
            Err(AudioError::Device(
                "WASAPI audio thread terminated before initialization completed".into(),
            ))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_wasapi_thread<F>(
    request: WasapiRequest,
    requested_frames: Option<u32>,
    raw_mode: bool,
    wanted_device: Option<String>,
    stop_event: Arc<OwnedHandle>,
    error_slot: Arc<StreamErrorSlot>,
    make_mixer: F,
    ready_tx: mpsc::SyncSender<Result<OpenedDeviceInfo, AudioError>>,
) where
    F: FnOnce(u32, usize) -> Mixer,
{
    let _com = match ComGuard::init_mta() {
        Ok(g) => g,
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(e)));
            return;
        }
    };

    // SAFETY: COM is initialized on this thread; creates the standard `MMDeviceEnumerator`.
    let enumerator: IMMDeviceEnumerator =
        match unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) } {
            Ok(e) => e,
            Err(e) => {
                let _ = ready_tx.send(Err(AudioError::Device(format!(
                    "CoCreateInstance(MMDeviceEnumerator): {}",
                    describe_hresult(&e)
                ))));
                return;
            }
        };

    let named_device = wanted_device.as_deref().and_then(|wanted| {
        // SAFETY: Enumerates active render endpoints to match by endpoint ID first, then friendly name.
        let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }.ok()?;
        let count = unsafe { collection.GetCount() }.ok()?;
        let mut by_name = None;
        for i in 0..count {
            if let Ok(dev) = unsafe { collection.Item(i) } {
                if read_device_id(&dev).as_deref() == Some(wanted) {
                    return Some(dev);
                }
                if by_name.is_none() && read_device_name(&dev) == wanted {
                    by_name = Some(dev);
                }
            }
        }
        by_name
    });

    // SAFETY: Queries the default console render endpoint when no specific device was matched.
    let device = match named_device {
        Some(d) => d,
        None => match unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) } {
            Ok(d) => d,
            Err(e) if e.code() == HRESULT_NOT_FOUND => {
                let _ = ready_tx.send(Err(AudioError::NoOutputDevice));
                return;
            }
            Err(e) => {
                let _ = ready_tx.send(Err(AudioError::Device(format!(
                    "GetDefaultAudioEndpoint: {}",
                    describe_hresult(&e)
                ))));
                return;
            }
        },
    };

    let device_name = read_device_name(&device);
    let device_id = read_device_id(&device).unwrap_or_default();

    // Declare event handles BEFORE `init` (`IAudioClient`) so Rust's reverse drop order
    // always releases `IAudioClient` (and `render_client` / `audio_clock`) BEFORE closing
    // the event handle passed to `SetEventHandle`, on both normal exit and early returns.
    let audio_event = match OwnedHandle::create(false) {
        Ok(h) => h,
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(e)));
            return;
        }
    };

    let device_lost_event = match OwnedHandle::create(true) {
        Ok(h) => Arc::new(h),
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(e)));
            return;
        }
    };

    let init = match request {
        WasapiRequest::AutoShared => match try_open_shared_low_latency(&device, requested_frames, raw_mode) {
            Ok(c) => Ok(c),
            Err(low_lat_err) => {
                let reason = format!("IAudioClient3 shared unavailable ({low_lat_err})");
                try_open_shared_plain(&device, requested_frames, Some(reason))
                    .map_err(|plain_err| {
                        AudioError::Device(format!(
                            "IAudioClient3 shared failed ({low_lat_err}); plain IAudioClient shared failed ({plain_err})"
                        ))
                    })
            }
        },
        WasapiRequest::PlainShared => try_open_shared_plain(&device, requested_frames, None)
            .map_err(|e| AudioError::Device(format!("plain IAudioClient shared failed: {e}"))),
        WasapiRequest::Exclusive => try_open_exclusive(&device, requested_frames),
    };

    let init = match init {
        Ok(c) => c,
        Err(e) => {
            let _ = ready_tx.send(Err(e));
            return;
        }
    };

    // SAFETY: `audio_client` is initialized with `AUDCLNT_STREAMFLAGS_EVENTCALLBACK` and
    // `audio_event` is declared before `init`, so it stays open until after `audio_client` drops.
    if let Err(e) = unsafe { init.audio_client.SetEventHandle(audio_event.raw()) } {
        let _ = ready_tx.send(Err(AudioError::Device(format!(
            "SetEventHandle: {}",
            describe_hresult(&e)
        ))));
        return;
    }

    // SAFETY: `audio_client` is initialized; obtains `IAudioRenderClient`.
    let render_client: IAudioRenderClient = match unsafe { init.audio_client.GetService() } {
        Ok(rc) => rc,
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(format!(
                "GetService(IAudioRenderClient): {}",
                describe_hresult(&e)
            ))));
            return;
        }
    };

    // SAFETY: `audio_client` is initialized; obtains `IAudioClock`.
    let audio_clock: IAudioClock = match unsafe { init.audio_client.GetService() } {
        Ok(ac) => ac,
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(format!(
                "GetService(IAudioClock): {}",
                describe_hresult(&e)
            ))));
            return;
        }
    };

    // SAFETY: `audio_clock` is valid.
    let clock_freq = match unsafe { audio_clock.GetFrequency() } {
        Ok(f) if f > 0 => f,
        Ok(_) => {
            let _ = ready_tx.send(Err(AudioError::Device(
                "IAudioClock::GetFrequency returned 0".into(),
            )));
            return;
        }
        Err(e) => {
            let _ = ready_tx.send(Err(AudioError::Device(format!(
                "IAudioClock::GetFrequency: {}",
                describe_hresult(&e)
            ))));
            return;
        }
    };

    // SAFETY: `audio_client` is initialized; returns downstream stream latency in 100ns units.
    let stream_latency_hns = unsafe { init.audio_client.GetStreamLatency() }.unwrap_or(0);
    let stream_latency_secs = stream_latency_hns.max(0) as f64 * 1e-7;
    STREAM_LATENCY_US.store((stream_latency_hns.max(0) / 10).min(i64::from(u32::MAX - 1)) as u32, Ordering::Relaxed);

    let mut qpc_freq_i64: i64 = 0;
    // SAFETY: `qpc_freq_i64` is a valid out-parameter.
    let _ = unsafe { QueryPerformanceFrequency(&mut qpc_freq_i64) };
    let qpc_freq = qpc_freq_i64.max(1) as u64;

    // Register endpoint notification callback so unplugging or changing the default
    // output device wakes the wait loop cleanly without hanging.
    let loss_kind = Arc::new(AtomicU8::new(LOSS_NONE));
    let notifier: IMMNotificationClient = DeviceLossNotifier {
        opened_device_id: device_id,
        loss_kind: Arc::clone(&loss_kind),
        event: Arc::clone(&device_lost_event),
    }
    .into();

    // SAFETY: `notifier` implements `IMMNotificationClient`; unregistered before `device_lost_event` drops.
    let _notify_guard = match unsafe { enumerator.RegisterEndpointNotificationCallback(&notifier) } {
        Ok(()) => Some(NotificationGuard {
            enumerator: enumerator.clone(),
            client: notifier,
        }),
        Err(_) => None,
    };

    // Construct the mixer and pre-allocate any format-conversion scratch buffer BEFORE entering RT loop.
    let mut mixer = make_mixer(init.sample_rate, usize::from(init.channels));
    let mut scratch_f32 = vec![0.0f32; init.buffer_frames as usize * usize::from(init.channels)];

    // Pre-fill silent initial buffer before `Start()`:
    // - Exclusive event-driven mode requires 1 full buffer pre-filled to prime ping-pong DMA.
    // - Shared mode pre-fills 1 period (clamped to `buffer_frames`) so playback starts glitch-free
    //   without overfilling a larger shared ring buffer.
    let mut frames_written: u64 = 0;
    let mut fill = SharedFill::new(init.period_frames, init.buffer_frames);
    #[cfg(test)]
    if TEST_FULL_FILL.load(Ordering::Relaxed) {
        fill = SharedFill::full(init.period_frames, init.buffer_frames);
    }
    FILL_DIAG.wakeups.store(0, Ordering::Relaxed);
    FILL_DIAG.min_padding.store(u32::MAX, Ordering::Relaxed);
    FILL_DIAG.max_padding.store(0, Ordering::Relaxed);
    FILL_DIAG.margin_grows.store(0, Ordering::Relaxed);
    FILL_DIAG.margin.store(fill.margin(), Ordering::Relaxed);
    let preroll_frames = if init.exclusive {
        init.buffer_frames
    } else {
        init.period_frames.min(init.buffer_frames)
    };
    if preroll_frames > 0 {
        // SAFETY: `render_client` is initialized and not yet started; `preroll_frames <= buffer_frames`.
        match unsafe { render_client.GetBuffer(preroll_frames) } {
            Ok(_buf) => {
                // SAFETY: Matches `GetBuffer(preroll_frames)`; marks buffer silent.
                if let Err(e) = unsafe {
                    render_client.ReleaseBuffer(preroll_frames, AUDCLNT_BUFFERFLAGS_SILENT.0 as u32)
                } {
                    let _ = ready_tx.send(Err(AudioError::Device(format!(
                        "ReleaseBuffer(preroll): {}",
                        describe_hresult(&e)
                    ))));
                    return;
                }
                frames_written += u64::from(preroll_frames);
            }
            Err(e) => {
                let _ = ready_tx.send(Err(AudioError::Device(format!(
                    "GetBuffer(preroll): {}",
                    describe_hresult(&e)
                ))));
                return;
            }
        }
    }

    // Elevate to MMCSS "Pro Audio" before starting the audio clock.
    let _mmcss = MmcssGuard::enter_pro_audio();

    // SAFETY: Stream is initialized, event handle is set, and initial silence is queued.
    if let Err(e) = unsafe { init.audio_client.Start() } {
        let _ = ready_tx.send(Err(AudioError::Device(format!(
            "IAudioClient::Start: {}",
            describe_hresult(&e)
        ))));
        return;
    }

    let info = OpenedDeviceInfo {
        device_name,
        output_path: init.path,
        fallback_reason: init.fallback_reason,
        sample_rate: init.sample_rate,
        channels: init.channels,
        period_frames: init.period_frames,
        buffer_frames: init.buffer_frames,
        raw_mode: init.raw,
    };

    if ready_tx.send(Ok(info)).is_err() {
        // SAFETY: Caller dropped before receiving startup info; stop cleanly.
        let _ = unsafe { init.audio_client.Stop() };
        return;
    }

    // --- Real-time render loop: zero allocations, zero locks ---
    crate::backend::enable_ftz_daz();
    let wait_handles = [stop_event.raw(), device_lost_event.raw(), audio_event.raw()];
    let channels = usize::from(init.channels);
    let mut exit_error: Option<StreamError> = None;

    loop {
        // SAFETY: All three handles in `wait_handles` remain valid for the entire loop.
        let wait = unsafe { WaitForMultipleObjects(&wait_handles, false, EVENT_WAIT_TIMEOUT_MS) };

        if wait == WAIT_OBJECT_0 {
            // Clean shutdown requested via `WasapiStream::drop`.
            break;
        }

        if wait.0 == WAIT_OBJECT_0.0 + 1 {
            exit_error = Some(match loss_kind.load(Ordering::Acquire) {
                LOSS_DEFAULT_CHANGED => StreamError::DefaultDeviceChanged,
                _ => StreamError::DeviceLost,
            });
            break;
        }

        if wait == WAIT_TIMEOUT {
            exit_error = Some(StreamError::DeviceStalled {
                timeout_ms: u64::from(EVENT_WAIT_TIMEOUT_MS),
            });
            break;
        }

        if wait.0 != WAIT_OBJECT_0.0 + 2 {
            exit_error = Some(StreamError::Other(format!(
                "WaitForMultipleObjects returned unexpected code 0x{:08X}",
                wait.0
            )));
            break;
        }

        let (frames_available, padding) = if init.exclusive {
            (init.buffer_frames, init.buffer_frames)
        } else {
            // SAFETY: `audio_client` is active in shared mode.
            match unsafe { init.audio_client.GetCurrentPadding() } {
                Ok(pad) => {
                    let (frames, grew) = fill.on_wake(pad);
                    FILL_DIAG.wakeups.fetch_add(1, Ordering::Relaxed);
                    mixer.note_wake(pad, fill.wakeups() > FILL_WARMUP_WAKEUPS);
                    FILL_DIAG.min_padding.fetch_min(pad, Ordering::Relaxed);
                    FILL_DIAG.max_padding.fetch_max(pad, Ordering::Relaxed);
                    if grew {
                        FILL_DIAG.margin_grows.fetch_add(1, Ordering::Relaxed);
                        FILL_DIAG.margin.store(fill.margin(), Ordering::Relaxed);
                        // The delay grew with the margin: let the clock measure it again.
                        mixer.relock_latency();
                    }
                    (frames, pad)
                }
                Err(e) => {
                    exit_error = Some(map_runtime_hresult("GetCurrentPadding", e));
                    break;
                }
            }
        };

        if frames_available == 0 {
            continue;
        }

        let reported_delay = match measure_output_delay(
            &audio_clock,
            clock_freq,
            qpc_freq,
            frames_written,
            init.sample_rate,
            padding,
            stream_latency_secs,
            init.exclusive,
            init.buffer_frames,
        ) {
            Ok(d) => d,
            Err(hr) if is_device_lost_hresult(hr) => {
                exit_error = Some(StreamError::DeviceLost);
                break;
            }
            Err(_) => {
                // Fallback if `GetPosition` transiently fails: use padding + stream latency.
                let pad_secs = f64::from(padding) / f64::from(init.sample_rate.max(1));
                Duration::from_secs_f64((pad_secs + stream_latency_secs).max(0.0))
            }
        };

        // SAFETY: `frames_available` is within the available endpoint buffer capacity.
        let raw_buf = match unsafe { render_client.GetBuffer(frames_available) } {
            Ok(p) => p,
            Err(e) if e.code() == AUDCLNT_E_BUFFER_OPERATION_PENDING => continue,
            Err(e) => {
                exit_error = Some(map_runtime_hresult("GetBuffer", e));
                break;
            }
        };

        render_into_wasapi_buffer(
            &mut mixer,
            raw_buf,
            frames_available as usize,
            channels,
            init.sample_format,
            reported_delay,
            &mut scratch_f32,
        );

        // SAFETY: Releases the exact `frames_available` acquired from `GetBuffer`.
        if let Err(e) = unsafe { render_client.ReleaseBuffer(frames_available, 0) } {
            exit_error = Some(map_runtime_hresult("ReleaseBuffer", e));
            break;
        }

        frames_written += u64::from(frames_available);
    }

    // SAFETY: Stops the audio stream cleanly before releasing COM interfaces.
    let _ = unsafe { init.audio_client.Stop() };

    // Only publish error after leaving the real-time loop.
    if let Some(err) = exit_error {
        error_slot.set(err);
    }
}

fn map_runtime_hresult(op: &str, err: windows::core::Error) -> StreamError {
    if is_device_lost_hresult(err.code()) {
        StreamError::DeviceLost
    } else {
        StreamError::Other(format!("{op}: {}", describe_hresult(&err)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    /// Simulates the engine: one tick per period takes `period` frames from the queue (an underrun when it holds
    /// fewer), then the loop wakes `late` frames' time after the tick and writes what `SharedFill` asks.
    fn simulate(fill: &mut SharedFill, period: u32, ticks: u32, late: impl Fn(u32) -> u32) -> (u32, u32) {
        let mut queued = fill.target();
        let (mut underruns, mut min_wake_padding) = (0u32, u32::MAX);
        for tick in 0..ticks {
            // The engine's tick.
            if queued < period {
                underruns += 1;
                queued = 0;
            } else {
                queued -= period;
            }
            // Wake-ups later than a period miss the next tick(s) before writing.
            let mut missed = late(tick) / period;
            while missed > 0 {
                if queued < period {
                    underruns += 1;
                    queued = 0;
                } else {
                    queued -= period;
                }
                missed -= 1;
            }
            min_wake_padding = min_wake_padding.min(queued);
            let (frames, _) = fill.on_wake(queued);
            queued += frames;
        }
        (underruns, min_wake_padding)
    }

    #[test]
    fn shared_fill_steady_state_queues_one_period_plus_margin() {
        let mut f = SharedFill::new(128, 280);
        assert_eq!((f.margin(), f.target()), (32, 160));
        let (underruns, min_pad) = simulate(&mut f, 128, 5000, |_| 0);
        assert_eq!(underruns, 0);
        assert_eq!(min_pad, 32, "steady state leaves exactly the margin queued at a wake-up");
        assert_eq!(f.margin(), 32, "no growth without a late wake-up");
        // Every steady write is one period.
        let mut g = SharedFill::new(128, 280);
        for _ in 0..20 {
            g.on_wake(32);
        }
        assert_eq!(g.on_wake(32), (128, false));
    }

    #[test]
    fn shared_fill_queues_less_than_the_old_full_buffer() {
        // Old behaviour: wake-up finds buffer - period queued, 152 frames. New: 32.
        let f = SharedFill::new(128, 280);
        assert!(f.target() - 128 < 280 - 128);
    }

    #[test]
    fn shared_fill_ignores_the_warm_up_wakeups() {
        let mut f = SharedFill::new(128, 280);
        for _ in 0..FILL_WARMUP_WAKEUPS {
            let (_, grew) = f.on_wake(0);
            assert!(!grew);
        }
        assert_eq!(f.margin(), 32);
        let (frames, grew) = f.on_wake(0);
        assert!(grew, "an empty buffer after warm-up is a missed period");
        assert_eq!(f.margin(), 152, "back to the old full buffer");
        assert_eq!(frames, 280, "refills the whole buffer");
    }

    #[test]
    fn shared_fill_grows_after_a_late_wakeup_and_never_past_the_buffer() {
        let mut f = SharedFill::new(128, 280);
        // A wake-up 1.5 periods late, now and then.
        let (underruns, _) = simulate(&mut f, 128, 2000, |t| if t % 50 == 49 { 192 } else { 0 });
        assert_eq!(underruns, 1, "only the first late wake-up cannot be predicted; the full buffer rides out the rest");
        assert!(f.margin() > 32, "margin did not grow");
        assert!(f.margin() <= 280 - 128);
        assert!(f.target() <= 280);
        // Grown to the whole buffer, nothing can be written past it.
        for _ in 0..50 {
            let (frames, _) = f.on_wake(0);
            assert!(frames <= 280);
        }
        let (frames, grew) = f.on_wake(10);
        assert!(!grew);
        assert_eq!(f.target(), 280);
        assert!(frames <= 270);
    }

    #[test]
    fn shared_fill_with_a_full_margin_acts_like_the_old_loop() {
        // 128-frame period in a 280-frame buffer: margin 152 fills the buffer.
        let f = SharedFill::full(128, 280);
        assert_eq!(f.target(), 280);
        // Buffer no bigger than a period: no room for a margin, so it fills the buffer.
        let mut g = SharedFill::new(480, 480);
        assert_eq!(g.target(), 480);
        assert_eq!(g.on_wake(0), (480, false));
        assert_eq!(g.on_wake(100), (380, false));
    }

    /// On the real default output device (muted: no music, no sounds): what the shared-mode loop queues and the
    /// output delay the clock uses, with the old full-buffer fill and with the new one. Run with
    /// `cargo test -p osu-audio --lib fill_on_real_device -- --ignored --nocapture`.
    #[test]
    #[ignore = "opens the real audio device (silent)"]
    fn fill_on_real_device() {
        use crate::{AudioConfig, AudioEngine};
        // Last two rounds: every core spins, to see whether late wake-ups make the margin grow.
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut spinners = Vec::new();
        for (round, full) in [true, false, true, false, true, false].into_iter().enumerate() {
            if round == 4 {
                for _ in 0..thread::available_parallelism().map_or(8, |n| n.get()) {
                    let stop = Arc::clone(&stop);
                    spinners.push(thread::spawn(move || {
                        let mut x = 1u64;
                        while !stop.load(Ordering::Relaxed) {
                            x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                        }
                    }));
                }
            }
            TEST_FULL_FILL.store(full, Ordering::Relaxed);
            let engine = match AudioEngine::new(AudioConfig::default()) {
                Ok(e) => e,
                Err(e) => {
                    println!("no audio device: {e}");
                    return;
                }
            };
            engine.set_volumes(0.0, 0.0, 0.0);
            engine.play();
            std::thread::sleep(std::time::Duration::from_millis(4000));
            let st = engine.stats();
            let rate = f64::from(st.sample_rate);
            println!(
                "{} fill: path {:?}, period {} / buffer {} frames; wake-ups {}, queued at wake-up min {} max {} frames ({:.2}..{:.2} ms), margin grows {}, margin {}; output_delay_ms {:.3}, max callback gap {:.3} ms, stream_error {:?}",
                match (full, round >= 4) {
                    (true, false) => "old full-buffer",
                    (false, false) => "new",
                    (true, true) => "old full-buffer (all cores busy)",
                    (false, true) => "new (all cores busy)",
                },
                st.output_path,
                st.period_frames,
                st.buffer_frames,
                FILL_DIAG.wakeups.load(Ordering::Relaxed),
                FILL_DIAG.min_padding.load(Ordering::Relaxed),
                FILL_DIAG.max_padding.load(Ordering::Relaxed),
                f64::from(FILL_DIAG.min_padding.load(Ordering::Relaxed)) / rate * 1000.0,
                f64::from(FILL_DIAG.max_padding.load(Ordering::Relaxed)) / rate * 1000.0,
                FILL_DIAG.margin_grows.load(Ordering::Relaxed),
                FILL_DIAG.margin.load(Ordering::Relaxed),
                st.output_delay_ms,
                st.max_callback_gap_ms,
                st.stream_error,
            );
            drop(engine);
        }
        stop.store(true, Ordering::Relaxed);
        for t in spinners {
            let _ = t.join();
        }
        TEST_FULL_FILL.store(false, Ordering::Relaxed);
    }

    /// Records the system's own output mix (WASAPI loopback) while a silent engine runs, and prints its level and how
    /// periodic it is at one device period (a buzz at the period shows as a correlation near 1). Run with
    /// `cargo test -p osu-audio --lib loopback_while_silent -- --ignored --nocapture`.
    #[test]
    #[ignore = "opens the real audio device (silent) and records the output mix"]
    fn loopback_while_silent() {
        use crate::{AudioConfig, AudioEngine, BackendPreference};
        use windows::Win32::Media::Audio::{AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, IAudioCaptureClient};
        fn capture(ms: u64) -> (Vec<f32>, u16, u32) {
            let _com = ComGuard::init_mta().expect("COM init");
            // SAFETY: test-only COM calls on the default render endpoint, all pointers from the API itself.
            unsafe {
                let en: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL).expect("enum");
                let dev = en.GetDefaultAudioEndpoint(eRender, eConsole).expect("device");
                let client: IAudioClient = dev.Activate(CLSCTX_ALL, None).expect("client");
                let mix = client.GetMixFormat().expect("mix");
                let _g = CoTaskMemPtr(mix);
                let (fmt, sfmt) = parse_wave_format(mix).expect("parse");
                assert_eq!(sfmt, WasapiSampleFormat::F32, "mix format {}", fmt.describe());
                let ch = fmt.channels();
                client.Initialize(AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_LOOPBACK, 10_000_000, 0, mix, None).expect("init");
                let cap: IAudioCaptureClient = client.GetService().expect("capture");
                client.Start().expect("start");
                let mut out = Vec::new();
                let end = std::time::Instant::now() + Duration::from_millis(ms);
                while std::time::Instant::now() < end {
                    thread::sleep(Duration::from_millis(5));
                    while cap.GetNextPacketSize().unwrap_or(0) > 0 {
                        let mut data = ptr::null_mut();
                        let mut frames = 0u32;
                        let mut flags = 0u32;
                        cap.GetBuffer(&mut data, &mut frames, &mut flags, None, None).expect("get");
                        let n = frames as usize * usize::from(ch);
                        if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
                            out.extend(std::iter::repeat_n(0.0, n));
                        } else {
                            out.extend_from_slice(slice::from_raw_parts(data.cast::<f32>(), n));
                        }
                        cap.ReleaseBuffer(frames).expect("release");
                    }
                }
                let _ = client.Stop();
                (out, ch, fmt.sample_rate())
            }
        }
        fn report(label: &str, (buf, ch, rate): (Vec<f32>, u16, u32), period: usize) {
            let l: Vec<f32> = buf.chunks_exact(usize::from(ch)).map(|f| f[0]).skip(rate as usize / 2).collect();
            let rms = (l.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / l.len().max(1) as f64).sqrt();
            let peak = l.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            let corr = |lag: usize| {
                let (mut xy, mut xx, mut yy) = (0.0f64, 0.0f64, 0.0f64);
                for i in lag..l.len() {
                    let (a, b) = (f64::from(l[i]), f64::from(l[i - lag]));
                    xy += a * b;
                    xx += a * a;
                    yy += b * b;
                }
                if xx * yy > 0.0 { xy / (xx * yy).sqrt() } else { 0.0 }
            };
            println!(
                "{label}: {} frames at {rate} Hz, rms {:.1} dBFS, peak {peak:.4}, corr at lag {period} = {:.3}, lag {} = {:.3}, lag 192 = {:.3}",
                l.len(),
                20.0 * rms.max(1e-12).log10(),
                corr(period),
                period * 3 / 2,
                corr(period * 3 / 2),
                corr(192),
            );
        }
        report("nothing open", capture(2000), 192);
        // OSU_RS_LOOPBACK_BUSY=1: every core spins meanwhile, like a game drawing as fast as it can
        let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let mut spinners = Vec::new();
        if std::env::var_os("OSU_RS_LOOPBACK_BUSY").is_some() {
            for _ in 0..thread::available_parallelism().map_or(8, |n| n.get()) {
                let stop = Arc::clone(&stop);
                spinners.push(thread::spawn(move || {
                    let mut x = 1u64;
                    while !stop.load(Ordering::Relaxed) {
                        x = std::hint::black_box(x.wrapping_mul(6364136223846793005).wrapping_add(1));
                    }
                }));
            }
        }
        for (label, backend) in [("auto (IAudioClient3 + RAW)", BackendPreference::Auto), ("plain shared", BackendPreference::WasapiShared)] {
            let engine = match AudioEngine::new(AudioConfig { backend, ..AudioConfig::default() }) {
                Ok(e) => e,
                Err(e) => {
                    println!("no audio device: {e}");
                    return;
                }
            };
            engine.set_volumes(0.0, 0.0, 0.0);
            engine.play();
            thread::sleep(Duration::from_millis(300));
            let st = engine.stats();
            let period = st.period_frames as usize;
            println!("{label}: path {:?}, period {} buffer {}", st.output_path, st.period_frames, st.buffer_frames);
            report(label, capture(2500), period.max(1));
            // A quiet 1 kHz tone (amplitude 0.05): what is left after removing the best-fitting 1 kHz sine is noise
            // the output path added (a buzz at the period would show as a correlated residual).
            let rate = st.sample_rate;
            let frames = rate as usize * 3;
            let mut wav = Vec::new();
            wav.extend_from_slice(b"RIFF");
            wav.extend_from_slice(&(36 + frames as u32 * 8).to_le_bytes());
            wav.extend_from_slice(b"WAVEfmt ");
            wav.extend_from_slice(&16u32.to_le_bytes());
            for v in [3u16, 2] { wav.extend_from_slice(&v.to_le_bytes()); }
            for v in [rate, rate * 8] { wav.extend_from_slice(&v.to_le_bytes()); }
            for v in [8u16, 32] { wav.extend_from_slice(&v.to_le_bytes()); }
            wav.extend_from_slice(b"data");
            wav.extend_from_slice(&(frames as u32 * 8).to_le_bytes());
            for i in 0..frames {
                let v = ((std::f64::consts::TAU * 1000.0 * i as f64 / f64::from(rate)).sin() * 0.5) as f32;
                wav.extend_from_slice(&v.to_le_bytes());
                wav.extend_from_slice(&v.to_le_bytes());
            }
            let id = engine.load_sample(wav).expect("tone");
            engine.set_volumes(1.0, 0.0, 0.1);
            let before = engine.stats().underruns;
            engine.play_sample(id, 1.0);
            let (buf, ch, crate_rate) = capture(2500);
            let under = engine.stats().underruns - before;
            let l: Vec<f64> = buf.chunks_exact(usize::from(ch)).map(|f| f64::from(f[0])).collect();
            // the tone's part: frames well inside it (skip the start and the end)
            let start = l.iter().position(|x| x.abs() > 0.01).unwrap_or(0) + crate_rate as usize / 5;
            let body = &l[start.min(l.len())..(start + crate_rate as usize * 3 / 2).min(l.len())];
            let w = std::f64::consts::TAU * 1000.0 / f64::from(crate_rate);
            let (mut ss, mut sc, mut cc, mut ys, mut yc) = (0.0, 0.0, 0.0, 0.0, 0.0);
            for (i, y) in body.iter().enumerate() {
                let (s1, c1) = ((w * i as f64).sin(), (w * i as f64).cos());
                ss += s1 * s1; sc += s1 * c1; cc += c1 * c1; ys += y * s1; yc += y * c1;
            }
            let det = ss * cc - sc * sc;
            let (a, b) = ((ys * cc - yc * sc) / det, (yc * ss - ys * sc) / det);
            let res: Vec<f32> = body.iter().enumerate().map(|(i, y)| (y - a * (w * i as f64).sin() - b * (w * i as f64).cos()) as f32).collect();
            let amp = (a * a + b * b).sqrt();
            let rms = (res.iter().map(|x| f64::from(*x).powi(2)).sum::<f64>() / res.len().max(1) as f64).sqrt();
            println!(
                "{label} tone: {} frames, tone amplitude {amp:.4}, residual rms {:.1} dB below the tone, underruns {under}",
                body.len(),
                20.0 * (amp / std::f64::consts::SQRT_2 / rms.max(1e-12)).log10(),
            );
            let mut inter = Vec::with_capacity(res.len() * usize::from(ch));
            for x in &res { for _ in 0..ch { inter.push(*x); } }
            report(&format!("{label} tone residual"), (inter, ch, crate_rate), period.max(1));
            drop(engine);
        }
        stop.store(true, Ordering::Relaxed);
        for t in spinners {
            let _ = t.join();
        }
    }

    /// Diagnostic test (run manually with `-- --ignored --nocapture`) that prints
    /// raw WASAPI latency/period/padding/clock numbers on the host audio device.
    #[test]
    #[ignore]
    fn inspect_raw_wasapi_metrics() {
        let _com = ComGuard::init_mta().expect("COM init");
        // SAFETY: Standard COM enumerator creation in test.
        let enumerator: IMMDeviceEnumerator =
            unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }.expect("enum");
        // SAFETY: Default render console endpoint.
        let device =
            unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }.expect("device");
        println!("Device: {}", read_device_name(&device));

        // 1. Check IAudioClient3 periods with NONE vs RAW
        for (label, opt) in [
            ("NONE", AUDCLNT_STREAMOPTIONS_NONE),
            ("RAW", AUDCLNT_STREAMOPTIONS_RAW),
        ] {
            // SAFETY: Test activation.
            let c3: IAudioClient3 = unsafe { device.Activate(CLSCTX_ALL, None) }.expect("c3");
            let props = AudioClientProperties {
                cbSize: size_of::<AudioClientProperties>() as u32,
                bIsOffload: FALSE,
                eCategory: AudioCategory_GameEffects,
                Options: opt,
            };
            // SAFETY: Valid props.
            let set_res = unsafe { c3.SetClientProperties(&props) };
            // SAFETY: Mix format.
            let mix = unsafe { c3.GetMixFormat() }.expect("mix");
            let _g = CoTaskMemPtr(mix);
            let (fmt, sfmt) = parse_wave_format(mix).expect("parse");
            let mut def = 0;
            let mut fund = 0;
            let mut min = 0;
            let mut max = 0;
            // SAFETY: Out pointers.
            let per_res = unsafe { c3.GetSharedModeEnginePeriod(mix, &mut def, &mut fund, &mut min, &mut max) };
            println!(
                "IAudioClient3 [{label}]: set_props={set_res:?} fmt={} ({sfmt:?}) period_res={per_res:?} def={def} fund={fund} min={min} max={max}",
                fmt.describe()
            );
            if set_res.is_ok() && per_res.is_ok() {
                // SAFETY: Test init.
                let init_res = unsafe {
                    c3.InitializeSharedAudioStream(AUDCLNT_STREAMFLAGS_EVENTCALLBACK, min, mix, None)
                };
                if init_res.is_ok() {
                    // SAFETY: Initialized.
                    let buf = unsafe { c3.GetBufferSize() }.unwrap_or(0);
                    // SAFETY: Initialized.
                    let lat = unsafe { c3.GetStreamLatency() }.unwrap_or(0);
                    println!(
                        "  -> init OK: buf={buf} ({:.3}ms), GetStreamLatency={lat} ({:.3}ms)",
                        f64::from(buf) / f64::from(fmt.sample_rate()) * 1000.0,
                        lat as f64 / 10_000.0
                    );
                } else {
                    println!("  -> init ERR: {init_res:?}");
                }
            }
        }

        // 2. Check Plain IAudioClient shared GetDevicePeriod / GetBufferSize / GetStreamLatency
        {
            let init = try_open_shared_plain(&device, None, None).expect("plain");
            // SAFETY: Initialized.
            let lat = unsafe { init.audio_client.GetStreamLatency() }.unwrap_or(0);
            println!(
                "PlainShared: rate={} period={} buf={} ({:.3}ms) GetStreamLatency={lat} ({:.3}ms)",
                init.sample_rate,
                init.period_frames,
                init.buffer_frames,
                f64::from(init.buffer_frames) / f64::from(init.sample_rate) * 1000.0,
                lat as f64 / 10_000.0
            );
        }

        // 3. Check Exclusive mode format, buffer, GetStreamLatency
        {
            let init = try_open_exclusive(&device, None).expect("exclusive");
            // SAFETY: Initialized.
            let lat = unsafe { init.audio_client.GetStreamLatency() }.unwrap_or(0);
            println!(
                "Exclusive: rate={} ch={} fmt={:?} period={} buf={} ({:.3}ms) GetStreamLatency={lat} ({:.3}ms)",
                init.sample_rate,
                init.channels,
                init.sample_format,
                init.period_frames,
                init.buffer_frames,
                f64::from(init.buffer_frames) / f64::from(init.sample_rate) * 1000.0,
                lat as f64 / 10_000.0
            );
        }
    }
}
