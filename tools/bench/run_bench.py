#!/usr/bin/env python3
"""Public benchmark: osu-rs vs osu!lazer vs osu! stable on one map (Windows, Python 3 standard library only).

Per client and run it records, over a fixed window of autoplay gameplay:
  * frame times from PresentMon 2.x (filtered by process id): avg, p50, p99, p99.9 of the time between presents,
    avg and p99 of the time from present to display;
  * working set (peak, average) and CPU % of one core (average), sampled once a second with Win32 calls
    (GetProcessMemoryInfo, GetProcessTimes) through ctypes;
  * launch time: process creation to the first present PresentMon saw.
Click-to-photon needs a hardware sensor and is reported as "not measured".

See tools/bench/README.md. Nothing here writes into the repo, lazer's %APPDATA%\\osu or stable's config files.
"""
import argparse
import csv
import ctypes
import datetime as dt
import json
import os
import statistics
import subprocess
import sys
import tempfile
import time
from ctypes import wintypes

REPO = os.path.abspath(os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", ".."))
DEFAULT_MAP = "gaster blaster"  # Toby Fox - Megalovania (Camellia Remix) [Gaster Blaster], set 1049699
CLIENTS = ("osu-rs", "lazer", "stable")
NOT_MEASURED = "not measured"

# ---------------------------------------------------------------------------------------------- win32 helpers
k32 = ctypes.WinDLL("kernel32", use_last_error=True)
u32 = ctypes.WinDLL("user32", use_last_error=True)
psapi = ctypes.WinDLL("psapi", use_last_error=True)

k32.OpenProcess.restype = wintypes.HANDLE
k32.OpenProcess.argtypes = [wintypes.DWORD, wintypes.BOOL, wintypes.DWORD]
k32.CloseHandle.argtypes = [wintypes.HANDLE]
k32.GetProcessTimes.argtypes = [wintypes.HANDLE] + [ctypes.POINTER(wintypes.FILETIME)] * 4
psapi.GetProcessMemoryInfo.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD]
u32.GetForegroundWindow.restype = wintypes.HWND
u32.GetWindowThreadProcessId.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.DWORD)]
u32.IsWindowVisible.argtypes = [wintypes.HWND]
u32.SetForegroundWindow.argtypes = [wintypes.HWND]
u32.GetWindowRect.argtypes = [wintypes.HWND, ctypes.POINTER(wintypes.RECT)]
u32.GetWindowTextW.argtypes = [wintypes.HWND, wintypes.LPWSTR, ctypes.c_int]
u32.GetWindowLongW.argtypes = [wintypes.HWND, ctypes.c_int]
WNDENUMPROC = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
u32.EnumWindows.argtypes = [WNDENUMPROC, wintypes.LPARAM]

u32.SetProcessDPIAware()  # real pixel sizes for window and desktop

PROCESS_QUERY_LIMITED = 0x1000
PROCESS_VM_READ = 0x10


class PMC(ctypes.Structure):
    _fields_ = [("cb", wintypes.DWORD), ("PageFaultCount", wintypes.DWORD),
                ("PeakWorkingSetSize", ctypes.c_size_t), ("WorkingSetSize", ctypes.c_size_t),
                ("QuotaPeakPagedPoolUsage", ctypes.c_size_t), ("QuotaPagedPoolUsage", ctypes.c_size_t),
                ("QuotaPeakNonPagedPoolUsage", ctypes.c_size_t), ("QuotaNonPagedPoolUsage", ctypes.c_size_t),
                ("PagefileUsage", ctypes.c_size_t), ("PeakPagefileUsage", ctypes.c_size_t)]


def ft_to_int(ft):
    return (ft.dwHighDateTime << 32) | ft.dwLowDateTime


def proc_times(handle):
    """(creation, cpu_seconds) of a process handle; creation as Unix epoch seconds."""
    c, e, k, u = (wintypes.FILETIME() for _ in range(4))
    if not k32.GetProcessTimes(handle, ctypes.byref(c), ctypes.byref(e), ctypes.byref(k), ctypes.byref(u)):
        return None
    creation = (ft_to_int(c) - 116444736000000000) / 1e7
    return creation, (ft_to_int(k) + ft_to_int(u)) / 1e7


def working_set(handle):
    pmc = PMC()
    pmc.cb = ctypes.sizeof(PMC)
    if not psapi.GetProcessMemoryInfo(handle, ctypes.byref(pmc), pmc.cb):
        return None
    return pmc.WorkingSetSize, pmc.PeakWorkingSetSize


def open_proc(pid):
    return k32.OpenProcess(PROCESS_QUERY_LIMITED | PROCESS_VM_READ, False, pid)


