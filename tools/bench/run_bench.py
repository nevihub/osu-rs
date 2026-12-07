#!/usr/bin/env python3
"""Public benchmark: osu-rs vs osu!lazer vs osu! stable on one map (Windows, Python 3 standard library only).

One scenario per invocation: --scenario exclusive | borderless (gameplay) or launch (start to usable main menu). Every
client runs in every round, the order rotated each round (osu-rs, lazer, stable / lazer, stable, osu-rs / ...), on the same
map, window mode and frame cap. Per run it records, over a fixed window of autoplay gameplay:
  * frame times from PresentMon 2.x (filtered by process id): avg, p50, p99, p99.9 (the 0.1 % low) and the mean of the
    slowest 0.1 % of the time between presents; frames never displayed and late frames; avg and p99 of present to display;
    the present mode PresentMon reports;
  * working set (peak, average) and CPU % of one core (average), sampled once a second with Win32 calls;
  * the setup of the run: resolution, refresh, cap, map search, skin, exe SHA-256 and version, GPU driver.
The result is bench-results.json: median and p25/p75/min/max over the rounds per client and metric. A client that fails
or misses the window mode or cap makes the scenario INCOMPLETE (exit code 2); nothing is summarised around the gap.
Click-to-photon needs a hardware sensor and is reported as "not measured".

See tools/bench/README.md. Nothing here writes into the repo, lazer's AppData osu folder or stable's config files.
"""
import argparse
import ctypes
import datetime as dt
import hashlib
import json
import os
import statistics
import subprocess
import sys
import tempfile
import threading
import time
from ctypes import wintypes

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench_core as core  # noqa: E402  (pure parts: order, statistics, CSV analysis, completeness)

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


percentile = core.percentile  # kept here: bench_ab uses rb.percentile
pick_col = core.pick_col
analyse_presents = core.analyse_presents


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


LAZER_MODE = {"exclusive": "Fullscreen", "borderless": "Borderless"}
LAZER_SYNC = {"unlimited": "Unlimited", "vsync": "VSync"}
STABLE_SYNC_OK = {"unlimited": ("u", "unlimited"), "vsync": ("v", "vsync")}


gdi32.GetDeviceCaps.argtypes = [wintypes.HDC, ctypes.c_int]


def refresh_hz():
    dc = u32.GetDC(None)
    try:
        return gdi32.GetDeviceCaps(dc, 116)  # VREFRESH
    finally:
        u32.ReleaseDC(None, dc)


def client_exe(name, args):
    return {"osu-rs": args.osu_rs, "lazer": os.path.join(args.lazer_dir, "osu!.exe"), "stable": args.stable}[name]


_ID_CACHE = {}


def exe_identity(path):
    """SHA-256 and product version of an exe (cached: the hash of a 20 MB file is taken once per session)."""
    if path in _ID_CACHE:
        return _ID_CACHE[path]
    ident = {"path": path}
    try:
        h = hashlib.sha256()
        with open(path, "rb") as f:
            for chunk in iter(lambda: f.read(1 << 20), b""):
                h.update(chunk)
        ident["sha256"] = h.hexdigest()
        ps = f"(Get-Item -LiteralPath '{path}').VersionInfo.ProductVersion"
        ver = subprocess.run(["powershell", "-NoProfile", "-Command", ps], capture_output=True, text=True, timeout=60).stdout.strip()
        ident["version"] = ver or "unknown"
    except OSError as e:
        ident["error"] = str(e)
    _ID_CACHE[path] = ident
    return ident


def pc_info():
    """CPU, GPU and driver, OS, power plan, desktop and refresh (WMI through PowerShell; read only)."""
    script = ("$c=Get-CimInstance Win32_Processor|Select-Object -First 1 Name,NumberOfCores,NumberOfLogicalProcessors;"
              "$g=@(Get-CimInstance Win32_VideoController|Select-Object Name,DriverVersion,DriverDate);"
              "$m=[math]::Round((Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory/1GB);"
              "$p=(powercfg /getactivescheme) -join ' ';$o=(Get-CimInstance Win32_OperatingSystem).Caption;"
              "@{cpu=$c;gpu=$g;ram_gb=$m;power_plan=$p;os=$o}|ConvertTo-Json -Depth 4 -Compress")
    try:
        out = subprocess.run(["powershell", "-NoProfile", "-Command", script], capture_output=True, text=True, timeout=90).stdout.strip()
        info = json.loads(out or "{}")
    except (OSError, ValueError, subprocess.TimeoutExpired):
        info = {}
    w, h = desktop_size()
    info["desktop"] = [w, h]
    info["refresh_hz"] = refresh_hz()
    gpus = info.get("gpu")
    if isinstance(gpus, dict):
        gpus = [gpus]
    info["gpu_driver"] = "; ".join(f"{g.get('Name')} {g.get('DriverVersion')}" for g in (gpus or []))
    return info


