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
import pm_client  # noqa: E402  (PresentMon: started by this process, which must be elevated)
import proctree  # noqa: E402  (which processes a client we started created: a re-launch is still ours)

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
    """Try to bring the window to the front (Alt tap trick); True when the foreground window is the client's.
    `pid` is one pid or a set of the client's pids."""
    pids = pid if isinstance(pid, (set, frozenset, list, tuple)) else {pid}
    for _ in range(3):
        if foreground_pid() in pids:
            return True
        u32.keybd_event(0x12, 0, 0, 0)  # Alt down/up lets SetForegroundWindow through
        u32.keybd_event(0x12, 0, 2, 0)
        u32.SetForegroundWindow(hwnd)
        time.sleep(0.3)
    return foreground_pid() in pids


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
    """Sends keys to the client's processes only: the foreground window is checked before every single key event.
    `pid` is one pid or a function returning the set of the client's live pids (a client that re-launches itself)."""

    def __init__(self, pid, hwnd_fn, guard=None):
        self.pids = pid if callable(pid) else (lambda: {pid})
        self.hwnd_fn, self.guard = hwnd_fn, guard  # guard() true: a sign-in field may have the focus

    def _check(self, closing=False):
        if self.guard and not closing and self.guard():
            # the panel can re-open a moment after it was closed: close it with Escape (never typing into it) and look again
            for _ in range(3):
                self._event("esc", False, closing=True)
                time.sleep(0.05)
                self._event("esc", True, closing=True)
                time.sleep(1.2)
                if not self.guard():
                    break
            else:
                raise KeyAborted("the sign-in panel is open; no key was sent")
        fg = foreground_pid()
        if fg not in self.pids():
            w = self.hwnd_fn()
            if not (w and focus(w, self.pids())):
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
    """Running osu! processes (lazer and stable are both osu!.exe): [(pid, name, parent_pid)] (a process table snapshot,
    read only). Called before a client starts, so anything found is not ours (ours are ended with their lineage)."""
    return [(pid, "osu!", ppid) for pid, (ppid, name) in proctree.snapshot().items() if name.lower() == "osu!.exe"]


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


class Client:
    """One client process we started plus everything it spawned: it lives in its own Windows Job Object, so a child, a
    re-launch (stable's updater) or a helper is part of it from its first instruction. Windows, live pids and teardown go
    through the job (see proctree.py)."""

    def __init__(self, cmd, cwd, env, stdout, stderr, registry=None, text=False, resume=True):
        """resume=False leaves the process suspended inside the job until resume(): the caller arms its monitors first."""
        self.job = proctree.Job()
        self.t_resume = None
        try:
            self.proc = self.job.spawn(subprocess.Popen, cmd, cwd=cwd, env=env, stdout=stdout, stderr=stderr, text=text, resume=False)
        except BaseException:
            self.job.close()
            raise
        self.pid = self.proc.pid  # the pid we started; the window may belong to a child (stable re-launches itself)
        self.lineage = proctree.Lineage(self.job, self.pid, registry=registry)
        self.root_created = self.lineage.members[self.pid]["created"]
        if resume:
            self.resume()

    def resume(self):
        """Let the process run. Its launch time starts here, on the time.perf_counter clock, so a start that waited for a
        monitor to be armed is not timed as slow."""
        self.t_resume = time.perf_counter()
        proctree.Job.resume(self.proc)

    def pids(self):
        return {pid for pid, _ in self.lineage.alive()}

    def alive(self):
        return bool(self.lineage.alive())

    def exit_text(self):
        """Why the lineage is gone, for the report: the exit code of the process we started (hex) and the helper processes seen."""
        code = self.proc.poll()
        names = sorted({i["name"] for i in self.lineage.report().values() if i["name"] != "(root)"})
        return (f"exit code {code & 0xFFFFFFFF:#x}" if code is not None else "exit code unknown (the process was gone or being reported)") +                (f"; it started {', '.join(names)}" if names else "")

    def windows(self):
        found = []
        for pid in self.pids():
            found += [(hwnd, title, size, pid) for hwnd, title, size in windows_of(pid)]
        return found

    def biggest_window(self):
        """(hwnd, title, (w, h), pid) of the biggest visible window of any live member, or None."""
        ws = self.windows()
        return max(ws, key=lambda x: x[2][0] * x[2][1]) if ws else None

    def creation_perf(self):
        """When the process started running, on the time.perf_counter clock (PresentMon --qpc_time_ms shares it): the resume
        instant when we resumed it, else its creation time."""
        if self.t_resume is not None:
            return self.t_resume
        wall = (self.root_created - 116444736000000000) / 1e7
        return time.perf_counter() - (time.time() - wall)

    def stop(self):
        """End every process of the job. Returns what was still running: [(pid, name)]."""
        ended = self.lineage.stop()
        try:
            self.proc.wait(timeout=2)
        except subprocess.TimeoutExpired:
            pass
        self.job.close()
        return ended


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