def windows_of(pid):
    """Visible top-level windows of a process: [(hwnd, title, (w, h))]."""
    found = []

    def cb(hwnd, _):
        p = wintypes.DWORD()
        u32.GetWindowThreadProcessId(hwnd, ctypes.byref(p))
        if p.value == pid and u32.IsWindowVisible(hwnd):
            r = wintypes.RECT()
            u32.GetWindowRect(hwnd, ctypes.byref(r))
            buf = ctypes.create_unicode_buffer(256)
            u32.GetWindowTextW(hwnd, buf, 256)
            w, h = r.right - r.left, r.bottom - r.top
            if w > 100 and h > 100:
                found.append((hwnd, buf.value, (w, h)))
        return True

    u32.EnumWindows(WNDENUMPROC(cb), 0)
    return found


def foreground_pid():
    p = wintypes.DWORD()
    u32.GetWindowThreadProcessId(u32.GetForegroundWindow(), ctypes.byref(p))
    return p.value


def focus(hwnd, pid):
    """Try to bring the window to the front (Alt tap trick); True when the foreground window is the client's."""
    for _ in range(3):
        if foreground_pid() == pid:
            return True
        u32.keybd_event(0x12, 0, 0, 0)  # Alt down/up lets SetForegroundWindow through
        u32.keybd_event(0x12, 0, 2, 0)
        u32.SetForegroundWindow(hwnd)
        time.sleep(0.3)
    return foreground_pid() == pid


gdi32 = ctypes.WinDLL("gdi32", use_last_error=True)
u32.GetDC.restype = wintypes.HDC
u32.GetDC.argtypes = [wintypes.HWND]
u32.ReleaseDC.argtypes = [wintypes.HWND, wintypes.HDC]
gdi32.GetPixel.restype = wintypes.COLORREF
gdi32.GetPixel.argtypes = [wintypes.HDC, ctypes.c_int, ctypes.c_int]


def login_overlay_open():
    """Lazer shows its account panel once per session when nobody is signed in, and the panel grabs the keyboard.
    Its purple Sign in button spans about 74-99 % of the width at 40 % of the height; saturated purple at two of three
    points there means the panel is open.
    Typing while it is open would type into the sign-in field, so every key send is preceded by this check."""
    w, h = desktop_size()
    dc = u32.GetDC(None)
    try:
        px = [gdi32.GetPixel(dc, int(w * fx), int(h * 0.40)) for fx in (0.78, 0.86, 0.95)]
    finally:
        u32.ReleaseDC(None, dc)
    hits = 0
    for c in px:
        r, g, b = c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF
        hits += b > 150 and r < 140 and g < 110 and b - g > 80
    return hits >= 2


def stable_options_open():
    """Stable starts with the Options panel open on its Sign In form when nobody is signed in. Its teal Sign In button
    (about 15,131,164) fills the left strip at 71 % of the height; two of three matching points mean the panel is open.
    No key is sent while it is open, except Escape to close it."""
    w, h = desktop_size()
    dc = u32.GetDC(None)
    try:
        px = [gdi32.GetPixel(dc, int(w * fx), int(h * 0.716)) for fx in (0.13, 0.234, 0.31)]
    finally:
        u32.ReleaseDC(None, dc)
    hits = 0
    for c in px:
        r, g, b = c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF
        hits += abs(r - 15) < 25 and abs(g - 131) < 25 and abs(b - 164) < 25
    return hits >= 2


