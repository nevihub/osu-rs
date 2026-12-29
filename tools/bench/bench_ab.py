"""Paired A/B benchmark rig for osu-rs builds (Windows, Python 3 standard library only).

Used by run_bench.py (`--ab`, `--workload`); see tools/bench/README.md. Each session alternates or randomizes two
builds of osu-rs on one named workload, records PresentMon, CPU, memory, page-fault, startup and audio numbers per run,
and compares them pair by pair with a 95 % interval.

Nothing here writes into the repo, %APPDATA%\\osu or stable's config. The OS settings it touches (process affinity of
the child, the power plan's maximum processor state) are put back when the run ends, also after an error.
"""
import atexit
import ctypes
import json
import math
import os
import random
import re
import statistics
import subprocess
import tempfile
import threading
import time
from ctypes import wintypes

import run_bench as rb

WORKLOADS = ("menu-idle", "song-browse", "play-dense", "cold-start", "warm-start", "map-switch")
# play-dense maps: search words that pick one difficulty in the lazer library (reference/maps holds the same maps as files)
DENSE_MAPS = {
    "long_hard": ("2020 Visual Novel Songs Compilation", 1),  # 2457 objects
    "stacks": ("Konna Inochi ga Nakereba Yudragen", 1),  # 953 objects, stacked sliders
    "gaster": ("gaster blaster", 1),  # the public benchmark's map: 998 circles, 719 sliders
}

# ---------------------------------------------------------------------------------------------- metric table
# key, label, direction (-1: lower is better, +1: higher), relative threshold, absolute threshold (the smallest
# difference worth acting on: the larger of the two counts), unit
METRICS = [
    ("missed_refresh_frames", "frames shown >= 2 refreshes", -1, 0.10, 2, "frames"),
    ("missed_refresh_pct", "  as % of displayed frames", -1, 0.10, 0.05, "%"),
    ("displayed_ms_p95", "displayed interval p95", -1, 0.03, 0.05, "ms"),
    ("displayed_ms_p99", "displayed interval p99", -1, 0.03, 0.05, "ms"),
    ("displayed_ms_p99_9", "displayed interval p99.9", -1, 0.05, 0.1, "ms"),
    ("present_to_display_ms_avg", "present-to-display avg", -1, 0.03, 0.05, "ms"),
    ("present_to_display_ms_p99", "present-to-display p99", -1, 0.05, 0.1, "ms"),
    ("avg_fps", "frames presented / s", +1, 0.02, 1.0, "fps"),
    ("cpu_pct_one_core", "CPU % of one core", -1, 0.03, 0.5, "%"),
    ("cpu_pct_machine", "CPU % of the machine", -1, 0.03, 0.1, "%"),
    ("private_mb_avg", "private bytes avg", -1, 0.02, 5, "MB"),
    ("private_mb_peak", "private bytes peak", -1, 0.02, 5, "MB"),
    ("working_set_mb_avg", "working set avg", -1, 0.02, 5, "MB"),
    ("working_set_mb_peak", "working set peak", -1, 0.02, 5, "MB"),
    ("page_faults", "page faults of the process", -1, 0.05, 50, "faults"),
    ("hard_page_reads_system", "hard page reads (system-wide)", -1, 0.10, 20, "reads"),
    ("first_menu_frame_ms", "first menu frame (process start)", -1, 0.05, 30, "ms"),
    ("first_interactive_ms", "interactive main menu (process start)", -1, 0.05, 50, "ms"),
    ("launch_to_first_present_ms", "launch to first present", -1, 0.05, 50, "ms"),
    ("first_gameplay_frame_ms", "first gameplay frame (run clock)", -1, 0.05, 50, "ms"),
    ("pick_to_first_frame_ms", "menu pick to first gameplay frame", -1, 0.05, 50, "ms"),
    ("pick_to_first_music_ms", "menu pick to first music sample", -1, 0.05, 50, "ms"),
    ("audio_max_callback_gap_ms", "audio max callback gap", -1, 0.10, 0.5, "ms"),
    ("audio_glitches", "audio glitches (underruns)", -1, 0.0, 1, "count"),
]
METRIC_KEYS = [m[0] for m in METRICS]
# which metrics each workload reports (others are left out of its table)
WORKLOAD_METRICS = {
    "menu-idle": [k for k in METRIC_KEYS if not k.startswith(("first_gameplay", "pick_to"))],
    "song-browse": [k for k in METRIC_KEYS if not k.startswith(("first_gameplay", "pick_to"))],
    "play-dense": [k for k in METRIC_KEYS if not k.startswith(("pick_to", "first_menu", "first_interactive"))],
    "cold-start": ["first_menu_frame_ms", "first_interactive_ms", "launch_to_first_present_ms", "page_faults",
                   "private_mb_peak", "working_set_mb_peak"],
    "warm-start": ["first_menu_frame_ms", "first_interactive_ms", "launch_to_first_present_ms", "page_faults",
                   "private_mb_peak", "working_set_mb_peak"],
    "map-switch": ["pick_to_first_frame_ms", "pick_to_first_music_ms", "first_gameplay_frame_ms", "private_mb_peak",
                   "working_set_mb_peak", "page_faults"],
}