class ClientCrashed(Skip):
    """The client died before it could be driven (osu! stable fails at start with a stack overflow, 0xC00000FD in clr.dll, now and then:
    Application log of 2026-12-08). The round retries the start; the attempts are recorded."""


def session_name():
    return f"osurs-bench-{os.getpid()}"


def stop_session(args):
    """End our own ETW trace session (a PresentMon that was killed leaves it running; 64 sessions is the system limit)."""
    args._pm.end_session(session_name())


def start_capture(args, pid, csv_path, timed, target=None):
    """Start PresentMon on `pid` (or `target` = ("name", "osu") for a client that may re-launch itself under a new pid).
    Returns an object with communicate(timeout) (pm_client.DirectCapture; a no-op object with --presentmon-mode off)."""
    return args._pm.start(session_name(), csv_path, target or ("pid", pid), timed)


def pm_tail(text):
    return (text or "").strip()[:300]


def finish_capture(args, pm, timeout=30):
    """Wait for a capture to end (flushes the CSV). Returns PresentMon's own text. Never raises: a missing CSV is reported
    by the caller with this text, and a hung terminate call must not stall the run."""
    if not pm:
        return ""
    try:
        return pm.communicate(timeout=timeout)[0] or ""
    except subprocess.TimeoutExpired:
        pm.kill()
        return "PresentMon did not end within the timeout"
    except pm_client.PresentMonError as e:
        return f"PresentMon: {e}"
    finally:
        try:
            stop_session(args)
        except (pm_client.PresentMonError, OSError, subprocess.SubprocessError):
            pass


def wait_window(client, timeout):
    """First visible window of the client or anything it spawned. The process we started may exit while a re-launched
    child carries on (stable does this), so an exit of the root alone is not a failure."""
    t_end = time.time() + timeout
    while time.time() < t_end:
        w = client.biggest_window()
        if w:
            return w
        if not client.alive():
            raise ClientCrashed(f"process exited early ({client.exit_text()}) and left nothing running")
        time.sleep(0.25)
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
    if name == "lazer" and args.uncapped_pair:
        return os.path.join(args.lazer_dir, "PaceBench.exe")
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


def stable_layout(args):
    """Stable's window layout from its cfg (read only): exclusive, borderless, windowed or unknown.
    LEAD: osu!.<user>.cfg keys Fullscreen and Borderless, 1 or 0; checked against the real cfg's values on this PC only."""
    cfg = stable_cfg(args)
    if not cfg or "Fullscreen" not in cfg:
        return "unknown"
    if cfg.get("Borderless") == "1":
        return "borderless"
    return "exclusive" if cfg.get("Fullscreen") == "1" else "windowed"


def prepare_client(name, args, sc, run_dir):
    """Command, cwd, env, notes, key plan for one client in one scenario. Raises Skip when the client cannot run it fairly."""
    env = os.environ.copy()
    base_env = os.environ.copy()
    notes = {}
    exe = client_exe(name, args)
    mode, cap = sc["window_mode"], sc["cap"]
    if name == "osu-rs":
        if not os.path.isfile(exe):
            raise Skip(f"osu-rs exe not found: {exe} (build with cargo build --release -p osu-app, or pass --osu-rs)")
        settings = os.path.join(run_dir, "osu-rs-settings.json")
        pure = core.is_pure_binary(exe)
        if args.uncapped_pair and not pure:
            raise Skip("--benchmark-uncapped is only available in osu-pure")
        config = {"schema": 2, "display_mode": "fullscreen" if mode == "exclusive" else "borderless",
                  "frame_limit": cap, "volume_master": 0.2, "volume_music": 0.28, "volume_effects": 1.0}
        if cap == "1000" or args.uncapped_pair:
            config.update(core.fullscreen_1000_settings(name, mode))
            if args.uncapped_pair:
                config["frame_limit"] = "unlimited"
        if pure and args.osu_rs_skin:
            config["skin"] = args.osu_rs_skin
        # Pure ignores OSU_RS_SETTINGS and reads app_data_dir() under APPDATA/HOME/XDG. Keep every app-data
        # root inside this run and seed both editions' actual settings files as well as OSU_RS_SETTINGS.
        core.strip_private_env(env, ("OSU_RS_", "OSU_RENDER_"))
        core.isolate_app_data(env, os.path.join(run_dir, "osu-rs-env"), platform="windows")
        core.preserve_lazer_readonly(env, base_env, platform="windows")
        core.write_benchmark_settings(settings, config, env, platform="windows")
        env["OSU_RS_SETTINGS"] = settings
        env["OSU_RS_DIAG_DIR"] = os.path.join(run_dir, "osu-rs-diag")
        cmd = [exe]
        if pure and (cap == "unlimited" or args.uncapped_pair):
            cmd.append("--benchmark-uncapped")
        if sc["kind"] == "play":
            if pure and args.osu_rs_pick != 1:
                raise Skip("Pure only supports the first search result")
            cmd += args.map_search.split()
            if not pure:
                cmd += ["--pick", str(args.osu_rs_pick)]
            cmd.append("--auto")
        if args.backend:
            if not pure:
                cmd += ["--backend", args.backend]
            # A shell override takes precedence over the CLI. Scope the selection to this child.
            if args.backend == "auto":
                env.pop("WGPU_BACKEND", None)
            else:
                env["WGPU_BACKEND"] = args.backend
        notes["backend_requested"] = args.backend or env.get("WGPU_BACKEND", "auto")
        if args.osu_rs_skin and not pure:
            cmd += ["--skin", args.osu_rs_skin]
        if not args.osu_rs_sound:
            cmd.append("--mute")
        notes["settings"] = f"temp settings file ({mode}, cap {cap}) with isolated appdata; the user's settings.json is untouched"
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
        changes = (core.fullscreen_1000_settings(name, mode) if cap == "1000" or args.uncapped_pair else
                   {"WindowMode": LAZER_MODE[mode], "FrameSync": LAZER_SYNC[cap]})
        if args.uncapped_pair:
            notes["lazer_assembly"] = exe_identity(os.path.join(args.lazer_dir, "osu!.dll"))
        notes["lazer_framework_ini_requested"] = changes
        set_ini(ini, changes, os.path.join(run_dir, "lazer-framework.ini.bak"))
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