# SendInput with scan codes (games read scan codes, not virtual keys).
class KEYBDINPUT(ctypes.Structure):
    _fields_ = [("wVk", wintypes.WORD), ("wScan", wintypes.WORD), ("dwFlags", wintypes.DWORD),
                ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class MOUSEINPUT(ctypes.Structure):  # only here so the union has the right size
    _fields_ = [("dx", wintypes.LONG), ("dy", wintypes.LONG), ("mouseData", wintypes.DWORD),
                ("dwFlags", wintypes.DWORD), ("time", wintypes.DWORD), ("dwExtraInfo", ctypes.c_size_t)]


class INPUT(ctypes.Structure):
    class _U(ctypes.Union):
        _fields_ = [("ki", KEYBDINPUT), ("mi", MOUSEINPUT)]
    _anonymous_ = ("u",)
    _fields_ = [("type", wintypes.DWORD), ("u", _U)]


u32.SendInput.argtypes = [wintypes.UINT, ctypes.POINTER(INPUT), ctypes.c_int]
SC = {"enter": 0x1C, "ctrl": 0x1D, "space": 0x39, "esc": 0x01, "backspace": 0x0E,
      **{c: s for c, s in zip("qwertyuiop", range(0x10, 0x1A))},
      **{c: s for c, s in zip("asdfghjkl", range(0x1E, 0x27))},
      **{c: s for c, s in zip("zxcvbnm", range(0x2C, 0x33))},
      **{c: s for c, s in zip("1234567890", range(0x02, 0x0C))}}


class KeyAborted(Exception):
    pass


class Keys:
    """Sends keys to one process only: the foreground window is checked before every single key event."""

    def __init__(self, pid, hwnd_fn, guard=None):
        self.pid, self.hwnd_fn, self.guard = pid, hwnd_fn, guard  # guard() true: a sign-in field may have the focus

    def _check(self, closing=False):
        if self.guard and not closing and self.guard():
            raise KeyAborted("the sign-in panel is open; no key was sent")
        if foreground_pid() != self.pid:
            w = self.hwnd_fn()
            if not (w and focus(w, self.pid)):
                raise KeyAborted("client lost the focus; no key was sent")

    def _event(self, name, up, closing=False):
        self._check(closing)
        i = INPUT(type=1)
        i.ki = KEYBDINPUT(0, SC[name], 0x8 | (0x2 if up else 0), 0, 0)  # KEYEVENTF_SCANCODE (| KEYUP)
        u32.SendInput(1, ctypes.byref(i), ctypes.sizeof(INPUT))

    def tap(self, name, hold=0.05, closing=False):
        """closing=True: this key closes the sign-in panel, so the panel guard is skipped (the focus check is not)."""
        self._event(name, False, closing)
        time.sleep(hold)
        self._event(name, True, closing)
        time.sleep(0.05)

    def chord(self, mod, name):
        self._event(mod, False)
        time.sleep(0.08)
        self.tap(name)
        self._event(mod, True)

    def type_text(self, text):
        for ch in text.lower():
            self.tap("space" if ch == " " else ch, hold=0.03)
            time.sleep(0.04)


# ---------------------------------------------------------------------------------------------- misc helpers
def log(msg):
    print(f"[bench] {msg}", flush=True)


def percentile(sorted_vals, p):
    """Linear-interpolated percentile of a sorted list."""
    if not sorted_vals:
        return None
    k = (len(sorted_vals) - 1) * p / 100.0
    lo = int(k)
    hi = min(lo + 1, len(sorted_vals) - 1)
    return sorted_vals[lo] + (sorted_vals[hi] - sorted_vals[lo]) * (k - lo)


def desktop_size():
    return u32.GetSystemMetrics(0), u32.GetSystemMetrics(1)


def other_osu_processes():
    """Running osu! processes (lazer and stable are both osu!.exe): [(pid, name, path)] (PowerShell, read only)."""
    ps = "Get-Process | Where-Object { $_.ProcessName -eq 'osu!' } | ForEach-Object { \"$($_.Id)`t$($_.ProcessName)`t$($_.Path)\" }"
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True, timeout=30).stdout
    except Exception:
        return []
    rows = []
    for line in out.splitlines():
        parts = line.split("\t")
        if len(parts) >= 2 and parts[0].strip().isdigit():
            rows.append((int(parts[0]), parts[1], parts[2] if len(parts) > 2 else ""))
    return rows


def norm(p):
    return os.path.normcase(os.path.abspath(p)) if p else ""


def pick_col(header, *names):
    for n in names:
        if n in header:
            return n
    return None


def analyse_presents(csv_path, t0, t1):
    """Read a PresentMon CSV; frames starting in [t0, t1] (time.perf_counter seconds; PresentMon --qpc_time_ms shares that clock) give the frame statistics."""
    with open(csv_path, newline="", encoding="utf-8-sig", errors="replace") as f:
        rd = csv.DictReader(f)
        header = rd.fieldnames or []
        c_time = pick_col(header, "CPUStartQPCTimeInMs", "CPUStartQPCTime", "TimeInSeconds")
        c_between = pick_col(header, "MsBetweenPresents")
        c_disp = pick_col(header, "MsUntilDisplayed", "MsBetweenDisplayChange")
        c_until_render = pick_col(header, "MsUntilRenderComplete")
        if not c_time or not c_between:
            raise RuntimeError(f"unexpected PresentMon columns: {header}")
        rows = []
        for r in rd:
            try:
                rows.append((float(r[c_time]) / 1000.0, float(r[c_between]), r.get(c_disp), r.get("PresentMode")))
            except (ValueError, KeyError, AttributeError, TypeError):
                continue
    first_present = rows[0][0] if rows else None
    win = [r for r in rows if t0 <= r[0] <= t1]
    between = sorted(r[1] for r in win)
    disp = sorted(float(r[2]) for r in win if r[2] not in (None, "", "NA"))
    modes = {}
    for r in win:
        modes[r[3]] = modes.get(r[3], 0) + 1
    res = {"present_modes_in_window": modes, "first_present_qpc_s": first_present, "frames_total_in_csv": len(rows), "frames_in_window": len(win)}
    if between:
        res.update({
            "present_interval_ms": {"avg": statistics.fmean(between), "p50": percentile(between, 50),
                                    "p99": percentile(between, 99), "p99_9": percentile(between, 99.9),
                                    "max": between[-1]},
            "avg_fps": 1000.0 / statistics.fmean(between) if statistics.fmean(between) > 0 else None,
        })
    if disp:
        res["present_to_display_ms"] = {"avg": statistics.fmean(disp), "p99": percentile(disp, 99),
                                        "column": c_disp, "samples": len(disp)}
    else:
        res["present_to_display_ms"] = {"note": "no display latency in the CSV (windowed composition or column missing)", "column": c_disp}
    return res