# ---------------------------------------------------------------------------------------------- statistics
T975 = {1: 12.706, 2: 4.303, 3: 3.182, 4: 2.776, 5: 2.571, 6: 2.447, 7: 2.365, 8: 2.306, 9: 2.262, 10: 2.228,
        11: 2.201, 12: 2.179, 13: 2.160, 14: 2.145, 15: 2.131, 16: 2.120, 17: 2.110, 18: 2.101, 19: 2.093, 20: 2.086,
        21: 2.080, 22: 2.074, 23: 2.069, 24: 2.064, 25: 2.060, 26: 2.056, 27: 2.052, 28: 2.048, 29: 2.045, 30: 2.042}


def t_crit(df):
    if df in T975:
        return T975[df]
    return 2.021 if df <= 40 else 2.0 if df <= 60 else 1.98 if df <= 120 else 1.96


def interval_t(d):
    """95 % t-interval of the mean of the paired differences (valid for small n if the differences are roughly normal)."""
    n = len(d)
    if n < 2:
        return None
    m, sd = statistics.fmean(d), statistics.stdev(d)
    h = t_crit(n - 1) * sd / math.sqrt(n)
    return (m - h, m + h)


def interval_bootstrap(d, resamples=5000, seed=12345):
    """95 % percentile bootstrap interval of the median of the paired differences (needs about 8 pairs or more)."""
    n = len(d)
    if n < 2:
        return None
    rng = random.Random(seed)
    meds = sorted(statistics.median([d[rng.randrange(n)] for _ in range(n)]) for _ in range(resamples))
    return (meds[int(0.025 * resamples)], meds[int(0.975 * resamples) - 1])


def compare(a_vals, b_vals, direction, rel_thr, abs_thr, ci="t"):
    """Paired comparison of one metric. a_vals and b_vals are per pair (None when a run lacked the metric)."""
    pairs = [(a, b) for a, b in zip(a_vals, b_vals) if a is not None and b is not None]
    out = {"a": a_vals, "b": b_vals, "pairs_used": len(pairs)}
    if not pairs:
        out.update(verdict="n/a", note="no values")
        return out
    d = [b - a for a, b in pairs]
    med_a, med_b = statistics.median(a for a, _ in pairs), statistics.median(b for _, b in pairs)
    thr = max(abs(med_a) * rel_thr, abs_thr)
    iv = interval_bootstrap(d) if ci == "bootstrap" else interval_t(d)
    out.update(median_a=med_a, median_b=med_b, median_diff=statistics.median(d), threshold=thr,
               interval_method=ci, interval=list(iv) if iv else None)
    if iv is None:
        out.update(verdict="no clear difference", note="fewer than 2 pairs")
        return out
    lo, hi = iv
    excludes_zero = lo > 0 or hi < 0
    mid = statistics.median(d)
    if excludes_zero and abs(mid) >= thr:
        better = (mid < 0) == (direction < 0)
        out["verdict"] = "B better" if better else "B worse"
    else:
        out["verdict"] = "no clear difference"
    # the interval still reaches past the threshold on a side the verdict did not settle: more runs would decide
    reach = max(abs(lo), abs(hi))
    if out["verdict"] == "no clear difference" and reach >= thr:
        out["more_runs"] = True
    elif out["verdict"] != "no clear difference" and min(abs(lo), abs(hi)) < thr:
        out["more_runs"] = True
    else:
        out["more_runs"] = False
    return out


rb.gdi32.GetDeviceCaps.argtypes = [wintypes.HDC, ctypes.c_int]
rb.u32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


# ---------------------------------------------------------------------------------------------- OS state (restored)
def run_ps(script, timeout=60):
    try:
        r = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True, timeout=timeout)
        return r.stdout.strip()
    except Exception:
        return ""


def physical_core_masks():
    """Affinity mask of each physical core (all its hardware threads), in system order. [] when Windows will not say."""
    k32 = rb.k32
    k32.GetLogicalProcessorInformation.argtypes = [ctypes.c_void_p, ctypes.POINTER(wintypes.DWORD)]

    class SLPI(ctypes.Structure):  # SYSTEM_LOGICAL_PROCESSOR_INFORMATION, 64-bit layout
        _fields_ = [("ProcessorMask", ctypes.c_size_t), ("Relationship", wintypes.DWORD), ("Pad", ctypes.c_ubyte * 16)]

    n = wintypes.DWORD(0)
    k32.GetLogicalProcessorInformation(None, ctypes.byref(n))
    count = n.value // ctypes.sizeof(SLPI)
    if not count:
        return []
    buf = (SLPI * count)()
    if not k32.GetLogicalProcessorInformation(buf, ctypes.byref(n)):
        return []
    return [e.ProcessorMask for e in buf if e.Relationship == 0]