def pm_target(name, pid):
    """What PresentMon follows. lazer and stable are followed by exe name: stable may re-launch itself under a new pid
    (the benchmark refuses to start while another osu!.exe runs, so the name is unambiguous); osu-rs by pid."""
    return ("pid", pid) if name == "osu-rs" else ("name", "osu!.exe")


def pm_target_before_start(name, args):
    """The same target for a capture that starts before the client exists (no pid yet): always by exe file name. The benchmark
    refuses to start while another osu process is running, so the name is unambiguous."""
    return ("name", os.path.basename(client_exe(name, args)))


def run_one(name, args, sc, run_dir, idx):
    """One gameplay run of one client. Returns the result dict. Raises Skip when the client cannot be driven."""
    res = {"client": name, "round": idx}
    if args.uncapped_pair and name == "lazer":
        host_log = os.path.join(args.lazer_dir, "PaceBench.log")
        offset = os.path.getsize(host_log) if os.path.isfile(host_log) else 0
    cmd, cwd, env, notes, keys_plan = prepare_client(name, args, sc, run_dir)
    res["notes"] = notes
    seconds = args.seconds
    csv_path = os.path.join(run_dir, f"{name}-run{idx}.presentmon.csv")
    client = None
    pm = None
    pm_out = ""
    sampler = None
    t0 = t1 = None
    try:
        res["setup"] = setup_record(name, args, sc, notes)
        # created suspended: PresentMon is following it before its first instruction. The capture runs from launch to the
        # end; the window is cut afterwards by time
        client = Client(cmd, cwd, env, subprocess.DEVNULL, subprocess.DEVNULL, registry=args._registry, resume=False)
        pid = client.pid
        res["pid"] = pid
        pm = start_capture(args, pid, csv_path, timed=args.startup_timeout + 120 + seconds + 30, target=("pid", pid) if args.uncapped_pair else pm_target(name, pid))
        client.resume()
        log(f"{name}: started pid {pid}")
        hwnd, title, size, wpid = wait_window(client, 60)
        res["window"] = {"title": title, "size": list(size), "desktop": list(desktop_size()), "pid": wpid}
        if wpid != pid:
            log(f"{name}: the window belongs to pid {wpid}, a process started by pid {pid} (it re-launched itself)")
        hw = lambda: (client.biggest_window() or (None,))[0]
        if keys_plan:
            keyer = Keys(client.pids, hw, guard=login_overlay_open if name == "lazer" else stable_options_open)
            drive(name, args, keyer, client, run_dir)
        else:
            time.sleep(args.osu_rs_load)
        time.sleep(args.settle)
        if not client.alive():
            raise Skip(f"{name} exited before the window started ({client.exit_text()})")
        w = client.biggest_window()
        if not w:
            raise Skip(f"{name} has no window when the measured window should start")
        pid = w[3]  # the process that owns the game window now (a re-launch changes it)
        res["measured_pid"] = pid
        def verify_display():
            if sc["cap"] == "1000" or args.uncapped_pair:
                current = client.biggest_window()
                error = core.fullscreen_1000_error(current[2] if current else None, desktop_size(),
                                                   foreground_pid() == pid, refresh_hz(), args._pc["refresh_hz"])
                if error:
                    raise Skip(error)

        sampler = Sampler(pid)
        t0 = time.perf_counter()
        t_end = t0 + seconds
        while time.perf_counter() < t_end:
            if pid not in client.pids():
                raise Skip(f"{name} exited during the window")
            verify_display()
            sampler.poll()
            time.sleep(max(0.0, 1.0 - ((time.perf_counter() - t0) % 1.0)))
        t1 = time.perf_counter()
        verify_display()
        sampler.poll()
        res["memory_cpu"] = sampler.summary()
        res["window_seconds"] = t1 - t0
        creation = client.creation_perf()
        res["foreground_at_end"] = foreground_pid() in client.pids()
        wl = client.windows()
        res["window_at_end"] = {"size": list(max(wl, key=lambda x: x[2][0] * x[2][1])[2]) if wl else None}
    finally:
        if sampler:
            sampler.close()
        if client:
            res["lineage"] = client.lineage.report()
            res["ended_at_cleanup"] = [list(e) for e in client.stop()]
        pm_out = finish_capture(args, pm)
        if name == "lazer":
            restore_ini(os.path.join(args.lazer_dir, "framework.ini"), os.path.join(run_dir, "lazer-framework.ini.bak"))
    # Check after restore_ini so an invalid trace cannot leave the portable settings changed.
    if loss := pm_client.capture_loss(pm_out):
        raise Skip(f"PresentMon lost frame data: {loss}")
    if args._pm.mode == "off":
        res["presentmon"] = "off"
        res["window_mode_check"] = {"ok": True, "note": "not checked: PresentMon was off"}
        res["resolution"] = {"window": (res.get("window_at_end") or {}).get("size"), "desktop": list(desktop_size())}
        res["click_to_photon"] = NOT_MEASURED
        return res
    if not os.path.isfile(csv_path):
        raise Skip("PresentMon wrote no CSV: " + pm_tail(pm_out) + " (PresentMon needs an administrator terminal: see tools/bench/README.md, \"Run the benchmark\")")
    stats = analyse_presents(csv_path, t0, t1, refresh_hz=args._pc.get("refresh_hz"),
                            expected_pid=res["measured_pid"] if sc["cap"] == "1000" or args.uncapped_pair else None)
    if args.uncapped_pair:
        if (stats.get("avg_fps") or 0) <= 1010:
            raise Skip(f"cannot verify throughput above the stock cap: {stats.get('avg_fps')}")
        res.update(qpc_bounds_ms=[t0 * 1000, t1 * 1000], presentmon_console=pm_out, present_buffer_size=16384)
        if name == "lazer":
            with open(host_log, "rb") as f:
                f.seek(offset)
                lines = f.read().decode("utf-8").splitlines()
            proof = f" pid={pid} unlimited=True draw=2147483647 update=2147483647"
            if not any(line.endswith(proof) for line in lines):
                raise Skip("missing uncapped draw/update confirmation from the benchmark host")
            res["host_rates"] = next(line for line in lines if line.endswith(proof))
    if sc["cap"] == "1000" and not (0 < (stats.get("avg_fps") or 0) <= 1010):
        raise Skip(f"missing frame intervals or average exceeds 1000 FPS by over 1%: {stats.get('avg_fps')}")
    res.update(stats)
    res["resolution"] = {"window": (res.get("window_at_end") or {}).get("size"), "desktop": list(desktop_size())}
    ok, note = core.check_window_mode(sc["window_mode"], stats.get("present_mode"), res["resolution"]["window"], res["resolution"]["desktop"], client=name)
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