def stable_cfg(args):
    exe = args.stable
    cfgs = [f for f in os.listdir(os.path.dirname(exe)) if f.startswith("osu!.") and f.endswith(".cfg") and f != "osu!.cfg"]
    keys = {"Fullscreen", "Borderless", "Width", "Height", "WidthFullscreen", "HeightFullscreen", "FrameSync", "CustomFrameLimit", "Skin"}
    return read_ini_keys(os.path.join(os.path.dirname(exe), cfgs[0]), keys) if cfgs else {}


def prepare_client(name, args, sc, run_dir):
    """Command, cwd, env, notes, key plan for one client in one scenario. Raises Skip when the client cannot run it fairly."""
    env = os.environ.copy()
    notes = {}
    exe = client_exe(name, args)
    mode, cap = sc["window_mode"], sc["cap"]
    if name == "osu-rs":
        if not os.path.isfile(exe):
            raise Skip(f"osu-rs exe not found: {exe} (build with cargo build --release -p osu-app, or pass --osu-rs)")
        settings = os.path.join(run_dir, "osu-rs-settings.json")
        with open(settings, "w") as f:
            json.dump({"schema": 2, "display_mode": "fullscreen" if mode == "exclusive" else "borderless", "frame_limit": cap,
                       "volume_master": 0.2, "volume_music": 0.28, "volume_effects": 1.0}, f)
        env["OSU_RS_SETTINGS"] = settings
        env["OSU_RS_DIAG_DIR"] = os.path.join(run_dir, "osu-rs-diag")
        cmd = [exe]
        if sc["kind"] == "play":
            cmd += args.map_search.split() + ["--pick", str(args.osu_rs_pick), "--auto"]  # no --exit-after: it forces a window
        if args.osu_rs_skin:
            cmd += ["--skin", args.osu_rs_skin]
        if not args.osu_rs_sound:
            cmd.append("--mute")
        notes["settings"] = f"temp settings file ({mode}, cap {cap}); the user's settings.json is untouched"
        return cmd, os.path.dirname(os.path.abspath(exe)), env, notes, None
    if name == "lazer":
        if not os.path.isfile(exe):
            raise Skip(f"portable lazer not found at {exe}")
        ini = os.path.join(args.lazer_dir, "framework.ini")
        if not os.path.isfile(ini):
            raise Skip("no framework.ini next to osu!.exe: lazer would use %APPDATA%\\osu (never allowed); not started")
        others = other_osu_processes()
        if others:
            raise Skip("another osu process is running (" + ", ".join(f"{n}:{p}" for p, n, _ in others) + "); lazer allows one instance and would hand over to it")
        notes["lazer_framework_ini_before"] = read_ini_keys(ini, {"WindowMode", "FrameSync", "ExecutionMode", "Renderer", "SizeFullscreen"})
        set_ini(ini, {"WindowMode": LAZER_MODE[mode], "FrameSync": LAZER_SYNC[cap]}, os.path.join(run_dir, "lazer-framework.ini.bak"))
        return [exe], args.lazer_dir, env, notes, "lazer"
    if name == "stable":
        if not os.path.isfile(exe):
            raise Skip(f"osu! stable not found at {exe}")
        if other_osu_processes():
            raise Skip("an osu process is already running; close it first (the script only stops processes it started)")
        cfg = stable_cfg(args)
        notes["stable_config_read_only"] = cfg
        if cfg.get("FrameSync", "").lower() not in STABLE_SYNC_OK[cap]:
            raise Skip(f"stable's frame limiter is '{cfg.get('FrameSync', '?')}', the scenario needs {cap}: set Options > Graphics > Frame limiter yourself "
                       "(this script never edits osu!.<user>.cfg)")
        if mode == "exclusive" and cfg.get("Fullscreen") == "0":
            raise Skip("stable is windowed per its config; this scenario needs exclusive fullscreen: set it in Options > Graphics yourself")
        return [exe], os.path.dirname(exe), env, notes, "stable"
    raise Skip("unknown client")