def own_affinity():
    k32 = rb.k32
    k32.GetCurrentProcess.restype = wintypes.HANDLE
    k32.GetProcessAffinityMask.argtypes = [wintypes.HANDLE, ctypes.POINTER(ctypes.c_size_t), ctypes.POINTER(ctypes.c_size_t)]
    k32.SetProcessAffinityMask.argtypes = [wintypes.HANDLE, ctypes.c_size_t]
    p, s = ctypes.c_size_t(), ctypes.c_size_t()
    k32.GetProcessAffinityMask(k32.GetCurrentProcess(), ctypes.byref(p), ctypes.byref(s))
    return p.value


def set_own_affinity(mask):
    return bool(rb.k32.SetProcessAffinityMask(rb.k32.GetCurrentProcess(), mask))


class CpuLimit:
    """--cpus N: the child inherits the bench script's affinity mask while it is spawned; the script's own mask is
    restored right after, so PresentMon and the script itself are not restricted."""

    def __init__(self, n):
        self.n, self.mask, self.info = n, None, None
        if n:
            cores = physical_core_masks()
            if not cores:
                raise SystemExit("--cpus: Windows did not report the physical cores")
            if n > len(cores):
                raise SystemExit(f"--cpus {n}: this PC has {len(cores)} physical cores")
            self.mask = 0
            for m in cores[:n]:
                self.mask |= m
            self.info = {"physical_cores_total": len(cores), "physical_cores_used": n, "mask": hex(self.mask),
                         "note": "first N cores in Windows order; on a hybrid CPU these are the first (usually performance) cores"}

    def spawn(self, popen_args, **kw):
        if not self.mask:
            return subprocess.Popen(popen_args, **kw)
        old = own_affinity()
        set_own_affinity(self.mask)
        try:
            return subprocess.Popen(popen_args, **kw)
        finally:
            set_own_affinity(old)


class PowerCap:
    """--cpu-cap PCT: the active plan's maximum processor state, set with powercfg and restored in finally/atexit.
    Needs no admin rights on most PCs; if powercfg refuses, the cap is skipped and the result says so."""

    def __init__(self, pct):
        self.pct, self.saved, self.active, self.note = pct, None, False, None
        if pct is None:
            return
        self.saved = self._read()
        if self.saved is None:
            self.note = "could not read the plan's maximum processor state; --cpu-cap skipped"
            self.pct = None
            return
        ac, dc = self.saved
        # a write of the current value proves the permission before anything is changed
        if not self._write(ac, dc):
            self.note = "powercfg refused to write the plan (needs admin here); --cpu-cap skipped"
            self.pct = None
            return
        atexit.register(self.restore)

    @staticmethod
    def _run(args):
        try:
            return subprocess.run(["powercfg"] + args, capture_output=True, text=True, timeout=30)
        except Exception:
            return None

    def _read(self):
        r = self._run(["/q", "SCHEME_CURRENT", "SUB_PROCESSOR", "PROCTHROTTLEMAX"])
        if not r or r.returncode != 0:
            return None
        vals = re.findall(r"Power Setting Index:\s*0x([0-9a-fA-F]+)", r.stdout)
        if len(vals) < 2:
            return None
        return int(vals[0], 16), int(vals[1], 16)

    def _write(self, ac, dc):
        for flag, v in (("/setacvalueindex", ac), ("/setdcvalueindex", dc)):
            r = self._run([flag, "SCHEME_CURRENT", "SUB_PROCESSOR", "PROCTHROTTLEMAX", str(v)])
            if not r or r.returncode != 0:
                return False
        r = self._run(["/setactive", "SCHEME_CURRENT"])
        return bool(r and r.returncode == 0)

    def apply(self):
        if self.pct is not None and self._write(self.pct, self.pct):
            self.active = True
        elif self.pct is not None:
            self.note = "powercfg refused to set the cap; skipped"
            self.pct = None

    def restore(self):
        if self.saved is not None and self.active:
            self._write(*self.saved)
            self.active = False


# ---------------------------------------------------------------------------------------------- environment
def refresh_hz():
    dc = rb.u32.GetDC(None)
    try:
        return rb.gdi32.GetDeviceCaps(dc, 116)  # VREFRESH
    finally:
        rb.u32.ReleaseDC(None, dc)


def environment(args):
    script = ("$c=Get-CimInstance Win32_Processor|Select-Object -First 1 Name,NumberOfCores,NumberOfLogicalProcessors;"
              "$g=@(Get-CimInstance Win32_VideoController|Select-Object Name,DriverVersion,CurrentHorizontalResolution,CurrentVerticalResolution,CurrentRefreshRate);"
              "$p=(powercfg /getactivescheme) -join ' ';$o=(Get-CimInstance Win32_OperatingSystem).Caption;"
              "@{cpu=$c;gpu=$g;power_plan=$p;os=$o}|ConvertTo-Json -Depth 4 -Compress")
    try:
        env = json.loads(run_ps(script) or "{}")
    except ValueError:
        env = {}
    w, h = rb.desktop_size()
    env["display"] = {"desktop": [w, h], "refresh_hz": refresh_hz(),
                      "mode_note": "osu-rs runs borderless at the desktop size (temp settings) unless --size / --windowed"}
    env["osu_rs"] = {"backend_requested": args.backend or "auto", "frame_limit": args.frame_limit,
                     "present_mode": "see each run (parsed from the game's 'adapter:' line)"}
    return env