def window_covers_desktop(client, share=0.9):
    """True while a window of the client (or of a process it started) is on top and about the size of the desktop. The pixel
    milestone reads the whole desktop, so it may only run while the client's own window is what the desktop shows: before
    that the samples are of the user's desktop and say nothing about the client (this is what made lazer and stable
    'launch' in 7 to 14 ms in the 2026-12-08 run)."""
    dw, dh = desktop_size()
    if foreground_pid() not in client.pids():
        return False
    return any(ww * wh >= share * dw * dh for _, _, (ww, wh), _ in client.windows())


def launch_window_state(client):
    """Snapshot for bench_core.launch_diagnosis: foreground pid/exe/title/rect, desktop size, the client's windows.
    Every Win32 call is guarded: this is diagnostics on a failing path and must never mask the real failure."""
    state = {"client_pids": sorted(client.pids()), "windows": []}
    try:
        state["desktop"] = list(desktop_size())
    except Exception:
        state["desktop"] = [0, 0]
    try:
        state["foreground_pid"] = foreground_pid()
        hwnd = u32.GetForegroundWindow()
        r = wintypes.RECT()
        if hwnd and u32.GetWindowRect(hwnd, ctypes.byref(r)):
            state["foreground_rect"] = [r.left, r.top, r.right, r.bottom]
        buf = ctypes.create_unicode_buffer(256)
        if hwnd and u32.GetWindowTextW(hwnd, buf, 256):
            state["foreground_title"] = buf.value
        state["foreground_exe"] = proctree.snapshot().get(state["foreground_pid"], (None, None))[1]
    except Exception:
        state.setdefault("foreground_pid", None)
    try:
        state["windows"] = [{"pid": pid, "title": title, "size": list(size)} for _, title, size, pid in client.windows()]
    except Exception:
        pass
    return state