def setup_record(name, args, sc, notes):
    """What this client ran with, recorded for each run."""
    ident = exe_identity(client_exe(name, args))
    skin = {"osu-rs": args.osu_rs_skin or "library's selected skin",
            "lazer": "as set in the portable copy (not read by this script)",
            "stable": (notes.get("stable_config_read_only") or {}).get("Skin", "unknown")}[name]
    return {"exe": ident, "skin": skin, "window_mode_requested": sc["window_mode"], "cap_requested": sc["cap"],
            "map_search": args.map_search, "gpu_driver": args._pc.get("gpu_driver"), "refresh_hz": args._pc.get("refresh_hz"),
            "desktop": args._pc.get("desktop")}


def run_one(name, args, sc, run_dir, idx):
    """One gameplay run of one client. Returns the result dict. Raises Skip when the client cannot be driven."""
    res = {"client": name, "round": idx}
    cmd, cwd, env, notes, keys_plan = prepare_client(name, args, sc, run_dir)
    res["notes"] = notes
    res["setup"] = setup_record(name, args, sc, notes)
    seconds = args.seconds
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
        creation = (proc_times(h)[0] if h else t_launch)  # process creation (FILETIME) moved onto the perf_counter clock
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
    stats = analyse_presents(csv_path, t0, t1, refresh_hz=args._pc.get("refresh_hz"))
    res.update(stats)
    res["resolution"] = {"window": (res.get("window_at_end") or {}).get("size"), "desktop": list(desktop_size())}
    ok, note = core.check_window_mode(sc["window_mode"], stats.get("present_mode"), res["resolution"]["window"], res["resolution"]["desktop"])
    res["window_mode_check"] = {"ok": ok, "note": note}
    if stats.get("first_present_qpc_s"):
        res["launch_to_first_present_s"] = stats["first_present_qpc_s"] - creation
    res["click_to_photon"] = NOT_MEASURED
    return res


# ---------------------------------------------------------------------------------------------- launch scenario
def screen_lit_fraction(grid=12):
    """Share of a grid x grid raster of screen points that are not near black (GDI GetPixel on the desktop)."""
    w, h = desktop_size()
    dc = u32.GetDC(None)
    lit = total = 0
    try:
        for iy in range(grid):
            for ix in range(grid):
                c = gdi32.GetPixel(dc, int(w * (ix + 0.5) / grid), int(h * (iy + 0.5) / grid))
                r, g, b = c & 0xFF, (c >> 8) & 0xFF, (c >> 16) & 0xFF
                total += 1
                lit += (0.2126 * r + 0.7152 * g + 0.0722 * b) > 24
    finally:
        u32.ReleaseDC(None, dc)
    return lit / total