class Sampler:
    """Once-a-second working set and CPU sampling of one process; call poll() in a loop."""

    def __init__(self, pid):
        self.h = open_proc(pid)
        self.samples = []  # (t, ws, peak, cpu_s)

    def poll(self):
        if not self.h:
            return
        ws, t = working_set(self.h), proc_times(self.h)
        if ws and t:
            self.samples.append((time.time(), ws[0], ws[1], t[1]))

    def summary(self):
        s = self.samples
        if len(s) < 2:
            return {"note": "too few samples"}
        wall = s[-1][0] - s[0][0]
        cpu = s[-1][3] - s[0][3]
        return {"working_set_mb_peak": max(x[2] for x in s) / 1048576.0,
                "working_set_mb_avg": statistics.fmean(x[1] for x in s) / 1048576.0,
                "cpu_percent_of_one_core_avg": 100.0 * cpu / wall if wall > 0 else None,
                "samples": len(s), "method": "ctypes GetProcessMemoryInfo + GetProcessTimes, 1 s"}

    def close(self):
        if self.h:
            k32.CloseHandle(self.h)


def kill_pid(pid):
    """Stop one process tree we started (by PID)."""
    subprocess.run(["taskkill", "/PID", str(pid), "/T", "/F"], capture_output=True, timeout=30)


def read_ini_keys(path, wanted):
    """Only the wanted keys of an ini/cfg file (the files may hold credentials, so nothing else is read out)."""
    out = {}
    try:
        with open(path, "r", encoding="utf-8", errors="replace") as f:
            for line in f:
                k, sep, v = line.partition("=")
                if sep and k.strip() in wanted:
                    out[k.strip()] = v.strip()
    except OSError as e:
        out["_error"] = str(e)
    return out


# ---------------------------------------------------------------------------------------------- clients
class Skip(Exception):
    pass


def session_name():
    return f"osurs-bench-{os.getpid()}"


def stop_session(args):
    """End our own ETW trace session (a PresentMon that was killed leaves it running; 64 sessions is the system limit)."""
    subprocess.run([args.presentmon, "--terminate_existing_session", "--session_name", session_name()], capture_output=True, timeout=30)


def start_capture(args, pid, csv_path, timed):
    session = session_name()
    cmd = [args.presentmon, "--process_id", str(pid), "--output_file", csv_path, "--qpc_time_ms", "--no_console_stats",
           "--session_name", session, "--stop_existing_session", "--terminate_on_proc_exit",
           "--timed", str(int(timed)), "--terminate_after_timed"]
    return subprocess.Popen(cmd, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)


def wait_window(proc, timeout):
    t_end = time.time() + timeout
    while time.time() < t_end:
        if proc.poll() is not None:
            raise Skip(f"process exited early with code {proc.returncode}")
        w = windows_of(proc.pid)
        if w:
            return max(w, key=lambda x: x[2][0] * x[2][1])
        time.sleep(0.5)
    raise Skip(f"no window within {timeout:.0f} s")