def arm_menu_reader(client, marks):
    """Start reading osu-rs's stdout for the interactive-menu line. Called before the client is resumed, so a fast launch is
    timed when its line arrives and not when the harness got round to reading it."""
    def reader():
        for line in client.proc.stdout:
            if "startup: interactive main menu" in line and "menu" not in marks:
                marks["menu"] = time.perf_counter()
                marks["game_ms"] = line.split("menu", 1)[1].split("ms", 1)[0].strip()
    t = threading.Thread(target=reader, daemon=True)
    t.start()
    return t


def run_launch(name, args, sc, run_dir, idx):
    """Start the client and measure process creation to the first frame of the usable main menu.
    osu-rs: the game's own stdout line `startup: interactive main menu N ms after process start` (the moment its menu takes
    input), timed on this script's clock when the line arrives. lazer and stable have no hook: while the client's own
    window covers the desktop, the screen is sampled every 50 ms and the milestone is the first of three consecutive samples
    with at least 80 % of a 12x12 point grid not near black, after a first dark sample (the intro of both is mostly black;
    their menus draw a background over the whole screen). Borderless only: GDI cannot read an exclusive fullscreen surface."""
    res = {"client": name, "round": idx}
    cmd, cwd, env, notes, _ = prepare_client(name, args, sc, run_dir)
    res["notes"] = notes
    res["setup"] = setup_record(name, args, sc, notes)
    csv_path = os.path.join(run_dir, f"{name}-launch{idx}.presentmon.csv")
    client = pm = None
    marks = {}
    samples = []
    skipped_samples = 0
    diag = None
    last_diag = last_focus = 0.0
    try:
        piped = name == "osu-rs"
        # 1. PresentMon first, before the client exists (by exe name: there is no pid yet).
        pm = start_capture(args, None, csv_path, timed=args.startup_timeout + 30, target=pm_target_before_start(name, args))
        # 2. The client is created suspended inside its job: nothing of it runs yet.
        client = Client(cmd, cwd, env, subprocess.PIPE if piped else subprocess.DEVNULL,
                        subprocess.STDOUT if piped else subprocess.DEVNULL, registry=args._registry, text=piped, resume=False)
        res["pid"] = client.pid
        # 3. Arm the milestone monitor: the stdout reader (osu-rs) is running before the first instruction, and the pixel
        #    sampler (lazer, stable) starts in the very next statement after the resume. Nothing that can block sits between.
        if piped:
            arm_menu_reader(client, marks)
        # 4. Only now let the client run; its launch clock starts at this instant.
        client.resume()
        log(f"{name}: started pid {client.pid}")
        creation = client.creation_perf()
        deadline = time.perf_counter() + args.startup_timeout
        while time.perf_counter() < deadline:
            if not client.alive():
                raise ClientCrashed(f"{name} exited during launch ({client.exit_text()}) and left nothing running")
            if piped:
                if "menu" in marks:
                    break
                time.sleep(0.02)
            else:
                if window_covers_desktop(client):
                    samples.append((time.perf_counter(), screen_lit_fraction()))
                    if core.first_stable_lit(samples) is not None:
                        break
                else:
                    skipped_samples += 1
                    # LEAD (2026-12-11 warm launch, lazer 0 of 9): window_covers_desktop needs the client foreground, but
                    # this path never called focus() -- gameplay does (drive), which is the one asymmetry between the
                    # working borderless gameplay runs and the failing launch runs. Log the window state once a second
                    # (foreground pid/exe/rect, desktop, client windows) so the next failure says which half failed, and
                    # bring the client window forward the same way drive() does, throttled so sampling stays on time.
                    now = time.perf_counter()
                    if now - last_diag >= 1.0:
                        last_diag = now
                        state = launch_window_state(client)
                        diag = core.launch_diagnosis(state)
                        log(f"{name} launch: {diag}")
                        wins = client.windows()
                        if wins and state.get("foreground_pid") not in client.pids() and now - last_focus >= 2.0:
                            last_focus = now
                            hwnd = max(wins, key=lambda x: x[2][0] * x[2][1])[0]
                            if focus(hwnd, client.pids()):
                                log(f"{name} launch: brought the client window to the foreground")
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
                raise Skip("the client's window never showed a lit menu (pixel milestone) before the timeout"
                           + ("" if samples else "; its window never covered the desktop")
                           + (f"; last launch state: {diag}" if diag else ""))
            res["launch_to_menu_s"] = t - creation
            res["milestone"] = "pixel: the client's window on top, then a dark sample, then 3 consecutive samples with >= 80 % of a 12x12 grid not near black"
            res["pixel_samples"] = len(samples)
            res["samples_before_window_covered"] = skipped_samples
            res["first_window_sample_s"] = samples[0][0] - creation if samples else None
            shot(args, run_dir, "launch-menu")
    finally:
        if client:
            res["lineage"] = client.lineage.report()
            res["ended_at_cleanup"] = [list(e) for e in client.stop()]
        pm_out = finish_capture(args, pm)
        if name == "lazer":
            restore_ini(os.path.join(args.lazer_dir, "framework.ini"), os.path.join(run_dir, "lazer-framework.ini.bak"))
    # Check after restore_ini so an invalid trace cannot leave the portable settings changed.
    if loss := pm_client.capture_loss(pm_out):
        raise Skip(f"PresentMon lost frame data: {loss}")
    if args._pm.mode == "off":
        res["presentmon"] = "off"
    elif os.path.isfile(csv_path):
        try:
            st = analyse_presents(csv_path, 0, float("inf"), refresh_hz=args._pc.get("refresh_hz"))
            if st.get("first_present_qpc_s"):
                res["launch_to_first_present_s"] = st["first_present_qpc_s"] - creation
            res["present_mode"] = st.get("present_mode")
        except (RuntimeError, OSError) as e:
            res["presentmon_note"] = str(e)
    else:
        res["presentmon_note"] = "no CSV: " + pm_tail(pm_out)
    return res


