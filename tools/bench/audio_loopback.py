#!/usr/bin/env python3
"""Tier-2 keypress-to-hitsound latency rig (tools/bench/AUDIO-LOOPBACK.md).

Identical stimulus and observer for osu-rs and portable lazer: WASAPI loopback capture of the default output
device, a synthetic SendInput key press (scan code Z) at a recorded QPC time, and the hitsound onset found in
the capture. Per press: press-to-onset ms. Runs the two clients interleaved (round rotation like bench_core),
3 rounds of 100 presses by default, jittered inside the hit window.

Windows only. Needs numpy. No game data is read from %APPDATA%\\osu or %APPDATA%\\osu-rs: osu-rs runs with
OSU_RS_NO_LAZER=1, temp APPDATA/LOCALAPPDATA, temp settings/songs/diag; lazer runs only from the portable copy
(--lazer-dir, must contain framework.ini, which is what keeps its data in that folder). Every process started
here is ended by its own job/PID (run_bench.Client), never by name.

Method and limits: see tools/bench/AUDIO-LOOPBACK.md and C:\\Users\\nevi\\AppData\\Local\\Temp\\audio-study-b.md section 6.
"""
import argparse
import ctypes
import datetime as dt
import hashlib
import json
import os
import random
import statistics
import subprocess
import sys
import tempfile
import threading
import time
import wave
import zipfile
from ctypes import wintypes

import numpy as np

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench_core as core  # noqa: E402
import run_bench as rb  # noqa: E402  (Client/job handling, Keys, ini helpers, exe identity)

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))

# ---------------------------------------------------------------------------------------------- test map (fixed)
ANCHOR_MS = 500          # click in the map's audio file, file time; every circle is scheduled from it
CIRCLE_START_MS = 4100   # first counted circle, file time (after the warm-ups)
CIRCLE_STEP_MS = 600
MAP_TITLE = "Loopback Audio Test"
MAP_ARTIST = "Rig"
ARGON_SKIN_GUID = "cffa69de-b3e3-4dee-8563-3c4f425c05d0"  # lazer's built-in Argon skin (osu! "argon" (2022))
LAZER_DEFAULT_DIR = "V:/lazer-bench/pkg/lib/app"


def log(msg):
    print(f"[loopback] {msg}", flush=True)


WARMUP_CIRCLES = 4  # first presses absorb start-of-play transients; pressed but not counted.
# Shake-down lesson baked into the map: circles must NOT all sit at one spot. Legacy stacking offsets then
# move earlier circles away from the parked cursor (only the last ~8 were hittable); the builder therefore
# scatters circles on a 30 px ring around the centre (golden-angle steps), inside the CS 0 hit radius.