def run_one(name, args, run_dir, idx):
    """One run of one client. Returns the result dict. Raises Skip when the client cannot be driven."""
    res = {"client": name, "run": idx}
    env = os.environ.copy()
    cwd, cmd, keys_plan = None, None, None
    extra_notes = {}
    seconds = args.seconds
    if name == "osu-rs":
        exe = args.osu_rs
        if not os.path.isfile(exe):
            raise Skip(f"osu-rs exe not found: {exe} (build with cargo build --release -p osu-app, or pass --osu-rs)")
        settings = os.path.join(run_dir, "osu-rs-settings.json")
        with open(settings, "w") as f:
            json.dump({"schema": 2, "display_mode": "borderless", "frame_limit": "unlimited", "volume_master": 0.2,
                       "volume_music": 0.28, "volume_effects": 1.0}, f)
        env["OSU_RS_SETTINGS"] = settings
        env["OSU_RS_DIAG_DIR"] = os.path.join(run_dir, "osu-rs-diag")
        cmd = [exe] + args.map_search.split() + ["--pick", str(args.osu_rs_pick), "--auto"]  # no --exit-after: it forces a window; the script stops osu-rs by pid
        if args.osu_rs_skin:
            cmd += ["--skin", args.osu_rs_skin]
        cwd = os.path.dirname(os.path.abspath(exe))
        extra_notes["settings"] = "temp settings file (borderless, unlimited); the user's settings.json is untouched"
    elif name == "lazer":
        lazer_dir = args.lazer_dir
        exe = os.path.join(lazer_dir, "osu!.exe")
        if not os.path.isfile(exe):
            raise Skip(f"portable lazer not found at {exe}")
        if not os.path.isfile(os.path.join(lazer_dir, "framework.ini")):
            raise Skip("no framework.ini next to osu!.exe: lazer would use %APPDATA%\\osu (never allowed); not started")
        others = [o for o in other_osu_processes() if o[0] != -1]
        if others:
            raise Skip("another osu process is running (" + ", ".join(f"{n}:{p}" for p, n, _ in others) + "); lazer allows one instance and would hand over to it")
        extra_notes["lazer_framework_ini_before"] = read_ini_keys(os.path.join(lazer_dir, "framework.ini"), {"WindowMode", "FrameSync", "ExecutionMode", "Renderer", "SizeFullscreen"})
        set_ini(os.path.join(lazer_dir, "framework.ini"), {"WindowMode": "Borderless", "FrameSync": "Unlimited"}, os.path.join(run_dir, "lazer-framework.ini.bak"))
        cmd, cwd = [exe], lazer_dir
        keys_plan = "lazer"
    elif name == "stable":
        exe = args.stable
        if not os.path.isfile(exe):
            raise Skip(f"osu! stable not found at {exe}")
        if other_osu_processes():
            raise Skip("an osu process is already running; close it first (the script only stops processes it started)")
        cfgs = [f for f in os.listdir(os.path.dirname(exe)) if f.startswith("osu!.") and f.endswith(".cfg") and f != "osu!.cfg"]
        cfg = read_ini_keys(os.path.join(os.path.dirname(exe), cfgs[0]), {"Fullscreen", "Width", "Height", "WidthFullscreen", "HeightFullscreen", "FrameSync", "CustomFrameLimit"}) if cfgs else {}
        extra_notes["stable_config_read_only"] = cfg
        if cfg.get("FrameSync", "").lower() not in ("u", "unlimited"):
            extra_notes["stable_instruction"] = "Set Options > Graphics > Frame limiter to Unlimited yourself; this script never edits osu!.<user>.cfg."
        if cfg.get("Fullscreen") == "0":
            extra_notes["stable_window_mode_instruction"] = ("stable is windowed per its config; for the public run pick Borderless or Fullscreen "
                                                             "in Options > Graphics yourself (this script never edits the cfg).")
        cmd, cwd = [exe], os.path.dirname(exe)
        keys_plan = "stable"
    else:
        raise Skip("unknown client")
    res["notes"] = extra_notes

    csv_path = os.path.join(run_dir, f"{name}-run{idx}.presentmon.csv")
    proc = None
    pm = None
    pm_out = ""
    sampler = None
    try:
        t_launch = time.time()
        proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        pid = proc.pid
        res["pid"] = pid
        log(f"{name}: started pid {pid}")
        # the capture runs from launch to the end, filtered by this pid; the window is cut afterwards by time
        pm = start_capture(args, pid, csv_path, timed=args.startup_timeout + 120 + seconds + 30)
        hwnd, title, size = wait_window(proc, 60)
        res["window"] = {"title": title, "size": list(size), "desktop": list(desktop_size())}
        hw = lambda: (windows_of(pid) or [(None,)])[0][0]
        if keys_plan:
            keyer = Keys(pid, hw, guard=login_overlay_open if name == "lazer" else stable_options_open)
            drive(name, args, keyer, hwnd, pid, proc, run_dir)
        else:
            time.sleep(args.osu_rs_load)
        time.sleep(args.settle)
        if proc.poll() is not None:
            raise Skip(f"{name} exited before the window started (code {proc.returncode})")
        sampler = Sampler(pid)
        t0 = time.perf_counter()
        t_end = t0 + seconds
        while time.perf_counter() < t_end:
            if proc.poll() is not None:
                raise Skip(f"{name} exited during the window")
            sampler.poll()
            time.sleep(max(0.0, 1.0 - ((time.perf_counter() - t0) % 1.0)))
        t1 = time.perf_counter()
        sampler.poll()
        res["memory_cpu"] = sampler.summary()
        res["window_seconds"] = t1 - t0
        h = open_proc(pid)
        # process creation (FILETIME) moved onto the perf_counter clock
        creation = (proc_times(h)[0] if h else t_launch)
        creation = time.perf_counter() - (time.time() - creation)
        if h:
            k32.CloseHandle(h)
        res["foreground_at_end"] = foreground_pid() == pid
        wl = windows_of(pid)
        res["window_at_end"] = {"size": list(max(wl, key=lambda x: x[2][0] * x[2][1])[2]) if wl else None}
    finally:
        if sampler:
            sampler.close()
        if proc and proc.poll() is None:
            kill_pid(proc.pid)  # our own PID only
        if pm:
            try:
                pm_out = pm.communicate(timeout=30)[0]
            except subprocess.TimeoutExpired:
                kill_pid(pm.pid)
            stop_session(args)
        if name == "lazer":
            restore_ini(os.path.join(args.lazer_dir, "framework.ini"), os.path.join(run_dir, "lazer-framework.ini.bak"))
    if not os.path.isfile(csv_path):
        raise Skip("PresentMon wrote no CSV: " + (pm_out or "").strip()[:300] + " (ETW needs an elevated shell or Performance Log Users)")
    stats = analyse_presents(csv_path, t0, t1)
    res.update(stats)
    if stats.get("first_present_qpc_s"):
        res["launch_to_first_present_s"] = stats["first_present_qpc_s"] - creation
    res["click_to_photon"] = NOT_MEASURED
    return res