def set_ini(path, values, backup):
    """Set keys in lazer's portable framework.ini (a copy is kept so it is restored after the run)."""
    with open(path, "r", encoding="utf-8", errors="replace", newline="") as f:
        text = f.read()
    with open(backup, "w", encoding="utf-8", newline="") as f:
        f.write(text)
    lines, done = [], set()
    for line in text.splitlines(keepends=True):
        k = line.lstrip("\ufeff").partition("=")[0].strip()
        if k in values:
            nl = "\r\n" if line.endswith("\r\n") else "\n"
            lines.append(f"{k} = {values[k]}{nl}")
            done.add(k)
        else:
            lines.append(line)
    if lines and not lines[-1].endswith(("\r", "\n")):
        lines.append("\n")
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


def drive(name, args, keyer, client, run_dir):
    """Unattended start of autoplay in lazer or stable with key presses (focus checked before every key)."""
    try:
        time.sleep(args.startup_wait[name])
        # stable's first window is a small loading window, and stable may re-launch itself (the window then belongs to a
        # child of the process we started): take the biggest window of the whole lineage now
        w = client.biggest_window()
        if not w:
            raise ClientCrashed(f"{name}: no window after the startup wait (processes alive: {sorted(client.pids())}; {client.exit_text()})")
        hwnd = w[0]
        if not focus(hwnd, client.pids()):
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
    ap.add_argument("--uncapped-pair", action="store_true", help="muted 1080p benchmark builds of Pure and lazer (PaceBench)")
    ap.add_argument("--cap", choices=("unlimited", "vsync", "1000"), default="unlimited", help="1000 selects the muted 1920x1080 osu-rs/lazer pair")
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
    ap.add_argument("--presentmon-mode", choices=("auto", "direct", "off"), default="auto",
                    help="auto/direct: this process starts PresentMon itself and must be elevated (an administrator terminal; it refuses otherwise); "
                         "off: no PresentMon, no frame numbers (a check of the automation; the scenario is marked incomplete)")
    ap.add_argument("--print-stable-layout", action="store_true", help="print stable's window layout from its cfg (exclusive, borderless, windowed or unknown; read only) and exit")
    ap.add_argument("--pm-check", action="store_true", help="start osu-rs muted, record 3 s of PresentMon by pid and by name, print the row counts, exit")
    ap.add_argument("--settle", type=float, default=5, help="seconds after gameplay starts before the window opens")
    ap.add_argument("--startup-timeout", type=float, default=60)
    ap.add_argument("--start-attempts", type=int, default=3, help="a client that dies at start (stable now and then crashes in clr.dll) is started again, up to this many times per round; the crashes are recorded")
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
    if args.uncapped_pair:
        if (args.cap != "unlimited" or args.scenario != "borderless" or args.backend != "dx12"
                or os.path.basename(args.osu_rs).lower() != "osu-pure.exe"
                or set(clients) != {"osu-rs", "lazer"} or args.osu_rs_sound or args.pm_check
                or args.presentmon_mode == "off"):
            problems.append("--uncapped-pair needs muted borderless unlimited Pure and lazer with DX12 and PresentMon")
    if args.cap == "1000":
        if set(clients) != {"osu-rs", "lazer"} or args.scenario not in ("exclusive", "borderless"):
            problems.append("--cap 1000 requires --clients osu-rs,lazer and exclusive or borderless gameplay")
        if args.osu_rs_sound or args.presentmon_mode == "off" or args.pm_check:
            problems.append("--cap 1000 needs muted gameplay and PresentMon capture")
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