# ---------------------------------------------------------------------------------------------- one osu-rs run
RX_INTERACTIVE = re.compile(r"startup: interactive main menu (\d+) ms")
RX_FIRST_MENU = re.compile(r"startup: first menu frame (\d+) ms")
RX_BUILT = re.compile(r"startup: main menu built at (\d+) ms")
RX_FIRST_PICK = re.compile(r"timing: first gameplay frame ([\d.]+) ms after the menu pick \(at (\d+) ms of the run\)")
RX_FIRST_MUSIC = re.compile(r"timing: first music sample ([\d.]+) ms after the menu pick")
RX_FIRST_RUN = re.compile(r"timing: first gameplay frame at (\d+) ms of the run")
RX_ADAPTER = re.compile(r"adapter: (.*) \((\w+)\), present mode: (\S+?), frame latency: (\d+)")
RX_AUDIO = re.compile(r"audio: callbacks (\d+), max callback gap ([\d.]+) ms")
RX_AUDIO_GLITCH = re.compile(r"audio: underruns (\d+)")  # printed once osu-audio counts them (see the README proposal)


class Output:
    """Reads the game's stdout on a thread; remembers when (perf_counter) each marker line arrived."""

    def __init__(self, stream):
        self.lines, self.marks, self.lock = [], {}, threading.Lock()
        self.t = threading.Thread(target=self._read, args=(stream,), daemon=True)
        self.t.start()

    def _read(self, stream):
        for line in stream:
            now = time.perf_counter()
            line = line.rstrip()
            with self.lock:
                self.lines.append(line)
                for key, rx in (("interactive", RX_INTERACTIVE), ("built", RX_BUILT), ("first_menu", RX_FIRST_MENU), ("first_pick", RX_FIRST_PICK),
                                ("first_run", RX_FIRST_RUN), ("first_music", RX_FIRST_MUSIC), ("adapter", RX_ADAPTER), ("audio", RX_AUDIO),
                                ("glitch", RX_AUDIO_GLITCH)):
                    m = rx.search(line)
                    if m and key not in self.marks:
                        self.marks[key] = (now, m.groups())

    def get(self, key):
        with self.lock:
            return self.marks.get(key)

    def text(self):
        with self.lock:
            return "\n".join(self.lines)


def browse_script(seconds, step_ms):
    """A repeatable song select scroll: solo (enter song select), then a fixed pseudo-random mix of scroll keys."""
    rng = random.Random(7)
    keys = ["down"] * 5 + ["up"] * 3 + ["pgdn"] * 2 + ["pgup", "right", "left"]
    n = int((seconds + 40) * 1000 / step_ms) + 20
    return ["solo"] + [rng.choice(keys) for _ in range(n)]


def workload_cmd(name, args, exe):
    """(command line, extra env, which marker opens the window)."""
    cmd = [exe, "--mute"]
    env = {}
    if args.backend:
        cmd += ["--backend", args.backend]
    if args.size:
        cmd += ["--windowed", "--size", args.size]
    if name in ("menu-idle", "cold-start", "warm-start"):
        return cmd, env, "interactive"
    if name == "song-browse":
        env["OSU_RS_MENU_SCRIPT_MS"] = str(args.step_ms)
        cmd += ["--menu-script", ",".join(browse_script(args.seconds, args.step_ms))]
        return cmd, env, "first_menu"  # the script skips the intro, so there is no 'interactive main menu' line
    words, pick = DENSE_MAPS[args.map]
    if name == "play-dense":
        cmd += words.split() + ["--pick", str(pick), "--auto"]
        if args.skin:
            cmd += ["--skin", args.skin]
        return cmd, env, "first_run"
    if name == "map-switch":
        # main menu -> song select -> Enter on the selected map (the menu script has no focused window to wait for, so no click is needed)
        # the game's own 400 ms step: at 60 ms the pick races the sound loader and osu-audio panics (see README)
        cmd += ["--menu-script", "solo,pgdn,pgup,enter"]
        if args.skin:
            cmd += ["--skin", args.skin]
        return cmd, env, "first_pick"
    raise SystemExit(f"unknown workload {name}")


def pmc_sample(handle):
    pmc = rb.PMC()
    pmc.cb = ctypes.sizeof(rb.PMC)
    if not rb.psapi.GetProcessMemoryInfo(handle, ctypes.byref(pmc), pmc.cb):
        return None
    return pmc.WorkingSetSize, pmc.PagefileUsage, pmc.PageFaultCount