def set_ini(path, values, backup):
    """Set keys in lazer's portable framework.ini (a copy is kept so it is restored after the run)."""
    with open(path, "r", encoding="utf-8", errors="replace", newline="") as f:
        text = f.read()
    with open(backup, "w", encoding="utf-8", newline="") as f:
        f.write(text)
    lines, done = [], set()
    for line in text.splitlines(keepends=True):
        k = line.partition("=")[0].strip()
        if k in values:
            nl = "\r\n" if line.endswith("\r\n") else "\n"
            lines.append(f"{k} = {values[k]}{nl}")
            done.add(k)
        else:
            lines.append(line)
    for k, v in values.items():
        if k not in done:
            lines.append(f"{k} = {v}\n")
    with open(path, "w", encoding="utf-8", newline="") as f:
        f.writelines(lines)


def restore_ini(path, backup):
    if os.path.isfile(backup):
        with open(backup, "r", encoding="utf-8", newline="") as f:
            text = f.read()
        with open(path, "w", encoding="utf-8", newline="") as f:
            f.write(text)


def drive(name, args, keyer, hwnd, pid, proc, run_dir):
    """Unattended start of autoplay in lazer or stable with key presses (focus checked before every key)."""
    try:
        time.sleep(args.startup_wait[name])
        ws = windows_of(pid)  # stable's first window is a small loading window; take the biggest one now
        if not ws:
            raise Skip(f"{name}: no window after the startup wait")
        hwnd = max(ws, key=lambda x: x[2][0] * x[2][1])[0]
        if not focus(hwnd, pid):
            raise Skip(f"{name}: could not get the focus; not sending keys")
        shot(args, run_dir, "1-before-keys")
        log(f"{name}: sending menu keys")
        panel = login_overlay_open if name == "lazer" else stable_options_open

        def close_panel():
            """Escape only while the sign-in panel is seen open (never types into it)."""
            for _ in range(4):
                if not panel():
                    return
                keyer.tap("esc", closing=True)
                time.sleep(1.2)
            if panel():
                raise Skip(f"{name}: could not close the sign-in panel; not sending keys")

        close_panel()
        if name == "lazer":
            # first key shows the buttons (logo click); the account panel opens half a second later when nobody is
            # signed in; then P = Play, P = Solo (ButtonSystem hotkeys)
            keyer.tap("p")
            time.sleep(3.0)
            close_panel()
            shot(args, run_dir, "1b-menu")
            for _ in range(2):
                keyer.tap("p")
                time.sleep(1.8)
        else:
            # stable: P opens the buttons, P = Play, P = Solo
            for _ in range(3):
                keyer.tap("p")
                time.sleep(1.8)
        time.sleep(3.0)  # song select opens
        shot(args, run_dir, "2-song-select")
        keyer.type_text(args.map_search)
        time.sleep(2.5)
        shot(args, run_dir, "3-searched")
        log(f"{name}: Ctrl+Enter (play with autoplay)")
        keyer.chord("ctrl", "enter")
        time.sleep(args.play_wait[name])
        shot(args, run_dir, "4-playing")
    except KeyAborted as e:
        raise Skip(str(e))