def run_with_retries(fn, name, args, sc, run_dir, idx):
    """Run one client once; when it crashes at start (ClientCrashed) start it again, up to --start-attempts times. A crashed
    start is never measured; the crashes are kept in the result (`start_crashes`) so a flaky client shows."""
    crashes = []
    for attempt in range(1, args.start_attempts + 1):
        try:
            r = fn(name, args, sc, run_dir, idx)
        except ClientCrashed as e:
            crashes.append(str(e))
            log(f"{name}: crashed at start (attempt {attempt}/{args.start_attempts}): {e}")
            time.sleep(args.pause)
            continue
        r["start_crashes"] = crashes
        return r
    raise Skip(f"crashed at start in all {args.start_attempts} attempts: {crashes[-1]}")


def run_scenario(args, out, clients):
    sc = {"id": scenario_id(args), "kind": "launch" if args.scenario == "launch" else "play",
          "window_mode": "borderless" if args.scenario == "launch" else args.scenario, "cap": args.cap}
    orders = core.round_orders(clients, args.rounds)
    runs, failures, setup, mode_problems = [], [], {}, []
    mode_notes = []  # known limitations kept with the run recorded, not failures (lazer exclusive: see bench_core.check_window_mode)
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
                r = run_with_retries(run_launch if sc["kind"] == "launch" else run_one, name, args, sc, run_dir, rnd)
            except Skip as e:
                failures.append({"client": name, "round": rnd, "reason": str(e)})
                log(f"{name}: SKIPPED round {rnd}: {e}")
            except Exception as e:  # keep the other clients going; the scenario ends up incomplete
                failures.append({"client": name, "round": rnd, "reason": f"{type(e).__name__}: {e}"})
                log(f"{name}: FAILED round {rnd}: {type(e).__name__}: {e}")
            else:
                r["position_in_round"] = pos
                if sc["kind"] == "play" and not r["window_mode_check"]["ok"] and core.is_no_exclusive_note(r["window_mode_check"]["note"]):
                    # lazer cannot reach exclusive flip on its Automatic/D3D 11 renderer (STRONG, framework source in
                    # bench_core.check_window_mode): the run itself was good, only the requested mode is unavailable, so
                    # keep the run and record the caveat on the scenario instead of failing every round as INCOMPLETE.
                    runs.append(r)
                    if r["window_mode_check"]["note"] not in mode_notes:
                        mode_notes.append(r["window_mode_check"]["note"])
                elif sc["kind"] == "play" and not r["window_mode_check"]["ok"]:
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
        # A mismatched path cannot become a valid matched pair by adding more rounds.
        if (sc["cap"] == "1000" or args.uncapped_pair) and sc["window_mode"] == "borderless" and core.paired_mode_problems(runs, "borderless"):
            log("Stopping after this round: borderless presentation paths differ.")
            break
    if sc["cap"] == "1000" or args.uncapped_pair:
        mode_problems.extend(core.paired_mode_problems(runs, sc["window_mode"]))
    mode_problems = sorted(set(mode_problems))
    fixed = {"window_mode": sc["window_mode"], "cap": sc["cap"], "map_search": args.map_search, "seconds": args.seconds,
             "settle_seconds": args.settle, "presentmon_mode": args._pm.mode, "window_mode_notes": mode_notes}
    if args._pm.mode == "off":
        mode_problems.append(("all", "PresentMon was off: this run checks the automation and holds no frame numbers"))
    if sc["kind"] == "launch":
        fixed["start"] = args.start
        fixed["start_note"] = ("file cache emptied before every launch by --cold-cmd" if args.start == "cold"
                               else "one unmeasured priming launch per client, then measured launches (files in the OS cache)")
    return core.build_scenario(sc["id"], sc["kind"], clients, args.rounds, orders, runs, failures, setup, mode_problems, **fixed)


def resolve_out(out, default):
    """The one place that turns --out into a folder, for every entry point (the lazer/stable rounds, --pm-check, --ab and
    --workload). `default` is called when --out is not given. Any folder on any drive does; it only must not be inside the repo."""
    path = os.path.abspath(out) if out else os.path.abspath(default())
    # commonpath raises on two drives (D:/bench-out against a repo on C:), which cannot be inside the repo anyway
    if os.path.splitdrive(path)[0].lower() == os.path.splitdrive(REPO)[0].lower() and os.path.commonpath([path, REPO]) == REPO:
        sys.exit("--out must not be inside the repo")
    os.makedirs(path, exist_ok=True)
    return path