class Sampler2:
    """Working set, private bytes (PagefileUsage), page-fault count and CPU time of one process, one sample per poll."""

    def __init__(self, pid):
        self.h = rb.open_proc(pid)
        self.samples = []

    def poll(self):
        if not self.h:
            return
        m, t = pmc_sample(self.h), rb.proc_times(self.h)
        if m and t:
            self.samples.append((time.perf_counter(), m[0], m[1], m[2], t[1]))

    def summary(self, logical_cores):
        s = self.samples
        if len(s) < 2:
            return {}
        wall, cpu = s[-1][0] - s[0][0], s[-1][4] - s[0][4]
        mb = 1048576.0
        return {"working_set_mb_avg": statistics.fmean(x[1] for x in s) / mb, "working_set_mb_peak": max(x[1] for x in s) / mb,
                "private_mb_avg": statistics.fmean(x[2] for x in s) / mb, "private_mb_peak": max(x[2] for x in s) / mb,
                "page_faults": s[-1][3] - s[0][3],
                "cpu_pct_one_core": 100.0 * cpu / wall if wall > 0 else None,
                "cpu_pct_machine": 100.0 * cpu / wall / logical_cores if wall > 0 else None}

    def close(self):
        if self.h:
            rb.k32.CloseHandle(self.h)


def hard_reads_counter(seconds):
    """System-wide hard page reads over the window (typeperf '\\Memory\\Page Reads/sec', 1 s samples, summed).
    Windows has no per-process hard-fault counter without a kernel ETW trace (admin)."""
    try:
        return subprocess.Popen(["typeperf", r"\Memory\Page Reads/sec", "-si", "1", "-sc", str(int(seconds))],
                                stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, text=True)
    except OSError:
        return None


def hard_reads_total(p):
    if not p:
        return None
    try:
        out = p.communicate(timeout=30)[0]
    except subprocess.TimeoutExpired:
        p.kill()
        return None
    vals = []
    for line in out.splitlines():
        parts = [x.strip().strip('"') for x in line.split('","')]
        if len(parts) == 2:
            try:
                vals.append(float(parts[1].strip('"')))
            except ValueError:
                pass
    return sum(vals) if vals else None


def analyse_csv(csv_path, t0, t1, refresh):
    """Displayed-interval statistics from a PresentMon 2.x CSV for frames that started in [t0, t1] (perf_counter s)."""
    import csv
    with open(csv_path, newline="", encoding="utf-8-sig", errors="replace") as f:
        rd = csv.DictReader(f)
        hdr = rd.fieldnames or []
        c_t = rb.pick_col(hdr, "CPUStartQPCTimeInMs", "CPUStartQPCTime", "TimeInSeconds")
        c_pres = rb.pick_col(hdr, "MsBetweenPresents", "FrameTime")
        c_disp = rb.pick_col(hdr, "MsBetweenDisplayChange")
        c_lat = rb.pick_col(hdr, "MsUntilDisplayed", "DisplayLatency")
        c_mode = rb.pick_col(hdr, "PresentMode")
        if not c_t or not c_pres:
            raise RuntimeError(f"unexpected PresentMon columns: {hdr}")
        rows = []
        for r in rd:
            try:
                rows.append((float(r[c_t]) / 1000.0, float(r[c_pres]), r.get(c_disp) if c_disp else None,
                             r.get(c_lat) if c_lat else None, r.get(c_mode) if c_mode else None))
            except (ValueError, KeyError, TypeError):
                continue
    out = {"csv_columns": {"time": c_t, "presents": c_pres, "displayed": c_disp, "latency": c_lat}}
    out["first_present_qpc_s"] = rows[0][0] if rows else None
    win = [r for r in rows if t0 <= r[0] <= t1]
    out["frames_in_window"] = len(win)

    def num(x):
        try:
            return float(x)
        except (TypeError, ValueError):
            return None

    pres = sorted(r[1] for r in win)
    if pres:
        avg = statistics.fmean(pres)
        out["avg_fps"] = 1000.0 / avg if avg > 0 else None
    disp = sorted(v for v in (num(r[2]) for r in win) if v is not None and v > 0)
    if disp:
        out["displayed_frames"] = len(disp)
        out["displayed_ms_p95"] = rb.percentile(disp, 95)
        out["displayed_ms_p99"] = rb.percentile(disp, 99)
        out["displayed_ms_p99_9"] = rb.percentile(disp, 99.9)
        if refresh:
            limit = 1.5 * 1000.0 / refresh
            missed = sum(1 for v in disp if v > limit)
            out["missed_refresh_frames"] = missed
            out["missed_refresh_pct"] = 100.0 * missed / len(disp)
    lat = sorted(v for v in (num(r[3]) for r in win) if v is not None and v >= 0)
    if lat:
        out["present_to_display_ms_avg"] = statistics.fmean(lat)
        out["present_to_display_ms_p99"] = rb.percentile(lat, 99)
    modes = {}
    for r in win:
        modes[r[4]] = modes.get(r[4], 0) + 1
    out["present_modes_in_window"] = modes
    return out