def shot(args, run_dir, tag):
    """Debug aid (--shots): a screenshot of the primary screen into the run folder (outside the repo)."""
    if not args.shots:
        return
    path = os.path.join(run_dir, f"shot-{tag}.png")
    ps = ("Add-Type -AssemblyName System.Windows.Forms,System.Drawing;"
          "$b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds;$m=New-Object System.Drawing.Bitmap $b.Width,$b.Height;"
          "$g=[System.Drawing.Graphics]::FromImage($m);$g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size);"
          f"$m.Save('{path}')")
    subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, timeout=60)


def summarize(results):
    out = {}
    for name in CLIENTS:
        runs = [r for r in results if r["client"] == name and "present_interval_ms" in r]
        if not runs:
            continue

        def med(path):
            vals = []
            for r in runs:
                v = r
                for p in path:
                    v = v.get(p) if isinstance(v, dict) else None
                if isinstance(v, (int, float)):
                    vals.append(v)
            return statistics.median(vals) if vals else None

        out[name] = {"runs": len(runs),
                     "frame_ms_avg": med(["present_interval_ms", "avg"]), "frame_ms_p50": med(["present_interval_ms", "p50"]),
                     "frame_ms_p99": med(["present_interval_ms", "p99"]), "frame_ms_p99_9": med(["present_interval_ms", "p99_9"]),
                     "avg_fps": med(["avg_fps"]),
                     "present_to_display_ms_avg": med(["present_to_display_ms", "avg"]),
                     "present_to_display_ms_p99": med(["present_to_display_ms", "p99"]),
                     "working_set_mb_peak": med(["memory_cpu", "working_set_mb_peak"]),
                     "working_set_mb_avg": med(["memory_cpu", "working_set_mb_avg"]),
                     "cpu_percent_of_one_core_avg": med(["memory_cpu", "cpu_percent_of_one_core_avg"]),
                     "launch_to_first_present_s": med(["launch_to_first_present_s"]),
                     "click_to_photon": NOT_MEASURED}
    return out