def build_testmap(osz_path):
    """Write the test .osz: silent audio with one click at ANCHOR_MS, circles at centre every 600 ms, OD 0, CS 2.

    Returns {hashes, circles_ms, audio_file_ms}. The audio file timeline is the map timeline (AudioLeadIn 0),
    so circle k is due (CIRCLE_START_MS + k*600 - ANCHOR_MS) ms after the anchor click sounds.
    The first WARMUP_CIRCLES circles are pressed but excluded from the statistics.
    """
    n_presses = max_presses()
    last_ms = CIRCLE_START_MS + (n_presses - 1) * CIRCLE_STEP_MS
    duration_ms = last_ms + 3000
    rate = 22050
    n = int(duration_ms * rate / 1000)
    audio = np.zeros(n, dtype=np.float64)
    a0 = int(ANCHOR_MS * rate / 1000)
    burst = int(0.020 * rate)
    t = np.arange(burst) / rate
    audio[a0:a0 + burst] = 0.9 * np.sin(2 * np.pi * 1000.0 * t) * np.exp(-t / 0.004)
    wav_bytes = None
    import io
    buf = io.BytesIO()
    with wave.open(buf, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes((np.clip(audio, -1, 1) * 32767).astype(np.int16).tobytes())
    wav_bytes = buf.getvalue()

    warmup = [ANCHOR_MS + 1200 + k * CIRCLE_STEP_MS for k in range(WARMUP_CIRCLES)]
    circles = warmup + [CIRCLE_START_MS + k * CIRCLE_STEP_MS for k in range(n_presses)]
    osu = f"""osu file format v14

[General]
AudioFilename: audio.wav
AudioLeadIn: 0
PreviewTime: -1
Countdown: 0
SampleSet: Normal
StackLeniency: 0.7
Mode: 0
LetterboxInBreaks: 0
WidescreenStoryboard: 0

[Editor]
DistanceSpacing: 1
BeatDivisor: 4
GridSize: 4
TimelineZoom: 1

[Metadata]
Title:{MAP_TITLE}
TitleUnicode:{MAP_TITLE}
Artist:{MAP_ARTIST}
ArtistUnicode:{MAP_ARTIST}
Creator:audio_loopback
Version:Tier2
Source:
Tags:loopback tier2 latency test

[Difficulty]
HPDrainRate:0
CircleSize:0
OverallDifficulty:0
ApproachRate:0
SliderMultiplier:1.4
SliderTickRate:1

[TimingPoints]
0,600,4,1,0,100,1,0

[HitObjects]
"""
    import math as _math
    def _pos(k):
        a = k * 2.399963  # golden angle: neighbours land far apart, no two circles share a spot (no stacking)
        return f"{256 + 30 * _math.cos(a):.0f},{192 + 30 * _math.sin(a):.0f}"
    osu += "".join(f"{_pos(k)},{ms},1,0,0:0:0:0:\n" for k, ms in enumerate(circles))
    os.makedirs(os.path.dirname(os.path.abspath(osz_path)), exist_ok=True)
    with zipfile.ZipFile(osz_path, "w", zipfile.ZIP_DEFLATED) as z:
        z.writestr("audio.wav", wav_bytes)
        z.writestr("loopback-tier2.osu", osu.encode("utf-8"))
    return {
        "osz": osz_path,
        "osz_sha256": hashlib.sha256(open(osz_path, "rb").read()).hexdigest(),
        "audio_wav_sha256": hashlib.sha256(wav_bytes).hexdigest(),
        "osu_sha256": hashlib.sha256(osu.encode("utf-8")).hexdigest(),
        "anchor_ms": ANCHOR_MS,
        "warmup_circles_ms": warmup,
        "circles_ms": circles,
        "counted_from_index": WARMUP_CIRCLES,
        "audio_file_ms": duration_ms,
        "sample_rate": rate,
    }


_MAX_PRESSES = 100


def max_presses():
    return _MAX_PRESSES


def set_max_presses(n):
    global _MAX_PRESSES
    _MAX_PRESSES = n


# ---------------------------------------------------------------------------------------------- QPC
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
k32.QueryPerformanceCounter.argtypes = [ctypes.POINTER(ctypes.c_int64)]
k32.QueryPerformanceCounter.restype = wintypes.BOOL
k32.QueryPerformanceFrequency.argtypes = [ctypes.POINTER(ctypes.c_int64)]
k32.QueryPerformanceFrequency.restype = wintypes.BOOL
_freq = ctypes.c_int64()
k32.QueryPerformanceFrequency(ctypes.byref(_freq))
QPC_FREQ = _freq.value


def qpc_now():
    v = ctypes.c_int64()
    k32.QueryPerformanceCounter(ctypes.byref(v))
    return v.value


def ms_to_ticks(ms):
    return int(round(ms * QPC_FREQ / 1000.0))


def ticks_to_ms(t):
    return t * 1000.0 / QPC_FREQ


# ---------------------------------------------------------------------------------------------- WASAPI loopback capture
ole32 = ctypes.WinDLL("ole32", use_last_error=True)


class GUID(ctypes.Structure):
    _fields_ = [("Data1", wintypes.DWORD), ("Data2", wintypes.WORD), ("Data3", wintypes.WORD),
                ("Data4", wintypes.BYTE * 8)]


def make_guid(text):
    parts = text.strip("{}").split("-")
    g = GUID()
    g.Data1 = int(parts[0], 16)
    g.Data2 = int(parts[1], 16)
    g.Data3 = int(parts[2], 16)
    for i, b in enumerate(bytes.fromhex(parts[3] + parts[4])):
        g.Data4[i] = b
    return g


IID_IUNKNOWN = make_guid("00000000-0000-0000-C000-000000000046")
CLSID_MMDEVICE_ENUMERATOR = make_guid("BCDE0395-E52F-467C-8E3D-C4579291692E")
IID_IMMDeviceEnumerator = make_guid("A95664D2-9614-4F35-A746-DE8DB63617E6")
IID_IAudioClient = make_guid("1CB9AD4C-DBFA-4C32-B178-C2F568A703B2")
IID_IAudioCaptureClient = make_guid("C8ADBD64-E71E-48A0-A4DE-185C395CD317")
IID_IAudioClock = make_guid("CD63314F-3FBA-4A1B-812C-EF96358728E7")

ole32.CoInitializeEx.argtypes = [ctypes.c_void_p, wintypes.DWORD]
ole32.CoInitializeEx.restype = ctypes.c_long
ole32.CoCreateInstance.argtypes = [ctypes.POINTER(GUID), ctypes.c_void_p, wintypes.DWORD,
                                   ctypes.POINTER(GUID), ctypes.POINTER(ctypes.c_void_p)]
ole32.CoCreateInstance.restype = ctypes.c_long
ole32.CoTaskMemFree.argtypes = [ctypes.c_void_p]
ole32.CoUninitialize.argtypes = []


def _vt_fn(ptr, index, restype, *argtypes):
    vtbl = ctypes.cast(ptr, ctypes.POINTER(ctypes.c_void_p))
    fn_ptr = ctypes.cast(vtbl[0], ctypes.POINTER(ctypes.c_void_p))[index]
    fn = ctypes.WINFUNCTYPE(restype, ctypes.c_void_p, *argtypes)(fn_ptr)
    return fn


def _argtype(a):
    if a is None or type(a).__name__ == "CArgObject":  # None (null) and byref(...) both pass as plain pointers
        return ctypes.c_void_p
    return type(a)


def _call(ptr, index, restype, *args):
    fn = _vt_fn(ptr, index, restype, *[_argtype(a) for a in args])
    hr = fn(ptr, *args)
    if hr < 0:
        raise OSError(f"WASAPI call (vtable {index}) failed: HRESULT 0x{hr & 0xFFFFFFFF:08X}")
    return hr


def _release(ptr):
    if ptr:
        _vt_fn(ptr, 2, ctypes.c_ulong)(ptr)


class WAVEFORMATEX(ctypes.Structure):
    _fields_ = [("wFormatTag", wintypes.WORD), ("nChannels", wintypes.WORD),
                ("nSamplesPerSec", wintypes.DWORD), ("nAvgBytesPerSec", wintypes.DWORD),
                ("nBlockAlign", wintypes.WORD), ("wBitsPerSample", wintypes.WORD),
                ("cbSize", wintypes.WORD)]


class LoopbackCapture:
    """Default render endpoint in shared loopback mode. Each packet keeps (device position, QPC timestamp);
    frames map to QPC by linear interpolation between packets, so observer polling jitter never enters."""

    def __init__(self):
        self._stop = threading.Event()
        self._thread = None
        self._lock = threading.Lock()
        self.packets = []          # (frame_start_index, device_pos_frames, qpc_ticks, n_frames)
        self._chunks = []          # float32 interleaved copies
        self.channels = 0
        self.sample_rate = 0
        self.format_tag = 0
        self.bits = 0
        self.device_id = None
        self.device_name = None
        self.error = None
        self.started_qpc = None
        self._frames_total = 0

    def start(self):
        self._thread = threading.Thread(target=self._run, daemon=True, name="wasapi-loopback")
        self._thread.start()
        # wait until the stream is running (or failed), at most 10 s
        t_end = time.time() + 10
        while time.time() < t_end:
            if self.started_qpc is not None or self.error is not None:
                break
            time.sleep(0.01)
        if self.error:
            raise RuntimeError(f"loopback capture failed: {self.error}")
        if self.started_qpc is None:
            raise RuntimeError("loopback capture did not start in 10 s")

    def stop(self):
        self._stop.set()
        if self._thread:
            self._thread.join(timeout=5)

    def snapshot(self):
        """(mono float32 array, anchors [(frame, qpc_ticks)], packet_stats)."""
        with self._lock:
            chunks = list(self._chunks)
            packets = list(self.packets)
        if chunks:
            x = np.concatenate(chunks)
            if self.channels > 1:
                x = x.reshape(-1, self.channels)
                mono = x.max(axis=1)  # max-abs proxy: hitsound is in both channels; keeps onset shape exact
                # NOTE: per-frame max of the two channels, not a mixdown; onset frame identical for in-phase content.
            else:
                mono = x
        else:
            mono = np.zeros(0, dtype=np.float32)
        anchors = [(p[0], p[3]) for p in packets]
        stats = {"n_packets": len(packets),
                 "packet_frames_median": float(statistics.median([p[2] for p in packets])) if packets else None,
                 "device_pos_monotonic": all(packets[i][1] < packets[i + 1][1] for i in range(len(packets) - 1)) if len(packets) > 1 else None}
        return mono.astype(np.float64), anchors, stats

    def frame_count(self):
        with self._lock:
            return self._frames_total

    def frames_since(self, frame0):
        """(mono from frame0, anchors from the packet holding frame0, frame0) without copying the whole capture."""
        with self._lock:
            packets = list(self.packets)
            chunks = list(self._chunks)
        idx = 0
        for i, p in enumerate(packets):
            if p[0] + p[2] > frame0:
                idx = i
                break
        else:
            idx = len(packets)
        if idx > 0:
            idx -= 1  # keep the packet before the slice so anchors always bracket with 2+ points when possible
        if idx >= len(chunks):
            return np.zeros(0, dtype=np.float64), [(p[0], p[3]) for p in packets], frame0
        x = np.concatenate(chunks[idx:])
        if self.channels > 1:
            mono = x.reshape(-1, self.channels).max(axis=1)
        else:
            mono = x
        off = frame0 - packets[idx][0]
        return mono[off:].astype(np.float64), [(p[0], p[3]) for p in packets[idx:]], frame0

    def _run(self):
        ole32.CoInitializeEx(None, 0)  # COINIT_MULTITHREADED
        enum = ctypes.c_void_p()
        dev = ctypes.c_void_p()
        client = ctypes.c_void_p()
        capture = ctypes.c_void_p()
        mix_ptr = ctypes.c_void_p()
        try:
            hr = ole32.CoCreateInstance(ctypes.byref(CLSID_MMDEVICE_ENUMERATOR), None, 0x17,
                                        ctypes.byref(IID_IMMDeviceEnumerator), ctypes.byref(enum))
            if hr < 0:
                raise OSError(f"CoCreateInstance(MMDeviceEnumerator) 0x{hr & 0xFFFFFFFF:08X}")
            _call(enum.value, 4, ctypes.c_long, ctypes.c_int(0), ctypes.c_uint(0), ctypes.byref(dev))  # GetDefaultAudioEndpoint(eRender, eConsole)
            # endpoint id (best effort name below)
            id_ptr = ctypes.c_void_p()
            try:
                _call(dev.value, 5, ctypes.c_long, ctypes.byref(id_ptr))  # IMMDevice.GetId
                self.device_id = ctypes.cast(id_ptr, ctypes.c_wchar_p).value
                ole32.CoTaskMemFree(id_ptr)
            except Exception as e:  # noqa: BLE001
                self.device_id = f"(unavailable: {e})"
            self.device_name = self._friendly_name(dev.value)
            out = ctypes.c_void_p()
            _call(dev.value, 3, ctypes.c_long, ctypes.byref(IID_IAudioClient), ctypes.c_uint(0x17), None, ctypes.byref(out))  # Activate
            client.value = out.value
            _call(client.value, 8, ctypes.c_long, ctypes.byref(mix_ptr))  # GetMixFormat
            fmt = ctypes.cast(mix_ptr, ctypes.POINTER(WAVEFORMATEX)).contents
            self.format_tag, self.channels, self.sample_rate, self.bits = fmt.wFormatTag, fmt.nChannels, fmt.nSamplesPerSec, fmt.wBitsPerSample
            self.subformat = None
            if self.format_tag == 0xFFFE and fmt.cbSize >= 22:  # WAVE_FORMAT_EXTENSIBLE
                raw = ctypes.string_at(mix_ptr, 40)
                sub = GUID.from_buffer_copy(raw[24:40])
                self.subformat = int(sub.Data1)
                self.valid_bits = int.from_bytes(raw[18:20], "little") or self.bits
                effective_tag = self.subformat
            else:
                effective_tag = self.format_tag
                self.valid_bits = self.bits
            # KSDATAFORMAT_SUBTYPE_IEEE_FLOAT = 3, PCM = 1 (GUID Data1)
            if effective_tag == 3 and self.bits == 32:
                self._dtype, self._scale = "<f4", 1.0
            elif effective_tag == 1 and self.bits == 32 and self.valid_bits == 32:
                self._dtype, self._scale = "<i4", 1.0 / 2147483648.0
            elif effective_tag == 1 and self.valid_bits == 16:
                # 16-bit-valid samples stored in 32-bit containers when wBitsPerSample is 32
                self._dtype, self._scale = ("<i4", 1.0 / 2147483648.0) if self.bits == 32 else ("<i2", 1.0 / 32768.0)
            elif effective_tag == 1 and self.bits == 16:
                self._dtype, self._scale = "<i2", 1.0 / 32768.0
            else:
                raise RuntimeError(f"endpoint mix format is tag {self.format_tag} subformat {self.subformat}, "
                                   f"{self.bits} bits (valid {self.valid_bits}); this rig reads float32/int16/int32 shared mixes")
            AUDCLNT_STREAMFLAGS_LOOPBACK = 0x00020000
            _call(client.value, 3, ctypes.c_long, ctypes.c_int(0), ctypes.c_uint(AUDCLNT_STREAMFLAGS_LOOPBACK),
                  ctypes.c_int64(10_000_000), ctypes.c_int64(0), mix_ptr, None)  # Initialize(shared, loopback, 1 s buffer, 0, format)
            _call(client.value, 14, ctypes.c_long, ctypes.byref(IID_IAudioCaptureClient), ctypes.byref(capture))  # GetService
            _call(client.value, 10, ctypes.c_long)  # Start
            self.started_qpc = qpc_now()
            # Packet QPC timestamps: on most systems QPC runs at 10 MHz so ticks == 100-ns units; detect either way
            # from the first packet by closeness to QPC now.
            self._qpc_scale = 1.0
            self._qpc_unit_checked = False
            while not self._stop.is_set():
                psize = ctypes.c_uint(0)
                _call(capture.value, 5, ctypes.c_long, ctypes.byref(psize))  # GetNextPacketSize
                got = False
                while psize.value > 0:
                    data = ctypes.c_void_p()
                    frames = ctypes.c_uint(0)
                    flags = ctypes.c_uint(0)
                    pos = ctypes.c_uint64(0)
                    qpc_pos = ctypes.c_uint64(0)
                    _call(capture.value, 3, ctypes.c_long, ctypes.byref(data), ctypes.byref(frames),
                          ctypes.byref(flags), ctypes.byref(pos), ctypes.byref(qpc_pos))  # GetBuffer
                    n = frames.value
                    if flags.value & 0x2:  # AUDCLNT_BUFFERFLAGS_SILENT
                        arr = np.zeros(n * self.channels, dtype=np.float32)
                    else:
                        itemsize = np.dtype(self._dtype).itemsize
                        rawb = ctypes.string_at(data, n * self.channels * itemsize)
                        arr = (np.frombuffer(rawb, dtype=self._dtype).astype(np.float64) * self._scale).astype(np.float32)
                    if not self._qpc_unit_checked:
                        now = qpc_now()
                        as_ticks = abs(int(qpc_pos.value) - now)
                        as_100ns = abs(int(round(qpc_pos.value * QPC_FREQ / 10_000_000)) - now)
                        self._qpc_scale = 1.0 if as_ticks <= as_100ns else QPC_FREQ / 10_000_000
                        self._qpc_unit_checked = True
                        self.qpc_unit = "ticks" if self._qpc_scale == 1.0 else "100ns units (scaled to ticks)"
                    qts = int(round(qpc_pos.value * self._qpc_scale))
                    with self._lock:
                        self.packets.append((self._frames_total, int(pos.value), int(n), qts))
                        self._chunks.append(arr)
                        self._frames_total += n
                    _call(capture.value, 4, ctypes.c_long, ctypes.c_uint(n))  # ReleaseBuffer
                    got = True
                    psize2 = ctypes.c_uint(0)
                    _call(capture.value, 5, ctypes.c_long, ctypes.byref(psize2))
                    psize = psize2
                if not got:
                    time.sleep(0.001)
            _call(client.value, 11, ctypes.c_long)  # Stop
        except BaseException as e:  # noqa: BLE001 - reported to the starter thread
            if self.error is None:
                self.error = str(e)
        finally:
            for p in (capture, client, dev, enum):
                if p:
                    _release(p.value)
            if mix_ptr:
                ole32.CoTaskMemFree(mix_ptr)
            ole32.CoUninitialize()

    def _friendly_name(self, dev_ptr):
        """PKEY_Device_FriendlyName via IPropertyStore; best effort, None on any failure."""
        try:
            store = ctypes.c_void_p()
            _call(dev_ptr, 4, ctypes.c_long, ctypes.c_uint(0), ctypes.byref(IID_IUNKNOWN), ctypes.byref(store))  # OpenPropertyStore(STGM_READ)
            fmtid = make_guid("A45C254E-DF1C-4EAF-88E9-949D6D0E7A4C")

            class PROPERTYKEY(ctypes.Structure):
                _fields_ = [("fmtid", GUID), ("pid", ctypes.c_uint32)]

            class PROPVARIANT(ctypes.Structure):
                _fields_ = [("vt", wintypes.WORD), ("wReserved1", wintypes.WORD), ("wReserved2", wintypes.WORD),
                            ("wReserved3", wintypes.WORD), ("u", ctypes.c_void_p * 2)]

            pk = PROPERTYKEY(fmtid, 14)
            pv = PROPVARIANT()
            _call(store.value, 5, ctypes.c_long, ctypes.byref(pk), ctypes.byref(pv))  # GetValue
            name = ctypes.cast(pv.u[0], ctypes.c_wchar_p).value if pv.vt == 31 else None  # VT_LPWSTR
            _release(store.value)
            return name
        except Exception:  # noqa: BLE001
            return None

    def info(self):
        return {"device_id": self.device_id, "device_name": self.device_name,
                "sample_rate": self.sample_rate, "channels": self.channels,
                "format_tag": self.format_tag, "bits_per_sample": self.bits,
                "subformat": getattr(self, "subformat", None), "valid_bits": getattr(self, "valid_bits", None),
                "sample_dtype": getattr(self, "_dtype", None),
                "qpc_freq": QPC_FREQ, "qpc_unit": getattr(self, "qpc_unit", None)}


def frame_to_qpc(frame, anchors):
    """Linear interpolation between packet anchors [(frame, qpc_ticks)]."""
    if not anchors:
        raise ValueError("no anchors")
    if len(anchors) == 1:
        f0, q0 = anchors[0]
        return q0 + (frame - f0) * (QPC_FREQ / 48000.0)
    if frame <= anchors[0][0]:
        (f0, q0), (f1, q1) = anchors[0], anchors[1]
    elif frame >= anchors[-1][0]:
        (f0, q0), (f1, q1) = anchors[-2], anchors[-1]
    else:
        lo, hi = 0, len(anchors) - 1
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if anchors[mid][0] <= frame:
                lo = mid
            else:
                hi = mid
        (f0, q0), (f1, q1) = anchors[lo], anchors[hi]
    if f1 == f0:
        return q0
    return q0 + (q1 - q0) * (frame - f0) / (f1 - f0)


def qpc_to_frame(qpc, anchors):
    if not anchors:
        raise ValueError("no anchors")
    if len(anchors) == 1:
        f0, q0 = anchors[0]
        return f0 + (qpc - q0) * 48000.0 / QPC_FREQ
    qs = [q for _, q in anchors]
    if qpc <= qs[0]:
        i = 0
    elif qpc >= qs[-1]:
        i = len(anchors) - 2
    else:
        lo, hi = 0, len(qs) - 1
        while hi - lo > 1:
            mid = (lo + hi) // 2
            if qs[mid] <= qpc:
                lo = mid
            else:
                hi = mid
        i = lo
    (f0, q0), (f1, q1) = anchors[i], anchors[i + 1]
    if q1 == q0:
        return float(f0)
    return f0 + (f1 - f0) * (qpc - q0) / (q1 - q0)


# ---------------------------------------------------------------------------------------------- onset detection
def find_onsets(x, rate):
    """Events in a mostly silent capture. Onset = first frame at/above lo after quiet; event kept if peak >= hi.
    lo/hi derive from the capture baseline (median |x|) and peak, so the same rule runs on every capture.
    Returns (onset_frames, {baseline, peak, lo, hi})."""
    if len(x) == 0 or rate <= 0:
        return [], {}
    ax = np.abs(np.asarray(x, dtype=np.float64))
    baseline = float(np.median(ax))
    peak = float(ax.max())
    lo = baseline + 0.02 * max(peak - baseline, 0.0)
    hi = baseline + 0.15 * max(peak - baseline, 0.0)
    if peak <= baseline:
        return [], {"baseline": baseline, "peak": peak, "lo": lo, "hi": hi}
    above = ax >= lo
    # segment starts: above and (start or previous was below for >= 5 ms is handled by region merging below)
    starts = np.flatnonzero(above & ~np.concatenate(([False], above[:-1])))
    ends = np.flatnonzero(above & ~np.concatenate((above[1:], [False]))) + 1
    gap_frames = int(0.030 * rate)  # merge dips shorter than 30 ms inside one sound
    onsets = []
    i = 0
    while i < len(starts):
        s, e = int(starts[i]), int(ends[i])
        j = i
        while j + 1 < len(starts) and int(starts[j + 1]) - e < gap_frames:
            j += 1
            e = int(ends[j])
        if float(ax[s:e].max()) >= hi:
            onsets.append(s)
        i = j + 1
    return onsets, {"baseline": baseline, "peak": peak, "lo": lo, "hi": hi}


def match_presses(press_qpc, anchors, onsets, rate, window_ms=250.0):
    """Each press takes the first unused onset in [press, press+window]. Returns per-press dicts."""
    used = set()
    out = []
    win_frames = window_ms * rate / 1000.0
    for idx, pq in enumerate(press_qpc):
        pf = qpc_to_frame(pq, anchors) if pq is not None else None
        rec = {"index": idx, "press_qpc": pq, "press_frame": pf, "onset_frame": None, "delta_ms": None}
        if pf is not None:
            best = None
            for oi, of in enumerate(onsets):
                if oi in used:
                    continue
                if pf - 2 <= of <= pf + win_frames and (best is None or of < onsets[best]):
                    best = oi
            if best is not None:
                used.add(best)
                rec["onset_frame"] = int(onsets[best])
                rec["delta_ms"] = ticks_to_ms(int(round(frame_to_qpc(onsets[best], anchors))) - int(pq))
        out.append(rec)
    return out, sorted(set(range(len(onsets))) - used)


def nearest_rank(values, p):
    """Nearest-rank percentile (publishing contract, audio-study section 4). p in [0,100]."""
    v = sorted(values)
    if not v:
        return None
    if p <= 0:
        return v[0]
    k = max(1, int(np.ceil(p / 100.0 * len(v))))
    return v[min(k, len(v)) - 1]


def summary_stats(values):
    v = [x for x in values if x is not None]
    if not v:
        return {"n": 0}
    return {"n": len(v), "mean_ms": statistics.fmean(v),
            "p50_ms": nearest_rank(v, 50), "p95_ms": nearest_rank(v, 95),
            "p99_ms": nearest_rank(v, 99), "max_ms": max(v), "min_ms": min(v)}


# ---------------------------------------------------------------------------------------------- synthetic presses
u32 = ctypes.WinDLL("user32", use_last_error=True)


class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class INPUT(ctypes.Structure):
    class _U(ctypes.Union):
        _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]
    _anonymous_ = ("u",)
    _fields_ = [("type", wintypes.DWORD), ("u", _U)]