def close_window_gracefully(pid, wait=15):
    """WM_CLOSE to the game's windows, so it prints its run summary and writes its diagnostics; False if it did not end."""
    for hwnd, _, _ in rb.windows_of(pid):
        rb.u32.PostMessageW(hwnd, 0x0010, 0, 0)
    return True


def run_osurs(exe, workload, args, run_dir, label, cpu_limit, refresh):
    """One run. Returns {'metrics': {...}, 'detail': {...}}; raises rb.Skip when it cannot be measured."""
    os.makedirs(run_dir, exist_ok=True)
    exe = os.path.abspath(exe)
    if not os.path.isfile(exe):
        raise rb.Skip(f"exe not found: {exe}")
    settings = os.path.join(run_dir, "osu-rs-settings.json")
    config = {"schema": 2, "display_mode": "borderless", "frame_limit": args.frame_limit, "volume_master": 0.2,
              "volume_music": 0.28, "volume_effects": 1.0}
    base_env = os.environ.copy()
    env = os.environ.copy()
    # Pure ignores OSU_RS_SETTINGS and reads its profile under APPDATA/HOME/XDG: redirect every app-data root
    # into this run and seed both editions' actual settings files too, never the player's real profile.
    rb.core.strip_private_env(env, ("OSU_RS_", "OSU_RENDER_"))
    rb.core.isolate_app_data(env, os.path.join(run_dir, "osu-rs-env"), platform="windows")
    rb.core.preserve_lazer_readonly(env, base_env, platform="windows")
    rb.core.write_benchmark_settings(settings, config, env, platform="windows")
    env["OSU_RS_SETTINGS"] = settings
    env["OSU_RS_DIAG_DIR"] = os.path.join(run_dir, "diag")
    cmd, extra_env, marker = workload_cmd(workload, args, exe)
    env.update(extra_env)
    cold_note = None
    if workload == "cold-start":
        if args.cold_cmd:
            r = subprocess.run(args.cold_cmd, shell=True, capture_output=True, text=True, timeout=120)
            cold_note = f"cold: ran {args.cold_cmd!r} (exit {r.returncode}) before the start"
        else:
            cold_note = "warm only: flushing the OS file cache needs admin rights (pass --cold-cmd to run your own flush)"
    elif workload == "warm-start":
        cold_note = "warm: files read by an earlier run stay in the OS cache"
    start_only = workload in ("cold-start", "warm-start", "map-switch")
    csv_path = os.path.join(run_dir, "presentmon.csv")
    proc = pm = sampler = faults = job = None
    out = None
    detail = {"label": label, "exe": exe, "cmd": cmd[1:], "cache": cold_note}
    metrics = {}
    window_s = 0 if start_only else args.seconds
    try:
        job = rb.proctree.Job()  # the game and anything it starts live in this job; the finally ends it
        proc = job.spawn(cpu_limit.spawn, cmd, cwd=os.path.dirname(exe), env=env, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, bufsize=1)
        t_spawn = time.perf_counter()
        out = Output(proc.stdout)
        pid = proc.pid
        h = rb.open_proc(pid)
        creation_wall = rb.proc_times(h)[0] if h else time.time()
        if h:
            rb.k32.CloseHandle(h)
        creation = time.perf_counter() - (time.time() - creation_wall)
        pm = rb.start_capture(args, pid, csv_path, timed=args.startup_timeout + window_s + 60)
        # wait for the marker that opens the window (interactive menu, first gameplay frame, ...)
        deadline = time.time() + args.startup_timeout
        while time.time() < deadline and out.get(marker) is None:
            if proc.poll() is not None:
                raise rb.Skip(f"osu-rs exited with code {proc.returncode} before '{marker}'\n" + out.text()[-600:])
            time.sleep(0.1)
        got = out.get(marker)
        if got is None:
            raise rb.Skip(f"no '{marker}' line within {args.startup_timeout:.0f} s\n" + out.text()[-600:])
        if start_only:
            time.sleep(1.5)  # let PresentMon see the first frames and the game settle
            t0 = t1 = time.perf_counter()
        else:
            time.sleep(args.settle)
            sampler = Sampler2(pid)
            faults = hard_reads_counter(window_s + 1)
            t0 = time.perf_counter()
            while time.perf_counter() - t0 < window_s:
                if proc.poll() is not None:
                    raise rb.Skip("osu-rs exited during the window\n" + out.text()[-600:])
                sampler.poll()
                time.sleep(max(0.0, 1.0 - ((time.perf_counter() - t0) % 1.0)))
            sampler.poll()
            t1 = time.perf_counter()
            metrics.update(sampler.summary(os.cpu_count() or 1))
            metrics["hard_page_reads_system"] = hard_reads_total(faults)
            faults = None
        wl = rb.windows_of(pid)
        detail["window"] = list(max(wl, key=lambda x: x[2][0] * x[2][1])[2]) if wl else None
        if start_only:
            # memory of the start only: one sample now
            s2 = Sampler2(pid)
            s2.poll()
            if s2.samples:
                metrics["working_set_mb_peak"] = s2.samples[-1][1] / 1048576.0
                metrics["private_mb_peak"] = s2.samples[-1][2] / 1048576.0
                metrics["page_faults"] = s2.samples[-1][3]
            s2.close()
        # graceful end: the game prints its run summary (audio stats) and writes its diagnostics
        close_window_gracefully(pid)
        try:
            proc.wait(timeout=15)
            detail["ended"] = "closed by WM_CLOSE"
        except subprocess.TimeoutExpired:
            detail["ended"] = "killed by pid after 15 s"
    finally:
        if sampler:
            sampler.close()
        if job:
            job.kill()
            job.close()
        if out:
            time.sleep(0.3)
            with open(os.path.join(run_dir, "stdout.txt"), "w", encoding="utf-8") as f:
                f.write(out.text())
        if faults:
            faults.kill()
        if pm:
            try:
                pm.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                pm.kill()
            rb.stop_session(args)
    if not os.path.isfile(csv_path):
        raise rb.Skip("PresentMon wrote no CSV (ETW needs an elevated shell or the Performance Log Users group)")
    stats = analyse_csv(csv_path, t0, t1, refresh)
    detail.update({k: stats[k] for k in ("csv_columns", "frames_in_window", "present_modes_in_window") if k in stats})
    for k in METRIC_KEYS:
        if k in stats:
            metrics[k] = stats[k]
    if stats.get("first_present_qpc_s"):
        metrics["launch_to_first_present_ms"] = (stats["first_present_qpc_s"] - creation) * 1000.0
    m = out.get("interactive")
    if m:
        metrics["first_interactive_ms"] = float(m[1][0])
    m = out.get("first_menu")
    if m:
        metrics["first_menu_frame_ms"] = float(m[1][0])
    m = out.get("first_pick")
    if m:
        metrics["pick_to_first_frame_ms"] = float(m[1][0])
        metrics["first_gameplay_frame_ms"] = float(m[1][1])
    m = out.get("first_music")
    if m:
        metrics["pick_to_first_music_ms"] = float(m[1][0])
    m = out.get("first_run")
    if m:
        metrics["first_gameplay_frame_ms"] = float(m[1][0])
    m = out.get("audio")
    if m:
        metrics["audio_max_callback_gap_ms"] = float(m[1][1])
    m = out.get("glitch")
    if m:
        metrics["audio_glitches"] = float(m[1][0])
    m = out.get("adapter")
    if m:
        detail["gpu"] = {"adapter": m[1][0], "backend": m[1][1], "present_mode": m[1][2], "frame_latency": int(m[1][3])}
    return {"metrics": {k: metrics.get(k) for k in METRIC_KEYS}, "detail": detail}