def check_no_foreign_osu(registry=None):
    """Refuse to start while an osu process is running that this run does not own (nothing has been started yet, so all of
    them are somebody else's; this script ends only what it started, through its job objects). A registry left by an earlier
    run is only reported, never used to end anything."""
    if registry:
        left = proctree.registry_leftovers(registry)
        if left:
            log("diagnostic: an earlier run recorded these processes and they are still running: " + ", ".join(f"{n}:{p}" for p, n in left))
    foreign = proctree.foreign_osu_processes()
    if foreign:
        sys.exit("refusing to start: osu processes are running that this script did not start (" + ", ".join(f"{n} pid {p}" for p, n in foreign)
                 + "). Close them yourself; the script ends only what it started, and a quiet PC is part of the measurement.")


def pm_service(args):
    """The PresentMon access of this run (see pm_client.py); exits with the instruction when it cannot work (not elevated)."""
    try:
        mode = pm_client.choose_mode(args.presentmon_mode)
        svc = pm_client.Service(mode, args.presentmon)
    except pm_client.PresentMonError as e:
        sys.exit(f"PresentMon is not available: {e}")
    log(f"PresentMon mode: {mode}" + (" (no frame numbers are recorded)" if mode == "off" else ""))
    return svc


def pm_check(args, out):
    """The PresentMon probe: start osu-rs muted on autoplay and record 3 s by pid and 3 s by process name."""
    work = os.path.join(out, "pm-check")
    os.makedirs(work, exist_ok=True)
    sc = {"window_mode": "borderless", "cap": "unlimited", "kind": "play"}
    cmd, cwd, env, _, _ = prepare_client("osu-rs", args, sc, work)
    client = Client(cmd, cwd, env, subprocess.DEVNULL, subprocess.DEVNULL, registry=args._registry)
    code = 0
    try:
        log(f"osu-rs started pid {client.pid}; waiting {args.osu_rs_load:.0f} s for the map")
        wait_window(client, 60)
        time.sleep(args.osu_rs_load)
        for label, target in (("by-pid", ("pid", client.pid)), ("by-name", ("name", os.path.basename(cmd[0])))):
            csv_path = os.path.join(work, f"pm-check-{label}.csv")
            if os.path.isfile(csv_path):
                os.remove(csv_path)
            try:
                cap = args._pm.start(session_name() + "-chk", csv_path, target, 3)
                time.sleep(4.5)
                text = finish_capture(args, cap)
            except pm_client.PresentMonError as e:
                log(f"{label}: FAILED: {e}")
                code = 1
                continue
            rows = 0
            if os.path.isfile(csv_path):
                with open(csv_path, "r", encoding="utf-8-sig", errors="replace") as f:
                    rows = max(0, sum(1 for _ in f) - 1)
            log(f"{label}: {rows} rows in {csv_path}" + ("" if rows else f"  ({pm_tail(text)})"))
            code = code or (0 if rows else 1)
    finally:
        client.stop()
    log("PresentMon check " + ("passed" if code == 0 else "FAILED"))
    return code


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
        check_no_foreign_osu()
        args._pm = pm_service(args)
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
    if args.print_stable_layout:
        print(stable_layout(args))
        return
    # PresentMon's ETW session writes nothing without administrator rights (on 2026-12-07 a shell in Performance Log Users
    # still got "Started recording", ~77,000 lost events and no CSV): this script must run from an administrator terminal.
    args._pm = pm_service(args)
    out = resolve_out(args.out, lambda: tempfile.mkdtemp(prefix="osu-bench-"))
    args._registry = os.path.join(out, "started-processes.jsonl")
    check_no_foreign_osu(args._registry)
    if args.pm_check:
        sys.exit(pm_check(args, out))
    clients = [c.strip() for c in args.clients.split(",") if c.strip()]
    args._pc = pc_info()
    if (args.cap == "1000" or args.uncapped_pair) and list(args._pc["desktop"]) != [1920, 1080]:
        sys.exit("paired capture needs a 1920x1080 desktop before launching either client")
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
    # (bench_core.merge_results recomputes the top-level date from the scenarios in the file)
    prev = os.path.join(out, "bench-results.json")
    old = None
    if os.path.isfile(prev):
        with open(prev) as f:
            old = json.load(f)
    results = core.merge_results(old, results)
    path = write_results(out, results)
    print(f"\nscenario {sc['id']}: {'COMPLETE' if sc['complete'] else 'INCOMPLETE'}")
    for r in sc.get("window_mode_notes") or []:
        print(f"  note: {r}")
    for r in sc["incomplete_reasons"]:
        print(f"  - {r}")
    for c, m in sc["summary"].items():
        print(f"  {c}: " + ", ".join(f"{k}={v['median']:.3g} [{v['p25']:.3g}..{v['p75']:.3g}]" for k, v in m.items() if v))
    print(f"results: {path}")
    sys.exit(0 if sc["complete"] else 2)


if __name__ == "__main__":
    main()