def run_launch(name, args, sc, run_dir, idx):
    """Start the client and measure process creation to the first frame of the usable main menu.
    osu-rs: the game's own stdout line `startup: interactive main menu N ms after process start` (the moment its menu takes
    input), timed on this script's clock when the line arrives. lazer and stable have no hook: the screen is sampled every 50 ms
    and the milestone is the first of three consecutive samples with at least 80 % of a 12x12 point grid not near black
    (the intro of both is mostly black; their menus draw a background over the whole screen). Borderless only: GDI cannot
    read an exclusive fullscreen surface."""
    res = {"client": name, "round": idx}
    cmd, cwd, env, notes, _ = prepare_client(name, args, sc, run_dir)
    res["notes"] = notes
    res["setup"] = setup_record(name, args, sc, notes)
    csv_path = os.path.join(run_dir, f"{name}-launch{idx}.presentmon.csv")
    proc = pm = None
    marks = {}
    samples = []
    try:
        t_launch = time.time()
        piped = name == "osu-rs"
        proc = subprocess.Popen(cmd, cwd=cwd, env=env, stdout=subprocess.PIPE if piped else subprocess.DEVNULL,
                                stderr=subprocess.STDOUT if piped else subprocess.DEVNULL, text=True)
        pid = proc.pid
        res["pid"] = pid
        pm = start_capture(args, pid, csv_path, timed=args.startup_timeout + 30)
        if piped:
            def reader():
                for line in proc.stdout:
                    if "startup: interactive main menu" in line and "menu" not in marks:
                        marks["menu"] = time.perf_counter()
                        marks["game_ms"] = line.split("menu", 1)[1].split("ms", 1)[0].strip()
            threading.Thread(target=reader, daemon=True).start()
        h = open_proc(pid)
        creation = proc_times(h)[0] if h else t_launch
        creation = time.perf_counter() - (time.time() - creation)
        if h:
            k32.CloseHandle(h)
        deadline = time.perf_counter() + args.startup_timeout
        while time.perf_counter() < deadline:
            if proc.poll() is not None:
                raise Skip(f"{name} exited during launch with code {proc.returncode}")
            if piped:
                if "menu" in marks:
                    break
                time.sleep(0.02)
            else:
                samples.append((time.perf_counter(), screen_lit_fraction()))
                if core.first_stable_lit(samples) is not None:
                    break
                time.sleep(0.05)
        if piped:
            if "menu" not in marks:
                raise Skip("no 'interactive main menu' line from osu-rs before the timeout")
            res["launch_to_menu_s"] = marks["menu"] - creation
            res["game_reported_menu_ms"] = marks.get("game_ms")
            res["milestone"] = "osu-rs stdout line 'startup: interactive main menu'"
        else:
            t = core.first_stable_lit(samples)
            if t is None:
                raise Skip("the screen never showed a lit menu (pixel milestone) before the timeout")
            res["launch_to_menu_s"] = t - creation
            res["milestone"] = "pixel: 3 consecutive samples with >= 80 % of a 12x12 grid not near black"
            res["pixel_samples"] = len(samples)
    finally:
        if proc and proc.poll() is None:
            kill_pid(proc.pid)
        if pm:
            try:
                pm.communicate(timeout=30)
            except subprocess.TimeoutExpired:
                kill_pid(pm.pid)
            stop_session(args)
        if name == "lazer":
            restore_ini(os.path.join(args.lazer_dir, "framework.ini"), os.path.join(run_dir, "lazer-framework.ini.bak"))
    if os.path.isfile(csv_path):
        try:
            st = analyse_presents(csv_path, 0, float("inf"), refresh_hz=args._pc.get("refresh_hz"))
            if st.get("first_present_qpc_s"):
                res["launch_to_first_present_s"] = st["first_present_qpc_s"] - creation
            res["present_mode"] = st.get("present_mode")
        except (RuntimeError, OSError) as e:
            res["presentmon_note"] = str(e)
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
        if screen_lit_fraction() < 0.3:
            raise Skip(f"{name}: the screen reads as black (GDI cannot see this window mode); the sign-in guards would be blind, so no key is sent")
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


def build_parser():
    ap = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    ap.add_argument("--scenario", choices=("exclusive", "borderless", "launch"), default="borderless",
                    help="exclusive / borderless: gameplay in that window mode, run separately; launch: start to usable main menu (borderless)")
    ap.add_argument("--cap", choices=("unlimited", "vsync"), default="unlimited", help="frame cap, the same for every client of the scenario")
    ap.add_argument("--start", choices=("cold", "warm"), default="warm", help="launch scenario: cold needs --cold-cmd; warm primes the file cache first")
    ap.add_argument("--clients", default=",".join(CLIENTS), help="comma list of: osu-rs, lazer, stable (leaving one out makes no comparison)")
    ap.add_argument("--rounds", "--runs", dest="rounds", type=int, default=9,
                    help=f"rounds; each round runs every client once, order rotated per round (at least {core.MIN_ROUNDS}; a multiple of the client count is balanced)")
    ap.add_argument("--allow-few-rounds", action="store_true", help=f"allow fewer than {core.MIN_ROUNDS} rounds (a check of the script, not a result)")
    ap.add_argument("--seconds", type=float, default=60, help="measured gameplay window")
    ap.add_argument("--out", default=None, help="output folder (default: a new temp folder; with --workload or --ab: %%TEMP%%\\osu-rs-bench; never inside the repo)")
    ap.add_argument("--assets", default=None, help="JSON file {install_mb: {client: MB}, download_mb: {client: MB}} taken from the release assets; copied into the results")
    ap.add_argument("--cold-cmd", default=None, help="launch --start cold: a command that empties the file cache before every launch (needs admin; e.g. RAMMap -Et)")
    ap.add_argument("--map-search", default=DEFAULT_MAP, help="search words that select the map in every client")
    ap.add_argument("--osu-rs", default=os.path.join(REPO, "osu-rs.exe"))
    ap.add_argument("--osu-rs-pick", type=int, default=1, help="osu-rs --pick N for the search words")
    ap.add_argument("--osu-rs-skin", default="argon", help="osu-rs --skin (empty: the library's selected skin)")
    ap.add_argument("--osu-rs-sound", action="store_true", help="run osu-rs with sound (default: --mute, as AGENTS.md asks of every agent run; use this only for the public run with the user's yes, since lazer and stable play sound and muting changes osu-rs's CPU and audio numbers)")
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
    grp.add_argument("--step-ms", type=int, default=60, help="song-browse / map-switch: ms between menu script steps")
    grp.add_argument("--pause", type=float, default=3, help="seconds between runs")
    return ap