u32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
u32.SendInput.restype = wintypes.UINT
u32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, ctypes.c_size_t, ctypes.c_size_t]
u32.PostMessageW.restype = wintypes.BOOL
u32.SetCursorPos.argtypes = [ctypes.c_int, ctypes.c_int]
SCAN_Z = 0x2C
KEYEVENTF_SCANCODE = 0x0008
KEYEVENTF_KEYUP = 0x0002


def send_key(scan, up):
    i = INPUT(type=1)
    i.ki = KEYBDINPUT(0, scan, KEYEVENTF_SCANCODE | (KEYEVENTF_KEYUP if up else 0), 0, 0)
    return u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(INPUT))


def press_at(target_qpc, scan=SCAN_Z):
    """Send keydown as close to target_qpc as possible; returns the QPC recorded just before SendInput."""
    # coarse wait, then spin the last ~2 ms
    while True:
        remain = target_qpc - qpc_now()
        if remain <= 0:
            break
        rem_ms = ticks_to_ms(remain)
        if rem_ms > 5:
            time.sleep(min(0.005, (rem_ms - 2) / 1000.0))
        elif rem_ms > 2:
            time.sleep(0.0005)
    q = qpc_now()
    send_key(scan, False)
    return q


def park_cursor_centre():
    w, h = rb.desktop_size()
    u32.SetCursorPos(w // 2, h // 2)


def sync_cursor_centre():
    """Park the OS cursor at the desktop centre, then send a net-zero relative wiggle.

    osu-rs samples GetCursorPos on each raw mouse report, so the wiggle is what makes the game's cursor take
    the parked position; a cursor that only ever sees key presses keeps its start-of-play position, which
    missed the first circles in shake-down. Net movement is zero, so delta-driven cursors (lazer) are unmoved.
    """
    park_cursor_centre()
    w, h = rb.desktop_size()
    i = INPUT(type=0)  # INPUT_MOUSE: absolute move to centre (games honouring absolute reports snap instantly)
    i.mi = MOUSEINPUT(int((w // 2) * 65535 / max(1, w - 1)), int((h // 2) * 65535 / max(1, h - 1)), 0,
                      0x8001, 0)  # MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE
    u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(INPUT))
    time.sleep(0.005)
    for dx, dy in ((2, 2), (-2, -2)):
        i = INPUT(type=0)  # INPUT_MOUSE
        i.mi = MOUSEINPUT(dx, dy, 0, 0x0001, 0)  # MOUSEEVENTF_MOVE (relative)
        u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(INPUT))
        time.sleep(0.005)


# ---------------------------------------------------------------------------------------------- anchor waiting
def wait_for_anchor(capture, arm_frame, timeout_s=60.0, thresh=0.02, min_delay_s=0.0, quiet_ms=50):
    """Poll the live capture for the anchor click: a frame above thresh after at least quiet_ms of quiet.
    Returns (frame, qpc_ticks). Detection delay only shifts press scheduling (harmless inside the hit window).
    min_delay_s: ignore clicks this long after the wait starts (the Enter menu click and loader sounds in lazer
    false-trigger otherwise; shake-down proved this)."""
    rate = capture.sample_rate
    quiet_max_frames = int(quiet_ms / 1000.0 * rate)
    t0 = time.time()
    checked = arm_frame
    while time.time() - t0 < min_delay_s:
        time.sleep(0.002)
    checked = capture.frame_count()  # resync: ignore everything before the blind window ends
    while time.time() - t0 < timeout_s:
        mono, anchors, base = capture.frames_since(checked if checked != arm_frame else arm_frame)
        # mono index i corresponds to absolute frame base+i; anchors carry absolute frames
        if len(mono):
            seg = np.abs(mono)
            hits = np.flatnonzero(seg >= thresh)
            for h in hits:
                f = base + int(h)
                pre0 = max(arm_frame, f - quiet_max_frames)
                lo = max(0, pre0 - base)
                hi = max(lo, f - base)
                pre = mono[lo:hi]
                if len(pre) == 0 or float(np.abs(pre).max(initial=0.0)) < thresh * 0.5:
                    return f, int(round(frame_to_qpc(f, anchors)))
            checked = base + len(mono)
        time.sleep(0.002)
    raise TimeoutError(f"no anchor click within {timeout_s:.0f} s")


# ---------------------------------------------------------------------------------------------- direct-play rig check (winmm)
winmm = ctypes.WinDLL("winmm", use_last_error=True)


class WAVEHDR(ctypes.Structure):
    _fields_ = [("lpData", ctypes.c_char_p), ("dwBufferLength", wintypes.DWORD),
                ("dwBytesRecorded", wintypes.DWORD), ("dwUser", ctypes.c_size_t),
                ("dwFlags", wintypes.DWORD), ("dwLoops", wintypes.DWORD),
                ("lpNext", ctypes.c_void_p), ("reserved", wintypes.DWORD)]


def rig_direct_play(capture, n=24, interval_ms=600):
    """Play short bursts straight to the default output (winmm waveOut), each queued at a recorded QPC, and
    measure queue->onset in the same loopback capture. The median is the shared-engine path delay for this
    player; the spread is the rig's repeatability (what limits a comparison). Returns per-burst deltas."""
    rate = capture.sample_rate
    ch = capture.channels
    dur = 0.030
    frames = int(dur * rate)
    tone = (0.8 * np.sin(2 * np.pi * 1000.0 * np.arange(frames) / rate) * 32767).astype(np.int16)
    inter = np.repeat(tone[:, None], ch, axis=1).ravel()
    data = inter.tobytes()
    fmt = WAVEFORMATEX(1, ch, rate, rate * ch * 2, ch * 2, 16, 0)  # WAVE_FORMAT_PCM s16: accepted everywhere
    dev = ctypes.c_void_p()
    CALLBACK_NULL = 0x00000000
    r = winmm.waveOutOpen(ctypes.byref(dev), 0xFFFFFFFF, ctypes.byref(fmt), 0, 0, CALLBACK_NULL)  # WAVE_MAPPER
    if r != 0:
        raise RuntimeError(f"waveOutOpen failed ({r})")
    hdr = WAVEHDR(data, len(data), 0, 0, 0, 0, None, 0)
    r = winmm.waveOutPrepareHeader(dev, ctypes.byref(hdr), ctypes.sizeof(hdr))
    if r != 0:
        raise RuntimeError(f"waveOutPrepareHeader failed ({r})")
    queue_qpcs = []
    rng = random.Random(777)
    try:
        # one warm-up burst (cold engine start), then n recorded bursts at jittered intervals so they do not
        # phase-lock to the engine period
        def one_burst(record):
            nonlocal hdr
            if record:
                queue_qpcs.append(qpc_now())
            r = winmm.waveOutWrite(dev, ctypes.byref(hdr), ctypes.sizeof(hdr))
            if r != 0:
                raise RuntimeError(f"waveOutWrite failed ({r})")
            t_end = time.time() + 2.0
            while time.time() < t_end:
                if hdr.dwFlags & 0x1:  # WHDR_DONE
                    break
                time.sleep(0.002)
            winmm.waveOutUnprepareHeader(dev, ctypes.byref(hdr), ctypes.sizeof(hdr))
            winmm.waveOutPrepareHeader(dev, ctypes.byref(hdr), ctypes.sizeof(hdr))

        time.sleep(0.5)
        one_burst(False)
        for _ in range(n):
            time.sleep((interval_ms + rng.uniform(-40, 40)) / 1000.0)
            one_burst(True)
        time.sleep(0.5)
    finally:
        winmm.waveOutReset(dev)
        winmm.waveOutClose(dev)
    mono, anchors, _ = capture.snapshot()
    onsets, det = find_onsets(mono, rate)
    recs, unmatched = match_presses(queue_qpcs, anchors, onsets, rate)
    deltas = [r["delta_ms"] for r in recs if r["delta_ms"] is not None]
    return {"n_requested": n, "n_matched": len(deltas), "deltas_ms": deltas,
            "stats": summary_stats(deltas), "detector": det, "unmatched_onsets": len(unmatched),
            "note": "bursts queued via winmm waveOut to the default device; median includes the shared-engine "
                    "path delay of that player, the spread (p95-p50) is the repeatability floor of this rig"}


def planted_shift_check(capture_mono, rate, anchors, press_qpc, shift_ms=10.0, presses=None):
    """Detector self-check (audio-study section 4): shifting a capture copy by exactly shift_ms must move the
    reported deltas by shift_ms. Uses synthetic presses matched to the real onsets when given, else the onsets
    themselves paired with presses one interval before (only the shift matters)."""
    onsets, det = find_onsets(capture_mono, rate)
    if not onsets:
        return {"ok": False, "reason": "no onsets in capture to shift"}
    if presses is None:
        presses = [frame_to_qpc(max(0, o - int(0.100 * rate)), anchors) for o in onsets]
    base, _ = match_presses(presses, anchors, onsets, rate)
    shift_frames = int(round(shift_ms * rate / 1000.0))
    # Simulate "every sound happened shift_ms later in the same capture": the samples move later in the array
    # (onsets +shift frames) while the frame->QPC timeline (anchors) stays where it was.
    moved, _ = match_presses(presses, anchors, [o + shift_frames for o in onsets], rate)
    diffs = []
    last_frame = anchors[-1][0]
    for a, b in zip(base, moved):
        # presses outside the anchored timeline interpolate across gaps; only compare interior pairs
        if a["delta_ms"] is None or b["delta_ms"] is None:
            continue
        pf = a["press_frame"]
        if pf is None or pf < anchors[0][0] + int(0.05 * rate) or a["onset_frame"] is None or a["onset_frame"] + shift_frames > last_frame:
            continue
        diffs.append(b["delta_ms"] - a["delta_ms"])
    expect = shift_frames * 1000.0 / rate
    return {"ok": bool(diffs) and all(abs(d - expect) < 0.05 for d in diffs),
            "shift_ms_requested": shift_ms, "shift_ms_expected": expect,
            "n_compared": len(diffs), "diffs_ms": diffs[:5],
            "note": "offline: capture shifted by a whole number of frames; detector must move deltas by exactly that"}


# ---------------------------------------------------------------------------------------------- round drivers
def press_schedule(anchor_qpc, circles_ms, jitter_ms):
    targets = []
    for k, cms in enumerate(circles_ms):
        due = anchor_qpc + ms_to_ticks(cms - ANCHOR_MS + jitter_ms[k])
        targets.append(due)
    return targets


def run_presses(capture, client_pids, anchor_qpc, circles_ms, jitter_ms, verify_focus=None):
    """Send one Z press per circle. Returns press QPCs (None where focus could not be verified) + notes."""
    targets = press_schedule(anchor_qpc, circles_ms, jitter_ms)
    presses = []
    waits = []
    # Cursor convergence: a game cursor that starts away from centre only walks toward the parked OS cursor
    # over repeated syncs (shake-down: 6-10 press cycles). Run sync cycles every 50 ms before the first press.
    if targets:
        while qpc_now() < targets[0] - ms_to_ticks(400):
            sync_cursor_centre()
            time.sleep(0.045)
    for k, target in enumerate(targets):
        # focus check ~150 ms before the press, refocus if needed
        check_at = target - ms_to_ticks(150)
        while qpc_now() < check_at:
            if ticks_to_ms(target - qpc_now()) <= 160:
                break
            time.sleep(0.01)
        sync_cursor_centre()
        if verify_focus is not None:
            ok = verify_focus()
            waits.append(bool(ok))
        else:
            ok = True
        if not ok:
            presses.append(None)
            continue
        q = press_at(target)
        presses.append(q)
        time.sleep(0.030)
        send_key(SCAN_Z, True)
    return presses, {"focus_verified": sum(1 for w in waits if w), "focus_checks": len(waits)}


def stop_client(client):
    try:
        return [list(e) for e in client.stop()]
    except Exception as e:  # noqa: BLE001
        return [f"stop failed: {e}"]


def read_osu_rs_tier1(diag_dir, since_path_mtime=None):
    """Newest diag run file in diag_dir that holds a play with audio_latency; returns (record, path) or (None, None)."""
    import glob as _glob
    best = None
    for path in sorted(_glob.glob(os.path.join(diag_dir, "run-*.json")), key=os.path.getmtime):
        try:
            with open(path, encoding="utf-8") as f:
                d = json.load(f)
        except Exception:  # noqa: BLE001
            continue
        for play in d.get("plays", []):
            lat = play.get("audio_latency")
            if lat and lat.get("key_hits", 0) > 0:
                best = (play, path)
    return best if best else (None, None)


def wait_for_tier1(diag_dir, timeout_s=35.0):
    t0 = time.time()
    while time.time() - t0 < timeout_s:
        play, path = read_osu_rs_tier1(diag_dir)
        if play is not None:
            return play, path
        time.sleep(0.5)
    return None, None


def stage_os(map_info, run_dir):
    """Copy the testmap .osz into the round folder. Lazer consumes/moves the file it is handed on import
    (shake-down: the session osz vanished after the import launch), and osu-rs round 1 then found nothing."""
    import shutil
    dest = os.path.join(run_dir, "testmap.osz")
    if os.path.abspath(map_info["osz"]) != os.path.abspath(dest):
        shutil.copyfile(map_info["osz"], dest)
    return dest


def run_osu_rs_round(args, run_dir, circles_ms, jitter_ms, session_env, map_info):
    """One osu-rs round. Returns the round record (presses matched offline by the caller after capture stop)."""
    exe = args.osu_rs
    if not os.path.isfile(exe):
        raise RuntimeError(f"osu-rs exe not found: {exe}")
    settings = os.path.join(run_dir, "osu-rs-settings.json")
    config = {"schema": 2, "display_mode": "borderless", "frame_limit": "unlimited",
              "volume_master": 1.0, "volume_music": 0.28, "volume_hitsound": 1.0, "volume_effects": 1.0,
              "exclusive_audio": False}
    diag_dir = os.path.join(run_dir, "osu-rs-diag")
    os.makedirs(diag_dir, exist_ok=True)
    env = dict(session_env)
    # Pure ignores OSU_RS_SETTINGS: isolate every app-data root per round and seed both editions' settings files.
    core.isolate_app_data(env, os.path.join(run_dir, "osu-rs-env"), platform="windows")
    core.write_benchmark_settings(settings, config, env, platform="windows")
    env["OSU_RS_SETTINGS"] = settings
    env["OSU_RS_DIAG_DIR"] = diag_dir
    cmd = [exe, "loopback", "--pick", "1", "--osz", stage_os(map_info, run_dir),
           "--music-volume", "0.28", "--effects-volume", "1.0", "--volume", "1.0",
           "--no-fail-practice", "--skin", "argon", "--display", "borderless"]
    rec = {"client": "osu-rs", "cmd": cmd, "settings": settings}
    capture = LoopbackCapture()
    client = None
    try:
        capture.start()
        rec["capture"] = capture.info()
        arm_frame = capture.frame_count()
        log_path = os.path.join(run_dir, "osu-rs-stdout.log")
        out_f = open(log_path, "w", encoding="utf-8", errors="replace")
        client = rb.Client(cmd, os.path.dirname(os.path.abspath(exe)), env, out_f, subprocess.STDOUT)
        rec["pid"] = client.pid
        # focus the window when it appears
        hwnd = None
        t_end = time.time() + 60
        while time.time() < t_end and hwnd is None:
            w = client.biggest_window()
            if w:
                hwnd = w[0]
                rb.focus(hwnd, client.pids())
                break
            if not client.alive():
                raise RuntimeError(f"osu-rs exited early ({client.exit_text()}); see {log_path}")
            time.sleep(0.25)
        if hwnd is None:
            raise RuntimeError("osu-rs window never appeared")
        park_cursor_centre()
        anchor_frame, anchor_qpc = wait_for_anchor(capture, arm_frame, timeout_s=90, min_delay_s=0.3)
        rec["anchor"] = {"frame": anchor_frame, "qpc": anchor_qpc}
        log(f"osu-rs: anchor at frame {anchor_frame}")

        def verify_focus():
            return rb.foreground_pid() in client.pids() or bool(rb.focus(hwnd, client.pids()))

        presses, pinfo = run_presses(capture, client.pids, anchor_qpc, circles_ms, jitter_ms, verify_focus)
        rec["press_qpc"] = presses
        rec["press_notes"] = pinfo
        # Tier-1 diag is written at play end / graceful exit; a job kill writes nothing. Give the play a few
        # seconds to end (results), then close the window we started (WM_CLOSE) so the process exits cleanly
        # and flushes; the job stop in the finally below is only the fallback.
        play, path = wait_for_tier1(diag_dir, timeout_s=12)
        if play is None:
            WM_CLOSE = 0x0010
            u32.PostMessageW(hwnd, WM_CLOSE, 0, 0)
            rec["closed_via"] = "WM_CLOSE to the client window"
            play, path = wait_for_tier1(diag_dir, timeout_s=15)
            t_end = time.time() + 5
            while time.time() < t_end and client.alive():
                time.sleep(0.25)
        if play is not None:
            rec["tier1"] = {"path": path, "audio_latency": play.get("audio_latency"),
                            "audio": play.get("audio"), "raw_input": play.get("raw_input"),
                            "outcome": play.get("outcome")}
        else:
            rec["tier1"] = {"error": "no diag file with keyed audio_latency after play end + WM_CLOSE"}
        mono, anchors, stats = capture.snapshot()
        rec["capture_stats"] = stats
        rec["capture_mono"] = mono
        rec["anchors"] = anchors
        return rec
    finally:
        capture.stop()
        if client:
            rec["ended_at_cleanup"] = stop_client(client)
            try:
                out_f.close()
            except Exception:  # noqa: BLE001
                pass


def lazer_import_map(args, map_info, run_dir):
    """One launch of the portable lazer with the .osz path as its argument (handleStartupImport), then quit it."""
    exe = os.path.join(args.lazer_dir, "osu!.exe")
    others = rb.other_osu_processes()
    if others:
        raise RuntimeError(f"another osu process is running ({others}); refusing to start lazer (single instance)")
    osz_copy = stage_os(map_info, run_dir)
    cmd = [exe, osz_copy]
    log(f"lazer: import launch with {osz_copy} (a copy: lazer consumes the file it is handed)")
    client = rb.Client(cmd, args.lazer_dir, os.environ.copy(), subprocess.DEVNULL, subprocess.DEVNULL)
    try:
        t0 = time.time()
        # import finishes in the background; give it a generous settle after the window appears
        w = None
        while time.time() - t0 < 90:
            w = client.biggest_window()
            if w and time.time() - t0 > 20:
                break
            if not client.alive():
                break
            time.sleep(0.5)
        time.sleep(8)
    finally:
        stop_client(client)


def run_lazer_round(args, run_dir, circles_ms, jitter_ms, map_info):
    exe = os.path.join(args.lazer_dir, "osu!.exe")
    if not os.path.isfile(exe):
        raise RuntimeError(f"portable lazer not found at {exe}")
    ini = os.path.join(args.lazer_dir, "framework.ini")
    game_ini = os.path.join(args.lazer_dir, "game.ini")
    if not os.path.isfile(ini):
        raise RuntimeError("no framework.ini next to osu!.exe: lazer would use %APPDATA%\\osu (never allowed); not started")
    others = rb.other_osu_processes()
    if others:
        raise RuntimeError(f"another osu process is running ({others}); lazer allows one instance")
    rec = {"client": "lazer"}
    capture = LoopbackCapture()
    client = None
    bk_f = os.path.join(run_dir, "lazer-framework.ini.bak")
    bk_g = os.path.join(run_dir, "lazer-game.ini.bak")
    try:
        rb.set_ini(ini, {"WindowMode": "Borderless", "FrameSync": "Unlimited"}, bk_f)
        if os.path.isfile(game_ini):
            rb.set_ini(game_ini, {"Skin": ARGON_SKIN_GUID}, bk_g)
        rec["notes"] = {"framework_before": rb.read_ini_keys(bk_f, {"WindowMode", "FrameSync", "AudioDevice", "AudioUseExperimentalWasapi", "VolumeUniversal", "VolumeMusic", "VolumeEffect"}),
                        "game_before_skin": rb.read_ini_keys(bk_g, {"Skin", "VolumeMusic", "HitsoundVolume", "AudioOffset"})}
        capture.start()
        rec["capture"] = capture.info()
        client = rb.Client([exe], args.lazer_dir, os.environ.copy(), subprocess.DEVNULL, subprocess.DEVNULL)
        rec["pid"] = client.pid
        t_launch = time.time()
        w = client.biggest_window()
        t_deadline = time.time() + 90
        while w is None and time.time() < t_deadline:
            if not client.alive():
                raise RuntimeError(f"lazer exited early ({client.exit_text()})")
            time.sleep(0.5)
            w = client.biggest_window()
        if w is None:
            raise RuntimeError("lazer window never appeared")
        hwnd = w[0]
        if not rb.focus(hwnd, client.pids()):
            raise RuntimeError("could not focus lazer")
        remain = t_launch + args.lazer_startup_wait - time.time()
        if remain > 0:
            time.sleep(remain)
        if rb.screen_lit_fraction() < 0.3:
            raise RuntimeError("screen reads black (GDI cannot see this window); refusing to send keys blind")
        keyer = rb.Keys(client.pids, lambda: (client.biggest_window() or (None,))[0], guard=rb.login_overlay_open)

        def close_panel():
            for _ in range(4):
                if not rb.login_overlay_open():
                    return
                keyer.tap("esc", closing=True)
                time.sleep(1.2)
            if rb.login_overlay_open():
                raise RuntimeError("sign-in panel would not close; not sending keys")

        close_panel()
        keyer.tap("p")            # logo: show buttons
        time.sleep(3.0)
        close_panel()
        keyer.tap("p")            # Play
        time.sleep(1.8)
        keyer.tap("p")            # Solo
        time.sleep(3.0)
        keyer.type_text("loopback")
        time.sleep(2.5)
        park_cursor_centre()
        arm_frame = capture.frame_count()
        keyer.tap("enter")        # plain Enter: play selected map (no autoplay)
        log("lazer: Enter sent, waiting for anchor")
        anchor_frame, anchor_qpc = wait_for_anchor(capture, arm_frame, timeout_s=90, min_delay_s=2.0, quiet_ms=150)
        rec["anchor"] = {"frame": anchor_frame, "qpc": anchor_qpc}
        log(f"lazer: anchor at frame {anchor_frame}")

        def verify_focus():
            return rb.foreground_pid() in client.pids() or bool(rb.focus(hwnd, client.pids()))

        presses, pinfo = run_presses(capture, client.pids, anchor_qpc, circles_ms, jitter_ms, verify_focus)
        rec["press_qpc"] = presses
        rec["press_notes"] = pinfo
        time.sleep(2.0)
        mono, anchors, stats = capture.snapshot()
        rec["capture_stats"] = stats
        rec["capture_mono"] = mono
        rec["anchors"] = anchors
        return rec
    finally:
        capture.stop()
        if client:
            rec["ended_at_cleanup"] = stop_client(client)
        if os.path.isfile(bk_f):
            rb.restore_ini(ini, bk_f)
        if os.path.isfile(bk_g):
            rb.restore_ini(game_ini, bk_g)


# ---------------------------------------------------------------------------------------------- wav dump
def write_capture_wav(path, mono, rate, channels_mono=1):
    os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
    pcm = np.clip(mono * 32767, -32768, 32767).astype(np.int16)
    with wave.open(path, "wb") as w:
        w.setnchannels(1)
        w.setsampwidth(2)
        w.setframerate(rate)
        w.writeframes(pcm.tobytes())
    return path


def finish_round(rec, out_dir, tag):
    mono = rec.pop("capture_mono", None)
    anchors = rec.pop("anchors", [])
    rate = rec.get("capture", {}).get("sample_rate", 48000)
    presses = rec.get("press_qpc") or []
    if mono is not None and len(mono) and anchors:
        onsets, det = find_onsets(mono, rate)
        matched, unmatched = match_presses(presses, anchors, onsets, rate)
        counted = [m for m in matched if m["index"] >= WARMUP_CIRCLES]
        rec["warmup_presses"] = [m for m in matched if m["index"] < WARMUP_CIRCLES]
        deltas = [m["delta_ms"] for m in counted if m["delta_ms"] is not None]
        rec["detector"] = det
        rec["n_onsets"] = len(onsets)
        rec["n_unmatched_onsets"] = len(unmatched)
        rec["presses"] = counted
        rec["stats_ms"] = summary_stats(deltas)
        rec["missed_presses"] = sum(1 for m in counted if m["delta_ms"] is None)
        wav_path = os.path.join(out_dir, "captures", f"{tag}.wav")
        write_capture_wav(wav_path, mono, rate)
        rec["capture_wav"] = wav_path
        rec["capture_wav_sha256"] = hashlib.sha256(open(wav_path, "rb").read()).hexdigest()
        rec["rig_planted_shift"] = planted_shift_check(mono, rate, anchors, presses)
    else:
        rec["stats_ms"] = {"n": 0}
        rec["missed_presses"] = len([p for p in presses if p is not None])
    rec.pop("press_qpc", None)
    # presses already carried inside matched records (press_qpc kept there)
    return rec


# ---------------------------------------------------------------------------------------------- main
def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--rounds", type=int, default=3)
    ap.add_argument("--presses", type=int, default=100)
    ap.add_argument("--out", default=None, help="results folder (default: new temp folder)")
    ap.add_argument("--osu-rs", default=os.path.join(REPO, "osu-rs.exe"))
    ap.add_argument("--lazer-dir", default=LAZER_DEFAULT_DIR)
    ap.add_argument("--clients", default="osu-rs,lazer", help="comma list: osu-rs, lazer")
    ap.add_argument("--seed", type=int, default=1234)
    ap.add_argument("--lazer-startup-wait", type=float, default=8)
    ap.add_argument("--skip-lazer-import", action="store_true", help="do not run the one-time lazer .osz import launch")
    ap.add_argument("--rig-check-only", action="store_true", help="only the planted-shift, silence and direct-play checks")
    ap.add_argument("--no-rig-check", action="store_true", help="skip the direct-play rig check (planted shift still runs per round)")
    args = ap.parse_args()

    clients = [c.strip() for c in args.clients.split(",") if c.strip()]
    bad = [c for c in clients if c not in ("osu-rs", "lazer")]
    if bad:
        raise SystemExit(f"unknown client(s): {bad}")
    set_max_presses(args.presses)

    out = os.path.abspath(args.out) if args.out else tempfile.mkdtemp(prefix="audio-loopback-")
    os.makedirs(out, exist_ok=True)
    tmp_root = tempfile.mkdtemp(prefix="osurs-loopback-env-")
    session_env = os.environ.copy()
    core.strip_private_env(session_env, ("OSU_RS_", "OSU_RENDER_"))
    core.isolate_app_data(session_env, tmp_root, platform="windows")
    session_env.update({
        "OSU_RS_NO_LAZER": "1",
        "OSU_RS_SONGS": os.path.join(tmp_root, "songs"),
        "OSU_RS_ASSETS": os.path.join(REPO, ".assets", "lazer"),
    })
    os.makedirs(session_env["OSU_RS_SONGS"], exist_ok=True)
    os.makedirs(session_env["APPDATA"], exist_ok=True)
    os.makedirs(session_env["LOCALAPPDATA"], exist_ok=True)

    map_info = build_testmap(os.path.join(out, "testmap", "loopback-tier2.osz"))
    rng = random.Random(args.seed)
    jitter_ms = [rng.uniform(-30, 30) for _ in range(args.presses + WARMUP_CIRCLES)]

    # Argon hitsound file the osu-rs side will use (resources dir), for the record
    argon_hitsound = None
    hs_path = os.path.join(REPO, ".assets", "lazer", "Samples.Gameplay.Argon.normal-hitnormal.wav")
    if os.path.isfile(hs_path):
        argon_hitsound = {"path": hs_path, "sha256": hashlib.sha256(open(hs_path, "rb").read()).hexdigest(),
                          "note": "osu-rs Argon built-in sample; lazer side is its embedded Argon resource "
                                  "(same skin name in both; capture waveforms are compared in the report)"}

    results = {
        "schema": 1,
        "tool": "tools/bench/audio_loopback.py",
        "date": dt.datetime.now(dt.timezone.utc).isoformat(),
        "method": {
            "tier": 2,
            "stimulus": "SendInput scan-code Z keydown at a QPC target; press QPC recorded just before SendInput",
            "observer": "WASAPI loopback of the default render endpoint (shared mode); per-packet device position + QPC; "
                        "frame time by linear interpolation between packets",
            "onset": "first frame at/above baseline + 2% of (peak-baseline) in the mono capture; events kept at >=15% of peak; "
                     "baseline = median |x| of the capture. Same rule for every capture and both clients.",
            "percentiles": "nearest-rank (audio-study-b section 4); p50/p95/p99/max/mean reported, raw per-press samples kept",
            "match_window_ms": 250,
            "jitter_ms": "uniform(-30,+30) per press index, seeded; does not lock to the audio period",
            "presses_per_round": args.presses,
            "circles": f"on a 30 px ring around centre 256,192 (golden-angle steps, so legacy stacking cannot move them; inside the CS 0 hit radius of the parked cursor) every {CIRCLE_STEP_MS} ms from {CIRCLE_START_MS} ms, OD 0, CS 0, HP 0, no mods, rate 1.0; {WARMUP_CIRCLES} warm-up circles before the counted ones, pressed but excluded",
            "anchor": f"click at {ANCHOR_MS} ms in the (otherwise silent) map audio; presses scheduled from its detected QPC",
        },
        "environment": {
            "pc": rb.pc_info(),
            "desktop": list(rb.desktop_size()),
            "qpc_freq": QPC_FREQ,
            "temp_env_root": tmp_root,
            "note": "osu-rs: OSU_RS_NO_LAZER=1, temp APPDATA/LOCALAPPDATA/SONGS, OSU_RS_ASSETS=<repo>/.assets/lazer, "
                    "shared audio (no --exclusive), borderless, frame_limit unlimited, volumes master 1.0/music 0.28/hitsound 1.0, "
                    "--no-fail-practice. lazer: portable copy only, Borderless/Unlimited via framework.ini (restored after), "
                    "Argon skin via game.ini Skin (restored after), music volume as in the portable game.ini (map audio is "
                    "silent except the anchor, so gameplay capture holds only hitsounds).",
        },
        "testmap": map_info,
        "argon_hitsound_osu_rs_side": argon_hitsound,
        "clients": {},
        "rounds": [],
    }

    def save():
        tmp = os.path.join(out, "audio-loopback-results.json.tmp")
        with open(tmp, "w") as f:
            json.dump(results, f, indent=2)
        os.replace(tmp, os.path.join(out, "audio-loopback-results.json"))

    # ---- rig checks first (planted shift needs a capture; direct play makes its own)
    rig = {}
    if not args.no_rig_check or args.rig_check_only:
        log("rig check: direct-play bursts through the loopback capture")
        cap = LoopbackCapture()
        try:
            cap.start()
            results["environment"]["capture_device"] = cap.info()
            if args.rig_check_only:
                rig["direct_play"] = rig_direct_play(cap)
                mono, anchors, _ = cap.snapshot()
                onsets, det = find_onsets(mono, cap.sample_rate)
                rig["silence_check"] = {"n_onsets_in_burst_capture": len(onsets), "detector": det,
                                        "note": "the capture holds the bursts themselves (loopback delivers no packets "
                                                "while the engine idles, so there is no long quiet stretch in this capture); "
                                                "silence is checked on synthetic zeros and on a between-burst slice"}
                z_onsets, _ = find_onsets(np.zeros(2 * cap.sample_rate), cap.sample_rate)
                rig["silence_check"]["n_onsets_synthetic_zeros_2s"] = len(z_onsets)
                between = np.concatenate([mono[o + int(0.150 * cap.sample_rate):o + int(0.350 * cap.sample_rate)]
                                          for o in onsets if o + int(0.350 * cap.sample_rate) < len(mono)]) if onsets else np.zeros(0)
                b_onsets, _ = find_onsets(between, cap.sample_rate) if len(between) else ([], {})
                rig["silence_check"]["n_onsets_between_bursts_150_350ms_after"] = len(b_onsets)
                # planted shift on this capture with synthetic presses 100 ms before each burst onset region:
                presses_q = []
                # use the direct-play deltas' presses reconstruction: presses unknown here; use onset-anchored presses
                presses_q = [int(round(frame_to_qpc(max(0, o - int(0.100 * cap.sample_rate)), anchors))) for o in onsets]
                rig["planted_shift"] = planted_shift_check(mono, cap.sample_rate, anchors, presses_q)
            else:
                rig["direct_play"] = rig_direct_play(cap)
        finally:
            cap.stop()
        results["rig_check"] = rig
        save()
        log(f"rig direct-play: {rig.get('direct_play', {}).get('stats')}")
        if args.rig_check_only:
            print(json.dumps(rig, indent=2))
            return 0

    for c in clients:
        exe = args.osu_rs if c == "osu-rs" else os.path.join(args.lazer_dir, "osu!.exe")
        results["clients"][c] = {"exe": rb.exe_identity(exe)}
    save()

    if "lazer" in clients and not args.skip_lazer_import:
        map_dir = os.path.join(out, "lazer-import")
        os.makedirs(map_dir, exist_ok=True)
        lazer_import_map(args, map_info, map_dir)
        results["environment"]["lazer_import"] = "launched portable lazer once with the .osz path argument; import runs at startup"
        save()

    orders = core.round_orders(clients, args.rounds)
    results["order"] = orders
    failures = []
    for r in range(args.rounds):
        for cname in orders[r]:
            run_dir = os.path.join(out, f"round{r + 1}-{cname}")
            os.makedirs(run_dir, exist_ok=True)
            log(f"round {r + 1}/{args.rounds}: {cname}")
            try:
                if cname == "osu-rs":
                    rec = run_osu_rs_round(args, run_dir, map_info["circles_ms"], jitter_ms, session_env, map_info)
                else:
                    rec = run_lazer_round(args, run_dir, map_info["circles_ms"], jitter_ms, map_info)
            except Exception as e:  # noqa: BLE001 - a failed round is recorded, never hidden
                failures.append({"client": cname, "round": r + 1, "reason": str(e)})
                log(f"round {r + 1} {cname} FAILED: {e}")
                results["rounds"].append({"client": cname, "round": r + 1, "failed": str(e)})
                save()
                continue
            rec["round"] = r + 1
            rec = finish_round(rec, out, f"round{r + 1}-{cname}")
            results["rounds"].append(rec)
            save()
            log(f"round {r + 1} {cname}: n={rec['stats_ms'].get('n')} p50={rec['stats_ms'].get('p50_ms')} "
                f"p95={rec['stats_ms'].get('p95_ms')} missed={rec.get('missed_presses')}")

    results["failures"] = failures

    # ---- pooled summaries + tier-1 residual
    pooled = {}
    for c in clients:
        deltas = []
        per_round = []
        for rec in results["rounds"]:
            if rec.get("client") == c and rec.get("stats_ms", {}).get("n"):
                ds = [p["delta_ms"] for p in rec.get("presses", []) if p.get("delta_ms") is not None]
                deltas += ds
                per_round.append({"round": rec.get("round"), **rec["stats_ms"], "missed_presses": rec.get("missed_presses")})
        pooled[c] = {"stats_ms": summary_stats(deltas), "per_round": per_round,
                     "n_presses_attempted": sum(1 for rec in results["rounds"] if rec.get("client") == c
                                                for p in rec.get("presses", []) if p.get("press_qpc") is not None),
                     "n_missed": sum(rec.get("missed_presses", 0) for rec in results["rounds"] if rec.get("client") == c)}
    results["pooled"] = pooled

    # rig error estimate from the direct-play spread + planted shift
    rig_err = {}
    dp = results.get("rig_check", {}).get("direct_play", {})
    if dp.get("stats", {}).get("n"):
        st = dp["stats"]
        rig_err["direct_play_spread_ms"] = {"p95_minus_p50": (st["p95_ms"] - st["p50_ms"]) if st.get("p95_ms") is not None else None,
                                           "iqr_note": "see direct_play deltas"}
    ps = results.get("rig_check", {}).get("planted_shift", {})
    if ps:
        rig_err["planted_shift"] = ps
    results["rig_error_estimate"] = rig_err

    # tier-1 residual for osu-rs
    t1_parts = []
    for rec in results["rounds"]:
        t1 = rec.get("tier1", {}).get("audio_latency") if isinstance(rec.get("tier1"), dict) else None
        if t1:
            t1_parts.append(t1)
    if t1_parts and pooled.get("osu-rs", {}).get("stats_ms", {}).get("p50_ms") is not None:
        def med(key, sub):
            vals = [t[key][sub] for t in t1_parts if t.get(key) and t[key].get(sub) is not None]
            return statistics.median(vals) if vals else None
        t2p50 = pooled["osu-rs"]["stats_ms"]["p50_ms"]
        res = {
            "tier2_p50_ms": t2p50,
            "tier1_total_p50_ms": med("total_ms", "p50_ms"),
            "tier1_mix_p50_ms": med("mix_ms", "p50_ms"),
            "tier1_device_p50_ms": med("device_ms", "p50_ms"),
            "tier1_input_p50_ms": med("input_ms", "p50_ms"),
            "tier1_game_p50_ms": med("game_ms", "p50_ms"),
            "tier1_device_block": t1_parts[-1].get("device"),
            "tier1_hit_counts": [t.get("hit_sound_counts") for t in t1_parts],
        }
        if res["tier1_total_p50_ms"] is not None:
            res["residual_tier2_minus_tier1_total_ms"] = t2p50 - res["tier1_total_p50_ms"]
        if res["tier1_mix_p50_ms"] is not None and res["tier1_device_p50_ms"] is not None:
            res["residual_tier2_minus_tier1_mix_device_ms"] = t2p50 - (res["tier1_mix_p50_ms"] + res["tier1_device_p50_ms"])
        res["note"] = ("Tier2-Tier1 residual = SendInput-to-raw-stamp segment + (real device delay - Windows-reported device "
                       "delay) + hitsound attack definition difference (Tier 1 stops at the sample's first frame as written, "
                       "Tier 2 at the 2%-of-peak crossing), per audio-study-b sections 3-4 and 6.")
        results["tier1_residual_osu_rs"] = res

    # chart slot (external.audio_latency_ms), value = pooled p50
    ext = {}
    for c in clients:
        st = pooled.get(c, {}).get("stats_ms", {})
        if st.get("p50_ms") is not None:
            ext[c] = {"value": st["p50_ms"],
                      "note": (f"Tier 2 WASAPI loopback, shared mode, {st['n']} presses: p50 {st['p50_ms']:.1f} ms, "
                               f"p95 {st.get('p95_ms')}, p99 {st.get('p99_ms')}, max {st.get('max_ms')}; "
                               f"missed {pooled[c].get('n_missed')}; file audio-loopback-results.json")}
    results["external_audio_latency_ms"] = ext
    save()
    print("=== pooled (Tier 2, nearest-rank) ===")
    for c in clients:
        st = pooled.get(c, {}).get("stats_ms", {})
        print(f"{c}: n={st.get('n')} p50={st.get('p50_ms')} p95={st.get('p95_ms')} p99={st.get('p99_ms')} max={st.get('max_ms')} "
              f"missed={pooled.get(c, {}).get('n_missed')}")
    print(f"results: {os.path.join(out, 'audio-loopback-results.json')}")
    return 0 if not failures else 2


if __name__ == "__main__":
    raise SystemExit(main())