# ---------------------------------------------------------------------------------------------- session
def fmt(v, unit=""):
    if v is None:
        return "n/a"
    if abs(v) >= 1000:
        return f"{v:,.0f}"
    if abs(v) >= 100:
        return f"{v:.1f}"
    return f"{v:.3g}" if abs(v) < 0.01 else f"{v:.2f}"


def table(workload, comparisons, ab):
    keys = WORKLOAD_METRICS[workload]
    if ab:
        head = ["metric", "A median", "B median", "B-A median", "95% interval", "verdict"]
    else:
        head = ["metric", "median", "min", "max"]
    rows = [head]
    labels = {m[0]: m for m in METRICS}
    for k in keys:
        c = comparisons.get(k)
        if c is None:
            continue
        lab = f"{labels[k][1]} [{labels[k][5]}]"
        if ab:
            if c["verdict"] == "n/a":
                rows.append([lab, "n/a", "n/a", "n/a", "n/a", "n/a"])
                continue
            iv = c.get("interval")
            ivs = f"[{fmt(iv[0])}, {fmt(iv[1])}]" if iv else "n/a"
            v = c["verdict"] + (" (more runs needed)" if c.get("more_runs") else "")
            rows.append([lab, fmt(c["median_a"]), fmt(c["median_b"]), fmt(c["median_diff"]), ivs, v])
        else:
            vals = [x for x in c["a"] if x is not None]
            rows.append([lab] + ([fmt(statistics.median(vals)), fmt(min(vals)), fmt(max(vals))] if vals else ["n/a"] * 3))
    w = [max(len(r[i]) for r in rows) for i in range(len(head))]
    lines = ["  ".join(c.ljust(w[i]) for i, c in enumerate(r)) for r in rows]
    lines.insert(1, "  ".join("-" * x for x in w))
    return "\n".join(lines)