def scenario_id(args):
    if args.scenario == "launch":
        return f"launch-{args.start}"
    return f"{args.scenario}-{args.cap}"


def validate(args):
    """Refuse a setup that cannot give a fair comparison. Returns a list of problems (empty: go)."""
    problems = []
    clients = [c.strip() for c in args.clients.split(",") if c.strip()]
    bad = [c for c in clients if c not in CLIENTS]
    if bad:
        problems.append(f"unknown client(s): {', '.join(bad)}")
    if len(set(clients)) != len(clients):
        problems.append("a client is listed twice")
    if args.rounds < core.MIN_ROUNDS and not args.allow_few_rounds:
        problems.append(f"{args.rounds} rounds is below the {core.MIN_ROUNDS} that a comparison needs (--allow-few-rounds for a script check)")
    if args.scenario == "launch":
        if args.start == "cold" and not args.cold_cmd:
            problems.append("--start cold needs --cold-cmd (a command that empties the file cache); without it the launch would be warm")
    return problems


def write_results(out, results):
    path = os.path.join(out, "bench-results.json")
    tmp = path + ".tmp"
    with open(tmp, "w") as f:
        json.dump(results, f, indent=2)
    os.replace(tmp, path)
    return path


def run_scenario(args, out, clients):
    sc = {"id": scenario_id(args), "kind": "launch" if args.scenario == "launch" else "play",
          "window_mode": "borderless" if args.scenario == "launch" else args.scenario, "cap": args.cap}
    orders = core.round_orders(clients, args.rounds)
    runs, failures, setup, mode_problems = [], [], {}, []
    gave_up = set()
    if sc["kind"] == "launch" and args.start == "warm":
        for name in clients:  # one unmeasured launch per client so the files are in the OS cache
            d = os.path.join(out, sc["id"], f"prime-{name}")
            os.makedirs(d, exist_ok=True)
            try:
                run_launch(name, args, sc, d, 0)
            except Skip as e:
                log(f"{name}: priming launch failed: {e}")
            time.sleep(args.pause)
    for rnd, order in enumerate(orders, 1):
        log(f"round {rnd}/{args.rounds}: {' -> '.join(order)}")
        for pos, name in enumerate(order, 1):
            if name in gave_up:
                continue
            run_dir = os.path.join(out, sc["id"], f"round{rnd}-{name}")
            os.makedirs(run_dir, exist_ok=True)
            if sc["kind"] == "launch" and args.start == "cold" and args.cold_cmd:
                subprocess.run(args.cold_cmd, shell=True, timeout=120)
            try:
                r = (run_launch if sc["kind"] == "launch" else run_one)(name, args, sc, run_dir, rnd)
            except Skip as e:
                failures.append({"client": name, "round": rnd, "reason": str(e)})
                log(f"{name}: SKIPPED round {rnd}: {e}")
            except Exception as e:  # keep the other clients going; the scenario ends up incomplete
                failures.append({"client": name, "round": rnd, "reason": f"{type(e).__name__}: {e}"})
                log(f"{name}: FAILED round {rnd}: {type(e).__name__}: {e}")
            else:
                r["position_in_round"] = pos
                if sc["kind"] == "play" and not r["window_mode_check"]["ok"]:
                    mode_problems.append((name, r["window_mode_check"]["note"]))
                    failures.append({"client": name, "round": rnd, "reason": r["window_mode_check"]["note"]})
                else:
                    runs.append(r)
                setup[name] = r["setup"]
                with open(os.path.join(run_dir, "run.json"), "w") as f:
                    json.dump(r, f, indent=2)
                log(f"{name} round {rnd}: " + (f"{r.get('frames_in_window')} frames, avg {r.get('present_interval_ms', {}).get('avg')} ms" if sc["kind"] == "play"
                                                 else f"menu after {r.get('launch_to_menu_s')} s"))
            if sum(1 for f in failures if f["client"] == name) >= 2 and not any(r["client"] == name for r in runs):
                gave_up.add(name)
                log(f"{name}: two failures and no good run, not tried again; the scenario will be marked incomplete")
            time.sleep(args.pause)
    mode_problems = sorted(set(mode_problems))
    fixed = {"window_mode": sc["window_mode"], "cap": sc["cap"], "map_search": args.map_search, "seconds": args.seconds,
             "settle_seconds": args.settle}
    if sc["kind"] == "launch":
        fixed["start"] = args.start
        fixed["start_note"] = ("file cache emptied before every launch by --cold-cmd" if args.start == "cold"
                               else "one unmeasured priming launch per client, then measured launches (files in the OS cache)")
    return core.build_scenario(sc["id"], sc["kind"], clients, args.rounds, orders, runs, failures, setup, mode_problems, **fixed)