def main():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--clients", default=",".join(CLIENTS), help="comma list of: osu-rs, lazer, stable")
    ap.add_argument("--runs", type=int, default=5, help="runs per client (the summary is the median)")
    ap.add_argument("--seconds", type=float, default=60, help="measured gameplay window")
    ap.add_argument("--out", default=None, help="output folder (default: a new temp folder; with --workload or --ab: %%TEMP%%\\osu-rs-bench; never inside the repo)")
    ap.add_argument("--map-search", default=DEFAULT_MAP, help="search words that select the map in every client")
    ap.add_argument("--osu-rs", default=os.path.join(REPO, "osu-rs.exe"))
    ap.add_argument("--osu-rs-pick", type=int, default=1, help="osu-rs --pick N for the search words")
    ap.add_argument("--osu-rs-skin", default="argon", help="osu-rs --skin (empty: the library's selected skin)")
    ap.add_argument("--osu-rs-load", type=float, default=8, help="seconds osu-rs needs to load before the settle time")
    ap.add_argument("--lazer-dir", default="V:/lazer-bench/pkg/lib/app", help="portable lazer folder (has framework.ini)")
    ap.add_argument("--stable", default=r"C:\Games\osu!\osu!.exe")
    ap.add_argument("--presentmon", default=os.path.join(REPO, ".tools", "presentmon", "PresentMon.exe"))
    ap.add_argument("--settle", type=float, default=5, help="seconds after gameplay starts before the window opens")
    ap.add_argument("--startup-timeout", type=float, default=60)
    ap.add_argument("--lazer-startup-wait", type=float, default=14)
    ap.add_argument("--stable-startup-wait", type=float, default=12)
    ap.add_argument("--shots", action="store_true", help="debug: save screenshots of the key steps into the run folder")
    ap.add_argument("--lazer-play-wait", type=float, default=9, help="seconds from Ctrl+Enter to gameplay (loader)")
    ap.add_argument("--stable-play-wait", type=float, default=6)
    grp = ap.add_argument_group("paired A/B rig (tools/bench/README.md)")
    grp.add_argument("--ab", nargs=2, metavar=("EXE_A", "EXE_B"), help="alternate two osu-rs builds on --workload and compare them pair by pair")
    grp.add_argument("--workload", default=None, help="menu-idle, song-browse, play-dense, cold-start, warm-start, map-switch (one osu-rs build via --exe, or two via --ab)")
    grp.add_argument("--exe", default=None, help="the osu-rs build for a --workload run without --ab (default --osu-rs)")
    grp.add_argument("--order", choices=("alternate", "random"), default="alternate", help="which build of a pair goes first")
    grp.add_argument("--seed", type=int, default=1, help="seed of --order random")
    grp.add_argument("--ci", choices=("t", "bootstrap"), default="t", help="95%% interval of the paired differences (bootstrap needs about 8 pairs)")
    grp.add_argument("--map", choices=("long_hard", "stacks", "gaster"), default="long_hard", help="play-dense map")
    grp.add_argument("--cpus", type=int, default=None, help="restrict osu-rs to the first N physical cores (affinity)")
    grp.add_argument("--cpu-cap", type=int, default=None, metavar="PCT", help="Windows maximum processor state in %% for the run (powercfg; restored after)")
    grp.add_argument("--backend", default=None, choices=("auto", "dx12", "vulkan"), help="osu-rs --backend")
    grp.add_argument("--size", default=None, metavar="WxH", help="osu-rs --windowed --size (the game's own window size rules apply)")
    grp.add_argument("--frame-limit", default="unlimited", help="osu-rs frame limit setting for the run: unlimited, vsync or a number")
    grp.add_argument("--cold-cmd", default=None, help="cold-start: a command that empties the file cache (needs admin; e.g. RAMMap -Et)")
    grp.add_argument("--step-ms", type=int, default=60, help="song-browse / map-switch: ms between menu script steps")
    grp.add_argument("--pause", type=float, default=3, help="seconds between runs")
    args = ap.parse_args()
    if args.ab and not args.workload:
        args.workload = "menu-idle"
    if args.workload:
        if sys.platform != "win32":
            sys.exit("Windows only")
        if not os.path.isfile(args.presentmon):
            sys.exit(f"PresentMon not found: {args.presentmon} (pass --presentmon; see tools/bench/README.md)")
        if str(args.frame_limit).isdigit():
            args.frame_limit = int(args.frame_limit)
        sys.modules.setdefault("run_bench", sys.modules[__name__])
        sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
        import bench_ab
        args.skin = args.osu_rs_skin
        bench_ab.run_session(args)
        return
    args.startup_wait = {"lazer": args.lazer_startup_wait, "stable": args.stable_startup_wait}
    args.play_wait = {"lazer": args.lazer_play_wait, "stable": args.stable_play_wait}

    if sys.platform != "win32":
        sys.exit("Windows only")
    if not os.path.isfile(args.presentmon):
        sys.exit(f"PresentMon not found: {args.presentmon} (pass --presentmon)")
    out = os.path.abspath(args.out or tempfile.mkdtemp(prefix="osu-bench-"))
    if os.path.commonpath([out, REPO]) == REPO:
        sys.exit("--out must not be inside the repo")
    os.makedirs(out, exist_ok=True)
    log(f"output folder: {out}")
    log(f"desktop {desktop_size()[0]}x{desktop_size()[1]}; map search: {args.map_search!r}")

    results, skipped = [], {}
    for name in [c.strip() for c in args.clients.split(",") if c.strip()]:
        for i in range(1, args.runs + 1):
            run_dir = os.path.join(out, f"{name}-run{i}")
            os.makedirs(run_dir, exist_ok=True)
            try:
                r = run_one(name, args, run_dir, i)
            except Skip as e:
                skipped[name] = str(e)
                log(f"{name}: SKIPPED: {e}")
                break
            except Exception as e:  # keep the other clients going
                skipped[name] = f"{type(e).__name__}: {e}"
                log(f"{name}: FAILED: {skipped[name]}")
                break
            results.append(r)
            with open(os.path.join(out, f"{name}-run{i}.json"), "w") as f:
                json.dump(r, f, indent=2)
            log(f"{name} run {i}: {r.get('frames_in_window')} frames, avg {r.get('present_interval_ms', {}).get('avg')}")
            time.sleep(3)
    summary = {"settings": {"runs": args.runs, "seconds": args.seconds, "map_search": args.map_search,
                            "desktop": list(desktop_size()), "window_mode": "borderless (lazer set by the script; osu-rs by temp settings; stable per its own config, see notes)",
                            "presentmon": (lambda o: (o.stdout + o.stderr).strip().splitlines()[0] if (o.stdout + o.stderr).strip() else "?")(subprocess.run([args.presentmon, "--help"], capture_output=True, text=True)),
                            "note": "Medians over runs. Numbers are only meaningful on a quiet PC."},
               "clients": summarize(results), "skipped": skipped, "click_to_photon": NOT_MEASURED}
    with open(os.path.join(out, "summary.json"), "w") as f:
        json.dump(summary, f, indent=2)
    print(json.dumps(summary, indent=2))


if __name__ == "__main__":
    main()