def run_session(args):
    """The --ab / --workload entry point. Returns the path of the session JSON."""
    if args.workload not in WORKLOADS:
        raise SystemExit(f"--workload: one of {', '.join(WORKLOADS)}")
    ab = bool(args.ab)
    exes = {"A": args.ab[0], "B": args.ab[1]} if ab else {"A": args.exe or args.osu_rs}
    if any(rb.core.is_pure_binary(exe) for exe in exes.values()):
        raise SystemExit("--workload and --ab require Practice builds. Use --scenario for osu-pure.")
    out = rb.resolve_out(args.out, lambda: os.path.join(tempfile.gettempdir(), "osu-rs-bench"))
    stamp = time.strftime("%Y%m%d-%H%M%S")
    sess_dir = os.path.join(out, f"{stamp}-{args.workload}")
    os.makedirs(sess_dir, exist_ok=True)
    rb.log(f"session folder: {sess_dir}")
    cpu = CpuLimit(args.cpus)
    cap = PowerCap(args.cpu_cap)
    refresh = refresh_hz()
    env = environment(args)
    env["limits"] = {"cpus": cpu.info, "cpu_cap_pct": cap.pct, "cpu_cap_note": cap.note}
    rng = random.Random(args.seed)
    order, runs = [], []
    skipped = None
    try:
        cap.apply()
        if cap.pct is not None:
            env["limits"]["cpu_cap_applied"] = True
        for i in range(1, args.runs + 1):
            if ab:
                pair = ["A", "B"] if (i % 2 == 1 if args.order == "alternate" else rng.random() < 0.5) else ["B", "A"]
            else:
                pair = ["A"]
            for lab in pair:
                order.append(lab)
                rd = os.path.join(sess_dir, f"run{i:02d}-{lab}")
                rb.log(f"pair {i}/{args.runs}: {lab} ({exes[lab]})")
                try:
                    r = run_osurs(exes[lab], args.workload, args, rd, lab, cpu, refresh)
                except rb.Skip as e:
                    skipped = f"pair {i} {lab}: {e}"
                    rb.log("SKIPPED: " + str(e).splitlines()[0])
                    break
                r.update(pair=i, label=lab)
                runs.append(r)
                time.sleep(args.pause)
            if skipped:
                break
    finally:
        cap.restore()
    comps = {}
    for k, _lab, d, rel, ab_thr, _u in METRICS:
        if k not in WORKLOAD_METRICS[args.workload]:
            continue
        by = {"A": {}, "B": {}}
        for r in runs:
            by[r["label"]][r["pair"]] = r["metrics"].get(k)
        pairs = sorted(set(by["A"]) | set(by["B"]))
        if ab:
            comps[k] = compare([by["A"].get(p) for p in pairs], [by["B"].get(p) for p in pairs], d, rel, ab_thr, args.ci)
        else:
            comps[k] = {"a": [by["A"].get(p) for p in pairs]}
    text = table(args.workload, comps, ab)
    win = "" if args.workload in ("cold-start", "warm-start", "map-switch") else f", {args.seconds:.0f} s window"
    head = (f"workload {args.workload}, {args.runs} {'pairs' if ab else 'runs'}{win}; "
            f"display {env['display']['desktop'][0]}x{env['display']['desktop'][1]} @ {env['display']['refresh_hz']} Hz\n"
            f"order: {' '.join(order)}\n")
    if ab:
        head += f"A = {exes['A']}\nB = {exes['B']}\n"
    notes = [r["detail"].get("cache") for r in runs[:1] if r["detail"].get("cache")]
    if skipped:
        notes.append("STOPPED EARLY: " + skipped.splitlines()[0])
    if cap.note:
        notes.append(cap.note)
    if cap.pct is not None:
        notes.append(f"processor maximum state capped at {cap.pct} % for the session, restored afterwards")
    if args.cpus:
        notes.append(f"restricted to {args.cpus} physical core(s)")
    if "audio_glitches" in WORKLOAD_METRICS[args.workload] and all(r["metrics"].get("audio_glitches") is None for r in runs):
        notes.append("audio glitches: n/a (the game printed no underruns line, e.g. it was killed before its report; max callback gap is shown instead)")
    text = head + "\n" + text + ("\n\n" + "\n".join(notes) if notes else "") + "\n"
    session = {"schema": 1, "when": stamp, "workload": args.workload, "mode": "ab" if ab else "single",
               "args": {k: v for k, v in vars(args).items() if isinstance(v, (str, int, float, bool, list, type(None)))},
               "environment": env, "order": order, "exes": exes, "runs": runs, "comparisons": comps,
               "skipped": skipped, "notes": notes, "table": text}
    path = os.path.join(out, f"session-{stamp}-{args.workload}.json")
    with open(path, "w") as f:
        json.dump(session, f, indent=2)
    with open(os.path.join(out, f"session-{stamp}-{args.workload}.txt"), "w", encoding="utf-8") as f:
        f.write(text)
    print(text)
    print(f"session JSON: {path}")
    return path