def main():
    ap = build_parser()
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
        args.runs = args.rounds  # bench_ab's name for the number of pairs
        bench_ab.run_session(args)
        return
    args.startup_wait = {"lazer": args.lazer_startup_wait, "stable": args.stable_startup_wait}
    args.play_wait = {"lazer": args.lazer_play_wait, "stable": args.stable_play_wait}
    problems = validate(args)
    if problems:
        sys.exit("refusing to start:\n  " + "\n  ".join(problems))
    if sys.platform != "win32":
        sys.exit("Windows only")
    if not os.path.isfile(args.presentmon):
        sys.exit(f"PresentMon not found: {args.presentmon} (pass --presentmon)")
    # PresentMon's ETW session writes nothing without an elevated shell: on 2026-12-07 a shell in Performance Log Users still got
    # "Started recording", ~77,000 lost events and no CSV; a run without elevation opens every game window for nothing
    if not ctypes.windll.shell32.IsUserAnAdmin():
        sys.exit("PresentMon needs an elevated shell: start this from an administrator terminal")
    out = os.path.abspath(args.out or tempfile.mkdtemp(prefix="osu-bench-"))
    # commonpath raises on two drives (D:/bench-out against a repo on C:), which cannot be inside the repo anyway
    if os.path.splitdrive(out)[0].lower() == os.path.splitdrive(REPO)[0].lower() and os.path.commonpath([out, REPO]) == REPO:
        sys.exit("--out must not be inside the repo")
    os.makedirs(out, exist_ok=True)
    clients = [c.strip() for c in args.clients.split(",") if c.strip()]
    args._pc = pc_info()
    log(f"output folder: {out}")
    log(f"desktop {args._pc['desktop'][0]}x{args._pc['desktop'][1]} at {args._pc['refresh_hz']} Hz; GPU/driver: {args._pc['gpu_driver']}; map search: {args.map_search!r}")
    sc = run_scenario(args, out, clients)
    pm_help = subprocess.run([args.presentmon, "--help"], capture_output=True, text=True)
    pm_line = (pm_help.stdout + pm_help.stderr).strip().splitlines()
    assets = {}
    if args.assets:
        with open(args.assets) as f:
            assets = json.load(f)
    results = {"schema": 1, "sample": False, "date": dt.date.today().isoformat(), "finished": dt.datetime.now().isoformat(timespec="seconds"),
               "pc": args._pc, "presentmon": pm_line[0] if pm_line else "?", "assets": assets, "external": {},
               "click_to_photon": NOT_MEASURED, "scenarios": [sc]}
    # a second scenario in the same folder is merged into one file: later runs add to the earlier results
    prev = os.path.join(out, "bench-results.json")
    if os.path.isfile(prev):
        with open(prev) as f:
            old = json.load(f)
        old["scenarios"] = [s for s in old.get("scenarios", []) if s["id"] != sc["id"]] + [sc]
        old["finished"] = results["finished"]
        if assets:
            old["assets"] = assets
        results = old
    path = write_results(out, results)
    print(f"\nscenario {sc['id']}: {'COMPLETE' if sc['complete'] else 'INCOMPLETE'}")
    for r in sc["incomplete_reasons"]:
        print(f"  - {r}")
    for c, m in sc["summary"].items():
        print(f"  {c}: " + ", ".join(f"{k}={v['median']:.3g} [{v['p25']:.3g}..{v['p75']:.3g}]" for k, v in m.items() if v))
    print(f"results: {path}")
    sys.exit(0 if sc["complete"] else 2)


if __name__ == "__main__":
    main()
